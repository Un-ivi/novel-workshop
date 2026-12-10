//! v2.4 拆书分析（风格卡）：把参考文本按段落边界切成 ≤8000 字符的批次，
//! map（逐批提取风格要素，失败重试 1 次后跳过）→ reduce（≤8 批一次归并；
//! >8 批先两层预归并）→ 汇总为 StyleCard，落盘全局文风库 data/style-library/<id>.json。
//! 拆书不要求先有书：bookId 为空时只入库，有书时同时设为该书挂载卡。
//! 事件：stylecard://progress { taskId, current, total, phase }、
//!       stylecard://done { taskId, cardId }、stylecard://error { taskId, error }。
//! 支持中止（CancellationToken）；输入默认硬截断 20 万字，参考书模式 30 万字（前端提示为第一道保险）。

use std::path::Path;

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::llm;
use crate::prompt::{
    field_text, parse_llm_json, reference_batch_prompt, reference_reduce_prompt,
    style_batch_prompt, style_reduce_prompt, value_text,
};
use crate::state::AppState;
use crate::types::{LlmConfig, StyleCard, StyleCardSource};

/// 单批文本上限（字符）
pub const BATCH_MAX_CHARS: usize = 8000;

/// 输入文本硬上限（20 万字，超出截断——前端已有提示，此处为第二道保险）
pub const MAX_INPUT_CHARS: usize = 200_000;

/// v4.6：参考书深度分析输入上限（30 万字）
pub const MAX_REFERENCE_INPUT_CHARS: usize = 300_000;

/// 两层归并的单层批次上限
const REDUCE_FAN_IN: usize = 8;

/// v4.6：分析模式——仅文风 / 完整参考书（结构·剧情·人设·世界观）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnalyzeMode {
    Style,
    Reference,
}

impl AnalyzeMode {
    fn from_str(s: Option<&str>) -> Self {
        match s {
            Some("reference") => Self::Reference,
            _ => Self::Style,
        }
    }

    fn is_reference(self) -> bool {
        self == Self::Reference
    }

    fn max_chars(self) -> usize {
        if self.is_reference() {
            MAX_REFERENCE_INPUT_CHARS
        } else {
            MAX_INPUT_CHARS
        }
    }
}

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

/// 输入超上限时截断（字符级）
pub fn clamp_input_to(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// 输入超 20 万字时截断（字符级；v4.6 参考书模式改用 clamp_input_to）
pub fn clamp_input(text: &str) -> String {
    clamp_input_to(text, MAX_INPUT_CHARS)
}

/// LLM JSON → StyleCard 字段映射（缺省兜底；id/createdAt 由调用方补齐）
fn stylecard_from_value(v: &Value) -> StyleCard {
    // v4.7.4：模型可能把样章/人物档案输出为数组或对象，统一折叠为文本，避免字段被丢弃
    let samples: Vec<String> = match v.get("samples") {
        Some(Value::Array(items)) => items
            .iter()
            .map(value_text)
            .filter(|s| !s.is_empty())
            .take(3)
            .collect(),
        Some(other) => {
            let s = value_text(other);
            if s.is_empty() {
                Vec::new()
            } else {
                vec![s]
            }
        }
        None => Vec::new(),
    };
    StyleCard {
        id: String::new(),
        name: String::new(),
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
        kind: String::new(),
        source: StyleCardSource::default(),
        structure: field_text(v, "structure"),
        hooks: field_text(v, "hooks"),
        characters: field_text(v, "characters"),
        prose: field_text(v, "prose"),
        samples,
        plot: field_text(v, "plot"),
        character_sheet: field_text(v, "characterSheet"),
        world_setting: field_text(v, "worldSetting"),
        outline: field_text(v, "outline"),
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
    mode: AnalyzeMode,
    token: &CancellationToken,
) -> Result<serde_json::Value, String> {
    let (system, user, max_tokens) = if mode.is_reference() {
        reference_batch_prompt(title, idx, total, batch)
    } else {
        style_batch_prompt(title, idx, total, batch)
    };
    let stage = if mode.is_reference() { "reference_batch" } else { "style_batch" };
    let usage = llm::UsageCtx::new(dir, book_id, stage, None);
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

/// 一次归并调用（map 同理：解析失败即 Err；参考书模式重试 1 次避免大 JSON 截断即失败）
async fn reduce_once(
    config: &LlmConfig,
    dir: &std::path::Path,
    book_id: &str,
    title: &str,
    parts: &[serde_json::Value],
    mode: AnalyzeMode,
    token: &CancellationToken,
) -> Result<serde_json::Value, String> {
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    let (system, user, max_tokens) = if mode.is_reference() {
        reference_reduce_prompt(title, parts)
    } else {
        style_reduce_prompt(title, parts)
    };
    let stage = if mode.is_reference() { "reference_reduce" } else { "style_reduce" };
    let usage = llm::UsageCtx::new(dir, book_id, stage, None);
    let attempts = if mode.is_reference() { 2 } else { 1 };
    for attempt in 0..attempts {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let out = llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
        if let Some(v) = parse_llm_json(&out) {
            return Ok(v);
        }
        if attempt + 1 < attempts {
            eprintln!("参考书归并输出无法解析，重试一次");
        }
    }
    Err("归并输出无法解析，请重试".to_string())
}

/// v4.7.3：归并失败时的兜底——把各批次拆解结果直接拼接。
/// 拆书已经花掉几十批调用，不能因为最后一次归并的 JSON 被截断就整单失败。
fn merge_parts_fallback(parts: &[Value]) -> Value {
    const FIELD_CAP: usize = 3000;
    fn join_field(parts: &[Value], key: &str, cap: usize) -> String {
        let mut out = String::new();
        for p in parts {
            let s = field_text(p, key);
            if s.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&s);
            if out.chars().count() >= cap {
                return out.chars().take(cap).collect();
            }
        }
        out
    }
    let samples: Vec<String> = parts
        .iter()
        .flat_map(|p| match p.get("samples") {
            Some(Value::Array(items)) => items
                .iter()
                .map(value_text)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>(),
            Some(other) => {
                let s = value_text(other);
                if s.is_empty() {
                    Vec::new()
                } else {
                    vec![s]
                }
            }
            None => Vec::new(),
        })
        .take(3)
        .collect();
    serde_json::json!({
        "structure": join_field(parts, "structure", FIELD_CAP),
        "hooks": join_field(parts, "hooks", FIELD_CAP),
        "characters": join_field(parts, "characters", FIELD_CAP),
        "prose": join_field(parts, "prose", FIELD_CAP),
        "plot": join_field(parts, "plot", FIELD_CAP),
        "characterSheet": join_field(parts, "characterSheet", FIELD_CAP),
        "worldSetting": join_field(parts, "worldSetting", FIELD_CAP),
        "outline": join_field(parts, "outline", FIELD_CAP),
        "samples": samples,
    })
}

/// 一次归并；解析失败时退化为批次拼接（STOPPED 仍向上传播）
async fn reduce_or_merge(
    config: &LlmConfig,
    dir: &std::path::Path,
    book_id: &str,
    title: &str,
    parts: &[serde_json::Value],
    mode: AnalyzeMode,
    token: &CancellationToken,
) -> Result<serde_json::Value, String> {
    match reduce_once(config, dir, book_id, title, parts, mode, token).await {
        Ok(v) => Ok(v),
        Err(e) if e == "STOPPED" => Err(e),
        Err(e) => {
            eprintln!("归并失败，改用批次拼接兜底：{e}");
            Ok(merge_parts_fallback(parts))
        }
    }
}

/* ---------- v4.7.5：批次人物档案去重合并 ---------- */

/// 收集各批次提取到的人物档案行，供最终档案兜底。
fn collect_batch_character_lines(parts: &[Value]) -> Vec<String> {
    let mut lines = Vec::new();
    for p in parts {
        let text = field_text(p, "characterSheet");
        for line in text.lines() {
            let line = line.trim();
            if !line.is_empty() {
                lines.push(line.to_string());
            }
        }
    }
    lines
}

/// 从「姓名｜身份…」或「姓名：…」中提取姓名，用于去重。
fn character_name(line: &str) -> Option<String> {
    let line = line.trim().trim_start_matches(|c: char| {
        c.is_ascii_digit()
            || matches!(c, '.' | '、' | ')' | '）' | '-' | '*' | '•' | ' ' | '\t')
    });
    let head = line
        .split(|c| matches!(c, '：' | ':' | '｜' | '|' | '（' | '('))
        .next()?
        .trim();
    let mut head = head;
    for prefix in ["主角", "女主", "男主", "配角", "反派", "核心", "主要", "重要"] {
        if let Some(rest) = head.strip_prefix(prefix) {
            head = rest.trim();
        }
    }
    if head.is_empty() || head.chars().count() > 12 {
        return None;
    }
    if head.starts_with("人物") || head.starts_with("姓名") {
        return None;
    }
    Some(head.to_string())
}

/// 把批次人物档案按姓名并入最终档案，防止归并模型压缩时漏掉女主等重要人物。
fn merge_character_sheet(base: &str, extra_lines: &[String]) -> String {
    let mut out = base.trim().to_string();
    let mut names: Vec<String> = out.lines().filter_map(character_name).collect();
    for line in extra_lines {
        let Some(name) = character_name(line) else {
            continue;
        };
        if names.iter().any(|n| n == &name) {
            continue;
        }
        names.push(name);
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        if out.chars().count() >= 2400 {
            break;
        }
    }
    out
}

/* ---------- v4.7.4：人物档案补全 ---------- */

const CHARACTER_SHEET_STAGE: &str = "reference_character";

/// 用卡内已提炼的人物手法/剧情/结构/世界观整理人物档案（不重新读全书）。
fn character_sheet_prompt(title: &str, card: &StyleCard) -> (String, String, u32) {
    let system = "你是资深小说编辑。以下是一本参考书已提炼的内容。请整理主要人物档案，供新书借鉴人设。要求：输出 8~15 位最重要的人物；必须包含男女主、核心配角与主要反派，不得只列主角；每人一行，格式为「姓名｜身份/阵营｜核心目标｜性格特征｜人物关系｜成长弧光」；字段无法确定的写「未明确」，禁止编造与既有信息冲突的内容。只输出 JSON：{\"characterSheet\":\"人物档案（每行一人）\"}";
    let samples: String = card.samples.iter().take(3).cloned().collect::<Vec<_>>().join("\n");
    let user = format!(
        "参考书《{}》。\n人物塑造手法：{}\n剧情主线：{}\n结构拆解：{}\n世界观设定：{}\n样章摘录：{}",
        title,
        card.characters.trim(),
        card.plot.trim(),
        card.outline.trim(),
        card.world_setting.trim(),
        samples.chars().take(1200).collect::<String>()
    );
    (system.into(), user, 2200)
}

async fn extract_character_sheet(
    config: &LlmConfig,
    dir: &Path,
    book_id: &str,
    title: &str,
    card: &StyleCard,
    token: &CancellationToken,
) -> Result<String, String> {
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    if card.characters.trim().is_empty()
        && card.plot.trim().is_empty()
        && card.outline.trim().is_empty()
        && card.world_setting.trim().is_empty()
    {
        return Err("没有可用于提炼人物档案的内容".into());
    }
    let (system, user, max_tokens) = character_sheet_prompt(title, card);
    let usage = llm::UsageCtx::new(dir, book_id, CHARACTER_SHEET_STAGE, None);
    let out = llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&usage)).await?;
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    let v = parse_llm_json(&out).ok_or("人物档案输出无法解析")?;
    // v4.7.11：兼容 characterSheet / characters 字段，以及模型直接输出根数组/纯文本
    let mut sheet = field_text(&v, "characterSheet");
    if sheet.trim().is_empty() {
        sheet = field_text(&v, "characters");
    }
    if sheet.trim().is_empty() {
        sheet = value_text(&v);
    }
    if sheet.trim().is_empty() {
        return Err("模型没有返回人物档案".into());
    }
    Ok(sheet)
}

/// v4.7.4：为已有参考书补全人物档案（只补这一项，不重新拆全书）。
#[tauri::command]
pub async fn stylecard_fill_characters(
    state: State<'_, AppState>,
    card_id: String,
) -> Result<StyleCard, String> {
    let dir = state.data_dir();
    let mut card = crate::storage::load_style_library_core(&dir, &card_id)
        .ok_or("参考书不存在或已删除")?;
    if !card.character_sheet.trim().is_empty() {
        return Ok(card);
    }
    crate::llm::budget_guard(&state)?;
    let config = llm::load_config_file(&state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let guard = crate::state::TokenGuard::acquire(
        &state.stylecard_token,
        "已有拆书任务在运行中，请先停止或等待完成",
    )?;
    let sheet = extract_character_sheet(&config, &dir, "", &card.name, &card, guard.token()).await?;
    card.character_sheet = sheet;
    crate::storage::save_style_library_core(&dir, card)
}

/// 拆书分析：map-reduce 产出文风卡/参考书并落盘全局库（有书时自动设为该书挂载卡）。
/// `mode` 缺省为 style；`reference` 会额外提炼结构拆解/剧情主线/人物档案/世界观。
#[tauri::command]
pub async fn style_analyze(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    text: String,
    mode: Option<String>,
) -> Result<StyleCard, String> {
    let mode = AnalyzeMode::from_str(mode.as_deref());
    let text = clamp_input_to(&text, mode.max_chars());
    if text.trim().is_empty() {
        return Err("拆书文本为空".into());
    }
    // 同一时刻只允许一次拆书（v2.9.5：RAII 守卫）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.stylecard_token, "已有拆书任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    let task_id = Uuid::new_v4().simple().to_string();
    let result = style_analyze_inner(&app, &state, &book_id, &text, mode, &token, &task_id).await;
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
    mode: AnalyzeMode,
    token: &CancellationToken,
    task_id: &str,
) -> Result<StyleCard, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    // v4.5：未开书也能拆书——卡片默认名取书名；无书时用时间戳区分多张卡
    // v4.6：参考书模式有书时加「参考书」后缀，避免与文风卡同名
    let title = if book_id.trim().is_empty() {
        if mode.is_reference() {
            format!("参考书 · {}", chrono::Local::now().format("%m-%d %H:%M"))
        } else {
            format!("文风 · {}", chrono::Local::now().format("%m-%d %H:%M"))
        }
    } else {
        let book_title = crate::storage::load_story_from(&dir, book_id)
            .map(|s| s.title)
            .unwrap_or_else(|_| "风格卡".to_string());
        if mode.is_reference() {
            format!("《{book_title}》参考书")
        } else {
            book_title
        }
    };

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
        match analyze_batch(&config, &dir, book_id, &title, i + 1, total, batch, mode, token).await {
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
    // v4.7.5：先留存批次人物档案，归并后按姓名去重并入，避免女主等重要人物被压缩掉
    let batch_character_lines = collect_batch_character_lines(&parts);

    /* ----- reduce：≤8 批一次归并；>8 批两层预归并 ----- */
    progress(0, "reduce");
    let value = if parts.len() == 1 {
        parts.remove(0)
    } else if parts.len() <= REDUCE_FAN_IN {
        reduce_or_merge(&config, &dir, book_id, &title, &parts, mode, token).await?
    } else {
        let groups = reduce_groups(parts, REDUCE_FAN_IN);
        let mut intermediates: Vec<serde_json::Value> = Vec::new();
        for (gi, group) in groups.iter().enumerate() {
            if token.is_cancelled() {
                return Err("STOPPED".into());
            }
            let v = reduce_or_merge(&config, &dir, book_id, &title, group, mode, token).await?;
            intermediates.push(v);
            let _ = gi; // 两层归并中第一层进度不单独广播（phase 已标 reduce）
        }
        reduce_or_merge(&config, &dir, book_id, &title, &intermediates, mode, token).await?
    };

    /* ----- 组装 + 落盘全局文风库 + 有书时自动挂载 ----- */
    let mut card = stylecard_from_value(&value);
    card.name = title;
    card.kind = if mode.is_reference() { "reference".into() } else { "style".into() };
    card.source = StyleCardSource { chars, batches: total };
    // v4.7.5：把批次里出现但归并结果漏掉的人物补回档案
    card.character_sheet = merge_character_sheet(&card.character_sheet, &batch_character_lines);
    // v4.7.4：归并后人物档案仍为空时，用已提炼的剧情/人物手法再补一次，避免空档案
    if mode.is_reference() && card.character_sheet.trim().is_empty() {
        match extract_character_sheet(&config, &dir, book_id, &card.name, &card, token).await {
            Ok(sheet) => card.character_sheet = sheet,
            Err(e) if e == "STOPPED" => return Err(e),
            Err(e) => eprintln!("自动补全人物档案失败：{e}"),
        }
    }
    // v4.7.11：模型返回根数组/空壳对象时，stylecard_from_value 会得到一张全空卡；
    // 直接报错让用户重试，避免把空卡写进参考书库（旧行为会静默保存）
    let empty = card.structure.trim().is_empty()
        && card.hooks.trim().is_empty()
        && card.characters.trim().is_empty()
        && card.prose.trim().is_empty()
        && card.samples.is_empty()
        && card.plot.trim().is_empty()
        && card.character_sheet.trim().is_empty()
        && card.world_setting.trim().is_empty()
        && card.outline.trim().is_empty();
    if empty {
        return Err("拆解结果为空：模型没有按 JSON 结构返回内容，请重试或更换模型".into());
    }
    // v4.5：统一落盘全局文风库（未开书也能保存与复用）
    let card = crate::storage::save_style_library_core(&dir, card)?;
    if skipped > 0 {
        eprintln!("拆书完成：{total} 批，跳过 {skipped} 批");
    }
    // 单一挂载：在书内拆书时新卡自动设为当前书籍的挂载卡（旧挂载被替换）
    if !book_id.trim().is_empty() {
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
    fn test_reference_mode_cap_and_parse() {
        assert_eq!(AnalyzeMode::from_str(None), AnalyzeMode::Style);
        assert_eq!(AnalyzeMode::from_str(Some("style")), AnalyzeMode::Style);
        assert_eq!(AnalyzeMode::from_str(Some("reference")), AnalyzeMode::Reference);
        assert_eq!(AnalyzeMode::Reference.max_chars(), MAX_REFERENCE_INPUT_CHARS);
        assert_eq!(AnalyzeMode::Style.max_chars(), MAX_INPUT_CHARS);
        let big = "字".repeat(MAX_REFERENCE_INPUT_CHARS + 5000);
        let clamped = clamp_input_to(&big, AnalyzeMode::Reference.max_chars());
        assert_eq!(clamped.chars().count(), MAX_REFERENCE_INPUT_CHARS);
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
        assert!(empty.plot.is_empty() && empty.outline.is_empty());
    }

    #[test]
    fn test_stylecard_from_value_reads_reference_fields() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"plot":"少年出山复仇","characterSheet":"林川：主角/坚韧","worldSetting":"灵气复苏","outline":"卷一立身 卷二争锋","structure":"三幕","prose":"短句"}"#,
        )
        .unwrap();
        let card = stylecard_from_value(&v);
        assert_eq!(card.plot, "少年出山复仇");
        assert_eq!(card.character_sheet, "林川：主角/坚韧");
        assert_eq!(card.world_setting, "灵气复苏");
        assert_eq!(card.outline, "卷一立身 卷二争锋");
    }

    #[test]
    fn test_stylecard_from_value_coerces_array_and_object_fields() {
        // v4.7.4：模型把人物档案输出成数组/对象时，不能再被 as_str() 丢掉
        let v = serde_json::json!({
            "characterSheet": ["孟奇：少林弟子，机敏警觉，目标查明身世", "江芷微：侠女，慷慨无私，与孟奇并肩"],
            "worldSetting": {"时代": "古代武侠", "势力": "少林、玉虚宫"}
        });
        let card = stylecard_from_value(&v);
        assert!(card.character_sheet.contains("孟奇：少林弟子"));
        assert!(card.character_sheet.contains("江芷微"));
        assert!(card.character_sheet.contains('\n'), "数组人物应逐行拼接");
        assert!(card.world_setting.contains("古代武侠") && card.world_setting.contains("势力"));
    }

    #[test]
    fn test_merge_character_sheet_keeps_female_lead_and_dedupes() {
        // v4.7.5：归并结果只保留少数主角时，批次里出现过的女主/配角要被补回且不重复
        let base = "孟奇｜主角/正义阵营｜寻找真相\n安国邪｜反派/邪恶阵营｜颠覆武林";
        let extra = vec![
            "顾小桑：女主，神秘少女，与孟奇有宿命牵绊".to_string(),
            "孟奇：少林弟子".to_string(),
            "主角孟奇：少年".to_string(),
            "1. 江芷微｜侠女｜行侠仗义".to_string(),
        ];
        let merged = merge_character_sheet(base, &extra);
        assert!(merged.contains("顾小桑"), "女主不能被漏掉");
        assert!(merged.contains("江芷微"), "编号前缀人物也要能识别");
        let mengqi_lines = merged
            .lines()
            .filter(|l| character_name(l).as_deref() == Some("孟奇"))
            .count();
        assert_eq!(mengqi_lines, 1, "同名人物不能重复");
        assert!(merged.contains("安国邪"), "原有档案要保留");
    }

    #[test]
    fn test_merge_parts_fallback_joins_batches() {
        // 归并 JSON 截断时：各批字段按顺序拼接，样章取前 3 条
        let parts = vec![
            serde_json::json!({"structure":"一","plot":"P1","characterSheet":"C1","samples":["s1"]}),
            serde_json::json!({"structure":"二","plot":"P2","characterSheet":"C2","samples":["s2","s3"]}),
        ];
        let v = merge_parts_fallback(&parts);
        assert_eq!(v["structure"].as_str().unwrap(), "一\n\n二");
        assert_eq!(v["plot"].as_str().unwrap(), "P1\n\nP2");
        assert_eq!(v["characterSheet"].as_str().unwrap(), "C1\n\nC2");
        assert_eq!(v["samples"].as_array().unwrap().len(), 3);
        // v4.7.4：数组字段也能拼接，不再变成空串
        let arr = merge_parts_fallback(&[serde_json::json!({"characterSheet": ["A：主角", "B：配角"]})]);
        assert_eq!(arr["characterSheet"].as_str().unwrap(), "A：主角\nB：配角");
        // 缺字段不 panic，得到空串
        let empty = merge_parts_fallback(&[serde_json::json!({})]);
        assert_eq!(empty["worldSetting"].as_str().unwrap(), "");
    }
}
