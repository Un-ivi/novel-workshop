//! 性能实测（v2.5，仅 dev 构建）：
//! - generate_perf_book：程序化秒级生成测试书（100 章 × 5000 字 + 全套数据），
//!   走真实存储路径（story.json + chapters/*.md），不走 LLM
//! - measure_perf_ops：对测试书实测三组指标——打开书籍 / 搜索（进程内缓存与冷读双口径）/ 章节切换
//! 命令仅在 debug 构建注册（main.rs cfg 门控 + 前端 import.meta.env.DEV 门控）

use std::fs;
use std::path::Path;
use std::time::Instant;

use tauri::State;

use crate::state::AppState;
use crate::storage;
use crate::types::{
    ChapterMeta, ForeshadowItem, OutlineItem, PerfResult, SettingCard, Story, Volume,
};

/// 测试书规模参数
pub const PERF_CHAPTERS: usize = 100;
pub const PERF_CHAPTER_CHARS: usize = 5000;
pub const PERF_BOOK_ID: &str = "perf-test-book";

/* ---------- 程序化造书（纯函数，可单测） ---------- */

/// 生成第 i 章（1 起）的 5000 字程序化正文：循环段落模板填充。
/// 每章包含搜索关键词「线索」与人物名，供搜索实测。
pub fn perf_chapter_text(idx: usize) -> String {
    let mut out = String::with_capacity(PERF_CHAPTER_CHARS * 3);
    let template = format!(
        "第{idx}章的正文段落。林惊尘在青云宗山门前停下脚步，回望云海翻涌的天梯。\
他此行带着一条关于生锈钥匙的线索，苏瑶在信中叮嘱他务必小心北城的暗哨。\
山风掠过石阶，吹动他的衣角，远处的钟声第七次响起，像是某种倒计时。",
    );
    while out.chars().count() < PERF_CHAPTER_CHARS {
        out.push_str(&template);
    }
    out.chars().take(PERF_CHAPTER_CHARS).collect()
}

/// 测试书 Story：100 章（单卷）+ 大纲 + 人物卡 + 人物状态表 + 伏笔登记
pub fn build_perf_story() -> Story {
    let mut story = Story {
        id: PERF_BOOK_ID.into(),
        title: "性能实测之书".into(),
        constitution: "这是一本用于性能实测的测试书，结构简单但规模完整。".into(),
        ..Default::default()
    };
    let now = chrono::Utc::now().to_rfc3339();
    let chapters: Vec<ChapterMeta> = (1..=PERF_CHAPTERS)
        .map(|i| ChapterMeta {
            id: format!("perf-ch-{i:03}"),
            title: format!("第{i}章 试炼之途"),
            word_count: PERF_CHAPTER_CHARS as u64,
            updated_at: now.clone(),
            ..Default::default()
        })
        .collect();
    story.volumes = vec![Volume { id: "perf-vol".into(), title: "全卷".into(), chapters, outline: String::new() }];
    story.outline = (1..=PERF_CHAPTERS)
        .map(|i| OutlineItem {
            id: format!("perf-o-{i:03}"),
            title: format!("第{i}章 试炼之途"),
            summary: format!("第{i}章的程序化梗概：林惊尘继续北行，线索逐渐清晰。"),
            chapter_id: Some(format!("perf-ch-{i:03}")),
            ..Default::default()
        })
        .collect();
    story.cards = (0..10)
        .map(|i| SettingCard {
            id: format!("perf-card-{i}"),
            kind: "character".into(),
            title: format!("测试人物{i}号"),
            aliases: vec![format!("人物{i}")],
            fields: vec![crate::types::CardField { label: "身份".into(), value: "实测用人物卡".into() }],
            ..Default::default()
        })
        .collect();
    story.character_states = (0..50)
        .map(|i| crate::types::CharacterState {
            name: format!("测试人物{}号", i % 10),
            location: format!("北城{i}区"),
            condition: "正常".into(),
            possessions: vec!["生锈的钥匙".into()],
            emotion: "平静".into(),
            updated_chapter: (i + 1) as usize,
            ..Default::default()
        })
        .collect();
    story.foreshadows = (0..20)
        .map(|i| ForeshadowItem {
            id: format!("perf-f-{i}"),
            title: format!("伏笔{i}号"),
            desc: "性能实测用伏笔条目".into(),
            keywords: vec!["线索".into()],
            plant_chapter: (i + 1) as u32,
            status: crate::types::FS_PLANTED.into(),
            due_chapter: Some((i * 5 + 10) as u32),
            resolved_chapter: None,
            auto: true,
            ..Default::default()
        })
        .collect();
    story
}

/* ---------- 命令 ---------- */

/// 程序化生成测试书（重跑覆盖重建）：走真实存储路径（save_story_to + save_chapter_core）
#[cfg(debug_assertions)]
#[tauri::command]
pub fn generate_perf_book(state: State<'_, AppState>) -> Result<Story, String> {
    let dir = state.data_dir();
    // 重建：清掉旧测试书目录，杜绝残留章节数据干扰实测口径
    let old = storage::books_dir(&dir).join(PERF_BOOK_ID);
    if old.exists() {
        fs::remove_dir_all(&old).map_err(|e| format!("清理旧测试书失败：{e}"))?;
    }
    let mut story = build_perf_story();
    storage::book_root(&dir, PERF_BOOK_ID);
    let _guard = storage::write_lock();
    storage::save_story_to(&dir, &mut story)?;
    let text = perf_chapter_text(1); // 全部章节正文相同（字数一致即可）
    for chapter in story.volumes[0].chapters.iter() {
        let file = storage::chapter_file(&dir, PERF_BOOK_ID, &chapter.id);
        fs::write(&file, &text).map_err(|e| format!("写入测试章节失败：{e}"))?;
    }
    Ok(story)
}

/// 对测试书实测性能（毫秒级三组指标）
#[cfg(debug_assertions)]
#[tauri::command]
pub fn measure_perf_ops(state: State<'_, AppState>, book_id: String) -> Result<PerfResult, String> {
    let dir = state.data_dir();
    Ok(measure_perf_core(&dir, &book_id))
}

/// 实测核心（与 State 解耦，可单测）：打开 / 搜索（冷读 + 进程内缓存）/ 章节切换
/// （release 构建不编译，测试仍可用）
#[cfg(any(debug_assertions, test))]
pub fn measure_perf_core(data_dir: &Path, book_id: &str) -> PerfResult {
    // 1) 打开书籍：load_story_from（story.json 全量解析）
    let open = time_ms(|| {
        let _ = storage::load_story_from(data_dir, book_id).is_ok();
    });
    let story = storage::load_story_from(data_dir, book_id).unwrap_or_default();
    let chapter_ids: Vec<String> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .map(|c| c.id.clone())
        .collect();

    // 2) 搜索冷读：逐章直读磁盘并匹配关键词（无任何缓存）
    let keyword = "线索";
    let cold = time_ms(|| {
        for id in &chapter_ids {
            let text = fs::read_to_string(storage::chapter_file(data_dir, book_id, id)).unwrap_or_default();
            let _ = text.contains(keyword);
        }
    });
    // 3) 搜索（进程内缓存）：正文全部读入内存后的关键词扫描（模拟 UI 进程内缓存命中）
    let cache: Vec<(String, String)> = chapter_ids
        .iter()
        .map(|id| {
            (
                id.clone(),
                fs::read_to_string(storage::chapter_file(data_dir, book_id, id)).unwrap_or_default(),
            )
        })
        .collect();
    let warm = time_ms(|| {
        for (_, text) in &cache {
            let _ = text.contains(keyword);
        }
    });
    // 4) 章节切换：读单章正文（取中间一章）
    let switch = {
        let mid = chapter_ids.get(chapter_ids.len() / 2).cloned().unwrap_or_default();
        if mid.is_empty() {
            0.0
        } else {
            time_ms(|| {
                let _ = fs::read_to_string(storage::chapter_file(data_dir, book_id, &mid));
            })
        }
    };
    PerfResult {
        open_ms: open,
        search_ms: warm,
        search_cold_ms: cold,
        switch_ms: switch,
        chapter_count: chapter_ids.len(),
        ran_at: chrono::Utc::now().to_rfc3339(),
    }
}

#[cfg(any(debug_assertions, test))]
fn time_ms<F: FnMut()>(mut f: F) -> f64 {
    let start = Instant::now();
    f();
    start.elapsed().as_secs_f64() * 1000.0
}

/* ---------- 单元测试（纯函数 + 真实临时目录存储路径） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-perf-test-{tag}-{}-{}",
                std::process::id(),
                Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_perf_chapter_text_is_5000_chars_and_has_keyword() {
        let text = perf_chapter_text(7);
        assert_eq!(text.chars().count(), PERF_CHAPTER_CHARS);
        assert!(text.contains("线索"), "搜索关键词应存在");
        assert!(text.contains("林惊尘"), "人物名应存在");
        assert!(text.contains("第7章"));
    }

    #[test]
    fn test_build_perf_story_scale() {
        let story = build_perf_story();
        assert_eq!(story.id, PERF_BOOK_ID);
        assert_eq!(story.volumes[0].chapters.len(), PERF_CHAPTERS);
        assert_eq!(story.outline.len(), PERF_CHAPTERS);
        assert_eq!(story.cards.len(), 10);
        assert_eq!(story.character_states.len(), 50);
        assert_eq!(story.foreshadows.len(), 20);
        // 每章 id 唯一且与大纲关联
        let ids: Vec<&str> = story.volumes[0].chapters.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len(), "章 id 不重复");
        assert_eq!(story.outline[0].chapter_id.as_deref(), Some(ids[0]));
    }

    #[test]
    fn test_measure_perf_core_walks_real_storage() {
        let tmp = TempDir::new("perf");
        let mut story = build_perf_story();
        storage::book_root(tmp.path(), PERF_BOOK_ID);
        storage::save_story_to(tmp.path(), &mut story).unwrap();
        let text = perf_chapter_text(1);
        for c in story.volumes[0].chapters.iter() {
            fs::write(storage::chapter_file(tmp.path(), PERF_BOOK_ID, &c.id), &text).unwrap();
        }
        let r = measure_perf_core(tmp.path(), PERF_BOOK_ID);
        assert_eq!(r.chapter_count, PERF_CHAPTERS);
        assert!(r.open_ms > 0.0);
        assert!(r.search_cold_ms > 0.0);
        assert!(r.search_ms > 0.0);
        assert!(r.switch_ms > 0.0);
        // camelCase 输出
        let v: serde_json::Value = serde_json::to_value(&r).unwrap();
        assert!(v.get("openMs").is_some() && v.get("searchColdMs").is_some());
        // 全部指标远低于达标线（本地磁盘临时目录，量级 sanity check）
        assert!(r.open_ms < 2000.0, "打开 100 章测试书不应超过 2s：{}", r.open_ms);
    }

    /// QA 边界：对不存在的 book_id 实测不 panic，返回 0 章 / 0 切换耗时
    #[test]
    fn test_measure_perf_core_missing_book_no_panic() {
        let tmp = TempDir::new("perf-missing");
        let r = measure_perf_core(tmp.path(), "no-such-book");
        assert_eq!(r.chapter_count, 0);
        assert_eq!(r.switch_ms, 0.0);
        assert!(r.open_ms >= 0.0);
    }

    /// QA 边界：PERF_BOOK_ID 为固定保留常量，不会与用户书籍 id 冲突（含连字符、非空、有前缀标识）
    #[test]
    fn test_perf_book_id_is_reserved_and_distinct() {
        assert!(PERF_BOOK_ID.starts_with("perf-"), "测试书 id 应带 perf- 前缀便于识别");
        assert!(!PERF_BOOK_ID.is_empty());
        // build_perf_story 的 id 必须与常量一致（bookId 隔离的根基）
        assert_eq!(build_perf_story().id, PERF_BOOK_ID);
    }

    /// 100 章性能实测报告（`cargo test perf_report -- --nocapture` 查看真实数字）。
    /// 走真实存储路径：save_story_to + 逐章 fs::write，再 measure_perf_core 计时。
    #[test]
    fn test_perf_report_100_chapters_prints_metrics() {
        let tmp = TempDir::new("perf-report");
        let mut story = build_perf_story();
        storage::book_root(tmp.path(), PERF_BOOK_ID);
        storage::save_story_to(tmp.path(), &mut story).unwrap();
        // 每章正文恒定 5000 字（含「线索」「林惊尘」，供搜索规则命中）
        let body = perf_chapter_text(1);
        for c in story.volumes[0].chapters.iter() {
            fs::write(storage::chapter_file(tmp.path(), PERF_BOOK_ID, &c.id), &body).unwrap();
        }
        let r = measure_perf_core(tmp.path(), PERF_BOOK_ID);
        println!("=== 100 章性能实测 ===");
        println!("章节数: {}", r.chapter_count);
        println!("openMs        (打开书籍): {:.2} ms", r.open_ms);
        println!("searchMs      (缓存搜索): {:.2} ms", r.search_ms);
        println!("searchColdMs  (冷读搜索): {:.2} ms", r.search_cold_ms);
        println!("switchMs      (切换章节): {:.2} ms", r.switch_ms);
        assert_eq!(r.chapter_count, PERF_CHAPTERS);
        assert!(r.open_ms > 0.0 && r.switch_ms > 0.0);
    }
}
