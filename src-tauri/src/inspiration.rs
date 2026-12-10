//! v2.8 灵感模式：从一段模糊想法到一本可逐章生成的书
//! 流程：想法 → interview_generate（澄清问题，失败降级保底六问）→ blueprint_generate
//! （分区分批：核心设定 → 世界观 → 卷概要 → 章细纲 20 章/批）→ blueprint_create_book（暂存目录 + rename 原子成书）
//! 约定：
//! - 草稿单槽 data/blueprints.json（WRITE_LOCK + atomic_write；缺文件/损坏回落 None）
//! - 用量归账伪书槽 novels/_inspiration/usage.json（stage=inspiration，list_books 天然跳过）
//! - 取消令牌 state.inspiration_token（访谈与蓝图共用，互斥）；取消错误统一 "STOPPED"
//! - 进度事件 inspiration://progress {stage, message, region, total}
//! - 蓝图 → Story 映射见 blueprint_to_story（灵感书与手动书在 Story 层完全同构）

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::llm;
use crate::prompt;
use crate::state::AppState;
use crate::storage;
use crate::types::{
    Blueprint, BlueprintCard, BlueprintChapter, BlueprintVolume, BlueprintWorldEntry, CardField,
    ChapterMeta, DraftStore, FollowupResult, InspirationDraft, InterviewQuestion, InterviewResult,
    KnowledgeItem, MemoryEntry, OutlineItem, SettingCard, Story, StorySeed, StyleCardListItem,
    StyleCardRef, Volume, WorldEntry, WorldMeta, WorldRef, ID_STAGE_ANSWERED, ID_STAGE_BLUEPRINTED,
    ID_STAGE_THINKING, WE_CHARACTER, WE_FACTION, WE_LOCATION, WE_MISC, WE_RULE,
};

/// 每批章细纲条数（10 章/批：20 章时输出易被 max_tokens 截断，JSON 收不齐导致整批降级为占位）
pub const CHAPTER_BATCH: u32 = 10;
/// 章细纲单批输出上限（10 章 ≈ 1500~2500 token 正文 + JSON 结构，4000 留足余量；
/// 仍被截断时 gen_chapter_batches 会自动二分区间重试，而不是整批占位）
pub const CHAPTER_TOKENS: u32 = 4000;
/// 单卷章数上限（约 75 万字；超出提示拆多卷为 P1-5）
pub const CHAPTER_COUNT_MAX: u32 = 300;
/// 单卷章数下限
pub const CHAPTER_COUNT_MIN: u32 = 20;
/// 每章目标字数（换算基准）
pub const WORDS_PER_CHAPTER: u32 = 2500;
/// v3.0：进入多卷模式的总字数阈值（> 75 万才拆卷，≤ 75 万保持单卷行为）
pub const VOLUME_MULTI_THRESHOLD: u32 = 750_000;
/// v3.0：单卷目标字数上限（约 240 章，留足余量）
pub const VOLUME_WORDS_MAX: u32 = 600_000;
/// v3.0：卷规划一次生成所有卷梗概的输出预算
pub const VOLUME_PLAN_TOKENS: u32 = 3000;
/// 章末钩子类型枚举（对齐 HooksConfig 注释）
pub const HOOK_TYPES: [&str; 4] = ["悬念反转", "危机", "谜团", "情绪爆点"];
/// 世界观条目 kind 枚举（对齐 WE_*）
const WORLD_KINDS: [&str; 5] = [WE_CHARACTER, WE_FACTION, WE_LOCATION, WE_RULE, WE_MISC];
/// 设定卡 kind 枚举
const CARD_KINDS: [&str; 3] = ["character", "world", "plot"];
/// 灵感用量伪书槽（list_books 因无 story.json 天然跳过）
const INSPIRATION_BOOK: &str = "_inspiration";
/// 灵感用量 stage
const INSPIRATION_STAGE: &str = "inspiration";
/// 失败批占位要点文案
const PLACEHOLDER_SUMMARY: &str = "（生成失败，点击编辑补充要点）";
/// v2.9：追问轮次上限（后端强制拒绝第 3 轮）
pub const FOLLOWUP_ROUNDS_MAX: u32 = 2;
/// v2.9：追问每轮最少题数（有效题 <2 视为解析失败 → 降级）
pub const FOLLOWUP_MIN: usize = 2;
/// v2.9：追问每轮最多题数
pub const FOLLOWUP_MAX: usize = 4;
/// v2.9：多草稿上限
pub const DRAFT_MAX: usize = 10;
/// v2.9：资产摘要截断字数（风格卡 structure/prose）
const ASSET_TRUNC: usize = 400;
/// v4.7.4：参考书人设注入上限（人物档案/剧情素材）
const ASSET_CHAR_TRUNC: usize = 800;

/* ---------- 纯函数：字数换算 ---------- */

/// 字数预期 → 章节数：clamp(ceil(words/2500), 20, 300)
pub fn words_to_chapters(words: u32) -> u32 {
    let n = (words as f64 / WORDS_PER_CHAPTER as f64).ceil() as u32;
    n.clamp(CHAPTER_COUNT_MIN, CHAPTER_COUNT_MAX)
}

/// v3.0：总字数 → 卷数。≤ 75 万单卷；> 75 万按每卷 ≤ 60 万向上取整
pub fn volume_count_for_words(total: u32) -> usize {
    if total <= VOLUME_MULTI_THRESHOLD {
        1
    } else {
        // 用除法+余数避免 total + 599999 在 u32 上溢出
        let n = total / VOLUME_WORDS_MAX;
        (n + u32::from(total % VOLUME_WORDS_MAX != 0)) as usize
    }
}

/// v3.0：总字数 → 各卷目标字数（均分，余数按卷序逐一 +1；单卷直接返回总量）
pub fn split_volume_words(total: u32) -> Vec<u32> {
    let n = volume_count_for_words(total);
    if n <= 1 {
        return vec![total.max(1)];
    }
    let n = n as u32;
    let base = total / n;
    let rem = total % n;
    (0..n)
        .map(|i| base + if i < rem { 1 } else { 0 })
        .collect()
}

/// 从答案文本解析字数："20 万"/"50万" → 200000/500000；"200000" → 200000；无法解析 → 0
pub fn parse_word_target(text: &str) -> u32 {
    let t: String = text.chars().filter(|c| !matches!(c, ',' | '，' | ' ')).collect();
    let nums: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let n: f64 = nums.parse().unwrap_or(0.0);
    if t.contains('万') {
        (n * 10000.0) as u32
    } else {
        n as u32
    }
}

/// 字数预期取值优先级：blueprint.wordTarget > 访谈字数题答案 > 默认 20 万
pub fn resolve_word_target(draft: &InspirationDraft) -> u32 {
    if let Some(bp) = &draft.blueprint {
        if bp.word_target > 0 {
            return bp.word_target;
        }
    }
    for (i, q) in draft.questions.iter().enumerate() {
        if q.dimension == "length" {
            if let Some(a) = draft.answers.get(i) {
                let n = parse_word_target(a);
                if n > 0 {
                    return n;
                }
            }
        }
    }
    200_000
}

/* ---------- 纯函数：保底六问 ---------- */

/// 固定保底问题集（类型/主角/主角目标/爽点/字数/世界观要点）：
/// LLM 两次输出均不可解析时降级使用，流程不中断
pub fn fallback_questions() -> Vec<InterviewQuestion> {
    let mk = |dimension: &str, text: &str, kind: &str, options: &[&str], required: bool| InterviewQuestion {
        id: uuid::Uuid::new_v4().to_string(),
        text: text.to_string(),
        kind: kind.to_string(),
        options: options.iter().map(|s| s.to_string()).collect(),
        required,
        dimension: dimension.to_string(),
    };
    vec![
        mk("genre", "这本书是什么类型题材？", "single",
            &["末世种田", "都市异能", "玄幻修仙", "历史架空", "悬疑推理", "科幻星际"], true),
        mk("protagonist", "主角是谁？（身份/职业/性格）", "text", &[], true),
        mk("goal", "主角的核心目标是什么？", "text", &[], true),
        mk("hook", "你偏好哪种爽点节奏？", "single",
            &["打脸反转", "升级变强", "经营致富", "解谜探秘", "情感治愈"], false),
        mk("length", "预计写多少字？", "single",
            &["10 万", "20 万", "30 万", "50 万"], true),
        mk("world", "世界观有什么要点？（可留空）", "text", &[], false),
    ]
}

/// 字数题默认推荐选项（LLM 漏给选项时兜底）
const LENGTH_OPTIONS: [&str; 4] = ["10 万", "20 万", "30 万", "50 万"];

/// 问题数 clamp 到 5~10：超 10 截断；不足 5 按缺失维度补保底问题；
/// 同时规范化 kind 与 length 题选项
pub fn clamp_questions(mut qs: Vec<InterviewQuestion>) -> Vec<InterviewQuestion> {
    for q in qs.iter_mut() {
        if !matches!(q.kind.as_str(), "single" | "multi" | "text") {
            q.kind = "text".into();
        }
        if (q.kind == "single" || q.kind == "multi") && q.options.is_empty() {
            q.kind = "text".into();
        }
        if q.dimension == "length" && q.options.is_empty() {
            q.options = LENGTH_OPTIONS.iter().map(|s| s.to_string()).collect();
        }
        if q.text.trim().is_empty() {
            q.text = "请补充这个问题的关键信息".into();
        }
    }
    if qs.len() > 10 {
        // 截断到 10：字数维度题（P0 必答维度）被截掉时优先保留
        if let Some(pos) = qs.iter().position(|q| q.dimension == "length") {
            if pos >= 10 {
                let length_q = qs.remove(pos);
                qs.truncate(9);
                qs.push(length_q);
                return qs;
            }
        }
        qs.truncate(10);
        return qs;
    }
    if qs.len() < 5 {
        let have: Vec<String> = qs.iter().map(|q| q.dimension.clone()).collect();
        for f in fallback_questions() {
            if qs.len() >= 5 {
                break;
            }
            if !have.iter().any(|d| d == &f.dimension) {
                qs.push(f);
            }
        }
        // 极端情况（维度全被占用）仍不足 5 → 复制保底题补足
        let mut i = 0;
        while qs.len() < 5 && i < fallback_questions().len() {
            let mut f = fallback_questions()[i].clone();
            f.id = uuid::Uuid::new_v4().to_string();
            qs.push(f);
            i += 1;
        }
    }
    qs
}

/// v2.9：追问题 clamp（纯函数）：
/// ① 过滤空 text 与 dimension=length 题（字数题不追问）；② 题目文本 trim 后与既有题及本批内去重；
/// ③ kind 非法/选择题无选项归一为 text；④ 追问题一律非必答（required=false，用户可不答直接生成蓝图）；
/// ⑤ id 全部由 Rust 重新生成；⑥ clamp 到 ≤4；有效题 <2 视为解析失败（返回 None → 触发降级）
pub fn clamp_followup(
    existing: &[InterviewQuestion],
    raw: Vec<InterviewQuestion>,
) -> Option<Vec<InterviewQuestion>> {
    let mut seen: Vec<String> = existing.iter().map(|q| q.text.trim().to_string()).collect();
    let mut out = Vec::new();
    for mut q in raw {
        let text = q.text.trim().to_string();
        if text.is_empty() || q.dimension == "length" {
            continue;
        }
        if seen.iter().any(|s| *s == text) {
            continue;
        }
        if !matches!(q.kind.as_str(), "single" | "multi" | "text") {
            q.kind = "text".into();
        }
        if (q.kind == "single" || q.kind == "multi") && q.options.is_empty() {
            q.kind = "text".into();
        }
        q.text = text;
        q.required = false;
        q.id = uuid::Uuid::new_v4().to_string();
        seen.push(q.text.clone());
        out.push(q);
        if out.len() >= FOLLOWUP_MAX {
            break;
        }
    }
    (out.len() >= FOLLOWUP_MIN).then_some(out)
}

/* ---------- 纯函数：LLM 输出解析 ---------- */

fn str_field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").trim().to_string()
}

fn opt_field(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn str_array(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// 解析访谈问题数组（questions 为空/缺字段返回 None → 触发重试/降级）
/// v4.7.11：GLM 等模型常直接输出根数组而非 {"questions":[...]}，两种都接受；
/// 同时兼容 text/question/title 三种题干字段名。
fn parse_questions(v: &Value) -> Option<Vec<InterviewQuestion>> {
    let arr = v["questions"]
        .as_array()
        .or_else(|| v.as_array())
        .or_else(|| v["data"].as_array())?;
    let qs: Vec<InterviewQuestion> = arr
        .iter()
        .filter_map(|it| {
            let text = ["text", "question", "title"]
                .iter()
                .find_map(|k| it[k].as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())?;
            Some(InterviewQuestion {
                id: uuid::Uuid::new_v4().to_string(),
                text,
                kind: str_field(it, "kind"),
                options: str_array(it, "options"),
                required: it["required"].as_bool().unwrap_or(false),
                dimension: str_field(it, "dimension"),
            })
        })
        .collect();
    (!qs.is_empty()).then_some(qs)
}

/// 核心区语义有效性（纯判定，供 call_and_parse 校验回调复用；parse_core 同源）
fn core_has_content(v: &Value) -> bool {
    let has_cards = v["cards"]
        .as_array()
        .map(|a| a.iter().any(|c| !str_field(c, "title").is_empty()))
        .unwrap_or(false);
    !str_field(v, "constitution").is_empty() || has_cards
}

/// 世界观区语义有效性（v2.9 收紧）：必须给出 entries 数组（允许空数组=故意留空该区）；
/// 非空数组还要求至少 1 条带标题——全空壳条目同样判无效，避免"结构合法但内容全丢"地清空该区
fn world_has_entries(v: &Value) -> bool {
    match v["entries"].as_array() {
        Some(arr) => arr.is_empty() || arr.iter().any(|e| !str_field(e, "title").is_empty()),
        None => false,
    }
}

/// 分卷区语义有效性（v2.9 收紧）：卷名与卷梗概必须非空，避免空对象静默清空卷区
fn volume_has_content(v: &Value) -> bool {
    !str_field(v, "volumeTitle").is_empty() && !str_field(v, "volumeSummary").is_empty()
}

/// 解析核心设定区（调用 A）；产出可用即返回 true（title 允许空，由调用方回落）
fn parse_core(v: &Value, bp: &mut Blueprint) -> bool {
    let cards: Vec<BlueprintCard> = v["cards"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| !str_field(c, "title").is_empty())
                .map(|c| {
                    let kind = str_field(c, "kind");
                    BlueprintCard {
                        kind: if CARD_KINDS.contains(&kind.as_str()) { kind } else { "world".into() },
                        title: str_field(c, "title"),
                        aliases: str_array(c, "aliases"),
                        fields: c["fields"]
                            .as_array()
                            .map(|fs| {
                                fs.iter()
                                    .filter_map(|f| {
                                        let label = str_field(f, "label");
                                        let value = str_field(f, "value");
                                        (!label.is_empty() || !value.is_empty())
                                            .then(|| CardField { label, value })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        notes: opt_field(c, "notes"),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let has_content = core_has_content(v);
    if !has_content {
        return false;
    }
    bp.title = str_field(v, "title");
    bp.genre = str_field(v, "genre");
    bp.premise = str_field(v, "premise");
    bp.protagonist = str_field(v, "protagonist");
    bp.conflict = str_field(v, "conflict");
    bp.tone = str_field(v, "tone");
    bp.world_brief = str_field(v, "worldBrief");
    bp.constitution = str_field(v, "constitution");
    bp.cards = cards;
    true
}

/// 解析世界观区（调用 B）
fn parse_world_entries(v: &Value) -> Vec<BlueprintWorldEntry> {
    v["entries"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| !str_field(e, "title").is_empty())
                .map(|e| {
                    let kind = str_field(e, "kind");
                    BlueprintWorldEntry {
                        kind: if WORLD_KINDS.contains(&kind.as_str()) { kind } else { WE_MISC.into() },
                        title: str_field(e, "title"),
                        aliases: str_array(e, "aliases"),
                        content: str_field(e, "content"),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 解析章细纲批（hookType 校验为四枚举，非法置 None）
fn parse_chapter_batch(v: &Value, start: u32, end: u32) -> Vec<BlueprintChapter> {
    let arr = match v["chapters"].as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    arr.iter()
        .filter(|c| !str_field(c, "title").is_empty())
        .map(|c| {
            let hook = str_field(c, "hookType");
            BlueprintChapter {
                title: str_field(c, "title"),
                summary: str_field(c, "summary"),
                hook_type: if HOOK_TYPES.contains(&hook.as_str()) { Some(hook) } else { None },
                placeholder: false,
            }
        })
        .take((end - start + 1) as usize)
        .collect()
}

/// 失败批占位降级：保证「条数≥1、每条含标题与要点」恒成立。
/// `chapter_offset` = 本卷之前所有卷的章节数，标题用全书连续编号
pub fn placeholder_chapters(start: u32, end: u32, chapter_offset: u32) -> Vec<BlueprintChapter> {
    (start..=end)
        .map(|i| BlueprintChapter {
            title: format!("第 {} 章", chapter_offset + i + 1),
            summary: PLACEHOLDER_SUMMARY.to_string(),
            hook_type: None,
            placeholder: true,
        })
        .collect()
}

/* ---------- 纯函数：校验与映射（本轮核心契约） ---------- */

/// 成书前校验（前端提交前后端各校验一次）
pub fn validate_blueprint(bp: &Blueprint) -> Result<(), String> {
    if bp.title.trim().is_empty() {
        return Err("书名不能为空，请先填写书名".into());
    }
    if bp.chapters.is_empty() {
        return Err("章节细纲不能为空".into());
    }
    for (i, c) in bp.chapters.iter().enumerate() {
        if c.placeholder {
            return Err(format!("第 {} 章仍是占位章纲，请先生成本卷章纲或手动补充要点后再创建", i + 1));
        }
        if c.title.trim().is_empty() || c.summary.trim().is_empty() {
            return Err(format!("第 {} 章缺少标题或要点，请补全后再创建", i + 1));
        }
    }
    Ok(())
}

/// 蓝图 → Story（纯函数，无 IO）。灵感书与手动书在 Story 层完全同构：
/// constitution 全文直填；cards 第一张主角卡 alwaysInject=true 其余 None；
/// worldEntries → knowledge（区留空则不建任何条目）；chapters → outline + volumes[0].chapters
/// 双写互链（OutlineItem.chapterId 与 ChapterMeta.id 互指，第 1 章开箱即跑）；
/// seed 六字段直填（seed.world 取 worldBrief）。
pub fn blueprint_to_story(bp: &Blueprint, book_id: &str) -> Story {
    let now = chrono::Utc::now().to_rfc3339();
    let mut story = Story::default();
    story.id = book_id.to_string();
    story.title = bp.title.trim().to_string();
    story.created_at = now.clone();
    story.updated_at = now.clone();
    story.constitution = bp.constitution.clone();

    // cards：id Rust 生成；第一张主角卡 alwaysInject=true
    story.cards = bp
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let kind = if CARD_KINDS.contains(&c.kind.as_str()) { c.kind.clone() } else { "world".into() };
            SettingCard {
                id: uuid::Uuid::new_v4().to_string(),
                kind,
                title: c.title.trim().to_string(),
                aliases: c.aliases.clone(),
                fields: c.fields.clone(),
                notes: c.notes.clone(),
                always_inject: if i == 0 && c.kind == "character" { Some(true) } else { None },
                updated_at: now.clone(),
                derived_from: None,
                world_source_name: None,
            }
        })
        .collect();

    // worldEntries → knowledge（留空不建条目）
    story.knowledge = bp
        .world_entries
        .iter()
        .filter(|e| !e.title.trim().is_empty())
        .map(|e| {
            let kind = if WORLD_KINDS.contains(&e.kind.as_str()) { e.kind.clone() } else { WE_MISC.into() };
            KnowledgeItem {
                id: uuid::Uuid::new_v4().to_string(),
                title: e.title.trim().to_string(),
                aliases: e.aliases.clone(),
                content: format!("【{}】{}", kind, e.content),
                pinned: Some(false),
                updated_at: now.clone(),
            }
        })
        .collect();

    // seed 六字段直填
    story.seed = Some(StorySeed {
        title: bp.title.trim().to_string(),
        genre: bp.genre.clone(),
        premise: bp.premise.clone(),
        protagonist: bp.protagonist.clone(),
        world: bp.world_brief.clone(),
        conflict: bp.conflict.clone(),
        tone: bp.tone.clone(),
    });

    // v3.2：故事圣经 + 全书大纲（单卷模式下全书大纲即卷梗概）
    story.bible = crate::types::StoryBible {
        logline: bp.premise.trim().to_string(),
        theme: String::new(),
        tone: bp.tone.trim().to_string(),
        protagonist_arc: bp.protagonist.trim().to_string(),
        world_rules: bp.world_brief.trim().to_string(),
        main_conflict: bp.conflict.trim().to_string(),
        taboo: String::new(),
        notes: String::new(),
    };
    story.book_outline = bp.volume_summary.trim().to_string();

    // 单卷 + 章细纲：outline 与 ChapterMeta 双写互链
    let mut chapters: Vec<ChapterMeta> = Vec::new();
    for c in &bp.chapters {
        let chapter_id = uuid::Uuid::new_v4().to_string();
        story.outline.push(OutlineItem {
            id: uuid::Uuid::new_v4().to_string(),
            title: c.title.trim().to_string(),
            summary: c.summary.trim().to_string(),
            chapter_id: Some(chapter_id.clone()),
            // 映射层兜底归一：非法钩子类型（手改数据）置 None，流水线按默认处理
            hook_type: c
                .hook_type
                .as_deref()
                .filter(|h| HOOK_TYPES.contains(h))
                .map(|h| h.to_string()),
            tension_target: None,
        });
        chapters.push(ChapterMeta {
            id: chapter_id,
            title: c.title.trim().to_string(),
            word_count: 0,
            updated_at: now.clone(),
            summary: None,
            hook: None,
            hooks: vec![],
            tension_target: None,
            draft: None,
        });
    }
    let volume_id = uuid::Uuid::new_v4().to_string();
    let volume_title = if bp.volume_title.trim().is_empty() { "第一卷".to_string() } else { bp.volume_title.trim().to_string() };
    // v3.1：卷梗概直接进书 → 分层记忆的「本卷摘要」，开书即有上下文，无需等流水线生成
    if !bp.volume_summary.trim().is_empty() {
        story.memory.vol_summaries.push(MemoryEntry {
            key: volume_id.clone(),
            text: bp.volume_summary.trim().to_string(),
        });
    }
    story.volumes = vec![Volume {
        id: volume_id,
        title: volume_title,
        chapters,
        // v3.2：三级大纲第二级——本卷大纲直接用卷梗概初始化
        outline: bp.volume_summary.trim().to_string(),
    }];
    story
}

/// v3.0：多卷成书校验——书名取 core；各卷必须有章细纲
pub fn validate_blueprint_set(core: &Blueprint, volumes: &[BlueprintVolume]) -> Result<(), String> {
    if core.title.trim().is_empty() {
        return Err("书名不能为空，请先填写书名".into());
    }
    if volumes.is_empty() {
        return validate_blueprint(core);
    }
    for (vi, v) in volumes.iter().enumerate() {
        if v.blueprint.chapters.is_empty() {
            return Err(format!("第 {} 卷章节细纲不能为空", vi + 1));
        }
        for (ci, c) in v.blueprint.chapters.iter().enumerate() {
            if c.placeholder {
                return Err(format!(
                    "第 {} 卷第 {} 章仍是占位章纲，请先生成本卷章纲或手动补充要点后再创建",
                    vi + 1,
                    ci + 1
                ));
            }
            if c.title.trim().is_empty() || c.summary.trim().is_empty() {
                return Err(format!("第 {} 卷第 {} 章缺少标题或要点，请补全后再创建", vi + 1, ci + 1));
            }
        }
    }
    Ok(())
}

/// v3.0：将 core 的共享字段（书名/设定/卡片/世界观/宪法）同步进卷蓝图副本。
/// volumes 为空时等价于旧单卷映射。
pub fn blueprint_set_to_story(core: &Blueprint, volumes: &[BlueprintVolume], book_id: &str) -> Story {
    if volumes.is_empty() {
        return blueprint_to_story(core, book_id);
    }
    // 共享资产（cards/knowledge/seed/constitution/title）从 core 映射；
    // 章节与卷结构用各卷 blueprint 重建（core.chapters 只是第 1 卷镜像）
    let mut story = blueprint_to_story(core, book_id);
    story.outline.clear();
    story.volumes.clear();
    // v3.1：清掉单卷映射留下的卷摘要，按多卷重建（避免孤儿 key）
    story.memory.vol_summaries.clear();

    let now = story.created_at.clone();
    for (vi, v) in volumes.iter().enumerate() {
        let vb = &v.blueprint;
        let mut chapters: Vec<ChapterMeta> = Vec::new();
        for c in &vb.chapters {
            let chapter_id = uuid::Uuid::new_v4().to_string();
            story.outline.push(OutlineItem {
                id: uuid::Uuid::new_v4().to_string(),
                title: c.title.trim().to_string(),
                summary: c.summary.trim().to_string(),
                chapter_id: Some(chapter_id.clone()),
                hook_type: c
                    .hook_type
                    .as_deref()
                    .filter(|h| HOOK_TYPES.contains(h))
                    .map(|h| h.to_string()),
                tension_target: None,
            });
            chapters.push(ChapterMeta {
                id: chapter_id,
                title: c.title.trim().to_string(),
                word_count: 0,
                updated_at: now.clone(),
                summary: None,
                hook: None,
                hooks: vec![],
                tension_target: None,
                draft: None,
            });
        }
        let title = if !vb.volume_title.trim().is_empty() {
            vb.volume_title.trim().to_string()
        } else if !v.title.trim().is_empty() {
            v.title.trim().to_string()
        } else {
            format!("第 {} 卷", vi + 1)
        };
        let volume_id = uuid::Uuid::new_v4().to_string();
        // v3.1：卷梗概进书 → 分层记忆「本卷摘要」
        let vol_summary = if !vb.volume_summary.trim().is_empty() { vb.volume_summary.trim() } else { v.summary.trim() };
        if !vol_summary.is_empty() {
            story.memory.vol_summaries.push(MemoryEntry {
                key: volume_id.clone(),
                text: vol_summary.to_string(),
            });
        }
        story.volumes.push(Volume {
            id: volume_id,
            title,
            chapters,
            // v3.2：本卷大纲 = 卷梗概（三级大纲第二级）
            outline: vol_summary.to_string(),
        });
    }
    // v3.2：多卷全书大纲按卷汇总（三级大纲第一级）
    story.book_outline = volumes
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.summary.trim().is_empty())
        .map(|(i, v)| format!("{}. {}：{}", i + 1, v.title.trim(), v.summary.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    story
}

/// v3.0：把 core 的共享字段覆盖进一份卷蓝图副本
fn apply_core_shared(core: &Blueprint, b: &mut Blueprint) {
    b.title = core.title.clone();
    b.genre = core.genre.clone();
    b.premise = core.premise.clone();
    b.protagonist = core.protagonist.clone();
    b.conflict = core.conflict.clone();
    b.tone = core.tone.clone();
    b.world_brief = core.world_brief.clone();
    b.constitution = core.constitution.clone();
    b.cards = core.cards.clone();
    b.world_entries = core.world_entries.clone();
}

/// v3.0：把 core 的共享字段同步进所有卷蓝图副本（core 区/世界观区重生成后调用）
fn sync_core_into_volumes(core: &Blueprint, volumes: &mut [BlueprintVolume]) {
    for v in volumes.iter_mut() {
        apply_core_shared(core, &mut v.blueprint);
    }
}

/// v3.0：core 只保留共享字段 + 第 1 卷镜像（blueprint.json 单卷兼容）
fn mirror_first_volume(core: &mut Blueprint, volumes: &[BlueprintVolume]) {
    if let Some(v) = volumes.first() {
        core.volume_title = v.title.clone();
        core.volume_summary = v.summary.clone();
        core.chapters = v.blueprint.chapters.clone();
        core.chapter_count = volumes.iter().map(|x| x.blueprint.chapter_count).sum();
    }
}

/// v3.1：拆分「第 N 章」式标题前缀——只识别阿拉伯数字（不误改「第一章」等正文式标题）。
/// 返回 (章号, 「章」字之后的剩余部分，保留原空格/标题)。
pub fn split_chapter_number(title: &str) -> Option<(u32, String)> {
    let rest = title.trim_start().strip_prefix('第')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let after = rest[digits.len()..].trim_start();
    let suffix = after.strip_prefix('章')?;
    Some((digits.parse().ok()?, suffix.to_string()))
}

/// v3.1：把一组章节标题重排为全书连续编号（只改带阿拉伯数字章号前缀的标题）。
/// 返回改动条数；已连续时再跑一次改 0 条（幂等）。
pub fn renumber_chapters(chapters: &mut [BlueprintChapter]) -> usize {
    let mut changed = 0;
    for (i, c) in chapters.iter_mut().enumerate() {
        if let Some((_, suffix)) = split_chapter_number(&c.title) {
            let new_title = format!("第 {} 章{}", i + 1, suffix);
            if new_title != c.title {
                c.title = new_title;
                changed += 1;
            }
        }
    }
    changed
}

/// v3.1：旧草稿章号迁移——按卷序把各卷「第 N 章」式标题重排为全书连续编号。
/// 纯内容标题（无数字章号前缀）原样保留；带编号的标题无论原值是否重复都会顺延到正确序号。
pub fn renumber_volume_titles(volumes: &mut [BlueprintVolume]) -> usize {
    let mut changed = 0;
    let mut global = 1u32;
    for v in volumes.iter_mut() {
        for c in v.blueprint.chapters.iter_mut() {
            if let Some((_, suffix)) = split_chapter_number(&c.title) {
                let new_title = format!("第 {} 章{}", global, suffix);
                if new_title != c.title {
                    c.title = new_title;
                    changed += 1;
                }
            }
            global += 1;
        }
    }
    changed
}

/// v3.1：旧草稿章号一键重排（多卷按全书连续编号；单卷直接重排 core 细纲）。
/// 幂等：草稿已是连续编号时再次调用不会改动任何标题。
#[tauri::command]
pub fn blueprint_migrate_numbering(state: State<'_, AppState>, mut draft: InspirationDraft) -> Result<InspirationDraft, String> {
    if draft.volumes.is_empty() {
        if let Some(bp) = draft.blueprint.as_mut() {
            renumber_chapters(&mut bp.chapters);
        }
    } else {
        renumber_volume_titles(&mut draft.volumes);
        // core 是第 1 卷镜像，同步重排，避免开书蓝图原文与卷数据不一致
        if let Some(bp) = draft.blueprint.as_mut() {
            if let Some(first) = draft.volumes.first() {
                bp.chapters = first.blueprint.chapters.clone();
            }
        }
    }
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

/// v3.0：用 core 的共享字段 + 卷规划值构造一份卷蓝图
fn core_into_volume(core: &Blueprint, title: &str, summary: &str, word_target: u32) -> Blueprint {
    let mut bp = core.clone();
    bp.volume_title = title.trim().to_string();
    bp.volume_summary = summary.trim().to_string();
    bp.word_target = word_target;
    bp.chapter_count = words_to_chapters(word_target);
    bp.chapters = Vec::new();
    bp
}

/// v3.2：卷规划模式——按规划结果建卷，章纲先用占位（全书连续编号），
/// 用户确认卷名/卷梗概后再逐卷生成真实章纲
fn placeholder_volumes(core: &Blueprint, plans: Vec<(String, String, u32)>) -> Vec<BlueprintVolume> {
    let mut vols: Vec<BlueprintVolume> = Vec::new();
    let mut chapter_offset = 0u32;
    for (title, summary, wt) in plans {
        let mut vbp = core_into_volume(core, &title, &summary, wt);
        let count = vbp.chapter_count.max(1);
        vbp.chapter_count = count;
        vbp.chapters = placeholder_chapters(0, count - 1, chapter_offset);
        chapter_offset += count;
        vols.push(BlueprintVolume {
            title: vbp.volume_title.clone(),
            summary: vbp.volume_summary.clone(),
            word_target: wt,
            blueprint: vbp,
        });
    }
    vols
}

/// v3.0：生成第 k 卷时拼接前卷摘要与全书主线（放入 asset，不改变 prompt 函数签名）
fn volume_context(core: &Blueprint, prior: &[BlueprintVolume]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !prior.is_empty() {
        let recaps: Vec<String> = prior
            .iter()
            .enumerate()
            .map(|(i, v)| format!("第 {} 卷《{}》：{}", i + 1, v.title, v.summary))
            .collect();
        parts.push(format!("【前卷剧情回顾】\n{}", recaps.join("\n")));
        // 紧邻上一卷的结尾章节名，帮助本卷开头自然衔接
        if let Some(last) = prior.last() {
            let tail: Vec<&str> = last
                .blueprint
                .chapters
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|c| c.title.as_str())
                .filter(|t| !t.trim().is_empty())
                .collect();
            if !tail.is_empty() {
                parts.push(format!("【上一卷结尾几章】{}", tail.join("、")));
            }
        }
    }
    parts.push(format!(
        "【全书主线】核心梗概：{}；主角：{}；核心冲突：{}",
        core.premise, core.protagonist, core.conflict
    ));
    parts.join("\n")
}

/* ---------- 草稿槽（v2.9 多草稿 blueprints.json：{drafts:[...]}，旧单对象自动包装零迁移） ---------- */

pub fn blueprints_file(data_dir: &Path) -> PathBuf {
    data_dir.join("blueprints.json")
}

/// v4.0.1：旧草稿兼容——4.0.0 及以前的占位章纲只有固定文案、没有 placeholder 标志，
/// 读入时按文案回填标志；此后前后端一律以布尔字段判断，不再依赖文案（R-03）
pub fn mark_legacy_placeholders(draft: &mut InspirationDraft) {
    fn mark(bp: &mut Blueprint) {
        for c in bp.chapters.iter_mut() {
            if c.summary.trim() == PLACEHOLDER_SUMMARY {
                c.placeholder = true;
            }
        }
    }
    if let Some(bp) = draft.blueprint.as_mut() {
        mark(bp);
    }
    for v in draft.volumes.iter_mut() {
        mark(&mut v.blueprint);
    }
}

/// v2.9：旧单对象 JSON → DraftStore 自动包装（顶层含 drafts 数组则直读；损坏回落空 store，不阻塞）
pub fn normalize_draft_store(v: &Value) -> DraftStore {
    if v.is_object() {
        if let Some(d) = v.get("drafts") {
            return if d.is_array() {
                // v2.9：逐项解析——单条损坏只丢该条，好草稿仍保留（多草稿下不整体蒸发）
                let drafts = d
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| serde_json::from_value::<InspirationDraft>(item.clone()).ok())
                            // v2.9.8：结构性损坏对象会解析成 id 为空的空草稿（全字段 default），
                            // 在书架里不可删不可续却占名额——一并过滤
                            .filter(|dr| !(dr.id.is_empty() && dr.idea.trim().is_empty()))
                            .map(|mut dr| {
                                mark_legacy_placeholders(&mut dr);
                                dr
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                DraftStore { drafts }
            } else {
                DraftStore::default()
            };
        }
        return match serde_json::from_value::<InspirationDraft>(v.clone()) {
            Ok(mut d) => {
                mark_legacy_placeholders(&mut d);
                DraftStore { drafts: vec![d] }
            }
            Err(_) => DraftStore::default(),
        };
    }
    DraftStore::default()
}

/// 读草稿库：缺文件/损坏文件一律回落空 store，不阻塞启动
/// v2.9.7：损坏时先把原件改名 `.corrupt-<ts>` 保留现场（此前直接覆盖，草稿无提示蒸发）
pub fn load_draft_store(data_dir: &Path) -> DraftStore {
    storage::read_json_salvage::<Value>(&blueprints_file(data_dir))
        .map(|v| normalize_draft_store(&v))
        .unwrap_or_default()
}

/// 落盘（调用方必须已持 WRITE_LOCK，避免读-改-写窗口丢更新）。
/// 落盘前按 updated_at 降序排序：保证 drafts[0] 恒为最近编辑的一份（blueprint_draft_get 兼容语义依赖此不变量）
fn save_draft_store_locked(data_dir: &Path, store: &DraftStore) -> Result<(), String> {
    let mut sorted = store.clone();
    sorted.drafts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let json = serde_json::to_string_pretty(&sorted).map_err(|e| format!("序列化失败：{e}"))?;
    storage::atomic_write(&blueprints_file(data_dir), &json)
}

/// 读「当前草稿」：兼容期语义 = drafts[0]，落盘时已按 updated_at 降序，故即最近编辑的一份
pub fn load_draft_from(data_dir: &Path) -> Option<InspirationDraft> {
    load_draft_store(data_dir).drafts.into_iter().next()
}

/// 写草稿：补 id/时间戳/stage 默认值 + 按 id upsert（v2.9 多草稿；新草稿达上限 10 报错）。
/// 读-改-写持 WRITE_LOCK + atomic_write
pub fn save_draft_to(data_dir: &Path, draft: &mut InspirationDraft) -> Result<(), String> {
    if draft.id.is_empty() {
        draft.id = uuid::Uuid::new_v4().to_string();
    }
    let now = chrono::Utc::now().to_rfc3339();
    if draft.created_at.is_empty() {
        draft.created_at = now.clone();
    }
    draft.updated_at = now;
    if draft.stage.is_empty() {
        draft.stage = ID_STAGE_THINKING.into();
    }
    let _g = storage::write_lock(); // 读-改-写整体持锁（与 storage.rs 约定一致）
    let mut store = load_draft_store(data_dir);
    match store.drafts.iter().position(|d| d.id == draft.id) {
        Some(i) => store.drafts[i] = draft.clone(),
        None => {
            if store.drafts.len() >= DRAFT_MAX {
                return Err(format!("草稿已达上限 {DRAFT_MAX} 个，请先清理不需要的草稿"));
            }
            store.drafts.push(draft.clone());
        }
    }
    save_draft_store_locked(data_dir, &store)
}

/// v2.9：按 id 删除对应草稿（幂等）；删空后移除文件回到无草稿态
pub fn delete_draft_by_id(data_dir: &Path, draft_id: &str) -> Result<(), String> {
    let _g = storage::write_lock(); // 同上：读-改-写整体持锁
    let mut store = load_draft_store(data_dir);
    let before = store.drafts.len();
    store.drafts.retain(|d| d.id != draft_id);
    if store.drafts.len() == before {
        return Ok(());
    }
    if store.drafts.is_empty() {
        discard_draft_locked(data_dir)
    } else {
        save_draft_store_locked(data_dir, &store)
    }
}

/// 丢弃全部草稿（幂等；调用方须持 WRITE_LOCK）
fn discard_draft_locked(data_dir: &Path) -> Result<(), String> {
    let p = blueprints_file(data_dir);
    if p.exists() {
        std::fs::remove_file(&p).map_err(|_| "删除草稿失败，请重试".to_string())?;
    }
    Ok(())
}

/// 丢弃全部草稿（幂等）
#[allow(dead_code)] // v2.9.7 下线了清空全部草稿的命令；保留给内部/测试
pub fn discard_draft_at(data_dir: &Path) -> Result<(), String> {
    let _g = storage::write_lock();
    discard_draft_locked(data_dir)
}

#[tauri::command]
pub fn blueprint_draft_get(state: State<'_, AppState>) -> Result<Option<InspirationDraft>, String> {
    Ok(load_draft_from(&state.data_dir()))
}

/// v2.9：按 id upsert 保存草稿（新草稿达上限返回 Err）。
/// 返回补齐 id/时间戳后的草稿——前端本地 draft 必须回写 id，否则多草稿 upsert 会重复建条
#[tauri::command]
pub fn blueprint_draft_save(state: State<'_, AppState>, mut draft: InspirationDraft) -> Result<InspirationDraft, String> {
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

/// v2.9.7：`blueprint_draft_discard`（清空全部草稿）已下线——多草稿下"清空全部"没有鉴权边界，
/// 且前端早已改用按 id 删除（blueprint_draft_delete）。`discard_draft_at` 保留给内部与测试使用。

/// v2.9：草稿列表（按 updated_at 降序，最近编辑在前）
#[tauri::command]
pub fn blueprint_draft_list(state: State<'_, AppState>) -> Result<Vec<InspirationDraft>, String> {
    let mut drafts = load_draft_store(&state.data_dir()).drafts;
    drafts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(drafts)
}

/// v2.9：删除指定草稿（成书/放弃只删对应项；幂等）
#[tauri::command]
pub fn blueprint_draft_delete(state: State<'_, AppState>, draft_id: String) -> Result<(), String> {
    delete_draft_by_id(&state.data_dir(), &draft_id)
}

/* ---------- LLM 任务令牌（访谈/蓝图共用，互斥） ---------- */

/// v2.9.5：返回 RAII 守卫——命令体 panic / `?` 早退都会释放槽，不再出现"任务进行中"永久卡死。
/// 调用方需把守卫持有到任务结束（作用域末尾自动释放），不要再手动 clear
fn take_inspiration_token<'a>(state: &'a State<'_, AppState>) -> Result<crate::state::TokenGuard<'a>, String> {
    crate::llm::budget_guard(state)?; // v2.10：预算拦截（达 100% 且开启拦截时不发网络请求）
    crate::state::TokenGuard::acquire(&state.inspiration_token, "已有灵感任务在运行中，请等待完成或先取消")
}

#[tauri::command]
pub fn inspiration_abort(state: State<'_, AppState>) {
    // 只取消不 take：令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.inspiration_token);
}

/* ---------- Prompt 组装 ---------- */

/// 访谈问答转录（供蓝图各调用携带上下文）
fn qa_text(draft: &InspirationDraft) -> String {
    draft
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, q)| {
            let a = draft.answers.get(i)?.trim();
            (!a.is_empty()).then(|| format!("问：{}\n答：{}", q.text, a))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn interview_prompt(idea: &str) -> (String, String) {
    let system = "你是资深的中文网络小说策划编辑。作者刚给出一段模糊的写作想法，请你一次性提出 5~10 个澄清问题，帮他把想法细化成可执行的开书方案。要求：\
1. 必须覆盖这些维度：类型题材(genre)、主角(protagonist)、主角核心目标(goal)、爽点偏好(hook)、字数预期(length)、世界观要点(world)。\
2. 选择题给出 3~6 个常见推荐选项，开放题 options 为空数组；关键问题 required=true，其余 false。\
3. 字数预期题 dimension=length、kind=single、required=true，选项固定为：10 万、20 万、30 万、50 万。\
4. 只输出 JSON：{\"questions\":[{\"text\":\"问题\",\"kind\":\"single|multi|text\",\"options\":[\"选项\"],\"required\":true,\"dimension\":\"genre|protagonist|goal|hook|world|length\"}]}";
    let user = format!("作者的想法：\n{idea}\n\n请输出澄清问题 JSON。");
    (system.into(), user)
}

/// v2.9：把资产摘要追加到 user 消息尾部（空摘要原样返回，保持 prompt 纯函数可测）
fn with_asset(user: String, asset: &str) -> String {
    if asset.trim().is_empty() {
        user
    } else {
        format!("{user}\n\n{asset}")
    }
}

fn core_prompt(draft: &InspirationDraft, asset: &str) -> (String, String) {
    let system = "你是网文主编。根据作者的想法与访谈问答，为这本书产出核心设定。要求：\
1. 只输出 JSON：{\"title\":\"书名（2~8 字，有记忆点）\",\"genre\":\"类型题材\",\"premise\":\"一句话核心梗概（60 字内）\",\"protagonist\":\"主角简介（身份+性格+特长，80 字内）\",\"conflict\":\"核心冲突（60 字内）\",\"tone\":\"基调与文风\",\"worldBrief\":\"世界观摘要（80 字内）\",\"constitution\":\"故事宪法（200~400 字：题材定位、叙事视角、文风规则、写作纪律与禁忌）\",\"cards\":[{\"kind\":\"character|world|plot\",\"title\":\"设定名\",\"aliases\":[\"别名\"],\"fields\":[{\"label\":\"标签\",\"value\":\"内容\"}],\"notes\":null}]}\
2. cards 第一张必须是主角卡（kind=character，title=主角名），另配 1~4 张配角/势力/关键设定卡；每张卡 2~5 个 fields。\
3. 所有内容必须与访谈问答一致，不得另起炉灶。";
    let user = with_asset(
        format!(
            "作者的想法：\n{}\n\n访谈问答：\n{}\n\n请输出核心设定 JSON。",
            draft.idea.trim(),
            qa_text(draft)
        ),
        asset,
    );
    (system.into(), user)
}

fn core_brief(bp: &Blueprint) -> String {
    format!(
        "书名《{}》｜类型：{}｜主角：{}｜核心冲突：{}｜世界观：{}",
        bp.title, bp.genre, bp.protagonist, bp.conflict, bp.world_brief
    )
}

#[cfg(test)]
fn world_prompt(draft: &InspirationDraft, bp: &Blueprint, asset: &str) -> (String, String) {
    world_prompt_with_cap(draft, bp, asset, 8)
}

/// v3.0：带条数上限的世界观 prompt——整区生成失败时按"8 → 4 → 2 条"降级重试，
/// 而不是直接 Err 让用户丢掉整个世界观区（设定丰富的题材容易超预算）
fn world_prompt_with_cap(draft: &InspirationDraft, bp: &Blueprint, asset: &str, cap: usize) -> (String, String) {
    let system = format!(
        "你是网文世界观设定师。基于核心设定，为这本书产出世界观条目（地点/势力/规则/关键人物等），**输出最多 {cap} 条，宁缺毋滥，优先最核心的设定**。只输出 JSON：{{\"entries\":[{{\"kind\":\"character|faction|location|rule|misc\",\"title\":\"名称\",\"aliases\":[\"别名\"],\"content\":\"具体设定（100~180 字）\"}}]}}。若该题材不需要专门的世界观条目，输出 {{\"entries\":[]}}。"
    );
    let user = with_asset(
        format!(
            "作者的想法：\n{}\n\n访谈问答：\n{}\n\n核心设定：{}\n\n请输出世界观条目 JSON。",
            draft.idea.trim(),
            qa_text(draft),
            core_brief(bp)
        ),
        asset,
    );
    (system.into(), user)
}

fn volume_prompt(draft: &InspirationDraft, bp: &Blueprint, chapter_count: u32, asset: &str) -> (String, String) {
    let system = "你是网文结构师。基于核心设定，为这本书的第一卷设计卷名与卷梗概。只输出 JSON：{\"volumeTitle\":\"卷名\",\"volumeSummary\":\"卷梗概（150~300 字：起点、主线推进节奏、卷末高潮）\"}";
    let user = with_asset(
        format!(
            "作者的想法：\n{}\n\n访谈问答：\n{}\n\n核心设定：{}\n\n故事宪法：{}\n\n全书共 {} 章（每章约 2500 字）。请输出卷名与卷梗概 JSON。",
            draft.idea.trim(),
            qa_text(draft),
            core_brief(bp),
            truncate(&bp.constitution, 600),
            chapter_count
        ),
        asset,
    );
    (system.into(), user)
}

/// v3.0：一次调用规划全部卷（卷名 + 卷梗概 + 本卷字数），后续逐卷生成细纲
fn volume_plan_prompt(
    draft: &InspirationDraft,
    core: &Blueprint,
    total_words: u32,
    targets: &[u32],
    asset: &str,
) -> (String, String) {
    let vol_count = targets.len();
    let target_lines: Vec<String> = targets
        .iter()
        .enumerate()
        .map(|(i, w)| format!("第 {} 卷：约 {} 字", i + 1, w))
        .collect();
    let system = format!(
        "你是网文结构师。这部长篇共约 {total_words} 字，需要拆成正好 {vol_count} 卷（各卷字数已预设，无需你分配）。请为每一卷设计卷名与卷梗概，保证主线一条贯到底、卷与卷之间衔接自然、每卷有自己的阶段目标与卷末高潮。只输出 JSON：{{\"volumes\":[{{\"title\":\"卷名（4~10 字）\",\"summary\":\"卷梗概（150~250 字：起点、主线推进节奏、卷末高潮）\"}}]}}。必须输出正好 {vol_count} 卷，不得多也不得少。"
    );
    let user = with_asset(
        format!(
            "作者的想法：\n{}\n\n访谈问答：\n{}\n\n核心设定：{}\n\n全书共约 {} 字，分为 {} 卷：\n{}\n\n请输出卷规划 JSON。",
            draft.idea.trim(),
            qa_text(draft),
            core_brief(core),
            total_words,
            vol_count,
            target_lines.join("\n")
        ),
        asset,
    );
    (system, user)
}

/// v3.0：解析卷规划。缺卷/坏项用"第 N 卷 + 均分字数"补齐；
/// 每卷字数一律采用系统均分结果（不信任模型给出的数字，保证总和 = 目标总字数且每卷 ≤ 60 万）
fn parse_volume_plan(v: &Value, targets: &[u32]) -> Vec<(String, String, u32)> {
    let arr = v["volumes"].as_array();
    (0..targets.len())
        .map(|i| {
            let wt = targets.get(i).copied().unwrap_or(0).max(1);
            let item = arr.and_then(|a| a.get(i));
            let title = item.map(|x| str_field(x, "title")).unwrap_or_default();
            let summary = item.map(|x| str_field(x, "summary")).unwrap_or_default();
            (
                if title.is_empty() { format!("第 {} 卷", i + 1) } else { title },
                if summary.is_empty() { "本卷承接全书主线继续推进。".to_string() } else { summary },
                wt,
            )
        })
        .collect()
}

fn chapter_batch_prompt(
    draft: &InspirationDraft,
    bp: &Blueprint,
    chapter_count: u32,
    start: u32,
    end: u32,
    prev_titles: &[String],
    asset: &str,
    chapter_offset: u32,
) -> (String, String) {
    let system = "你是网文主编。为这本书逐章编写章节细纲。只输出 JSON：{\"chapters\":[{\"title\":\"章节标题（6~12 字）\",\"summary\":\"本章剧情要点（80~150 字：事件+推进+小高潮）\",\"hookType\":\"悬念反转|危机|谜团|情绪爆点\"}]}。要求：剧情严格承接卷梗概与故事宪法；每章必须推进主线、有具体事件；章节内容前后衔接连续。";
    let prev = if prev_titles.is_empty() {
        if chapter_offset == 0 {
            "本章从全书第 1 章开始，是全书开篇。".to_string()
        } else {
            format!(
                "本章从全书第 {} 章开始，是本卷开篇，剧情须承接上一卷结尾几章。",
                chapter_offset + 1
            )
        }
    } else {
        format!("本卷前文最近几章的标题（剧情须自然衔接）：{}", prev_titles.join("、"))
    };
    let user = with_asset(
        format!(
            "作者的想法：\n{}\n\n核心设定：{}\n\n故事宪法：{}\n\n卷梗概：{}\n\n本卷共 {} 章，每章约 2500 字。本次编写全书第 {}~{} 章（本卷第 {}~{} 章，共 {} 章）。{}\n\n请输出这 {} 章的细纲 JSON。",
            draft.idea.trim(),
            core_brief(bp),
            truncate(&bp.constitution, 600),
            bp.volume_summary,
            chapter_count,
            chapter_offset + start + 1,
            chapter_offset + end + 1,
            start + 1,
            end + 1,
            end - start + 1,
            prev,
            end - start + 1
        ),
        asset,
    );
    (system.into(), user)
}

/// v2.9：追问 prompt（输入 = 想法 + 全部问答转录；输出 2~4 题且 dimension 不得为 length）
fn followup_prompt(draft: &InspirationDraft) -> (String, String) {
    let system = "你是网文策划编辑。作者已经回答了一轮开书访谈，但部分回答比较含糊。请你针对这些含糊之处提出 2~4 个追问，帮他把设定落到实处。要求：\
1. 只输出 JSON：{\"questions\":[{\"text\":\"追问\",\"kind\":\"single|multi|text\",\"options\":[\"选项\"],\"required\":false,\"dimension\":\"genre|protagonist|goal|hook|world\"}]}。\
2. 追问必须针对已有回答中模糊、空泛或互相矛盾的地方，不得重复已有问题。\
3. 不得追问字数预期（length 维度已固定）；所有追问一律 required=false。\
4. 选择题给出 3~6 个推荐选项，开放题 options 为空数组。";
    let user = format!(
        "作者的想法：\n{}\n\n访谈问答：\n{}\n\n请输出追问 JSON。",
        draft.idea.trim(),
        qa_text(draft)
    );
    (system.into(), user)
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/* ---------- LLM 调用与重试 ---------- */

/// call_with_retry 已由 call_and_parse（含语义校验回调）取代；各区统一走「解析→重试 1 次→降级」

/// 调用并解析（解析失败也重试 1 次；valid 为语义校验回调，不通过同样重试）；仍失败返回 None
/// 限流/网关/超时类错误：值得退避后重试；纯解析失败则立即重试
fn retryable_llm_error(e: &str) -> bool {
    e.contains("HTTP 429")
        || e.contains("HTTP 5")
        || e.contains("访问量过大")
        || e.to_lowercase().contains("timeout")
        || e.to_lowercase().contains("timed out")
}

/// 智谱 glm-4.7 高峰期限流时的兜底模型（4-flash 仍免费且更稳）
fn glm_fallback_config(config: &crate::types::LlmConfig) -> Option<crate::types::LlmConfig> {
    if config.base_url.contains("bigmodel.cn") && config.model.to_ascii_lowercase().starts_with("glm-4.7") {
        let mut c = config.clone();
        c.model = "glm-4-flash".into();
        Some(c)
    } else {
        None
    }
}

async fn call_and_parse(
    config: &crate::types::LlmConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
    token: &CancellationToken,
    usage: &llm::UsageCtx,
    valid: impl Fn(&Value) -> bool,
) -> Option<Value> {
    // v4.7.11：免费模型高峰期常 429，重试 2 次并退避 2s/4s
    const ATTEMPTS: usize = 3;
    let mut rate_limited = false;
    for attempt in 0..ATTEMPTS {
        if token.is_cancelled() {
            return None;
        }
        let mut backoff = 0u64;
        match llm::call_model(config, system, user, max_tokens, Some(token), Some(usage)).await {
            Ok(out) => {
                if out.trim() == "STOPPED" {
                    return None;
                }
                if let Some(v) = prompt::parse_llm_json(&out) {
                    if valid(&v) {
                        return Some(v);
                    }
                }
            }
            Err(e) => {
                if retryable_llm_error(&e) {
                    rate_limited = true;
                    backoff = 2u64 << attempt;
                }
            }
        }
        if attempt + 1 < ATTEMPTS && backoff > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
        }
    }
    // v4.7.12：4.7 仍限流 → 兜底一次 4-flash，保证蓝图/拆解流程不中断
    if rate_limited {
        if let Some(fb) = glm_fallback_config(config) {
            if let Ok(out) = llm::call_model(&fb, system, user, max_tokens, Some(token), Some(usage)).await {
                if let Some(v) = prompt::parse_llm_json(&out) {
                    if valid(&v) {
                        return Some(v);
                    }
                }
            }
        }
    }
    None
}

/// v4.7.11：与 call_and_parse 同逻辑，但把最后一次失败原因带出来（仅访谈用，便于前端提示）
async fn call_and_parse_diag(
    config: &crate::types::LlmConfig,
    system: &str,
    user: &str,
    max_tokens: u32,
    token: &CancellationToken,
    usage: &llm::UsageCtx,
) -> (Option<Value>, Option<String>) {
    // v4.7.11：与 call_and_parse 同款退避（免费模型 429 居多）
    const ATTEMPTS: usize = 3;
    let mut last: Option<String> = None;
    let mut rate_limited = false;
    for attempt in 0..ATTEMPTS {
        if token.is_cancelled() {
            return (None, Some("STOPPED".into()));
        }
        let mut backoff = 0u64;
        match llm::call_model(config, system, user, max_tokens, Some(token), Some(usage)).await {
            Ok(out) if out.trim() == "STOPPED" => return (None, Some("STOPPED".into())),
            Ok(out) => match prompt::parse_llm_json(&out) {
                Some(v) => return (Some(v), None),
                None => last = Some("模型返回内容不是合法 JSON".into()),
            },
            Err(e) if e == "STOPPED" => return (None, Some("STOPPED".into())),
            Err(e) => {
                if retryable_llm_error(&e) {
                    rate_limited = true;
                    backoff = 2u64 << attempt;
                }
                last = Some(e);
            }
        }
        if attempt + 1 < ATTEMPTS && backoff > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
        }
    }
    // v4.7.12：4.7 限流兜底 4-flash；成功时返回提示文案，让前端告知本次换了模型
    if rate_limited {
        if let Some(fb) = glm_fallback_config(config) {
            match llm::call_model(&fb, system, user, max_tokens, Some(token), Some(usage)).await {
                Ok(out) if out.trim() == "STOPPED" => return (None, Some("STOPPED".into())),
                Ok(out) => match prompt::parse_llm_json(&out) {
                    Some(v) => {
                        return (
                            Some(v),
                            Some(format!(
                                "{} 当前限流，本次已改用 {} 生成",
                                config.model, fb.model
                            )),
                        )
                    }
                    None => last = Some(format!("{} 限流，备用模型返回内容无法解析", config.model)),
                },
                Err(e) => {
                    last = Some(format!(
                        "{} 限流，备用模型 {} 也失败：{}",
                        config.model, fb.model, e
                    ))
                }
            }
        }
    }
    (None, last)
}

/// call_and_parse 失败（None）时的错误语义：取消返回 STOPPED，否则返回业务错误文案
fn stop_or_err(token: &CancellationToken, msg: &str) -> String {
    if token.is_cancelled() {
        "STOPPED".into()
    } else {
        msg.into()
    }
}

fn emit_progress(app: &AppHandle, message: &str, region: u32, total: u32) {
    let _ = app.emit("inspiration://progress", json!({
        "stage": "blueprint",
        "message": message,
        "region": region,
        "total": total
    }));
}

/* ---------- 访谈命令 ---------- */

#[tauri::command]
pub async fn interview_generate(state: State<'_, AppState>, idea: String) -> Result<InterviewResult, String> {
    let guard = take_inspiration_token(&state)?;
    interview_inner(&state, idea.trim(), guard.token()).await
}

async fn interview_inner(state: &State<'_, AppState>, idea: &str, token: &CancellationToken) -> Result<InterviewResult, String> {
    if idea.is_empty() {
        return Err("请先写下你的想法".into());
    }
    let data_dir = state.data_dir();
    let usage = llm::UsageCtx::new(&data_dir, INSPIRATION_BOOK, INSPIRATION_STAGE, None);
    let (system, user) = interview_prompt(idea);
    let config = llm::load_config_file(state).filter(|c| !c.api_key.trim().is_empty());
    let Some(config) = config else {
        // 未配置 AI 服务 → 直接降级保底六问，流程不中断
        return Ok(InterviewResult {
            questions: fallback_questions(),
            fallback_used: true,
            fallback_reason: Some("未配置 API Key".into()),
        });
    };
    // 解析失败自动重试 1 次（call_and_parse_diag 内置）→ 仍失败降级保底六问
    let (parsed, reason) = call_and_parse_diag(&config, &system, &user, 2200, token, &usage).await;
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    // BUG-2：以最终问题集是否来自降级判定（JSON 可解析但题目空/无效同样是降级）
    let questions = parsed.as_ref().and_then(|v| parse_questions(v)).map(clamp_questions);
    let fallback_used = questions.is_none();
    let fallback_reason = if fallback_used {
        Some(reason.unwrap_or_else(|| "模型未返回可用问题".into()))
    } else {
        // 成功但走了备用模型（4.7 限流）时，把提示带到前端
        reason
    };
    let questions = questions.unwrap_or_else(fallback_questions);
    Ok(InterviewResult { questions, fallback_used, fallback_reason })
}

/* ---------- 蓝图生成命令（分区 + 分批，每区落盘 + 进度事件，可取消保留已完成区） ---------- */

/// v2.9：蓝图生成共用上下文（整体生成与分区重生成共用同一批 gen_* 函数，prompt 单一来源）
struct BpCtx {
    config: crate::types::LlmConfig,
    usage: llm::UsageCtx,
    token: CancellationToken,
    app: AppHandle,
    data_dir: PathBuf,
}

impl BpCtx {
    /// 未配置 AI 服务时返回 Err（整体生成与分区重生成同语义）
    fn from_state(app: AppHandle, state: &State<'_, AppState>, token: CancellationToken) -> Result<BpCtx, String> {
        let data_dir = state.data_dir();
        let Some(config) = llm::load_config_file(state).filter(|c| !c.api_key.trim().is_empty()) else {
            return Err("未配置 AI 服务，请先到设置页配置后再生成".into());
        };
        let usage = llm::UsageCtx::new(&data_dir, INSPIRATION_BOOK, INSPIRATION_STAGE, None);
        Ok(BpCtx { config, usage, token, app, data_dir })
    }
}

/// 区 1：核心设定（parse_core + 节奏行幂等追加 + 落盘；仅改 core 区字段）
async fn gen_core(ctx: &BpCtx, draft: &mut InspirationDraft, bp: &mut Blueprint, region: u32, total: u32, asset: &str) -> Result<(), String> {
    if ctx.token.is_cancelled() {
        return Err("STOPPED".into());
    }
    emit_progress(&ctx.app, "正在生成核心设定…", region, total);
    let (system, user) = core_prompt(draft, asset);
    let old_title = (!bp.title.trim().is_empty()).then(|| bp.title.trim().to_string());
    // BUG-1：解析失败/语义无效也重试 1 次（call_and_parse + core_has_content 校验）
    let v = call_and_parse(&ctx.config, &system, &user, 3200, &ctx.token, &ctx.usage, core_has_content)
        .await
        .ok_or_else(|| stop_or_err(&ctx.token, "核心设定生成失败，请重试"))?;
    parse_core(&v, bp);
    // P3 修复：模型漏给书名时保留用户手改的书名，仅在原本为空时回落默认名
    if bp.title.trim().is_empty() {
        bp.title = old_title.unwrap_or_else(|| "未命名灵感书".into());
    }
    // Rust 追加节奏行（幂等：重生成时先移除旧行）
    bp.constitution = bp
        .constitution
        .lines()
        .filter(|l| !l.contains("每章目标约"))
        .collect::<Vec<_>>()
        .join("\n");
    bp.constitution = format!(
        "{}\n全书约 {} 万字，共 {} 章，每章目标约 {} 字，起承转合推进",
        bp.constitution.trim(),
        bp.word_target / 10000,
        bp.chapter_count,
        WORDS_PER_CHAPTER
    );
    draft.blueprint = Some(bp.clone());
    save_draft_to(&ctx.data_dir, draft)?;
    Ok(())
}

/// 区 2：世界观（允许空数组；仅改 world_entries）
async fn gen_world(ctx: &BpCtx, draft: &mut InspirationDraft, bp: &mut Blueprint, region: u32, total: u32, asset: &str) -> Result<(), String> {
    if ctx.token.is_cancelled() {
        return Err("STOPPED".into());
    }
    emit_progress(&ctx.app, "正在生成世界观…", region, total);
    // 解析失败重试 1 次（call_and_parse 内置）；仍失败则按条数降级 8 → 4 → 2 再试——
    // 设定丰富的题材容易超预算，直接 Err 会让用户丢掉整个世界观区；空数组视为"该区留空"合法；
    // 缺 entries 键（模型返回 {} 或错误对象）判为无效，保留原区内容（绝不静默清空手改条目）
    let mut entries: Option<Vec<BlueprintWorldEntry>> = None;
    for cap in [8usize, 4, 2] {
        let (system, user) = world_prompt_with_cap(draft, bp, asset, cap);
        if let Some(v) = call_and_parse(&ctx.config, &system, &user, 3000, &ctx.token, &ctx.usage, world_has_entries).await {
            entries = Some(parse_world_entries(&v));
            break;
        }
        if ctx.token.is_cancelled() {
            return Err("STOPPED".into());
        }
        if cap > 2 {
            emit_progress(&ctx.app, &format!("世界观生成未成功，降级为最多 {} 条重试…", cap / 2), region, total);
        }
    }
    bp.world_entries = entries.ok_or_else(|| stop_or_err(&ctx.token, "世界观生成失败，已保留原内容，请重试"))?;
    draft.blueprint = Some(bp.clone());
    save_draft_to(&ctx.data_dir, draft)?;
    Ok(())
}

/// 区 3：卷名 + 卷梗概（仅改 volumeTitle/volumeSummary，不动章节细纲——v2.9 卷/细纲解耦）
async fn gen_volume(ctx: &BpCtx, draft: &mut InspirationDraft, bp: &mut Blueprint, region: u32, total: u32, asset: &str) -> Result<(), String> {
    if ctx.token.is_cancelled() {
        return Err("STOPPED".into());
    }
    emit_progress(&ctx.app, "正在规划分卷大纲…", region, total);
    let (system, user) = volume_prompt(draft, bp, bp.chapter_count, asset);
    // 校验语义：卷名与卷梗概必须给全，否则判为无效（重试 1 次）——避免空对象把卷区清空后又返回成功
    let v = call_and_parse(&ctx.config, &system, &user, 1200, &ctx.token, &ctx.usage, volume_has_content)
        .await
        .ok_or_else(|| stop_or_err(&ctx.token, "分卷大纲生成失败，已保留原内容，请重试"))?;
    bp.volume_title = str_field(&v, "volumeTitle");
    bp.volume_summary = str_field(&v, "volumeSummary");
    if bp.volume_title.is_empty() {
        bp.volume_title = "第一卷".into();
    }
    draft.blueprint = Some(bp.clone());
    save_draft_to(&ctx.data_dir, draft)?;
    Ok(())
}

/// 细纲槽位基线（纯函数）：按 chapterCount 造满槽位——旧条原位沿用、缺位补占位。
/// 保证任何时刻写回的 bp.chapters 条数都等于 chapterCount（取消/失败也不截断）
/// `chapter_offset` = 本卷之前所有卷的章节数；缺位占位标题用全书连续编号
pub fn seed_chapter_slots(old: &[BlueprintChapter], count: u32, chapter_offset: u32) -> Vec<BlueprintChapter> {
    (0..count)
        .map(|i| match old.get(i as usize) {
            Some(c) => c.clone(),
            None => BlueprintChapter {
                title: format!("第 {} 章", chapter_offset + i + 1),
                summary: PLACEHOLDER_SUMMARY.into(),
                hook_type: None,
                placeholder: true,
            },
        })
        .collect()
}

/// v3.1 卷级中断恢复：生成细纲时把当前卷同步写回 draft.volumes[idx]。
/// 只保存元信息副本，章节内容由每次进度保存时的 bp 提供。
#[derive(Clone)]
struct VolumeSync {
    idx: usize,
    title: String,
    summary: String,
    word_target: u32,
}

/// 把当前卷蓝图写入 draft.volumes[idx]；缺位（如首卷尚未落库）补空壳，其他卷不动
fn upsert_volume_sync(draft: &mut InspirationDraft, sync: &VolumeSync, bp: &Blueprint) {
    while draft.volumes.len() <= sync.idx {
        draft.volumes.push(BlueprintVolume::default());
    }
    let v = &mut draft.volumes[sync.idx];
    v.title = sync.title.clone();
    v.summary = sync.summary.clone();
    v.word_target = sync.word_target;
    v.blueprint = bp.clone();
}

/// 细纲进度落盘：单卷写 core；多卷额外把当前卷写回 draft.volumes。
/// 强杀/取消后当前卷已生成的部分细纲仍在草稿里，可恢复。
fn persist_chapter_progress(
    ctx: &BpCtx,
    draft: &mut InspirationDraft,
    bp: &Blueprint,
    sync: Option<&VolumeSync>,
) -> Result<(), String> {
    draft.blueprint = Some(bp.clone());
    if let Some(s) = sync {
        upsert_volume_sync(draft, s, bp);
    }
    save_draft_to(&ctx.data_dir, draft)
}

/// 区 4：章细纲（CHAPTER_BATCH 章/批，带前批末 3 章标题衔接；解析失败二分重试；仍失败才占位降级）。
/// 条数恒合法：先按 chapterCount 造满槽位（旧条原位沿用），每批只覆盖自己的区间——
/// 取消/失败时未重跑区间保留原内容，条数恒等于 chapter_count，绝不出现"截断只剩前 N 批"。
/// **输出截断自愈**：单次输出被 max_tokens 截断（JSON 收不齐）时自动二分该区间重试，而不是整批占位
/// region_base/total 由调用方决定：整体生成传 (4, 3+批数)，细纲重生成传 (1, 批数)——事件协议不变
async fn gen_chapter_batches(
    ctx: &BpCtx,
    draft: &mut InspirationDraft,
    bp: &mut Blueprint,
    chapter_offset: u32,
    region_base: u32,
    total: u32,
    asset: &str,
    sync: Option<VolumeSync>,
) -> Result<(), String> {
    let chapter_count = bp.chapter_count;
    if chapter_count == 0 {
        // 防御：章数为 0 时不清空（否则会"成功"地清空细纲）
        return Err("蓝图章数为 0，请先重新生成核心设定".into());
    }
    let batches = (chapter_count + CHAPTER_BATCH - 1) / CHAPTER_BATCH;
    // 条数恒合法：按 chapterCount 造满槽位（旧条原位沿用、缺位补占位），每批只覆盖自己区间
    let mut slots = seed_chapter_slots(&bp.chapters, chapter_count, chapter_offset);
    let mut start = 0u32;
    for k in 0..batches {
        if ctx.token.is_cancelled() {
            // 取消：已完成批已原位覆盖，未重跑区间保留原内容；落盘一次保证条数恒合法
            bp.chapters = slots;
            persist_chapter_progress(ctx, draft, bp, sync.as_ref())?;
            return Err("STOPPED".into());
        }
        let end = (start + CHAPTER_BATCH - 1).min(chapter_count - 1);
        emit_progress(&ctx.app, &format!("正在生成章节细纲（{}/{}/{} 章）…", k + 1, batches, chapter_count), region_base + k, total);
        // 待生成区间栈：解析失败时二分入栈重试（先处理前半段，保证衔接锚点按章节顺序推进）
        // v2.9.8：带二分深度，上限 2（10→5→2 章）——模型持续返回坏 JSON 时最坏 1 批 38 次调用，
        // 300 章书能吃掉全部额度；深度到顶仍失败直接占位
        let mut queue: Vec<(u32, u32, u8)> = vec![(start, end, 0)];
        const BISECT_MAX_DEPTH: u8 = 2;
        while let Some((s, e, depth)) = queue.pop() {
            if ctx.token.is_cancelled() {
                bp.chapters = slots;
                persist_chapter_progress(ctx, draft, bp, sync.as_ref())?;
                return Err("STOPPED".into());
            }
            // 衔接取"已重跑部分"的末 3 章（slots 尾部是未重跑的旧内容，不能用作锚点）
            let prev_titles: Vec<String> = slots[..s as usize].iter().rev().take(3).rev().map(|c| c.title.clone()).collect();
            let (system, user) = chapter_batch_prompt(draft, bp, chapter_count, s, e, &prev_titles, asset, chapter_offset);
            let parsed = call_and_parse(&ctx.config, &system, &user, CHAPTER_TOKENS, &ctx.token, &ctx.usage, |_| true).await;
            if ctx.token.is_cancelled() {
                // 取消发生在该批在飞期间：不把未完成批写成占位，直接落盘已完成部分并停止
                bp.chapters = slots;
                persist_chapter_progress(ctx, draft, bp, sync.as_ref())?;
                return Err("STOPPED".into());
            }
            let mut got = parsed.map(|v| parse_chapter_batch(&v, s, e)).unwrap_or_default();
            let need = (e - s + 1) as usize;
            got.truncate(need);
            if got.len() == need {
                for (off, c) in got.into_iter().enumerate() {
                    if let Some(slot) = slots.get_mut(s as usize + off) {
                        *slot = c;
                    }
                }
            } else if e > s && depth < BISECT_MAX_DEPTH {
                // 输出被截断 / 结构不全 → 二分区间重试（10 章装不下就 5 章、2 章…），深度到顶才占位
                let mid = s + (e - s) / 2;
                queue.push((mid + 1, e, depth + 1));
                queue.push((s, mid, depth + 1));
                continue;
            } else {
                // 单章仍拿不到合法输出 → 占位（保持条数恒合法）
                got.extend(placeholder_chapters(s + got.len() as u32, e, chapter_offset));
                for (off, c) in got.into_iter().enumerate() {
                    if let Some(slot) = slots.get_mut(s as usize + off) {
                        *slot = c;
                    }
                }
            }
            // 每个子区间完成即落盘（进度可见、取消保留已完成部分）
            bp.chapters = slots.clone();
            persist_chapter_progress(ctx, draft, bp, sync.as_ref())?;
        }
        start = end + 1;
    }
    Ok(())
}

#[tauri::command]
pub async fn blueprint_generate(
    app: AppHandle,
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    plan_only: Option<bool>,
) -> Result<InspirationDraft, String> {
    let guard = take_inspiration_token(&state)?;
    let result = blueprint_inner(app.clone(), &state, &mut draft, guard.token().clone(), plan_only.unwrap_or(false)).await;
    // 取消/失败时已完成分区已随进度落盘，草稿原样保留（guard 离开作用域释放槽）
    result.map(|_| draft)
}

/// 整体生成：顺序调用同一批 gen_* 函数（与分区重生成 prompt 单一来源）
async fn blueprint_inner(
    app: AppHandle,
    state: &State<'_, AppState>,
    draft: &mut InspirationDraft,
    token: CancellationToken,
    plan_only: bool,
) -> Result<(), String> {
    let ctx = BpCtx::from_state(app, state, token)?;
    let word_target = resolve_word_target(draft);
    // 防跑飞：卷数无上限会让一次生成变成上万次调用（与添加卷上限保持一致）
    let vol_count = volume_count_for_words(word_target);
    if vol_count > 12 {
        return Err(format!(
            "预计需要 {} 卷，超过 12 卷上限。请把总字数控制在 720 万以内，或拆成多部书。",
            vol_count
        ));
    }
    let targets = split_volume_words(word_target);
    let total_chapters: u32 = targets.iter().map(|w| words_to_chapters(*w)).sum();
    let total_batches: u32 = targets
        .iter()
        .map(|w| (words_to_chapters(*w) + CHAPTER_BATCH - 1) / CHAPTER_BATCH)
        .sum();
    let mut core = Blueprint {
        word_target,
        chapter_count: total_chapters,
        ..Default::default()
    };
    // 单卷：3 区 + 细纲批数；多卷：核心 + 世界观 + 卷规划 + 各卷细纲批数
    let total = 3 + total_batches;
    // 资产摘要在任务开始时解析一次（缺失静默跳过），拼入各 prompt 的 user 消息
    let asset = asset_brief(&ctx.data_dir, draft);

    draft.stage = ID_STAGE_ANSWERED.into();
    gen_core(&ctx, draft, &mut core, 1, total, &asset).await?;
    gen_world(&ctx, draft, &mut core, 2, total, &asset).await?;

    if vol_count > 1 {
        emit_progress(&ctx.app, &format!("正在规划 {} 卷…", vol_count), 3, total);
        let (system, user) = volume_plan_prompt(draft, &core, word_target, &targets, &asset);
        let plans = match call_and_parse(
            &ctx.config,
            &system,
            &user,
            VOLUME_PLAN_TOKENS,
            &ctx.token,
            &ctx.usage,
            |v| {
                v["volumes"]
                    .as_array()
                    .map(|a| a.len() >= targets.len())
                    .unwrap_or(false)
            },
        )
        .await
        {
            Some(v) => parse_volume_plan(&v, &targets),
            None => {
                if ctx.token.is_cancelled() {
                    return Err("STOPPED".into());
                }
                // 卷规划失败就停在这里：若用通用卷名硬跑，会白烧数百次细纲调用
                return Err("卷规划生成失败，请重试".into());
            }
        };

        // v3.2：只生成卷规划——先让用户确认卷名/卷梗概，再逐卷生成章纲，
        // 避免一次跑完几十卷细纲后才发现分卷方向不对
        if plan_only {
            draft.volumes = placeholder_volumes(&core, plans);
            mirror_first_volume(&mut core, &draft.volumes);
            draft.blueprint = Some(core);
            draft.preview_chapter = None;
            draft.active_volume = 0;
            // stage 保持 answered：前端据 volumes 非空进入蓝图页，可继续编辑卷规划
            draft.stage = ID_STAGE_ANSWERED.into();
            save_draft_to(&ctx.data_dir, draft)?;
            return Ok(());
        }

        let mut region = 4u32;
        // 逐卷生成，完成一卷才替换 draft.volumes；取消时旧卷不会被提前清空
        let mut new_vols: Vec<BlueprintVolume> = Vec::new();
        for (title, summary, wt) in plans {
            let mut vbp = core_into_volume(&core, &title, &summary, wt);
            let context = format!("{}\n{}", asset, volume_context(&core, &new_vols));
            let batches = (vbp.chapter_count + CHAPTER_BATCH - 1) / CHAPTER_BATCH;
            // 全书连续编号：本卷第一批的章号 = 前面所有卷的章节数之和 + 1
            let chapter_offset: u32 = new_vols.iter().map(|v| v.blueprint.chapter_count).sum();
            // v3.1：先把当前卷占位写入草稿并落盘，生成过程中每次保存都同步本卷，
            // 强杀后当前卷已完成的部分细纲仍可恢复
            let sync = VolumeSync {
                idx: new_vols.len(),
                title: vbp.volume_title.clone(),
                summary: vbp.volume_summary.clone(),
                word_target: wt,
            };
            upsert_volume_sync(draft, &sync, &vbp);
            draft.blueprint = Some(core.clone());
            save_draft_to(&ctx.data_dir, draft)?;
            let res = gen_chapter_batches(&ctx, draft, &mut vbp, chapter_offset, region, total, &context, Some(sync)).await;
            // 取消/失败也保留已完成卷与当前卷的部分细纲，便于恢复
            new_vols.push(BlueprintVolume {
                title: vbp.volume_title.clone(),
                summary: vbp.volume_summary.clone(),
                word_target: wt,
                blueprint: vbp,
            });
            draft.volumes = new_vols.clone();
            mirror_first_volume(&mut core, &draft.volumes);
            draft.blueprint = Some(core.clone());
            save_draft_to(&ctx.data_dir, draft)?;
            res?;
            region += batches;
        }
    } else {
        gen_volume(&ctx, draft, &mut core, 3, total, &asset).await?;
        gen_chapter_batches(&ctx, draft, &mut core, 0, 4, total, &asset, None).await?;
        draft.volumes.clear();
        draft.blueprint = Some(core);
    }

    // 全部重新生成后旧试写稿对应的第 1 章已变，清空避免成书时带入过期正文
    draft.preview_chapter = None;
    if draft.active_volume >= draft.volumes.len() {
        draft.active_volume = draft.volumes.len().saturating_sub(1);
    }
    draft.stage = ID_STAGE_BLUEPRINTED.into();
    save_draft_to(&ctx.data_dir, draft)?;
    Ok(())
}

/* ---------- v2.9：蓝图分区单独重新生成 ---------- */

/// 分区合法性校验（纯函数）：region ∈ core|world|volume|chapters
pub fn validate_region(region: &str) -> Result<&'static str, String> {
    match region {
        "core" => Ok("core"),
        "world" => Ok("world"),
        "volume" => Ok("volume"),
        "chapters" => Ok("chapters"),
        _ => Err(format!("未知的分区：{region}")),
    }
}

#[tauri::command]
pub async fn blueprint_regen_section(
    app: AppHandle,
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    region: String,
    volume_idx: Option<usize>,
) -> Result<InspirationDraft, String> {
    let region = validate_region(&region)?;
    if draft.blueprint.is_none() {
        return Err("还没有蓝图，请先生成蓝图再分区重新生成".into());
    }
    // core/world 是全书共享区，忽略卷号；只有 volume/chapters 需要校验目标卷
    if matches!(region, "volume" | "chapters")
        && !draft.volumes.is_empty()
        && volume_idx.unwrap_or(0) >= draft.volumes.len()
    {
        return Err("卷序号超出范围".into());
    }
    let guard = take_inspiration_token(&state)?;
    let result = regen_section_inner(app.clone(), &state, &mut draft, region, volume_idx, guard.token().clone()).await;
    // 取消/失败时已完成部分已随进度落盘，其余区（含手改）逐字不变
    result.map(|_| draft)
}

/// 多卷模式下取目标卷序号（None = 第 0 卷）
fn pick_volume_idx(draft: &InspirationDraft, volume_idx: Option<usize>) -> usize {
    let n = draft.volumes.len();
    if n == 0 {
        0
    } else {
        volume_idx.unwrap_or(0).min(n - 1)
    }
}

/// 分区重生成：仅覆盖目标区。进度事件 total=1（chapters 区 total=批数），事件协议不变。
/// 多卷模式：core/world 全书共享（重生成后同步进各卷副本）；volume/chapters 只作用目标卷。
async fn regen_section_inner(
    app: AppHandle,
    state: &State<'_, AppState>,
    draft: &mut InspirationDraft,
    region: &str,
    volume_idx: Option<usize>,
    token: CancellationToken,
) -> Result<(), String> {
    let ctx = BpCtx::from_state(app, state, token)?;
    let asset = asset_brief(&ctx.data_dir, draft);
    let mut core = draft.blueprint.clone().expect("调用方已校验 blueprint 存在");
    let multi = !draft.volumes.is_empty();
    let idx = pick_volume_idx(draft, volume_idx);

    match region {
        "core" => {
            gen_core(&ctx, draft, &mut core, 1, 1, &asset).await?;
            if multi {
                sync_core_into_volumes(&core, &mut draft.volumes);
                mirror_first_volume(&mut core, &draft.volumes);
            }
        }
        "world" => {
            gen_world(&ctx, draft, &mut core, 1, 1, &asset).await?;
            if multi {
                sync_core_into_volumes(&core, &mut draft.volumes);
                mirror_first_volume(&mut core, &draft.volumes);
            }
        }
        "volume" => {
            if multi {
                let mut vbp = draft.volumes[idx].blueprint.clone();
                apply_core_shared(&core, &mut vbp);
                // 用前卷（不含本卷）作上下文，重出本卷卷名/梗概
                let context = format!("{}\n{}", asset, volume_context(&core, &draft.volumes[..idx]));
                gen_volume(&ctx, draft, &mut vbp, 1, 1, &context).await?;
                draft.volumes[idx].title = vbp.volume_title.clone();
                draft.volumes[idx].summary = vbp.volume_summary.clone();
                draft.volumes[idx].blueprint = vbp;
                mirror_first_volume(&mut core, &draft.volumes);
            } else {
                gen_volume(&ctx, draft, &mut core, 1, 1, &asset).await?;
            }
        }
        "chapters" => {
            if multi {
                let mut vbp = draft.volumes[idx].blueprint.clone();
                // 细纲必须使用最新共享设定（用户可能刚改过 core）
                apply_core_shared(&core, &mut vbp);
                // 跨卷移动可能把本卷清空（章数 0）；按目标字数恢复计划章数，避免"章数为 0"死路
                if vbp.chapter_count == 0 {
                    vbp.chapter_count = words_to_chapters(vbp.word_target.max(NEW_VOLUME_WORDS));
                }
                let batches = (vbp.chapter_count + CHAPTER_BATCH - 1) / CHAPTER_BATCH;
                let context = format!("{}\n{}", asset, volume_context(&core, &draft.volumes[..idx]));
                // 全书连续编号：偏移 = 目标卷之前所有卷的章节数
                let chapter_offset: u32 = draft.volumes[..idx]
                    .iter()
                    .map(|v| v.blueprint.chapter_count)
                    .sum();
                // v3.1：重生成细纲时同步写回本卷，强杀/取消也能恢复已生成部分
                let sync = VolumeSync {
                    idx,
                    title: vbp.volume_title.clone(),
                    summary: vbp.volume_summary.clone(),
                    word_target: vbp.word_target,
                };
                let res = gen_chapter_batches(&ctx, draft, &mut vbp, chapter_offset, 1, batches, &context, Some(sync)).await;
                draft.volumes[idx].blueprint = vbp;
                mirror_first_volume(&mut core, &draft.volumes);
                draft.blueprint = Some(core.clone());
                // 第 1 章细纲已变 → 旧试写稿失效（其他卷不影响开篇）
                if res.is_ok() && idx == 0 {
                    draft.preview_chapter = None;
                }
                save_draft_to(&ctx.data_dir, draft)?;
                res?;
            } else {
                // 按蓝图当前 chapterCount 重置细纲（与覆盖确认语义一致，见架构 §八.1）
                let batches = (core.chapter_count + CHAPTER_BATCH - 1) / CHAPTER_BATCH;
                let res = gen_chapter_batches(&ctx, draft, &mut core, 0, 1, batches, &asset, None).await;
                draft.blueprint = Some(core.clone());
                if res.is_ok() {
                    draft.preview_chapter = None;
                }
                save_draft_to(&ctx.data_dir, draft)?;
                res?;
            }
        }
        _ => unreachable!("validate_region 已收窄取值"),
    }
    draft.blueprint = Some(core);
    draft.stage = ID_STAGE_BLUEPRINTED.into();
    save_draft_to(&ctx.data_dir, draft)?;
    Ok(())
}

/* ---------- v3.0：试写开篇 / 添加卷 / 删除末卷 ---------- */

/// 试写用量 stage（归到 _inspiration 伪书槽）
const PREVIEW_STAGE: &str = "preview";
/// 新增卷默认目标字数（30 万字，用户可在蓝图页改）
const NEW_VOLUME_WORDS: u32 = 300_000;

/// v3.0：试写开篇——不建书，直接用第 1 卷第 1 章细纲生成 600~1000 字正文，
/// 存入 draft.previewChapter；失败/取消不写入（保持 None），不阻塞成书。
#[tauri::command]
pub async fn blueprint_preview_chapter(
    app: AppHandle,
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
) -> Result<InspirationDraft, String> {
    let core = draft.blueprint.clone().ok_or("还没有蓝图，请先完成蓝图再试写")?;
    let guard = take_inspiration_token(&state)?;
    let ctx = BpCtx::from_state(app, &state, guard.token().clone())?;
    let mut story = blueprint_set_to_story(&core, &draft.volumes, "preview");
    let item = story
        .outline
        .first()
        .cloned()
        .ok_or("还没有章节细纲，请先生成蓝图再试写")?;
    // 与正式初稿同源的注入：宪法 + 关键词命中的卡片/知识 + 既有资产 + 风格卡全文 + 共享世界观
    let match_text = format!("{}\n{}", item.title, item.summary);
    let mut injection = crate::inject::build_injection(
        &story.constitution,
        &crate::inject::match_cards(&match_text, &story.cards),
        &crate::inject::match_knowledge(&match_text, &story.knowledge),
        2000,
    );
    let asset = asset_brief(&ctx.data_dir, &draft);
    if !asset.trim().is_empty() {
        injection = format!("{injection}\n\n{asset}");
    }
    if let Some(r) = &draft.style_card_ref {
        if let Some(card) = storage::load_stylecard_any(&ctx.data_dir, &r.book_id, &r.card_id) {
            let block = prompt::stylecard_inject_block(&card);
            if !block.trim().is_empty() {
                injection = format!("{injection}\n\n{block}");
            }
        }
    }
    attach_shared_refs(&mut story, &draft.shared_world_ids, &ctx.data_dir);
    let world_block = crate::worlds::collect_shared_injection(&ctx.data_dir, &story);
    if !world_block.trim().is_empty() {
        injection = format!("{injection}\n\n{world_block}");
    }
    let (system, user, _mt) = prompt::draft_stage(&story, &item, 0, "", "", &injection, "", 5.0);
    // 试写只看文风，不需要完整一章：把初稿 prompt 的篇幅要求改成 600~1000 字
    let system = system.replace("篇幅 1500-2500 字", "篇幅 600-1000 字");
    let user = format!(
        "{user}\n\n【试写要求】这是成书前的开篇试写，只写本章开头部分，控制在 600~1000 字，结尾保留悬念钩子。"
    );
    let usage = llm::UsageCtx::new(&ctx.data_dir, INSPIRATION_BOOK, PREVIEW_STAGE, None);
    // 与正式初稿一致：有写作模型预设时优先用它，试写才代表成书文风
    let drafter = ctx.config.resolve_drafter();
    let out = llm::call_model(&drafter, &system, &user, 2000, Some(&ctx.token), Some(&usage)).await?;
    if ctx.token.is_cancelled() || out.trim() == "STOPPED" {
        return Err("STOPPED".into());
    }
    let text = out.trim();
    if text.is_empty() {
        return Err("试写失败，请重试".into());
    }
    draft.preview_chapter = Some(text.to_string());
    save_draft_to(&ctx.data_dir, &mut draft)?;
    Ok(draft)
}

/// v3.0：添加一卷（单卷书先转成两卷，再追加空卷；用户填卷名/梗概后单独生成细纲）
#[tauri::command]
pub fn blueprint_add_volume(state: State<'_, AppState>, mut draft: InspirationDraft) -> Result<InspirationDraft, String> {
    let core = draft.blueprint.clone().ok_or("还没有蓝图，请先生成蓝图")?;
    if draft.volumes.is_empty() && core.word_target > VOLUME_WORDS_MAX {
        // 旧版单卷蓝图可能超过 60 万字；先全部重生成自动分卷，避免手动加卷后单卷仍然超大
        return Err("当前单卷已超过 60 万字，请先点「全部重新生成」自动分卷，再添加卷".into());
    }
    if draft.volumes.is_empty() {
        let title = if core.volume_title.trim().is_empty() { "第 1 卷".to_string() } else { core.volume_title.trim().to_string() };
        draft.volumes.push(BlueprintVolume {
            title,
            summary: core.volume_summary.clone(),
            word_target: core.word_target.max(1),
            blueprint: core.clone(),
        });
    }
    if draft.volumes.len() >= 12 {
        return Err("最多 12 卷".into());
    }
    let n = draft.volumes.len();
    let title = format!("第 {} 卷", n + 1);
    let vbp = core_into_volume(&core, &title, "", NEW_VOLUME_WORDS);
    draft.volumes.push(BlueprintVolume {
        title,
        summary: String::new(),
        word_target: NEW_VOLUME_WORDS,
        blueprint: vbp,
    });
    // 总字数/总章数随卷变化（「全部重新生成」按此重新分卷）；新卷细纲为空，待用户点「重新生成」
    let total: u32 = draft.volumes.iter().map(|v| v.word_target).sum();
    let mut core = core;
    core.word_target = total;
    core.chapter_count = draft.volumes.iter().map(|v| v.blueprint.chapter_count).sum();
    draft.blueprint = Some(core);
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

/// v3.0：删除末卷；删到只剩 1 卷时回到单卷模式
#[tauri::command]
pub fn blueprint_remove_last_volume(state: State<'_, AppState>, mut draft: InspirationDraft) -> Result<InspirationDraft, String> {
    if draft.volumes.is_empty() {
        return Err("当前是单卷书，没有可删除的卷".into());
    }
    draft.volumes.pop();
    if draft.volumes.len() <= 1 {
        // 回到单卷模式：把剩下的那一卷写回 core（volumes 清空）
        if let Some(v) = draft.volumes.pop() {
            let mut bp = v.blueprint;
            bp.volume_title = v.title;
            bp.volume_summary = v.summary;
            bp.word_target = v.word_target;
            draft.blueprint = Some(bp);
        }
    } else if let Some(core) = draft.blueprint.as_mut() {
        mirror_first_volume(core, &draft.volumes);
        core.word_target = draft.volumes.iter().map(|v| v.word_target).sum();
    }
    if draft.active_volume >= draft.volumes.len() {
        draft.active_volume = draft.volumes.len().saturating_sub(1);
    }
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

/* ---------- v3.1：多卷生产力（插入/排序/合并/跨卷移动） ---------- */

/// 卷级操作后统一收口：只剩 1 卷回到单卷模式；否则刷新 core 镜像与总字数
fn normalize_volumes(draft: &mut InspirationDraft) {
    if draft.volumes.len() <= 1 {
        if let Some(v) = draft.volumes.pop() {
            let mut bp = v.blueprint;
            bp.volume_title = v.title;
            bp.volume_summary = v.summary;
            bp.word_target = v.word_target;
            draft.blueprint = Some(bp);
        }
        return;
    }
    if let Some(core) = draft.blueprint.as_mut() {
        core.word_target = draft.volumes.iter().map(|v| v.word_target).sum();
        mirror_first_volume(core, &draft.volumes);
    }
}

/// 在指定卷之后插入一个空卷（卷数上限 12；插入后全书章号自动重排）
fn insert_volume_at(draft: &mut InspirationDraft, after_idx: usize) -> Result<(), String> {
    let core = draft.blueprint.clone().ok_or("还没有蓝图，请先生成蓝图")?;
    if draft.volumes.is_empty() {
        return Err("单卷蓝图请先添加第二卷".into());
    }
    if draft.volumes.len() >= 12 {
        return Err("最多 12 卷".into());
    }
    let at = (after_idx + 1).min(draft.volumes.len());
    let title = format!("第 {} 卷", draft.volumes.len() + 1);
    let vbp = core_into_volume(&core, &title, "", NEW_VOLUME_WORDS);
    draft.volumes.insert(
        at,
        BlueprintVolume { title, summary: String::new(), word_target: NEW_VOLUME_WORDS, blueprint: vbp },
    );
    renumber_volume_titles(&mut draft.volumes);
    normalize_volumes(draft);
    Ok(())
}

/// 卷排序：把 from 卷移动到 to 位置（章号随全书顺序自动重排）
fn move_volume_in(draft: &mut InspirationDraft, from: usize, to: usize) -> Result<(), String> {
    let n = draft.volumes.len();
    if n < 2 {
        return Err("至少需要两卷才能排序".into());
    }
    if from >= n || to >= n {
        return Err("卷序号超出范围".into());
    }
    if from == to {
        return Ok(());
    }
    let v = draft.volumes.remove(from);
    draft.volumes.insert(to, v);
    renumber_volume_titles(&mut draft.volumes);
    normalize_volumes(draft);
    Ok(())
}

/// 合并卷：把 idx 卷并入相邻卷（非末卷并入下一卷，章节在前；末卷并入上一卷）
fn merge_volume_in(draft: &mut InspirationDraft, idx: usize) -> Result<(), String> {
    let n = draft.volumes.len();
    if n < 2 {
        return Err("至少需要两卷才能合并".into());
    }
    if idx >= n {
        return Err("卷序号超出范围".into());
    }
    if idx + 1 < n {
        let cur = draft.volumes.remove(idx);
        let next = &mut draft.volumes[idx];
        let mut chapters = cur.blueprint.chapters;
        chapters.extend(next.blueprint.chapters.drain(..));
        next.blueprint.chapters = chapters;
        next.blueprint.chapter_count = next.blueprint.chapters.len() as u32;
        next.word_target = next.word_target.saturating_add(cur.word_target);
        if next.summary.trim().is_empty() {
            next.summary = cur.summary.clone();
        }
    } else {
        let last = draft.volumes.pop().expect("n>=2 保证有末卷");
        let prev = draft.volumes.last_mut().expect("弹出末卷后仍有卷");
        prev.blueprint.chapters.extend(last.blueprint.chapters);
        prev.blueprint.chapter_count = prev.blueprint.chapters.len() as u32;
        prev.word_target = prev.word_target.saturating_add(last.word_target);
    }
    renumber_volume_titles(&mut draft.volumes);
    normalize_volumes(draft);
    Ok(())
}

/// 跨卷移动一章：direction>0 移到下一卷（成为其首章），<0 移到上一卷（成为其末章）
fn move_chapter_in(
    draft: &mut InspirationDraft,
    from_vol: usize,
    chapter_idx: usize,
    direction: i32,
) -> Result<(), String> {
    let n = draft.volumes.len();
    if n < 2 {
        return Err("单卷模式没有跨卷可移动".into());
    }
    if from_vol >= n {
        return Err("卷序号超出范围".into());
    }
    let to_vol = if direction > 0 { from_vol + 1 } else { from_vol.saturating_sub(1) };
    if to_vol >= n || to_vol == from_vol {
        return Ok(()); // 边界：首卷不能再上移、末卷不能再下移
    }
    let chapter = {
        let src = &mut draft.volumes[from_vol].blueprint;
        if chapter_idx >= src.chapters.len() {
            return Err("章节序号超出范围".into());
        }
        src.chapters.remove(chapter_idx)
    };
    if direction > 0 {
        draft.volumes[to_vol].blueprint.chapters.insert(0, chapter);
    } else {
        draft.volumes[to_vol].blueprint.chapters.push(chapter);
    }
    for vi in [from_vol, to_vol] {
        draft.volumes[vi].blueprint.chapter_count = draft.volumes[vi].blueprint.chapters.len() as u32;
    }
    renumber_volume_titles(&mut draft.volumes);
    normalize_volumes(draft);
    Ok(())
}

#[tauri::command]
pub fn blueprint_insert_volume(
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    after_idx: usize,
) -> Result<InspirationDraft, String> {
    insert_volume_at(&mut draft, after_idx)?;
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

#[tauri::command]
pub fn blueprint_move_volume(
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    from: usize,
    to: usize,
) -> Result<InspirationDraft, String> {
    move_volume_in(&mut draft, from, to)?;
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

#[tauri::command]
pub fn blueprint_merge_volume(
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    idx: usize,
) -> Result<InspirationDraft, String> {
    merge_volume_in(&mut draft, idx)?;
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

#[tauri::command]
pub fn blueprint_move_chapter(
    state: State<'_, AppState>,
    mut draft: InspirationDraft,
    from_vol: usize,
    chapter_idx: usize,
    direction: i32,
) -> Result<InspirationDraft, String> {
    move_chapter_in(&mut draft, from_vol, chapter_idx, direction)?;
    save_draft_to(&state.data_dir(), &mut draft)?;
    Ok(draft)
}

/// 蓝图生成成本粗估（token 数；与 usage 展示口径一致，不做价格换算）
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    pub calls: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

/// 按调用结构估算：核心 + 世界观 + 卷规划/卷大纲 + 细纲批。
/// 细纲批为粗略均值（共享上下文约 1800 prompt / 4000 completion 每批）。
pub fn estimate_blueprint_tokens(draft: &InspirationDraft) -> CostEstimate {
    let counts: Vec<u32> = if draft.volumes.is_empty() {
        let wt = resolve_word_target(draft);
        split_volume_words(wt).iter().map(|w| words_to_chapters(*w)).collect()
    } else {
        draft.volumes.iter().map(|v| v.blueprint.chapter_count).collect()
    };
    let multi = counts.len() > 1;
    let vols = counts.len() as u64;
    let batches: u64 = counts
        .iter()
        .map(|c| (*c as u64 + CHAPTER_BATCH as u64 - 1) / CHAPTER_BATCH as u64)
        .sum();
    let calls = 2 + if multi { 1 + vols } else { 1 } + batches;
    let prompt = 2000 + 2000 + if multi { 2500 + 1500 * vols } else { 1500 } + 1800 * batches;
    let completion = 3200 + 3000 + if multi { 3000 + 1200 * vols } else { 1200 } + 4000 * batches;
    CostEstimate { calls, prompt_tokens: prompt, completion_tokens: completion }
}

#[tauri::command]
pub fn blueprint_cost_estimate(draft: InspirationDraft) -> CostEstimate {
    estimate_blueprint_tokens(&draft)
}

/* ---------- v2.9：追问式访谈 ---------- */

#[tauri::command]
pub async fn interview_followup(state: State<'_, AppState>, draft: InspirationDraft) -> Result<FollowupResult, String> {
    // 轮次上限后端强制拒绝（前端第 2 轮后隐藏按钮双保险）
    if draft.followup_rounds >= FOLLOWUP_ROUNDS_MAX {
        return Err(format!("追问轮次已达上限（最多 {FOLLOWUP_ROUNDS_MAX} 轮）"));
    }
    // 字数预期必答维度未答 → 先引导补答而非追问（问题集里没有字数题时不拦，避免死路）
    let has_length_q = draft.questions.iter().any(|q| q.dimension == "length");
    let length_answered = draft
        .questions
        .iter()
        .enumerate()
        .any(|(i, q)| q.dimension == "length" && draft.answers.get(i).map(|a| !a.trim().is_empty()).unwrap_or(false));
    if has_length_q && !length_answered {
        return Err("请先回答字数预期，再进行追问".into());
    }
    let guard = take_inspiration_token(&state)?;
    followup_inner(&state, &draft, guard.token()).await
}

/// 追问任务：未配置 AI / 调用失败 / 解析失败（重试 1 次仍失败）/ 有效题 <2 → 降级返回
/// FollowupResult{questions:[], degraded:true}（业务态而非 Err，不中断流程、不清空既有问题）；
/// 仅用户取消返回 Err("STOPPED")
async fn followup_inner(
    state: &State<'_, AppState>,
    draft: &InspirationDraft,
    token: &CancellationToken,
) -> Result<FollowupResult, String> {
    let degraded = || Ok(FollowupResult { questions: vec![], degraded: true });
    let data_dir = state.data_dir();
    let usage = llm::UsageCtx::new(&data_dir, INSPIRATION_BOOK, INSPIRATION_STAGE, None);
    let Some(config) = llm::load_config_file(state).filter(|c| !c.api_key.trim().is_empty()) else {
        return degraded(); // 降级 1：未配置 AI
    };
    let (system, user) = followup_prompt(draft);
    let parsed = call_and_parse(&config, &system, &user, 1200, token, &usage, |_| true).await;
    if token.is_cancelled() {
        return Err("STOPPED".into());
    }
    // 降级 2/3：调用失败 / 解析失败（call_and_parse 内置重试 1 次）/ clamp 后有效题 <2
    let questions = parsed
        .and_then(|v| parse_questions(&v))
        .and_then(|qs| clamp_followup(&draft.questions, qs));
    match questions {
        Some(questions) => Ok(FollowupResult { questions, degraded: false }),
        None => degraded(),
    }
}

/* ---------- v2.9：跨书风格卡列举 ---------- */

/// 跨书遍历 novels/：跳过隐藏目录、灵感用量伪书槽与成书暂存残留；
/// 排序：书按 story.updated_at 降序（最近活跃在前），书内卡按 created_at 降序（list_stylecards_core 已排）
pub fn style_list_all_core(data_dir: &Path) -> Result<Vec<StyleCardListItem>, String> {
    let root = storage::books_dir(data_dir);
    let mut books: Vec<(String, Vec<StyleCardListItem>)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if storage::is_skippable_book_dir(&name) || name == INSPIRATION_BOOK {
                continue;
            }
            let Ok(story) = storage::load_story_from(data_dir, &name) else {
                continue; // 无 story.json / 损坏 → 非书目录，跳过
            };
            let Ok(cards) = storage::list_stylecards_core(data_dir, &name) else {
                continue;
            };
            if cards.is_empty() {
                continue;
            }
            let items = cards
                .into_iter()
                .map(|card| StyleCardListItem {
                    book_id: name.clone(),
                    book_title: story.title.clone(),
                    card,
                })
                .collect();
            books.push((story.updated_at, items));
        }
    }
    books.sort_by(|a, b| b.0.cmp(&a.0));
    let mut items: Vec<StyleCardListItem> = books.into_iter().flat_map(|(_, items)| items).collect();
    // v4.5：书内旧卡之后追加全局文风库中尚未出现的卡（同 id 去重，迁移后不重复展示）
    let mut existing: std::collections::HashSet<String> = items.iter().map(|i| i.card.id.clone()).collect();
    for card in storage::list_style_library_core(data_dir)? {
        if existing.insert(card.id.clone()) {
            items.push(StyleCardListItem { book_id: String::new(), book_title: "参考书库".into(), card });
        }
    }
    Ok(items)
}

#[tauri::command]
pub fn style_list_all(state: State<'_, AppState>) -> Result<Vec<StyleCardListItem>, String> {
    let dir = state.data_dir();
    // 顺带汇入书内旧卡（幂等），归档导入等升级后接入的旧卡也能出现在资产选区
    storage::migrate_stylecards_to_library(&dir);
    style_list_all_core(&dir)
}

/* ---------- v2.9：资产摘要（拼入蓝图各 prompt 的 user 消息；缺失静默跳过） ---------- */

/// 解析所选资产摘要：风格卡取 structure/prose 截断 400 字；共享库取条目标题清单并注明"已挂接，避免重复设定"。
/// 任务开始时解析一次；资产已删除 → 对应部分静默跳过（返回空段）
pub fn asset_brief(data_dir: &Path, draft: &InspirationDraft) -> String {
    let mut parts: Vec<String> = Vec::new();

    if let Some(r) = &draft.style_card_ref {
        if let Some(card) = storage::load_stylecard_any(data_dir, &r.book_id, &r.card_id) {
            parts.push(format!(
                "【既定文风】本书沿用既有的文风模板《{}》。情节结构规律：{}；文笔风格特征：{}。生成内容请与该文风保持一致。",
                card.name,
                truncate(card.structure.trim(), ASSET_TRUNC),
                truncate(card.prose.trim(), ASSET_TRUNC)
            ));
            // v4.7.4：参考书人设进入核心设定生成——人物卡按参考书人设重新塑造，而不是照抄
            let is_reference = card.kind == "reference"
                || !card.plot.trim().is_empty()
                || !card.character_sheet.trim().is_empty()
                || !card.world_setting.trim().is_empty()
                || !card.outline.trim().is_empty();
            if is_reference {
                let profile = if !card.character_sheet.trim().is_empty() {
                    card.character_sheet.trim().to_string()
                } else {
                    // 旧卡人物档案为空时，退化使用已提炼的人物手法与剧情主线
                    format!(
                        "人物塑造手法：{}\n剧情主线：{}",
                        card.characters.trim(),
                        card.plot.trim()
                    )
                };
                if !profile.trim().is_empty() {
                    parts.push(format!(
                        "【参考书人设参考】生成本书的人物卡/角色时，请借鉴以下人物档案中的身份定位、核心目标、性格特征、人物关系与成长弧光：\n{}\n要求：按本书题材重新命名与改写，禁止照搬人名与原文；主角仍须与访谈答案一致。",
                        truncate(profile.trim(), ASSET_CHAR_TRUNC)
                    ));
                }
            }
        }
    }

    // v4.7.7：独立参考人设——从参考书分离出来的人设卡，可在新建书时多选复用
    if !draft.reference_persona_ids.is_empty() {
        let mut blocks: Vec<String> = Vec::new();
        for id in &draft.reference_persona_ids {
            let Some(card) = storage::load_style_library_core(data_dir, id) else {
                continue; // 卡片已删除 → 静默跳过
            };
            let profile = if !card.character_sheet.trim().is_empty() {
                card.character_sheet.trim()
            } else {
                card.characters.trim()
            };
            if profile.trim().is_empty() {
                continue;
            }
            blocks.push(format!(
                "《{}》：\n{}",
                card.name,
                truncate(profile, ASSET_CHAR_TRUNC)
            ));
        }
        if !blocks.is_empty() {
            parts.push(format!(
                "【参考人设】生成本书人物卡/角色时，请借鉴以下人设的身份定位、核心目标、性格特征、人物关系与成长弧光；如与本书题材冲突，保留人物内核并按本书设定调整姓名与背景：\n{}",
                blocks.join("\n\n")
            ));
        }
    }

    if !draft.shared_world_ids.is_empty() {
        let mut lib_names: Vec<String> = Vec::new();
        let mut entry_titles: Vec<String> = Vec::new();
        for id in &draft.shared_world_ids {
            let Ok(root) = storage::world_root(data_dir, id) else {
                continue; // 非法 id / 库已删除 → 静默跳过
            };
            if let Ok(raw) = std::fs::read_to_string(root.join("world.json")) {
                if let Ok(meta) = serde_json::from_str::<WorldMeta>(&raw) {
                    lib_names.push(meta.name);
                }
            }
            if let Ok(rd) = std::fs::read_dir(root.join("entries")) {
                for item in rd.filter_map(|e| e.ok()) {
                    let p = item.path();
                    if !p.extension().map(|x| x == "json").unwrap_or(false) {
                        continue;
                    }
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        if let Ok(entry) = serde_json::from_str::<WorldEntry>(&raw) {
                            if !entry.title.trim().is_empty() {
                                entry_titles.push(entry.title);
                            }
                        }
                    }
                }
            }
        }
        if !lib_names.is_empty() {
            parts.push(format!(
                "【已挂接共享世界观】本书已挂接共享世界观库「{}」，以下条目为既定设定，请直接沿用、不要另造重复设定：{}。",
                lib_names.join("、"),
                entry_titles.join("、")
            ));
        }
    }

    parts.join("\n")
}

/// v2.9：成书资产挂接——共享世界观写 story.sharedRefs（既有 world_mount 语义；缺失/非法 id 静默跳过）
pub fn attach_shared_refs(story: &mut Story, world_ids: &[String], data_dir: &Path) {
    for id in world_ids {
        // 去重：重复勾选/重复传入不产生重复挂接（与 world_mount 幂等语义一致）
        if story.shared_refs.iter().any(|r| &r.world_id == id) {
            continue;
        }
        let Ok(root) = storage::world_root(data_dir, id) else {
            continue;
        };
        if root.join("world.json").exists() {
            story.shared_refs.push(WorldRef {
                world_id: id.clone(),
                excluded: vec![],
                synced_at: None,
            });
        }
    }
}

/// v2.9：把所选风格卡深拷贝进暂存书目录（新 id，随书归档自洽），返回新卡 id。
/// 源卡已被删除 → 返回 None（静默跳过，不阻塞成书）
pub fn copy_stylecard_into(data_dir: &Path, tmp_dir: &Path, src: &StyleCardRef) -> Result<Option<String>, String> {
    let Some(mut card) = storage::load_stylecard_any(data_dir, &src.book_id, &src.card_id) else {
        return Ok(None);
    };
    let new_id = storage::new_stylecard_id();
    card.id = new_id.clone();
    let sc_dir = tmp_dir.join("stylecards");
    std::fs::create_dir_all(&sc_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let json = serde_json::to_string_pretty(&card).map_err(|e| format!("序列化失败：{e}"))?;
    storage::atomic_write(&sc_dir.join(format!("{new_id}.json")), &json)?;
    Ok(Some(new_id))
}

/* ---------- 成书（暂存目录 + rename 原子落盘） ---------- */

/// v2.9：扩展可选参数 styleCardRef/sharedWorldIds（不传即 v2.8 语义等价）。
/// 资产挂接全部发生在 tmp_dir 内、rename 之前（story.json 序列化前改内存结构、卡文件写进暂存目录），
/// 成书原子性不变：rename 成功则资产齐备，失败清残留无痕迹。资产缺失静默跳过。
/// 成书后草稿删除由前端按 draft.id 调 blueprint_draft_delete（P1 多草稿只删对应项）。
#[tauri::command]
pub fn blueprint_create_book(
    state: State<'_, AppState>,
    mut blueprint: Blueprint,
    volumes: Option<Vec<BlueprintVolume>>,
    preview_chapter: Option<String>,
    style_card_ref: Option<StyleCardRef>,
    shared_world_ids: Option<Vec<String>>,
) -> Result<Story, String> {
    let volumes = volumes.unwrap_or_default();
    // 双端校验：失败返回错误，草稿保留
    validate_blueprint_set(&blueprint, &volumes)?;
    let dir = state.data_dir();
    let _g = storage::write_lock(); // 目录 rename 序列持锁，防并发成书竞争
    let book_id = uuid::Uuid::new_v4().to_string();
    let mut story = blueprint_set_to_story(&blueprint, &volumes, &book_id);
    // v3.0：多卷时 blueprint.json 的 core 镜像第 1 卷（单卷兼容语义）
    if !volumes.is_empty() {
        mirror_first_volume(&mut blueprint, &volumes);
    }
    let tmp_dir = storage::books_dir(&dir).join(format!(".tmp-bp-{}", &book_id[..8]));
    let final_dir = storage::books_dir(&dir).join(&book_id);
    let _ = std::fs::remove_dir_all(&tmp_dir); // 兜底清残留
    // v3.0：试写稿（空 = 不写入）
    let preview = preview_chapter.unwrap_or_default();

    let write = (|| -> Result<(), String> {
        std::fs::create_dir_all(tmp_dir.join("chapters")).map_err(|e| format!("创建暂存目录失败：{e}"))?;
        // v2.9：资产挂接（缺失静默跳过）
        if let Some(r) = &style_card_ref {
            if let Some(new_id) = copy_stylecard_into(&dir, &tmp_dir, r)? {
                story.style_card_id = Some(new_id);
            }
        }
        attach_shared_refs(&mut story, &shared_world_ids.unwrap_or_default(), &dir);
        // v3.0：试写稿写入第 1 卷第 1 章正文（先更新字数，再序列化 story.json）
        let mut first_written = false;
        for (vi, v) in story.volumes.iter_mut().enumerate() {
            for (ci, c) in v.chapters.iter_mut().enumerate() {
                let body = if !first_written && vi == 0 && ci == 0 && !preview.trim().is_empty() {
                    first_written = true;
                    c.word_count = crate::types::count_words(&preview);
                    preview.clone()
                } else {
                    String::new()
                };
                storage::atomic_write(&tmp_dir.join("chapters").join(format!("{}.md", c.id)), &body)?;
            }
        }
        let sjson = serde_json::to_string_pretty(&story).map_err(|e| format!("序列化失败：{e}"))?;
        storage::atomic_write(&tmp_dir.join("story.json"), &sjson)?;
        let bjson = serde_json::to_string_pretty(&blueprint).map_err(|e| format!("序列化失败：{e}"))?;
        storage::atomic_write(&tmp_dir.join("blueprint.json"), &bjson)?;
        if !volumes.is_empty() {
            let vjson = serde_json::to_string_pretty(&volumes).map_err(|e| format!("序列化失败：{e}"))?;
            storage::atomic_write(&tmp_dir.join("blueprint-volumes.json"), &vjson)?;
        }
        Ok(())
    })();

    if let Err(e) = write {
        // 任何一步失败 → 清残留，不产生任何新书痕迹，草稿仍在
        let _ = std::fs::remove_dir_all(&tmp_dir);
        eprintln!("灵感成书失败：{e}");
        return Err("创建书籍失败，请重试".into());
    }
    if let Err(e) = std::fs::rename(&tmp_dir, &final_dir) {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        eprintln!("灵感成书 rename 失败：{e}");
        return Err("创建书籍失败，请重试".into());
    }
    Ok(story)
}

/// 读取书内蓝图原文（只读；无则 None）
#[tauri::command]
pub fn blueprint_read(state: State<'_, AppState>, book_id: String) -> Result<Option<Blueprint>, String> {
    // ':' 拦截裸盘符（Windows 下 Path::join("C:") 会替换基路径）
    if book_id.is_empty()
        || book_id.contains('/')
        || book_id.contains('\\')
        || book_id.contains("..")
        || book_id.contains(':')
    {
        return Err("非法的书籍标识".into());
    }
    let path = storage::blueprint_path(&state.data_dir(), &book_id);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path).map_err(|_| "读取蓝图失败".to_string())?;
    serde_json::from_str(&raw).map(Some).map_err(|_| "蓝图解析失败".to_string())
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-inspire-test-{tag}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample_blueprint() -> Blueprint {
        Blueprint {
            title: "末世大厨".into(),
            genre: "末世种田".into(),
            premise: "会厨艺的护士在末世开灶台".into(),
            protagonist: "林小满，急诊科护士".into(),
            conflict: "物资匮乏与人心的拉扯".into(),
            tone: "温暖治愈带爽感".into(),
            world_brief: "大灾变后的聚居地时代".into(),
            word_target: 200000,
            chapter_count: 80,
            constitution: "以烟火气对抗末世寒意".into(),
            cards: vec![
                BlueprintCard {
                    kind: "character".into(),
                    title: "林小满".into(),
                    aliases: vec!["小满".into()],
                    fields: vec![CardField { label: "身份".into(), value: "护士".into() }],
                    notes: None,
                },
                BlueprintCard {
                    kind: "location".into(),
                    title: "东风聚居地".into(),
                    aliases: vec![],
                    fields: vec![],
                    notes: None,
                },
            ],
            world_entries: vec![BlueprintWorldEntry {
                kind: "location".into(),
                title: "东风聚居地".into(),
                aliases: vec![],
                content: "城区边缘的幸存者营地".into(),
            }],
            volume_title: "第一卷 灶火初燃".into(),
            volume_summary: "主角落脚聚居地，以厨艺立足".into(),
            chapters: vec![
                BlueprintChapter {
                    title: "第一章 冷灶".into(),
                    summary: "主角抵达聚居地".into(),
                    hook_type: Some("悬念反转".into()),
                    placeholder: false,
                },
                BlueprintChapter {
                    title: "第二章 热汤".into(),
                    summary: "一碗热汤换来住处".into(),
                    hook_type: Some("不合法钩子".into()),
                    placeholder: false,
                },
            ],
        }
    }

    /* ----- words_to_chapters / parse_word_target / resolve_word_target ----- */

    #[test]
    fn test_words_to_chapters_clamp() {
        assert_eq!(words_to_chapters(0), 20, "下限 20");
        assert_eq!(words_to_chapters(1000), 20, "不足一章也保底 20");
        assert_eq!(words_to_chapters(50_000), 20, "恰好 20 章");
        assert_eq!(words_to_chapters(50_001), 21);
        assert_eq!(words_to_chapters(200_000), 80, "20 万字 → 80 章");
        assert_eq!(words_to_chapters(500_000), 200, "50 万字 → 200 章（P0 单卷容纳）");
        assert_eq!(words_to_chapters(750_000), 300);
        assert_eq!(words_to_chapters(1_000_000), 300, "上限 300");
    }

    /* ----- v3.0：多卷拆分 / 卷规划解析 / 多卷映射 ----- */

    #[test]
    fn test_volume_split_threshold_and_cap() {
        assert_eq!(volume_count_for_words(750_000), 1, "75 万仍单卷");
        assert_eq!(volume_count_for_words(750_001), 2, "超过 75 万进多卷");
        assert_eq!(volume_count_for_words(2_000_000), 4, "200 万 → 4 卷");
        // 极端值不得溢出（u32::MAX 会被后端在开跑前拒绝）
        assert_eq!(volume_count_for_words(u32::MAX), 7159);
        assert_eq!(split_volume_words(200_000), vec![200_000], "单卷原样");
        let v = split_volume_words(2_000_000);
        assert_eq!(v.len(), 4);
        assert_eq!(v.iter().sum::<u32>(), 2_000_000, "分卷字数之和 = 总量");
        assert!(v.iter().all(|w| *w <= VOLUME_WORDS_MAX), "每卷 ≤ 60 万");
        // 不能整除时余数按卷序 +1
        let v2 = split_volume_words(1_200_001);
        assert_eq!(v2.len(), 3);
        assert_eq!(v2.iter().sum::<u32>(), 1_200_001);
        assert!(v2[0] >= v2[2]);
    }

    #[test]
    fn test_parse_volume_plan_fills_missing_and_clamps() {
        let targets = vec![500_000, 500_000, 500_000, 500_000];
        // 模型只给 2 卷 → 其余补齐
        let v = serde_json::json!({"volumes":[
            {"title":"风起","summary":"开篇","wordTarget":500000},
            {"title":"云涌","summary":"发展","wordTarget":500000}
        ]});
        let parsed = parse_volume_plan(&v, &targets);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].0, "风起");
        assert_eq!(parsed[2].0, "第 3 卷", "缺卷自动补名");
        assert_eq!(parsed[2].2, 500_000, "缺卷用计划字数");
        // 模型字数一律不采信（过小/过大都回落计划均分值，保证每卷 ≤ 60 万且总和不变）
        let bad = serde_json::json!({"volumes":[{"title":"甲","summary":"乙","wordTarget":10}]});
        let parsed = parse_volume_plan(&bad, &targets);
        assert_eq!(parsed[0].2, 500_000);
        let huge = serde_json::json!({"volumes":[{"title":"甲","summary":"乙","wordTarget":99999999}]});
        assert_eq!(parse_volume_plan(&huge, &targets)[0].2, 500_000);
        assert!(parse_volume_plan(&huge, &targets).iter().all(|p| p.2 <= VOLUME_WORDS_MAX));
        // 完全不是数组 → 全部兜底
        let parsed_none = parse_volume_plan(&Value::Null, &targets);
        assert_eq!(parsed_none.len(), 4);
        assert!(parsed_none.iter().all(|p| !p.0.is_empty() && !p.1.is_empty()));
    }

    #[test]
    fn test_placeholder_volumes_global_numbering() {
        let core = sample_blueprint();
        let vols = placeholder_volumes(
            &core,
            vec![
                ("第一卷".into(), "开篇".into(), 100_000),
                ("第二卷".into(), "展开".into(), 100_000),
            ],
        );
        assert_eq!(vols.len(), 2);
        let per = words_to_chapters(100_000);
        assert_eq!(vols[0].blueprint.chapter_count, per);
        assert_eq!(vols[0].blueprint.chapters[0].title, "第 1 章");
        // 全书连续编号：第二卷首个章号 = 第一卷章数 + 1
        assert_eq!(vols[1].blueprint.chapters[0].title, format!("第 {} 章", per + 1));
        assert!(vols
            .iter()
            .flat_map(|v| v.blueprint.chapters.iter())
            .all(|c| c.placeholder && c.summary == PLACEHOLDER_SUMMARY));
        assert_eq!(vols[1].title, "第二卷");
    }

    #[test]
    fn test_blueprint_set_to_story_multi_mapping() {        let core = sample_blueprint();
        let mut v1 = core_into_volume(&core, "第一卷 灶火", "开篇立足", 300_000);
        v1.chapter_count = 2;
        v1.chapters = core.chapters.clone();
        let mut v2 = core_into_volume(&core, "第二卷 风起", "走出聚居地", 200_000);
        v2.chapter_count = 1;
        v2.chapters = vec![BlueprintChapter { title: "第三卷首章".into(), summary: "踏上旅途".into(), hook_type: None, placeholder: false }];
        let volumes = vec![
            BlueprintVolume { title: "第一卷 灶火".into(), summary: "开篇立足".into(), word_target: 300_000, blueprint: v1 },
            BlueprintVolume { title: "第二卷 风起".into(), summary: "走出聚居地".into(), word_target: 200_000, blueprint: v2 },
        ];
        let story = blueprint_set_to_story(&core, &volumes, "multi-book");
        assert_eq!(story.volumes.len(), 2, "多卷映射出两卷");
        assert_eq!(story.volumes[0].title, "第一卷 灶火");
        assert_eq!(story.volumes[1].title, "第二卷 风起");
        assert_eq!(story.volumes[0].chapters.len(), 2);
        assert_eq!(story.volumes[1].chapters.len(), 1);
        assert_eq!(story.outline.len(), 3, "outline 全书连续");
        assert_eq!(story.outline[2].title, "第三卷首章");
        // v3.2：每卷大纲取卷梗概；全书大纲按卷汇总
        assert_eq!(story.volumes[0].outline, "开篇立足");
        assert_eq!(story.volumes[1].outline, "走出聚居地");
        assert!(story.book_outline.contains("开篇立足") && story.book_outline.contains("走出聚居地"));
        // 共享资产来自 core
        assert_eq!(story.title, "末世大厨");
        assert!(!story.cards.is_empty());
        // 空 volumes 回退旧单卷映射
        let single = blueprint_set_to_story(&core, &[], "single");
        assert_eq!(single.volumes.len(), 1);
    }

    #[test]
    fn test_validate_blueprint_set_multi() {
        let core = sample_blueprint();
        assert!(validate_blueprint_set(&core, &[]).is_ok());
        let mut vbp = core_into_volume(&core, "第一卷", "梗概", 200_000);
        let mut bad = vbp.clone();
        bad.chapters = vec![BlueprintChapter { title: "".into(), summary: "".into(), hook_type: None, placeholder: false }];
        let volumes = vec![BlueprintVolume { title: "第一卷".into(), summary: "梗概".into(), word_target: 200_000, blueprint: bad }];
        assert!(validate_blueprint_set(&core, &volumes).is_err(), "空章标题必须报错");
        vbp.chapters = core.chapters.clone();
        let volumes = vec![BlueprintVolume { title: "第一卷".into(), summary: "梗概".into(), word_target: 200_000, blueprint: vbp }];
        assert!(validate_blueprint_set(&core, &volumes).is_ok());
    }

    /// v4.0.1（R-01）：占位章纲无论文案是否非空，都不得通过成书校验
    #[test]
    fn test_validate_rejects_placeholder_chapters() {
        let mut core = sample_blueprint();
        core.chapters = placeholder_chapters(0, 2, 0);
        let err = validate_blueprint(&core).unwrap_err();
        assert!(err.contains("占位章纲"), "单卷校验应拦截占位章纲：{err}");
        assert!(validate_blueprint_set(&core, &[]).is_err(), "空 volumes 走单卷校验");

        let core2 = sample_blueprint();
        let mut vbp = core_into_volume(&core2, "第一卷", "梗概", 100_000);
        vbp.chapters = placeholder_chapters(0, 2, 0);
        let volumes = vec![BlueprintVolume { title: "第一卷".into(), summary: "梗概".into(), word_target: 100_000, blueprint: vbp }];
        let err = validate_blueprint_set(&core2, &volumes).unwrap_err();
        assert!(err.contains("占位章纲"), "多卷校验应拦截占位章纲：{err}");
    }

    /// v4.0.1（R-10）：卷规划占位 → 成书被拒 → 逐卷替换章纲后成书通过（端到端语义）
    #[test]
    fn test_plan_only_placeholder_blocks_then_allows_after_replace() {
        let core = sample_blueprint();
        let mut vols = placeholder_volumes(&core, vec![("第一卷".into(), "开篇".into(), 50_000)]);
        let err = validate_blueprint_set(&core, &vols).unwrap_err();
        assert!(err.contains("占位章纲"), "未生成细纲前必须禁止成书：{err}");
        // 模拟「生成本卷章纲」：替换为真实章纲
        let count = vols[0].blueprint.chapter_count;
        vols[0].blueprint.chapters = (1..=count)
            .map(|i| BlueprintChapter {
                title: format!("真第{i}章"),
                summary: format!("真实要点{i}"),
                hook_type: None,
                placeholder: false,
            })
            .collect();
        assert!(validate_blueprint_set(&core, &vols).is_ok(), "替换真实章纲后应可成书");
    }

    /// v4.0.1（R-03）：旧草稿只有占位文案时，读入阶段回填 placeholder 标志
    #[test]
    fn test_mark_legacy_placeholders_backfills_flag() {
        let mut bp = sample_blueprint();
        bp.chapters.push(BlueprintChapter {
            title: "第 2 章".into(),
            summary: PLACEHOLDER_SUMMARY.into(),
            hook_type: None,
            placeholder: false,
        });
        let mut draft = InspirationDraft { blueprint: Some(bp.clone()), ..Default::default() };
        mark_legacy_placeholders(&mut draft);
        let chapters = &draft.blueprint.as_ref().unwrap().chapters;
        assert!(chapters.last().unwrap().placeholder, "旧占位文案应回填为 placeholder");
        assert!(!chapters[0].placeholder, "真实章纲不受影响");
        // 卷内草稿同样回填
        let mut vbp = core_into_volume(&bp, "第一卷", "梗概", 100_000);
        vbp.chapters = placeholder_chapters(0, 1, 0);
        let mut draft2 = InspirationDraft {
            volumes: vec![BlueprintVolume { title: "第一卷".into(), summary: "梗概".into(), word_target: 100_000, blueprint: vbp }],
            ..Default::default()
        };
        mark_legacy_placeholders(&mut draft2);
        assert!(draft2.volumes[0].blueprint.chapters.iter().all(|c| c.placeholder));
    }

    #[test]
    fn test_volume_context_only_includes_prior_volumes() {
        let core = sample_blueprint();
        let mut v1 = core_into_volume(&core, "第一卷", "第一卷梗概", 200_000);
        v1.chapters = core.chapters.clone();
        let prior = vec![BlueprintVolume { title: "第一卷".into(), summary: "第一卷梗概".into(), word_target: 200_000, blueprint: v1 }];
        let ctx = volume_context(&core, &prior);
        assert!(ctx.contains("第一卷梗概"));
        assert!(ctx.contains("全书主线"), "包含全书主线");
        assert!(!ctx.contains("第二卷"), "当前卷不在回顾里");
    }

    #[test]
    fn test_apply_core_shared_preserves_volume_fields() {
        let core = sample_blueprint();
        let mut vbp = core_into_volume(&core, "第一卷", "卷梗概", 200_000);
        vbp.chapters = core.chapters.clone();
        // 模拟用户只改 core
        let mut new_core = core.clone();
        new_core.premise = "新的核心梗概".into();
        apply_core_shared(&new_core, &mut vbp);
        assert_eq!(vbp.premise, "新的核心梗概", "共享字段被覆盖");
        assert_eq!(vbp.volume_title, "第一卷", "卷名不受影响");
        assert_eq!(vbp.volume_summary, "卷梗概", "卷梗概不受影响");
        assert_eq!(vbp.chapters.len(), core.chapters.len(), "本卷细纲不受影响");
    }

    #[test]
    fn test_pick_volume_idx_clamps() {
        let mut d = InspirationDraft::default();
        assert_eq!(pick_volume_idx(&d, None), 0, "单卷 = 第 0 卷");
        d.volumes = vec![
            BlueprintVolume::default(),
            BlueprintVolume::default(),
            BlueprintVolume::default(),
        ];
        assert_eq!(pick_volume_idx(&d, Some(2)), 2);
        assert_eq!(pick_volume_idx(&d, Some(99)), 2, "越界夹到末卷");
        assert_eq!(pick_volume_idx(&d, None), 0);
    }

    #[test]
    fn test_parse_word_target() {
        assert_eq!(parse_word_target("20 万"), 200_000);
        assert_eq!(parse_word_target("50万"), 500_000);
        assert_eq!(parse_word_target("200000"), 200_000);
        assert_eq!(parse_word_target("30 万字"), 300_000);
        assert_eq!(parse_word_target(""), 0);
        assert_eq!(parse_word_target("随便写的"), 0);
    }

    #[test]
    fn test_resolve_word_target_priority() {
        // 优先 blueprint.wordTarget
        let mut d = InspirationDraft::default();
        d.blueprint = Some(Blueprint { word_target: 300_000, ..Default::default() });
        assert_eq!(resolve_word_target(&d), 300_000);
        // 其次访谈字数题答案
        d.blueprint = None;
        d.questions = vec![InterviewQuestion {
            dimension: "length".into(),
            ..Default::default()
        }];
        d.answers = vec!["50 万".into()];
        assert_eq!(resolve_word_target(&d), 500_000);
        // 都没有 → 默认 20 万
        d.answers = vec![String::new()];
        assert_eq!(resolve_word_target(&d), 200_000);
    }

    /* ----- 保底六问 / clamp ----- */

    #[test]
    fn test_fallback_questions_six_dims() {
        let qs = fallback_questions();
        assert_eq!(qs.len(), 6, "保底六问");
        let dims: Vec<&str> = qs.iter().map(|q| q.dimension.as_str()).collect();
        for d in ["genre", "protagonist", "goal", "hook", "length", "world"] {
            assert!(dims.contains(&d), "缺维度 {d}");
        }
        let len = qs.iter().find(|q| q.dimension == "length").unwrap();
        assert!(len.required, "字数题必答");
        assert_eq!(len.options, vec!["10 万", "20 万", "30 万", "50 万"]);
    }

    #[test]
    fn test_clamp_questions_pads_and_truncates() {
        // 2 题 → 补保底维度到 5 题
        let qs = vec![
            InterviewQuestion { dimension: "genre".into(), kind: "single".into(), text: "类型".into(), ..Default::default() },
            InterviewQuestion { dimension: "protagonist".into(), kind: "text".into(), text: "主角".into(), ..Default::default() },
        ];
        let clamped = clamp_questions(qs);
        assert_eq!(clamped.len(), 5);
        let dims: Vec<&str> = clamped.iter().map(|q| q.dimension.as_str()).collect();
        assert!(!dims.contains(&"genre") || dims.iter().filter(|d| **d == "genre").count() == 1);
        assert!(dims.contains(&"length"), "缺字数题必须补上");
        // 12 题 → 截断 10
        let many: Vec<InterviewQuestion> = (0..12)
            .map(|i| InterviewQuestion { text: format!("问题{i}"), dimension: format!("d{i}"), ..Default::default() })
            .collect();
        assert_eq!(clamp_questions(many).len(), 10);
        // 非法 kind 规范化为 text
        let bad = vec![InterviewQuestion { kind: "radio".into(), text: "x".into(), ..Default::default() }];
        let clamped_bad = clamp_questions(bad);
        assert_eq!(clamped_bad[0].kind, "text");
    }

    #[test]
    fn test_clamp_questions_truncate_keeps_length() {
        // 12 题且字数题排在第 12 位（pos=11 ≥ 10）→ 截断时字数题必须保留
        let mut many: Vec<InterviewQuestion> = (0..11)
            .map(|i| InterviewQuestion { text: format!("问题{i}"), dimension: format!("d{i}"), ..Default::default() })
            .collect();
        many.push(InterviewQuestion {
            text: "预计写多少字？".into(),
            kind: "single".into(),
            dimension: "length".into(),
            options: LENGTH_OPTIONS.iter().map(|s| s.to_string()).collect(),
            required: true,
            ..Default::default()
        });
        let clamped = clamp_questions(many);
        assert_eq!(clamped.len(), 10);
        assert_eq!(clamped[9].dimension, "length", "字数题保留在末位");
        assert!(clamped[9].required, "字数题必答属性不丢");
        // 字数题在前 10 位时顺序自然保留，不重复追加
        let mut front: Vec<InterviewQuestion> = vec![InterviewQuestion {
            text: "预计写多少字？".into(),
            kind: "single".into(),
            dimension: "length".into(),
            ..Default::default()
        }];
        front.extend((0..11).map(|i| InterviewQuestion { text: format!("问题{i}"), dimension: format!("d{i}"), ..Default::default() }));
        let clamped_front = clamp_questions(front);
        assert_eq!(clamped_front.len(), 10);
        assert_eq!(
            clamped_front.iter().filter(|q| q.dimension == "length").count(),
            1,
            "字数题恰好一份"
        );
    }

    /// 真实 API 卷规划验证（默认忽略，会消耗真实额度）：
    /// `$env:NW_CONFIG_PATH="...config.json"; cargo test live_volume_plan_validation -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_volume_plan_validation() {
        let path = std::env::var("NW_CONFIG_PATH").expect("需设置 NW_CONFIG_PATH 指向 config.json");
        let raw = std::fs::read_to_string(&path).expect("读取配置失败");
        let app_cfg: crate::types::AppConfig = serde_json::from_str(&raw).expect("解析配置失败");
        let mut cfg = app_cfg.llm.resolve_drafter();
        // v4.0.1（R-02）：config.json 的 apiKey 可能已 DPAPI 加密，测试前先解密
        cfg.api_key = crate::llm::decrypt_secret(&cfg.api_key);
        assert!(!cfg.api_key.trim().is_empty(), "配置中缺少 apiKey");

        let core = sample_blueprint();
        let mut draft = InspirationDraft::default();
        draft.idea = "末世背景下，一位急诊科护士靠厨艺把散落的幸存者重新聚成一个有烟火气的社区。".into();
        draft.questions = vec![
            InterviewQuestion { id: "q1".into(), text: "类型题材？".into(), kind: "single".into(), dimension: "genre".into(), required: true, ..Default::default() },
            InterviewQuestion { id: "q2".into(), text: "主角是谁？".into(), kind: "single".into(), dimension: "protagonist".into(), required: true, ..Default::default() },
            InterviewQuestion { id: "q3".into(), text: "核心爽点？".into(), kind: "single".into(), dimension: "hook".into(), ..Default::default() },
            InterviewQuestion { id: "q4".into(), text: "字数预期？".into(), kind: "single".into(), dimension: "length".into(), required: true, ..Default::default() },
        ];
        draft.answers = vec![
            "末世种田 + 美食经营".into(),
            "林小满，急诊科护士，锅铲与手术刀都拿得稳".into(),
            "用一顿热饭化解冲突、收服人心".into(),
            "130 万字".into(),
        ];

        let total = 1_300_000u32;
        let targets = split_volume_words(total);
        assert_eq!(targets.len(), 3, "130 万字应拆成 3 卷");
        let (system, user) = volume_plan_prompt(&draft, &core, total, &targets, "");
        println!("prompt：system {} 字 / user {} 字", system.chars().count(), user.chars().count());

        let out = crate::llm::call_model(&cfg, &system, &user, 4000, None, None)
            .await
            .expect("真实 API 调用失败");
        println!("原始输出 {} 字：\n{}", out.chars().count(), out);

        let v = crate::prompt::parse_llm_json(&out).expect("模型输出不是合法 JSON");
        let plans = parse_volume_plan(&v, &targets);
        println!("解析结果：{} 卷 / 目标 {} 卷", plans.len(), targets.len());
        for (i, (title, summary, words)) in plans.iter().enumerate() {
            println!("第{}卷《{}》 {}字 梗概{}字：{}", i + 1, title, words, summary.chars().count(), summary);
        }
        assert_eq!(plans.len(), targets.len());
        assert!(plans.iter().all(|(t, s, _)| !t.trim().is_empty() && s.chars().count() >= 40), "卷名/梗概不能为空且梗概需足够具体");
    }

    /* ----- BUG-1/BUG-2 修复配套：语义校验与降级判定 ----- */

    #[test]
    fn test_core_has_content() {
        // 宪法非空 → 有效
        let v: Value = serde_json::from_str(r#"{"constitution":"规则一二三"}"#).unwrap();
        assert!(core_has_content(&v));
        // 有非空标题卡 → 有效
        let v: Value = serde_json::from_str(r#"{"cards":[{"title":"林小满","fields":[]}]}"#).unwrap();
        assert!(core_has_content(&v));
        // 全空对象 → 无效（触发重试）
        let v: Value = serde_json::from_str("{}").unwrap();
        assert!(!core_has_content(&v));
        // 卡片全为空标题 → 无效
        let v: Value = serde_json::from_str(r#"{"cards":[{"title":""}]}"#).unwrap();
        assert!(!core_has_content(&v));
        // 非对象 → 无效
        let v: Value = serde_json::from_str("[1,2]").unwrap();
        assert!(!core_has_content(&v));
    }

    #[test]
    fn test_stop_or_err() {
        let token = CancellationToken::new();
        assert_eq!(stop_or_err(&token, "生成失败"), "生成失败", "未取消返回业务文案");
        token.cancel();
        assert_eq!(stop_or_err(&token, "生成失败"), "STOPPED", "已取消返回 STOPPED");
    }

    /* ----- LLM 输出解析 ----- */

    #[test]
    fn test_parse_questions_valid_and_invalid() {
        let v: Value = serde_json::from_str(
            r#"{"questions":[{"text":"什么类型？","kind":"single","options":["末世","都市"],"required":true,"dimension":"genre"}]}"#,
        )
        .unwrap();
        let qs = parse_questions(&v).unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].dimension, "genre");
        // 空 questions → None（触发重试/降级）
        let empty: Value = serde_json::from_str(r#"{"questions":[]}"#).unwrap();
        assert!(parse_questions(&empty).is_none());
        let nokey: Value = serde_json::from_str("not json at all").ok().unwrap_or(Value::Null);
        assert!(parse_questions(&nokey).is_none());
        // v4.7.11：GLM 根数组 + question 字段名同样可解析
        let root: Value = serde_json::from_str(
            r#"[{"question":"主角是谁？","kind":"text","options":[],"required":true,"dimension":"protagonist"}]"#,
        )
        .unwrap();
        let qs = parse_questions(&root).unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].text, "主角是谁？");
    }

    #[test]
    fn test_glm_fallback_config_scope() {
        let mut c = crate::types::LlmConfig::default();
        c.base_url = "https://open.bigmodel.cn/api/paas/v4".into();
        c.model = "glm-4.7-flash".into();
        assert_eq!(glm_fallback_config(&c).unwrap().model, "glm-4-flash");
        c.model = "glm-4-flash".into();
        assert!(glm_fallback_config(&c).is_none());
        c.model = "glm-4.7-flash".into();
        c.base_url = "https://api.example.com/v1".into();
        assert!(glm_fallback_config(&c).is_none());
    }

    #[test]
    fn test_parse_core_and_world_entries() {
        let v: Value = serde_json::from_str(
            r#"{"title":"末世大厨","genre":"末世种田","constitution":"规则","cards":[
                {"kind":"character","title":"林小满","aliases":["小满"],"fields":[{"label":"身份","value":"护士"}],"notes":"主角"},
                {"kind":"magic","title":"坏 kind 卡"}],
                "junk":1}"#,
        )
        .unwrap();
        let mut bp = Blueprint::default();
        assert!(parse_core(&v, &mut bp));
        assert_eq!(bp.title, "末世大厨");
        assert_eq!(bp.cards.len(), 2);
        assert_eq!(bp.cards[0].fields[0].label, "身份");
        assert_eq!(bp.cards[1].kind, "world", "非法 kind 归一为 world");
        // 空内容 → false
        let mut bp2 = Blueprint::default();
        assert!(!parse_core(&serde_json::json!({"title":"只有书名"}), &mut bp2), "无宪法无卡 → 视为解析失败");

        let w: Value = serde_json::from_str(
            r#"{"entries":[{"kind":"location","title":"营地","content":"城区边缘"},{"kind":"bad","title":"坏条目","content":"x"},{"kind":"faction","title":""}]}"#,
        )
        .unwrap();
        let entries = parse_world_entries(&w);
        assert_eq!(entries.len(), 2, "空标题条目被过滤");
        assert_eq!(entries[0].kind, "location");
        assert_eq!(entries[1].kind, WE_MISC, "非法 kind 归一为 misc");
        assert!(parse_world_entries(&serde_json::json!({"entries":[]})).is_empty(), "允许空数组");
    }

    #[test]
    fn test_parse_chapter_batch_and_placeholders() {
        let v: Value = serde_json::from_str(
            r#"{"chapters":[
                {"title":"第一章","summary":"开场","hookType":"悬念反转"},
                {"title":"第二章","summary":"推进","hookType":"不合法"},
                {"title":"","summary":"被过滤"}]}"#,
        )
        .unwrap();
        let chs = parse_chapter_batch(&v, 0, 19);
        assert_eq!(chs.len(), 2);
        assert_eq!(chs[0].hook_type.as_deref(), Some("悬念反转"));
        assert_eq!(chs[1].hook_type, None, "非法 hookType 置 None");
        assert!(!chs[0].placeholder && !chs[1].placeholder, "解析成功的章纲不是占位");
        // 占位降级
        let ph = placeholder_chapters(20, 39, 0);
        assert_eq!(ph.len(), 20);
        assert_eq!(ph[0].title, "第 21 章");
        assert_eq!(ph[0].summary, PLACEHOLDER_SUMMARY);
        assert!(ph[0].placeholder, "占位章纲必须带 placeholder 标志");
        assert!(ph[0].hook_type.is_none());
        // 全书连续编号：偏移 200 时第 21 槽位 = 第 221 章
        assert_eq!(placeholder_chapters(20, 20, 200)[0].title, "第 221 章");
    }

    /* ----- blueprint_to_story 映射契约 ----- */

    #[test]
    fn test_blueprint_to_story_mapping_contract() {
        let bp = sample_blueprint();
        let story = blueprint_to_story(&bp, "book-1");
        // 基础字段
        assert_eq!(story.id, "book-1");
        assert_eq!(story.title, "末世大厨");
        assert_eq!(story.constitution, "以烟火气对抗末世寒意");
        // seed 六字段直填（world 取 worldBrief）
        let seed = story.seed.as_ref().unwrap();
        assert_eq!(seed.genre, "末世种田");
        assert_eq!(seed.premise, "会厨艺的护士在末世开灶台");
        assert_eq!(seed.protagonist, "林小满，急诊科护士");
        assert_eq!(seed.world, "大灾变后的聚居地时代");
        assert_eq!(seed.conflict, "物资匮乏与人心的拉扯");
        assert_eq!(seed.tone, "温暖治愈带爽感");
        // cards：主角卡 alwaysInject=true，其余 None
        assert_eq!(story.cards.len(), 2);
        assert_eq!(story.cards[0].always_inject, Some(true), "第一张主角卡常驻注入");
        assert_eq!(story.cards[1].always_inject, None);
        assert!(story.cards.iter().all(|c| !c.id.is_empty()));
        // worldEntries → knowledge
        assert_eq!(story.knowledge.len(), 1);
        assert_eq!(story.knowledge[0].title, "东风聚居地");
        assert_eq!(story.knowledge[0].pinned, Some(false));
        // 单卷
        assert_eq!(story.volumes.len(), 1);
        assert_eq!(story.volumes[0].title, "第一卷 灶火初燃");
        // chapters → outline + ChapterMeta 双写互链
        assert_eq!(story.outline.len(), 2);
        assert_eq!(story.volumes[0].chapters.len(), 2);
        for (o, c) in story.outline.iter().zip(story.volumes[0].chapters.iter()) {
            assert_eq!(o.chapter_id.as_deref(), Some(c.id.as_str()), "outline.chapterId → 章 id");
            assert_eq!(o.title, c.title);
            assert_eq!(c.word_count, 0);
        }
        assert_eq!(story.outline[0].hook_type.as_deref(), Some("悬念反转"));
        assert_eq!(story.outline[1].hook_type, None, "非法 hookType 已在解析层置 None");
        // v3.2：故事圣经由蓝图初始化 + 两级大纲初始化
        assert_eq!(story.bible.logline, "会厨艺的护士在末世开灶台");
        assert_eq!(story.bible.tone, "温暖治愈带爽感");
        assert_eq!(story.bible.protagonist_arc, "林小满，急诊科护士");
        assert_eq!(story.bible.world_rules, "大灾变后的聚居地时代");
        assert_eq!(story.bible.main_conflict, "物资匮乏与人心的拉扯");
        assert_eq!(story.book_outline, "主角落脚聚居地，以厨艺立足");
        assert_eq!(story.volumes[0].outline, "主角落脚聚居地，以厨艺立足");
        // 与手动书同构：其余字段走默认
        assert!(story.foreshadows.is_empty());
        assert!(story.inspiration.is_empty());
        assert!(story.style_card_id.is_none());
    }

    #[test]
    fn test_blueprint_to_story_empty_world_and_defaults() {
        let mut bp = sample_blueprint();
        bp.world_entries.clear();
        bp.volume_title = String::new();
        let story = blueprint_to_story(&bp, "b2");
        assert!(story.knowledge.is_empty(), "世界观区留空 → 不建任何条目");
        assert_eq!(story.volumes[0].title, "第一卷", "空卷名回落默认");
    }

    /* ----- 校验 ----- */

    #[test]
    fn test_validate_blueprint() {
        let bp = sample_blueprint();
        assert!(validate_blueprint(&bp).is_ok());
        // 书名空
        let mut b = bp.clone();
        b.title = "  ".into();
        assert!(validate_blueprint(&b).is_err());
        // 章细纲空
        let mut b = bp.clone();
        b.chapters.clear();
        assert!(validate_blueprint(&b).is_err());
        // 章缺要点
        let mut b = bp.clone();
        b.chapters[0].summary = "".into();
        assert!(validate_blueprint(&b).is_err());
    }

    /* ----- 草稿槽 roundtrip / 损坏回落 ----- */

    #[test]
    fn test_draft_slot_roundtrip_and_corrupt_fallback() {
        let tmp = TempDir::new("draft");
        // 无文件 → None
        assert!(load_draft_from(tmp.path()).is_none());
        // 存 → 取
        let mut draft = InspirationDraft {
            stage: ID_STAGE_THINKING.into(),
            idea: "末世种田文".into(),
            fallback_used: true,
            ..Default::default()
        };
        save_draft_to(tmp.path(), &mut draft).unwrap();
        assert!(!draft.id.is_empty(), "id 由后端补齐");
        assert!(!draft.created_at.is_empty());
        let back = load_draft_from(tmp.path()).unwrap();
        assert_eq!(back.idea, "末世种田文");
        assert!(back.fallback_used);
        assert_eq!(back.stage, ID_STAGE_THINKING);
        // 再存覆盖（单槽语义）+ updated_at 刷新
        let mut d2 = draft.clone();
        d2.id = back.id.clone();
        d2.idea = "新想法".into();
        save_draft_to(tmp.path(), &mut d2).unwrap();
        let back2 = load_draft_from(tmp.path()).unwrap();
        assert_eq!(back2.idea, "新想法");
        // 损坏文件 → None（不 panic、不阻塞）
        std::fs::write(blueprints_file(tmp.path()), "{{{not json").unwrap();
        assert!(load_draft_from(tmp.path()).is_none());
        // 丢弃 → None
        std::fs::write(blueprints_file(tmp.path()), "{\"idea\":\"x\"}").unwrap();
        discard_draft_at(tmp.path()).unwrap();
        assert!(load_draft_from(tmp.path()).is_none());
        discard_draft_at(tmp.path()).unwrap(); // 幂等
    }

    /* ----- 成书：blueprint_to_story + 暂存目录结构（不走 rename，验证写集内容） ----- */

    #[test]
    fn test_create_book_staging_layout() {
        // 验证成书写集布局：story.json + blueprint.json + chapters/<uuid>.md
        let bp = sample_blueprint();
        let story = blueprint_to_story(&bp, "layout-book");
        assert_eq!(story.volumes[0].chapters.len(), 2);
        for c in &story.volumes[0].chapters {
            // 章文件名约定：chapters/<章id>.md（与既有 chapter_file 一致）
            assert!(!c.id.is_empty());
        }
        // blueprint.json 独立于 story.json（成书时写入书目录，随归档走，不进 story）
        let bp_json = serde_json::to_string(&bp).unwrap();
        assert!(bp_json.contains("worldEntries"));
        let sjson = serde_json::to_string(&story).unwrap();
        assert!(!sjson.contains("worldBrief\""), "蓝图字段不进 story.json");
    }

    /* ----- 事件/prompt 红线：不含术语 ----- */

    #[test]
    fn test_prompts_and_progress_no_jargon() {
        let draft = InspirationDraft {
            idea: "末世种田文".into(),
            ..Default::default()
        };
        let bp = sample_blueprint();
        for (s, u) in [
            interview_prompt("想法"),
            core_prompt(&draft, ""),
            world_prompt(&draft, &bp, ""),
            volume_prompt(&draft, &bp, 80, ""),
            chapter_batch_prompt(&draft, &bp, 80, 0, 19, &["第十七章".into(), "第十八章".into(), "第十九章".into()], "", 0),
            chapter_batch_prompt(&draft, &bp, 80, 60, 79, &[], "", 200),
            followup_prompt(&draft),
        ] {
            assert!(s.contains("JSON"), "prompt 应要求结构化输出");
            assert!(!s.contains("提示词") && !s.contains("token") && !s.contains("Token"));
            assert!(!u.is_empty());
        }
        // 全书连续编号：偏移后 prompt 同时给出全书章号与本卷章号
        let (_, u0) = chapter_batch_prompt(&draft, &bp, 80, 0, 19, &[], "", 0);
        assert!(u0.contains("全书第 1~20 章"), "首卷从全书第 1 章开始");
        assert!(u0.contains("本卷第 1~20 章"));
        assert!(u0.contains("全书开篇"));
        let (_, u200) = chapter_batch_prompt(&draft, &bp, 80, 0, 19, &[], "", 200);
        assert!(u200.contains("全书第 201~220 章"), "后续卷接续全书章号");
        assert!(u200.contains("本卷第 1~20 章"));
        assert!(u200.contains("承接上一卷结尾"));
        // 资产摘要拼入：非空摘要追加在 user 消息尾部
        let (_, plain) = core_prompt(&draft, "");
        let (_, with_a) = core_prompt(&draft, "【既定文风】短句为主");
        assert!(with_a.starts_with(&plain), "资产摘要只追加不改写");
        assert!(with_a.contains("【既定文风】短句为主"));
        // 空 asset 参数与无参版本逐字一致（prompt 单一来源）
        assert_eq!(plain, with_a.replace("\n\n【既定文风】短句为主", ""));
    }

    /* ----- v2.9：分区校验 / 追问 clamp / 资产摘要 / 多草稿 / 跨书风格卡 ----- */

    #[test]
    fn test_validate_region() {
        assert_eq!(validate_region("core"), Ok("core"));
        assert_eq!(validate_region("world"), Ok("world"));
        assert_eq!(validate_region("volume"), Ok("volume"));
        assert_eq!(validate_region("chapters"), Ok("chapters"));
        assert!(validate_region("").is_err());
        assert!(validate_region("core ").is_err(), "不静默 trim，非法即拒绝");
        assert!(validate_region("all").is_err());
    }

    fn fq(text: &str, dim: &str, kind: &str) -> InterviewQuestion {
        InterviewQuestion {
            id: format!("raw-{text}"),
            text: text.into(),
            kind: kind.into(),
            options: if kind == "single" { vec!["选项一".into(), "选项二".into()] } else { vec![] },
            required: true,
            dimension: dim.into(),
        }
    }

    #[test]
    fn test_clamp_followup_basic() {
        let existing = vec![fq("这本书是什么类型题材？", "genre", "single")];
        let raw = vec![
            fq("主角的职业背景是什么？", "protagonist", "text"),
            fq("主角的职业背景是什么？", "protagonist", "text"), // 与前题重复（trim 后同文）
            fq("故事发生在哪座城市？", "world", "text"),
            InterviewQuestion { text: "  ".into(), ..Default::default() }, // 空题过滤
            fq("还要多少字？", "length", "text"),                          // length 维度过滤
        ];
        let out = clamp_followup(&existing, raw).unwrap();
        assert_eq!(out.len(), 2, "去重后剩 2 题有效");
        assert!(out.iter().all(|q| q.dimension != "length"), "追问不得覆盖字数维度");
        assert!(out.iter().all(|q| !q.required), "追问题一律非必答");
        assert!(out.iter().all(|q| q.id.starts_with("uu") || !q.id.is_empty()), "id 由 Rust 重新生成");
        assert!(out.iter().all(|q| q.id != "raw-"), "id 不沿用 LLM 输出");
        assert!(!out[0].id.is_empty());
    }

    #[test]
    fn test_clamp_followup_clamp_and_dedupe_against_existing() {
        let existing = vec![fq("故事发生在哪座城市？", "world", "text")];
        let raw: Vec<InterviewQuestion> = (0..8)
            .map(|i| fq(format!("追问点{i}").as_str(), "world", "text"))
            .chain(std::iter::once(fq("故事发生在哪座城市？", "world", "text")))
            .collect();
        let out = clamp_followup(&existing, raw).unwrap();
        assert_eq!(out.len(), FOLLOWUP_MAX, "clamp 到 4 题");
        assert!(out.iter().all(|q| q.text != "故事发生在哪座城市？"), "与既有题去重");
        // 有效题 <2 → None（触发降级）
        let raw2 = vec![fq("唯一一题", "world", "text")];
        assert!(clamp_followup(&[], raw2).is_none(), "有效题 <2 视为解析失败");
        let raw3 = vec![fq("长度追问", "length", "text"), fq("长度追问2", "length", "text")];
        assert!(clamp_followup(&[], raw3).is_none(), "全是 length 题 → 降级");
    }

    #[test]
    fn test_clamp_followup_kind_normalization() {
        let existing = vec![];
        let raw = vec![
            fq("追问一", "hook", "radio"), // 非法 kind → text
            InterviewQuestion {
                text: "追问二".into(),
                kind: "single".into(), // single 无选项 → text
                dimension: "hook".into(),
                ..Default::default()
            },
        ];
        let out = clamp_followup(&existing, raw).unwrap();
        assert!(out.iter().all(|q| q.kind == "text"), "kind 全部归一为 text");
    }

    #[test]
    fn test_asset_brief_style_and_world() {
        let tmp = TempDir::new("asset-brief");
        let dir = tmp.path();
        // 源书 + 风格卡
        let book = "b-src";
        std::fs::create_dir_all(storage::books_dir(dir).join(book)).unwrap();
        std::fs::write(storage::books_dir(dir).join(book).join("story.json"), r#"{"id":"b-src","title":"源书","updatedAt":"2026-01-01T00:00:00Z"}"#).unwrap();
        let card = crate::types::StyleCard {
            id: "sc_src1".into(),
            name: "拆书卡一".into(),
            kind: "reference".into(),
            structure: "三幕加双线".repeat(50),
            prose: "短句白描".into(),
            character_sheet: "林川｜主角｜复仇与护住家人｜坚韧多疑｜与师父决裂".into(),
            ..Default::default()
        };
        let saved = storage::save_stylecard_core(dir, book, card).unwrap();

        // 共享世界观库
        let wroot = storage::worlds_root(dir).join("w_lib1");
        std::fs::create_dir_all(wroot.join("entries")).unwrap();
        std::fs::write(wroot.join("world.json"), r#"{"id":"w_lib1","name":"东陆世界观","createdAt":"","updatedAt":""}"#).unwrap();
        std::fs::write(wroot.join("entries").join("we_a.json"), r#"{"id":"we_a","type":"location","title":"东风城","updatedAt":""}"#).unwrap();
        std::fs::write(wroot.join("entries").join("we_b.json"), r#"{"id":"we_b","type":"faction","title":"夜巡司","updatedAt":""}"#).unwrap();

        // 两者都选
        let draft = InspirationDraft {
            style_card_ref: Some(StyleCardRef { book_id: book.into(), card_id: saved.id.clone() }),
            shared_world_ids: vec!["w_lib1".into()],
            ..Default::default()
        };
        let brief = asset_brief(dir, &draft);
        assert!(brief.contains("拆书卡一"), "含风格卡名");
        assert!(brief.contains("短句白描"));
        assert!(brief.contains("三幕加双线"));
        assert!(brief.contains("东陆世界观"), "含库名");
        assert!(brief.contains("东风城") && brief.contains("夜巡司"), "含条目标题");
        assert!(brief.contains("不要另造重复设定"), "注明已挂接避免重复设定");
        assert!(brief.contains("参考书人设参考"), "参考书人设进入蓝图生成");
        assert!(brief.contains("林川｜主角") && brief.contains("禁止照搬人名"), "人设参考带防照搬约束");

        // 资产被删除 → 静默跳过（摘要为空）
        let draft_missing = InspirationDraft {
            style_card_ref: Some(StyleCardRef { book_id: book.into(), card_id: "sc_gone".into() }),
            shared_world_ids: vec!["w_gone".into()],
            ..Default::default()
        };
        assert_eq!(asset_brief(dir, &draft_missing), "", "缺失资产静默跳过");
        // 未选择资产 → 空摘要
        assert_eq!(asset_brief(dir, &InspirationDraft::default()), "");
    }

    #[test]
    fn test_asset_brief_reference_persona() {
        let tmp = TempDir::new("asset-persona");
        let dir = tmp.path();
        // 独立人设卡存全局库（kind = persona）
        let persona = crate::types::StyleCard {
            id: "sc_persona1".into(),
            name: "隐忍复仇的落难贵女".into(),
            kind: "persona".into(),
            character_sheet: "沈青梧｜落难贵女｜重振家族｜外柔内刚｜与旧仆情同姐妹".into(),
            ..Default::default()
        };
        storage::save_style_library_core(dir, persona).unwrap();

        let draft = InspirationDraft {
            reference_persona_ids: vec!["sc_persona1".into()],
            ..Default::default()
        };
        let brief = asset_brief(dir, &draft);
        assert!(brief.contains("参考人设"), "人设卡进入蓝图生成");
        assert!(brief.contains("隐忍复仇的落难贵女"), "含人设卡名");
        assert!(brief.contains("沈青梧"), "含人物档案");

        // 已删除的人设卡静默跳过
        let missing = InspirationDraft {
            reference_persona_ids: vec!["sc_gone".into()],
            ..Default::default()
        };
        assert_eq!(asset_brief(dir, &missing), "");
    }

    #[test]
    fn test_normalize_draft_store_legacy_single_object() {
        // 旧单对象文件 → 自动包装进 drafts[0]，零迁移
        let v: Value = serde_json::from_str(r#"{"id":"d1","stage":"thinking","idea":"旧草稿"}"#).unwrap();
        let store = normalize_draft_store(&v);
        assert_eq!(store.drafts.len(), 1);
        assert_eq!(store.drafts[0].id, "d1");
        assert_eq!(store.drafts[0].idea, "旧草稿");
        // 新格式直读
        let v2: Value = serde_json::from_str(r#"{"drafts":[{"id":"a"},{"id":"b"}]}"#).unwrap();
        let store2 = normalize_draft_store(&v2);
        assert_eq!(store2.drafts.len(), 2);
        // 损坏/空 → 空 store（不阻塞）
        let v3: Value = serde_json::from_str("[1,2,3]").unwrap();
        assert!(normalize_draft_store(&v3).drafts.is_empty());
        let v4: Value = serde_json::from_str(r#"{"drafts":"not-array"}"#).unwrap();
        assert!(normalize_draft_store(&v4).drafts.is_empty());
    }

    #[test]
    fn test_draft_store_upsert_limit_and_delete_by_id() {
        let tmp = TempDir::new("draft-store");
        let dir = tmp.path();
        // upsert 新增
        let mut d1 = InspirationDraft { idea: "甲".into(), ..Default::default() };
        save_draft_to(dir, &mut d1).unwrap();
        let mut d2 = InspirationDraft { idea: "乙".into(), ..Default::default() };
        save_draft_to(dir, &mut d2).unwrap();
        let store = load_draft_store(dir);
        assert_eq!(store.drafts.len(), 2);
        // 按 id upsert 覆盖（不新增）
        d2.idea = "乙改".into();
        save_draft_to(dir, &mut d2).unwrap();
        let store = load_draft_store(dir);
        assert_eq!(store.drafts.len(), 2);
        assert!(store.drafts.iter().any(|d| d.idea == "乙改"));
        // 兼容期：load_draft_from 仍可读到草稿
        assert!(load_draft_from(dir).is_some());
        // 按 id 删除：只删对应项
        delete_draft_by_id(dir, &d1.id).unwrap();
        let store = load_draft_store(dir);
        assert_eq!(store.drafts.len(), 1);
        assert_eq!(store.drafts[0].idea, "乙改");
        // 删除不存在 id → 幂等 Ok
        delete_draft_by_id(dir, "no-such").unwrap();
        assert_eq!(load_draft_store(dir).drafts.len(), 1);
        // 删空 → 文件移除回到无草稿态
        delete_draft_by_id(dir, &d2.id).unwrap();
        assert!(!blueprints_file(dir).exists());
        assert!(load_draft_from(dir).is_none());
        // 上限 10：第 11 份报错，其余原样保留
        let mut drafts = Vec::new();
        for i in 0..DRAFT_MAX {
            let mut d = InspirationDraft { idea: format!("草稿{i}"), ..Default::default() };
            save_draft_to(dir, &mut d).unwrap();
            drafts.push(d);
        }
        assert_eq!(load_draft_store(dir).drafts.len(), DRAFT_MAX);
        let mut d11 = InspirationDraft { idea: "超限".into(), ..Default::default() };
        let err = save_draft_to(dir, &mut d11).unwrap_err();
        assert!(err.contains("上限"), "达上限报错：{err}");
        assert!(err.contains("清理"), "错误文案给出清理指引");
        // upsert 已有项不受上限影响
        drafts[0].idea = "草稿0改".into();
        save_draft_to(dir, &mut drafts[0]).unwrap();
        assert_eq!(load_draft_store(dir).drafts.iter().filter(|d| d.idea == "草稿0改").count(), 1);
    }

    fn make_book_with_card(dir: &Path, book_id: &str, title: &str, updated_at: &str, card_name: &str) -> String {
        make_book_with_card_at(dir, book_id, title, updated_at, card_name, "2026-01-01T00:00:00Z")
    }

    fn make_book_with_card_at(dir: &Path, book_id: &str, title: &str, updated_at: &str, card_name: &str, card_created_at: &str) -> String {
        std::fs::create_dir_all(storage::books_dir(dir).join(book_id)).unwrap();
        std::fs::write(
            storage::books_dir(dir).join(book_id).join("story.json"),
            format!(r#"{{"id":"{book_id}","title":"{title}","updatedAt":"{updated_at}"}}"#),
        )
        .unwrap();
        let card = crate::types::StyleCard { name: card_name.into(), created_at: card_created_at.into(), ..Default::default() };
        storage::save_stylecard_core(dir, book_id, card).unwrap().id
    }

    #[test]
    fn test_style_list_all_ordering_and_skips() {
        let tmp = TempDir::new("style-all");
        let dir = tmp.path();
        // 三本书：updated_at 乙 > 甲；丙无卡不出现；隐藏/_inspiration/tmp 跳过
        let card_a = make_book_with_card(dir, "book-a", "甲书", "2026-01-01T00:00:00Z", "甲卡");
        let card_b = make_book_with_card(dir, "book-b", "乙书", "2026-02-01T00:00:00Z", "乙卡");
        make_book_with_card(dir, "book-c", "丙书", "2026-03-01T00:00:00Z", "__placeholder");
        // 丙书删掉卡 → 无卡不出现
        let cards_c = storage::list_stylecards_core(dir, "book-c").unwrap();
        for c in cards_c {
            let _ = storage::delete_stylecard_core(dir, "book-c", &c.id);
        }
        // 无 story.json 的目录跳过
        std::fs::create_dir_all(storage::books_dir(dir).join("not-a-book")).unwrap();
        // 灵感用量伪书槽 / 暂存残留 / 隐藏目录
        std::fs::create_dir_all(storage::books_dir(dir).join("_inspiration")).unwrap();
        std::fs::create_dir_all(storage::books_dir(dir).join(".tmp-bp-xxxx")).unwrap();
        std::fs::create_dir_all(storage::books_dir(dir).join(".hidden")).unwrap();

        let list = style_list_all_core(dir).unwrap();
        let ids: Vec<&str> = list.iter().map(|i| i.book_id.as_str()).collect();
        assert_eq!(ids, vec!["book-b", "book-a"], "书按 updated_at 降序：{ids:?}");
        assert_eq!(list[0].book_title, "乙书");
        assert_eq!(list[0].card.id, card_b);
        assert_eq!(list[1].card.id, card_a);
        assert!(list.iter().all(|i| i.book_id != "book-c" && i.book_id != "_inspiration" && i.book_id != "not-a-book"));
        // 书内多卡按 created_at 降序（新卡 2026-06 > 旧卡 2026-01）
        let card_a2 = make_book_with_card_at(dir, "book-a", "甲书", "2026-01-01T00:00:00Z", "甲卡二", "2026-06-01T00:00:00Z");
        let list2 = style_list_all_core(dir).unwrap();
        let a_cards: Vec<&str> = list2.iter().filter(|i| i.book_id == "book-a").map(|i| i.card.id.as_str()).collect();
        assert_eq!(a_cards, vec![card_a2, card_a], "书内卡 created_at 降序：{a_cards:?}");
    }

    #[test]
    fn test_create_book_asset_helpers() {
        let tmp = TempDir::new("bp-asset");
        let dir = tmp.path();
        // 深拷贝风格卡：源卡存在 → 新 id + 写入暂存目录
        let card_id = make_book_with_card(dir, "src-book", "源书", "2026-01-01T00:00:00Z", "源卡");
        let staging = dir.join("staging-book");
        std::fs::create_dir_all(&staging).unwrap();
        let new_id = copy_stylecard_into(dir, &staging, &StyleCardRef { book_id: "src-book".into(), card_id: card_id.clone() }).unwrap().unwrap();
        assert!(storage::is_valid_stylecard_id(&new_id));
        assert_ne!(new_id, card_id, "深拷贝生成新 id");
        assert!(staging.join("stylecards").join(format!("{new_id}.json")).exists());
        let copied = storage::load_stylecard_core(&staging.join("stylecards").parent().unwrap(), "unused", &new_id);
        assert!(copied.is_none(), "load_stylecard_core 只认 books_dir，暂存目录读不到属预期（不走该路径）");
        // 直接从暂存目录读（load_stylecard_core 走 books_dir，故换 raw 读验证内容）
        let raw = std::fs::read_to_string(staging.join("stylecards").join(format!("{new_id}.json"))).unwrap();
        assert!(raw.contains("源卡"), "拷贝卡内容随书归档自洽：{raw}");
        // 源卡被删除 → None 静默跳过
        let missing = copy_stylecard_into(dir, &staging, &StyleCardRef { book_id: "src-book".into(), card_id: "sc_gone".into() }).unwrap();
        assert!(missing.is_none(), "源卡已删除 → 静默跳过不报错");

        // attach_shared_refs：存在库挂接，缺失库静默跳过
        let wroot = storage::worlds_root(dir).join("w_lib");
        std::fs::create_dir_all(&wroot).unwrap();
        std::fs::write(wroot.join("world.json"), r#"{"id":"w_lib","name":"库"}"#).unwrap();
        let mut story = Story::default();
        attach_shared_refs(&mut story, &["w_lib".into(), "w_gone".into(), "bad_id".into()], dir);
        assert_eq!(story.shared_refs.len(), 1, "缺失/非法 id 静默跳过");
        assert_eq!(story.shared_refs[0].world_id, "w_lib");
        assert!(story.shared_refs[0].excluded.is_empty());
        assert!(story.shared_refs[0].synced_at.is_none());
        // 去重：重复勾选同一库不产生重复挂接（幂等）
        let mut dup = Story::default();
        attach_shared_refs(&mut dup, &["w_lib".into(), "w_lib".into()], dir);
        assert_eq!(dup.shared_refs.len(), 1, "重复 id 去重");
    }

    /* ----- v2.9 收尾修复的回归锁 ----- */

    /// 细纲槽位：条数恒等于 chapterCount；旧条原位沿用；缺位补占位（取消/失败不截断）
    #[test]
    fn test_seed_chapter_slots_keeps_count_and_old_content() {
        let old = vec![
            BlueprintChapter { title: "旧一".into(), summary: "手改要点一".into(), hook_type: None, placeholder: false },
            BlueprintChapter { title: "旧二".into(), summary: "手改要点二".into(), hook_type: None, placeholder: false },
        ];
        let slots = seed_chapter_slots(&old, 5, 0);
        assert_eq!(slots.len(), 5, "条数恒等于 chapterCount");
        assert_eq!(slots[0].title, "旧一", "旧条原位沿用");
        assert_eq!(slots[1].summary, "手改要点二");
        assert_eq!(slots[4].title, "第 5 章", "缺位补占位标题");
        assert_eq!(slots[4].summary, PLACEHOLDER_SUMMARY, "缺位补占位要点");
        assert!(slots[4].placeholder && !slots[0].placeholder, "缺位占位带标志，旧条不带");
        // 空旧条 → 全部占位，条数仍合法；偏移后占位标题为全书连续编号
        let fresh = seed_chapter_slots(&[], 3, 200);
        assert_eq!(fresh.len(), 3);
        assert_eq!(fresh[0].title, "第 201 章");
        assert_eq!(fresh[2].title, "第 203 章");
        assert!(fresh.iter().all(|c| c.placeholder && c.summary == PLACEHOLDER_SUMMARY));
        // 旧条多于目标章数 → 截到 chapterCount
        assert_eq!(seed_chapter_slots(&old, 1, 0).len(), 1);
    }

    /// v3.1：旧草稿章号迁移——只重排「第 N 章」式标题，跨卷连续且幂等
    #[test]
    fn test_renumber_volume_titles_global_and_idempotent() {
        assert_eq!(split_chapter_number("第12章 雪夜"), Some((12, " 雪夜".into())));
        assert_eq!(split_chapter_number("第 3 章"), Some((3, "".into())));
        assert_eq!(split_chapter_number("第一章 开端"), None, "中文数字不误改");
        assert_eq!(split_chapter_number("雪夜来客"), None);

        let mk = |titles: &[&str]| BlueprintVolume {
            title: "卷".into(),
            summary: "梗概".into(),
            word_target: 10_000,
            blueprint: Blueprint {
                chapter_count: titles.len() as u32,
                chapters: titles
                    .iter()
                    .map(|t| BlueprintChapter { title: t.to_string(), summary: "s".into(), hook_type: None, placeholder: false })
                    .collect(),
                ..Default::default()
            },
        };
        let mut vols = vec![
            mk(&["第1章 开端", "第2章", "雪夜来客"]),
            mk(&["第1章 新卷", "第2章 转折"]),
        ];
        assert_eq!(renumber_volume_titles(&mut vols), 4);
        let titles: Vec<&str> = vols
            .iter()
            .flat_map(|v| v.blueprint.chapters.iter().map(|c| c.title.as_str()))
            .collect();
        assert_eq!(
            titles,
            vec!["第 1 章 开端", "第 2 章", "雪夜来客", "第 4 章 新卷", "第 5 章 转折"],
            "内容标题不占编号但占用章节位置"
        );
        assert_eq!(renumber_volume_titles(&mut vols), 0, "幂等：再跑不改动");

        // 单卷细纲同样可重排
        let mut chapters = vec![
            BlueprintChapter { title: "第9章 甲".into(), summary: "s".into(), hook_type: None, placeholder: false },
            BlueprintChapter { title: "乙".into(), summary: "s".into(), hook_type: None, placeholder: false },
        ];
        assert_eq!(renumber_chapters(&mut chapters), 1);
        assert_eq!(chapters[0].title, "第 1 章 甲");
        assert_eq!(chapters[1].title, "乙");
    }

    /// v3.1：生成中同步当前卷——缺位补空壳，不改动其他卷
    #[test]
    fn test_upsert_volume_sync_isolated() {
        let mut draft = InspirationDraft::default();
        draft.volumes.push(BlueprintVolume {
            title: "卷一".into(),
            summary: "梗概一".into(),
            word_target: 100_000,
            blueprint: Blueprint {
                chapter_count: 1,
                chapters: vec![BlueprintChapter { title: "卷一第一章".into(), summary: "s".into(), hook_type: None, placeholder: false }],
                ..Default::default()
            },
        });
        let bp = Blueprint {
            chapter_count: 2,
            chapters: vec![
                BlueprintChapter { title: "卷二第一章".into(), summary: "a".into(), hook_type: None, placeholder: false },
                BlueprintChapter { title: "卷二第二章".into(), summary: "b".into(), hook_type: None, placeholder: false },
            ],
            ..Default::default()
        };
        let sync = VolumeSync { idx: 1, title: "卷二".into(), summary: "梗概二".into(), word_target: 200_000 };
        upsert_volume_sync(&mut draft, &sync, &bp);
        assert_eq!(draft.volumes.len(), 2);
        assert_eq!(draft.volumes[0].title, "卷一", "其他卷不动");
        assert_eq!(draft.volumes[0].blueprint.chapters.len(), 1);
        assert_eq!(draft.volumes[1].title, "卷二");
        assert_eq!(draft.volumes[1].word_target, 200_000);
        assert_eq!(draft.volumes[1].blueprint.chapters.len(), 2);

        // 目标卷序号跳跃 → 中间补空壳，避免越界
        let sync2 = VolumeSync { idx: 3, title: "卷四".into(), summary: "梗概四".into(), word_target: 1 };
        upsert_volume_sync(&mut draft, &sync2, &bp);
        assert_eq!(draft.volumes.len(), 4);
        assert!(draft.volumes[2].blueprint.chapters.is_empty());
        assert_eq!(draft.volumes[3].title, "卷四");
    }

    fn chapter(title: &str) -> BlueprintChapter {
        BlueprintChapter { title: title.into(), summary: "s".into(), hook_type: None, placeholder: false }
    }

    fn draft_with_volumes(groups: &[&[&str]]) -> InspirationDraft {
        let mut draft = InspirationDraft::default();
        for (vi, titles) in groups.iter().enumerate() {
            let chapters: Vec<BlueprintChapter> = titles.iter().map(|t| chapter(t)).collect();
            let mut bp = Blueprint { chapter_count: chapters.len() as u32, chapters, ..Default::default() };
            bp.volume_title = format!("第 {} 卷", vi + 1);
            draft.volumes.push(BlueprintVolume {
                title: format!("第 {} 卷", vi + 1),
                summary: format!("卷{}梗概", vi + 1),
                word_target: 10_000,
                blueprint: bp,
            });
        }
        let mut core = Blueprint::default();
        core.word_target = draft.volumes.iter().map(|v| v.word_target).sum();
        mirror_first_volume(&mut core, &draft.volumes);
        draft.blueprint = Some(core);
        draft
    }

    /// v3.1：插入 / 排序 / 合并 / 跨卷移动后，章数、core 镜像与全书章号保持同步
    #[test]
    fn test_volume_ops_reorder_merge_and_move_chapter() {
        let mut draft = draft_with_volumes(&[&["第1章 A", "第2章 B"], &["第1章 C", "第2章 D"]]);
        // 插入空卷到第 1 卷之后
        insert_volume_at(&mut draft, 0).unwrap();
        assert_eq!(draft.volumes.len(), 3);
        assert_eq!(draft.volumes[1].blueprint.chapters.len(), 0, "新卷为空");
        assert_eq!(draft.volumes[2].blueprint.chapters[0].title, "第 3 章 C", "插入后全书章号重排");

        // 跨卷移动：第 1 卷首章移到第 2 卷 → 成为其首章
        move_chapter_in(&mut draft, 0, 0, 1).unwrap();
        assert_eq!(draft.volumes[0].blueprint.chapters.len(), 1);
        assert_eq!(draft.volumes[0].blueprint.chapter_count, 1);
        assert_eq!(draft.volumes[1].blueprint.chapters.len(), 1);
        assert_eq!(draft.volumes[1].blueprint.chapters[0].title, "第 2 章 A", "移动后章号重排");

        // 排序：把第 2 卷移到末尾
        move_volume_in(&mut draft, 1, 2).unwrap();
        assert_eq!(draft.volumes.len(), 3);

        // 合并第 2 卷到第 3 卷（非末卷并入下一卷，章节在前）
        let merged_len = draft.volumes[1].blueprint.chapters.len() + draft.volumes[2].blueprint.chapters.len();
        merge_volume_in(&mut draft, 1).unwrap();
        assert_eq!(draft.volumes.len(), 2);
        assert_eq!(draft.volumes[1].blueprint.chapters.len(), merged_len);
        assert_eq!(draft.volumes[1].blueprint.chapter_count as usize, merged_len);
        // core 镜像与总章数同步
        let core = draft.blueprint.as_ref().unwrap();
        let total: u32 = draft.volumes.iter().map(|v| v.blueprint.chapter_count).sum();
        assert_eq!(core.chapter_count, total);
        assert_eq!(core.chapters.len(), draft.volumes[0].blueprint.chapters.len(), "core 镜像第 1 卷");
    }

    /// v3.1：卷梗概进书 → 分层记忆的本卷摘要；多卷按卷 id 一一对应、无孤儿
    #[test]
    fn test_blueprint_to_story_injects_volume_summaries() {
        let bp = sample_blueprint();
        let story = blueprint_to_story(&bp, "b1");
        assert_eq!(story.memory.vol_summaries.len(), 1);
        assert_eq!(story.memory.vol_summaries[0].key, story.volumes[0].id);
        assert_eq!(story.memory.vol_summaries[0].text, bp.volume_summary);

        let vols: Vec<BlueprintVolume> = (1..=2)
            .map(|i| {
                let mut vb = Blueprint { chapter_count: 1, chapters: vec![chapter("第1章")], ..Default::default() };
                vb.volume_title = format!("第 {i} 卷");
                vb.volume_summary = format!("第 {i} 卷梗概");
                BlueprintVolume {
                    title: format!("第 {i} 卷"),
                    summary: format!("第 {i} 卷梗概"),
                    word_target: 1000,
                    blueprint: vb,
                }
            })
            .collect();
        let story = blueprint_set_to_story(&bp, &vols, "b2");
        assert_eq!(story.memory.vol_summaries.len(), 2);
        let ids: Vec<&str> = story.volumes.iter().map(|v| v.id.as_str()).collect();
        for e in &story.memory.vol_summaries {
            assert!(ids.contains(&e.key.as_str()), "摘要 key 必须对应真实卷 id");
        }
        assert!(story.memory.vol_summaries.iter().any(|e| e.text == "第 1 卷梗概"));
        assert!(story.memory.vol_summaries.iter().any(|e| e.text == "第 2 卷梗概"));
    }

    /// v3.1：成本粗估随章节/卷数增长
    #[test]
    fn test_cost_estimate_scales_with_scale() {
        let mut single = InspirationDraft::default();
        single.blueprint = Some(Blueprint { word_target: 200_000, chapter_count: words_to_chapters(200_000), ..Default::default() });
        let s = estimate_blueprint_tokens(&single);
        assert!(s.calls > 0 && s.completion_tokens > 0);

        let mut multi = InspirationDraft::default();
        multi.blueprint = Some(Blueprint::default());
        for _ in 0..3 {
            multi.volumes.push(BlueprintVolume {
                title: "卷".into(),
                summary: String::new(),
                word_target: 300_000,
                blueprint: Blueprint { chapter_count: words_to_chapters(300_000), ..Default::default() },
            });
        }
        let m = estimate_blueprint_tokens(&multi);
        assert!(m.calls > s.calls, "多卷调用数应更多");
        assert!(m.completion_tokens > s.completion_tokens, "多卷输出 token 应更多");
    }

    /// 分区语义校验：空对象/缺键判无效（避免"假成功"清空该区），合法空数组放行
    #[test]
    fn test_section_validators() {
        assert!(!world_has_entries(&serde_json::json!({})), "缺 entries 键判无效");
        assert!(!world_has_entries(&serde_json::json!({"error": "boom"})), "错误对象判无效");
        assert!(world_has_entries(&serde_json::json!({"entries": []})), "空数组=故意留空，放行");
        assert!(world_has_entries(&serde_json::json!({"entries": [{"title": "东风城"}]})));
        assert!(
            !world_has_entries(&serde_json::json!({"entries": [{"name": "东风城"}]})),
            "非空但全缺 title → 判无效，不清空原条目"
        );
        assert!(!volume_has_content(&serde_json::json!({})), "空对象判无效");
        assert!(!volume_has_content(&serde_json::json!({"volumeTitle": "第一卷"})), "缺卷梗概判无效");
        assert!(volume_has_content(&serde_json::json!({"volumeTitle": "第一卷", "volumeSummary": "梗概"})));
    }

    /// 核心区重生成只改 core 字段：其余三区（含手改）逐字不变
    #[test]
    fn test_parse_core_preserves_other_sections() {
        let mut bp = sample_blueprint();
        let world_before = bp.world_entries.clone();
        let vol_title = bp.volume_title.clone();
        let vol_summary = bp.volume_summary.clone();
        let chapters_before = bp.chapters.clone();
        let cards_before = bp.cards.clone();
        let v = serde_json::json!({
            "title": "新书名",
            "genre": "新题材",
            "premise": "新前提",
            "protagonist": "新主角",
            "conflict": "新冲突",
            "tone": "新基调",
            "worldBrief": "新世界一句",
            "constitution": "新宪法"
        });
        assert!(parse_core(&v, &mut bp));
        // core 区被覆盖
        assert_eq!(bp.title, "新书名");
        assert_eq!(bp.constitution, "新宪法");
        // 其余三区不受影响（world/volume/chapters；cards 因本响应未给而清空属 core 区语义，单列断言）
        assert_eq!(json_of(&bp.world_entries), json_of(&world_before), "世界观区逐字不变");
        assert_eq!(bp.volume_title, vol_title, "卷名不变");
        assert_eq!(bp.volume_summary, vol_summary, "卷梗概不变");
        assert_eq!(json_of(&bp.chapters), json_of(&chapters_before), "章节细纲逐字不变");
        assert!(cards_before.len() == 2 && bp.cards.is_empty(), "cards 属核心区，随本次响应重置");
    }

    /// 便于比较未实现 PartialEq 的结构体
    fn json_of<T: serde::Serialize>(v: &T) -> Value {
        serde_json::to_value(v).unwrap()
    }

    /// 多草稿容错：单条损坏只丢该条，好草稿仍保留（不整体蒸发）
    #[test]
    fn test_normalize_draft_store_keeps_good_items() {
        let v: Value = serde_json::from_str(r#"{"drafts":[{"id":"a","idea":"甲"},{"id":12345},{"id":"c","idea":"丙"}]}"#).unwrap();
        let store = normalize_draft_store(&v);
        let ids: Vec<&str> = store.drafts.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "c"], "坏项丢弃、好项保留：{ids:?}");
    }
}
