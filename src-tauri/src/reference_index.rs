//! v4.7：长书拆解——百万字级整本网文的「章节索引 + 按需检索」。
//!
//! 不做全书朗读：导入 txt/md 后按章节切分，逐章用便宜模型压缩成结构化索引
//! （摘要 / 人物 / 地点势力 / 事件 / 标签），落盘 data/reference-index/<id>/：
//! - meta.json       索引元信息（章数、进度、状态）
//! - chapters.jsonl  每章一行 RefChapterIndex（增量追加，可断点续跑）
//! - text/<idx>.txt  该章原文（检索命中时回读片段）
//!
//! 问答时用字二元组在索引字段上本地打分，取 Top 章回读原文片段再交给模型回答，
//! 上下文只有几千字，不随全书规模增长。
//!
//! 事件：refindex://progress { taskId, current, total }
//!       refindex://done     { taskId, meta }
//!       refindex://error    { taskId, error }

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::llm;
use crate::manuscript;
use crate::prompt::parse_llm_json;
use crate::state::{AppState, TokenGuard};
use crate::types::{count_words, RefAskResult, RefChapterIndex, RefIndexMeta, RefIndexPreview, RefSearchHit};

/// 单章送入索引模型的正文上限（字符）：章节开头已足够提炼本章信息
const CHAPTER_INPUT_MAX_CHARS: usize = 4000;
/// 问答回读的章节数
const ASK_TOP_K: usize = 6;
/// 每章回读原文的片段长度（字符）
const ASK_EXCERPT_CHARS: usize = 1200;
/// 全局问题（检索无命中）时均匀抽样的章节数
const SAMPLE_CHAPTERS: usize = 12;
/// 索引过程中每多少章落一次 meta
const META_SAVE_EVERY: usize = 10;
/// 提问长度上限
const MAX_QUESTION_CHARS: usize = 200;

/* ---------- 路径 ---------- */

pub fn index_root(data_dir: &Path) -> PathBuf {
    data_dir.join("reference-index")
}

fn index_dir(data_dir: &Path, id: &str) -> PathBuf {
    index_root(data_dir).join(id)
}

fn meta_path(data_dir: &Path, id: &str) -> PathBuf {
    index_dir(data_dir, id).join("meta.json")
}

fn chapters_path(data_dir: &Path, id: &str) -> PathBuf {
    index_dir(data_dir, id).join("chapters.jsonl")
}

fn text_path(data_dir: &Path, id: &str, idx: usize) -> PathBuf {
    index_dir(data_dir, id).join("text").join(format!("{idx}.txt"))
}

fn usage_path(data_dir: &Path, id: &str) -> PathBuf {
    index_dir(data_dir, id).join("usage.json")
}

/// 索引 id 只允许 `rx_` + 字母数字下划线，杜绝路径穿越
fn safe_id(id: &str) -> Result<&str, String> {
    let ok = id.starts_with("rx_")
        && id.len() > 3
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(id)
    } else {
        Err("非法的索引 ID".into())
    }
}

/* ---------- 读写 ---------- */

fn save_meta(data_dir: &Path, meta: &mut RefIndexMeta) -> Result<(), String> {
    meta.updated_at = chrono::Utc::now().to_rfc3339();
    let raw = serde_json::to_string_pretty(meta).map_err(|e| format!("序列化索引元信息失败：{e}"))?;
    crate::storage::atomic_write(&meta_path(data_dir, &meta.id), &raw)
}

fn load_meta(data_dir: &Path, id: &str) -> Option<RefIndexMeta> {
    let raw = fs::read_to_string(meta_path(data_dir, id)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn load_all_meta(data_dir: &Path) -> Vec<RefIndexMeta> {
    let mut list: Vec<RefIndexMeta> = fs::read_dir(index_root(data_dir))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let id = e.file_name().to_string_lossy().to_string();
                    load_meta(data_dir, &id)
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    list
}

/// 已索引章节（idx → 索引），坏行直接跳过（断点续跑容错）
fn load_chapters(data_dir: &Path, id: &str) -> HashMap<usize, RefChapterIndex> {
    let mut map = HashMap::new();
    if let Ok(raw) = fs::read_to_string(chapters_path(data_dir, id)) {
        for line in raw.lines() {
            if let Ok(ch) = serde_json::from_str::<RefChapterIndex>(line) {
                map.insert(ch.idx, ch);
            }
        }
    }
    map
}

fn append_chapter(data_dir: &Path, id: &str, ch: &RefChapterIndex) -> Result<(), String> {
    let line = serde_json::to_string(ch).map_err(|e| format!("序列化章节索引失败：{e}"))?;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(chapters_path(data_dir, id))
        .map_err(|e| format!("写入章节索引失败：{e}"))?;
    writeln!(f, "{line}").map_err(|e| format!("写入章节索引失败：{e}"))
}

fn find_by_source(data_dir: &Path, source_path: &str) -> Option<RefIndexMeta> {
    load_all_meta(data_dir)
        .into_iter()
        .find(|m| m.source_path == source_path)
}

/* ---------- 切章 ---------- */

#[derive(Debug, Clone)]
struct FlatChapter {
    volume: String,
    title: String,
    body: String,
    words: u64,
}

fn flatten(volumes: Vec<manuscript::VolumeDraft>) -> Vec<FlatChapter> {
    let mut out = Vec::new();
    for v in volumes {
        for c in v.chapters {
            let body = c.body.trim().to_string();
            if body.is_empty() {
                continue;
            }
            out.push(FlatChapter {
                volume: v.title.clone(),
                title: c.title.clone(),
                words: count_words(&body),
                body,
            });
        }
    }
    out
}

fn clamp_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

/* ---------- 索引 prompt ---------- */

fn chapter_prompt(
    book_title: &str,
    ch: &FlatChapter,
    idx: usize,
    total: usize,
) -> (String, String, u32) {
    let system = "你是资深网文编辑，擅长把单章压缩成可检索的索引。只输出一个 JSON 对象，禁止任何其他文字或代码块标记：\
{\"summary\":\"本章剧情摘要，120字以内，写清谁做了什么、结果如何\",\"characters\":[\"人物名：本章身份/关系与关键动作\"],\"places\":[\"地点或势力\"],\"events\":[\"关键事件，按发生顺序，每条20字内\"],\"tags\":[\"从 战斗/爽点/转折/日常/伏笔/感情线/升级 中选 1-3 个\"]}"
        .to_string();
    let user = format!(
        "书名《{book_title}》。第 {cur}/{total} 章（{volume} · {title}）：\n\n{body}",
        cur = idx + 1,
        volume = ch.volume,
        title = ch.title,
        body = clamp_chars(&ch.body, CHAPTER_INPUT_MAX_CHARS),
    );
    (system, user, 800)
}

fn str_list(v: &serde_json::Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .take(12)
                .collect()
        })
        .unwrap_or_default()
}

fn chapter_from_value(v: &serde_json::Value, ch: &FlatChapter, idx: usize) -> RefChapterIndex {
    RefChapterIndex {
        idx,
        volume: ch.volume.clone(),
        title: ch.title.clone(),
        words: ch.words,
        summary: v["summary"].as_str().unwrap_or("").trim().to_string(),
        characters: str_list(v, "characters"),
        places: str_list(v, "places"),
        events: str_list(v, "events"),
        tags: str_list(v, "tags"),
    }
}

/* ---------- 检索打分（字二元组，无外部依赖） ---------- */

fn is_ignored(c: char) -> bool {
    c.is_whitespace()
        || "，。！？；：、“”‘’（）《》【】「」…—,.!?;:\"'()[]{}<>·".contains(c)
}

fn normalize(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| !is_ignored(*c)).collect()
}

/// 查询词 → 去重后的字二元组（外加整串，兼顾英文/数字词）
fn query_terms(q: &str) -> Vec<String> {
    let norm = normalize(q);
    let chars: Vec<char> = norm.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut set: BTreeSet<String> = BTreeSet::new();
    if chars.len() == 1 {
        set.insert(norm.clone());
    }
    for w in chars.windows(2) {
        set.insert(w.iter().collect());
    }
    if chars.len() <= 8 {
        set.insert(norm);
    }
    set.into_iter().collect()
}

fn score_chapter(terms: &[String], ch: &RefChapterIndex) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let title = normalize(&ch.title);
    let characters = normalize(&ch.characters.join(" "));
    let places = normalize(&ch.places.join(" "));
    let events = normalize(&ch.events.join(" "));
    let summary = normalize(&ch.summary);
    let tags = normalize(&ch.tags.join(" "));
    let mut score = 0.0;
    let mut matched = 0usize;
    for t in terms {
        let mut hit = 0.0;
        hit += title.matches(t.as_str()).count() as f64 * 4.0;
        hit += characters.matches(t.as_str()).count() as f64 * 3.0;
        hit += places.matches(t.as_str()).count() as f64 * 2.0;
        hit += tags.matches(t.as_str()).count() as f64 * 1.5;
        hit += events.matches(t.as_str()).count() as f64 * 1.5;
        hit += summary.matches(t.as_str()).count() as f64;
        if hit > 0.0 {
            matched += 1;
            score += hit;
        }
    }
    score + (matched as f64 / terms.len() as f64) * 5.0
}

/// 命中位置前后截取原文片段（找不到命中词就取开头）
fn excerpt_around(text: &str, terms: &[String], max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut best: Option<usize> = None;
    for t in terms {
        let needle: Vec<char> = t.chars().collect();
        if needle.is_empty() || needle.len() > lower.len() {
            continue;
        }
        if let Some(pos) = (0..=lower.len() - needle.len())
            .find(|&i| lower[i..i + needle.len()] == needle[..])
        {
            best = Some(best.map_or(pos, |b| b.min(pos)));
        }
    }
    let pos = best.unwrap_or(0);
    let start = pos.saturating_sub(80);
    let end = (start + max_chars).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

fn ask_prompt(question: &str, excerpts: &[String]) -> (String, String, u32) {
    let system = "你是网文资料检索助手。只能依据给出的章节摘要与原文摘录回答，禁止编造或使用摘录之外的信息。\
回答要具体：点明人物、地点、关键事件与章节号；若摘录不足以回答，直接说明「索引中没有足够信息」。\
不要输出 JSON，不要罗列无关内容。"
        .to_string();
    let user = format!(
        "问题：{question}\n\n以下是按相关度召回的章节原文摘录：\n\n{}",
        excerpts.join("\n\n")
    );
    (system, user, 1500)
}

/* ---------- 命令 ---------- */

/// 建索引前的预检：识别书名、章数与总字数
#[tauri::command]
pub fn ref_index_preview(path: String) -> Result<RefIndexPreview, String> {
    let (_, volumes) = manuscript::read_and_split(&path)?;
    let mut total_chapters = 0u64;
    let mut total_words = 0u64;
    for v in &volumes {
        for c in &v.chapters {
            let body = c.body.trim();
            if body.is_empty() {
                continue;
            }
            total_chapters += 1;
            total_words += count_words(body);
        }
    }
    Ok(RefIndexPreview {
        title: manuscript::suggested_title(&path),
        total_chapters,
        total_words,
    })
}

/// 列出全部长书索引
#[tauri::command]
pub fn ref_index_list(state: State<'_, AppState>) -> Vec<RefIndexMeta> {
    load_all_meta(&state.data_dir())
}

/// 删除一本索引（连同原文缓存与用量记录）
#[tauri::command]
pub fn ref_index_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let id = safe_id(&id)?;
    let dir = index_dir(&state.data_dir(), id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("删除索引失败：{e}"))?;
    }
    Ok(())
}

/// 中止当前索引任务（已写入的章节保留，可续跑）
#[tauri::command]
pub fn ref_index_abort(state: State<'_, AppState>) {
    TokenGuard::cancel_slot(&state.refindex_token);
}

/// 开始建索引：同一来源文件已有未完成索引时自动续跑
#[tauri::command]
pub async fn ref_index_start(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    title: Option<String>,
) -> Result<RefIndexMeta, String> {
    let (text, volumes) = manuscript::read_and_split(&path)?;
    let chapters = flatten(volumes);
    if chapters.is_empty() {
        return Err("没有识别到正文内容".into());
    }
    llm::budget_guard(&state)?;
    let guard = TokenGuard::acquire(&state.refindex_token, "已有长书索引任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    let task_id = Uuid::new_v4().simple().to_string();

    let dir = state.data_dir();
    let mut meta = find_by_source(&dir, &path).unwrap_or_else(|| RefIndexMeta {
        id: format!("rx_{}", Uuid::new_v4().simple()),
        title: manuscript::suggested_title(&path),
        source_path: path.clone(),
        source_chars: 0,
        total_chapters: 0,
        indexed_chapters: 0,
        status: "indexing".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
    });
    if let Some(t) = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        meta.title = t;
    }
    meta.source_chars = text.chars().count() as u64;
    meta.total_chapters = chapters.len();
    meta.status = "indexing".into();
    fs::create_dir_all(index_dir(&dir, &meta.id).join("text"))
        .map_err(|e| format!("创建索引目录失败：{e}"))?;
    save_meta(&dir, &mut meta)?;

    let result = run_index(&app, &state, &mut meta, &chapters, &token, &task_id).await;
    finish(app, &dir, &mut meta, result, &task_id)
}

/// 续跑指定索引（来源路径取自 meta）
#[tauri::command]
pub async fn ref_index_resume(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<RefIndexMeta, String> {
    let dir = state.data_dir();
    let id = safe_id(&id)?.to_string();
    let meta = load_meta(&dir, &id).ok_or("索引不存在")?;
    if meta.status == "ready" && meta.indexed_chapters >= meta.total_chapters {
        return Ok(meta);
    }
    let (text, volumes) = manuscript::read_and_split(&meta.source_path)?;
    let chapters = flatten(volumes);
    if chapters.is_empty() {
        return Err("没有识别到正文内容".into());
    }
    llm::budget_guard(&state)?;
    let guard = TokenGuard::acquire(&state.refindex_token, "已有长书索引任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    let task_id = Uuid::new_v4().simple().to_string();

    let mut meta = meta;
    meta.source_chars = text.chars().count() as u64;
    meta.total_chapters = chapters.len();
    meta.status = "indexing".into();
    save_meta(&dir, &mut meta)?;

    let result = run_index(&app, &state, &mut meta, &chapters, &token, &task_id).await;
    finish(app, &dir, &mut meta, result, &task_id)
}

fn finish(
    app: AppHandle,
    dir: &Path,
    meta: &mut RefIndexMeta,
    result: Result<(), String>,
    task_id: &str,
) -> Result<RefIndexMeta, String> {
    match result {
        Ok(()) => {
            meta.status = "ready".into();
            let _ = save_meta(dir, meta);
            let _ = app.emit(
                "refindex://done",
                serde_json::json!({ "taskId": task_id, "meta": meta }),
            );
            Ok(meta.clone())
        }
        Err(err) if err == "STOPPED" => {
            meta.status = "stopped".into();
            let _ = save_meta(dir, meta);
            let _ = app.emit(
                "refindex://done",
                serde_json::json!({ "taskId": task_id, "meta": meta }),
            );
            Ok(meta.clone())
        }
        Err(err) => {
            meta.status = "stopped".into();
            let _ = save_meta(dir, meta);
            let _ = app.emit(
                "refindex://error",
                serde_json::json!({ "taskId": task_id, "error": err }),
            );
            Err(err)
        }
    }
}

async fn run_index(
    app: &AppHandle,
    state: &State<'_, AppState>,
    meta: &mut RefIndexMeta,
    chapters: &[FlatChapter],
    token: &CancellationToken,
    task_id: &str,
) -> Result<(), String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let existing = load_chapters(&dir, &meta.id);
    meta.indexed_chapters = existing.len();
    let mut indexed = existing.len();
    let usage_file = usage_path(&dir, &meta.id);
    let total = chapters.len();
    let mut since_save = 0usize;

    let _ = app.emit(
        "refindex://progress",
        serde_json::json!({ "taskId": task_id, "current": meta.indexed_chapters, "total": total }),
    );

    for (idx, ch) in chapters.iter().enumerate() {
        if existing.contains_key(&idx) {
            continue;
        }
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        // 长任务跑很久：每 20 章复查一次月度预算，避免超支到最后才发现
        if idx % 20 == 0 {
            llm::budget_guard(state)?;
        }
        let (system, user, max_tokens) = chapter_prompt(&meta.title, ch, idx, total);
        let usage = llm::UsageCtx::at_file(usage_file.clone(), "ref_chapter", Some(idx as u32));
        let mut value = None;
        for attempt in 0..2 {
            if token.is_cancelled() {
                return Err("STOPPED".into());
            }
            match llm::call_model(&config, &system, &user, max_tokens, Some(token), Some(&usage)).await {
                Ok(out) => {
                    if let Some(v) = parse_llm_json(&out) {
                        value = Some(v);
                        break;
                    }
                    if attempt == 0 {
                        eprintln!("长书索引第 {idx} 章输出无法解析，重试一次");
                    }
                }
                Err(e) if e == "STOPPED" => return Err("STOPPED".into()),
                Err(e) => {
                    if attempt == 0 {
                        eprintln!("长书索引第 {idx} 章调用失败，重试一次：{e}");
                    }
                }
            }
        }
        let Some(v) = value else {
            eprintln!("长书索引第 {idx} 章跳过（无法解析）");
            continue;
        };
        let item = chapter_from_value(&v, ch, idx);
        fs::write(text_path(&dir, &meta.id, idx), &ch.body)
            .map_err(|e| format!("写入章节原文失败：{e}"))?;
        append_chapter(&dir, &meta.id, &item)?;
        indexed += 1;
        meta.indexed_chapters = indexed;
        since_save += 1;
        if since_save >= META_SAVE_EVERY {
            save_meta(&dir, meta)?;
            since_save = 0;
        }
        let _ = app.emit(
            "refindex://progress",
            serde_json::json!({
                "taskId": task_id,
                "current": meta.indexed_chapters,
                "total": total,
            }),
        );
    }
    save_meta(&dir, meta)?;
    Ok(())
}

/// 按需检索问答：本地打分召回 Top 章 → 回读原文片段 → 模型回答（带引用）
#[tauri::command]
pub async fn ref_index_ask(
    state: State<'_, AppState>,
    id: String,
    question: String,
) -> Result<RefAskResult, String> {
    let dir = state.data_dir();
    let id = safe_id(&id)?.to_string();
    load_meta(&dir, &id).ok_or("索引不存在")?;
    let question = clamp_chars(question.trim(), MAX_QUESTION_CHARS);
    if question.trim().is_empty() {
        return Err("问题为空".into());
    }
    let chapters = load_chapters(&dir, &id);
    if chapters.is_empty() {
        return Err("这本书还没有索引，请先建索引".into());
    }
    let terms = query_terms(&question);
    let mut scored: Vec<(f64, &RefChapterIndex)> = chapters
        .values()
        .map(|c| (score_chapter(&terms, c), c))
        .filter(|(s, _)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(ASK_TOP_K);

    // 命中为空：多半是「全书剧情主线 / 结构 / 主角人设」这类全局问题——改成均匀抽样章节摘要作答
    let (picked, summary_only): (Vec<&RefChapterIndex>, bool) = if scored.is_empty() {
        let mut all: Vec<&RefChapterIndex> = chapters.values().collect();
        all.sort_by_key(|c| c.idx);
        let step = (all.len() / SAMPLE_CHAPTERS).max(1);
        let mut sampled: Vec<&RefChapterIndex> = all.iter().step_by(step).take(SAMPLE_CHAPTERS).copied().collect();
        if let Some(last) = all.last() {
            if sampled.last().map(|c| c.idx) != Some(last.idx) {
                sampled.push(last);
            }
        }
        (sampled, true)
    } else {
        (scored.iter().map(|(_, c)| *c).collect(), false)
    };
    if picked.is_empty() {
        return Ok(RefAskResult {
            answer: "索引里还没有可用的章节。".into(),
            hits: Vec::new(),
        });
    }

    let mut hits = Vec::new();
    let mut excerpts = Vec::new();
    for ch in &picked {
        if summary_only {
            // 摘要抽样：索引摘要本身就是全书梗概，足够回答结构/主线类问题
            hits.push(RefSearchHit {
                idx: ch.idx,
                volume: ch.volume.clone(),
                title: ch.title.clone(),
                score: 0.0,
                snippet: ch.summary.clone(),
            });
            excerpts.push(format!(
                "【第 {} 章 {}（{}）】摘要：{}",
                ch.idx + 1,
                ch.title,
                ch.volume,
                ch.summary
            ));
            continue;
        }
        let text = fs::read_to_string(text_path(&dir, &id, ch.idx)).unwrap_or_default();
        let excerpt = excerpt_around(&text, &terms, ASK_EXCERPT_CHARS);
        hits.push(RefSearchHit {
            idx: ch.idx,
            volume: ch.volume.clone(),
            title: ch.title.clone(),
            score: (scored
                .iter()
                .find(|(_, c)| c.idx == ch.idx)
                .map(|(s, _)| *s)
                .unwrap_or(0.0)
                * 10.0)
                .round()
                / 10.0,
            snippet: excerpt.clone(),
        });
        excerpts.push(format!(
            "【第 {} 章 {}（{}）】\n{}",
            ch.idx + 1,
            ch.title,
            ch.volume,
            excerpt
        ));
    }

    let config = llm::load_config_file(&state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let (system, user, max_tokens) = ask_prompt(&question, &excerpts);
    let usage = llm::UsageCtx::at_file(usage_path(&dir, &id), "ref_ask", None);
    let answer = llm::call_model(&config, &system, &user, max_tokens, None, Some(&usage)).await?;
    Ok(RefAskResult {
        answer: answer.trim().to_string(),
        hits,
    })
}

/// 回读某章原文（前端点击引用时展示）
#[tauri::command]
pub fn ref_index_chapter(state: State<'_, AppState>, id: String, idx: usize) -> Result<String, String> {
    let dir = state.data_dir();
    let id = safe_id(&id)?;
    fs::read_to_string(text_path(&dir, id, idx)).map_err(|e| format!("读取章节原文失败：{e}"))
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(idx: usize, title: &str, summary: &str, characters: &[&str]) -> RefChapterIndex {
        RefChapterIndex {
            idx,
            volume: "第一卷".into(),
            title: title.into(),
            words: 3000,
            summary: summary.into(),
            characters: characters.iter().map(|s| s.to_string()).collect(),
            places: vec!["青云宗".into()],
            events: vec!["拜师".into()],
            tags: vec!["日常".into()],
        }
    }

    #[test]
    fn query_terms_keeps_name_bigram() {
        let terms = query_terms("林轩的师父是谁？");
        assert!(terms.contains(&"林轩".to_string()));
        assert!(!terms.is_empty());
    }

    #[test]
    fn scoring_prefers_matching_character() {
        let terms = query_terms("林轩");
        let hit = chapter(1, "拜师", "林轩拜入青云宗", &["林轩：主角"]);
        let miss = chapter(2, "下山", "苏婉独自下山", &["苏婉：师妹"]);
        assert!(score_chapter(&terms, &hit) > score_chapter(&terms, &miss));
        assert_eq!(score_chapter(&terms, &miss), 0.0);
    }

    #[test]
    fn excerpt_centers_on_term() {
        let text = format!("{}林轩跪在殿前，郑重叩首。{}", "前".repeat(300), "后".repeat(300));
        let out = excerpt_around(&text, &query_terms("林轩"), 200);
        assert!(out.contains("林轩"), "片段应包含命中词");
        assert!(out.starts_with('…') && out.ends_with('…'), "应带省略标记");
        assert!(out.chars().count() <= 202);
    }

    #[test]
    fn flatten_skips_empty_chapters() {
        let volumes = vec![manuscript::VolumeDraft {
            title: "第一卷".into(),
            chapters: vec![
                manuscript::ChapterDraft { title: "空章".into(), body: "   ".into() },
                manuscript::ChapterDraft { title: "有内容".into(), body: "正文内容".into() },
            ],
        }];
        let flat = flatten(volumes);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].title, "有内容");
    }

    #[test]
    fn safe_id_rejects_traversal() {
        assert!(safe_id("rx_abc123").is_ok());
        assert!(safe_id("../evil").is_err());
        assert!(safe_id("rx_").is_err());
    }
}
