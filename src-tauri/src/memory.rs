//! 分层记忆：卷摘要（远）→ 章剧情档案（近）→ 场景摘要（本章前文）
//! 越远越压缩，注入 prompt 时按层级组装

use serde_json::json;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

use crate::state::{AppState, TokenGuard};
use crate::types::{MemoryEntry, Story, StoryMemory};

/// 查某章所属卷 id
pub fn volume_id_of(story: &Story, chapter_id: &str) -> Option<String> {
    story
        .volumes
        .iter()
        .find(|v| v.chapters.iter().any(|c| c.id == chapter_id))
        .map(|v| v.id.clone())
}

/// 组装注入用分层记忆文本（供流水线初稿阶段）：
/// 卷摘要 + 最近 3 条其他章场景摘要 + 本章既有剧情档案
pub fn memory_chain(story: &Story, chapter_id: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(vid) = volume_id_of(story, chapter_id) {
        if let Some(entry) = story.memory.vol_summaries.iter().find(|e| e.key == vid) {
            if !entry.text.trim().is_empty() {
                parts.push(format!("【本卷摘要】{}", entry.text.trim()));
            }
        }
    }
    // 本章既有剧情档案：重新生成/改稿时给 AI 参照，避免人物与情节前后脱节
    if let Some(c) = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .find(|c| c.id == chapter_id)
    {
        if let Some(s) = c.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(format!("【本章既有剧情档案】{s}"));
        }
    }
    // 本章在全书中的序号，用于取更早章的场景摘要
    let order = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .position(|c| c.id == chapter_id)
        .unwrap_or(0);
    let scene_ids: Vec<String> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .take(order) // 只取本章之前的章节（position 是 0 基下标，之前共 order 章）
        .map(|c| c.id.clone())
        .collect();
    let scenes: Vec<&MemoryEntry> = story
        .memory
        .scene_summaries
        .iter()
        .filter(|e| scene_ids.contains(&e.key) && !e.text.trim().is_empty())
        // v4.4：场景摘要与 chapter.summary 内容相同的不再重复注入（流水线另有摘要链）
        .filter(|e| {
            !story
                .volumes
                .iter()
                .flat_map(|v| v.chapters.iter())
                .find(|c| c.id == e.key)
                .and_then(|c| c.summary.as_deref())
                .map(|s| s.trim() == e.text.trim())
                .unwrap_or(false)
        })
        .collect();
    for e in scenes.iter().rev().take(3).rev() {
        parts.push(format!("【近期场景摘要】{}", e.text.trim()));
    }
    parts.join("\n\n")
}

#[tauri::command]
pub fn memory_get(state: State<'_, AppState>, book_id: String, chapter_id: String) -> Result<StoryMemory, String> {
    let dir = state.data_dir();
    let story = crate::storage::load_story_from(&dir, &book_id)?;
    let _ = chapter_id;
    Ok(story.memory)
}

/// layer: "vol"（写入章节所属卷的卷摘要）| "scene"（写入本章场景摘要）
#[tauri::command]
pub fn memory_update(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    layer: String,
    text: String,
) -> Result<Story, String> {
    let dir = state.data_dir();
    let _g = crate::storage::write_lock(); // v2.3（R3）：读-改-写持锁
    let mut story = crate::storage::load_story_from(&dir, &book_id)?;
    let key = match layer.as_str() {
        "vol" => volume_id_of(&story, &chapter_id).ok_or("章节不在任何卷中")?,
        _ => chapter_id.clone(),
    };
    let entries = if layer == "vol" { &mut story.memory.vol_summaries } else { &mut story.memory.scene_summaries };
    if let Some(entry) = entries.iter_mut().find(|e| e.key == key) {
        entry.text = text;
    } else {
        entries.push(MemoryEntry { key, text });
    }
    crate::storage::save_story_to(&dir, &mut story)?;
    Ok(story)
}

/* ---------- v4.4：记忆自动维护 ---------- */

/// 全书章节的连续序号（1-based）与标题
fn chapter_index(story: &Story) -> Vec<(usize, String, String)> {
    story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .enumerate()
        .map(|(i, c)| (i + 1, c.id.clone(), c.title.clone()))
        .collect()
}

/// 摘要失败时的兜底：取正文开头 160 字，至少让后续章节有上下文
fn fallback_summary(content: &str) -> String {
    let excerpt: String = content.trim().chars().take(160).collect();
    if excerpt.is_empty() {
        String::new()
    } else {
        format!("{excerpt}…")
    }
}

/// 刷新单章：生成剧情档案写回 chapter.summary + memory.sceneSummaries；
/// update_characters=true 时再顺带提取一次人物状态。
/// 返回章节最新正文（空章返回 None）。
async fn refresh_one(
    state: &State<'_, AppState>,
    book_id: &str,
    chapter_idx: usize,
    chapter_id: &str,
    title: &str,
    token: &CancellationToken,
    update_characters: bool,
) -> Result<Option<String>, String> {
    let dir = state.data_dir();
    let content = std::fs::read_to_string(crate::storage::chapter_file(&dir, book_id, chapter_id))
        .unwrap_or_default();
    if content.trim().is_empty() {
        return Ok(None);
    }
    let config = crate::llm::load_config_file(state)
        .filter(|c| !c.api_key.is_empty() && !c.base_url.is_empty() && !c.model.is_empty())
        .ok_or("未配置 AI 模型，请先到设置页填写 API")?;
    let drafter = config.resolve_drafter();
    let (system, user, max_tokens) = crate::prompt::summary_stage(title, &content);
    let usage = crate::llm::UsageCtx::new(&dir, book_id, "summarize", Some(chapter_idx as u32));
    let text = match crate::llm::call_model(
        &drafter,
        &system,
        &user,
        max_tokens,
        Some(token),
        Some(&usage),
    )
    .await
    {
        Ok(s) if !s.trim().is_empty() => s.trim().to_string(),
        Ok(_) => fallback_summary(&content),
        Err(e) if e == "STOPPED" => return Err(e),
        // 单章摘要失败不阻断整批补全，用正文摘录兜底
        Err(_) => fallback_summary(&content),
    };
    if text.trim().is_empty() {
        return Ok(None);
    }
    {
        let _g = crate::storage::write_lock();
        let mut fresh = crate::storage::load_story_from(&dir, book_id)?;
        if let Some(c) = fresh
            .volumes
            .iter_mut()
            .flat_map(|v| v.chapters.iter_mut())
            .find(|c| c.id == chapter_id)
        {
            c.summary = Some(text.clone());
        }
        if let Some(e) = fresh.memory.scene_summaries.iter_mut().find(|e| e.key == chapter_id) {
            e.text = text.clone();
        } else {
            fresh.memory.scene_summaries.push(MemoryEntry {
                key: chapter_id.to_string(),
                text: text.clone(),
            });
        }
        crate::storage::save_story_to(&dir, &mut fresh)?;
    }
    if update_characters {
        let story = crate::storage::load_story_from(&dir, book_id)?;
        let updated = crate::characters::extract_character_states(
            state,
            book_id,
            chapter_idx,
            &content,
            story.character_states,
            Some(token),
        )
        .await;
        let _g = crate::storage::write_lock();
        let mut fresh = crate::storage::load_story_from(&dir, book_id)?;
        fresh.character_states = updated;
        crate::storage::save_story_to(&dir, &mut fresh)?;
    }
    Ok(Some(text))
}

/// 刷新单章记忆：返回更新后的整本书（前端只合并记忆/摘要/人物状态）
#[tauri::command]
pub async fn memory_refresh_chapter(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    update_characters: Option<bool>,
) -> Result<Story, String> {
    let guard = TokenGuard::acquire(&state.memory_token, "记忆维护正在进行中，请稍候")?;
    crate::llm::budget_guard(&state)?;
    let dir = state.data_dir();
    let story = crate::storage::load_story_from(&dir, &book_id)?;
    let (idx, title) = chapter_index(&story)
        .into_iter()
        .find(|(_, id, _)| *id == chapter_id)
        .map(|(i, _, t)| (i, t))
        .ok_or("章节不存在")?;
    let summary = refresh_one(
        &state,
        &book_id,
        idx,
        &chapter_id,
        &title,
        guard.token(),
        update_characters.unwrap_or(true),
    )
    .await?;
    if summary.is_none() {
        return Err("本章还没有正文，无法生成记忆".into());
    }
    crate::storage::load_story_from(&dir, &book_id)
}

/// 补全全书缺失的剧情档案（导入旧稿 / 手动写作的章节），带进度事件
#[tauri::command]
pub async fn memory_refresh_missing(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Story, String> {
    let guard = TokenGuard::acquire(&state.memory_token, "记忆维护正在进行中，请稍候")?;
    crate::llm::budget_guard(&state)?;
    let dir = state.data_dir();
    let story = crate::storage::load_story_from(&dir, &book_id)?;
    let pending: Vec<(usize, String, String)> = chapter_index(&story)
        .into_iter()
        .filter(|(_, id, _)| {
            story
                .memory
                .scene_summaries
                .iter()
                .find(|e| e.key == *id)
                .map(|e| e.text.trim().is_empty())
                .unwrap_or(true)
        })
        .collect();
    let total = pending.len();
    let _ = app.emit(
        "memory://progress",
        json!({ "bookId": &book_id, "done": 0, "total": total, "title": "" }),
    );
    let mut processed = 0usize;
    for (idx, id, title) in pending {
        if guard.token().is_cancelled() {
            break;
        }
        match refresh_one(&state, &book_id, idx, &id, &title, guard.token(), false).await {
            Ok(_) => {}
            Err(e) if e == "STOPPED" => break,
            Err(e) => {
                let _ = app.emit(
                    "memory://error",
                    json!({ "bookId": &book_id, "title": &title, "error": e }),
                );
            }
        }
        processed += 1;
        let _ = app.emit(
            "memory://progress",
            json!({ "bookId": &book_id, "done": processed, "total": total, "title": title }),
        );
    }
    crate::storage::load_story_from(&dir, &book_id)
}

/// 更新全书各卷的卷摘要（远层记忆）：把每卷已有章档案压缩成 200-300 字。
/// 章档案缺失时用正文开头兜底；没有正文的卷跳过。
#[tauri::command]
pub async fn memory_refresh_volumes(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Story, String> {
    let guard = TokenGuard::acquire(&state.memory_token, "记忆维护正在进行中，请稍候")?;
    crate::llm::budget_guard(&state)?;
    let dir = state.data_dir();
    let story = crate::storage::load_story_from(&dir, &book_id)?;
    let config = crate::llm::load_config_file(&state)
        .filter(|c| !c.api_key.is_empty() && !c.base_url.is_empty() && !c.model.is_empty())
        .ok_or("未配置 AI 模型，请先到设置页填写 API")?;
    let drafter = config.resolve_drafter();

    // (卷 id, 卷名, 拼接后的各章档案)
    let mut targets: Vec<(String, String, String)> = Vec::new();
    for v in &story.volumes {
        let mut lines: Vec<String> = Vec::new();
        for c in &v.chapters {
            let text = match c.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(s) => s.to_string(),
                None => {
                    let content = std::fs::read_to_string(crate::storage::chapter_file(
                        &dir, &book_id, &c.id,
                    ))
                    .unwrap_or_default();
                    let excerpt: String = content.trim().chars().take(120).collect();
                    if excerpt.is_empty() {
                        continue;
                    }
                    format!("{excerpt}…")
                }
            };
            lines.push(format!("《{}》：{}", c.title, text));
        }
        if !lines.is_empty() {
            targets.push((v.id.clone(), v.title.clone(), lines.join("\n")));
        }
    }

    let total = targets.len();
    let _ = app.emit(
        "memory://progress",
        json!({ "bookId": &book_id, "done": 0, "total": total, "title": "卷摘要" }),
    );
    let mut done = 0usize;
    for (volume_id, title, chapters) in targets {
        if guard.token().is_cancelled() {
            break;
        }
        let (system, user, max_tokens) = crate::prompt::volume_summary_stage(&title, &chapters);
        let usage = crate::llm::UsageCtx::new(&dir, &book_id, "vol_summary", None);
        match crate::llm::call_model(
            &drafter,
            &system,
            &user,
            max_tokens,
            Some(guard.token()),
            Some(&usage),
        )
        .await
        {
            Ok(text) if !text.trim().is_empty() => {
                let text = text.trim().to_string();
                let _g = crate::storage::write_lock();
                let mut fresh = crate::storage::load_story_from(&dir, &book_id)?;
                if let Some(e) = fresh.memory.vol_summaries.iter_mut().find(|e| e.key == volume_id) {
                    e.text = text;
                } else {
                    fresh.memory.vol_summaries.push(MemoryEntry { key: volume_id, text });
                }
                crate::storage::save_story_to(&dir, &mut fresh)?;
                done += 1;
            }
            Ok(_) => {}
            Err(e) if e == "STOPPED" => break,
            Err(e) => {
                let _ = app.emit(
                    "memory://error",
                    json!({ "bookId": &book_id, "title": &title, "error": e }),
                );
            }
        }
        let _ = app.emit(
            "memory://progress",
            json!({ "bookId": &book_id, "done": done, "total": total, "title": title }),
        );
    }
    crate::storage::load_story_from(&dir, &book_id)
}

#[tauri::command]
pub fn memory_refresh_abort(state: State<'_, AppState>) {
    TokenGuard::cancel_slot(&state.memory_token);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChapterMeta, Volume};

    fn chapter(id: &str) -> ChapterMeta {
        ChapterMeta { id: id.into(), title: format!("章{id}"), ..Default::default() }
    }

    fn story_with(chapters: &[&str], scenes: &[(&str, &str)]) -> Story {
        let mut story = Story {
            id: "b".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "第一卷".into(),
                chapters: chapters.iter().map(|c| chapter(c)).collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        story.memory.scene_summaries = scenes
            .iter()
            .map(|(k, t)| MemoryEntry { key: (*k).into(), text: (*t).into() })
            .collect();
        story
    }

    /// v2.9.2 修复：此前 take(order-1) 少取一章，第 2 章取不到第 1 章摘要
    #[test]
    fn test_memory_chain_includes_immediately_previous_chapter() {
        let story = story_with(&["c1", "c2", "c3"], &[("c1", "第一章摘要"), ("c2", "第二章摘要")]);
        // 第 2 章：必须包含第 1 章
        let chain2 = memory_chain(&story, "c2");
        assert!(chain2.contains("第一章摘要"), "第 2 章应注入第 1 章摘要：{chain2}");
        assert!(!chain2.contains("第二章摘要"), "不含本章自己的摘要");
        // 第 3 章：包含 1、2 章
        let chain3 = memory_chain(&story, "c3");
        assert!(chain3.contains("第一章摘要") && chain3.contains("第二章摘要"));
        // 第 1 章：没有更早章节 → 空
        assert_eq!(memory_chain(&story, "c1"), "");
        // 最多取 3 条，且按时间正序
        let many = story_with(
            &["c1", "c2", "c3", "c4", "c5"],
            &[("c1", "甲"), ("c2", "乙"), ("c3", "丙"), ("c4", "丁")],
        );
        let chain5 = memory_chain(&many, "c5");
        assert!(!chain5.contains("甲"), "只保留最近 3 条：{chain5}");
        assert!(chain5.find("乙") < chain5.find("丙") && chain5.find("丙") < chain5.find("丁"));
    }

    /// 卷摘要优先注入
    #[test]
    fn test_memory_chain_includes_volume_summary() {
        let mut story = story_with(&["c1", "c2"], &[]);
        story.memory.vol_summaries = vec![MemoryEntry { key: "v1".into(), text: "第一卷梗概".into() }];
        let chain = memory_chain(&story, "c2");
        assert!(chain.contains("【本卷摘要】第一卷梗概"));
    }

    /// v4.4：本章既有档案可注入；与 chapter.summary 重复的场景摘要不再重复注入
    #[test]
    fn test_memory_chain_dedupes_scene_summary_and_includes_own_archive() {
        let mut story = story_with(&["c1", "c2"], &[("c1", "第一章摘要")]);
        // 场景摘要与章节档案内容一致 → 只保留章节摘要链，不重复注入
        story.volumes[0].chapters[0].summary = Some("第一章摘要".into());
        let chain = memory_chain(&story, "c2");
        assert!(!chain.contains("近期场景摘要"), "重复内容不应注入：{chain}");
        assert!(!chain.contains("本章既有剧情档案"), "本章没有旧档案时不注入");

        // 本章已有旧档案 → 重新生成时给 AI 参照
        story.volumes[0].chapters[1].summary = Some("第二章旧档案".into());
        let chain2 = memory_chain(&story, "c2");
        assert!(chain2.contains("【本章既有剧情档案】第二章旧档案"), "{chain2}");
    }
}
