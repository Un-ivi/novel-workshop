//! 全书改稿指令（v2.5）：
//! - analyze_revision：单次 LLM 调用（指令 + 章纲 + 人物状态表 → 受影响章节清单 + 每章修改要点）
//!   计划落盘 revisions/<planId>.json（独立存储，不进 story.json，零迁移）
//! - 状态机：plan 三态 planned/paused/completed；条目 planned → approved（用户显式闸门）→ executed
//! - run_revision：新 rewrite 命令通路（不耦合 pipeline 状态机），按批 ≤3 章串行、
//!   批间落盘可中断续跑、执行前自动全书快照（复用 backup_chapter_file force=true，只做一次）
//! - 事件：revision://progress {taskId, planId, current, total, chapterIdx, phase}、
//!   revision://done {taskId, planId, executed}、revision://error {taskId, planId, error}

use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

use crate::llm::{self, UsageCtx};
use crate::prompt;
use crate::state::AppState;
use crate::storage;
use crate::types::{RevisionItem, RevisionPlan, Story, RI_APPROVED, RI_EXECUTED, RI_PLANNED, RP_COMPLETED, RP_PAUSED, RP_PLANNED};

/// 每批执行章数上限（批间落盘 → 可中断续跑）
pub const EXEC_BATCH_SIZE: usize = 3;

/* ---------- 纯函数（可单测） ---------- */

/// 章纲文本：全书序号 + 标题 + 梗概（已成文章节标注，供分析侧区分可改稿对象）
/// v4.0.1：仅测试使用，cfg(test) 门控避免 release 死代码告警
#[cfg(test)]
pub fn outline_text(story: &Story) -> String {
    story
        .outline
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let written = it
                .chapter_id
                .as_deref()
                .map(|cid| !cid.is_empty())
                .unwrap_or(false);
            let flag = if written { "【已成文】" } else { "" };
            format!("第{}章《{}》{}：{}", i + 1, it.title, flag, it.summary)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 解析分析侧输出：chapterIdx 校验为全书序号（1 起，且该章已成文）；
/// impact 归一化 high/medium/low（未知降 medium）；无效条目丢弃；按 chapterIdx 升序。
pub fn parse_analyze_items(raw: &serde_json::Value, story: &Story) -> Vec<RevisionItem> {
    let empty = vec![];
    let list: Vec<&serde_json::Value> = match raw {
        serde_json::Value::Array(items) => items.iter().collect(),
        v => v["items"].as_array().unwrap_or(&empty).iter().collect(),
    };
    // 全书序号 → 已成文章节（id/title）；未成文章节无法执行改稿，直接跳过
    let chapters: Vec<(u32, &crate::types::ChapterMeta)> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .enumerate()
        .map(|(i, c)| ((i + 1) as u32, c))
        .collect();
    let mut out = Vec::new();
    for it in list {
        let idx = match it["chapterIdx"].as_u64() {
            Some(n) if n >= 1 && n <= chapters.len() as u64 => n as u32,
            _ => continue,
        };
        // 直接在快照里定位该章（idx 已校验在范围内，正常必命中）
        let Some((order, meta)) = chapters.iter().find(|(o, _)| *o == idx).copied() else {
            continue;
        };
        if meta.id.is_empty() {
            continue;
        }
        let impact = match it["impact"].as_str().unwrap_or("") {
            "high" => "high",
            "low" => "low",
            _ => "medium",
        };
        let notes = it["notes"].as_str().unwrap_or("").trim().to_string();
        out.push(RevisionItem {
            chapter_id: meta.id.clone(),
            chapter_idx: order,
            title: meta.title.clone(),
            impact: impact.to_string(),
            notes,
            state: RI_PLANNED.to_string(),
        });
    }
    out.sort_by_key(|i| i.chapter_idx);
    out.dedup_by(|a, b| a.chapter_idx == b.chapter_idx);
    out
}

/// 可执行条目：state == approved（用户显式批准闸门），按 chapterIdx 升序；
/// v4.2：chapter_idx = 0 表示对应章节已删除，跳过而不是改错章
pub fn runnable_items(plan: &RevisionPlan) -> Vec<RevisionItem> {
    let mut items: Vec<RevisionItem> = plan
        .items
        .iter()
        .filter(|i| i.state == RI_APPROVED && i.chapter_idx > 0)
        .cloned()
        .collect();
    items.sort_by_key(|i| i.chapter_idx);
    items
}

/// 批次切分（每批 ≤ size 章；size 最小为 1）
pub fn split_batches(items: &[RevisionItem], size: usize) -> Vec<Vec<RevisionItem>> {
    let size = size.max(1);
    items.chunks(size).map(|c| c.to_vec()).collect()
}

/// 计划整体状态收敛：所有条目 executed → completed；否则 paused（含 planned 待批准）
pub fn plan_status_after(plan: &RevisionPlan) -> String {
    if plan.items.iter().all(|i| i.state == RI_EXECUTED) {
        RP_COMPLETED.to_string()
    } else {
        RP_PAUSED.to_string()
    }
}

/// 改稿输出归一化：模型可能执意输出 JSON——若解析成功且含较长 text/content 字段则取该字段；
/// 否则整段（剥围栏后）当正文。
pub fn normalize_rewrite_output(out: &str) -> String {
    if let Some(v) = prompt::parse_llm_json(out) {
        for key in ["text", "content", "chapter", "正文"] {
            if let Some(s) = v[key].as_str() {
                let s = s.trim();
                if s.chars().count() >= 200 {
                    return s.to_string();
                }
            }
        }
    }
    let stripped = prompt::strip_fence(out);
    let s = stripped.trim();
    if s.is_empty() { out.to_string() } else { s.to_string() }
}

/// 把指定章节条目流转到目标状态（找不到 chapter_id 静默忽略）
fn set_item_state(plan: &mut RevisionPlan, chapter_id: &str, state: &str) {
    if let Some(item) = plan.items.iter_mut().find(|i| i.chapter_id == chapter_id) {
        item.state = state.to_string();
    }
}

/* ---------- Tauri 命令 ---------- */

/// 单次 LLM 分析：全书改稿指令 → 受影响章节清单（生成新计划并落盘）
#[tauri::command]
pub async fn analyze_revision(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    instruction: String,
) -> Result<RevisionPlan, String> {
    let instruction = instruction.trim().to_string();
    if instruction.is_empty() {
        return Err("改稿指令不能为空".into());
    }
    // 与 run_revision 共用同一 token 槽位（v2.9.5：RAII 守卫）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.revision_token, "已有改稿任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    analyze_inner(&app, &state, &book_id, &instruction, &token).await
}

async fn analyze_inner(
    _app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    instruction: &str,
    token: &CancellationToken,
) -> Result<RevisionPlan, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let story = storage::load_story_from(&dir, book_id)?;
    let characters = crate::characters::character_states_injection(&story.character_states);
    // v3.0：大纲按 20 章一片分开分析，片内解析失败自动二分——
    // 此前整本大纲一次喂入，40 章书 notes 数组必然超预算而整体失败
    let outline_lines: Vec<String> = story
        .outline
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let written = it.chapter_id.as_deref().map(|cid| !cid.is_empty()).unwrap_or(false);
            let flag = if written { "【已成文】" } else { "" };
            format!("第{}章《{}》{}：{}", i + 1, it.title, flag, it.summary)
        })
        .collect();
    const CHUNK: usize = 20;
    let mut items: Vec<RevisionItem> = Vec::new();
    let mut failed_chunks = 0usize;
    let n = outline_lines.len();
    let mut lo = 0usize;
    while lo < n {
        if token.is_cancelled() {
            return Err("STOPPED".into());
        }
        let hi = (lo + CHUNK).min(n);
        let results = llm::call_json_bisect(
            (lo, hi),
            2,
            |(a, b)| {
                // 环境量先借成引用再 move 进 async（避免 async move 整体搬走 story/config）
                let (config, story, characters, dir, book_id, instruction, token, lines) =
                    (&config, &story, &characters, &dir, book_id, instruction, token, &outline_lines);
                async move {
                    let chunk_text = lines[a..b].join("\n");
                    let (system, user, max_tokens) =
                        prompt::revision_analyze_prompt(&story.title, instruction, &chunk_text, characters);
                    let ctx = UsageCtx::new(dir, book_id, "revision_analyze", None);
                    match llm::call_model(config, &system, &user, max_tokens, Some(token), Some(&ctx)).await {
                        Ok(out) => prompt::parse_llm_json(&out).map(|v| parse_analyze_items(&v, story)),
                        Err(_) => None,
                    }
                }
            },
            |(a, b)| {
                let m = a + (b - a) / 2;
                ((a, m), (m, b))
            },
        )
        .await;
        for (_, v) in results {
            match v {
                Some(mut sub) => items.append(&mut sub),
                None => failed_chunks += 1,
            }
        }
        lo = hi;
    }
    if items.is_empty() && failed_chunks > 0 {
        return Err("改稿分析输出解析失败（二分后仍失败），请重试或换个指令描述".into());
    }
    items.sort_by_key(|i| i.chapter_idx);
    items.dedup_by(|a, b| a.chapter_idx == b.chapter_idx);
    let plan = RevisionPlan {
        id: String::new(), // 由 storage 层生成 rev_ 前缀 id
        created_at: chrono::Utc::now().to_rfc3339(),
        instruction: instruction.to_string(),
        status: RP_PLANNED.to_string(),
        snapshot_taken: false,
        items,
    };
    storage::save_revision_core(&dir, book_id, plan)
}

/// 执行改稿：只跑 approved 条目；执行前自动全书快照（只做一次）；
/// 按批 ≤3 章串行，每章完成后条目落盘 → 可中断续跑。
#[tauri::command]
pub async fn run_revision(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    plan_id: String,
) -> Result<usize, String> {
    // v2.9.5：RAII 守卫（panic/早退都会释放槽）
        crate::llm::budget_guard(&state)?; // v2.10：预算拦截
    let guard = crate::state::TokenGuard::acquire(&state.revision_token, "已有改稿任务在运行中，请先停止或等待完成")?;
    let token = guard.token().clone();
    let result = run_inner(&app, &state, &book_id, &plan_id, &token).await;
    if let Err(e) = &result {
        if e != "STOPPED" {
            let _ = app.emit("revision://error", json!({ "taskId": plan_id, "planId": plan_id, "error": e }));
        }
    }
    result
}

pub async fn run_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    book_id: &str,
    plan_id: &str,
    token: &CancellationToken,
) -> Result<usize, String> {
    let dir = state.data_dir();
    let config = llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty())
        .ok_or("未配置 API Key，请先到设置页配置")?;
    let story = storage::load_story_from(&dir, book_id)?;
    let mut plan = storage::load_revision_core(&dir, book_id, plan_id)
        .ok_or_else(|| format!("改稿计划不存在：{plan_id}"))?;

    // 执行前自动全书快照（复用 backup_chapter_file force=true；只做一次）
    if !plan.snapshot_taken {
        for chapter in story.volumes.iter().flat_map(|v| v.chapters.iter()) {
            let file = storage::chapter_file(&dir, book_id, &chapter.id);
            if file.exists() {
                let content = std::fs::read_to_string(&file).unwrap_or_default();
                storage::backup_chapter_file(&dir, book_id, &chapter.id, &content, true);
            }
        }
        plan.snapshot_taken = true;
        plan = storage::save_revision_core(&dir, book_id, plan)?;
    }

    let runnable = runnable_items(&plan);
    if runnable.is_empty() {
        return Err("没有已批准（approved）的章节可执行，请先在改稿页批准条目".into());
    }
    let total = runnable.len();
    let style_block = story
        .style_card_id
        .as_deref()
        .and_then(|cid| storage::load_stylecard_core(&dir, book_id, cid))
        .map(|card| prompt::stylecard_inject_block(&card))
        .unwrap_or_default();

    let mut executed = 0usize;
    let mut skipped_truncated = 0usize; // v2.9.8：截断跳过的章数（保持 approved 可重试）
    for batch in split_batches(&runnable, EXEC_BATCH_SIZE) {
        for (i, item) in batch.iter().enumerate() {
            if token.is_cancelled() {
                // 中断：计划转为 paused（批间落盘已保留已完成条目），可续跑
                plan.status = RP_PAUSED.to_string();
                let _ = storage::save_revision_core(&dir, book_id, plan);
                return Err("STOPPED".into());
            }
            let _ = app.emit(
                "revision://progress",
                json!({
                    "taskId": plan_id, "planId": plan_id,
                    "current": executed + i + 1, "total": total,
                    "chapterIdx": item.chapter_idx, "phase": "rewrite"
                }),
            );
            let old_text = std::fs::read_to_string(storage::chapter_file(&dir, book_id, &item.chapter_id))
                .unwrap_or_default();
            if old_text.trim().is_empty() {
                continue; // 空章节跳过（无正文可改）
            }
            // v4.0.1（R-04）：按本章 id 取本卷大纲，把创作地图注入改稿链路
            let canon = prompt::canon_text(&story, Some(&item.chapter_id));
            let (system, user, max_tokens) = prompt::rewrite_prompt(
                &story.title,
                &item.title,
                &old_text,
                &item.notes,
                &story.constitution,
                &style_block,
                &canon,
            );
            let ctx = UsageCtx::new(&dir, book_id, "revision_rewrite", Some(item.chapter_idx));
            match llm::call_model_meta(&config, &system, &user, max_tokens, Some(token), Some(&ctx)).await {
                Ok(out) => {
                    if token.is_cancelled() {
                        plan.status = RP_PAUSED.to_string();
                        let _ = storage::save_revision_core(&dir, book_id, plan);
                        return Err("STOPPED".into());
                    }
                    // v2.9.8：截断护栏——重写输出被截断时绝不覆盖原稿（半截正文会把整章越改越少），
                    // 条目保持 approved 可重试；原稿被截到 6000 字送入时尤其常见
                    if out.truncated() {
                        let _ = app.emit(
                            "revision://progress",
                            json!({
                                "taskId": plan_id, "planId": plan_id,
                                "chapterIdx": item.chapter_idx, "phase": "truncated"
                            }),
                        );
                        set_item_state(&mut plan, &item.chapter_id, RI_APPROVED);
                        skipped_truncated += 1;
                        continue;
                    }
                    let new_text = normalize_rewrite_output(&out.text);
                    let _ = app.emit(
                        "revision://progress",
                        json!({
                            "taskId": plan_id, "planId": plan_id,
                            "current": executed + i + 1, "total": total,
                            "chapterIdx": item.chapter_idx, "phase": "saving"
                        }),
                    );
                    // save_chapter_core：备份旧稿 → 原子写 → 刷新字数 → 记写作增量（自带锁）
                    storage::save_chapter_core(&dir, book_id, &item.chapter_id, &new_text)?;
                    set_item_state(&mut plan, &item.chapter_id, RI_EXECUTED);
                    // v4.2：该章改稿成功 → 自动关闭关联的待处理审计问题
                    let _ = storage::resolve_audit_issues_for_chapter(&dir, book_id, &item.chapter_id);
                    executed += 1;
                    // QA P3-3：每章成功即落盘该条目状态为 executed——中途失败/崩溃后
                    // 续跑不会把已改章节再改一遍（批末统一落盘保留为兜底）
                    plan.status = plan_status_after(&plan);
                    plan = storage::save_revision_core(&dir, book_id, plan)?;
                }
                Err(e) => {
                    if token.is_cancelled() || e == "STOPPED" {
                        plan.status = RP_PAUSED.to_string();
                        let _ = storage::save_revision_core(&dir, book_id, plan);
                        return Err("STOPPED".into());
                    }
                    // 单章失败：跳过该章（保持 planned/approved 状态），继续下一章
                    eprintln!("改稿执行单章失败（第{}章）：{e}", item.chapter_idx);
                }
            }
        }
        // 批间落盘：条目状态持久化 → 任意时刻中断都可续跑
        plan.status = plan_status_after(&plan);
        plan = storage::save_revision_core(&dir, book_id, plan)?;
    }

    plan.status = plan_status_after(&plan);
    let plan = storage::save_revision_core(&dir, book_id, plan)?;
    let _ = app.emit(
        "revision://done",
        json!({ "taskId": plan.id, "planId": plan.id, "executed": executed, "skippedTruncated": skipped_truncated }),
    );
    Ok(executed)
}

/// 中止当前改稿任务（分析或执行）
#[tauri::command]
pub fn revision_abort(state: State<'_, AppState>) {
    // v2.9.5：只取消不 take，令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.revision_token);
}

/* ---------- 单元测试（纯函数，无网络） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChapterMeta, OutlineItem, RevisionPlan as Plan, Volume};

    /* ----- QA 边界补测 ----- */

    /// chapterIdx 的边界形态：0 / 负数 / 浮点 全部丢弃，不 panic
    #[test]
    fn test_parse_analyze_items_boundary_idx_forms() {
        let story = story_with(3, &["c1", "c2", "c3"]);
        let raw: serde_json::Value = serde_json::from_str(
            r#"{"items":[
                {"chapterIdx":0,"notes":"第0章应丢弃"},
                {"chapterIdx":-1,"notes":"负数应丢弃"},
                {"chapterIdx":1.5,"notes":"浮点应丢弃"},
                {"chapterIdx":2,"notes":"合法"}
            ]}"#,
        )
        .unwrap();
        let items = parse_analyze_items(&raw, &story);
        assert_eq!(items.len(), 1, "0/负数/浮点全部丢弃");
        assert_eq!(items[0].chapter_idx, 2);
    }

    /// 分析输出含重复 chapter_id（同章多源）时 dedup 不产生重复执行条目
    #[test]
    fn test_parse_analyze_items_dedup_keeps_single_entry_per_chapter() {
        let story = story_with(2, &["c1", "c2"]);
        let raw: serde_json::Value = serde_json::from_str(
            r#"[{"chapterIdx":1,"impact":"low","notes":"a"},{"chapterIdx":1,"impact":"high","notes":"b"},{"chapterIdx":1,"notes":"c"}]"#,
        )
        .unwrap();
        let items = parse_analyze_items(&raw, &story);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].notes, "a", "排序后 dedup 保留首条");
    }

    /// normalize：模型输出 {"chapter": "..."} 长正文字段也应被提取（≥200 字）
    #[test]
    fn test_normalize_rewrite_output_extracts_chapter_key() {
        let long = "改写后正文".repeat(60); // 300 字
        let out = format!(r#"{{"chapter":"{long}"}}"#);
        assert_eq!(normalize_rewrite_output(&out), long);
    }

    /// 计划收敛语义：全部条目仍 planned（未批准未执行）→ paused（非 completed），可继续批准执行
    #[test]
    fn test_plan_status_after_all_planned_is_paused_not_completed() {
        let plan = Plan {
            items: vec![item(1, "c1", RI_PLANNED), item(2, "c2", RI_PLANNED)],
            ..Default::default()
        };
        assert_eq!(plan_status_after(&plan), RP_PAUSED, "存在非 executed 条目即 paused");
    }

    /// QA P3-3 回归：逐章流转 executed 后计划状态立即按新语义收敛（每章落盘依据）
    #[test]
    fn test_plan_status_converges_after_each_chapter_persist() {
        let mut plan = Plan {
            items: vec![item(1, "c1", RI_APPROVED), item(2, "c2", RI_APPROVED)],
            ..Default::default()
        };
        // 第 1 章执行完成 → 立即落盘时的状态应为 paused（还有未执行条目，可续跑）
        set_item_state(&mut plan, "c1", RI_EXECUTED);
        assert_eq!(plan_status_after(&plan), RP_PAUSED, "部分执行 → paused");
        // 第 2 章执行完成 → 落盘时应为 completed
        set_item_state(&mut plan, "c2", RI_EXECUTED);
        assert_eq!(plan_status_after(&plan), RP_COMPLETED, "全部执行 → completed");
    }

    fn chapter(id: &str, title: &str) -> ChapterMeta {
        ChapterMeta { id: id.into(), title: title.into(), ..Default::default() }
    }

    fn story_with(outline_count: usize, chapter_ids: &[&str]) -> Story {
        let mut story = Story { id: "b".into(), title: "改稿测试之书".into(), ..Default::default() };
        story.volumes = vec![Volume {
            id: "v1".into(),
            title: "卷".into(),
            chapters: chapter_ids.iter().map(|id| chapter(id, "章").clone()).collect(),
            ..Default::default()
        }];
        story.outline = (0..outline_count)
            .map(|i| OutlineItem {
                id: format!("o{}", i),
                title: format!("章{}", i + 1),
                summary: "梗概".into(),
                chapter_id: chapter_ids.get(i).map(|s| s.to_string()),
                ..Default::default()
            })
            .collect();
        story
    }

    fn item(idx: u32, id: &str, state: &str) -> RevisionItem {
        RevisionItem {
            chapter_id: id.into(),
            chapter_idx: idx,
            title: "章".into(),
            impact: "high".into(),
            notes: "要点".into(),
            state: state.into(),
        }
    }

    /* ----- outline_text ----- */

    #[test]
    fn test_outline_text_marks_written_chapters() {
        let story = story_with(3, &["c1", "c2"]);
        let t = outline_text(&story);
        assert!(t.contains("第1章《章1》【已成文】：梗概"));
        assert!(t.contains("第2章《章2》【已成文】"));
        assert!(t.contains("第3章《章3》：梗概"), "未成文章节不带标记");
        assert!(!t.split('\n').nth(2).unwrap().contains("已成文"));
    }

    /* ----- parse_analyze_items ----- */

    #[test]
    fn test_parse_analyze_items_validates_idx_and_written() {
        let story = story_with(4, &["c1", "c2"]); // 只前 2 章已成文
        let raw: serde_json::Value = serde_json::from_str(
            r#"{"items":[
                {"chapterIdx":1,"impact":"high","notes":"重写开场"},
                {"chapterIdx":3,"impact":"high","notes":"未成文应丢弃"},
                {"chapterIdx":9,"impact":"low","notes":"越界应丢弃"},
                {"chapterIdx":"2","impact":"weird","notes":"字符串序号丢弃"},
                {"chapterIdx":2,"impact":"medium","notes":"中影响"},
                {"chapterIdx":1,"impact":"low","notes":"重复序号去重保留首条"}
            ]}"#,
        )
        .unwrap();
        let items = parse_analyze_items(&raw, &story);
        assert_eq!(items.len(), 2, "只保留已成文且序号合法的条目");
        assert_eq!(items[0].chapter_idx, 1);
        assert_eq!(items[0].chapter_id, "c1");
        assert_eq!(items[0].impact, "high");
        assert_eq!(items[1].impact, "medium", "未知 impact 降 medium");
        assert_eq!(items[1].state, RI_PLANNED);
        assert_eq!(items[0].notes, "重写开场", "重复序号去重保留首条");
    }

    #[test]
    fn test_parse_analyze_items_bare_array_and_garbage() {
        let story = story_with(2, &["c1"]);
        let raw: serde_json::Value =
            serde_json::from_str(r#"[{"chapterIdx":1,"impact":"high","notes":"n"}]"#).unwrap();
        assert_eq!(parse_analyze_items(&raw, &story).len(), 1);
        let raw2: serde_json::Value = serde_json::from_str(r#"{"beats":["x"]}"#).unwrap();
        assert!(parse_analyze_items(&raw2, &story).is_empty());
        assert!(parse_analyze_items(&serde_json::Value::Null, &story).is_empty());
    }

    /* ----- runnable_items / split_batches / 状态机 ----- */

    #[test]
    fn test_runnable_items_only_approved_sorted() {
        let plan = Plan {
            items: vec![
                item(3, "c3", RI_PLANNED),
                item(1, "c1", RI_APPROVED),
                item(2, "c2", RI_EXECUTED),
                item(4, "c4", RI_APPROVED),
            ],
            ..Default::default()
        };
        let run = runnable_items(&plan);
        assert_eq!(run.iter().map(|i| i.chapter_idx).collect::<Vec<_>>(), vec![1, 4], "只跑 approved 且按序");
    }

    #[test]
    fn test_split_batches_chunks_by_3() {
        let items: Vec<RevisionItem> = (1..=7)
            .map(|i| item(i as u32, &format!("c{i}"), RI_APPROVED))
            .collect();
        let batches = split_batches(&items, EXEC_BATCH_SIZE);
        assert_eq!(batches.len(), 3, "7 章 / 每批 3 → 3 批（3+3+1）");
        assert_eq!(batches[0].len(), 3);
        assert_eq!(batches[2].len(), 1);
        assert!(split_batches(&[], EXEC_BATCH_SIZE).is_empty());
        // size=0 防御
        assert_eq!(split_batches(&items[..1], 0).len(), 1);
    }

    #[test]
    fn test_plan_status_after_completed_vs_paused() {
        let all_done = Plan { items: vec![item(1, "c1", RI_EXECUTED)], ..Default::default() };
        assert_eq!(plan_status_after(&all_done), RP_COMPLETED);
        let partial = Plan {
            items: vec![item(1, "c1", RI_EXECUTED), item(2, "c2", RI_APPROVED)],
            ..Default::default()
        };
        assert_eq!(plan_status_after(&partial), RP_PAUSED, "存在未执行条目 → paused 可续跑");
        let empty = Plan::default();
        assert_eq!(plan_status_after(&empty), RP_COMPLETED, "空计划视为已完成");
    }

    /* ----- normalize_rewrite_output ----- */

    #[test]
    fn test_normalize_rewrite_output_plain_text_passthrough() {
        assert_eq!(normalize_rewrite_output("这是一段重写后的正文。"), "这是一段重写后的正文。");
        // 围栏剥壳
        assert_eq!(normalize_rewrite_output("```\n围栏正文。\n```"), "围栏正文。");
        // parse 失败整段当正文
        assert_eq!(normalize_rewrite_output("模型输出了 { 未闭合的 JSON"), "模型输出了 { 未闭合的 JSON");
    }

    #[test]
    fn test_normalize_rewrite_output_extracts_long_text_field() {
        let long = "正文".repeat(150); // 300 字 ≥ 200
        let out = format!(r#"{{"text":"{long}","notes":"x"}}"#);
        assert_eq!(normalize_rewrite_output(&out), long);
        // 短 text 字段不取（避免误吞元数据），降级整段
        let short = r#"{"text":"短","notes":"x"}"#;
        assert_eq!(normalize_rewrite_output(short), short);
    }

    #[test]
    fn test_set_item_state_transitions() {
        let mut plan = Plan {
            items: vec![item(1, "c1", RI_PLANNED), item(2, "c2", RI_PLANNED)],
            ..Default::default()
        };
        set_item_state(&mut plan, "c1", RI_EXECUTED);
        assert_eq!(plan.items[0].state, RI_EXECUTED);
        assert_eq!(plan.items[1].state, RI_PLANNED, "其他条目不受影响");
        set_item_state(&mut plan, "no-such", RI_EXECUTED);
        assert_eq!(plan.items.len(), 2, "未知 chapter_id 静默忽略");
    }
}
