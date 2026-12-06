//! v2.4 拆书分析（风格卡）：把参考文本按段落边界切成 ≤8000 字符的批次，
//! map（逐批提取风格要素，失败重试 1 次后跳过）→ reduce（≤8 批一次归并；
//! >8 批先两层预归并）→ 汇总为 StyleCard，落盘 novels/<书>/stylecards/<id>.json。
//! 事件：stylecard://progress { taskId, current, total, phase }、
//!       stylecard://done { taskId, cardId }、stylecard://error { taskId, error }。
//! 支持中止（CancellationToken）；输入超过 20 万字硬截断（前端提示为第一道保险）。

use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::llm;
use crate::prompt::{parse_llm_json, style_batch_prompt, style_reduce_prompt};
use crate::state::AppState;
use crate::types::{LlmConfig, StyleCard, StyleCardSource};

/// 单批文本上限（字符）
pub const BATCH_MAX_CHARS: usize = 8000;

/// 输入文本硬上限（20 万字，超出截断——前端已有提示，此处为第二道保险）
pub const MAX_INPUT_CHARS: usize = 200_000;

/// 两层归并的单层批次上限
const REDUCE_FAN_IN: usize = 8;

/// 按段落边界把文本切批（每批 ≤ max_chars 字符）。
/// 规则：优先在段落（\n）处断开；单段超限按 max_chars 硬切（尊重 char 边界）。
pub fn split_batches(text: &str, max_chars: usize) -> Vec<String> {
    let mut batches: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    for para in text.split('\n') {
        let para = para.trim_end();
        if para.is_empty() {
            continue;
        }
        // 单段超限：硬切为片段，逐片入批
        if para.chars().count() > max_chars {
            for piece in chunk_hard(para, max_chars) {
                if !cur.is_empty() && cur_len + piece.chars().count() + 1 > max_chars {
                    batches.push(std::mem::take(&mut cur));
                    cur_len = 0;
                }
                if !cur.is_empty() {
                    cur.push('\n');
                }
                cur.push_str(&piece);
                cur_len += piece.chars().count();
            }
            continue;
        }
        let para_len = para.chars().count();
        if !cur.is_empty() && cur_len + para_len + 1 > max_chars {
            batches.push(std::mem::take(&mut cur));
            cur_len = 0;
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(para);
        cur_len += para_len;
    }
    if !cur.is_empty() {
        batches.push(cur);
    }
    batches
}

/// 单段硬切（字符级，尊重 char 边界）
fn chunk_hard(para: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = para.chars().collect();
    chars
        .chunks(max_chars)
        .map(|c| c.iter().collect::<String>())
        .collect()
}

/// 归并分组：>REDUCE_FAN_IN 份中间结果时按 fan_in 分组（两层归并的第一层）
pub fn reduce_groups(parts: Vec<serde_json::Value>, fan_in: usize) -> Vec<Vec<serde_json::Value>> {
    if parts.len() <= fan_in {
        return vec![parts];
    }
    parts.chunks(fan_in).map(|c| c.to_vec()).collect()
}

/// 输入超 20 万字时截断（字符级）
pub fn clamp_input(text: &str) -> String {
    text.chars().take(MAX_INPUT_CHARS).collect()
}

/// LLM JSON → StyleCard 字段映射（缺省兜底；id/createdAt 由调用方补齐）
fn stylecard_from_value(v: &serde_json::Value) -> StyleCard {
    let samples: Vec<String> = v["samples"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    StyleCard {
        id: String::new(),
        name: String::new(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source: StyleCardSource::default(),
        structure: v["structure"].as_str().unwrap_or("").trim().to_string(),
        hooks: v["hooks"].as_str().unwrap_or("").trim().to_string(),
        characters: v["characters"].as_str().unwrap_or("").trim().to_string(),
        prose: v["prose"].as_str().unwrap_or("").trim().to_string(),
        samples,
    }
}

/// 单批提取（失败重试 1 次，仍失败返回 Err 供上层跳过该批）
async fn analyze_batch(
    config: &LlmConfig,
    dir: &std::path::Path,
    book_id: &str,
    title: &str,
    idx: usize,
    total: usize,
    batch: &str,
    token: &CancellationToken,
) -> Result<serde_json::Value, String> {
    let (system, user, max_tokens) = style_batch_prompt(title, idx, total, batch);
    let usage = llm::UsageCtx::new(dir, book_id, "style_batch", None);
    for attempt in 0..2u32 {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let out = llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
        if let Some(v) = parse_llm_json(&out) {
            return Ok(v);
        }
        if attempt == 0 {
            eprintln!("拆书第 {idx} 批输出无法解析，重试一次");
        }
    }
    Err(format!("第 {idx} 批分析输出无法解析"))
}

/// 一次归并调用（map 同理：解析失败即 Err）
async fn reduce_once(
    config: &LlmConfig,
    dir: &std::path::Path,
    book_id: &str,
    title: &str,
    parts: &[serde_json::Value],
    token: &CancellationToken,
) -> Result<serde_json::Value, String> {
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    let (system, user, max_tokens) = style_reduce_prompt(title, parts);
    let usage = llm::UsageCtx::new(dir, book_id, "style_reduce", None);
    let out = llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
    parse_llm_json(&out).ok_or_else(|| "归并输出无法解析，请重试".to_string())
}

/// 拆书分析：map-reduce 产出风格卡并落盘（自动设为当前书籍挂载卡）
#[tauri::command]
pub async fn style_analyze(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    text: String,
) -> Result<StyleCard, String> {
    let text = clamp_input(&text);
    if text.trim().is_empty() {
        return Err("拆书文本为空".into());
    }
    // 同一时刻只允许一次拆书（v2.9.5：RAII 守卫）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.stylecard_token, "已有拆书任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    let task_id = Uuid::new_v4().simple().to_string();
    let result = style_analyze_inner(&app, &state, &book_id, &text, &token, &task_id).await;
    if let Err(err) = &result {
        // 任务失败统一广播 error 事件（STOPPED 由前端通过中止流程感知，不重复播报）
        if err != "STOPPED" {
            let _ = app.emit(
                "stylecard://error",
                serde_json::json!({ "taskId": task_id, "error": err }),
            );
        }
    }
    result
}

async fn style_analyze_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    text: &str,
    token: &CancellationToken,
    task_id: &str,
) -> Result<StyleCard, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    // 卡片默认名取书名（story.json 缺失时退化为「风格卡」）
    let title = crate::storage::load_story_from(&dir, book_id)
        .map(|s| s.title)
        .unwrap_or_else(|_| "风格卡".to_string());

    let batches = split_batches(text, BATCH_MAX_CHARS);
    let total = batches.len();
    let chars = text.chars().count();
    let progress = |current: usize, phase: &str| {
        let _ = app.emit(
            "stylecard://progress",
            serde_json::json!({ "taskId": task_id, "current": current, "total": total, "phase": phase }),
        );
    };

    /* ----- map：逐批提取，失败重试 1 次（在 analyze_batch 内）后跳过 ----- */
    let mut parts: Vec<serde_json::Value> = Vec::new();
    let mut skipped = 0usize;
    for (i, batch) in batches.iter().enumerate() {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        progress(i + 1, "map");
        match analyze_batch(&config, &dir, book_id, &title, i + 1, total, batch, token).await {
            Ok(v) => parts.push(v),
            Err(e) if e == "STOPPED" => return Err("STOPPED".into()),
            Err(e) => {
                eprintln!("拆书第 {} 批失败，跳过：{e}", i + 1);
                skipped += 1;
            }
        }
    }
    if parts.is_empty() {
        return Err("所有批次均分析失败，请检查网络或模型配置后重试".into());
    }

    /* ----- reduce：≤8 批一次归并；>8 批两层预归并 ----- */
    progress(0, "reduce");
    let value = if parts.len() == 1 {
        parts.remove(0)
    } else if parts.len() <= REDUCE_FAN_IN {
        reduce_once(&config, &dir, book_id, &title, &parts, token).await?
    } else {
        let groups = reduce_groups(parts, REDUCE_FAN_IN);
        let mut intermediates: Vec<serde_json::Value> = Vec::new();
        for (gi, group) in groups.iter().enumerate() {
            if token.is_cancelled() {
                return Err("STOPPED".into());
            }
            let v = reduce_once(&config, &dir, book_id, &title, group, token).await?;
            intermediates.push(v);
            let _ = gi; // 两层归并中第一层进度不单独广播（phase 已标 reduce）
        }
        reduce_once(&config, &dir, book_id, &title, &intermediates, token).await?
    };

    /* ----- 组装 + 落盘 + 自动挂载 ----- */
    let mut card = stylecard_from_value(&value);
    card.name = title;
    card.source = StyleCardSource { chars, batches: total };
    // save_stylecard_core 会生成 sc_ 前缀 id 并做字段校验
    let card = crate::storage::save_stylecard_core(&dir, book_id, card)?;
    if skipped > 0 {
        eprintln!("拆书完成：{total} 批，跳过 {skipped} 批");
    }
    // 单一挂载：新卡自动设为当前书籍的挂载卡（旧挂载被替换）
    {
        let _g = crate::storage::write_lock();
        if let Ok(mut story) = crate::storage::load_story_from(&dir, book_id) {
            story.style_card_id = Some(card.id.clone());
            let _ = crate::storage::save_story_to(&dir, &mut story);
        }
    }
    let _ = app.emit(
        "stylecard://done",
        serde_json::json!({ "taskId": task_id, "cardId": card.id }),
    );
    Ok(card)
}

/// 中止当前拆书任务
#[tauri::command]
pub fn style_analyze_abort(state: State<'_, AppState>) {
    // v2.9.5：只取消不 take，令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.stylecard_token);
}

/* ---------- 单元测试（纯函数，无网络） ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_batches_respects_limit_and_paragraph_boundary() {
        // 多段文本：每批 ≤ 上限，且尽量在段落处断开（默认段落不被硬切）
        let paras: Vec<String> = (0..12).map(|i| format!("第{i}段：{}", "字".repeat(200))).collect();
        let text = paras.join("\n");
        let batches = split_batches(&text, 800);
        assert!(batches.len() >= 2, "应分成多批，实际 {} 批", batches.len());
        for b in &batches {
            assert!(b.chars().count() <= 800, "批超限：{}", b.chars().count());
        }
        // 段落不丢失：拼回后段落数一致
        let joined = batches.join("\n");
        assert_eq!(joined.split('\n').filter(|s| !s.is_empty()).count(), 12);
    }

    #[test]
    fn test_split_batches_hard_splits_oversized_paragraph() {
        // 单段 20000 字 → 硬切 ≥3 批且字符不丢
        let big = "字".repeat(20000);
        let batches = split_batches(&big, 8000);
        assert!(batches.len() >= 3, "超大单段应硬切多批，实际 {} 批", batches.len());
        assert_eq!(batches.iter().map(|b| b.chars().count()).sum::<usize>(), 20000);
    }

    #[test]
    fn test_split_batches_empty_input() {
        let batches = split_batches("   \n \n\n", 8000);
        assert!(batches.is_empty(), "空输入应返回空批列表");
    }

    /* ----- QA 独立补充测试：切分不变量 ----- */

    /// 不变量：任何批非空且 ≤ 上限
    fn assert_batch_invariants(batches: &[String], max_chars: usize) {
        for (i, b) in batches.iter().enumerate() {
            assert!(!b.is_empty(), "第 {} 批为空批（LLM 会收到空输入）", i);
            let n = b.chars().count();
            assert!(n <= max_chars, "第 {} 批 {} 字超限 {}", i, n, max_chars);
        }
    }

    #[test]
    fn qa_split_batches_oversized_exact_multiple_no_empty_batch() {
        // 恰好 8000 整数倍的单段：暴露「cur 为空时 push 空批」缺陷
        let big = "字".repeat(16000);
        let batches = split_batches(&big, 8000);
        assert_batch_invariants(&batches, 8000);
        assert_eq!(batches.iter().map(|b| b.chars().count()).sum::<usize>(), 16000);
    }

    #[test]
    fn qa_split_batches_mixed_oversized_and_normal_no_empty_batch() {
        // 超大段前面已有累积内容：进入硬切分支时 cur 非空
        let mut text = String::from("前置段一\n前置段二\n");
        text.push_str(&"巨".repeat(17000));
        text.push('\n');
        text.push_str("尾段");
        let batches = split_batches(&text, 8000);
        assert_batch_invariants(&batches, 8000);
        let joined = batches.join("\n");
        assert!(joined.contains("前置段一") && joined.contains("前置段二") && joined.contains("尾段"));
        assert_eq!(joined.matches('巨').count(), 17000);
    }

    #[test]
    fn qa_split_batches_emoji_char_boundary() {
        // 含 4 字节字符（emoji）：硬切不得 panic 且不丢字符
        let big = "😀".repeat(9000);
        let batches = split_batches(&big, 8000);
        assert_batch_invariants(&batches, 8000);
        assert_eq!(batches.iter().map(|b| b.chars().count()).sum::<usize>(), 9000);
    }

    #[test]
    fn qa_split_batches_small_limit() {
        // 极小上限：段落逐字硬切，不变量仍成立
        let text = "短\n这是一个超过五字的段落\n再来一段";
        let batches = split_batches(text, 6);
        assert_batch_invariants(&batches, 6);
        // 硬切片会拆成独立行：只校验字符守恒，不做精确拼回
        let joined = batches.join("\n");
        let orig_chars: usize = text.chars().filter(|c| !c.is_whitespace()).count();
        let joined_chars: usize = joined.chars().filter(|c| !c.is_whitespace()).count();
        assert_eq!(joined_chars, orig_chars);
    }

    #[test]
    fn test_reduce_groups_two_layer_partition() {
        // ≤8 批：单组
        let one: Vec<serde_json::Value> = (0..5).map(|i| serde_json::json!({ "i": i })).collect();
        let groups = reduce_groups(one, 8);
        assert_eq!(groups.len(), 1);
        // 20 批：按 8 分组 → 8/8/4
        let many: Vec<serde_json::Value> = (0..20).map(|i| serde_json::json!({ "i": i })).collect();
        let groups = reduce_groups(many, 8);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups.iter().map(|g| g.len()).collect::<Vec<_>>(), vec![8, 8, 4]);
    }

    #[test]
    fn test_clamp_input_caps_at_200k_chars() {
        let big = "字".repeat(MAX_INPUT_CHARS + 5000);
        let clamped = clamp_input(&big);
        assert_eq!(clamped.chars().count(), MAX_INPUT_CHARS);
        // 不超限原样返回
        let small = clamp_input("abc");
        assert_eq!(small, "abc");
    }

    #[test]
    fn test_stylecard_from_value_defaults() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"structure":"三幕推进","hooks":"章末悬念","characters":"以对话立人","prose":"短句冷峻","samples":["样章A","  ","样章B","样章C","样章D"]}"#,
        )
        .unwrap();
        let card = stylecard_from_value(&v);
        assert_eq!(card.structure, "三幕推进");
        assert_eq!(card.hooks, "章末悬念");
        assert_eq!(card.characters, "以对话立人");
        assert_eq!(card.prose, "短句冷峻");
        assert_eq!(card.samples, vec!["样章A".to_string(), "样章B".to_string(), "样章C".to_string()], "最多取 3 段且过滤空串");
        // 缺键全兜底
        let empty = stylecard_from_value(&serde_json::json!({}));
        assert!(empty.structure.is_empty() && empty.samples.is_empty());
    }
}
