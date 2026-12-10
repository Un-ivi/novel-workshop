//! v2.3（N4）书籍分析：把整段文本分块（≤6000 字符/块）逐块调 LLM 分析，
//! 汇总为结构化报告（文风/结构/对话占比/优点/不足/技巧），落盘 novels/<书>/analysis.json。
//! 事件：analysis://progress { chunk, totalChunks }；支持中止（CancellationToken）。

use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

use crate::llm;
use crate::prompt::parse_llm_json;
use crate::state::AppState;
use crate::types::BookAnalysis;

/// 单块文本上限（字符）
pub const CHUNK_MAX_CHARS: usize = 6000;

/// 分析结果文件路径：novels/<书>/analysis.json
pub fn analysis_path(data_dir: &std::path::Path, book_id: &str) -> std::path::PathBuf {
    data_dir.join("novels").join(book_id).join("analysis.json")
}

/// 读取已保存的分析报告（无文件返回 None）
pub fn load_analysis(data_dir: &std::path::Path, book_id: &str) -> Option<BookAnalysis> {
    std::fs::read_to_string(analysis_path(data_dir, book_id))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

/// 读取已保存的分析报告（Tauri 命令；无文件返回 null）
#[tauri::command]
pub fn get_analysis(state: State<'_, AppState>, book_id: String) -> Result<Option<BookAnalysis>, String> {
    Ok(load_analysis(&state.data_dir(), &book_id))
}

/// 按段落边界把文本切块（每块 ≤ CHUNK_MAX_CHARS 字符）。
/// 规则：优先在段落（\n）处断开；单段超限时按 CHUNK_MAX_CHARS 硬切。
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for para in text.split('\n') {
        let para = para.trim_end();
        // 单段超限：硬切为 max_chars 片段
        if para.chars().count() > max_chars {
            for piece in chunk_hard(para, max_chars) {
                if !cur.is_empty() && cur.chars().count() + piece.chars().count() + 1 > max_chars {
                    chunks.push(std::mem::take(&mut cur));
                }
                if !cur.is_empty() {
                    cur.push('\n');
                }
                cur.push_str(&piece);
            }
            continue;
        }
        if !cur.is_empty() && cur.chars().count() + para.chars().count() + 1 > max_chars {
            chunks.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(para);
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

/// 单段硬切（字符级，尊重 char 边界）
fn chunk_hard(para: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = para.chars().collect();
    chars
        .chunks(max_chars)
        .map(|c| c.iter().collect::<String>())
        .collect()
}

/// 单块分析 prompt（system, user, max_tokens）
fn chunk_stage(book_title: &str, idx: usize, total: usize, chunk: &str) -> (String, String, u32) {
    (
        "你是资深小说编辑与写作教练。分析给定的小说片段，只输出一个 JSON 对象，禁止任何其他文字或代码块标记：\
{\"style\":\"文风分析（叙事视角、句式节奏、用词特点，80-150字）\",\"structure\":\"结构与情节推进分析（80-150字）\",\"dialogueRatio\":\"对话占比估计（如：约 30%）\",\"pros\":[\"优点1\",\"优点2\",\"优点3\"],\"cons\":[\"不足1\",\"不足2\",\"不足3\"],\"techniques\":[\"可借鉴的写作技巧1\",\"技巧2\",\"技巧3\"]}"
            .to_string(),
        format!(
            "书名《{book_title}》。以下是全书片段（第 {idx}/{total} 块）：\n\n{chunk}"
        ),
        1200,
    )
}

/// 逐块结果 → 最终汇总 prompt（system, user, max_tokens）
fn merge_stage(book_title: &str, parts: &[serde_json::Value]) -> (String, String, u32) {
    let per_chunk: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "片段{}：文风={}; 结构={}; 对话占比={}; 优点={:?}; 不足={:?}; 技巧={:?}",
                i + 1,
                v["style"].as_str().unwrap_or(""),
                v["structure"].as_str().unwrap_or(""),
                v["dialogueRatio"].as_str().unwrap_or(""),
                v["pros"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
                v["cons"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
                v["techniques"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
            )
        })
        .collect();
    (
        "你是资深小说编辑。以下是同一本书各片段的分析纪要，请汇总为一份全书分析报告。只输出一个 JSON 对象，禁止任何其他文字：\
{\"style\":\"全书文风总评（100-200字）\",\"structure\":\"全书结构总评（100-200字）\",\"dialogueRatio\":\"全书对话占比估计（如：约 35%）\",\"pros\":[\"优点1\",\"优点2\",\"优点3\",\"优点4\"],\"cons\":[\"不足1\",\"不足2\",\"不足3\",\"不足4\"],\"techniques\":[\"技巧1\",\"技巧2\",\"技巧3\",\"技巧4\"]}"
            .to_string(),
        format!("书名《{book_title}》。各片段分析纪要：\n\n{}", per_chunk.join("\n")),
        1500,
    )
}

/// 把 LLM 输出的 JSON 转成 BookAnalysis 字段（缺省兜底）
fn analysis_from_value(v: &serde_json::Value, chunk_count: usize) -> BookAnalysis {
    let strs = |key: &str| -> Vec<String> {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    BookAnalysis {
        run_at: chrono::Utc::now().to_rfc3339(),
        chunk_count,
        style: v["style"].as_str().unwrap_or("").trim().to_string(),
        structure: v["structure"].as_str().unwrap_or("").trim().to_string(),
        dialogue_ratio: v["dialogueRatio"].as_str().unwrap_or("").trim().to_string(),
        pros: strs("pros"),
        cons: strs("cons"),
        techniques: strs("techniques"),
    }
}

/// 逐块 LLM 分析并汇总为结构化报告
#[tauri::command]
pub async fn analyze_book(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    title: String,
    text: String,
) -> Result<BookAnalysis, String> {
    if text.trim().is_empty() {
        return Err("分析文本为空".into());
    }
    // 同一时刻只允许一次分析（v2.9.5：RAII 守卫）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.analysis_token, "已有分析任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    analyze_inner(&app, &state, &book_id, &title, &text, &token).await
}

async fn analyze_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    title: &str,
    text: &str,
    token: &CancellationToken,
) -> Result<BookAnalysis, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;

    let chunks = chunk_text(text, CHUNK_MAX_CHARS);
    let total = chunks.len();
    let mut parts: Vec<serde_json::Value> = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let _ = app.emit(
            "analysis://progress",
            serde_json::json!({ "bookId": book_id, "chunk": i + 1, "totalChunks": total }),
        );
        let (system, user, max_tokens) = chunk_stage(title, i + 1, total, chunk);
        let usage = llm::UsageCtx::new(&dir, book_id, "analysis", None);
        let out = llm::call_model(&config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
        let v = parse_llm_json(&out).ok_or_else(|| format!("第 {} 块分析输出无法解析，请重试", i + 1))?;
        parts.push(v);
    }

    // 汇总（块数=1 直接采用单块结果，省一次调用；remove(0) 保留 parts 供兜底）
    let final_value = if parts.len() == 1 {
        parts.remove(0)
    } else {
        let (system, user, max_tokens) = merge_stage(title, &parts);
        let usage = llm::UsageCtx::new(&dir, book_id, "analysis", None);
        let out = llm::call_model(&config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
        parse_llm_json(&out).ok_or("汇总输出无法解析，请重试")?
    };
    let mut report = analysis_from_value(&final_value, total);
    // 单字段缺失兜底：汇总失败时用第一块的结果顶上
    if report.style.is_empty() {
        if let Some(first) = parts.first() {
            let first = analysis_from_value(first, total);
            report.style = first.style;
            report.pros.extend(first.pros.iter().take(2).cloned());
            report.cons.extend(first.cons.iter().take(2).cloned());
        }
    }

    // 落盘 analysis.json（原子写 + 写锁）
    {
        let _g = crate::storage::write_lock();
        let json = serde_json::to_string_pretty(&report).map_err(|e| format!("序列化失败：{e}"))?;
        crate::storage::atomic_write(&analysis_path(&dir, book_id), &json)?;
    }
    Ok(report)
}

/// 中止当前分析任务
#[tauri::command]
pub fn analysis_abort(state: State<'_, AppState>) {
    // v2.9.5：只取消不 take，令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.analysis_token);
}

/// 读取本地 TXT 文件（参考书/文风拆解导入用）。
/// v4.7.2：文件上限 2MB → 32MB；超过 `max_chars` 时从全书均匀抽样，
/// 避免整本书只取开头、也避免把整本原文经 IPC 传给前端。
#[tauri::command]
pub fn analysis_read_txt(path: String, max_chars: Option<usize>) -> Result<String, String> {
    const MAX_BYTES: u64 = 32 * 1024 * 1024;
    let meta = std::fs::metadata(&path).map_err(|e| format!("读取文件失败：{e}"))?;
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "文件过大（{} MB，上限 {} MB），请用「长书拆解」导入整本",
            meta.len() / 1024 / 1024,
            MAX_BYTES / 1024 / 1024
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("读取文件失败：{e}"))?;
    let text = crate::manuscript::decode_text(&bytes);
    Ok(match max_chars {
        Some(limit) if limit > 0 => sample_text(&text, limit),
        _ => text,
    })
}

/// 从全文均匀抽取 ≤max_chars 个字符（保留首尾，段间以空行分隔）。
pub fn sample_text(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let parts = (chars.len() + max_chars - 1) / max_chars;
    // 段间空行也占预算，先扣掉，避免最后被整体截断削弱尾部覆盖
    let usable = max_chars.saturating_sub(2 * parts).max(parts);
    let seg = (usable / parts).max(1);
    let denom = parts.saturating_sub(1).max(1);
    let mut out = String::with_capacity(max_chars * 4);
    for i in 0..parts {
        let start = (chars.len() - seg) * i / denom;
        out.extend(&chars[start..start + seg]);
        out.push_str("\n\n");
    }
    out.chars().take(max_chars).collect()
}

/* ---------- 单元测试（纯函数，无网络） ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chunk_text_respects_limit_and_paragraph_boundary() {
        // 多段文本：块大小不超过上限，且尽量在段落处断开
        let paras: Vec<String> = (0..10).map(|i| format!("第{i}段：{}", "字".repeat(200))).collect();
        let text = paras.join("\n");
        let chunks = chunk_text(&text, 600);
        assert!(chunks.len() >= 2, "应分成多块，实际 {} 块", chunks.len());
        for c in &chunks {
            assert!(c.chars().count() <= 600, "块超限：{}", c.chars().count());
        }
        // 无内容丢失（拼回去段落集合一致）
        let joined: String = chunks.join("\n");
        assert_eq!(joined.split('\n').filter(|s| !s.is_empty()).count(), 10);
    }

    #[test]
    fn test_chunk_text_hard_splits_oversized_paragraph() {
        // 单段 15000 字 → 硬切成 ≥3 块且每块 ≤ 6000
        let big = "字".repeat(15000);
        let chunks = chunk_text(&big, 6000);
        assert!(chunks.len() >= 3, "超大单段应硬切多块，实际 {} 块", chunks.len());
        for c in &chunks {
            assert!(c.chars().count() <= 6000);
        }
        // 字符不丢
        assert_eq!(chunks.iter().map(|c| c.chars().count()).sum::<usize>(), 15000);
    }

    #[test]
    fn test_chunk_text_empty_returns_single_empty_chunk() {
        let chunks = chunk_text("   \n \n", 6000);
        assert_eq!(chunks.len(), 1);
    }

    #[test]
    fn test_analysis_from_value_defaults_and_fields() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"style":"冷峻","structure":"三幕","dialogueRatio":"约 40%","pros":["节奏好","  ","人设立体"],"cons":[],"techniques":["留白"]}"#,
        )
        .unwrap();
        let a = analysis_from_value(&v, 3);
        assert_eq!(a.style, "冷峻");
        assert_eq!(a.structure, "三幕");
        assert_eq!(a.dialogue_ratio, "约 40%");
        assert_eq!(a.pros, vec!["节奏好".to_string(), "人设立体".to_string()], "空串项应被过滤");
        assert!(a.cons.is_empty());
        assert_eq!(a.techniques, vec!["留白".to_string()]);
        assert_eq!(a.chunk_count, 3);
        // 缺键全兜底
        let empty = analysis_from_value(&serde_json::json!({}), 1);
        assert!(empty.style.is_empty() && empty.pros.is_empty());
    }

    #[test]
    fn test_sample_text_keeps_head_tail_within_limit() {
        // 300 万字 → 抽 30 万字：长度不超限，且保留开头与结尾
        let text = format!("{}中间{}结尾", "开".repeat(1000), "束".repeat(1000));
        let sampled = sample_text(&text, 600);
        assert!(sampled.chars().count() <= 600, "抽样后不得超上限");
        assert!(sampled.starts_with('开'), "应保留全书开头");
        assert!(sampled.contains('尾'), "应覆盖到全书结尾");
    }

    #[test]
    fn test_sample_text_short_text_untouched() {
        assert_eq!(sample_text("短文本", 1000), "短文本");
    }
}
