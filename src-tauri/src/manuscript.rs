//! v4.3：存量书稿导入
//!
//! 把用户已有的 txt / md 书稿导入为新书：
//! 宽容解码（UTF-8 / UTF-16 BOM / GBK）→ 按「第X章 / 第X卷 / Chapter N / Markdown 标题」自动分卷分章
//! → 建书并落盘正文。全文没有任何章节标题时整篇作为单章「正文」。

use std::fs;
use std::path::Path;

use tauri::State;
use uuid::Uuid;

use crate::state::AppState;
use crate::storage;
use crate::types::{
    count_words, ChapterMeta, ManuscriptChapterPreview, ManuscriptImportResult, ManuscriptPreview,
    ManuscriptVolumePreview, Volume,
};

/// 单次导入文件上限（64 MB）：百万字 txt 通常也在 10MB 内
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// 标题行最大字符数；超出视为正文，避免误分章
const MAX_HEADING_CHARS: usize = 60;

/* ---------- 分章解析 ---------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadingKind {
    Volume,
    Chapter,
}

#[derive(Debug, Clone)]
pub(crate) struct ChapterDraft {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub(crate) struct VolumeDraft {
    pub title: String,
    pub chapters: Vec<ChapterDraft>,
}

fn split_manuscript(text: &str) -> Vec<VolumeDraft> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut volumes: Vec<VolumeDraft> = Vec::new();
    let mut current_vol: Option<usize> = None;
    let mut pending_vol_title: Option<String> = None;
    let mut current_chapter: Option<ChapterDraft> = None;
    let mut preamble: Vec<&str> = Vec::new();

    for line in normalized.lines() {
        match heading_kind(line) {
            Some((HeadingKind::Volume, title)) => {
                if let Some(ch) = current_chapter.take() {
                    push_chapter(&mut volumes, &mut current_vol, &mut pending_vol_title, ch);
                }
                match current_vol {
                    // 当前卷还没有章节：卷标题改为新标题即可
                    Some(i) if volumes[i].chapters.is_empty() => volumes[i].title = title,
                    Some(_) => {
                        volumes.push(VolumeDraft { title, chapters: Vec::new() });
                        current_vol = Some(volumes.len() - 1);
                    }
                    None => pending_vol_title = Some(title),
                }
            }
            Some((HeadingKind::Chapter, title)) => {
                if let Some(ch) = current_chapter.take() {
                    push_chapter(&mut volumes, &mut current_vol, &mut pending_vol_title, ch);
                }
                current_chapter = Some(ChapterDraft { title, body: String::new() });
            }
            None => {
                if let Some(ch) = current_chapter.as_mut() {
                    ch.body.push_str(line);
                    ch.body.push('\n');
                } else {
                    preamble.push(line);
                }
            }
        }
    }
    if let Some(ch) = current_chapter.take() {
        push_chapter(&mut volumes, &mut current_vol, &mut pending_vol_title, ch);
    }

    // 通篇没有章节标题：整篇作为单章
    if volumes.iter().all(|v| v.chapters.is_empty()) {
        let body = normalized.trim().to_string();
        if body.is_empty() {
            return Vec::new();
        }
        return vec![VolumeDraft {
            title: "第一卷".into(),
            chapters: vec![ChapterDraft { title: "正文".into(), body }],
        }];
    }

    // 首个标题前的内容足够长时保留为「前言」，否则视为书名/版权等前置信息丢弃
    let preamble_text = preamble.join("\n");
    let preamble_trimmed = preamble_text.trim();
    if !preamble_trimmed.is_empty() && count_words(preamble_trimmed) >= 200 {
        if let Some(v) = volumes.first_mut() {
            v.chapters.insert(
                0,
                ChapterDraft { title: "前言".into(), body: preamble_trimmed.to_string() },
            );
        }
    }
    volumes
}

fn push_chapter(
    volumes: &mut Vec<VolumeDraft>,
    current_vol: &mut Option<usize>,
    pending_vol_title: &mut Option<String>,
    chapter: ChapterDraft,
) {
    let idx = match *current_vol {
        Some(i) => i,
        None => {
            let title = pending_vol_title.take().unwrap_or_else(|| "第一卷".into());
            volumes.push(VolumeDraft { title, chapters: Vec::new() });
            *current_vol = Some(volumes.len() - 1);
            volumes.len() - 1
        }
    };
    volumes[idx].chapters.push(chapter);
}

/// 判断一行是否为卷/章标题（返回标题原文，已去装饰）
fn heading_kind(line: &str) -> Option<(HeadingKind, String)> {
    let raw = line.trim();
    if raw.is_empty() {
        return None;
    }
    // Markdown 标题
    if raw.starts_with('#') {
        let title = clean_title(raw.trim_start_matches('#'));
        if title.is_empty() || title.chars().count() > MAX_HEADING_CHARS {
            return None;
        }
        return Some((HeadingKind::Chapter, title));
    }
    let core = clean_title(raw);
    if core.is_empty() || core.chars().count() > MAX_HEADING_CHARS {
        return None;
    }
    // 以句读结尾的一律当正文（"他想起第一章的事。" 之类）
    if ends_sentence(&core) {
        return None;
    }
    if let Some(kind) = parse_di_heading(&core) {
        return Some((kind, core));
    }
    if let Some(kind) = parse_english_heading(&core) {
        return Some((kind, core));
    }
    if is_volume_prefix(&core) {
        return Some((HeadingKind::Volume, core));
    }
    if is_special_chapter(&core) {
        return Some((HeadingKind::Chapter, core));
    }
    None
}

/// 去掉包裹的装饰（**、#、【】、「」）与首尾空白
fn clean_title(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c: char| {
            c.is_whitespace()
                || c == '　'
                || matches!(c, '*' | '#' | '【' | '】' | '「' | '」' | '〖' | '〗')
        })
        .trim()
        .to_string()
}

fn ends_sentence(s: &str) -> bool {
    matches!(
        s.chars().last(),
        Some('。' | '！' | '？' | '，' | '；' | '：' | '、' | '.' | '!' | '?' | ',' | ';' | ':')
    )
}

fn is_numeral(ch: char) -> bool {
    ch.is_ascii_digit()
        || "零〇一二三四五六七八九十百千万两壹贰叁肆伍陆柒捌玖拾佰仟".contains(ch)
}

/// 「第X章 / 第X回 / 第X卷 / 第X部」识别
fn parse_di_heading(core: &str) -> Option<HeadingKind> {
    let rest = core.strip_prefix('第')?;
    let mut num_len = 0usize;
    for ch in rest.chars() {
        if is_numeral(ch) {
            num_len += ch.len_utf8();
        } else {
            break;
        }
    }
    if num_len == 0 {
        return None;
    }
    let tail = &rest[num_len..];
    let kw = tail.chars().next()?;
    let after = &tail[kw.len_utf8()..];
    match kw {
        // 章/卷/部 后可直接跟标题（"第一章雪夜"）
        '章' => Some(HeadingKind::Chapter),
        '卷' | '部' => Some(HeadingKind::Volume),
        // 回/节/话 容易撞上正文（"第二回合"/"第一节课"），要求后面是结尾或分隔符
        '回' | '节' | '话' => {
            let separated = after.is_empty()
                || after.starts_with(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '　' | '：' | ':' | '、' | '·' | '・' | '（' | '(')
                });
            if separated {
                Some(HeadingKind::Chapter)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 「Chapter 12 / Volume 2 / Part 3」识别（仅限后接数字）
fn parse_english_heading(core: &str) -> Option<HeadingKind> {
    let lower = core.to_ascii_lowercase();
    let (kw, kind) = if lower.starts_with("chapter") {
        ("chapter", HeadingKind::Chapter)
    } else if lower.starts_with("volume") {
        ("volume", HeadingKind::Volume)
    } else if lower.starts_with("part") {
        ("part", HeadingKind::Volume)
    } else {
        return None;
    };
    let rest = lower[kw.len()..].trim_start();
    let next = rest.chars().next()?;
    if next.is_ascii_digit() {
        Some(kind)
    } else {
        None
    }
}

/// 「卷一 / 卷十二」识别
fn is_volume_prefix(core: &str) -> bool {
    let Some(rest) = core.strip_prefix('卷') else {
        return false;
    };
    rest.chars().next().map(is_numeral).unwrap_or(false)
    // 只要求首字符是数字/中文数字；"卷起了风" 不会命中
}

/// 序章/楔子/尾声等特殊章标题
fn is_special_chapter(core: &str) -> bool {
    const SPECIAL: [&str; 9] = ["序章", "序言", "楔子", "引子", "间章", "终章", "尾声", "后记", "番外"];
    SPECIAL.iter().any(|kw| {
        core == *kw
            || core
                .strip_prefix(kw)
                .map(|rest| {
                    rest.starts_with(|c: char| {
                        c.is_whitespace()
                            || matches!(c, '　' | '：' | ':' | '、' | '·' | '・' | '（' | '(')
                    })
                })
                .unwrap_or(false)
    })
}

/* ---------- 编码宽容解码 ---------- */

pub(crate) fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], false);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], true);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => decode_gbk(bytes),
    }
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// 非 UTF-8 的中文旧稿多为 GBK（Windows 记事本/Word 导出），用系统 API 按 936 代码页转 UTF-16
#[cfg(windows)]
fn decode_gbk(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    unsafe {
        let need = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
        if need <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; need as usize];
        let n = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), need);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        buf.truncate(n as usize);
        String::from_utf16_lossy(&buf)
    }
}

#[cfg(not(windows))]
fn decode_gbk(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/* ---------- 文件读取 ---------- */

pub(crate) fn suggested_title(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "导入的书".into())
}

pub(crate) fn read_and_split(path: &str) -> Result<(String, Vec<VolumeDraft>), String> {
    let p = Path::new(path);
    let meta = fs::metadata(p).map_err(|e| format!("读取文件失败：{e}"))?;
    if !meta.is_file() {
        return Err("请选择一个文本文件".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("文件过大（上限 {} MB），请先拆分后再导入", MAX_BYTES / 1024 / 1024));
    }
    let bytes = fs::read(p).map_err(|e| format!("读取文件失败：{e}"))?;
    if bytes.is_empty() {
        return Err("文件是空的".into());
    }
    let text = decode_text(&bytes);
    let volumes = split_manuscript(&text);
    if volumes.iter().all(|v| v.chapters.is_empty()) {
        return Err("没有识别到正文内容".into());
    }
    Ok((text, volumes))
}

/* ---------- Tauri 命令 ---------- */

/// 导入预检：只返回识别到的分卷/分章结构（不含正文），供前端确认后再导入
#[tauri::command]
pub fn manuscript_preview(path: String) -> Result<ManuscriptPreview, String> {
    let (_, volumes) = read_and_split(&path)?;
    let mut total_chapters = 0u64;
    let mut total_words = 0u64;
    let preview_volumes: Vec<ManuscriptVolumePreview> = volumes
        .iter()
        .map(|v| {
            let chapters: Vec<ManuscriptChapterPreview> = v
                .chapters
                .iter()
                .map(|c| {
                    let word_count = count_words(c.body.trim());
                    total_chapters += 1;
                    total_words += word_count;
                    ManuscriptChapterPreview { title: c.title.clone(), word_count }
                })
                .collect();
            ManuscriptVolumePreview { title: v.title.clone(), chapters }
        })
        .collect();
    Ok(ManuscriptPreview {
        title: suggested_title(&path),
        volumes: preview_volumes,
        total_chapters,
        total_words,
    })
}

/// 正式导入：建书 → 建卷/章 → 写正文（一次持锁，避免与自动保存并发）
#[tauri::command]
pub fn import_manuscript(
    state: State<'_, AppState>,
    path: String,
    title: Option<String>,
) -> Result<ManuscriptImportResult, String> {
    let (_, volumes) = read_and_split(&path)?;
    let dir = state.data_dir();
    let book_title = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| suggested_title(&path));

    let _g = storage::write_lock();
    let mut story = storage::create_book_core(&dir, &book_title)?;
    story.volumes = Vec::with_capacity(volumes.len());
    for v in &volumes {
        let mut volume = Volume {
            id: Uuid::new_v4().to_string(),
            title: v.title.clone(),
            chapters: Vec::new(),
            outline: String::new(),
        };
        for c in &v.chapters {
            let body = c.body.trim().to_string();
            let chapter_id = Uuid::new_v4().to_string();
            storage::atomic_write(&storage::chapter_file(&dir, &story.id, &chapter_id), &body)?;
            volume.chapters.push(ChapterMeta {
                id: chapter_id,
                title: c.title.clone(),
                word_count: count_words(&body),
                updated_at: storage::now_iso(),
                summary: None,
                hook: None,
                hooks: Vec::new(),
                tension_target: None,
                draft: None,
            });
        }
        story.volumes.push(volume);
    }
    storage::save_story_to(&dir, &mut story)?;

    let total_chapters = story.volumes.iter().map(|v| v.chapters.len() as u64).sum();
    let total_words = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .map(|c| c.word_count)
        .sum();
    Ok(ManuscriptImportResult {
        ok: true,
        error: None,
        book_id: Some(story.id.clone()),
        title: Some(story.title.clone()),
        total_chapters,
        total_words,
    })
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_chinese_chapter_headings() {
        let text = "第一章 雪夜\n正文一\n\n第二章 归途\n正文二\n";
        let vols = split_manuscript(text);
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].title, "第一卷");
        assert_eq!(vols[0].chapters.len(), 2);
        assert_eq!(vols[0].chapters[0].title, "第一章 雪夜");
        assert!(vols[0].chapters[0].body.contains("正文一"));
        assert!(!vols[0].chapters[0].body.contains("第一章"));
    }

    #[test]
    fn splits_volumes_and_markdown_headings() {
        let text = "第一卷 风起\n# 第一章 启程\n甲\n第二卷 云涌\n## 第二章 抵达\n乙\n";
        let vols = split_manuscript(text);
        assert_eq!(vols.len(), 2);
        assert_eq!(vols[0].title, "第一卷 风起");
        assert_eq!(vols[1].title, "第二卷 云涌");
        assert_eq!(vols[0].chapters[0].title, "第一章 启程");
        assert_eq!(vols[1].chapters[0].title, "第二章 抵达");
    }

    #[test]
    fn volume_before_first_chapter_uses_its_title() {
        let vols = split_manuscript("第一卷 风起\n第一章 启程\n正文");
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].title, "第一卷 风起");
        assert_eq!(vols[0].chapters.len(), 1);
    }

    #[test]
    fn no_heading_becomes_single_chapter() {
        let text = "只有一段正文。\n没有章节标题。";
        let vols = split_manuscript(text);
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].chapters.len(), 1);
        assert_eq!(vols[0].chapters[0].title, "正文");
    }

    #[test]
    fn ignores_sentence_like_lines() {
        let text = "第一章 开始\n他想起第一章的事。\n然后呢？\n第二回合开始了\n第二章 真正的开始\n内容";
        let vols = split_manuscript(text);
        assert_eq!(vols[0].chapters.len(), 2);
        assert_eq!(vols[0].chapters[1].title, "第二章 真正的开始");
        assert!(vols[0].chapters[0].body.contains("他想起第一章的事"));
        assert!(vols[0].chapters[0].body.contains("第二回合开始了"));
    }

    #[test]
    fn keeps_long_preamble_as_preface() {
        let mut text = "前言部分".repeat(60);
        text.push_str("\n第一章 开始\n正文");
        let vols = split_manuscript(&text);
        assert_eq!(vols[0].chapters.len(), 2);
        assert_eq!(vols[0].chapters[0].title, "前言");
    }

    #[test]
    fn special_chapter_headings() {
        let vols = split_manuscript("楔子\n旧事\n第一章 开端\n正文");
        assert_eq!(vols[0].chapters.len(), 2);
        assert_eq!(vols[0].chapters[0].title, "楔子");
    }

    #[test]
    fn english_chapter_headings() {
        let vols = split_manuscript("Chapter 1\nHello\nChapter 2\nWorld");
        assert_eq!(vols[0].chapters.len(), 2);
        assert_eq!(vols[0].chapters[0].title, "Chapter 1");
    }

    #[test]
    fn decodes_bom_and_utf16() {
        let s = "第一章 雪夜\n正文";
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(s.as_bytes());
        assert_eq!(decode_text(&bom), s);

        let mut utf16 = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&utf16), s);
    }
}
