//! 伏笔登记表服务：AI 识别入账、状态机（pendingConfirm→planted→due→resolved）、超期债务告警

use serde_json::json;
use tauri::{AppHandle, Emitter, State};

use crate::llm;
use crate::state::AppState;
use crate::types::{
    ForeshadowItem, Story, FS_DUE, FS_PENDING, FS_PLANTED, FS_RESOLVED,
};

/// 全书章节序号（从 1 起）计算：chapterId 在 volumes 中的位置 + 1
pub fn chapter_order(story: &Story, chapter_id: &str) -> usize {
    story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .position(|c| c.id == chapter_id)
        .map(|i| i + 1)
        .unwrap_or(0)
}

/// 超期扫描：planted 且 due_chapter <= current_order → due。返回新超期数量
pub fn mark_overdue(story: &mut Story, current_order: u32) -> usize {
    let mut n = 0;
    for f in story.foreshadows.iter_mut() {
        if f.status == FS_PLANTED {
            if let Some(due) = f.due_chapter {
                if current_order > 0 && due <= current_order {
                    f.status = FS_DUE.to_string();
                    n += 1;
                }
            }
        }
    }
    n
}

/// 伏笔债务告警文本（写入章纲 prompt）：超期或即将超期的未回收伏笔
pub fn overdue_debt_text(story: &Story, current_order: u32) -> String {
    let items: Vec<String> = story
        .foreshadows
        .iter()
        .filter(|f| matches!(f.status.as_str(), FS_PLANTED | FS_DUE))
        .filter(|f| match f.due_chapter {
            Some(due) => due <= current_order.saturating_add(1),
            None => false,
        })
        .map(|f| {
            format!(
                "《{}》（第{}章埋设，期望第{}章回收）：{}",
                f.title,
                f.plant_chapter,
                f.due_chapter.unwrap_or(0),
                f.desc
            )
        })
        .collect();
    items.join("\n")
}

/// 解析 LLM 输出的伏笔清单并登记（默认"待确认入账"）
fn build_items(raw: &serde_json::Value, plant_chapter: u32, auto: bool) -> Vec<ForeshadowItem> {
    // v4.7.11：兼容模型直接输出根数组，或包在 foreshadows/items 里
    let list = crate::prompt::value_list(raw, &["foreshadows", "items"]);
    list.iter()
        .filter(|f| f["title"].as_str().map(|t| !t.trim().is_empty()).unwrap_or(false))
        .map(|f| {
            let due_after = f["dueAfter"].as_u64().unwrap_or(10).clamp(1, 50) as u32;
            ForeshadowItem {
                id: uuid::Uuid::new_v4().to_string(),
                title: f["title"].as_str().unwrap_or("未命名伏笔").trim().to_string(),
                desc: f["desc"].as_str().unwrap_or("").trim().to_string(),
                keywords: f["keywords"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|k| k.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default(),
                plant_chapter,
                status: if auto { FS_PLANTED.into() } else { FS_PENDING.into() },
                due_chapter: Some(plant_chapter + due_after),
                resolved_chapter: None,
                auto,
                ..Default::default()
            }
        })
        .collect()
}

async fn emit_updated(app: &AppHandle, book_id: &str) {
    let _ = app.emit("foreshadow://updated", json!({ "bookId": book_id }));
}

/// AI 识别指定章节正文的伏笔并入账（返回最新 Story）
#[tauri::command]
pub async fn ai_recognize_foreshadows(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    order_no: u32,
    text: String,
) -> Result<Story, String> {
    let dir = state.data_dir();
    let story = crate::storage::load_story_from(&dir, &book_id)?;
    let config = llm::load_config_file(&state).ok_or("未配置 API Key，请先到设置页配置")?;

    let title = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .find(|c| chapter_order(&story, &c.id) == order_no as usize)
        .map(|c| c.title.clone())
        .unwrap_or_default();

    let (system, user, max_tokens) = crate::prompt::foreshadow_recognize_stage(&title, &text);
    let usage = llm::UsageCtx::new(&dir, &book_id, "foreshadow", Some(order_no));
    let out = llm::call_model(&config, &system, &user, max_tokens, None, Some(&usage)).await?;
    let raw = crate::prompt::parse_llm_json(&out)
        .ok_or_else(|| "AI 输出无法解析为伏笔清单，请重试".to_string())?;
    let auto = false; // 默认待确认入账
    let items = build_items(&raw, order_no.max(1), auto);
    // v2.3（R3/R5）：重读磁盘最新 story 只追加识别出的伏笔（读-改-写持锁，guard 先于 await 释放）
    let story = {
        let _g = crate::storage::write_lock();
        let mut fresh = crate::storage::load_story_from(&dir, &book_id)?;
        fresh.foreshadows.extend(items);
        crate::storage::save_story_to(&dir, &mut fresh)?;
        fresh
    };
    emit_updated(&app, &book_id).await;
    Ok(story)
}

/// 伏笔 CRUD / 状态机流转
/// op: upsert | delete | confirm | resolve | autoConfirm
#[tauri::command]
pub async fn foreshadow_crud(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    op: String,
    item: Option<ForeshadowItem>,
    id: Option<String>,
    current_order: Option<u32>,
) -> Result<Story, String> {
    let dir = state.data_dir();
    // v2.3（R3）：CRUD 是 story.json 读-改-写序列，整体持锁（guard 在 await 前释放）
    let story = {
        let _g = crate::storage::write_lock();
        let mut story = crate::storage::load_story_from(&dir, &book_id)?;
        let order = current_order.unwrap_or(0);
    match op.as_str() {
        "upsert" => {
            let it = item.ok_or("缺少伏笔条目")?;
            if let Some(existing) = story.foreshadows.iter_mut().find(|f| f.id == it.id) {
                *existing = it;
            } else {
                story.foreshadows.push(it);
            }
        }
        "delete" => {
            let fid = id.ok_or("缺少伏笔 id")?;
            story.foreshadows.retain(|f| f.id != fid);
        }
        "confirm" => {
            // 待确认 → 已埋设（入账）
            let fid = id.ok_or("缺少伏笔 id")?;
            if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == fid) {
                f.status = FS_PLANTED.into();
            }
        }
        "resolve" => {
            let fid = id.ok_or("缺少伏笔 id")?;
            if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == fid) {
                f.status = FS_RESOLVED.into();
                f.resolved_chapter = Some(if order > 0 { order } else { f.plant_chapter });
            }
        }
        "reopen" => {
            let fid = id.ok_or("缺少伏笔 id")?;
            if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == fid) {
                f.status = FS_PLANTED.into();
                f.resolved_chapter = None;
                f.resolved_chapter_id = None;
            }
        }
        "autoConfirm" => {
            // 全部待确认 → 已埋设
            for f in story.foreshadows.iter_mut() {
                if f.status == FS_PENDING {
                    f.status = FS_PLANTED.into();
                }
            }
        }
        _ => return Err(format!("未知操作：{op}")),
    }
        mark_overdue(&mut story, order);
        crate::storage::save_story_to(&dir, &mut story)?;
        story
    };
    emit_updated(&app, &book_id).await;
    Ok(story)
}

/* ---------- 单元测试：chapter_order / mark_overdue / overdue_debt_text / build_items / 状态机 ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChapterMeta, Volume, FS_DUE, FS_PENDING, FS_PLANTED, FS_RESOLVED};

    fn chapter(id: &str) -> ChapterMeta {
        ChapterMeta { id: id.into(), title: format!("章{id}"), ..Default::default() }
    }

    fn story_with_chapters(ids: &[&str]) -> Story {
        Story {
            id: "b".into(),
            title: "测试".into(),
            volumes: vec![Volume { id: "v1".into(), title: "卷".into(), chapters: ids.iter().map(|s| chapter(s)).collect(), outline: String::new() }],
            ..Default::default()
        }
    }

    fn foreshadow(id: &str, status: &str, plant: u32, due: Option<u32>) -> ForeshadowItem {
        ForeshadowItem {
            id: id.into(),
            title: format!("伏笔{id}"),
            desc: format!("描述{id}"),
            keywords: vec![],
            plant_chapter: plant,
            status: status.into(),
            due_chapter: due,
            resolved_chapter: None,
            auto: false,
            ..Default::default()
        }
    }

    /* ----- chapter_order ----- */

    #[test]
    fn test_chapter_order_spans_volumes_and_is_1_based() {
        let mut story = story_with_chapters(&["c1", "c2"]);
        story.volumes.push(Volume { id: "v2".into(), title: "卷二".into(), chapters: vec![chapter("c3"), chapter("c4")], outline: String::new() });
        assert_eq!(chapter_order(&story, "c1"), 1);
        assert_eq!(chapter_order(&story, "c3"), 3);
        assert_eq!(chapter_order(&story, "c4"), 4);
        assert_eq!(chapter_order(&story, "unknown"), 0, "未知章节应返回 0");
    }

    /* ----- mark_overdue：planted + due<=current → due ----- */

    #[test]
    fn test_mark_overdue_marks_only_due_planted_items() {
        let mut story = story_with_chapters(&["c1", "c2", "c3"]);
        story.foreshadows = vec![
            foreshadow("f1", FS_PLANTED, 1, Some(2)),   // due=2 <= 3 → 超期
            foreshadow("f2", FS_PLANTED, 1, Some(5)),   // due=5 > 3 → 不到期
            foreshadow("f3", FS_PENDING, 1, Some(1)),   // 待确认不参与超期
            foreshadow("f4", FS_PLANTED, 1, None),      // 无 due 不参与
            foreshadow("f5", FS_DUE, 1, Some(1)),       // 已超期保持不变
            foreshadow("f6", FS_RESOLVED, 1, Some(1)),  // 已回收不参与
        ];
        let n = mark_overdue(&mut story, 3);
        assert_eq!(n, 1, "只有 f1 应新超期");
        assert_eq!(story.foreshadows[0].status, FS_DUE);
        assert_eq!(story.foreshadows[1].status, FS_PLANTED);
        assert_eq!(story.foreshadows[2].status, FS_PENDING);
        assert_eq!(story.foreshadows[3].status, FS_PLANTED);
        assert_eq!(story.foreshadows[4].status, FS_DUE);
        assert_eq!(story.foreshadows[5].status, FS_RESOLVED);
    }

    #[test]
    fn test_mark_overdue_current_order_zero_is_noop() {
        let mut story = story_with_chapters(&["c1"]);
        story.foreshadows = vec![foreshadow("f1", FS_PLANTED, 1, Some(1))];
        assert_eq!(mark_overdue(&mut story, 0), 0, "current_order=0（未知章节）不应触发超期");
        assert_eq!(story.foreshadows[0].status, FS_PLANTED);
    }

    #[test]
    fn test_mark_overdue_exact_boundary_due_equals_current() {
        let mut story = story_with_chapters(&["c1", "c2"]);
        story.foreshadows = vec![foreshadow("f1", FS_PLANTED, 1, Some(2))];
        assert_eq!(mark_overdue(&mut story, 2), 1, "due == current 即到期");
        assert_eq!(story.foreshadows[0].status, FS_DUE);
    }

    /* ----- overdue_debt_text：超期或即将超期（due <= current+1） ----- */

    #[test]
    fn test_overdue_debt_text_includes_planted_and_due_within_window() {
        let mut story = story_with_chapters(&["c1"]);
        story.foreshadows = vec![
            foreshadow("a", FS_PLANTED, 1, Some(3)), // 超期（3 <= 3）
            foreshadow("b", FS_DUE, 1, Some(2)),     // 已超期
            foreshadow("c", FS_PLANTED, 1, Some(4)), // 即将超期（4 <= 3+1）
        ];
        let text = overdue_debt_text(&story, 3);
        assert!(text.contains("伏笔a") && text.contains("伏笔b") && text.contains("伏笔c"), "实际：{text}");
        assert!(text.contains("第1章埋设"), "应包含埋设章信息：{text}");
        assert!(text.contains("描述a"), "应包含描述");
    }

    #[test]
    fn test_overdue_debt_text_excludes_far_due_resolved_pending() {
        let mut story = story_with_chapters(&["c1"]);
        story.foreshadows = vec![
            foreshadow("far", FS_PLANTED, 1, Some(30)),  // 远未到期
            foreshadow("done", FS_RESOLVED, 1, Some(1)), // 已回收
            foreshadow("pend", FS_PENDING, 1, Some(1)),  // 待确认
            foreshadow("nodue", FS_PLANTED, 1, None),    // 无 due
        ];
        assert_eq!(overdue_debt_text(&story, 1), "", "以上 4 条都不应进入债务告警");
    }

    /* ----- build_items：LLM 输出解析入账（私有函数，模块内测试） ----- */

    #[test]
    fn test_build_items_parses_and_defaults() {
        let raw = json!({
            "foreshadows": [
                { "title": " 生锈的钥匙 ", "desc": "阁楼发现", "keywords": ["钥匙", 1, null], "dueAfter": 8 },
                { "title": "", "desc": "无标题应被过滤" },
                { "desc": "连 title 字段都没有" },
                { "title": "低语", "desc": "", "dueAfter": 999 }
            ]
        });
        let items = build_items(&raw, 5, false);
        assert_eq!(items.len(), 2, "空标题的条目应被过滤");
        let f0 = &items[0];
        assert_eq!(f0.title, "生锈的钥匙", "标题应 trim");
        assert_eq!(f0.keywords, vec!["钥匙".to_string()], "非字符串关键词应被剔除");
        assert_eq!(f0.status, FS_PENDING, "非 auto 应为待确认");
        assert!(!f0.auto);
        assert_eq!(f0.plant_chapter, 5);
        assert_eq!(f0.due_chapter, Some(13), "due = plant + dueAfter");
        assert!(f0.resolved_chapter.is_none());
        let f1 = &items[1];
        assert_eq!(f1.title, "低语");
        assert_eq!(f1.desc, "");
        assert_eq!(f1.due_chapter, Some(5 + 50), "dueAfter 应 clamp 到 50");
    }

    #[test]
    fn test_build_items_auto_directly_planted_and_clamps_low() {
        let raw = json!({ "foreshadows": [ { "title": "暗号", "dueAfter": 0 } ] });
        let items = build_items(&raw, 2, true);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].status, FS_PLANTED, "auto 入账直接为 planted");
        assert!(items[0].auto);
        assert_eq!(items[0].due_chapter, Some(3), "dueAfter 应 clamp 到 1");
        assert_eq!(items[0].keywords.len(), 0);
    }

    #[test]
    fn test_build_items_empty_or_missing_array() {
        assert!(build_items(&json!({}), 1, false).is_empty());
        assert!(build_items(&json!({ "foreshadows": [] }), 1, false).is_empty());
        assert!(build_items(&json!(null), 1, false).is_empty());
        assert!(build_items(&json!({ "foreshadows": "不是数组" }), 1, false).is_empty());
    }

    /* ----- 状态机流转完整链路（模拟 foreshadow_crud 的 op 语义） ----- */

    #[test]
    fn test_state_machine_full_lifecycle() {
        let mut story = story_with_chapters(&["c1", "c2", "c3", "c4", "c5"]);
        // AI 识别入账：pendingConfirm
        let raw = json!({ "foreshadows": [{ "title": "悬念", "desc": "d", "keywords": ["k"], "dueAfter": 3 }] });
        let items = build_items(&raw, 1, false);
        assert_eq!(items[0].status, FS_PENDING);
        assert_eq!(items[0].due_chapter, Some(4));
        story.foreshadows = items;
        let fid = story.foreshadows[0].id.clone();

        // confirm: pendingConfirm → planted
        if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == fid) {
            f.status = FS_PLANTED.into();
        }
        assert_eq!(story.foreshadows[0].status, FS_PLANTED);

        // 走到第 5 章：due=4 <= 5 → 超期
        assert_eq!(mark_overdue(&mut story, 5), 1);
        assert_eq!(story.foreshadows[0].status, FS_DUE);

        // resolve: due → resolved，记录回收章
        if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == fid) {
            f.status = FS_RESOLVED.into();
            f.resolved_chapter = Some(5);
        }
        assert_eq!(story.foreshadows[0].status, FS_RESOLVED);
        assert_eq!(story.foreshadows[0].resolved_chapter, Some(5));

        // 已回收后不再被超期扫描触碰
        assert_eq!(mark_overdue(&mut story, 9), 0);
        assert_eq!(story.foreshadows[0].status, FS_RESOLVED);
    }

    #[test]
    fn test_resolve_semantics_order_zero_falls_back_to_plant_chapter() {
        // 对应 foreshadow_crud "resolve" 分支：order<=0 时 resolved_chapter 回落 plant_chapter
        let mut story = story_with_chapters(&["c1"]);
        story.foreshadows = vec![foreshadow("f1", FS_PLANTED, 3, Some(13))];
        let order = 0u32;
        if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == "f1") {
            f.status = FS_RESOLVED.into();
            f.resolved_chapter = Some(if order > 0 { order } else { f.plant_chapter });
        }
        assert_eq!(story.foreshadows[0].resolved_chapter, Some(3));

        // reopen: resolved → planted 且清空 resolved_chapter
        if let Some(f) = story.foreshadows.iter_mut().find(|f| f.id == "f1") {
            f.status = FS_PLANTED.into();
            f.resolved_chapter = None;
        }
        assert_eq!(story.foreshadows[0].status, FS_PLANTED);
        assert!(story.foreshadows[0].resolved_chapter.is_none());
    }

    #[test]
    fn test_auto_confirm_batch_and_upsert_replace() {
        let mut story = story_with_chapters(&["c1"]);
        story.foreshadows = vec![
            foreshadow("p1", FS_PENDING, 1, Some(5)),
            foreshadow("p2", FS_PENDING, 1, Some(6)),
            foreshadow("pl", FS_PLANTED, 1, Some(7)),
        ];
        // autoConfirm: 仅 pending → planted
        for f in story.foreshadows.iter_mut() {
            if f.status == FS_PENDING {
                f.status = FS_PLANTED.into();
            }
        }
        assert!(story.foreshadows.iter().all(|f| f.status == FS_PLANTED));

        // upsert 已存在 id → 整条替换；不存在 → 追加
        let mut updated = foreshadow("p1", FS_DUE, 1, Some(2));
        updated.title = "改名".into();
        if let Some(existing) = story.foreshadows.iter_mut().find(|f| f.id == "p1") {
            *existing = updated;
        } else {
            story.foreshadows.push(updated);
        }
        assert_eq!(story.foreshadows.len(), 3);
        assert_eq!(story.foreshadows[0].title, "改名");
        assert_eq!(story.foreshadows[0].status, FS_DUE);

        let new_item = foreshadow("p3", FS_PENDING, 1, None);
        if let Some(existing) = story.foreshadows.iter_mut().find(|f| f.id == "p3") {
            *existing = new_item;
        } else {
            story.foreshadows.push(new_item);
        }
        assert_eq!(story.foreshadows.len(), 4);

        // delete: 按 id 移除
        story.foreshadows.retain(|f| f.id != "p2");
        assert_eq!(story.foreshadows.len(), 3);
        assert!(story.foreshadows.iter().all(|f| f.id != "p2"));
    }
}
