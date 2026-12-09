//! 存储层：书籍 = 文件夹，story.json 元信息 + chapters/*.md 正文
//! 原子写（tmp + rename）+ 每章 5 份滚动备份；v1 story.json 经 serde default 自动迁移

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Utc;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::state::AppState;
use crate::types::{
    BackupSettings, BookMeta, ChapterBackupInfo, ChapterMeta, ExportOptions, ExportResult,
    SaveChapterResult, SnapshotInfo, Story, Volume,
};

/// 每章上次备份时间（3 分钟内不重复备份）
static LAST_BACKUP: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// v2.3（R3）：进程级写入互斥锁。
/// story.json / usage.json / writing.json 都是「读-改-写」文件，
/// 并发写（自动保存 × 流水线 × 审计 × 用量记账）会造成丢失更新与固定 tmp 冲突。
/// 约定：所有 load→mutate→save 序列必须整体包在 `write_lock()` 的 guard 作用域内；
/// `save_story_to` 本身不加锁（防止嵌套死锁），由各调用方持有。
static WRITE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// 取写入互斥锁 guard（RAII：guard 离开作用域自动释放）。
/// 锁被毒化（持锁者 panic）时恢复后继续，桌面单用户场景可接受。
pub fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/* ---------- 路径工具 ---------- */

pub fn books_dir(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("novels");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn book_root(data_dir: &Path, book_id: &str) -> PathBuf {
    let root = books_dir(data_dir).join(book_id);
    let _ = fs::create_dir_all(root.join("chapters"));
    let _ = fs::create_dir_all(root.join("backups"));
    root
}

pub fn story_path(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("story.json")
}

/// v2.8：书内蓝图原文路径（novels/<书>/blueprint.json，随归档自然打包；不进 story.json）
pub fn blueprint_path(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("blueprint.json")
}

/// v2.8：list_books 跳过规则——隐藏目录（`.` 开头）与灵感成书暂存目录残留（含 tmp-bp-）
pub fn is_skippable_book_dir(name: &str) -> bool {
    // v2.9.5：`.old-` 是覆盖导入的旧目录换位名——崩溃/失败残留时不得被当成第二本书
    name.starts_with('.') || name.contains("tmp-bp-") || name.contains(".old-")
}

pub fn chapter_file(data_dir: &Path, book_id: &str, chapter_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("chapters").join(format!("{chapter_id}.md"))
}

/* ---------- v4.2：章节回收站路径 ---------- */

fn trash_dir(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("trash")
}

fn trash_meta_path(data_dir: &Path, book_id: &str, trash_id: &str) -> PathBuf {
    trash_dir(data_dir, book_id).join(format!("{trash_id}.json"))
}

fn trash_content_path(data_dir: &Path, book_id: &str, trash_id: &str) -> PathBuf {
    trash_dir(data_dir, book_id).join(format!("{trash_id}.md"))
}

fn valid_trash_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/* ---------- v2.6：共享世界观 / 快照 / 封面 路径工具 ---------- */

/// 共享世界观库根目录：顶层 data/shared-worlds/<worldId>/（独立于 books_dir，多书共享）
pub fn worlds_root(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("shared-worlds");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// 某个共享库目录（worldId 必须以 `w_` 开头且无路径分隔符）
pub fn world_root(data_dir: &Path, world_id: &str) -> Result<PathBuf, String> {
    if world_id.len() <= 2
        || !world_id.starts_with("w_")
        || world_id.contains('/')
        || world_id.contains('\\')
        || world_id.contains("..")
        || world_id.contains('.')
    {
        return Err(format!("非法的世界观库标识：{world_id}"));
    }
    Ok(worlds_root(data_dir).join(world_id))
}

/// 书目录封面路径（约定 cover.png）
pub fn cover_file(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("cover.png")
}

/// 覆盖导入的 pre-import 快照（v2.6 QA BUG-1 修复）。
/// 必须放在书目录之外（<data>/backups/pre-import-<ts>-<bookId>/），
/// 否则快照随旧书目录 rename + remove_dir_all 一起被销毁，原书无法找回。
/// 同样跳过 versions 子目录。返回快照根路径。
pub fn pre_import_snapshot(data_dir: &Path, book_id: &str, name: &str) -> Result<PathBuf, String> {
    valid_book_id(book_id)?;
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(format!("非法的快照名：{name}"));
    }
    let src = books_dir(data_dir).join(book_id);
    let dst = data_dir.join("backups").join(format!("{name}-{book_id}"));
    fs::create_dir_all(&dst).map_err(|e| format!("创建快照目录失败：{e}"))?;
    copy_dir_recursive(&src, &dst, &|p: &Path| {
        p.file_name().map(|n| n != std::ffi::OsStr::new("versions")).unwrap_or(true)
    })?;
    Ok(dst)
}

/// 递归复制目录（filter 决定子目录是否进入；默认全进）
pub fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    filter: &(impl Fn(&Path) -> bool + ?Sized),
) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败：{e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录失败：{e}"))?;
    for entry in entries.filter_map(|e| e.ok()) {
        let from = entry.path();
        if from.is_dir() {
            if !filter(&from) {
                continue;
            }
            let to = dst.join(entry.file_name());
            copy_dir_recursive(&from, &to, filter)?;
        } else {
            let to = dst.join(entry.file_name());
            fs::copy(&from, &to).map_err(|e| format!("复制文件失败：{from:?} → {e}"))?;
        }
    }
    Ok(())
}

/// 清理书目录下的 *.tmp-* 临时文件（原子写失败遗留；导入解包 tmp 同样适用），
/// 以及灵感成书暂存目录残留 novels/.tmp-bp-<uuid8>/（v2.8）
pub fn cleanup_tmp_files(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.contains("tmp-") {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
    // v2.8：成书暂存目录（novels/.tmp-bp-*）崩溃残留
    // v2.9.5：覆盖导入旧目录换位残留（novels/<id>.old-*）与书内 tmp- 文件一并清理
    // v2.9.8：清理 `.old-*` 前先判断——若对应的 `<id>` 目录不存在或缺 story.json（覆盖导入在
    // "旧目录已改名 → 新目录落位/写 story.json" 之间崩溃），`.old-*` 是原书的唯一完整副本，
    // 必须改名回去而不是删除
    let novels = dir.join("novels");
    if let Ok(entries) = fs::read_dir(&novels) {
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_dir() && name.starts_with(".tmp-bp-") {
                let _ = fs::remove_dir_all(&p);
                continue;
            }
            if p.is_dir() && name.contains(".old-") {
                let orig_id = name.split_once(".old-").map(|(a, _)| a).unwrap_or("");
                let target = novels.join(orig_id);
                let target_ok = target.join("story.json").exists();
                if !target_ok {
                    // 原书目录缺失/不完整 → 把旧目录改回去恢复原书
                    if target.exists() {
                        let _ = fs::remove_dir_all(&target);
                    }
                    if fs::rename(&p, &target).is_ok() {
                        eprintln!("覆盖导入未完成，已从换位目录恢复原书：{orig_id}");
                        continue;
                    }
                }
                let _ = fs::remove_dir_all(&p);
                continue;
            }
            // 书内子目录（chapters/backups/stylecards/revisions）的 atomic_write 残片
            if p.is_dir() && !is_skippable_book_dir(&name) {
                for sub in ["chapters", "backups", "stylecards", "revisions"] {
                    let d = p.join(sub);
                    if let Ok(files) = fs::read_dir(&d) {
                        for f in files.filter_map(|e| e.ok()) {
                            let fp = f.path();
                            if fp.is_file() {
                                let fname = f.file_name().to_string_lossy().to_string();
                                if fname.contains("tmp-") {
                                    let _ = fs::remove_file(&fp);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/* ---------- v2.7：pre-import 快照管理 ---------- */

/// 快照目录名解析结果：ts（rfc3339 中 ':' '.' 已替换为 '-'）+ bookId
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotName {
    pub ts: String,
    pub book_id: String,
}

/// 严格解析 pre-import-<ts>-<bookId> 快照目录名。
/// 非此格式（含用户手建目录、旧版无法解析的目录）一律返回 None——调用方不清理不显示。
/// 时间戳段只允许 [0-9 T - + Z]；bookId 段额外要求字母数字（时间戳含 T/+，天然不会被误认成 bookId）。
pub fn parse_snapshot_name(name: &str) -> Option<SnapshotName> {
    const PREFIX: &str = "pre-import-";
    let rest = name.strip_prefix(PREFIX)?;
    if rest.len() < 2 {
        return None;
    }
    for (i, _) in rest.match_indices('-') {
        let (ts, book_id) = (&rest[..i], &rest[i + 1..]);
        if !is_snapshot_ts(ts) || !is_snapshot_book_id(book_id) {
            continue;
        }
        return Some(SnapshotName { ts: ts.to_string(), book_id: book_id.to_string() });
    }
    None
}

/// 快照时间戳段：rfc3339 去掉 ':' '.' 后的形态（YYYY-MM-DDTHH-MM-SS[-frac][+HH-MM][Z]）。
/// 额外要求末尾是时区尾（'Z' 或 ±HH-MM），否则纳秒段/分钟段的 '-' 会被误当成 bookId 分割点。
fn is_snapshot_ts(ts: &str) -> bool {
    if ts.len() < "YYYY-MM-DDTHH-MM-SS".len() || !ts.contains('T') {
        return false;
    }
    if !ts.bytes().all(|b| {
        b.is_ascii_digit() || b == b'-' || b == b'T' || b == b'+' || b == b'Z'
    }) {
        return false;
    }
    if ts.ends_with('Z') {
        return true;
    }
    let b = ts.as_bytes();
    let n = b.len();
    if n < 6 {
        return false;
    }
    let sign = b[n - 6];
    sign == b'+'
        && b[n - 5].is_ascii_digit()
        && b[n - 4].is_ascii_digit()
        && b[n - 3] == b'-'
        && b[n - 2].is_ascii_digit()
        && b[n - 1].is_ascii_digit()
}

/// 快照 bookId 段：字母数字 + 连字符（uuid 形态），拒绝 '..' 与空
fn is_snapshot_book_id(book_id: &str) -> bool {
    !book_id.is_empty()
        && !book_id.contains("..")
        && valid_book_id(book_id).is_ok()
        && book_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// 解析快照时间戳为 UTC 时间（秒级足够；失败返回 None 则该快照跳过清理）
fn parse_snapshot_ts(ts: &str) -> Option<chrono::DateTime<Utc>> {
    use chrono::TimeZone;
    let (date, time) = ts.split_once('T')?;
    let mut it = time.split('-');
    let h: u32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let s: u32 = it.next()?.parse().ok()?;
    if h > 23 || m > 59 || s > 59 {
        return None;
    }
    let d = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(Utc.from_utc_datetime(&d.and_hms_opt(h, m, s)?))
}

/// 递归统计目录字节数
pub fn dir_size_recursive(dir: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size_recursive(&p);
            } else if let Ok(meta) = fs::metadata(&p) {
                total += meta.len();
            }
        }
    }
    total
}

/// 遍历 backups/，按目录名内时间戳（而非 mtime——Windows 下复制会刷新 mtime）清理过期快照。
/// days = None 永不清理；解析失败的目录一律跳过；删除失败静默（不阻塞主流程）。
pub fn cleanup_expired_snapshots(data_dir: &Path, days: Option<u32>) -> usize {
    let Some(days) = days else { return 0 };
    if days == 0 {
        return 0;
    }
    let root = data_dir.join("backups");
    let Ok(rd) = fs::read_dir(&root) else { return 0 };
    let now = Utc::now();
    let mut removed = 0usize;
    for entry in rd.filter_map(|e| e.ok()) {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(snap) = parse_snapshot_name(&name) else { continue };
        let Some(ts) = parse_snapshot_ts(&snap.ts) else { continue };
        if (now - ts).num_days() >= days as i64 {
            if fs::remove_dir_all(&p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// 列出全部可识别的 pre-import 快照（新→旧）
pub fn list_snapshots(data_dir: &Path) -> Vec<SnapshotInfo> {
    let root = data_dir.join("backups");
    let mut out: Vec<SnapshotInfo> = Vec::new();
    if let Ok(rd) = fs::read_dir(&root) {
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(snap) = parse_snapshot_name(&name) else { continue };
            let created_at = match parse_snapshot_ts(&snap.ts) {
                Some(t) => t.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
                None => snap.ts.clone(),
            };
            out.push(SnapshotInfo {
                name,
                book_id: snap.book_id,
                created_at,
                size_bytes: dir_size_recursive(&p),
            });
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// 删除指定快照（名字必须严格匹配快照格式，防误删手建目录）
pub fn delete_snapshot(data_dir: &Path, name: &str) -> Result<(), String> {
    if parse_snapshot_name(name).is_none() {
        return Err(format!("非法的快照名（仅可删除 pre-import-<时间戳>-<书id> 格式快照）：{name}"));
    }
    let p = data_dir.join("backups").join(name);
    if !p.is_dir() {
        return Err("快照不存在".to_string());
    }
    fs::remove_dir_all(&p).map_err(|e| format!("删除快照失败：{e}"))
}

/// 快照清理 / 备份设置读写命令（与快照逻辑同模块；config 读-改-写沿用既有互斥约定）
#[tauri::command]
pub fn backup_settings_get(state: State<'_, AppState>) -> Result<BackupSettings, String> {
    let cfg = crate::llm::load_app_config_file(&state);
    Ok(BackupSettings {
        last_archive_at: cfg.last_archive_at,
        snapshot_cleanup_days: cfg.snapshot_cleanup_days,
        archive_reminder_enabled: cfg.archive_reminder_enabled,
        archive_reminder_days: cfg.archive_reminder_days,
        auto_archive_days: cfg.auto_archive_days,
        auto_archive_keep: cfg.auto_archive_keep,
        last_auto_archive_at: cfg.last_auto_archive_at,
    })
}

/// 保存备份设置（只写备份相关键，不动 llm/imageApi/dailyGoal；v2.10 含自动归档周期/保留份数）
#[tauri::command]
pub fn backup_settings_save(
    state: State<'_, AppState>,
    snapshot_cleanup_days: Option<u32>,
    archive_reminder_enabled: bool,
    archive_reminder_days: u32,
    auto_archive_days: Option<u32>,
    auto_archive_keep: Option<u32>,
) -> Result<(), String> {
    if archive_reminder_days == 0 {
        return Err("备份提醒周期至少为 1 天".to_string());
    }
    let mut cfg = crate::llm::load_app_config_file(&state);
    cfg.snapshot_cleanup_days = snapshot_cleanup_days;
    cfg.archive_reminder_enabled = archive_reminder_enabled;
    cfg.archive_reminder_days = archive_reminder_days;
    if let Some(d) = auto_archive_days {
        cfg.auto_archive_days = d;
    }
    if let Some(k) = auto_archive_keep {
        cfg.auto_archive_keep = k;
    }
    crate::llm::save_app_config_file(&state, &cfg)
}

/// 快照列表命令（backups/ 下全部可识别 pre-import 快照）
#[tauri::command]
pub fn backup_snapshot_list(state: State<'_, AppState>) -> Result<Vec<SnapshotInfo>, String> {
    Ok(list_snapshots(&state.data_dir()))
}

/// 删除单个快照命令
#[tauri::command]
pub fn backup_snapshot_delete(state: State<'_, AppState>, name: String) -> Result<(), String> {
    delete_snapshot(&state.data_dir(), &name)
}

/// v2.7 QA BUG-1：归档成功后刷新全局 lastArchiveAt（导出/导入共用；失败静默——提醒只是体验项）。
/// config 读-改-写全程持有 WRITE_LOCK（WRITE_LOCK 是普通 Mutex 不可重入，
/// 因此此处必须直接 atomic_write，不可再调 save_app_config_file 造成双重加锁死锁）
pub fn touch_last_archive_dir(data_dir: &std::path::Path) {
    let cfg_path = data_dir.join("config.json");
    let _guard = write_lock();
    // v2.9.8：损坏时先保留现场再回落，避免用默认值覆盖掉 API Key 等
    // v4.0.1（R-02）：统一走 llm 的加解密读写，避免把明文 Key 写回
    let mut cfg: crate::types::AppConfig = crate::llm::read_app_config_at(&cfg_path).unwrap_or_default();
    cfg.last_archive_at = Some(Utc::now().to_rfc3339());
    let _ = crate::llm::write_app_config_at(&cfg_path, &cfg);
}

/// 原子写：先写临时文件再改名，杜绝写一半损坏。
/// v2.3（R3）：临时文件名带唯一后缀——固定 .tmp 名在两个写入方并发时
/// 会互相踩踏（一方 rename 后另一方再 write 报错 / 内容错乱）。
pub fn atomic_write(file: &Path, data: &str) -> Result<(), String> {
    let tmp = file.with_extension(format!("tmp-{}", Uuid::new_v4().simple()));
    fs::write(&tmp, data).map_err(|e| format!("写入临时文件失败：{e}"))?;
    fs::rename(&tmp, file).map_err(|e| format!("落盘失败：{e}"))
}

/// v2.9.7：读取 JSON 文件，**损坏时先把原件改名 `.corrupt-<ts>` 保留现场**再返回 None。
/// 此前各处 `read_to_string(..).ok().and_then(from_str).ok().unwrap_or_default()` 直接回落空值，
/// 下一次保存就把损坏文件覆盖——用户数据无提示蒸发且无从恢复。
/// 返回 Ok(None) = 文件不存在或已损坏（已保留现场）；Err 仅在读本身失败（权限等）
pub fn read_json_salvage<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    let raw = match fs::read_to_string(file) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return None,
    };
    match serde_json::from_str::<T>(&raw) {
        Ok(v) => Some(v),
        Err(_) => {
            let ts = chrono::Utc::now().to_rfc3339().replace([':', '.'], "-");
            let kept = file.with_extension(format!("corrupt-{ts}.json"));
            if fs::rename(file, &kept).is_ok() {
                eprintln!("JSON 损坏，已保留现场：{}", kept.display());
            }
            None
        }
    }
}

pub(crate) fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

/* ---------- story.json 读写（含 v1→v2 迁移） ---------- */

/// 读 story.json；缺失的 v2 字段由 serde default 补齐（migrate_v1_to_v2）
pub fn load_story_from(data_dir: &Path, book_id: &str) -> Result<Story, String> {
    let path = story_path(data_dir, book_id);
    let raw = fs::read_to_string(&path).map_err(|_| format!("书籍不存在：{book_id}"))?;
    let story: Story = serde_json::from_str(&raw)
        .map_err(|e| format!("story.json 解析失败（已尝试向前兼容迁移）：{e}"))?;
    let mut story = migrate_v1_to_v2(story);
    // v4.2：章节引用以 id 为权威；旧稿首次读取时按序号回填 id
    sync_chapter_refs(&mut story);
    // v2.9.7：id 缺失/不一致时以目录名为准——此前补成 "unknown" 会让书架出现打不开的幽灵书，
    // 且后续保存会分裂出 novels/unknown/ 目录
    if story.id != book_id {
        story.id = book_id.to_string();
    }
    Ok(story)
}

/// v4.2：章节引用同步（纯函数）。
/// 伏笔与审计的 `*_id` 是权威值，章节序号只是派生缓存：
/// 旧稿首次读取时按序号回填 id；之后插章、挪章、删章都以 id 为准重算序号。
pub fn sync_chapter_refs(story: &mut Story) {
    let ordered: Vec<String> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter().map(|c| c.id.clone()))
        .collect();
    let order_of = |id: &str| ordered.iter().position(|c| c == id).map(|p| p as u32 + 1);

    for f in story.foreshadows.iter_mut() {
        let plant_id = f.plant_chapter_id.trim().to_string();
        if plant_id.is_empty() {
            if f.plant_chapter > 0 {
                match ordered.get(f.plant_chapter as usize - 1) {
                    Some(id) => f.plant_chapter_id = id.clone(),
                    None => f.plant_chapter = 0,
                }
            }
        } else {
            match order_of(&plant_id) {
                Some(order) => {
                    f.plant_chapter_id = plant_id;
                    f.plant_chapter = order;
                }
                None => {
                    // 埋设章已删除：清空失效引用，序号归零由 UI 提示“待重新确认”
                    f.plant_chapter_id.clear();
                    f.plant_chapter = 0;
                }
            }
        }
        sync_optional_ref(&mut f.due_chapter_id, &mut f.due_chapter, &ordered, &order_of, true);
        sync_optional_ref(&mut f.resolved_chapter_id, &mut f.resolved_chapter, &ordered, &order_of, false);
    }

    if let Some(audit) = story.audit.as_mut() {
        for issue in audit.issues.iter_mut() {
            // v4.2：旧报告补稳定 id（按类型+描述哈希，重复读取保持一致）与默认状态
            if issue.id.is_empty() {
                use std::collections::hash_map::DefaultHasher;
                use std::hash::{Hash, Hasher};
                let mut h = DefaultHasher::new();
                issue.kind.hash(&mut h);
                issue.description.hash(&mut h);
                issue.id = format!("legacy-{:016x}", h.finish());
            }
            if issue.status.is_empty() {
                issue.status = "pending".into();
            }
            let mut ids: Vec<String> = Vec::new();
            if issue.chapter_ids.is_empty() {
                for &order in &issue.chapter_refs {
                    if order > 0 {
                        if let Some(id) = ordered.get(order as usize - 1) {
                            if !ids.contains(id) {
                                ids.push(id.clone());
                            }
                        }
                    }
                }
            } else {
                for id in &issue.chapter_ids {
                    if order_of(id.as_str()).is_some() && !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
            }
            issue.chapter_refs = ids.iter().filter_map(|id| order_of(id.as_str())).collect();
            issue.chapter_ids = ids;
        }
    }
}

/// 可选章节引用（期望回收章 / 回收章）的 id↔序号同步
fn sync_optional_ref(
    id: &mut Option<String>,
    index: &mut Option<u32>,
    ordered: &[String],
    order_of: &impl Fn(&str) -> Option<u32>,
    allow_future: bool,
) {
    match id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => match order_of(raw) {
            Some(order) => {
                *id = Some(raw.to_string());
                *index = Some(order);
            }
            None => {
                *id = None;
                *index = None;
            }
        },
        _ => match *index {
            Some(order) if order > 0 => match ordered.get(order as usize - 1) {
                // 该章已存在 → 绑定 id，后续插入/挪章不会漂移
                Some(id_at_order) => *id = Some(id_at_order.clone()),
                // 期望回收章允许指向尚未写到的未来章，保留序号计划
                None if allow_future => {}
                None => *index = None,
            },
            _ => {
                *id = None;
                *index = None;
            }
        },
    }
}

/// v1→v2 迁移：补齐默认开关、旧稿 id 兜底
pub fn migrate_v1_to_v2(mut story: Story) -> Story {
    if story.id.is_empty() {
        story.id = "unknown".into();
    }
    // 旧 HooksConfig.enabled 可能缺省 → 开启
    // PipelineConfig/TensionConfig/StoryMemory 均已由 serde default 补齐
    story
}

pub fn save_story_to(data_dir: &Path, story: &mut Story) -> Result<(), String> {
    // v4.2：落盘前按 id 重算章节序号，插入/挪章/删章后缓存永不漂移
    sync_chapter_refs(story);
    story.updated_at = now_iso();
    let json = serde_json::to_string_pretty(story).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&story_path(data_dir, &story.id), &json)
}

/// 备份章节正文：每章保留最近 5 份，3 分钟内不重复（force 强制）
pub fn backup_chapter_file(data_dir: &Path, book_id: &str, chapter_id: &str, content: &str, force: bool) {
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    {
        let mut map = LAST_BACKUP.lock().unwrap_or_else(|e| e.into_inner());
        // v2.9.7：时钟回拨时 `now - last` 会下溢回绕 → 立刻备份并快速轮转掉好备份；改 saturating_sub
        let last = map.get(chapter_id).copied().unwrap_or(0);
        if !force && now_ms.saturating_sub(last) < 3 * 60 * 1000 {
            return;
        }
        // v2.9.7：节流表只增不删会无限增长；超过 1000 条时淘汰 1 小时前的记录
        if map.len() > 1000 {
            let cutoff = now_ms.saturating_sub(60 * 60 * 1000);
            map.retain(|_, ts| *ts > cutoff);
        }
        map.insert(chapter_id.to_string(), now_ms);
    }
    let dir = books_dir(data_dir).join(book_id).join("backups");
    let _ = fs::create_dir_all(&dir);
    let stamp = now_iso().replace([':', '.'], "-");
    let _ = atomic_write(&dir.join(format!("{chapter_id}.{stamp}.md")), content);
    // 只保留最近 5 份
    if let Ok(files) = fs::read_dir(&dir) {
        let mut names: Vec<String> = files
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(&format!("{chapter_id}.")))
            .collect();
        names.sort();
        let excess = names.len().saturating_sub(5);
        for name in names.into_iter().take(excess) {
            let _ = fs::remove_file(dir.join(name));
        }
    }
}

/* ---------- Tauri 命令 ---------- */

#[tauri::command]
pub fn list_books(state: State<'_, AppState>) -> Result<Vec<BookMeta>, String> {
    let dir = state.data_dir();
    let root = books_dir(&dir);
    let mut metas: Vec<BookMeta> = Vec::new();
    let entries = fs::read_dir(&root).map_err(|e| format!("读取书籍目录失败：{e}"))?;
    for entry in entries.filter_map(|e| e.ok()) {
        let id = entry.file_name().to_string_lossy().to_string();
        // v2.8 防御：跳过隐藏目录与灵感成书暂存目录残留（.tmp-bp-* 崩溃残留永不入架）
        if is_skippable_book_dir(&id) {
            continue;
        }
        if !story_path(&dir, &id).exists() {
            continue;
        }
        if let Ok(story) = load_story_from(&dir, &id) {
            let chapters: Vec<&ChapterMeta> = story.volumes.iter().flat_map(|v| v.chapters.iter()).collect();
            // v2.9.7：以目录名为准——旧版/手改 story.json 缺 id 时 migrate 会补成 "unknown"，
            // 书架显示 id=unknown 的书却打不开，且 save_chapter_core 会把字节写进 novels/unknown/
            metas.push(BookMeta {
                id,
                title: story.title,
                updated_at: story.updated_at,
                total_chapters: chapters.len() as u64,
                total_words: chapters.iter().map(|c| c.word_count).sum(),
            });
        }
    }
    metas.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(metas)
}

#[tauri::command]
pub fn create_book(state: State<'_, AppState>, title: String) -> Result<Story, String> {
    let dir = state.data_dir();
    let _g = write_lock(); // R3：create_book 内部 load→save 序列持锁
    create_book_core(&dir, &title)
}

/// v4.3：建书核心（与 State/命令解耦，存量书稿导入复用）。
/// 调用方需自行持有 write_lock；返回已完成落盘的 Story。
pub fn create_book_core(data_dir: &Path, title: &str) -> Result<Story, String> {
    let id = Uuid::new_v4().to_string();
    book_root(data_dir, &id);
    let mut story = Story {
        id: id.clone(),
        title: title.to_string(),
        created_at: now_iso(),
        updated_at: now_iso(),
        volumes: vec![Volume { id: Uuid::new_v4().to_string(), title: "第一卷".into(), chapters: vec![], outline: String::new() }],
        constitution: String::new(),
        cards: vec![],
        seed: None,
        outline: vec![],
        knowledge: vec![],
        pipeline: Default::default(),
        foreshadows: vec![],
        memory: Default::default(),
        hooks: crate::types::HooksConfig::default(),
        tension: Default::default(),
        inspiration: vec![],
        character_states: vec![],
        audit: None,
        style_card_id: None,
        shared_refs: vec![],
        cover: None,
        bible: Default::default(),
        book_outline: String::new(),
        character_relations: vec![],
    };
    save_story_to(data_dir, &mut story)?;
    Ok(story)
}

#[tauri::command]
pub fn load_story(state: State<'_, AppState>, book_id: String) -> Result<Story, String> {
    load_story_from(&state.data_dir(), &book_id)
}

#[tauri::command]
pub fn save_story(state: State<'_, AppState>, book_id: String, mut story: Story) -> Result<(), String> {
    let dir = state.data_dir();
    let _g = write_lock(); // R3：整对象覆盖保存持锁，防止与流水线/审计并发丢失更新
    story.id = book_id.clone();
    // v2.9.3：前端持有的是旧快照，整对象覆盖会把流水线/命令刚落盘的字段回退。
    // 保存前以磁盘为准合并「非人写字段」（章节关联/字数/初稿/钩子候选/记忆/伏笔/人物/审计）。
    if let Ok(disk) = load_story_from(&dir, &book_id) {
        merge_pipeline_owned_fields(&disk, &mut story);
    }
    save_story_to(&dir, &mut story)
}

/// v2.9.3：整对象覆盖保存的字段保护。
/// 前端拥有：书名 / 宪法 / 设定卡 / 知识库 / 大纲的标题与要点 / 卷与章标题 / 流水线与钩子配置 / 资产挂接。
/// 磁盘拥有（前端快照通常落后）：outline[].chapterId、章节 wordCount/summary/hook/hooks/draft/tensionTarget、
/// memory、foreshadows、character_states、character_relations、audit；磁盘新增而前端还没有的章节也不允许被旧快照删掉。
pub fn merge_pipeline_owned_fields(disk: &Story, incoming: &mut Story) {
    for item in incoming.outline.iter_mut() {
        if let Some(d) = disk.outline.iter().find(|o| o.id == item.id) {
            item.chapter_id = d.chapter_id.clone();
        }
    }
    for vol in incoming.volumes.iter_mut() {
        for ch in vol.chapters.iter_mut() {
            if let Some(d) = disk
                .volumes
                .iter()
                .flat_map(|v| v.chapters.iter())
                .find(|c| c.id == ch.id)
            {
                ch.word_count = d.word_count;
                ch.summary = d.summary.clone();
                ch.hook = d.hook.clone();
                ch.hooks = d.hooks.clone();
                ch.draft = d.draft.clone();
                ch.tension_target = d.tension_target;
                // updatedAt 取较新者（RFC3339 字符串比较对同格式足够）
                if d.updated_at > ch.updated_at {
                    ch.updated_at = d.updated_at.clone();
                }
            }
        }
    }
    // 磁盘上新增、前端快照里还没有的章节（流水线/成书新建）不能被旧快照删掉
    for dvol in disk.volumes.iter() {
        match incoming.volumes.iter_mut().find(|v| v.id == dvol.id) {
            Some(v) => {
                for dch in dvol.chapters.iter() {
                    if !v.chapters.iter().any(|c| c.id == dch.id) {
                        v.chapters.push(dch.clone());
                    }
                }
            }
            None => incoming.volumes.push(dvol.clone()),
        }
    }
    incoming.foreshadows = disk.foreshadows.clone();
    incoming.memory = disk.memory.clone();
    incoming.character_states = disk.character_states.clone();
    // v4.1：人物关系由独立命令直接落盘，前端旧快照里通常是空的；不以磁盘为准会被整书保存清空
    incoming.character_relations = disk.character_relations.clone();
    incoming.audit = disk.audit.clone();
    // v2.9.8：封面由服务端写入（cover.rs），前端生成后不重载 story——
    // 不以磁盘为准的话，下一次任意 story 级保存会把封面写回 None（文件还在但书架/EPUB 不显示）
    incoming.cover = disk.cover.clone();
}

#[tauri::command]
pub fn create_chapter(state: State<'_, AppState>, book_id: String, volume_id: String, title: String) -> Result<Story, String> {
    let dir = state.data_dir();
    let _g = write_lock(); // R3
    let mut story = load_story_from(&dir, &book_id)?;
    let idx = story.volumes.iter().position(|v| v.id == volume_id).unwrap_or(0);
    let volume = story.volumes.get_mut(idx).ok_or("该书没有卷")?;
    let id = Uuid::new_v4().to_string();
    volume.chapters.push(ChapterMeta {
        id: id.clone(),
        title,
        word_count: 0,
        updated_at: now_iso(),
        summary: None,
        hook: None,
        hooks: vec![],
        tension_target: None,
        draft: None,
    });
    save_story_to(&dir, &mut story)?;
    atomic_write(&chapter_file(&dir, &book_id, &id), "")?;
    Ok(story)
}

#[tauri::command]
pub fn create_volume(state: State<'_, AppState>, book_id: String, title: String) -> Result<Story, String> {
    let dir = state.data_dir();
    let _g = write_lock(); // R3
    let mut story = load_story_from(&dir, &book_id)?;
    story.volumes.push(Volume { id: Uuid::new_v4().to_string(), title, chapters: vec![], outline: String::new() });
    save_story_to(&dir, &mut story)?;
    Ok(story)
}

#[tauri::command]
pub fn delete_chapter(state: State<'_, AppState>, book_id: String, chapter_id: String) -> Result<Story, String> {
    let dir = state.data_dir();
    let _g = write_lock(); // R3
    let mut story = load_story_from(&dir, &book_id)?;
    // v4.2：删除前先写回收站（正文 + 元数据），误删可从目录栏恢复
    snapshot_chapter_to_trash(&dir, &book_id, &story, &chapter_id)?;
    // v4.2：删章不再重排伏笔序号——引用按 chapter_id 定位，
    // 这里只清理指向被删章的引用；人物状态仍按序号存储，继续平移。
    let removed_order = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .position(|c| c.id == chapter_id)
        .map(|p| p as u32 + 1);
    for volume in story.volumes.iter_mut() {
        volume.chapters.retain(|c| c.id != chapter_id);
    }
    if let Some(removed) = removed_order {
        detach_chapter_refs(&mut story, &chapter_id);
        shift_character_updates(&mut story, removed);
    }
    save_story_to(&dir, &mut story)?;
    let file = chapter_file(&dir, &book_id, &chapter_id);
    if file.exists() {
        let _ = fs::remove_file(file);
    }
    Ok(story)
}

/// v4.2：把待删章节写入回收站（正文与元数据分开存，列表不回传大段正文）
fn snapshot_chapter_to_trash(
    data_dir: &Path,
    book_id: &str,
    story: &Story,
    chapter_id: &str,
) -> Result<(), String> {
    let Some((vi, ci)) = story
        .volumes
        .iter()
        .enumerate()
        .find_map(|(vi, v)| v.chapters.iter().position(|c| c.id == chapter_id).map(|ci| (vi, ci)))
    else {
        return Ok(());
    };
    let volume = &story.volumes[vi];
    let chapter = &volume.chapters[ci];
    let order = story.volumes[..vi]
        .iter()
        .map(|v| v.chapters.len())
        .sum::<usize>() as u32
        + ci as u32
        + 1;
    let trash_id = Uuid::new_v4().to_string();
    let record = crate::types::TrashChapter {
        trash_id: trash_id.clone(),
        chapter: chapter.clone(),
        volume_id: volume.id.clone(),
        volume_title: volume.title.clone(),
        order,
        index: ci,
        deleted_at: now_iso(),
    };
    let content = fs::read_to_string(chapter_file(data_dir, book_id, chapter_id)).unwrap_or_default();
    fs::create_dir_all(trash_dir(data_dir, book_id)).map_err(|e| format!("创建回收站目录失败：{e}"))?;
    atomic_write(
        &trash_meta_path(data_dir, book_id, &trash_id),
        &serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?,
    )?;
    atomic_write(&trash_content_path(data_dir, book_id, &trash_id), &content)?;
    Ok(())
}

/// v4.2：改稿成功后，把该章相关的待处理审计问题标记为已解决（忽略项不覆盖）
pub fn resolve_audit_issues_for_chapter(
    data_dir: &Path,
    book_id: &str,
    chapter_id: &str,
) -> Result<usize, String> {
    let _g = write_lock();
    let mut story = load_story_from(data_dir, book_id)?;
    let mut closed = 0usize;
    if let Some(audit) = story.audit.as_mut() {
        for issue in audit.issues.iter_mut() {
            if (issue.status.is_empty() || issue.status == "pending")
                && issue.chapter_ids.iter().any(|id| id == chapter_id)
            {
                issue.status = "resolved".into();
                closed += 1;
            }
        }
    }
    if closed > 0 {
        save_story_to(data_dir, &mut story)?;
    }
    Ok(closed)
}

/// v4.2：回收站列表（按删除时间倒序）
#[tauri::command]
pub fn list_trash_chapters(state: State<'_, AppState>, book_id: String) -> Result<Vec<crate::types::TrashChapter>, String> {
    let dir = state.data_dir();
    valid_book_id(&book_id)?;
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(trash_dir(&dir, &book_id)) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(record) = serde_json::from_str::<crate::types::TrashChapter>(&raw) {
                    items.push(record);
                }
            }
        }
    }
    items.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    Ok(items)
}

/// v4.2：恢复回收站章节（放回原卷原位置；章节 id 已存在则拒绝）
#[tauri::command]
pub fn restore_trash_chapter(state: State<'_, AppState>, book_id: String, trash_id: String) -> Result<Story, String> {
    let dir = state.data_dir();
    valid_book_id(&book_id)?;
    if !valid_trash_id(&trash_id) {
        return Err("无效的回收站记录 id".into());
    }
    let meta_path = trash_meta_path(&dir, &book_id, &trash_id);
    let raw = fs::read_to_string(&meta_path).map_err(|_| "回收站记录不存在".to_string())?;
    let record: crate::types::TrashChapter =
        serde_json::from_str(&raw).map_err(|e| format!("回收站记录损坏：{e}"))?;
    let content = fs::read_to_string(trash_content_path(&dir, &book_id, &trash_id)).unwrap_or_default();

    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    if story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .any(|c| c.id == record.chapter.id)
    {
        return Err("该章节已存在（可能已恢复过），请先刷新目录".into());
    }
    let vi = story
        .volumes
        .iter()
        .position(|v| v.id == record.volume_id)
        .unwrap_or(0);
    let volume = story.volumes.get_mut(vi).ok_or("该书没有卷，无法恢复章节")?;
    let at = record.index.min(volume.chapters.len());
    volume.chapters.insert(at, record.chapter.clone());
    save_story_to(&dir, &mut story)?;
    atomic_write(&chapter_file(&dir, &book_id, &record.chapter.id), &content)?;
    let _ = fs::remove_file(&meta_path);
    let _ = fs::remove_file(trash_content_path(&dir, &book_id, &trash_id));
    Ok(story)
}

/// v4.2：清空回收站
#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>, book_id: String) -> Result<(), String> {
    let dir = state.data_dir();
    valid_book_id(&book_id)?;
    let _g = write_lock();
    if let Ok(entries) = fs::read_dir(trash_dir(&dir, &book_id)) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".json") || name.ends_with(".md") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}


/// 埋设章被删 → 回到待确认；期望回收/已回收章被删 → 清空该引用。
pub fn detach_chapter_refs(story: &mut Story, chapter_id: &str) {
    for f in story.foreshadows.iter_mut() {
        if f.plant_chapter_id == chapter_id {
            f.status = crate::types::FS_PENDING.to_string();
            f.plant_chapter_id.clear();
            f.plant_chapter = 0;
        }
        if f.due_chapter_id.as_deref() == Some(chapter_id) {
            f.due_chapter_id = None;
            f.due_chapter = None;
        }
        if f.resolved_chapter_id.as_deref() == Some(chapter_id) {
            f.resolved_chapter_id = None;
            f.resolved_chapter = None;
        }
    }
    if let Some(audit) = story.audit.as_mut() {
        for issue in audit.issues.iter_mut() {
            issue.chapter_ids.retain(|id| id != chapter_id);
        }
    }
    // 改稿计划是独立文件，条目按 chapter_id 执行；失效章节在执行时按文件缺失报错，不在此清理
}

/// 人物状态的 updated_chapter 仍按全书序号存储，删章后 > removed 的序号 −1
fn shift_character_updates(story: &mut Story, removed: u32) {
    for state in story.character_states.iter_mut() {
        state.updated_chapter = if state.updated_chapter > removed as usize {
            state.updated_chapter - 1
        } else {
            state.updated_chapter
        };
    }
}

#[tauri::command]
pub fn read_chapter(state: State<'_, AppState>, book_id: String, chapter_id: String) -> Result<String, String> {
    let file = chapter_file(&state.data_dir(), &book_id, &chapter_id);
    if file.exists() {
        fs::read_to_string(file).map_err(|e| format!("读取章节失败：{e}"))
    } else {
        Ok(String::new())
    }
}

#[tauri::command]
pub fn save_chapter(
    state: State<'_, AppState>,
    book_id: String,
    chapter_id: String,
    content: String,
) -> Result<SaveChapterResult, String> {
    save_chapter_core(&state.data_dir(), &book_id, &chapter_id, &content)
}

/// save_chapter 核心逻辑（与 State 解耦，便于单元测试）：
/// 备份旧正文 → 原子写新正文 → 刷新章元数据字数 → 记录每日写作增量（v2.3 N1）。
pub fn save_chapter_core(data_dir: &Path, book_id: &str, chapter_id: &str, content: &str) -> Result<SaveChapterResult, String> {
    let _g = write_lock(); // R3：备份→写正文→改 story.json 的读-改-写序列整体持锁
    // v2.9.3：章节归属校验——前端串书（旧书章节 id 配新书 id）时不再把正文写进错误目录
    let mut story = load_story_from(data_dir, book_id)?;
    if !story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter())
        .any(|c| c.id == chapter_id)
    {
        return Err("章节不属于该书（可能已删除或书稿已切换），请刷新后重试".into());
    }
    let file = chapter_file(data_dir, book_id, chapter_id);
    let old_word_count = if file.exists() {
        let old = fs::read_to_string(&file).unwrap_or_default();
        let wc = crate::types::count_words(&old);
        backup_chapter_file(data_dir, book_id, chapter_id, &old, false);
        wc
    } else {
        0
    };
    atomic_write(&file, content)?;
    let word_count = crate::types::count_words(content);
    for volume in story.volumes.iter_mut() {
        for chapter in volume.chapters.iter_mut() {
            if chapter.id == chapter_id {
                chapter.word_count = word_count;
                chapter.updated_at = now_iso();
            }
        }
    }
    save_story_to(data_dir, &mut story)?;
    // v2.3（N1）：记录当日写作增量到 writing.json（独立文件，与 story.json 同锁互斥）
    record_writing(data_dir, book_id, word_count as i64 - old_word_count as i64);
    Ok(SaveChapterResult { word_count, saved_at: now_iso() })
}

/* ---------- v2.3：写作目标统计（writing.json） ---------- */

/// writing.json 路径：novels/<书>/writing.json
pub fn writing_path(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("writing.json")
}

/// 记录当日写作增量（本地日期）。
/// delta 为 0 直接返回（不写脏文件）；失败静默（统计不能打断写作）。
/// 注意：本函数不加锁——调用方 save_chapter_core 已持有 write_lock（Mutex 不可重入）；
/// 测试直接调用时单线程无竞争。
pub fn record_writing(data_dir: &Path, book_id: &str, delta: i64) {
    if delta == 0 {
        return;
    }
    let file = writing_path(data_dir, book_id);
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut data: crate::types::WritingFile = read_json_salvage(&file).unwrap_or_default();
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    *data.days.entry(day).or_insert(0) += delta;
    data.total += delta;
    if let Ok(json) = serde_json::to_string(&data) {
        let _ = atomic_write(&file, &json);
    }
}

/// 读取写作统计（无文件返回空结构）
pub fn get_writing_stats_core(data_dir: &Path, book_id: &str) -> crate::types::WritingFile {
    fs::read_to_string(writing_path(data_dir, book_id))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_writing_stats(state: State<'_, AppState>, book_id: String) -> Result<crate::types::WritingFile, String> {
    Ok(get_writing_stats_core(&state.data_dir(), &book_id))
}

/* ---------- v2.4 风格卡（stylecards/<id>.json） ---------- */

/// 书籍 id 校验：非空、不含路径分隔符 / 点号（防目录穿越）
/// 书籍 id / 目录名合法性校验（防路径穿越；v2.6 起 pub 供 archive/worlds 模块复用）
pub fn valid_book_id(book_id: &str) -> Result<(), String> {
    let trimmed = book_id.trim();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
        "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    let bad = book_id.is_empty()
        || book_id.contains('/')
        || book_id.contains('\\')
        || book_id.contains("..")
        // v2.9.3：':' 会让 Windows 把 `Path::join` 前缀丢弃（落到相对盘符路径），
        // 也会产生 NTFS ADS 形态文件名；控制字符、首尾点/空格与设备保留名同理
        || book_id.contains(':')
        || book_id.chars().any(|c| c.is_control())
        || book_id.starts_with('.')
        || trimmed.ends_with('.')
        || reserved.iter().any(|r| book_id.trim().eq_ignore_ascii_case(r));
    if bad {
        return Err(format!("非法的书籍标识：{book_id}"));
    }
    Ok(())
}

/// 风格卡 id 校验：必须是 Rust 生成的 `sc_` 前缀 id（防路径穿越 / 伪装扩展名）
pub fn is_valid_stylecard_id(id: &str) -> bool {
    id.len() > 3
        && id.starts_with("sc_")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && !id.contains('.')
}

fn stylecards_dir(data_dir: &Path, book_id: &str) -> PathBuf {
    let dir = books_dir(data_dir).join(book_id).join("stylecards");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn stylecard_path(data_dir: &Path, book_id: &str, card_id: &str) -> PathBuf {
    stylecards_dir(data_dir, book_id).join(format!("{card_id}.json"))
}

/// 生成新风格卡 id：`sc_` 前缀 + 毫秒时间戳（Rust 侧生成，杜绝前端注入路径）
/// v2.9 起 pub：灵感成书深拷贝风格卡进新书时复用（inspiration.rs copy_stylecard_into）
pub fn new_stylecard_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    format!("sc_{ms}{}", Uuid::new_v4().simple())
}

/// 按 id 读取单张风格卡（不存在 / 解析失败返回 None）
pub fn load_stylecard_core(data_dir: &Path, book_id: &str, card_id: &str) -> Option<crate::types::StyleCard> {
    if valid_book_id(book_id).is_err() || !is_valid_stylecard_id(card_id) {
        return None;
    }
    let path = stylecard_path(data_dir, book_id, card_id);
    if !path.exists() {
        return None;
    }
    fs::read_to_string(path).ok().and_then(|raw| serde_json::from_str(&raw).ok())
}

/// 读取书籍下全部风格卡（按创建时间倒序；损坏的单个文件跳过不报错）
pub fn list_stylecards_core(data_dir: &Path, book_id: &str) -> Result<Vec<crate::types::StyleCard>, String> {
    valid_book_id(book_id)?;
    let dir = stylecards_dir(data_dir, book_id);
    let mut cards = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(card) = serde_json::from_str::<crate::types::StyleCard>(&raw) {
                    cards.push(card);
                }
            }
        }
    }
    cards.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(cards)
}

/// 保存风格卡：id 为空则由 Rust 生成 `sc_` 前缀 id；id 已存在则覆盖更新。
/// 遵守 v2.3 约定：磁盘写入瞬间持 WRITE_LOCK。
/// v4.5：书内旧卡写入仅用于迁移兼容与单测（新卡一律进全局文风库）
#[allow(dead_code)]
pub fn save_stylecard_core(
    data_dir: &Path,
    book_id: &str,
    mut card: crate::types::StyleCard,
) -> Result<crate::types::StyleCard, String> {
    valid_book_id(book_id)?;
    if card.id.is_empty() {
        card.id = new_stylecard_id();
    } else if !is_valid_stylecard_id(&card.id) {
        return Err(format!("非法的风格卡标识：{}", card.id));
    }
    if card.name.trim().is_empty() {
        return Err("风格卡名称不能为空".into());
    }
    let json = serde_json::to_string_pretty(&card).map_err(|e| format!("序列化失败：{e}"))?;
    let _guard = write_lock();
    atomic_write(&stylecard_path(data_dir, book_id, &card.id), &json)?;
    Ok(card)
}

/// 删除风格卡；不存在时返回 Ok（幂等）
/// v4.5：书内旧卡删除仅用于迁移兼容与单测
#[allow(dead_code)]
pub fn delete_stylecard_core(data_dir: &Path, book_id: &str, card_id: &str) -> Result<(), String> {
    valid_book_id(book_id)?;
    if !is_valid_stylecard_id(card_id) {
        return Err(format!("非法的风格卡标识：{card_id}"));
    }
    let _guard = write_lock();
    let path = stylecard_path(data_dir, book_id, card_id);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除风格卡失败：{e}"))?;
    }
    Ok(())
}

/* ---------- v4.5 全局文风库（data/style-library/<id>.json） ---------- */

/// 全局文风库根目录：顶层 data/style-library/（独立于 books_dir，未开书也能管理/拆书）
pub fn style_library_dir(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("style-library");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn style_library_path(data_dir: &Path, card_id: &str) -> PathBuf {
    style_library_dir(data_dir).join(format!("{card_id}.json"))
}

/// 按 id 读取全局文风库中的风格卡（不存在 / 解析失败返回 None）
pub fn load_style_library_core(data_dir: &Path, card_id: &str) -> Option<crate::types::StyleCard> {
    if !is_valid_stylecard_id(card_id) {
        return None;
    }
    let path = style_library_path(data_dir, card_id);
    if !path.exists() {
        return None;
    }
    fs::read_to_string(path).ok().and_then(|raw| serde_json::from_str(&raw).ok())
}

/// 读取全局文风库全部风格卡（按创建时间倒序；损坏的单个文件跳过不报错）
pub fn list_style_library_core(data_dir: &Path) -> Result<Vec<crate::types::StyleCard>, String> {
    let dir = style_library_dir(data_dir);
    let mut cards = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(mut card) = serde_json::from_str::<crate::types::StyleCard>(&raw) {
                    // v4.5：旧卡无 updatedAt → 用 createdAt 兜底（只读归一，不改盘）
                    if card.updated_at.trim().is_empty() && !card.created_at.trim().is_empty() {
                        card.updated_at = card.created_at.clone();
                    }
                    cards.push(card);
                }
            }
        }
    }
    cards.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(cards)
}

/// 保存风格卡到全局文风库：id 为空则由 Rust 生成 `sc_` 前缀 id；id 已存在则覆盖更新。
/// 每次保存刷新 `updatedAt`（供 WebDAV 同步判定变更）。
pub fn save_style_library_core(
    data_dir: &Path,
    mut card: crate::types::StyleCard,
) -> Result<crate::types::StyleCard, String> {
    if card.id.is_empty() {
        card.id = new_stylecard_id();
    } else if !is_valid_stylecard_id(&card.id) {
        return Err(format!("非法的风格卡标识：{}", card.id));
    }
    if card.name.trim().is_empty() {
        return Err("风格卡名称不能为空".into());
    }
    card.updated_at = Utc::now().to_rfc3339();
    write_style_library_card(data_dir, &card)?;
    Ok(card)
}

/// v4.5：按原样写入全局文风库（同步导入/迁移用，不刷新 `updatedAt`）
pub fn write_style_library_card(
    data_dir: &Path,
    card: &crate::types::StyleCard,
) -> Result<(), String> {
    if !is_valid_stylecard_id(&card.id) {
        return Err(format!("非法的风格卡标识：{}", card.id));
    }
    if card.name.trim().is_empty() {
        return Err("风格卡名称不能为空".into());
    }
    let json = serde_json::to_string_pretty(card).map_err(|e| format!("序列化失败：{e}"))?;
    let _guard = write_lock();
    atomic_write(&style_library_path(data_dir, &card.id), &json)
}

/// 从全局文风库删除风格卡；不存在时返回 Ok（幂等）。
/// v4.5：同时清理书内同 id 旧副本，避免删除后 `load_stylecard_any` 回退读取把卡“复活”。
pub fn delete_style_library_core(data_dir: &Path, card_id: &str) -> Result<(), String> {
    if !is_valid_stylecard_id(card_id) {
        return Err(format!("非法的风格卡标识：{card_id}"));
    }
    let _guard = write_lock();
    let path = style_library_path(data_dir, card_id);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除风格卡失败：{e}"))?;
    }
    if let Ok(entries) = fs::read_dir(books_dir(data_dir)) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !entry.path().is_dir() || is_skippable_book_dir(&name) {
                continue;
            }
            let copy = entry.path().join("stylecards").join(format!("{card_id}.json"));
            if copy.exists() {
                let _ = fs::remove_file(copy);
            }
        }
    }
    Ok(())
}

/// v4.5：统一读取风格卡——先全局文风库，后书内旧目录（兼容未迁移的旧书/归档带入的卡）
pub fn load_stylecard_any(data_dir: &Path, book_id: &str, card_id: &str) -> Option<crate::types::StyleCard> {
    load_style_library_core(data_dir, card_id).or_else(|| {
        if valid_book_id(book_id).is_ok() {
            load_stylecard_core(data_dir, book_id, card_id)
        } else {
            None
        }
    })
}

/// v4.5：把书内旧风格卡汇入全局文风库（幂等：同 id 已存在则跳过；源文件保留作后备）。
/// 返回本次新复制的数量。
pub fn migrate_stylecards_to_library(data_dir: &Path) -> usize {
    let root = books_dir(data_dir);
    let entries = match fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(_) => return 0,
    };
    let mut copied = 0usize;
    let _guard = write_lock();
    for entry in entries.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        if !entry.path().is_dir() || is_skippable_book_dir(&name) {
            continue;
        }
        let sc_dir = entry.path().join("stylecards");
        let Ok(files) = fs::read_dir(&sc_dir) else { continue };
        for f in files.filter_map(|e| e.ok()) {
            let p = f.path();
            if p.extension().map(|x| x != "json").unwrap_or(true) {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else { continue };
            let Ok(mut card) = serde_json::from_str::<crate::types::StyleCard>(&raw) else { continue };
            if !is_valid_stylecard_id(&card.id) {
                continue;
            }
            let dst = style_library_path(data_dir, &card.id);
            if dst.exists() {
                continue;
            }
            // v4.5：旧卡补 updatedAt（取 createdAt），保证首次同步能正确入库
            if card.updated_at.trim().is_empty() {
                card.updated_at = if card.created_at.trim().is_empty() {
                    Utc::now().to_rfc3339()
                } else {
                    card.created_at.clone()
                };
            }
            let Ok(json) = serde_json::to_string_pretty(&card) else { continue };
            if atomic_write(&dst, &json).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}

#[tauri::command]
pub fn style_library_list(state: State<'_, AppState>) -> Result<Vec<crate::types::StyleCard>, String> {
    let dir = state.data_dir();
    // 每次打开文风库顺带汇入书内旧卡（幂等），升级后无需重启即可看到历史风格卡
    migrate_stylecards_to_library(&dir);
    list_style_library_core(&dir)
}

#[tauri::command]
pub fn style_library_save(
    state: State<'_, AppState>,
    card: crate::types::StyleCard,
) -> Result<crate::types::StyleCard, String> {
    save_style_library_core(&state.data_dir(), card)
}

#[tauri::command]
pub fn style_library_delete(state: State<'_, AppState>, card_id: String) -> Result<(), String> {
    delete_style_library_core(&state.data_dir(), &card_id)
}

/* ---------- v2.5 改稿计划（revisions/<planId>.json） ---------- */

/// 改稿计划 id 校验：必须是 Rust 生成的 `rev_` 前缀 id（防路径穿越 / 伪装扩展名）
pub fn is_valid_revision_id(id: &str) -> bool {
    id.len() > 4
        && id.starts_with("rev_")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && !id.contains('.')
}

fn revisions_dir(data_dir: &Path, book_id: &str) -> PathBuf {
    let dir = books_dir(data_dir).join(book_id).join("revisions");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn revision_path(data_dir: &Path, book_id: &str, plan_id: &str) -> PathBuf {
    revisions_dir(data_dir, book_id).join(format!("{plan_id}.json"))
}

/// 生成新改稿计划 id：`rev_` 前缀 + 毫秒时间戳（Rust 侧生成，杜绝前端注入路径）
fn new_revision_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    format!("rev_{ms}{}", Uuid::new_v4().simple())
}

/// 按 id 读取单份改稿计划（不存在 / 解析失败返回 None）
pub fn load_revision_core(data_dir: &Path, book_id: &str, plan_id: &str) -> Option<crate::types::RevisionPlan> {
    if valid_book_id(book_id).is_err() || !is_valid_revision_id(plan_id) {
        return None;
    }
    let path = revision_path(data_dir, book_id, plan_id);
    if !path.exists() {
        return None;
    }
    let mut plan: crate::types::RevisionPlan = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())?;
    // v4.2：条目按 chapter_id 重算全书序号（章节已删 → 0，执行侧跳过）
    if let Ok(story) = load_story_from(data_dir, book_id) {
        sync_revision_plan(&story, &mut plan);
    }
    Some(plan)
}

/// v4.2：改稿条目的 chapter_id 是权威值，chapter_idx 只是派生缓存
fn sync_revision_plan(story: &Story, plan: &mut crate::types::RevisionPlan) {
    let ordered: Vec<&str> = story
        .volumes
        .iter()
        .flat_map(|v| v.chapters.iter().map(|c| c.id.as_str()))
        .collect();
    for item in plan.items.iter_mut() {
        item.chapter_idx = ordered
            .iter()
            .position(|id| *id == item.chapter_id)
            .map(|p| p as u32 + 1)
            .unwrap_or(0);
    }
}

/// 列出书籍下全部改稿计划（按创建时间倒序；损坏的单个文件跳过不报错）
pub fn list_revisions_core(data_dir: &Path, book_id: &str) -> Result<Vec<crate::types::RevisionPlan>, String> {
    valid_book_id(book_id)?;
    let dir = revisions_dir(data_dir, book_id);
    let story = load_story_from(data_dir, book_id).ok();
    let mut plans = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(entry.path()) {
                if let Ok(mut plan) = serde_json::from_str::<crate::types::RevisionPlan>(&raw) {
                    if let Some(story) = &story {
                        sync_revision_plan(story, &mut plan);
                    }
                    plans.push(plan);
                }
            }
        }
    }
    plans.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(plans)
}

/// 保存改稿计划：id 为空则由 Rust 生成 `rev_` 前缀 id；id 已存在则覆盖更新。
/// 遵守 v2.3 约定：磁盘写入瞬间持 WRITE_LOCK。
pub fn save_revision_core(
    data_dir: &Path,
    book_id: &str,
    mut plan: crate::types::RevisionPlan,
) -> Result<crate::types::RevisionPlan, String> {
    valid_book_id(book_id)?;
    if plan.id.is_empty() {
        plan.id = new_revision_id();
    } else if !is_valid_revision_id(&plan.id) {
        return Err(format!("非法的改稿计划标识：{}", plan.id));
    }
    if plan.instruction.trim().is_empty() {
        return Err("改稿指令不能为空".into());
    }
    let json = serde_json::to_string_pretty(&plan).map_err(|e| format!("序列化失败：{e}"))?;
    let _guard = write_lock();
    atomic_write(&revision_path(data_dir, book_id, &plan.id), &json)?;
    Ok(plan)
}

/// 删除改稿计划；不存在时返回 Ok（幂等）
pub fn delete_revision_core(data_dir: &Path, book_id: &str, plan_id: &str) -> Result<(), String> {
    valid_book_id(book_id)?;
    if !is_valid_revision_id(plan_id) {
        return Err(format!("非法的改稿计划标识：{plan_id}"));
    }
    let _guard = write_lock();
    let path = revision_path(data_dir, book_id, plan_id);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除改稿计划失败：{e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn list_revisions(state: State<'_, AppState>, book_id: String) -> Result<Vec<crate::types::RevisionPlan>, String> {
    list_revisions_core(&state.data_dir(), &book_id)
}

#[tauri::command]
pub fn load_revision(
    state: State<'_, AppState>,
    book_id: String,
    plan_id: String,
) -> Result<Option<crate::types::RevisionPlan>, String> {
    Ok(load_revision_core(&state.data_dir(), &book_id, &plan_id))
}

#[tauri::command]
pub fn save_revision(
    state: State<'_, AppState>,
    book_id: String,
    plan: crate::types::RevisionPlan,
) -> Result<crate::types::RevisionPlan, String> {
    save_revision_core(&state.data_dir(), &book_id, plan)
}

#[tauri::command]
pub fn delete_revision(state: State<'_, AppState>, book_id: String, plan_id: String) -> Result<(), String> {
    delete_revision_core(&state.data_dir(), &book_id, &plan_id)
}

#[tauri::command]
pub fn backup_chapter(state: State<'_, AppState>, book_id: String, chapter_id: String) -> Result<(), String> {
    let dir = state.data_dir();
    let file = chapter_file(&dir, &book_id, &chapter_id);
    let content = if file.exists() {
        fs::read_to_string(&file).unwrap_or_default()
    } else {
        String::new()
    };
    backup_chapter_file(&dir, &book_id, &chapter_id, &content, true);
    Ok(())
}

/// 用新钩子替换正文中的旧钩子段：
/// 优先匹配正文末尾的旧钩子；旧钩子出现在中间（如用户在其后续写过）则替换最后一处；
/// 正文无旧钩子则追加。new_hook 为空则原样返回（拒绝空钩子写入）。
pub fn replace_hook_text(content: &str, old_hook: Option<&str>, new_hook: &str) -> String {
    let new_hook = new_hook.trim();
    if new_hook.is_empty() {
        return content.to_string();
    }
    let trimmed = content.trim_end();
    let old = old_hook.map(str::trim).filter(|s| !s.is_empty());
    match old {
        Some(o) if trimmed.ends_with(o) => {
            let head = trimmed[..trimmed.len() - o.len()].trim_end();
            if head.is_empty() {
                new_hook.to_string()
            } else {
                format!("{head}\n\n{new_hook}")
            }
        }
        Some(o) if content.contains(o) => match content.rfind(o) {
            Some(pos) => format!("{}{new_hook}{}", &content[..pos], &content[pos + o.len()..]),
            None => format!("{trimmed}\n\n{new_hook}"),
        },
        _ => {
            if trimmed.is_empty() {
                new_hook.to_string()
            } else {
                format!("{trimmed}\n\n{new_hook}")
            }
        }
    }
}

/// set_chapter_hook 的核心逻辑（与 State 解耦，便于单元测试，模式同 export_book_core）
pub fn set_chapter_hook_core(data_dir: &Path, book_id: &str, chapter_idx: usize, hook: &str) -> Result<String, String> {
    let _g = write_lock(); // R3：备份→写正文→改 story.json 序列持锁
    let dir = data_dir;
    let mut story = load_story_from(dir, book_id)?;
    let chapters: Vec<ChapterMeta> =
        story.volumes.iter().flat_map(|v| v.chapters.iter()).cloned().collect();
    if chapter_idx == 0 || chapter_idx > chapters.len() {
        return Err(format!("章节序号超出范围：{chapter_idx}（全书共 {} 章）", chapters.len()));
    }
    let meta = &chapters[chapter_idx - 1];
    let chapter_id = meta.id.clone();
    let old_hook = meta.hook.clone();
    if hook.trim().is_empty() {
        return Err("钩子内容为空".into());
    }
    let file = chapter_file(dir, book_id, &chapter_id);
    let content = fs::read_to_string(&file).unwrap_or_default();
    let new_content = replace_hook_text(&content, old_hook.as_deref(), hook);
    backup_chapter_file(dir, book_id, &chapter_id, &content, false);
    atomic_write(&file, &new_content)?;
    if let Some(c) = story
        .volumes
        .iter_mut()
        .flat_map(|v| v.chapters.iter_mut())
        .find(|c| c.id == chapter_id)
    {
        c.hook = Some(hook.trim().to_string());
        c.updated_at = now_iso();
    }
    save_story_to(dir, &mut story)?;
    Ok(new_content)
}

/// 钩子挑选卡：把用户选中的钩子写进章元数据 hook 字段，并替换正文末尾的钩子段。
/// chapter_idx 为全书序号（从 1 起）。返回替换后的完整正文（前端同步编辑器用）。
#[tauri::command]
pub fn set_chapter_hook(
    state: State<'_, AppState>,
    book_id: String,
    chapter_idx: usize,
    hook: String,
) -> Result<String, String> {
    set_chapter_hook_core(&state.data_dir(), &book_id, chapter_idx, &hook)
}

#[tauri::command]
pub fn export_book(state: State<'_, AppState>, book_id: String, path: String, format: String) -> Result<ExportResult, String> {
    export_book_core(&state.data_dir(), &book_id, &path, &format)
}

/// v4.3：范围 / 平台模板导出（txt / md）
#[tauri::command]
pub fn export_book_advanced(
    state: State<'_, AppState>,
    book_id: String,
    path: String,
    format: String,
    options: Option<ExportOptions>,
) -> Result<ExportResult, String> {
    export_book_with(&state.data_dir(), &book_id, &path, &format, &options.unwrap_or_default())
}

/// 按范围参数筛出要导出的章节：返回 (卷下标, 章下标, 全书序号 1-based)
fn select_export_chapters(story: &Story, opts: &ExportOptions) -> Vec<(usize, usize, u32)> {
    let from = opts.chapter_from.unwrap_or(0);
    let to = opts.chapter_to.unwrap_or(u32::MAX);
    let volume_filter = opts.volume_id.as_deref().filter(|v| !v.is_empty());
    let mut out = Vec::new();
    let mut order = 0u32;
    for (vi, v) in story.volumes.iter().enumerate() {
        if let Some(vol) = volume_filter {
            if v.id != vol {
                order += v.chapters.len() as u32;
                continue;
            }
        }
        for (ci, _) in v.chapters.iter().enumerate() {
            order += 1;
            if order >= from && order <= to {
                out.push((vi, ci, order));
            }
        }
    }
    out
}

fn platform_key(opts: &ExportOptions) -> &'static str {
    match opts.platform.as_deref() {
        Some("qidian") => "qidian",
        Some("fanqie") => "fanqie",
        Some("jj") => "jj",
        _ => "plain",
    }
}

/// 平台化正文排版：去掉空行；起点/晋江段首缩进两格，番茄段落空一行
fn format_body_for_platform(content: &str, platform: &str) -> String {
    let indent = matches!(platform, "qidian" | "jj");
    let blank_between = platform == "fanqie";
    let paragraphs: Vec<String> = content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let first = l.chars().next();
            let already_indented = matches!(first, Some(' ' | '\u{3000}' | '\t'));
            if indent && !already_indented {
                format!("\u{3000}\u{3000}{}", l.trim_start())
            } else {
                l.trim_end().to_string()
            }
        })
        .collect();
    paragraphs.join(if blank_between { "\n\n" } else { "\n" })
}

/// 导出核心逻辑（与 State 解耦，便于单元测试）
pub fn export_book_core(data_dir: &Path, book_id: &str, path: &str, format: &str) -> Result<ExportResult, String> {
    export_book_with(data_dir, book_id, path, format, &ExportOptions::default())
}

/// v4.3：带范围 / 平台模板的导出（txt / md）
pub fn export_book_with(
    data_dir: &Path,
    book_id: &str,
    path: &str,
    format: &str,
    opts: &ExportOptions,
) -> Result<ExportResult, String> {
    let dir = data_dir;
    // v2.9.5：format 白名单——此前任意值都当 txt，"epub" 传错入口会静默产出 txt 内容的假 epub
    let fmt = match format {
        "txt" => "txt",
        "md" => "md",
        other => return Err(format!("不支持的导出格式：{other}")),
    };
    let story = load_story_from(dir, book_id)?;
    let selected = select_export_chapters(&story, opts);
    if selected.is_empty() {
        return Err("所选范围内没有可导出的章节".into());
    }
    // Markdown 保持原有结构，平台模板只作用于 TXT
    let platform = if fmt == "md" { "plain" } else { platform_key(opts) };
    let mut parts: Vec<String> = Vec::new();
    if platform == "plain" {
        parts.push(if fmt == "md" { format!("# {}", story.title) } else { format!("{}\n", story.title) });
    }
    // v2.9.5：章节读失败不再导出空串——收集缺失/不可读章节一并报错，用户能看见是哪几章出问题
    let mut unreadable: Vec<String> = Vec::new();
    let mut last_vol: Option<usize> = None;
    for (vi, ci, order) in selected {
        let v = &story.volumes[vi];
        let c = &v.chapters[ci];
        if last_vol != Some(vi) {
            last_vol = Some(vi);
            if platform == "plain" {
                parts.push(if fmt == "md" { format!("\n## {}\n", v.title) } else { format!("\n\n【{}】\n", v.title) });
            }
        }
        let content = match fs::read_to_string(chapter_file(dir, book_id, &c.id)) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                unreadable.push(format!("第{order}章 {}（{e}）", c.title));
                String::new()
            }
        };
        parts.push(match (fmt, platform) {
            ("md", _) => format!("\n### 第{order}章 {}\n\n{content}\n", c.title),
            (_, "plain") => format!("\n第{order}章 {}\n\n{content}\n", c.title),
            _ => format!("第{order}章 {}\n{}\n\n", c.title, format_body_for_platform(&content, platform)),
        });
    }
    if !unreadable.is_empty() {
        return Err(format!("有 {} 章正文读取失败，未导出：{}", unreadable.len(), unreadable.join("；")));
    }
    let out = parts.join("\n");
    atomic_write(Path::new(path), &out).map_err(|e| format!("导出失败：{e}"))?;
    Ok(ExportResult { ok: true, path: Some(path.to_string()), error: None })
}

/// v3.2：导出创作地图（故事圣经 + 全书/本卷/章纲），纯 Markdown，不含正文
pub fn export_outline_core(data_dir: &Path, book_id: &str, path: &str) -> Result<ExportResult, String> {
    let story = load_story_from(data_dir, book_id)?;
    let mut lines: Vec<String> = vec![format!("# 《{}》创作地图\n", story.title)];

    lines.push("## 故事圣经\n".into());
    let b = &story.bible;
    let fields = [
        ("一句话卖点", &b.logline),
        ("主题内核", &b.theme),
        ("基调与文风", &b.tone),
        ("主角弧线", &b.protagonist_arc),
        ("世界规则", &b.world_rules),
        ("核心冲突", &b.main_conflict),
        ("禁忌红线", &b.taboo),
        ("备注", &b.notes),
    ];
    let mut any = false;
    for (label, val) in fields {
        if !val.trim().is_empty() {
            lines.push(format!("- **{label}**：{}", val.trim()));
            any = true;
        }
    }
    if !any {
        lines.push("- （未填写）".into());
    }
    lines.push(String::new());

    lines.push("## 全书大纲\n".into());
    lines.push(if story.book_outline.trim().is_empty() {
        "（未填写）".into()
    } else {
        story.book_outline.trim().to_string()
    });
    lines.push(String::new());

    lines.push("## 分卷大纲\n".into());
    if story.volumes.is_empty() {
        lines.push("（暂无分卷）".into());
    }
    let mut chapter_no = 0usize;
    for (vi, v) in story.volumes.iter().enumerate() {
        lines.push(format!("### 第 {} 卷 {}", vi + 1, v.title));
        lines.push(String::new());
        lines.push("**本卷大纲**".into());
        lines.push(if v.outline.trim().is_empty() {
            "（未填写）".into()
        } else {
            v.outline.trim().to_string()
        });
        lines.push(String::new());
        lines.push("**章纲**".into());
        for ch in v.chapters.iter() {
            chapter_no += 1;
            let summary = story
                .outline
                .iter()
                .find(|o| o.chapter_id.as_deref() == Some(ch.id.as_str()))
                .map(|o| o.summary.trim())
                .unwrap_or("");
            if summary.is_empty() {
                lines.push(format!("{}. {}", chapter_no, ch.title));
            } else {
                lines.push(format!("{}. **{}** — {}", chapter_no, ch.title, summary));
            }
        }
        lines.push(String::new());
    }

    let out = lines.join("\n");
    atomic_write(Path::new(path), &out).map_err(|e| format!("导出失败：{e}"))?;
    Ok(ExportResult { ok: true, path: Some(path.to_string()), error: None })
}

#[tauri::command]
pub fn export_outline(state: State<'_, AppState>, book_id: String, path: String) -> Result<ExportResult, String> {
    export_outline_core(&state.data_dir(), &book_id, &path)
}

/* ---------- v2.3：EPUB 导出 ---------- */

/// HTML 转义（正文文本 → XHTML 安全文本）
pub fn escape_html(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            _ => c.to_string(),
        })
        .collect()
}

/// 章节正文 → XHTML 片段（按行分段：<p> 段落；空行分段）
pub fn chapter_xhtml(title: &str, content: &str) -> String {
    let paragraphs: Vec<String> = content
        .split('\n')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>", escape_html(p)))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<!DOCTYPE html>\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
<head><title>{}</title></head>\n\
<body>\n<h2>{}</h2>\n{}\n</body>\n</html>\n",
        escape_html(title),
        escape_html(title),
        paragraphs.join("\n")
    )
}

/// EPUB 导出核心（与 State 解耦，便于单元测试）
pub fn export_epub_core(data_dir: &Path, book_id: &str, path: &str) -> Result<ExportResult, String> {
    export_epub_with(data_dir, book_id, path, &ExportOptions::default())
}

/// v4.3：带范围参数的 EPUB 导出；多卷时每卷先插一页卷名页
pub fn export_epub_with(
    data_dir: &Path,
    book_id: &str,
    path: &str,
    opts: &ExportOptions,
) -> Result<ExportResult, String> {
    let story = load_story_from(data_dir, book_id)?;
    let selected = select_export_chapters(&story, opts);
    if selected.is_empty() {
        return Err("所选范围内没有可导出的章节".into());
    }
    let mut builder = epub_builder::EpubBuilder::new(
        epub_builder::ZipLibrary::new().map_err(|e| format!("EPUB 打包器初始化失败：{e}"))?,
    )
    .map_err(|e| format!("EPUB 打包器初始化失败：{e}"))?;
    builder
        .epub_version(epub_builder::EpubVersion::V33)
        .metadata("title", &story.title)
        .map_err(|e| format!("EPUB 元数据写入失败：{e}"))?
        .metadata("author", "小说工坊")
        .map_err(|e| format!("EPUB 元数据写入失败：{e}"))?
        .metadata("generator", "novel-workshop v2.3")
        .map_err(|e| format!("EPUB 元数据写入失败：{e}"))?;
    // 阅读器基础样式
    builder
        .stylesheet(
            "body{font-family:serif;line-height:1.7}h2{margin:1.2em 0 .6em}p{text-indent:2em;margin:.4em 0}".as_bytes(),
        )
        .map_err(|e| format!("EPUB 样式写入失败：{e}"))?;

    // v2.6：嵌入封面（EPUB cover-image 标准；无封面不报错，跳过）
    let cover = cover_file(data_dir, book_id);
    if cover.exists() {
        let cover_fh = fs::File::open(&cover).map_err(|e| format!("EPUB 封面打开失败：{e}"))?;
        builder
            .add_cover_image("cover-image", cover_fh, "image/png")
            .map_err(|e| format!("EPUB 封面嵌入失败：{e}"))?;
    }

    // 只有导出内容跨多卷时才插卷名页
    let multi_volume = {
        let mut vols: Vec<usize> = selected.iter().map(|(vi, _, _)| *vi).collect();
        vols.sort_unstable();
        vols.dedup();
        vols.len() > 1
    };
    let mut unreadable: Vec<String> = Vec::new();
    let mut last_vol: Option<usize> = None;
    for (vi, ci, order) in selected {
        let v = &story.volumes[vi];
        let c = &v.chapters[ci];
        if last_vol != Some(vi) {
            last_vol = Some(vi);
            if multi_volume {
                let vol_xhtml = chapter_xhtml(&v.title, "");
                builder
                    .add_content(
                        epub_builder::EpubContent::new(format!("vol_{vi}.xhtml"), vol_xhtml.as_bytes())
                            .title(v.title.clone()),
                    )
                    .map_err(|e| format!("EPUB 卷页写入失败：{e}"))?;
            }
        }
        let content = match fs::read_to_string(chapter_file(data_dir, book_id, &c.id)) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                unreadable.push(format!("第{order}章 {}（{e}）", c.title));
                String::new()
            }
        };
        let xhtml = chapter_xhtml(&format!("第{order}章 {}", c.title), &content);
        builder
            .add_content(
                epub_builder::EpubContent::new(format!("chap_{order}.xhtml"), xhtml.as_bytes())
                    .title(format!("第{order}章 {}", c.title)),
            )
            .map_err(|e| format!("EPUB 章节写入失败：{e}"))?;
    }
    if !unreadable.is_empty() {
        return Err(format!("有 {} 章正文读取失败，未导出：{}", unreadable.len(), unreadable.join("；")));
    }

    // v2.9.5：先写同目录临时文件，成功后原子 rename——此前 File::create 后生成失败会留下损坏的 .epub
    let final_path = Path::new(path);
    let tmp_path = final_path.with_extension(format!("epub.tmp-{}", Uuid::new_v4().simple()));
    let write_result = (|| -> Result<(), String> {
        let mut out = fs::File::create(&tmp_path).map_err(|e| format!("创建导出文件失败：{e}"))?;
        builder.generate(&mut out).map_err(|e| format!("EPUB 生成失败：{e}"))?;
        out.sync_all().map_err(|e| format!("EPUB 落盘失败：{e}"))?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("EPUB 落位失败：{e}"));
    }
    Ok(ExportResult { ok: true, path: Some(path.to_string()), error: None })
}

#[tauri::command]
pub fn export_epub(state: State<'_, AppState>, book_id: String, path: String) -> Result<ExportResult, String> {
    export_epub_core(&state.data_dir(), &book_id, &path)
}

/// v4.3：范围导出 EPUB
#[tauri::command]
pub fn export_epub_advanced(
    state: State<'_, AppState>,
    book_id: String,
    path: String,
    options: Option<ExportOptions>,
) -> Result<ExportResult, String> {
    export_epub_with(&state.data_dir(), &book_id, &path, &options.unwrap_or_default())
}

#[tauri::command]
pub fn get_data_dir(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.data_dir().to_string_lossy().to_string())
}

/* ---------- v4.1.1：可更改的数据目录 ---------- */

/// 自定义数据目录指针文件名（存放在系统 AppData，不随数据目录移动）
const DATA_DIR_POINTER: &str = "data-dir.txt";

/// 指针文件路径：始终位于系统 AppData，切换数据目录后仍能找回用户选择
pub(crate) fn data_dir_pointer(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(DATA_DIR_POINTER)
}

/// 读取用户自定义的数据目录（release 启动时优先使用；debug 不读指针，仅测试使用）
#[cfg_attr(debug_assertions, allow(dead_code))]
pub(crate) fn read_data_dir_pointer(app_data_dir: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(data_dir_pointer(app_data_dir)).ok()?;
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    Some(PathBuf::from(text))
}

/// 递归复制数据目录（跳过 debug 下的 WebView2 缓存 appdata/，避免把浏览器缓存搬走）
fn copy_data_dir(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in fs::read_dir(src).map_err(|e| format!("读取旧数据目录失败：{e}"))? {
        let entry = entry.map_err(|e| format!("读取旧数据目录条目失败：{e}"))?;
        let name = entry.file_name();
        if name.to_string_lossy() == "appdata" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            fs::create_dir_all(&to).map_err(|e| format!("创建子目录失败：{e}"))?;
            copy_data_dir(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("复制文件失败 {from:?} → {to:?}：{e}"))?;
        }
    }
    Ok(())
}

/// 切换数据目录：校验目标为空目录 → 复制现有数据 → 持久化指针 → 切换内存状态。
/// 旧目录保留作为备份；前端负责在切换前关闭当前书籍并刷新书架/配置。
#[tauri::command]
pub fn set_data_dir(state: State<'_, AppState>, app: AppHandle, path: String) -> Result<(), String> {
    let text = path.trim();
    if text.is_empty() {
        return Err("数据目录不能为空".into());
    }
    let target = PathBuf::from(text);
    let current = state.data_dir();
    if target == current {
        return Ok(());
    }
    fs::create_dir_all(&target).map_err(|e| format!("目录创建失败：{e}"))?;
    let src_abs = fs::canonicalize(&current).map_err(|e| format!("解析当前数据目录失败：{e}"))?;
    let dst_abs = fs::canonicalize(&target).map_err(|e| format!("解析目标目录失败：{e}"))?;
    if dst_abs.starts_with(&src_abs) {
        return Err("新目录不能位于当前数据目录内部".into());
    }
    let empty = fs::read_dir(&dst_abs)
        .map_err(|e| format!("读取目标目录失败：{e}"))?
        .next()
        .is_none();
    if !empty {
        return Err("目标目录必须为空，请新建一个空文件夹".into());
    }
    // 先复制再切换：任何一步失败都保持原目录继续可用
    copy_data_dir(&current, &dst_abs)?;
    // release 才持久化指针（debug 固定使用项目 data/，避免把开发库指到正式目录）
    if !cfg!(debug_assertions) {
        let app_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("解析 AppData 目录失败：{e}"))?;
        fs::create_dir_all(&app_dir).map_err(|e| format!("创建 AppData 目录失败：{e}"))?;
        fs::write(data_dir_pointer(&app_dir), dst_abs.to_string_lossy().as_bytes())
            .map_err(|e| format!("保存数据目录设置失败：{e}"))?;
    }
    *state.data_dir.lock().unwrap() = dst_abs;
    Ok(())
}

/* ---------- v2.2：章节历史版本（备份列表 / 预览 / 恢复） ---------- */

fn backups_dir_for(data_dir: &Path, book_id: &str) -> PathBuf {
    books_dir(data_dir).join(book_id).join("backups")
}

/// 备份文件名模式校验：只允许 `{chapter_id}.{stamp}.md`（stamp 为 ASCII 字母数字/-/+），
/// 拒绝路径分隔符与 ".."，防路径穿越
pub fn is_valid_backup_name(chapter_id: &str, file_name: &str) -> bool {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return false;
    }
    let prefix = format!("{chapter_id}.");
    let Some(stamp) = file_name.strip_prefix(&prefix).and_then(|s| s.strip_suffix(".md")) else {
        return false;
    };
    if stamp.len() < 19 || stamp.len() > 64 {
        return false;
    }
    // v2.9.3：先判 ASCII 再切片——否则非 ASCII 文件名会在 `stamp[..19]` 处
    // 触发「byte index is not a char boundary」panic（panic 会穿过 IPC 处理线程）
    if !stamp.is_ascii() {
        return false;
    }
    // ISO 时间戳形如 2026-12-05T10-30-00-…：前 19 字符必须含 'T'（日期+时间头）
    if !stamp[..19].contains('T') {
        return false;
    }
    stamp.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '+')
}

/// 备份时间戳显示化：把时间段的 '-' 还原为 ':'（2026-12-05T10-30-00 → 2026-12-05T10:30:00）
pub fn backup_stamp_display(stamp: &str) -> String {
    // v2.9.3：char 边界安全切片（非 ASCII 输入不再 panic）
    let head_len = stamp.char_indices().nth(19).map(|(i, _)| i).unwrap_or(stamp.len());
    let head = &stamp[..head_len];
    let Some((date, time)) = head.split_once('T') else {
        return head.to_string();
    };
    let mut parts = time.splitn(3, '-');
    format!(
        "{}T{}:{}:{}",
        date,
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or("")
    )
}

/// 全书序号（从 1 起）→ 章节 id
fn chapter_id_at(story: &Story, chapter_idx: usize) -> Result<String, String> {
    let chapters: Vec<&ChapterMeta> = story.volumes.iter().flat_map(|v| v.chapters.iter()).collect();
    if chapter_idx == 0 || chapter_idx > chapters.len() {
        return Err(format!("章节序号超出范围：{chapter_idx}（全书共 {} 章）", chapters.len()));
    }
    Ok(chapters[chapter_idx - 1].id.clone())
}

/// 列出某章的全部备份（按时间倒序），附字数
pub fn list_chapter_backups_core(data_dir: &Path, book_id: &str, chapter_idx: usize) -> Result<Vec<ChapterBackupInfo>, String> {
    let story = load_story_from(data_dir, book_id)?;
    let chapter_id = chapter_id_at(&story, chapter_idx)?;
    let dir = backups_dir_for(data_dir, book_id);
    let prefix = format!("{chapter_id}.");
    let mut out: Vec<ChapterBackupInfo> = Vec::new();
    if let Ok(files) = fs::read_dir(&dir) {
        for e in files.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with(&prefix) || !is_valid_backup_name(&chapter_id, &name) {
                continue;
            }
            let content = fs::read_to_string(e.path()).unwrap_or_default();
            let stamp = name[prefix.len()..name.len() - 3].to_string();
            out.push(ChapterBackupInfo {
                file_name: name,
                timestamp: backup_stamp_display(&stamp),
                word_count: crate::types::count_words(&content),
            });
        }
    }
    // 文件名按时间戳排序即时间序；倒序 = 最新在前
    out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
    Ok(out)
}

/// 读取某份备份的正文（只读预览）
pub fn read_chapter_backup_core(data_dir: &Path, book_id: &str, chapter_idx: usize, file_name: &str) -> Result<String, String> {
    let story = load_story_from(data_dir, book_id)?;
    let chapter_id = chapter_id_at(&story, chapter_idx)?;
    if !is_valid_backup_name(&chapter_id, file_name) {
        return Err(format!("非法的备份文件名：{file_name}"));
    }
    fs::read_to_string(backups_dir_for(data_dir, book_id).join(file_name))
        .map_err(|e| format!("读取备份失败：{e}"))
}

/// 恢复某份备份：先把当前正文强制备份一份（防误恢复丢稿），再原子写回，
/// 同步刷新章元数据字数，返回恢复后的正文
pub fn restore_chapter_backup_core(data_dir: &Path, book_id: &str, chapter_idx: usize, file_name: &str) -> Result<String, String> {
    let _g = write_lock(); // R3：备份→恢复→改 story.json 序列持锁
    let mut story = load_story_from(data_dir, book_id)?;
    let chapter_id = chapter_id_at(&story, chapter_idx)?;
    if !is_valid_backup_name(&chapter_id, file_name) {
        return Err(format!("非法的备份文件名：{file_name}"));
    }
    let file = chapter_file(data_dir, book_id, &chapter_id);
    let current = fs::read_to_string(&file).unwrap_or_default();
    backup_chapter_file(data_dir, book_id, &chapter_id, &current, true);
    let content = fs::read_to_string(backups_dir_for(data_dir, book_id).join(file_name))
        .map_err(|e| format!("读取备份失败：{e}"))?;
    atomic_write(&file, &content)?;
    let word_count = crate::types::count_words(&content);
    for volume in story.volumes.iter_mut() {
        for chapter in volume.chapters.iter_mut() {
            if chapter.id == chapter_id {
                chapter.word_count = word_count;
                chapter.updated_at = now_iso();
            }
        }
    }
    save_story_to(data_dir, &mut story)?;
    Ok(content)
}

#[tauri::command]
pub fn list_chapter_backups(state: State<'_, AppState>, book_id: String, chapter_idx: usize) -> Result<Vec<ChapterBackupInfo>, String> {
    list_chapter_backups_core(&state.data_dir(), &book_id, chapter_idx)
}

#[tauri::command]
pub fn read_chapter_backup(state: State<'_, AppState>, book_id: String, chapter_idx: usize, file_name: String) -> Result<String, String> {
    read_chapter_backup_core(&state.data_dir(), &book_id, chapter_idx, &file_name)
}

#[tauri::command]
pub fn restore_chapter_backup(state: State<'_, AppState>, book_id: String, chapter_idx: usize, file_name: String) -> Result<String, String> {
    restore_chapter_backup_core(&state.data_dir(), &book_id, chapter_idx, &file_name)
}

/* ---------- 单元测试（不依赖 Tauri 运行时，全部使用临时目录） ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ChapterMeta, CharacterRelation, ForeshadowItem, Volume};
    /// 为每个测试创建独立临时目录，测试结束自动清理
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-tauri-test-{tag}-{}-{}",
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

    /* ----- v2.8：蓝图路径 / 暂存目录防御 ----- */

    #[test]
    fn test_is_skippable_book_dir() {
        assert!(is_skippable_book_dir(".tmp-bp-1a2b3c4d"), "灵感成书暂存目录应跳过");
        assert!(is_skippable_book_dir(".hidden"), "隐藏目录应跳过");
        assert!(is_skippable_book_dir("weird-tmp-bp-foo"), "任何含 tmp-bp- 的目录名都跳过");
        assert!(!is_skippable_book_dir("normal-uuid-book"), "正常书籍目录不跳过");
        assert!(!is_skippable_book_dir("pre-import-2026-x-book"), "快照目录在 backups/ 下，不走本规则");
    }

    #[test]
    fn test_blueprint_path_layout() {
        let tmp = TempDir::new("bp-path");
        let p = blueprint_path(tmp.path(), "book-a");
        assert_eq!(p, tmp.path().join("novels").join("book-a").join("blueprint.json"));
    }

    #[test]
    fn test_cleanup_tmp_files_removes_tmp_bp_dirs() {
        let tmp = TempDir::new("cleanup-bp");
        let novels = tmp.path().join("novels");
        let stale = novels.join(".tmp-bp-deadbeef");
        fs::create_dir_all(stale.join("chapters")).unwrap();
        fs::write(stale.join("story.json"), "{}").unwrap();
        let real = novels.join("real-book");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("story.json"), "{}").unwrap();
        // 顶层散落 tmp 文件同样清理（既有行为）
        fs::write(tmp.path().join("x.tmp-abc"), "junk").unwrap();
        cleanup_tmp_files(tmp.path());
        assert!(!stale.exists(), ".tmp-bp-* 残留目录应被清理");
        assert!(real.exists(), "正常书籍目录不受影响");
        assert!(!tmp.path().join("x.tmp-abc").exists(), "顶层 tmp 文件仍被清理");
    }

    fn sample_story(id: &str) -> Story {
        Story {
            id: id.into(),
            title: "测试之书".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            volumes: vec![Volume {
                id: "vol-1".into(),
                title: "第一卷".into(),
                chapters: vec![ChapterMeta {
                    id: "ch-1".into(),
                    title: "第一章".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /* ----- v2.7：快照名解析 / 清理 / 列表 / 删除 ----- */

    fn make_snapshot(dir: &Path, ts: &str, book_id: &str, files: &[(&str, &str)]) -> String {
        let name = format!("pre-import-{ts}-{book_id}");
        let p = dir.join("backups").join(&name);
        fs::create_dir_all(&p).unwrap();
        for (f, c) in files {
            let fp = p.join(f);
            fs::create_dir_all(fp.parent().unwrap()).unwrap();
            fs::write(fp, c).unwrap();
        }
        name
    }

    #[test]
    fn test_parse_snapshot_name_strict() {
        let uuid = "b1a2b3c4-d5e6-4f70-8a91-2b3c4d5e6f70";
        // 合法名（v2.6 pre_import_snapshot 实际生成的形态）
        let name = format!("pre-import-2026-12-05T10-30-00-123456789+00-00-{uuid}");
        let snap = parse_snapshot_name(&name).unwrap();
        assert_eq!(snap.book_id, uuid);
        assert_eq!(snap.ts, "2026-12-05T10-30-00-123456789+00-00");
        // 无纳秒/带 Z 的变体
        assert!(parse_snapshot_name("pre-import-2026-12-05T10-30-00+08-00-b1").is_some());
        // 用户手建目录 / 非法形态一律拒绝
        assert!(parse_snapshot_name("pre-import-我的快照").is_none(), "手建中文目录不删");
        assert!(parse_snapshot_name("manual-backup-b1").is_none(), "非 pre-import 前缀不删");
        assert!(parse_snapshot_name("pre-import-b1").is_none(), "缺时间戳段");
        assert!(parse_snapshot_name("pre-import-2026-12-05-b1").is_none(), "时间戳段缺 T");
        assert!(parse_snapshot_name("pre-import-2026-12-05T10-30-00-..%2Fevil").is_none(), "穿越拒绝");
        assert!(parse_snapshot_name("pre-import-").is_none());
    }

    #[test]
    fn test_parse_snapshot_ts_variants() {
        let t = parse_snapshot_ts("2026-12-05T10-30-00-123456789+00-00").unwrap();
        assert_eq!(t.format("%Y-%m-%d %H:%M:%S").to_string(), "2026-12-05 10:30:00");
        assert!(parse_snapshot_ts("2026-12-05T25-00-00").is_none(), "非法小时拒绝");
        assert!(parse_snapshot_ts("2026-13-05T10-00-00").is_none(), "非法月份拒绝");
        assert!(parse_snapshot_ts("not-a-dateT10-00-00").is_none());
    }

    #[test]
    fn test_cleanup_expired_snapshots_three_modes() {
        let tmp = TempDir::new("snap-clean");
        let dir = tmp.path();
        let old_ts = (Utc::now() - chrono::Duration::days(10))
            .format("%Y-%m-%dT%H-%M-%S-000000000+00-00")
            .to_string();
        let fresh_ts = (Utc::now() - chrono::Duration::days(1))
            .format("%Y-%m-%dT%H-%M-%S-000000000+00-00")
            .to_string();
        let old = make_snapshot(dir, &old_ts, "b-old", &[("story.json", "{}")]);
        let fresh = make_snapshot(dir, &fresh_ts, "b-fresh", &[("story.json", "{}")]);
        // 手建目录必须幸存
        let manual = dir.join("backups").join("我的手建目录");
        fs::create_dir_all(&manual).unwrap();
        fs::write(manual.join("keep.txt"), "keep").unwrap();

        // ① 永不清理
        assert_eq!(cleanup_expired_snapshots(dir, None), 0);
        assert!(dir.join("backups").join(&old).exists());
        // ② 7 天：10 天旧的删、1 天新的留、手建目录留
        assert_eq!(cleanup_expired_snapshots(dir, Some(7)), 1);
        assert!(!dir.join("backups").join(&old).exists());
        assert!(dir.join("backups").join(&fresh).exists());
        assert!(manual.exists(), "手建目录不被清理");
        // ③ 0 天视为非法配置不清理（防止误删当天快照）
        assert_eq!(cleanup_expired_snapshots(dir, Some(0)), 0);
    }

    #[test]
    fn test_list_and_delete_snapshots() {
        let tmp = TempDir::new("snap-list");
        let dir = tmp.path();
        let uuid = "a1b2c3d4-e5f6-4a70-8b91-2c3d4e5f6a70";
        let n1 = make_snapshot(dir, "2026-01-01T08-00-00-000000000+00-00", uuid, &[("a.txt", "aaaa")]);
        let n2 = make_snapshot(dir, "2026-06-01T09-00-00-000000000+00-00", uuid, &[("a.txt", "aa"), ("sub/b.txt", "bbbb")]);
        let list = list_snapshots(dir);
        assert_eq!(list.len(), 2, "只列可识别快照");
        assert_eq!(list[0].name, n2, "新→旧排序");
        assert_eq!(list[0].book_id, uuid);
        assert!(list[0].size_bytes >= 4);
        assert!(list[0].created_at.contains("2026-06-01"));
        // 删除：合法名可删、非法名拒绝
        delete_snapshot(dir, &n1).unwrap();
        assert!(!dir.join("backups").join(&n1).exists());
        assert!(delete_snapshot(dir, "我的手建目录").is_err(), "非法名拒绝删除");
        assert!(delete_snapshot(dir, "pre-import-2026-01-01T08-00-00-000000000+00-00-x").is_err(), "不存在的快照报错");
    }

    #[test]
    fn test_cleanup_tmp_files_removes_three_tmp_patterns() {
        // T4 回归锁②：三类 tmp 模式文件均被清理，普通文件幸存
        let tmp = TempDir::new("tmp-clean");
        let dir = tmp.path();
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("story.json.tmp-abc123"), "{}").unwrap();
        fs::write(dir.join("tmp-archive-xyz"), "x").unwrap();
        fs::write(dir.join("tmp-import-abc"), "x").unwrap();
        fs::write(dir.join("tmp-cover-001.png"), "x").unwrap();
        fs::write(dir.join("story.json"), "{}").unwrap();
        fs::write(dir.join("chapter.md"), "正文").unwrap();
        cleanup_tmp_files(dir);
        assert!(!dir.join("story.json.tmp-abc123").exists(), "*.tmp-* 清除");
        assert!(!dir.join("tmp-archive-xyz").exists(), "tmp-archive-* 清除");
        assert!(!dir.join("tmp-import-abc").exists(), "tmp-import-* 清除");
        assert!(!dir.join("tmp-cover-001.png").exists(), "tmp-cover-* 清除");
        assert!(dir.join("story.json").exists(), "正常文件幸存");
        assert!(dir.join("chapter.md").exists(), "正文幸存");
    }


    #[test]
    fn test_atomic_write_creates_and_reads_back() {
        let tmp = TempDir::new("atomic");
        let file = tmp.path().join("data.json");
        atomic_write(&file, "你好，世界 {\"ok\":1}").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "你好，世界 {\"ok\":1}");
    }

    #[test]
    fn test_atomic_write_overwrites_and_leaves_no_tmp() {
        let tmp = TempDir::new("atomic2");
        let file = tmp.path().join("data.txt");
        atomic_write(&file, "第一版").unwrap();
        atomic_write(&file, "第二版").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "第二版");
        // 改名后不应残留 tmp 文件
        let tmp_file = file.with_extension("tmp");
        assert!(!tmp_file.exists(), "原子写后不应残留 .tmp 文件");
    }

    /* ----- story.json 读写 + v1→v2 迁移补默认字段 ----- */

    #[test]
    fn test_load_story_v1_json_fills_v2_defaults() {
        let tmp = TempDir::new("migrate");
        let book = "book-v1";
        fs::create_dir_all(books_dir(tmp.path()).join(book)).unwrap();
        // 模拟 v1 story.json：只有 v1 字段，缺 pipeline/foreshadows/memory/hooks/tension/inspiration
        let v1 = r#"{
            "id": "book-v1",
            "title": "旧版小说",
            "createdAt": "2025-01-01T00:00:00Z",
            "updatedAt": "2025-06-01T00:00:00Z",
            "volumes": [{"id":"v1","title":"卷一","chapters":[{"id":"c1","title":"开端","wordCount":100,"updatedAt":"2025-06-01T00:00:00Z"}]}],
            "constitution": "剑不能圣",
            "cards": [], "seed": null, "outline": [], "knowledge": []
        }"#;
        fs::write(story_path(tmp.path(), book), v1).unwrap();
        let story = load_story_from(tmp.path(), book).unwrap();
        assert_eq!(story.title, "旧版小说");
        // v2 默认字段补齐
        assert!(story.pipeline.plan && story.pipeline.draft && story.pipeline.critique && story.pipeline.revise);
        assert_eq!(story.pipeline.max_revise_rounds, 2);
        assert!(story.foreshadows.is_empty());
        assert!(story.memory.vol_summaries.is_empty() && story.memory.scene_summaries.is_empty());
        assert!(story.hooks.enabled, "v1 迁移后章末钩子应默认开启");
        assert!(story.hooks.hook_type.is_none());
        assert!(story.tension.enabled);
        assert_eq!(story.tension.beat_profile, vec![0.3, 0.5, 0.9, 0.6]);
        assert!(story.inspiration.is_empty());
        // v2.1 新增字段补默认
        assert!(story.character_states.is_empty(), "v1 迁移后人物状态表应为空");
        assert!(story.pipeline.update_characters, "人物状态自动更新应默认开启");
        // v1 已有字段保留
        assert_eq!(story.constitution, "剑不能圣");
        assert_eq!(story.volumes[0].chapters[0].word_count, 100);
    }

    #[test]
    fn test_load_story_missing_file_errors() {
        let tmp = TempDir::new("missing");
        let err = load_story_from(tmp.path(), "no-such-book").unwrap_err();
        assert!(err.contains("书籍不存在"), "实际错误：{err}");
    }

    #[test]
    fn test_load_story_malformed_json_errors() {
        let tmp = TempDir::new("badjson");
        let book = "bad";
        fs::create_dir_all(books_dir(tmp.path()).join(book)).unwrap();
        fs::write(story_path(tmp.path(), book), "{{{不是JSON").unwrap();
        let err = load_story_from(tmp.path(), book).unwrap_err();
        assert!(err.contains("解析失败"), "实际错误：{err}");
    }

    #[test]
    fn test_migrate_empty_id_becomes_unknown() {
        let story = Story::default();
        assert!(story.id.is_empty());
        let story = migrate_v1_to_v2(story);
        assert_eq!(story.id, "unknown");
    }

    #[test]
    fn test_save_then_load_round_trip_keeps_foreshadows() {
        let tmp = TempDir::new("roundtrip");
        let book = "rt-1";
        book_root(tmp.path(), book); // 先建书籍目录（save_story_to 依赖目录已存在）
        let mut story = sample_story(book);
        story.foreshadows.push(ForeshadowItem {
            id: "fs-1".into(),
            title: "生锈的钥匙".into(),
            desc: "主角在阁楼发现一把生锈的钥匙".into(),
            keywords: vec!["钥匙".into(), "阁楼".into()],
            plant_chapter: 1,
            status: crate::types::FS_PLANTED.into(),
            due_chapter: Some(13),
            resolved_chapter: None,
            auto: false,
            ..Default::default()
        });
        save_story_to(tmp.path(), &mut story).unwrap();
        let loaded = load_story_from(tmp.path(), "rt-1").unwrap();
        assert_eq!(loaded.foreshadows.len(), 1);
        let f = &loaded.foreshadows[0];
        assert_eq!(f.title, "生锈的钥匙");
        assert_eq!(f.keywords, vec!["钥匙".to_string(), "阁楼".to_string()]);
        assert_eq!(f.plant_chapter, 1);
        assert_eq!(f.plant_chapter_id, "ch-1", "旧稿按序号回填权威 id");
        assert_eq!(f.due_chapter, Some(13), "未来回收章保留序号计划");
        assert_eq!(f.status, crate::types::FS_PLANTED);
        // save 会刷新 updatedAt
        assert_ne!(loaded.updated_at, "2026-01-01T00:00:00Z");
        // 写出的是合法 JSON 且 camelCase 键
        let raw = fs::read_to_string(story_path(tmp.path(), "rt-1")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(v.get("foreshadows").is_some());
        assert!(v["foreshadows"][0].get("plantChapter").is_some(), "应输出 camelCase 键");
    }

    /* ----- v4.2：章节引用 id 为权威 ----- */

    #[test]
    fn test_sync_chapter_refs_migrates_legacy_and_follows_reorder() {
        let mut story = Story {
            id: "b".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "卷".into(),
                chapters: ["c1", "c2", "c3"]
                    .iter()
                    .map(|id| ChapterMeta { id: id.to_string(), ..Default::default() })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        story.foreshadows = vec![ForeshadowItem {
            id: "f1".into(),
            plant_chapter: 2,
            due_chapter: Some(3),
            status: "planted".into(),
            ..Default::default()
        }];
        story.audit = Some(crate::types::AuditReport {
            issues: vec![crate::types::AuditIssue {
                chapter_refs: vec![1, 3],
                ..Default::default()
            }],
            ..Default::default()
        });

        sync_chapter_refs(&mut story);

        assert_eq!(story.foreshadows[0].plant_chapter_id, "c2", "旧稿按序号回填 id");
        assert_eq!(story.foreshadows[0].due_chapter_id.as_deref(), Some("c3"));
        assert_eq!(story.audit.as_ref().unwrap().issues[0].chapter_ids, vec!["c1", "c3"]);
        assert_eq!(story.audit.as_ref().unwrap().issues[0].chapter_refs, vec![1, 3]);
        // 旧报告 id 由内容哈希生成，重复读取保持一致
        let legacy_id = story.audit.as_ref().unwrap().issues[0].id.clone();
        let mut reloaded = story.clone();
        reloaded.audit.as_mut().unwrap().issues[0].id.clear();
        sync_chapter_refs(&mut reloaded);
        assert_eq!(reloaded.audit.as_ref().unwrap().issues[0].id, legacy_id);
        assert!(!legacy_id.is_empty());

        // 章序调换后，id 不变、序号跟随新位置
        story.volumes[0].chapters.swap(1, 2); // c1, c3, c2
        sync_chapter_refs(&mut story);
        assert_eq!(story.foreshadows[0].plant_chapter, 3, "c2 移到第 3 章");
        assert_eq!(story.foreshadows[0].due_chapter, Some(2), "c3 移到第 2 章");
        assert_eq!(story.audit.as_ref().unwrap().issues[0].chapter_refs, vec![1, 2]);
    }

    #[test]
    fn test_sync_revision_plan_uses_chapter_id() {
        let story = Story {
            id: "b".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "卷".into(),
                chapters: ["c1", "c2"]
                    .iter()
                    .map(|id| ChapterMeta { id: id.to_string(), ..Default::default() })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut plan = crate::types::RevisionPlan {
            items: vec![
                crate::types::RevisionItem { chapter_id: "c2".into(), chapter_idx: 99, ..Default::default() },
                crate::types::RevisionItem { chapter_id: "gone".into(), chapter_idx: 1, ..Default::default() },
            ],
            ..Default::default()
        };
        sync_revision_plan(&story, &mut plan);
        assert_eq!(plan.items[0].chapter_idx, 2);
        assert_eq!(plan.items[1].chapter_idx, 0, "章节已删除 → 0，执行侧跳过");
    }

    /* ----- v4.2：回收站 + 审计自动关闭 ----- */

    #[test]
    fn test_snapshot_chapter_to_trash_keeps_content_and_position() {
        let tmp = TempDir::new("trash-snapshot");
        let story = Story {
            id: "b".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "第一卷".into(),
                chapters: ["c1", "c2"]
                    .iter()
                    .map(|id| ChapterMeta { id: id.to_string(), title: format!("章{id}"), ..Default::default() })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let chapter_path = chapter_file(tmp.path(), "b", "c1");
        fs::create_dir_all(chapter_path.parent().unwrap()).unwrap();
        atomic_write(&chapter_path, "第一章正文").unwrap();
        snapshot_chapter_to_trash(tmp.path(), "b", &story, "c1").unwrap();

        let entries: Vec<_> = fs::read_dir(trash_dir(tmp.path(), "b"))
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 2, "元数据 + 正文各一份");
        let meta_file = entries
            .iter()
            .find(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .unwrap();
        let record: crate::types::TrashChapter =
            serde_json::from_str(&fs::read_to_string(meta_file.path()).unwrap()).unwrap();
        assert_eq!(record.chapter.id, "c1");
        assert_eq!(record.volume_id, "v1");
        assert_eq!((record.order, record.index), (1, 0));
        let content = fs::read_to_string(trash_content_path(tmp.path(), "b", &record.trash_id)).unwrap();
        assert_eq!(content, "第一章正文");
    }

    #[test]
    fn test_resolve_audit_issues_for_chapter_only_pending() {
        let tmp = TempDir::new("audit-autoclose");
        fs::create_dir_all(books_dir(tmp.path()).join("b")).unwrap();
        let mut story = Story {
            id: "b".into(),
            volumes: vec![Volume {
                id: "v1".into(),
                title: "卷".into(),
                chapters: ["c1", "c2"]
                    .iter()
                    .map(|id| ChapterMeta { id: id.to_string(), ..Default::default() })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        story.audit = Some(crate::types::AuditReport {
            issues: vec![
                crate::types::AuditIssue {
                    id: "i1".into(),
                    status: "pending".into(),
                    chapter_ids: vec!["c1".into()],
                    ..Default::default()
                },
                crate::types::AuditIssue {
                    id: "i2".into(),
                    status: "ignored".into(),
                    chapter_ids: vec!["c1".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        save_story_to(tmp.path(), &mut story).unwrap();

        let closed = resolve_audit_issues_for_chapter(tmp.path(), "b", "c1").unwrap();
        assert_eq!(closed, 1);
        let reloaded = load_story_from(tmp.path(), "b").unwrap();
        let issues = reloaded.audit.unwrap().issues;
        assert_eq!(issues[0].status, "resolved");
        assert_eq!(issues[1].status, "ignored", "忽略项不被覆盖");
    }

    /* ----- 章节备份：5 份滚动 + force ----- */

    #[test]
    fn test_backup_keeps_only_latest_5() {
        let tmp = TempDir::new("backup5");
        let book = "bk";
        // 写 7 次强制备份
        for i in 0..7 {
            backup_chapter_file(tmp.path(), book, "ch-x", &format!("内容{i}"), true);
        }
        let dir = books_dir(tmp.path()).join(book).join("backups");
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("ch-x."))
            .collect();
        assert_eq!(names.len(), 5, "备份应滚动只保留 5 份，实际 {} 份：{names:?}", names.len());
        // 文件名带时间戳排序，且内容可读
        for n in &names {
            assert!(n.ends_with(".md"), "备份文件名：{n}");
        }
    }

    #[test]
    fn test_backup_throttled_within_3_minutes_unless_forced() {
        let tmp = TempDir::new("backupthrottle");
        let book = "bk2";
        let dir = books_dir(tmp.path()).join(book).join("backups");
        backup_chapter_file(tmp.path(), book, "ch-throttle", "v1", false);
        assert_eq!(count_backups(&dir, "ch-throttle"), 1);
        // 3 分钟内非强制 → 不新增
        backup_chapter_file(tmp.path(), book, "ch-throttle", "v2", false);
        assert_eq!(count_backups(&dir, "ch-throttle"), 1, "3 分钟内非强制不应重复备份");
        // 强制 → 立即新增
        backup_chapter_file(tmp.path(), book, "ch-throttle", "v3", true);
        assert_eq!(count_backups(&dir, "ch-throttle"), 2, "强制备份应绕过节流");
        // 不同章节互不影响（节流表按 chapterId 区分）
        backup_chapter_file(tmp.path(), book, "ch-other", "w1", false);
        assert_eq!(count_backups(&dir, "ch-other"), 1);
    }

    fn count_backups(dir: &Path, chapter_id: &str) -> usize {
        fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{chapter_id}.")))
                    .count()
            })
            .unwrap_or(0)
    }

    /* ----- save_chapter 字数统计联动（走 count_words 确定性逻辑） ----- */

    #[test]
    fn test_count_words_cjk_and_english() {
        // 中文逐字 + 英文按词
        let count_words = crate::types::count_words;
        assert_eq!(count_words("你好世界"), 4);
        assert_eq!(count_words("hello world foo"), 3);
        assert_eq!(count_words("你好 world"), 3); // 2 中文 + 1 英文词
        assert_eq!(count_words("   \n\t"), 0);
        assert_eq!(count_words(""), 0);
        // v2.9.7：中文标点不计词（此前每个标点算 1 词，3000 字章节虚高 8~12%）
        assert_eq!(count_words("你。好！"), 2, "中文标点不计");
        assert_eq!(count_words("。。"), 0, "纯标点为 0");
        assert_eq!(count_words("你好，世界。"), 4, "4 CJK，标点不计");
        assert_eq!(count_words("「引用」"), 2, "直角引号不计");
        // 英文标点仍按原规则（非空白连续串）计 1 词
        assert_eq!(count_words("hello, world"), 2);
        assert_eq!(count_words("a.b"), 1);
    }

    /* ----- 钩子替换（set_chapter_hook 核心逻辑） ----- */

    #[test]
    fn test_replace_hook_appends_when_no_old_hook() {
        assert_eq!(replace_hook_text("正文第一段。\n\n正文第二段。", None, "新钩子"), "正文第一段。\n\n正文第二段。\n\n新钩子");
        assert_eq!(replace_hook_text("", None, "新钩子"), "新钩子", "空正文直接写入");
        // 尾部多余空行应被规整
        assert_eq!(replace_hook_text("正文。\n\n\n", None, "钩"), "正文。\n\n钩");
    }

    #[test]
    fn test_replace_hook_swaps_tail_hook() {
        let content = "正文。\n\n旧钩子";
        assert_eq!(replace_hook_text(content, Some("旧钩子"), "新钩子"), "正文。\n\n新钩子");
        // 旧钩子为唯一内容
        assert_eq!(replace_hook_text("旧钩子", Some("旧钩子"), "新钩子"), "新钩子");
    }

    #[test]
    fn test_replace_hook_swaps_mid_occurrence_and_empty_new() {
        // 旧钩子在中间（用户其后写过内容）→ 替换最后一处
        let content = "开头\n\n旧钩子\n\n尾声";
        assert_eq!(replace_hook_text(content, Some("旧钩子"), "新钩子"), "开头\n\n新钩子\n\n尾声");
        // 新钩子为空：原样返回，不破坏正文
        assert_eq!(replace_hook_text("正文", Some("旧钩子"), "  "), "正文");
        assert_eq!(replace_hook_text("正文", Some("旧钩子"), ""), "正文");
    }

    #[test]
    fn test_replace_hook_same_hook_is_noop() {
        let content = "正文。\n\n旧钩子";
        assert_eq!(replace_hook_text(content, Some("旧钩子"), "旧钩子"), content.trim_end());
    }

    /* ----- 钩子替换（v2.1 边界补充） ----- */

    #[test]
    fn test_replace_hook_multiple_occurrences_prefers_tail() {
        // 旧钩子在正文中间与末尾都出现 → 只替换末尾一处，中间保留
        let content = "旧钩子\n\n正文。\n\n旧钩子";
        assert_eq!(
            replace_hook_text(content, Some("旧钩子"), "新钩子"),
            "旧钩子\n\n正文。\n\n新钩子",
            "末尾旧钩子优先"
        );
    }

    #[test]
    fn test_replace_hook_multiple_mid_occurrences_replaces_last() {
        // 旧钩子只在中间出现两次 → 替换最后一处，前面的保留
        let content = "开头\n\n旧钩子\n\n中段\n\n旧钩子\n\n尾声";
        assert_eq!(
            replace_hook_text(content, Some("旧钩子"), "新钩子"),
            "开头\n\n旧钩子\n\n中段\n\n新钩子\n\n尾声",
            "中间场景应替换最后一处"
        );
    }

    #[test]
    fn test_replace_hook_regex_special_chars_are_literal() {
        // 钩子含正则特殊字符：纯字面 contains/rfind，不得被解释为正则
        let old = "钩.*子(?!x)[a-z]+";
        let content = format!("正文一\n\n{old}\n\n正文二");
        assert_eq!(
            replace_hook_text(&content, Some(old), "新钩子"),
            "正文一\n\n新钩子\n\n正文二",
            "特殊字符应按字面精确匹配并替换"
        );
        // 相似但不同的文本不能被误替换（字面匹配不命中 → 走追加分支）
        let content2 = "正文一\n\n钩XX子\n\n正文二";
        assert_eq!(
            replace_hook_text(content2, Some(old), "新钩子"),
            "正文一\n\n钩XX子\n\n正文二\n\n新钩子",
            "相似文本不应被误替换"
        );
    }

    /* ----- set_chapter_hook（核心逻辑，走 core 函数） ----- */

    /// 两章的书籍（章 id 全局唯一，避免与备份节流表 LAST_BACKUP 其他测试串扰）
    fn story_with_two_chapters(id: &str) -> Story {
        Story {
            id: id.into(),
            title: "钩子测试之书".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            volumes: vec![Volume {
                id: "vol-1".into(),
                title: "第一卷".into(),
                chapters: vec![
                    ChapterMeta { id: "ch-hk-a".into(), title: "第一章".into(), ..Default::default() },
                    ChapterMeta { id: "ch-hk-b".into(), title: "第二章".into(), ..Default::default() },
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_set_chapter_hook_core_rejects_out_of_range_and_empty_hook() {
        let tmp = TempDir::new("hookrange");
        let book = "hk-range";
        book_root(tmp.path(), book);
        save_story_to(tmp.path(), &mut story_with_two_chapters(book)).unwrap();
        // 章序号越界（0 = 未找到；> 章节数）
        let err0 = set_chapter_hook_core(tmp.path(), book, 0, "钩子").unwrap_err();
        assert!(err0.contains("超出范围"), "idx=0 应报越界，实际：{err0}");
        let err9 = set_chapter_hook_core(tmp.path(), book, 9, "钩子").unwrap_err();
        assert!(err9.contains("超出范围"), "idx 超过章节数应报越界，实际：{err9}");
        // 空钩子拒绝写入
        let err_empty = set_chapter_hook_core(tmp.path(), book, 1, "   ").unwrap_err();
        assert!(err_empty.contains("钩子内容为空"), "实际：{err_empty}");
    }

    #[test]
    fn test_set_chapter_hook_core_appends_when_meta_has_no_hook() {
        let tmp = TempDir::new("hookappend");
        let book = "hk-append";
        book_root(tmp.path(), book);
        save_story_to(tmp.path(), &mut story_with_two_chapters(book)).unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-hk-a"), "正文第一段。\n\n正文第二段。").unwrap();
        // 章元数据 hook = None → 钩子应追加在正文末尾
        let next = set_chapter_hook_core(tmp.path(), book, 1, "章末钩子").unwrap();
        assert_eq!(next, "正文第一段。\n\n正文第二段。\n\n章末钩子", "无旧钩子应追加在末尾");
        // 章元数据 hook 已写入 story.json
        let loaded = load_story_from(tmp.path(), book).unwrap();
        assert_eq!(
            loaded.volumes[0].chapters[0].hook.as_deref(),
            Some("章末钩子"),
            "story.json 的 hook 字段应同步更新"
        );
        // 落盘正文与返回值一致
        assert_eq!(fs::read_to_string(chapter_file(tmp.path(), book, "ch-hk-a")).unwrap(), next);
    }

    #[test]
    fn test_set_chapter_hook_core_creates_backup_of_old_content() {
        let tmp = TempDir::new("hookbackup");
        let book = "hk-backup";
        book_root(tmp.path(), book);
        save_story_to(tmp.path(), &mut story_with_two_chapters(book)).unwrap();
        let old = "正文。\n\n旧钩子";
        fs::write(chapter_file(tmp.path(), book, "ch-hk-b"), old).unwrap();
        // 元数据 hook 为 None，但正文末尾已是旧钩子文本 → 走追加分支（old_hook 元数据缺失）
        let next = set_chapter_hook_core(tmp.path(), book, 2, "新钩子").unwrap();
        assert_eq!(next, "正文。\n\n旧钩子\n\n新钩子");
        // 备份确实生成，且内容为替换前的正文
        let dir = books_dir(tmp.path()).join(book).join("backups");
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("ch-hk-b."))
            .collect();
        assert_eq!(names.len(), 1, "应生成 1 份备份，实际：{names:?}");
        assert_eq!(
            fs::read_to_string(dir.join(&names[0])).unwrap(),
            old,
            "备份内容应为替换前的正文"
        );
    }

    #[test]
    fn test_set_chapter_hook_core_swaps_meta_hook_on_reselect() {
        // 元数据已带旧钩子 + 正文末尾就是旧钩子 → 尾部替换分支（挑选卡重选场景）
        let tmp = TempDir::new("hookswap");
        let book = "hk-swap";
        book_root(tmp.path(), book);
        let mut story = story_with_two_chapters(book);
        story.volumes[0].chapters[0].hook = Some("旧钩子甲".into());
        save_story_to(tmp.path(), &mut story).unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-hk-a"), "正文。\n\n旧钩子甲").unwrap();
        let next = set_chapter_hook_core(tmp.path(), book, 1, "旧钩子乙").unwrap();
        assert_eq!(next, "正文。\n\n旧钩子乙");
        let loaded = load_story_from(tmp.path(), book).unwrap();
        assert_eq!(loaded.volumes[0].chapters[0].hook.as_deref(), Some("旧钩子乙"));
    }

    /* ----- 导出 ----- */

    #[test]
    fn test_export_book_md_and_txt() {
        let tmp = TempDir::new("export");
        let book = "ex";
        fs::create_dir_all(books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = sample_story(book);
        story.volumes[0].chapters.push(ChapterMeta {
            id: "ch-2".into(),
            title: "第二章".into(),
            ..Default::default()
        });
        save_story_to(tmp.path(), &mut story).unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-1"), "第一章正文").unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-2"), "第二章正文").unwrap();

        let md_out = tmp.path().join("out.md");
        let res = export_book_core(tmp.path(), book, md_out.to_str().unwrap(), "md");
        assert!(res.is_ok(), "md 导出失败：{res:?}");
        let md = fs::read_to_string(&md_out).unwrap();
        assert!(md.starts_with("# 测试之书"));
        assert!(md.contains("## 第一卷"));
        assert!(md.contains("### 第1章 第一章"));
        assert!(md.contains("### 第2章 第二章"));
        assert!(md.contains("第一章正文") && md.contains("第二章正文"));

        let txt_out = tmp.path().join("out.txt");
        let res = export_book_core(tmp.path(), book, txt_out.to_str().unwrap(), "txt");
        assert!(res.is_ok(), "txt 导出失败：{res:?}");
        let txt = fs::read_to_string(&txt_out).unwrap();
        assert!(txt.starts_with("测试之书"));
        assert!(!txt.contains("# "), "txt 导出不应带 markdown 标记");
    }

    #[test]
    fn test_export_book_range_and_platform() {
        let tmp = TempDir::new("export-range");
        let book = "exr";
        fs::create_dir_all(books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = sample_story(book);
        story.volumes[0].chapters.push(ChapterMeta {
            id: "ch-2".into(),
            title: "第二章".into(),
            ..Default::default()
        });
        story.volumes.push(Volume {
            id: "vol-2".into(),
            title: "第二卷".into(),
            chapters: vec![ChapterMeta { id: "ch-3".into(), title: "第三章".into(), ..Default::default() }],
            ..Default::default()
        });
        save_story_to(tmp.path(), &mut story).unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-1"), "甲段\n乙段").unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-2"), "第二章正文").unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-3"), "第三章正文").unwrap();

        // 章节范围：只导出第 2 章
        let out = tmp.path().join("range.txt");
        let opts = ExportOptions { chapter_from: Some(2), chapter_to: Some(2), ..Default::default() };
        export_book_with(tmp.path(), book, out.to_str().unwrap(), "txt", &opts).unwrap();
        let txt = fs::read_to_string(&out).unwrap();
        assert!(txt.contains("第2章 第二章"));
        assert!(!txt.contains("甲段"));
        assert!(!txt.contains("第三章正文"));

        // 指定卷：只导出第二卷
        let out2 = tmp.path().join("vol.txt");
        let opts = ExportOptions { volume_id: Some("vol-2".into()), ..Default::default() };
        export_book_with(tmp.path(), book, out2.to_str().unwrap(), "txt", &opts).unwrap();
        let t2 = fs::read_to_string(&out2).unwrap();
        assert!(t2.contains("第3章 第三章"));
        assert!(!t2.contains("第二章正文"));

        // 起点模板：无书名/卷名，段首缩进两格
        let out3 = tmp.path().join("qidian.txt");
        let opts = ExportOptions { platform: Some("qidian".into()), chapter_to: Some(1), ..Default::default() };
        export_book_with(tmp.path(), book, out3.to_str().unwrap(), "txt", &opts).unwrap();
        let t3 = fs::read_to_string(&out3).unwrap();
        assert!(!t3.contains("测试之书"));
        assert!(!t3.contains("【第一卷】"));
        assert!(t3.contains("第1章 第一章"));
        assert!(t3.contains("　　甲段"), "起点模板应补段首缩进：{t3}");
    }

    #[test]
    fn test_export_outline_core_contains_bible_and_three_levels() {
        let tmp = TempDir::new("export-outline");
        let book = "exo";
        fs::create_dir_all(books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = sample_story(book);
        story.bible.logline = "护士在末世开灶台".into();
        story.bible.taboo = "不能让主角黑化".into();
        story.book_outline = "立足 → 扩张 → 守家园".into();
        story.volumes[0].outline = "以厨艺换得立足之地".into();
        story.outline.push(crate::types::OutlineItem {
            id: "o-1".into(),
            title: "第一章".into(),
            summary: "抵达聚居地".into(),
            chapter_id: Some("ch-1".into()),
            ..Default::default()
        });
        save_story_to(tmp.path(), &mut story).unwrap();

        let out = tmp.path().join("map.md");
        let res = export_outline_core(tmp.path(), book, out.to_str().unwrap());
        assert!(res.is_ok(), "创作地图导出失败：{res:?}");
        let md = fs::read_to_string(&out).unwrap();
        assert!(md.contains("# 《测试之书》创作地图"));
        assert!(md.contains("## 故事圣经"));
        assert!(md.contains("一句话卖点") && md.contains("护士在末世开灶台"));
        assert!(md.contains("禁忌红线") && md.contains("不能让主角黑化"));
        assert!(md.contains("## 全书大纲") && md.contains("立足 → 扩张 → 守家园"));
        assert!(md.contains("### 第 1 卷 第一卷"));
        assert!(md.contains("**本卷大纲**") && md.contains("以厨艺换得立足之地"));
        assert!(md.contains("**章纲**") && md.contains("1. **第一章** — 抵达聚居地"));
        assert!(!md.contains("第一章正文"), "创作地图不应包含正文");
    }

    #[test]
    fn test_export_outline_large_multi_volume_scale() {
        // 多卷长书实测：12 卷 × 120 章 = 1440 章，验证全书连续编号与导出规模
        let tmp = TempDir::new("export-outline-scale");
        let book = "big";
        fs::create_dir_all(books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = Story { id: book.into(), title: "长书压测".into(), ..Default::default() };
        story.bible.logline = "十二卷长跑".into();
        story.book_outline = "十二卷主线".into();
        for vi in 0..12usize {
            let mut chapters = Vec::new();
            for ci in 0..120usize {
                let no = vi * 120 + ci + 1;
                let id = format!("c-{vi}-{ci}");
                chapters.push(ChapterMeta { id: id.clone(), title: format!("第 {} 章", no), ..Default::default() });
                story.outline.push(crate::types::OutlineItem {
                    id: format!("o-{vi}-{ci}"),
                    title: format!("第 {} 章", no),
                    summary: format!("卷{}第{}章要点", vi + 1, ci + 1),
                    chapter_id: Some(id),
                    ..Default::default()
                });
            }
            story.volumes.push(Volume {
                id: format!("v-{vi}"),
                title: format!("第 {} 卷", vi + 1),
                chapters,
                outline: format!("第 {} 卷梗概", vi + 1),
            });
        }
        save_story_to(tmp.path(), &mut story).unwrap();

        let out = tmp.path().join("big-map.md");
        let res = export_outline_core(tmp.path(), book, out.to_str().unwrap());
        assert!(res.is_ok(), "长书导出失败：{res:?}");
        let md = fs::read_to_string(&out).unwrap();
        assert_eq!(md.matches("### 第 ").count(), 12, "应导出 12 个分卷");
        assert!(md.contains("1440. **第 1440 章** — 卷12第120章要点"), "末章全书编号应为 1440");
        assert!(md.contains("### 第 12 卷 第 12 卷"));
    }

    /* ----- v2.2：备份文件名校验（防路径穿越） ----- */

    #[test]
    fn test_backup_name_validation_rejects_traversal_and_foreign_names() {
        let cid = "ch-1";
        assert!(!is_valid_backup_name(cid, "../evil.md"), "目录穿越应被拒绝");
        assert!(!is_valid_backup_name(cid, "..\\evil.md"), "反斜杠应被拒绝");
        assert!(!is_valid_backup_name(cid, "sub/../../x.md"), "分隔符应被拒绝");
        assert!(!is_valid_backup_name(cid, "ch-1..md"), "stamp 含 .. 应被拒绝");
        assert!(!is_valid_backup_name(cid, "other.2026-12-05T10-30-00-+00-00.md"), "别的章节前缀应被拒绝");
        assert!(!is_valid_backup_name(cid, "ch-1.短.md"), "stamp 过短应被拒绝");
        assert!(!is_valid_backup_name(cid, "ch-1.notes.md"), "非时间戳中间段应被拒绝（无 T）");
        assert!(!is_valid_backup_name(cid, "ch-1.md"), "缺 stamp 应被拒绝");
        assert!(!is_valid_backup_name(cid, "ch-1.txt"), "后缀必须 .md");
        assert!(!is_valid_backup_name(cid, "ch-1.2026-12-05T10-30-00.md/../x"), "混合注入应被拒绝");
    }

    #[test]
    fn test_backup_name_validation_accepts_real_backup_names() {
        let cid = "ch-1";
        // 与 backup_chapter_file 相同的命名格式（ISO 时间戳，':'/'.' 替换为 '-'）
        let stamp = now_iso().replace([':', '.'], "-");
        let name = format!("{cid}.{stamp}.md");
        assert!(is_valid_backup_name(cid, &name), "真实备份名应通过：{name}");
        // 带纳秒与 +00:00 时区段
        assert!(is_valid_backup_name(cid, "ch-1.2026-12-05T10-30-00-123456789-+00-00.md"));
        // 不同章节 id 不通用
        assert!(!is_valid_backup_name("ch-2", &name));
    }

    /* ----- v2.2：备份列表 / 预览 / 恢复 ----- */

    /// 建一本带一章正文的测试书（用独立章 id 避免与备份节流表其他测试串扰）
    fn setup_book_with_content(tag: &str, content: &str) -> (TempDir, String, String) {
        let tmp = TempDir::new(tag);
        let book = format!("bk-{tag}");
        book_root(tmp.path(), &book);
        let mut story = Story {
            id: book.clone(),
            title: "版本测试之书".into(),
            volumes: vec![Volume { id: "vol-1".into(), title: "第一卷".into(), chapters: vec![], outline: String::new() }],
            ..Default::default()
        };
        story.volumes[0].chapters.push(ChapterMeta { id: "ch-ver-1".into(), title: "第一章".into(), ..Default::default() });
        save_story_to(tmp.path(), &mut story).unwrap();
        fs::write(chapter_file(tmp.path(), &book, "ch-ver-1"), content).unwrap();
        (tmp, book, "ch-ver-1".into())
    }

    #[test]
    fn test_list_chapter_backups_sorted_desc_with_word_count() {
        let (tmp, book, _) = setup_book_with_content("listbk", "第一版正文");
        // 依次强制备份 3 个版本
        for v in ["第一版正文", "第二版正文", "第三版正文"] {
            backup_chapter_file(tmp.path(), &book, "ch-ver-1", v, true);
        }
        let list = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        assert_eq!(list.len(), 3);
        // 时间倒序：最新（第三版）在前
        assert_eq!(fs::read_to_string(backups_dir_for(tmp.path(), &book).join(&list[0].file_name)).unwrap(), "第三版正文");
        for w in list.windows(2) {
            assert!(w[0].file_name > w[1].file_name, "应按文件名（时间）倒序");
        }
        // 字数与时间戳显示
        assert!(list[2].word_count > 0, "应统计备份字数");
        assert!(list[0].timestamp.contains('T'), "时间戳应显示化：{}", list[0].timestamp);
        // 其他章节的备份不应混入
        backup_chapter_file(tmp.path(), &book, "ch-other", "别章", true);
        let list2 = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        assert_eq!(list2.len(), 3);
    }

    #[test]
    fn test_read_chapter_backup_and_rejects_invalid_name() {
        let (tmp, book, _) = setup_book_with_content("readbk", "正文内容");
        backup_chapter_file(tmp.path(), &book, "ch-ver-1", "正文内容", true);
        let list = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        let name = &list[0].file_name;
        let content = read_chapter_backup_core(tmp.path(), &book, 1, name).unwrap();
        assert_eq!(content, "正文内容");
        // 非法文件名拒绝（含路径穿越尝试）
        let err = read_chapter_backup_core(tmp.path(), &book, 1, "../story.json").unwrap_err();
        assert!(err.contains("非法"), "实际：{err}");
        let err2 = read_chapter_backup_core(tmp.path(), &book, 1, "不存在.2026-12-05T10-30-00-+00-00.md").unwrap_err();
        assert!(err2.contains("非法"), "前缀不符也应拒绝：{err2}");
        // 章序号越界
        assert!(read_chapter_backup_core(tmp.path(), &book, 9, name).is_err());
    }

    #[test]
    fn test_restore_chapter_backup_backs_up_current_first() {
        let (tmp, book, _) = setup_book_with_content("resbk", "当前正文v2");
        backup_chapter_file(tmp.path(), &book, "ch-ver-1", "旧版正文v1", true);
        let list = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        let old_name = list[0].file_name.clone(); // 内容 = 旧版正文v1
        // 当前正文只有当前版备份 1 份
        assert_eq!(list.len(), 1);
        // 恢复旧版
        let restored = restore_chapter_backup_core(tmp.path(), &book, 1, &old_name).unwrap();
        assert_eq!(restored, "旧版正文v1");
        assert_eq!(fs::read_to_string(chapter_file(tmp.path(), &book, "ch-ver-1")).unwrap(), "旧版正文v1");
        // 恢复前当前正文被强制备份了一份
        let after = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        assert_eq!(after.len(), 2, "恢复前应先备份当前正文");
        let backed = after.iter().find(|b| b.file_name != old_name).unwrap();
        assert_eq!(
            fs::read_to_string(backups_dir_for(tmp.path(), &book).join(&backed.file_name)).unwrap(),
            "当前正文v2",
            "新备份内容应为恢复前的当前正文"
        );
    }

    #[test]
    fn test_restore_chapter_backup_syncs_word_count_and_rejects_bad_name() {
        let (tmp, book, _) = setup_book_with_content("reswc", "很短");
        backup_chapter_file(tmp.path(), &book, "ch-ver-1", &"长".repeat(20), true);
        let list = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        let restored = restore_chapter_backup_core(tmp.path(), &book, 1, &list[0].file_name).unwrap();
        assert_eq!(crate::types::count_words(&restored), 20);
        let story = load_story_from(tmp.path(), &book).unwrap();
        assert_eq!(story.volumes[0].chapters[0].word_count, 20, "story.json 字数应同步");
        // 非法文件名拒绝且不落盘
        let before = fs::read_to_string(chapter_file(tmp.path(), &book, "ch-ver-1")).unwrap();
        let err = restore_chapter_backup_core(tmp.path(), &book, 1, "../../etc/passwd").unwrap_err();
        assert!(err.contains("非法"), "实际：{err}");
        assert_eq!(fs::read_to_string(chapter_file(tmp.path(), &book, "ch-ver-1")).unwrap(), before);
    }

    #[test]
    fn test_load_story_without_audit_field_defaults_none() {
        // v2.1 story.json（无 audit 键）向前兼容
        let tmp = TempDir::new("noaudit");
        let book = "no-audit";
        book_root(tmp.path(), book);
        let v21 = r#"{
            "id": "no-audit",
            "title": "旧版",
            "createdAt": "2025-01-01T00:00:00Z",
            "updatedAt": "2025-06-01T00:00:00Z",
            "volumes": [],
            "constitution": "",
            "cards": [], "seed": null, "outline": [], "knowledge": []
        }"#;
        fs::write(story_path(tmp.path(), book), v21).unwrap();
        let story = load_story_from(tmp.path(), book).unwrap();
        assert!(story.audit.is_none(), "缺 audit 键应补 None");
        // 报告 roundtrip：camelCase 输出，含 type 键
        let mut story2 = Story { id: book.into(), ..Default::default() };
        story2.audit = Some(crate::types::AuditReport {
            run_at: "2026-01-01T00:00:00Z".into(),
            scope: "whole".into(),
            issues: vec![crate::types::AuditIssue {
                chapter_refs: vec![1, 3],
                chapter_ids: vec![],
                kind: "人设".into(),
                description: "主角性格前后不一".into(),
                suggestion: "统一为冷峻基调".into(),
                ..Default::default()
            }],
        });
        save_story_to(tmp.path(), &mut story2).unwrap();
        let raw = fs::read_to_string(story_path(tmp.path(), book)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["audit"]["issues"][0]["type"], "人设", "应输出 LLM/UI 约定的 type 键");
        assert!(v["audit"]["issues"][0].get("chapterRefs").is_some(), "应输出 camelCase 键");
        let loaded = load_story_from(tmp.path(), book).unwrap();
        assert_eq!(loaded.audit.unwrap().issues[0].kind, "人设");
    }

    /* ----- v2.2 边界补充（QA 第 1 轮） ----- */

    #[test]
    fn test_backup_name_validation_rejects_traversal_and_double_ext() {
        let cid = "ch-1";
        // 任务指定的异常名：目录穿越 + 伪装扩展名
        assert!(!is_valid_backup_name(cid, "../../evil.md"), "相对路径穿越应被拒绝");
        assert!(!is_valid_backup_name(cid, "..\\..\\evil.md"), "反斜杠穿越应被拒绝");
        assert!(!is_valid_backup_name(cid, "x.md.exe"), "非本章前缀应被拒绝");
        assert!(!is_valid_backup_name(cid, "ch-1.2026-12-05T10-30-00-+00-00.md.exe"), "双扩展名应被拒绝");
        assert!(!is_valid_backup_name(cid, ""), "空文件名应被拒绝");
    }

    #[test]
    fn test_restore_chapter_backup_missing_file_errors_without_touching_chapter() {
        let (tmp, book, _) = setup_book_with_content("resmiss", "当前正文");
        // 格式合法但磁盘上不存在的「幽灵」备份名
        let ghost = "ch-ver-1.2026-12-05T10-30-00-+00-00.md";
        assert!(is_valid_backup_name("ch-ver-1", ghost), "ghost 名应通过格式校验（仅缺文件）");
        let err = restore_chapter_backup_core(tmp.path(), &book, 1, ghost).unwrap_err();
        assert!(err.contains("读取备份失败"), "实际：{err}");
        // 章正文与 story.json 字数不受失败恢复影响（setup 的元数据字数基线为 0，只验证不变）
        assert_eq!(fs::read_to_string(chapter_file(tmp.path(), &book, "ch-ver-1")).unwrap(), "当前正文");
        let wc_before = load_story_from(tmp.path(), &book).unwrap().volumes[0].chapters[0].word_count;
        let story = load_story_from(tmp.path(), &book).unwrap();
        assert_eq!(
            story.volumes[0].chapters[0].word_count, wc_before,
            "失败恢复不应改动字数元数据"
        );
        // 当前实现：恢复前会先强制备份当前正文（读取备份失败发生在备份之后），
        // 因此失败恢复会留下 1 份「当前正文」的安全备份，内容必须正确
        let after = list_chapter_backups_core(tmp.path(), &book, 1).unwrap();
        assert_eq!(after.len(), 1, "失败恢复应仅留恢复前正文的安全备份");
        assert_eq!(
            fs::read_to_string(backups_dir_for(tmp.path(), &book).join(&after[0].file_name)).unwrap(),
            "当前正文"
        );
        assert_eq!(after[0].word_count, crate::types::count_words("当前正文"), "备份字数应与正文一致");
    }

    /* ----- v2.3（R3）：原子写临时文件名唯一，不与固定 .tmp 冲突 ----- */

    #[test]
    fn test_atomic_write_tmp_name_is_unique_per_call() {
        // 连续两次原子写：每次的临时文件名不同（uuid 后缀），rename 后无残留
        let tmp = TempDir::new("tmpuniq");
        let file = tmp.path().join("data.json");
        atomic_write(&file, "第一版").unwrap();
        atomic_write(&file, "第二版").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "第二版");
        // 无 tmp- 前缀残留
        let leftovers: Vec<String> = fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains("tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "原子写后不应残留 tmp- 文件：{leftovers:?}");
    }

    /* ----- v2.3（N1）：save_chapter_core 每日写作增量 ----- */

    #[test]
    fn test_save_chapter_core_records_daily_writing_delta() {
        let tmp = TempDir::new("writing");
        let book = "bk-writing";
        book_root(tmp.path(), book);
        let mut story = sample_story(book);
        story.volumes[0].chapters[0].draft = None;
        save_story_to(tmp.path(), &mut story).unwrap();
        // 首次保存 100 字
        save_chapter_core(tmp.path(), book, "ch-1", "字".repeat(100).as_str()).unwrap();
        let wf1 = get_writing_stats_core(tmp.path(), book);
        assert_eq!(wf1.days.values().sum::<i64>(), 100, "首次保存应记录 +100 增量");
        assert_eq!(wf1.total, 100);
        // 第二次保存到 130 字 → 增量 +30
        save_chapter_core(tmp.path(), book, "ch-1", "字".repeat(130).as_str()).unwrap();
        let wf2 = get_writing_stats_core(tmp.path(), book);
        assert_eq!(wf2.days.values().sum::<i64>(), 130, "累计增量 = 100 + 30");
        assert_eq!(wf2.total, 130);
        // 删字到 80 字 → 增量 -50（负值如实记录）
        save_chapter_core(tmp.path(), book, "ch-1", "字".repeat(80).as_str()).unwrap();
        let wf3 = get_writing_stats_core(tmp.path(), book);
        assert_eq!(wf3.total, 80, "删字应记负增量，累计 130 - 50 = 80");
        // days 键为 YYYY-MM-DD 本地日期格式
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        assert!(wf3.days.contains_key(&day), "days 键应为本地日期 {day}，实际 {:?}", wf3.days.keys());
        // writing.json 是合法 JSON 且 camelCase
        let raw = fs::read_to_string(writing_path(tmp.path(), book)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(v.get("days").is_some() && v.get("total").is_some());
    }

    #[test]
    fn test_record_writing_zero_delta_writes_no_file() {
        let tmp = TempDir::new("writingzero");
        record_writing(tmp.path(), "bk-zero", 0);
        assert!(!writing_path(tmp.path(), "bk-zero").exists(), "delta=0 不应写脏文件");
        record_writing(tmp.path(), "bk-zero", 1);
        assert!(writing_path(tmp.path(), "bk-zero").exists());
        // 再次 0 增量不改变内容
        let before = fs::read_to_string(writing_path(tmp.path(), "bk-zero")).unwrap();
        record_writing(tmp.path(), "bk-zero", 0);
        let after = fs::read_to_string(writing_path(tmp.path(), "bk-zero")).unwrap();
        assert_eq!(before, after);
    }

    /* ----- v2.3（N3）：EPUB 导出 ----- */

    #[test]
    fn test_escape_html_and_chapter_xhtml() {
        assert_eq!(escape_html("a<b>&\"'"), "a&lt;b&gt;&amp;&quot;&apos;");
        let x = chapter_xhtml("第一章 & 测试", "正文第一段。\n\n正文第二段。");
        assert!(x.contains("<h2>第一章 &amp; 测试</h2>"), "标题应转义：{x}");
        assert!(x.contains("<p>正文第一段。</p>"));
        assert!(x.contains("<p>正文第二段。</p>"));
        assert!(x.contains("xmlns=\"http://www.w3.org/1999/xhtml\""), "应为合法 XHTML");
        // 空行与纯空白行不产生空段落
        let x2 = chapter_xhtml("章", "段落一。\n\n   \n段落二。");
        assert_eq!(x2.matches("<p>").count(), 2);
    }

    #[test]
    fn test_export_epub_core_produces_zip_file() {
        let tmp = TempDir::new("epub");
        let book = "ex-epub";
        fs::create_dir_all(books_dir(tmp.path()).join(book).join("chapters")).unwrap();
        let mut story = sample_story(book);
        story.volumes[0].chapters.push(ChapterMeta { id: "ch-2".into(), title: "第二章".into(), ..Default::default() });
        save_story_to(tmp.path(), &mut story).unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-1"), "第一章正文\n\n第二段。").unwrap();
        fs::write(chapter_file(tmp.path(), book, "ch-2"), "第二章正文").unwrap();
        let out = tmp.path().join("out.epub");
        let res = export_epub_core(tmp.path(), book, out.to_str().unwrap());
        assert!(res.is_ok(), "EPUB 导出失败：{res:?}");
        let bytes = fs::read(&out).unwrap();
        // ZIP/EPUB 魔数：PK\x03\x04
        assert_eq!(&bytes[..4], b"PK\x03\x04", "EPUB 本质是 ZIP，应以 PK 头开始");
        assert!(bytes.len() > 200, "导出文件不应为空壳：{} bytes", bytes.len());
        // 空书拒绝导出
        let empty_book = "ex-epub-empty";
        book_root(tmp.path(), empty_book);
        let mut empty = sample_story(empty_book);
        empty.volumes[0].chapters.clear();
        save_story_to(tmp.path(), &mut empty).unwrap();
        let out2 = tmp.path().join("out2.epub");
        let err = export_epub_core(tmp.path(), empty_book, out2.to_str().unwrap()).unwrap_err();
        assert!(err.contains("没有可导出的章节"), "实际：{err}");
    }

    /* ---------- v2.4 风格卡 CRUD ---------- */

    fn sample_card(name: &str) -> crate::types::StyleCard {
        crate::types::StyleCard {
            id: String::new(),
            name: name.into(),
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
            kind: "style".into(),
            source: crate::types::StyleCardSource { chars: 8000, batches: 1 },
            structure: "结构".into(),
            hooks: "钩子".into(),
            characters: "人物".into(),
            prose: "文笔".into(),
            samples: vec!["样章".into()],
            ..Default::default()
        }
    }

    #[test]
    fn test_stylecard_crud_roundtrip_and_id_generation() {
        let tmp = TempDir::new("stylecard");
        let book = "sc-book";
        book_root(tmp.path(), book); // 确保 novels/<book>/ 目录存在
        save_story_to(tmp.path(), &mut sample_story(book)).unwrap();

        // 新建：id 由 Rust 生成，sc_ 前缀
        let saved = save_stylecard_core(tmp.path(), book, sample_card("卡一")).unwrap();
        assert!(saved.id.starts_with("sc_"), "应生成 sc_ 前缀 id：{}", saved.id);
        assert!(is_valid_stylecard_id(&saved.id));

        // 列表可读回
        let list = list_stylecards_core(tmp.path(), book).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, saved.id);
        assert_eq!(list[0].samples, vec!["样章".to_string()]);

        // 更新：同 id 覆盖，不新增文件
        let mut updated = saved.clone();
        updated.name = "改名".into();
        let saved2 = save_stylecard_core(tmp.path(), book, updated).unwrap();
        let list = list_stylecards_core(tmp.path(), book).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "改名");
        assert_eq!(saved2.id, saved.id, "更新时 id 应保持不变");
    }

    #[test]
    fn test_stylecard_rejects_bad_book_id_and_card_id() {
        let tmp = TempDir::new("stylecard-bad");
        // 目录穿越的 book_id
        assert!(save_stylecard_core(tmp.path(), "../evil", sample_card("x")).is_err());
        assert!(list_stylecards_core(tmp.path(), "..").is_err());
        // 伪装 id / 缺前缀
        let mut card = sample_card("x");
        card.id = "../evil".into();
        assert!(save_stylecard_core(tmp.path(), "b", card.clone()).is_err());
        card.id = "not-sc".into();
        assert!(save_stylecard_core(tmp.path(), "b", card).is_err());
        // 非法 id 的删除也被拒绝
        assert!(delete_stylecard_core(tmp.path(), "b", "../evil.json").is_err());
    }

    #[test]
    fn test_stylecard_delete_is_idempotent_and_empty_name_rejected() {
        let tmp = TempDir::new("stylecard-del");
        let book = "sc-book";
        let mut card = sample_card("卡");
        card.id = format!("sc_{}", Uuid::new_v4().simple());
        save_stylecard_core(tmp.path(), book, card.clone()).unwrap();
        assert!(delete_stylecard_core(tmp.path(), book, &card.id).is_ok());
        // 再删一次：幂等
        assert!(delete_stylecard_core(tmp.path(), book, &card.id).is_ok());
        assert!(list_stylecards_core(tmp.path(), book).unwrap().is_empty());

        // 空名称拒绝
        let mut blank = sample_card("  ");
        blank.id = format!("sc_{}", Uuid::new_v4().simple());
        let err = save_stylecard_core(tmp.path(), book, blank).unwrap_err();
        assert!(err.contains("名称不能为空"), "实际：{err}");
    }

    /* ---------- v4.5 全局文风库 ---------- */

    #[test]
    fn test_style_library_crud_and_load_any_prefers_global() {
        let tmp = TempDir::new("style-lib");
        let dir = tmp.path();

        // 新建：id 由 Rust 生成、sc_ 前缀
        let saved = save_style_library_core(dir, sample_card("全局卡")).unwrap();
        assert!(saved.id.starts_with("sc_"));
        assert_eq!(list_style_library_core(dir).unwrap().len(), 1);

        // 更新：同 id 覆盖
        let mut updated = saved.clone();
        updated.name = "改名卡".into();
        save_style_library_core(dir, updated).unwrap();
        let list = list_style_library_core(dir).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "改名卡");

        // 统一读取：全局优先
        assert_eq!(load_stylecard_any(dir, "", &saved.id).unwrap().name, "改名卡");
        assert!(load_stylecard_any(dir, "no-book", &saved.id).is_some(), "无书也应能读到全局卡");

        // 同名同 id 同时存在书内与全局 → 全局优先
        let mut book_card = sample_card("书内卡");
        book_card.id = saved.id.clone();
        save_stylecard_core(dir, "b1", book_card).unwrap();
        assert_eq!(load_stylecard_any(dir, "b1", &saved.id).unwrap().name, "改名卡");

        // 删除幂等；非法 id 拒绝（书内同 id 副本一并清理，不能回退复活）
        assert!(delete_style_library_core(dir, &saved.id).is_ok());
        assert!(delete_style_library_core(dir, &saved.id).is_ok());
        assert!(load_stylecard_any(dir, "b1", &saved.id).is_none(), "删除后书内旧副本不得回退复活");
        assert!(list_style_library_core(dir).unwrap().is_empty());
        assert!(delete_style_library_core(dir, "../evil").is_err());
        assert!(save_style_library_core(dir, sample_card("  ")).is_err());
    }

    #[test]
    fn test_migrate_stylecards_to_library_is_idempotent() {
        let tmp = TempDir::new("style-migrate");
        let dir = tmp.path();
        // 两本书各一张旧卡 + 一本隐藏目录（应跳过）
        let mut c1 = sample_card("甲卡");
        c1.id = format!("sc_{}", Uuid::new_v4().simple());
        let mut c2 = sample_card("乙卡");
        c2.id = format!("sc_{}", Uuid::new_v4().simple());
        save_stylecard_core(dir, "book-a", c1.clone()).unwrap();
        save_stylecard_core(dir, "book-b", c2.clone()).unwrap();
        // 隐藏目录（valid_book_id 拒绝，手工落盘模拟崩溃残留）应跳过
        let mut hidden = sample_card("隐藏卡");
        hidden.id = format!("sc_{}", Uuid::new_v4().simple());
        let hidden_dir = books_dir(dir).join(".hidden").join("stylecards");
        fs::create_dir_all(&hidden_dir).unwrap();
        fs::write(hidden_dir.join(format!("{}.json", hidden.id)), serde_json::to_string(&hidden).unwrap()).unwrap();

        assert_eq!(migrate_stylecards_to_library(dir), 2);
        let ids: Vec<String> = list_style_library_core(dir).unwrap().into_iter().map(|c| c.id).collect();
        assert!(ids.contains(&c1.id) && ids.contains(&c2.id));
        assert!(!ids.contains(&hidden.id), "隐藏目录不迁移");
        // 源文件仍在（保留作后备）
        assert!(stylecard_path(dir, "book-a", &c1.id).exists());
        // 幂等：再次迁移不新增
        assert_eq!(migrate_stylecards_to_library(dir), 0);
        assert_eq!(list_style_library_core(dir).unwrap().len(), 2);
    }

    /* ---------- v2.5 改稿计划 CRUD ---------- */

    fn sample_plan(instruction: &str) -> crate::types::RevisionPlan {
        crate::types::RevisionPlan {
            id: String::new(),
            created_at: Utc::now().to_rfc3339(),
            instruction: instruction.into(),
            status: crate::types::RP_PLANNED.into(),
            snapshot_taken: false,
            items: vec![crate::types::RevisionItem {
                chapter_id: "c1".into(),
                chapter_idx: 1,
                title: "开端".into(),
                impact: "high".into(),
                notes: "重写开场".into(),
                state: crate::types::RI_PLANNED.into(),
            }],
        }
    }

    #[test]
    fn test_revision_crud_roundtrip_and_id_generation() {
        let tmp = TempDir::new("revision");
        let book = "rev-book";
        book_root(tmp.path(), book);
        save_story_to(tmp.path(), &mut sample_story(book)).unwrap();

        // 新建：id 由 Rust 生成，rev_ 前缀
        let saved = save_revision_core(tmp.path(), book, sample_plan("主线统一")).unwrap();
        assert!(saved.id.starts_with("rev_"), "应生成 rev_ 前缀 id：{}", saved.id);
        assert!(is_valid_revision_id(&saved.id));

        // load 单份 + 列表
        let loaded = load_revision_core(tmp.path(), book, &saved.id).unwrap();
        assert_eq!(loaded.instruction, "主线统一");
        let list = list_revisions_core(tmp.path(), book).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, saved.id);

        // 更新：同 id 覆盖不新增文件
        let mut updated = saved.clone();
        updated.status = crate::types::RP_PAUSED.into();
        updated.snapshot_taken = true;
        let saved2 = save_revision_core(tmp.path(), book, updated).unwrap();
        let list = list_revisions_core(tmp.path(), book).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].status, "paused");
        assert!(list[0].snapshot_taken);
        assert_eq!(saved2.id, saved.id);
    }

    #[test]
    fn test_revision_rejects_bad_ids_and_empty_instruction() {
        let tmp = TempDir::new("revision-bad");
        // 目录穿越的 book_id
        assert!(save_revision_core(tmp.path(), "../evil", sample_plan("x")).is_err());
        assert!(list_revisions_core(tmp.path(), "..").is_err());
        // 伪装 id / 缺前缀
        let mut plan = sample_plan("x");
        plan.id = "../evil".into();
        assert!(save_revision_core(tmp.path(), "b", plan.clone()).is_err());
        plan.id = "not-rev".into();
        assert!(save_revision_core(tmp.path(), "b", plan).is_err());
        // 非法 id 删除被拒绝
        assert!(delete_revision_core(tmp.path(), "b", "evil.json").is_err());
        // 空指令拒绝
        let blank = sample_plan("  ");
        let err = save_revision_core(tmp.path(), "b", blank).unwrap_err();
        assert!(err.contains("指令不能为空"), "实际：{err}");
    }

    #[test]
    fn test_revision_delete_is_idempotent_and_invalid_ids_unreadable() {
        let tmp = TempDir::new("revision-del");
        let book = "rev-book";
        let mut plan = sample_plan("i");
        plan.id = format!("rev_{}{}", Utc::now().timestamp_millis(), Uuid::new_v4().simple());
        save_revision_core(tmp.path(), book, plan.clone()).unwrap();
        assert!(delete_revision_core(tmp.path(), book, &plan.id).is_ok());
        assert!(delete_revision_core(tmp.path(), book, &plan.id).is_ok(), "重复删除幂等");
        assert!(load_revision_core(tmp.path(), book, &plan.id).is_none());
        assert!(list_revisions_core(tmp.path(), book).unwrap().is_empty());
    }

    /* ----- v2.9.3：整对象保存的字段保护 ----- */

    fn outline_item(id: &str, title: &str, summary: &str, chapter_id: Option<&str>) -> crate::types::OutlineItem {
        crate::types::OutlineItem {
            id: id.into(),
            title: title.into(),
            summary: summary.into(),
            chapter_id: chapter_id.map(|s| s.to_string()),
            hook_type: None,
            tension_target: None,
        }
    }

    #[test]
    fn test_merge_pipeline_owned_fields_keeps_disk_state() {
        // 磁盘：流水线已写回 chapterId / 字数 / 剧情档案 / 记忆，并新建了 ch2
        let mut disk = Story::default();
        disk.outline = vec![outline_item("o1", "第一章", "磁盘要点", Some("ch1"))];
        disk.volumes = vec![Volume {
            id: "v1".into(),
            title: "第一卷".into(),
            chapters: vec![
                ChapterMeta { id: "ch1".into(), title: "第一章".into(), word_count: 2500, summary: Some("剧情档案".into()), ..Default::default() },
                ChapterMeta { id: "ch2".into(), title: "第二章".into(), word_count: 0, ..Default::default() },
            ],
            ..Default::default()
        }];
        disk.memory.scene_summaries = vec![crate::types::MemoryEntry { key: "ch1".into(), text: "第一章摘要".into() }];
        // v4.1：关系由关系命令直接写盘，前端旧快照不含它
        disk.character_relations = vec![CharacterRelation {
            id: "rel-1".into(),
            from: "林惊尘".into(),
            to: "苏晚".into(),
            kind: "盟友".into(),
            note: "同门".into(),
            created_at: "2026-12-07T00:00:00Z".into(),
        }];

        // 前端旧快照：没有 chapterId、字数为 0、只有 ch1，但书名/要点是用户手改的
        let mut incoming = Story::default();
        incoming.outline = vec![outline_item("o1", "第一章（改名）", "手改要点", None)];
        incoming.volumes = vec![Volume {
            id: "v1".into(),
            title: "第一卷（改名）".into(),
            chapters: vec![ChapterMeta { id: "ch1".into(), title: "第一章（改名）".into(), word_count: 0, ..Default::default() }],
            ..Default::default()
        }];

        merge_pipeline_owned_fields(&disk, &mut incoming);

        assert_eq!(incoming.outline[0].chapter_id.as_deref(), Some("ch1"), "章节关联以磁盘为准");
        assert_eq!(incoming.outline[0].title, "第一章（改名）", "人写字段保留前端");
        assert_eq!(incoming.outline[0].summary, "手改要点");
        assert_eq!(incoming.volumes[0].chapters[0].word_count, 2500, "字数以磁盘为准");
        assert_eq!(incoming.volumes[0].chapters[0].title, "第一章（改名）");
        assert!(incoming.volumes[0].chapters.iter().any(|c| c.id == "ch2"), "磁盘新增章节不被旧快照删掉");
        assert_eq!(incoming.memory.scene_summaries.len(), 1, "记忆以磁盘为准");
        assert_eq!(incoming.character_relations.len(), 1, "人物关系以磁盘为准，不被旧快照清空");
        assert_eq!(incoming.character_relations[0].id, "rel-1");
        assert_eq!(incoming.volumes[0].title, "第一卷（改名）", "卷名保留前端");
    }

    #[test]
    fn test_valid_book_id_rejects_windows_hazards() {
        assert!(valid_book_id("673534ac-e05c-490d-930a-459e6b37e885").is_ok(), "正常 uuid");
        for bad in ["", "a/b", "a\\b", "..", "C:evil", ".hidden", "trail.", "CON", "nul", "a\u{0}b"] {
            assert!(valid_book_id(bad).is_err(), "{bad:?} 应拒绝");
        }
    }

    /* ----- v2.9.7：正确性收尾 ----- */

    /// 损坏 JSON 文件读取时保留现场（改名 .corrupt-*），再回落
    #[test]
    fn test_read_json_salvage_keeps_corrupt_file() {
        let tmp = TempDir::new("salvage");
        let p = tmp.path().join("usage.json");
        fs::write(&p, b"{ this is not json").unwrap();
        let got: Option<crate::types::UsageFile> = read_json_salvage(&p);
        assert!(got.is_none(), "损坏文件返回 None");
        assert!(!p.exists(), "原损坏文件已被移走");
        let kept: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("corrupt-"))
            .collect();
        assert_eq!(kept.len(), 1, "保留一份 .corrupt-* 现场供用户找回");
        // 正常文件原样解析
        fs::write(&p, b"{\"entries\":[]}").unwrap();
        let ok: Option<crate::types::UsageFile> = read_json_salvage(&p);
        assert!(ok.is_some());
        assert!(p.exists(), "正常文件不被移动");
        // 不存在 → None
        assert!((read_json_salvage::<crate::types::UsageFile>(&tmp.path().join("nope.json"))).is_none());
    }

    /// 删章后：指向被删章的引用失效，其余引用按 chapter_id 重算序号
    #[test]
    fn test_delete_chapter_recomputes_refs_from_ids() {
        let mut story = Story {
            id: "b".into(),
            volumes: vec![crate::types::Volume {
                id: "v1".into(),
                title: "卷".into(),
                chapters: ["c1", "c2", "c3", "c4", "c5"]
                    .iter()
                    .map(|id| crate::types::ChapterMeta { id: id.to_string(), ..Default::default() })
                    .collect(),
                outline: String::new(),
            }],
            ..Default::default()
        };
        story.foreshadows = vec![
            ForeshadowItem {
                id: "f1".into(),
                title: "钥匙".into(),
                plant_chapter: 2,
                plant_chapter_id: "c2".into(),
                status: "planted".into(),
                due_chapter: Some(5),
                due_chapter_id: Some("c5".into()),
                ..Default::default()
            },
            ForeshadowItem {
                id: "f2".into(),
                title: "照片".into(),
                plant_chapter: 5,
                plant_chapter_id: "c5".into(),
                status: "planted".into(),
                due_chapter: Some(5),
                due_chapter_id: Some("c5".into()),
                resolved_chapter: Some(4),
                resolved_chapter_id: Some("c4".into()),
                ..Default::default()
            },
            ForeshadowItem {
                id: "f3".into(),
                title: "旧物".into(),
                plant_chapter: 1,
                plant_chapter_id: "c1".into(),
                status: "resolved".into(),
                due_chapter: Some(1),
                due_chapter_id: Some("c1".into()),
                resolved_chapter: Some(1),
                resolved_chapter_id: Some("c1".into()),
                ..Default::default()
            },
        ];
        story.character_states = vec![crate::types::CharacterState {
            name: "林".into(),
            updated_chapter: 7, // → 6
            ..Default::default()
        }];
        story.volumes[0].chapters.retain(|c| c.id != "c2");
        detach_chapter_refs(&mut story, "c2");
        shift_character_updates(&mut story, 2);
        sync_chapter_refs(&mut story);
        let f = &story.foreshadows;
        assert_eq!(f[0].status, crate::types::FS_PENDING, "埋设章被删 → 待确认");
        assert_eq!((f[0].plant_chapter, f[0].plant_chapter_id.as_str()), (0, ""), "失效引用清空");
        assert_eq!((f[0].due_chapter, f[0].due_chapter_id.as_deref()), (Some(4), Some("c5")), "c5 前移一位");
        assert_eq!((f[1].plant_chapter, f[1].due_chapter, f[1].resolved_chapter), (4, Some(4), Some(3)));
        assert_eq!((f[2].plant_chapter, f[2].due_chapter, f[2].resolved_chapter), (1, Some(1), Some(1)));
        assert_eq!(story.character_states[0].updated_chapter, 6);
    }

    /// list_books 以目录名为 id（缺 id 的旧书不再变成 "unknown" 幽灵）
    #[test]
    fn test_load_story_backfills_id_from_directory() {
        let tmp = TempDir::new("id-fill");
        let book_dir = books_dir(tmp.path()).join("book-xyz");
        fs::create_dir_all(&book_dir).unwrap();
        fs::write(book_dir.join("story.json"), r#"{"title":"旧书"}"#).unwrap();
        let story = load_story_from(tmp.path(), "book-xyz").unwrap();
        assert_eq!(story.id, "book-xyz", "id 以目录名回填，不再是 unknown");
    }

    /* ----- v4.1.1：可更改的数据目录 ----- */

    /// 切换目录时复制数据，跳过 debug 下的 WebView2 缓存
    #[test]
    fn test_copy_data_dir_copies_books_and_skips_webview_cache() {
        let src = TempDir::new("datadir-src");
        let dst = TempDir::new("datadir-dst");
        fs::write(src.path().join("config.json"), b"{}").unwrap();
        let book_dir = books_dir(src.path()).join("book-1");
        fs::create_dir_all(&book_dir).unwrap();
        fs::write(book_dir.join("story.json"), b"{\"id\":\"book-1\"}").unwrap();
        fs::create_dir_all(src.path().join("appdata").join("cache")).unwrap();
        fs::write(src.path().join("appdata").join("cache").join("x.bin"), b"cache").unwrap();

        copy_data_dir(src.path(), dst.path()).unwrap();

        assert!(dst.path().join("config.json").exists(), "配置文件应复制");
        assert!(dst.path().join("novels/book-1/story.json").exists(), "书籍应复制");
        assert!(!dst.path().join("appdata").exists(), "WebView2 缓存不应复制");
    }

    /// 自定义数据目录指针可写入并读回（release 启动时据此恢复目录）
    #[test]
    fn test_data_dir_pointer_roundtrip() {
        let tmp = TempDir::new("datadir-pointer");
        assert!(read_data_dir_pointer(tmp.path()).is_none(), "无指针时返回 None");
        let custom = tmp.path().join("custom-data");
        fs::write(data_dir_pointer(tmp.path()), custom.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(read_data_dir_pointer(tmp.path()), Some(custom));
    }
}
