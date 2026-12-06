//! 分层记忆：卷摘要（远）→ 章剧情档案（近）→ 场景摘要（本章前文）
//! 越远越压缩，注入 prompt 时按层级组装

use tauri::State;

use crate::state::AppState;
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
}
