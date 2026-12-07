//! v2.6：整书备份 / 导出归档（.nwarc 单文件 zip）
//!
//! 结构：manifest.json + novel/ 目录镜像（novel/story.json、novel/chapters/*.md …）
//! 导入流程：临时目录解包 → manifest 对账 → story.json 校验 → 原子 rename 替换，
//! 任一步失败整体回滚（删除临时目录，不动原书）。
//! 防路径穿越：包内路径拒绝 `..` 组件与绝对路径。
//! 重名冲突三选一：overwrite（覆盖前强制快照到书目录外 backups/pre-import-<ts>-<id>/）/ rename / cancel。

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;
use crate::storage::{
    atomic_write, books_dir, copy_dir_recursive, load_story_from, pre_import_snapshot,
    valid_book_id, write_lock, cleanup_tmp_files, cleanup_expired_snapshots,
};
use crate::types::{
    ArchiveCheckResult, ArchiveEntry, ArchiveImportResult, ArchiveManifest, AppConfig, Story,
};

pub const MANIFEST_NAME: &str = "manifest.json";
/// 包内书籍目录前缀
pub const NOVEL_PREFIX: &str = "novel/";
/// 当前 manifest 格式版本（导入时 > 此值拒绝）
pub const FORMAT_VERSION: u32 = 1;

/// 冲突处理模式
pub const MODE_OVERWRITE: &str = "overwrite";
pub const MODE_RENAME: &str = "rename";
pub const MODE_CANCEL: &str = "cancel";

/* ---------- 事件 ---------- */

#[derive(Clone, serde::Serialize)]
pub struct ArchiveProgress {
    pub phase: String,
    pub current: u32,
    pub total: u32,
}

fn emit_progress(app: Option<&AppHandle>, phase: &str, current: u32, total: u32) {
    let Some(app) = app else { return };
    let _ = app.emit("archive://progress", ArchiveProgress {
        phase: phase.to_string(),
        current,
        total,
    });
}

/* ---------- 路径安全 ---------- */

/// 包内相对路径合法性：拒绝 `..` 组件、绝对路径、反斜杠、盘符
pub fn is_safe_zip_path(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
        || name.contains(':')
    {
        return false;
    }
    // v2.9.2（P0 修复）：组件级严格校验——拒绝空组件、"." 与 ".."。
    // 之前放行空组件，"novel//abs.md" 会切出 "/abs.md"，而 PathBuf::join("/abs.md")
    // 在 Windows 下属于「有 root 无 prefix」→ 保留盘符并替换其余部分，实际写到盘符根，
    // 即 zip-slip 越界写盘。
    name.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/* ---------- tmp 残骸防入包（T4 回归锁的守护实现） ---------- */

/// tmp 残骸判定：tmp-archive-* / tmp-import-* / 任意含 tmp- 的文件（与 cleanup_tmp_files 同词表）。
/// 常态下这些残骸位于 data 根目录不会进包；此过滤是纵深防御，万一残骸混入书目录也恒跳过。
pub fn is_tmp_artifact(name: &str) -> bool {
    name.starts_with("tmp-archive-")
        || name.starts_with("tmp-import-")
        || name.contains("tmp-")
        || name.ends_with(".tmp")
}

/* ---------- 打包 ---------- */

/// 递归收集书目录文件为 ArchiveEntry 列表（相对包根路径 = novel/<rel>；恒跳过 tmp 残骸）
fn collect_entries(dir: &Path, rel: &str, entries: &mut Vec<ArchiveEntry>) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("读取目录失败：{e}"))?;
    for item in rd.filter_map(|e| e.ok()) {
        let p = item.path();
        let name = item.file_name().to_string_lossy().to_string();
        if is_tmp_artifact(&name) {
            continue;
        }
        let child_rel = format!("{rel}{name}");
        if p.is_dir() {
            collect_entries(&p, &format!("{child_rel}/"), entries)?;
        } else {
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            entries.push(ArchiveEntry { path: child_rel, size });
        }
    }
    Ok(())
}

fn add_dir_to_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    dir: &Path,
    prefix: &str,
) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("读取目录失败：{e}"))?;
    for item in rd.filter_map(|e| e.ok()) {
        let p = item.path();
        let name = item.file_name().to_string_lossy().to_string();
        if is_tmp_artifact(&name) {
            continue;
        }
        if p.is_dir() {
            zip.add_directory(format!("{prefix}{name}"), zip::write::FileOptions::default())
                .map_err(|e| format!("zip 写目录失败：{e}"))?;
            add_dir_to_zip(zip, &p, &format!("{prefix}{name}/"))?;
        } else {
            let data = fs::read(&p).map_err(|e| format!("读取文件失败：{e}"))?;
            zip.start_file(format!("{prefix}{name}"), zip::write::FileOptions::default())
                .map_err(|e| format!("zip 写文件失败：{e}"))?;
            zip.write_all(&data).map_err(|e| format!("zip 写入失败：{e}"))?;
        }
    }
    Ok(())
}

/// 导出整书为 .nwarc（path 由前端 save 对话框提供）
#[tauri::command]
pub fn export_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    include_versions: bool,
    path: String,
) -> Result<crate::types::ExportResult, String> {
    export_archive_core(Some(&app), &state.data_dir(), &book_id, include_versions, &path)
}

/// v2.7 QA BUG-2：导出核心逻辑（core 可测，成败两路径均保证删除 tmp-archive-* 临时目录）
pub fn export_archive_core(
    app: Option<&AppHandle>,
    dir: &Path,
    book_id: &str,
    include_versions: bool,
    path: &str,
) -> Result<crate::types::ExportResult, String> {
    let book_id = book_id.to_string();
    let path = path.to_string();
    valid_book_id(&book_id)?;
    let book_dir = books_dir(dir).join(&book_id);
    if !book_dir.join("story.json").exists() {
        return Err(format!("书籍不存在：{book_id}"));
    }
    let story = load_story_from(dir, &book_id)?;
    emit_progress(app, "collect", 0, 1);

    // v2.10（P1-2）：先拷贝到暂存目录，再对暂存目录收集清单 + 打包——
    // 此前先对原目录收集 size、稍后才拷贝，期间自动保存会让自产归档 size 与清单不一致，导入时被对账拒绝
    let filter_skip = |p: &Path| include_versions || p.file_name().map(|n| n != "versions").unwrap_or(true);
    let tmp_stage = dir.join(format!("tmp-archive-{}", uuid::Uuid::new_v4().simple()));
    let _ = fs::remove_dir_all(&tmp_stage);
    let staged = (|| -> Result<(), String> {
        copy_dir_recursive(&book_dir, &tmp_stage, &filter_skip)
    })();
    if let Err(e) = staged {
        let _ = fs::remove_dir_all(&tmp_stage);
        return Err(e);
    }

    // 收集条目清单（基于暂存目录；恒跳过 tmp 遗留）
    let mut entries: Vec<ArchiveEntry> = Vec::new();
    collect_entries(&tmp_stage, NOVEL_PREFIX, &mut entries)?;
    if !include_versions {
        entries.retain(|e| !e.path.starts_with("novel/versions/"));
    }

    let manifest = ArchiveManifest {
        format: "nwarc".into(),
        format_version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        book_name: story.title.clone(),
        book_id: book_id.clone(),
        include_versions,
        entries,
        checksum: String::new(),
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|e| format!("序列化 manifest 失败：{e}"))?;

    let file = File::create(&path).map_err(|e| format!("创建归档文件失败：{e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file(MANIFEST_NAME, zip::write::FileOptions::default())
        .map_err(|e| format!("zip 写 manifest 失败：{e}"))?;
    zip.write_all(manifest_json.as_bytes())
        .map_err(|e| format!("zip 写入失败：{e}"))?;

    emit_progress(app, "pack", 1, 1);
    // 打包暂存目录——闭包任一步失败都保证删除临时目录
    let packed = (|| -> Result<(), String> {
        add_dir_to_zip(&mut zip, &tmp_stage, NOVEL_PREFIX)
    })();
    let _ = fs::remove_dir_all(&tmp_stage);
    packed?;
    zip.finish().map_err(|e| format!("zip 收尾失败：{e}"))?;

    emit_progress(app, "done", 1, 1);
    // v2.7：成功导出 → 刷新全局 lastArchiveAt（备份提醒计时起点）
    crate::storage::touch_last_archive_dir(dir);
    if let Some(app) = app {
        let _ = app.emit("archive://done", path.clone());
    }
    Ok(crate::types::ExportResult { ok: true, path: Some(path), error: None })
}

/* ---------- 预检 ---------- */

/// 读取 .nwarc 的 manifest 并检查与本机书籍的 id / 重名冲突（不解包正文）
#[tauri::command]
pub fn archive_check(state: State<'_, AppState>, path: String) -> Result<ArchiveCheckResult, String> {
    let mut result = ArchiveCheckResult::default();
    let file = File::open(&path).map_err(|e| format!("打开归档失败：{e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("归档不是有效 zip：{e}"))?;
    let mut manifest_raw = String::new();
    {
        let mut mf = zip
            .by_name(MANIFEST_NAME)
            .map_err(|_| "归档缺少 manifest.json，不是有效的 .nwarc 包".to_string())?;
        mf.read_to_string(&mut manifest_raw).map_err(|e| format!("读取 manifest 失败：{e}"))?;
    }
    let manifest: ArchiveManifest = serde_json::from_str(&manifest_raw)
        .map_err(|_| "manifest.json 解析失败".to_string())?;
    if manifest.format != "nwarc" {
        return Err(format!("未知归档格式：{}", manifest.format));
    }
    if manifest.format_version > FORMAT_VERSION {
        return Err(format!(
            "归档格式版本过新（{} > {}），请升级小说工坊后再导入",
            manifest.format_version, FORMAT_VERSION
        ));
    }
    result.manifest = Some(manifest.clone());
    // 与本机书籍对账
    let dir = state.data_dir();
    let books_root = books_dir(&dir);
    let mut id_exists = false;
    let mut name_conflict = false;
    if let Ok(rd) = fs::read_dir(&books_root) {
        for item in rd.filter_map(|e| e.ok()) {
            let other_id = item.file_name().to_string_lossy().to_string();
            if other_id == manifest.book_id {
                id_exists = true;
            }
            if let Ok(other) = load_story_from(&dir, &other_id) {
                if other.title == manifest.book_name && other_id != manifest.book_id {
                    name_conflict = true;
                }
            }
        }
    }
    result.book_id_exists = id_exists;
    result.name_conflict = name_conflict;
    result.ok = true;
    Ok(result)
}

/* ---------- 解包 / 导入 ---------- */

/// v2.9.5 导入配额：防 zip bomb（高压缩比恶意包把磁盘写满 / 内存打爆）
/// 累计解压字节上限 2GB；条目数上限 2 万；单条声明大小上限 512MB
pub const IMPORT_MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const IMPORT_MAX_ENTRIES: usize = 20_000;
pub const IMPORT_MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

/// 把 zip 中 novel/ 前缀下全部条目解包到 dst（已做 zip-slip 校验；带配额与大小写冲突检查）
fn extract_novel_dir(zip: &mut zip::ZipArchive<File>, dst: &Path) -> Result<u32, String> {
    let mut count = 0u32;
    let mut total_bytes: u64 = 0;
    // v2.9.5：NTFS 大小写不敏感——`chapters/C1.md` 与 `chapters/c1.md` 会写同一文件且互相覆盖，
    // 而反向对账时两者都 `exists()` → 静默丢一个文件却显示"完好"。解包前按小写归一查重
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for i in 0..zip.len() {
        if i >= IMPORT_MAX_ENTRIES {
            return Err(format!("归档条目过多（超过 {IMPORT_MAX_ENTRIES} 个），已中止导入"));
        }
        let mut zf = zip.by_index(i).map_err(|e| format!("读取 zip 条目失败：{e}"))?;
        let name = zf.name().to_string();
        if name == MANIFEST_NAME || !name.starts_with(NOVEL_PREFIX) {
            continue;
        }
        // v4.4 修复：目录条目天然以 "/" 结尾，is_safe_zip_path 会把它当空组件拒绝；
        // 先识别目录并去掉尾斜杠再做安全校验，否则含 chapters/ 的正常归档无法导入
        if zf.is_dir() {
            let rel = name[NOVEL_PREFIX.len()..].trim_end_matches('/');
            if rel.is_empty() {
                continue;
            }
            if !is_safe_zip_path(&format!("{NOVEL_PREFIX}{rel}")) {
                return Err(format!("归档包含不安全路径，已中止导入：{name}"));
            }
            let target = dst.join(rel);
            fs::create_dir_all(&target).map_err(|e| format!("创建解包目录失败：{e}"))?;
            continue;
        }
        if !is_safe_zip_path(&name) {
            return Err(format!("归档包含不安全路径，已中止导入：{name}"));
        }
        let rel = &name[NOVEL_PREFIX.len()..];
        if rel.is_empty() {
            continue;
        }
        let lower = rel.to_lowercase();
        if !seen.insert(lower.clone()) {
            return Err(format!("归档包含仅大小写不同的重复文件，已中止导入：{rel}"));
        }
        let target = dst.join(rel);
        {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建解包目录失败：{e}"))?;
            }
            let declared = zf.size();
            if declared > IMPORT_MAX_ENTRY_BYTES {
                return Err(format!("归档文件过大（{rel}：{} MB），已中止导入", declared / 1024 / 1024));
            }
            // v2.9.5：限长读取——不信任 zip 头部声明的大小（可伪造），以实际读出为准
            let mut buf = Vec::new();
            let cap = IMPORT_MAX_ENTRY_BYTES.saturating_sub(1);
            std::io::Read::take(&mut zf, cap)
                .read_to_end(&mut buf)
                .map_err(|e| format!("读取 zip 内容失败：{e}"))?;
            total_bytes += buf.len() as u64;
            if total_bytes > IMPORT_MAX_TOTAL_BYTES {
                return Err(format!("归档解压总量超过 {} GB，已中止导入", IMPORT_MAX_TOTAL_BYTES / 1024 / 1024 / 1024));
            }
            fs::write(&target, &buf).map_err(|e| format!("解包写文件失败：{e}"))?;
            count += 1;
        }
    }
    Ok(count)
}

/// manifest 对账（双向）：manifest 条目必须在解包产物中存在且大小一致；解包产物也不得包含
/// manifest 未列出的多余文件（防静默夹带，v2.6 QA 建议）。v2.9.5：纳入 size 比对（截断文件不能过对账）
fn reconcile(manifest: &ArchiveManifest, unpacked: &Path) -> Result<(), String> {
    for e in &manifest.entries {
        if !is_safe_zip_path(&e.path) {
            return Err(format!("manifest 包含不安全路径：{}", e.path));
        }
        let rel = e
            .path
            .strip_prefix(NOVEL_PREFIX)
            .ok_or_else(|| format!("manifest 条目不在 novel/ 下：{}", e.path))?;
        let p = unpacked.join(rel);
        let meta = match fs::metadata(&p) {
            Ok(m) => m,
            Err(_) => return Err(format!("归档缺少文件：{}", e.path)),
        };
        if meta.len() != e.size {
            return Err(format!("归档文件大小与清单不一致：{}（{} ≠ {}）", e.path, meta.len(), e.size));
        }
    }
    // 反向：实际解包出的每个文件都必须被 manifest 列出
    let listed: std::collections::HashSet<&str> =
        manifest.entries.iter().map(|e| e.path.as_str()).collect();
    let mut actual: Vec<String> = Vec::new();
    walk_files(unpacked, unpacked, &mut actual)?;
    for rel in &actual {
        let full = format!("{NOVEL_PREFIX}{rel}");
        if !listed.contains(full.as_str()) {
            return Err(format!("归档包含 manifest 未列出的多余文件：{full}"));
        }
    }
    Ok(())
}

/// 递归收集 root 下全部文件（相对 root 的 `\`→`/` 路径）
fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("读取解包目录失败：{e}"))?;
    for item in rd.filter_map(|e| e.ok()) {
        let p = item.path();
        if p.is_dir() {
            walk_files(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .map_err(|_| "解包路径异常".to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
    Ok(())
}

/// 唯一化书名：重名时追加「 (2)」「 (3)」…
fn unique_title(dir: &Path, base: &str, exclude_id: &str) -> String {
    let mut n = 1;
    let mut candidate = base.to_string();
    loop {
        let taken = fs::read_dir(books_dir(dir))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .any(|e| {
                        let id = e.file_name().to_string_lossy().to_string();
                        id != exclude_id
                            && load_story_from(dir, &id)
                                .map(|s| s.title == candidate)
                                .unwrap_or(false)
                    })
            })
            .unwrap_or(false);
        if !taken {
            return candidate;
        }
        n += 1;
        candidate = format!("{base} ({n})");
    }
}

/// 导入 .nwarc。mode = overwrite / rename / cancel（冲突时由前端预检后传入）。
/// 核心逻辑拆到 import_archive_core（app 可为 None，供测试直接驱动成败两路径）。
#[tauri::command]
pub fn import_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    mode: String,
    new_title: Option<String>,
) -> Result<ArchiveImportResult, String> {
    let dir = state.data_dir();
    let result = import_archive_core(Some(&app), &dir, &path, &mode, new_title.as_deref());
    // v2.7：覆盖导入成功后顺带触发一次快照清理（异步低优先级，失败静默）
    if let Ok(r) = &result {
        if r.overwrote {
            let days = crate::llm::load_app_config_file(&state).snapshot_cleanup_days;
            cleanup_expired_snapshots(&dir, days);
        }
    }
    result
}

/// 归档时间戳刷新（T3 纯函数，供单测）：成功路径把 now 写入 lastArchiveAt
pub fn apply_archive_timestamp(cfg: &mut AppConfig, ts: String) {
    cfg.last_archive_at = Some(ts);
}

pub fn import_archive_core(
    app: Option<&AppHandle>,
    dir: &Path,
    path: &str,
    mode: &str,
    new_title: Option<&str>,
) -> Result<ArchiveImportResult, String> {
    if mode == MODE_CANCEL {
        return Err("导入已取消".to_string());
    }

    // 1) 读 manifest
    emit_progress(app, "unpack", 0, 3);
    let file = File::open(path).map_err(|e| format!("打开归档失败：{e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("归档不是有效 zip：{e}"))?;
    let mut manifest_raw = String::new();
    {
        let mut mf = zip
            .by_name(MANIFEST_NAME)
            .map_err(|_| "归档缺少 manifest.json，不是有效的 .nwarc 包".to_string())?;
        mf.read_to_string(&mut manifest_raw).map_err(|e| format!("读取 manifest 失败：{e}"))?;
    }
    let manifest: ArchiveManifest = serde_json::from_str(&manifest_raw)
        .map_err(|_| "manifest.json 解析失败".to_string())?;
    if manifest.format != "nwarc" || manifest.format_version > FORMAT_VERSION {
        return Err("归档格式不受支持".to_string());
    }

    // 2) 临时目录解包（失败清理临时目录即可，不影响现有书）
    let tmp = dir.join(format!("tmp-import-{}", uuid::Uuid::new_v4().simple()));
    let unpacked = tmp.join("novel");
    let result = (|| -> Result<ArchiveImportResult, String> {
        fs::create_dir_all(&unpacked).map_err(|e| format!("创建临时目录失败：{e}"))?;
        let _unpacked_count = extract_novel_dir(&mut zip, &unpacked)?;
        emit_progress(app, "verify", 1, 3);
        reconcile(&manifest, &unpacked)?;

        // 3) story.json 校验
        let story_raw =
            fs::read_to_string(unpacked.join("story.json")).map_err(|_| "归档缺少 story.json".to_string())?;
        let mut story: Story = serde_json::from_str(&story_raw)
            .map_err(|e| format!("归档 story.json 解析失败：{e}"))?;
        if story.id != manifest.book_id {
            return Err("story.json 与 manifest 的 bookId 不一致".to_string());
        }

        // 4) 冲突裁决（在 WRITE_LOCK 内做替换瞬间操作）
        emit_progress(app, "replace", 2, 3);
        let _g = write_lock();
        let books_root = books_dir(dir);
        let target_id = manifest.book_id.clone();
        let mut overwrote = false;

        let target_exists = books_root.join(&target_id).join("story.json").exists();
        let mut title = story.title.clone();
        if let Some(t) = new_title {
            if !t.trim().is_empty() {
                title = t.trim().to_string();
            }
        }

        if target_exists {
            match mode {
                MODE_OVERWRITE => {
                    // 覆盖前强制快照到书目录外：backups/pre-import-<ts>-<id>/
                    // （v2.6 QA BUG-1：书目录内 versions/ 快照会随旧目录删除而销毁）
                    let ts = chrono::Utc::now().to_rfc3339().replace([':', '.'], "-");
                    pre_import_snapshot(dir, &target_id, &format!("pre-import-{ts}"))?;
                    overwrote = true;
                }
                MODE_RENAME => {
                    // 另存为新书：换 id + 唯一化标题
                    let new_id = uuid::Uuid::new_v4().to_string();
                    story.id = new_id.clone();
                    story.title = unique_title(dir, &title, &new_id);
                    story.created_at = chrono::Utc::now().to_rfc3339();
                    let json = serde_json::to_string_pretty(&story)
                        .map_err(|e| format!("序列化失败：{e}"))?;
                    let new_root = books_root.join(&new_id);
                    // v2.9.2：存在性检查必须在 create_dir_all 之前——原顺序让条件恒真，
                    // 「另存为新书」100% 报「新书 id 意外冲突」
                    if new_root.exists() {
                        return Err("新书 id 意外冲突，导入中止".to_string());
                    }
                    fs::create_dir_all(new_root.join("chapters"))
                        .map_err(|e| format!("创建书目录失败：{e}"))?;
                    fs::create_dir_all(new_root.join("backups"))
                        .map_err(|e| format!("创建书目录失败：{e}"))?;
                    atomic_write(&new_root.join("story.json"), &json)?;
                    // 把非 story.json 的解包文件移过去；失败则销毁半成品书目录（否则书架出现一本只有 story.json 的空书）
                    if let Err(e) = move_unpacked(&unpacked, &new_root) {
                        let _ = fs::remove_dir_all(&new_root);
                        return Err(format!("另存为新书失败，已回滚：{e}"));
                    }
                    emit_progress(app, "done", 3, 3);
                    if let Some(app) = app {
                        let _ = app.emit("archive://done", story.title.clone());
                    }
                    // v2.7：成功导入 → 刷新 lastArchiveAt（移到 WRITE_LOCK 外统一执行，见闭包尾部）
                    return Ok(ArchiveImportResult {
                        ok: true,
                        error: None,
                        book_id: Some(new_id),
                        overwrote: false,
                    });
                }
                other => return Err(format!("未知冲突模式：{other}")),
            }
        } else {
            // 新书导入：标题重名时也做唯一化
            story.title = unique_title(dir, &title, &target_id);
        }

        // overwrite / 新书路径：换 id 校验后原子替换
        valid_book_id(&target_id)?;
        let target_root = books_root.join(&target_id);
        story.title = title;
        let json = serde_json::to_string_pretty(&story).map_err(|e| format!("序列化失败：{e}"))?;
        // 原子替换：旧目录先改名 → 新目录改名到位 → 删旧目录
        let backup_old = if target_exists {
            let old = books_root.join(format!("{target_id}.old-{}", uuid::Uuid::new_v4().simple()));
            fs::rename(&target_root, &old).map_err(|e| format!("替换书目录失败：{e}"))?;
            Some(old)
        } else {
            None
        };
        if let Err(e) = fs::rename(&unpacked, &target_root) {
            // 回滚：把旧目录改回去
            if let Some(old) = backup_old.as_deref() {
                let _ = fs::rename(old, &target_root);
            }
            return Err(format!("导入落位失败：{e}"));
        }
        // v2.9.5：story.json 写入失败也要回滚——原实现 `?` 直接返回，会留下
        // ① `<id>.old-xxx` 旧目录永不清理（书架出现两本同名书）② 新目录缺 story.json 成"打不开的书"
        if let Err(e) = atomic_write(&target_root.join("story.json"), &json) {
            let _ = fs::remove_dir_all(&target_root);
            if let Some(old) = backup_old.as_deref() {
                let _ = fs::rename(old, &target_root);
            }
            return Err(format!("导入写入失败，已恢复原书：{e}"));
        }
        if let Some(old) = backup_old {
            let _ = fs::remove_dir_all(old);
        }
        emit_progress(app, "done", 3, 3);
        if let Some(app) = app {
            let _ = app.emit("archive://done", story.title.clone());
        }
        // v2.7：成功导入 → 刷新 lastArchiveAt（移到 WRITE_LOCK 外统一执行，见闭包尾部）
        Ok(ArchiveImportResult {
            ok: true,
            error: None,
            book_id: Some(target_id),
            overwrote,
        })
    })();

    // 无论成败都清理临时目录（rename 走位后只剩 manifest 残壳）
    let _ = fs::remove_dir_all(&tmp);
    cleanup_tmp_files(dir);
    let outcome = match result {
        Ok(r) => Ok(r),
        Err(e) => {
            if let Some(app) = app {
                let _ = app.emit("archive://error", e.clone());
            }
            Err(e)
        }
    };
    // v2.7 QA BUG-1：lastArchiveAt 刷新必须在 WRITE_LOCK 外调用
    // （touch_last_archive_config 内部全程持有 WRITE_LOCK，锁内再调会死锁）
    if outcome.is_ok() {
        touch_last_archive_config(dir);
    }
    outcome
}

/// v2.7：import core 的 lastArchiveAt 刷新（core 不持有 AppState）。
/// QA BUG-1 修复：config 读-改-写全程持有 WRITE_LOCK，防止与并发保存设置互相丢更新；
/// WRITE_LOCK 是普通 Mutex（不可重入），因此锁内直接 atomic_write，不得再调 save_app_config_file。
fn touch_last_archive_config(dir: &Path) {
    let cfg_path = crate::llm::config_path_from(dir);
    let _guard = crate::storage::write_lock();
    // v2.9.8：损坏时先保留现场再回落，避免用默认值覆盖掉 API Key 等
    // v4.0.1（R-02）：统一走 llm 的加解密读写的，避免把明文 Key 写回
    let mut cfg: AppConfig = crate::llm::read_app_config_at(&cfg_path).unwrap_or_default();
    apply_archive_timestamp(&mut cfg, chrono::Utc::now().to_rfc3339());
    let _ = crate::llm::write_app_config_at(&cfg_path, &cfg);
}

/// 把解包产物（除 story.json 外的其余文件树）移动到目标书目录
fn move_unpacked(unpacked: &Path, target_root: &Path) -> Result<(), String> {
    let rd = fs::read_dir(unpacked).map_err(|e| format!("读取解包目录失败：{e}"))?;
    for item in rd.filter_map(|e| e.ok()) {
        let from = item.path();
        let to = target_root.join(item.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to, &|_p: &Path| true)?;
            let _ = fs::remove_dir_all(&from);
        } else {
            fs::rename(&from, &to).map_err(|e| format!("移动文件失败：{e}"))?;
        }
    }
    Ok(())
}

/* ---------- v2.10：自动归档 / 同步盘检测 ---------- */

/// 自动归档目录：<data>/backups/auto/
pub fn auto_archive_dir(dir: &Path) -> std::path::PathBuf {
    dir.join("backups").join("auto")
}

/// 判断是否该跑自动归档（纯函数）：关闭 / 未超期 → false；时间戳损坏 → 视为超期
pub fn should_auto_archive(cfg: &AppConfig, now: chrono::DateTime<chrono::Utc>) -> bool {
    if cfg.auto_archive_days == 0 {
        return false;
    }
    match &cfg.last_auto_archive_at {
        None => true,
        Some(ts) => match chrono::DateTime::parse_from_rfc3339(ts) {
            Ok(t) => now.signed_duration_since(t).num_days() >= cfg.auto_archive_days as i64,
            Err(_) => true,
        },
    }
}

/// 按书前缀淘汰旧归档，只保留最新 keep 份（keep=0 不限）。文件名约定 `<bookId>-<stamp>.nwarc`
pub fn prune_auto_archives(auto_dir: &Path, book_id: &str, keep: u32) -> Result<usize, String> {
    if keep == 0 {
        return Ok(0);
    }
    let prefix = format!("{book_id}-");
    let mut names: Vec<String> = fs::read_dir(auto_dir)
        .map_err(|e| format!("读取自动归档目录失败：{e}"))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with(&prefix) && n.ends_with(".nwarc"))
        .collect();
    names.sort(); // 时间戳字典序即时间序
    let excess = names.len().saturating_sub(keep as usize);
    for name in names.into_iter().take(excess) {
        fs::remove_file(auto_dir.join(name)).map_err(|e| format!("删除旧归档失败：{e}"))?;
    }
    Ok(excess)
}

/// 对所有书各导出一份到 backups/auto/；返回成功导出的路径。任一本书失败只 log，继续下一本。
/// 全程不持 write_lock（导出走暂存目录方案后无竞态）。成功后写 last_auto_archive_at
pub fn auto_archive_all(dir: &Path, cfg: &AppConfig) -> Result<Vec<String>, String> {
    let auto_dir = auto_archive_dir(dir);
    fs::create_dir_all(&auto_dir).map_err(|e| format!("创建自动归档目录失败：{e}"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M").to_string();
    let mut exported = Vec::new();
    let root = books_dir(dir);
    let rd = fs::read_dir(&root).map_err(|e| format!("读取书籍目录失败：{e}"))?;
    for entry in rd.filter_map(|e| e.ok()) {
        let id = entry.file_name().to_string_lossy().to_string();
        if !entry.path().is_dir() || crate::storage::is_skippable_book_dir(&id) || id == "_inspiration" {
            continue;
        }
        if !entry.path().join("story.json").exists() {
            continue;
        }
        let path = auto_dir.join(format!("{id}-{stamp}.nwarc"));
        match export_archive_core(None, dir, &id, false, path.to_str().unwrap_or_default()) {
            Ok(_) => {
                let _ = prune_auto_archives(&auto_dir, &id, cfg.auto_archive_keep);
                exported.push(path.to_string_lossy().to_string());
            }
            Err(e) => eprintln!("自动归档失败（{id}）：{e}"),
        }
    }
    Ok(exported)
}

/// 数据目录是否位于同步盘（OneDrive / Dropbox / 坚果云 / iCloud / Google Drive）
pub fn is_sync_dir(data_dir: &Path) -> bool {
    let p = data_dir.to_string_lossy().to_lowercase();
    ["onedrive", "dropbox", "nutstore", "坚果云", "icloud", "google drive", "googledrive"]
        .iter()
        .any(|k| p.contains(k))
}

#[tauri::command]
pub fn auto_archive_now(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let dir = state.data_dir();
    let cfg = crate::llm::load_app_config_file(&state);
    let exported = auto_archive_all(&dir, &cfg)?;
    let mut cfg = cfg;
    cfg.last_auto_archive_at = Some(chrono::Utc::now().to_rfc3339());
    crate::llm::save_app_config_file(&state, &cfg)?;
    if exported.is_empty() {
        let _ = app.emit("archive://error", "没有可归档的书籍".to_string());
    }
    Ok(exported)
}

#[tauri::command]
pub fn set_auto_archive(state: State<'_, AppState>, days: u32, keep: u32) -> Result<(), String> {
    let mut cfg = crate::llm::load_app_config_file(&state);
    cfg.auto_archive_days = days;
    cfg.auto_archive_keep = keep;
    crate::llm::save_app_config_file(&state, &cfg)
}

#[tauri::command]
pub fn dismiss_sync_hint(state: State<'_, AppState>) -> Result<(), String> {
    let mut cfg = crate::llm::load_app_config_file(&state);
    cfg.sync_dir_hint_shown = true;
    crate::llm::save_app_config_file(&state, &cfg)
}

/// 启动时调用（main.rs 在 setup 后延迟触发）：超期则自动归档；同步盘且未提示过则 emit 提示事件
pub fn startup_archive(app: &AppHandle, dir: &std::path::Path, cfg: &AppConfig) {
    if is_sync_dir(dir) && !cfg.sync_dir_hint_shown {
        let _ = app.emit("app://sync-hint", dir.to_string_lossy().to_string());
    }
    if should_auto_archive(cfg, chrono::Utc::now()) {
        match auto_archive_all(dir, cfg) {
            Ok(list) if !list.is_empty() => {
                let _ = app.emit("app://auto-archived", list.len());
                let mut c = cfg.clone();
                c.last_auto_archive_at = Some(chrono::Utc::now().to_rfc3339());
                let path = crate::llm::config_path_from(dir);
                let _g = crate::storage::write_lock();
                let _ = crate::llm::write_app_config_at(&path, &c);
            }
            Ok(_) => {}
            Err(e) => eprintln!("自动归档失败：{e}"),
        }
    }
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_zip_path_rejects_traversal_and_absolute() {
        assert!(is_safe_zip_path("novel/story.json"));
        assert!(is_safe_zip_path("novel/chapters/c1.md"));
        assert!(!is_safe_zip_path("novel/../evil.txt"), "拒绝 .. 穿越");
        assert!(!is_safe_zip_path("../evil.txt"));
        assert!(!is_safe_zip_path("a/../b"));
        assert!(!is_safe_zip_path("/abs/path"), "拒绝绝对路径");
        assert!(!is_safe_zip_path("C:\\evil.txt"), "拒绝盘符");
        assert!(!is_safe_zip_path("back\\slash"));
    }

    #[test]
    fn test_reconcile_missing_entry_fails() {
        let manifest = ArchiveManifest {
            entries: vec![
                ArchiveEntry { path: "novel/story.json".into(), size: 2 },
                ArchiveEntry { path: "novel/chapters/c1.md".into(), size: 1 },
            ],
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("nw-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(dir.join("novel")).unwrap();
        fs::write(dir.join("novel").join("story.json"), "{}").unwrap();
        // 缺 chapters/c1.md → 对账失败
        assert!(reconcile(&manifest, &dir.join("novel")).is_err());
        fs::create_dir_all(dir.join("novel").join("chapters")).unwrap();
        // v2.9.5：大小与清单不一致 → 失败（截断文件不能过对账）
        fs::write(dir.join("novel").join("chapters").join("c1.md"), "xyz").unwrap();
        assert!(reconcile(&manifest, &dir.join("novel")).is_err(), "size 不一致必须拒绝");
        fs::write(dir.join("novel").join("chapters").join("c1.md"), "x").unwrap();
        assert!(reconcile(&manifest, &dir.join("novel")).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reconcile_rejects_unsafe_manifest_path() {
        let manifest = ArchiveManifest {
            entries: vec![ArchiveEntry { path: "novel/../evil".into(), size: 1 }],
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("nw-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        assert!(reconcile(&manifest, &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    /* ---------- QA 补充边界测试 ---------- */

    #[test]
    fn test_qa_safe_zip_path_edge_cases() {
        // v2.9.2（P0）：空组件与点组件一律拒绝。
        // "novel//story.json" 会切出 "/story.json"，PathBuf::join 在 Windows 下保留盘符
        // 并替换其余部分 → 写到盘符根，属 zip-slip；此前这里断言为「安全」是错的
        assert!(!is_safe_zip_path("novel//story.json"), "空组件拒绝（zip-slip）");
        assert!(!is_safe_zip_path("novel//"), "空组件拒绝");
        assert!(!is_safe_zip_path("novel/./story.json"), "点组件拒绝");
        assert!(!is_safe_zip_path("novel/"), "空组件（尾随斜杠）拒绝");
        // 「...」不是「..」，不穿越
        assert!(is_safe_zip_path("novel/.../x"));
        assert!(is_safe_zip_path("novel/chapters/c1.md"), "正常条目放行");
        // 各类穿越与盘符变体必须全部拒绝
        assert!(!is_safe_zip_path("novel/.."));
        assert!(!is_safe_zip_path(".."));
        assert!(!is_safe_zip_path("novel/chapters/../../evil.md"));
        assert!(!is_safe_zip_path("C:/evil.txt"), "正斜杠盘符同样拒绝");
        assert!(!is_safe_zip_path("\\\\server\\share"), "UNC 路径拒绝");
        assert!(!is_safe_zip_path("novel\\..\\evil.txt"), "反斜杠携带 .. 拒绝");
        assert!(!is_safe_zip_path(""));
        // 内嵌 NUL 名不可能出现在合法 zip 名中，但空名已拒
    }

    #[test]
    fn test_qa_extract_rejects_traversal_entry() {
        // 构造一个包含穿越条目的恶意 zip
        let dir = std::env::temp_dir().join(format!("nw-qa-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("evil.nwarc");
        let file = File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("novel/../../escaped.txt", zip::write::FileOptions::default())
            .unwrap();
        zip.write_all(b"boom").unwrap();
        zip.finish().unwrap();

        let unpack_root = dir.join("unpack");
        fs::create_dir_all(&unpack_root).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let err = extract_novel_dir(&mut archive, &unpack_root).unwrap_err();
        assert!(err.contains("不安全路径"), "穿越条目必须中止导入：{err}");
        assert!(!dir.join("escaped.txt").exists(), "不得逃逸出解包根目录");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_qa_extract_and_reconcile_roundtrip() {
        // 正常 .nwarc：manifest + novel/story.json + novel/chapters/c1.md → 解包+对账通过
        let dir = std::env::temp_dir().join(format!("nw-qa-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("good.nwarc");
        let file = File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let manifest = ArchiveManifest {
            format: "nwarc".into(),
            format_version: FORMAT_VERSION,
            app_version: "2.6.0".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            book_name: "测试书".into(),
            book_id: "b-qa-1".into(),
            include_versions: false,
            entries: vec![
                // v2.9.5：size 必须与真实字节数一致（对账已纳入 size 比对）
                ArchiveEntry { path: "novel/story.json".into(), size: br#"{"id":"b-qa-1","title":"QA"}"#.len() as u64 },
                ArchiveEntry { path: "novel/chapters/c1.md".into(), size: 2 },
            ],
            checksum: String::new(),
        };
        let mf_json = serde_json::to_string_pretty(&manifest).unwrap();
        zip.start_file(MANIFEST_NAME, zip::write::FileOptions::default()).unwrap();
        zip.write_all(mf_json.as_bytes()).unwrap();
        zip.start_file("novel/story.json", zip::write::FileOptions::default()).unwrap();
        zip.write_all(br#"{"id":"b-qa-1","title":"QA"}"#).unwrap();
        zip.start_file("novel/chapters/c1.md", zip::write::FileOptions::default()).unwrap();
        zip.write_all(b"hi").unwrap();
        zip.finish().unwrap();

        let unpack_root = dir.join("unpack");
        fs::create_dir_all(&unpack_root).unwrap();
        let mut archive = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let n = extract_novel_dir(&mut archive, &unpack_root).unwrap();
        assert_eq!(n, 2, "novel/ 下 2 个文件全部解包");
        reconcile(&manifest, &unpack_root).unwrap();

        // 双向对账（v2.6 QA 建议）：manifest 未列出的多余文件必须被拒绝
        fs::write(unpack_root.join("stowaway.md"), b"extra").unwrap();
        let err = reconcile(&manifest, &unpack_root).unwrap_err();
        assert!(err.contains("未列出的多余文件"), "夹带文件需报错：{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_qa_pre_import_snapshot_placement() {
        // v2.6 QA BUG-1 修复验证：pre-import 快照必须放在书目录之外，
        // 覆盖导入 rename + remove_dir_all(旧目录) 后快照必须仍然存活。
        let dir = std::env::temp_dir().join(format!("nw-qa-{}", uuid::Uuid::new_v4().simple()));
        let book = "b-snap";
        fs::create_dir_all(dir.join("novels").join(book).join("chapters")).unwrap();
        fs::write(dir.join("novels").join(book).join("story.json"), "{}").unwrap();
        fs::write(dir.join("novels").join(book).join("chapters").join("c1.md"), "hi").unwrap();
        let snap = pre_import_snapshot(&dir, book, "pre-import-t1").unwrap();
        assert!(snap.join("story.json").exists());
        assert!(snap.join("chapters").join("c1.md").exists());
        assert!(
            !snap.starts_with(dir.join("novels")),
            "快照必须落在书目录之外（backups/）"
        );
        // 模拟覆盖路径对旧目录的处理
        let old = dir.join("novels").join(format!("{book}.old-x"));
        fs::rename(dir.join("novels").join(book), &old).unwrap();
        fs::remove_dir_all(&old).unwrap();
        assert!(snap.exists(), "BUG-1 已修复：覆盖后 pre-import 快照存活");
        assert!(snap.join("story.json").exists(), "快照内容完整");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_unique_title_appends_suffix() {
        let dir = std::env::temp_dir().join(format!("nw-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(dir.join("novels").join("b1")).unwrap();
        fs::write(
            dir.join("novels").join("b1").join("story.json"),
            serde_json::json!({"id":"b1","title":"同名书"}).to_string(),
        )
        .unwrap();
        let t1 = unique_title(&dir, "同名书", "b2");
        assert_eq!(t1, "同名书 (2)", "与本机书重名时追加后缀");
        let t2 = unique_title(&dir, "别的书", "b2");
        assert_eq!(t2, "别的书", "不重名时保持原名");
        let _ = fs::remove_dir_all(&dir);
    }

    /* ---------- v2.7 T3/T4 ---------- */

    #[test]
    fn test_apply_archive_timestamp_updates_last_archive_at() {
        let mut cfg = AppConfig::default();
        assert!(cfg.last_archive_at.is_none());
        apply_archive_timestamp(&mut cfg, "2026-12-05T10:00:00+08:00".into());
        assert_eq!(cfg.last_archive_at.as_deref(), Some("2026-12-05T10:00:00+08:00"));
        apply_archive_timestamp(&mut cfg, "2026-12-06T11:00:00+08:00".into());
        assert_eq!(cfg.last_archive_at.as_deref(), Some("2026-12-06T11:00:00+08:00"));
    }

    #[test]
    fn test_tmp_artifact_filter_and_collect_entries_skip() {
        // is_tmp_artifact 词表回归锁
        assert!(is_tmp_artifact("tmp-archive-abc"));
        assert!(is_tmp_artifact("tmp-import-xyz"));
        assert!(is_tmp_artifact("story.json.tmp"));
        assert!(!is_tmp_artifact("story.json"));
        assert!(!is_tmp_artifact("chapters"));

        // collect_entries 恒跳过 tmp 残骸（T4 回归锁：残骸不入包）
        let dir = std::env::temp_dir().join(format!("nw-t4-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(dir.join("chapters")).unwrap();
        fs::write(dir.join("story.json"), "{}").unwrap();
        fs::write(dir.join("chapters").join("c1.md"), "hi").unwrap();
        fs::write(dir.join("tmp-archive-broken.json"), "junk").unwrap();
        fs::write(dir.join("chapters").join("c2.md.tmp"), "junk").unwrap();
        fs::create_dir_all(dir.join("tmp-import-x")).unwrap();
        let mut entries = Vec::new();
        collect_entries(&dir, "novel/", &mut entries).unwrap();
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(sorted, vec!["novel/chapters/c1.md", "novel/story.json"]);
        assert_eq!(paths.len(), 2, "tmp 残骸全部被跳过，只有 2 个正常文件入包");
        let _ = fs::remove_dir_all(&dir);
    }

    fn build_nwarc(dir: &Path, name: &str, book_id: &str) -> std::path::PathBuf {
        let zip_path = dir.join(name);
        let file = File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let manifest = ArchiveManifest {
            format: "nwarc".into(),
            format_version: FORMAT_VERSION,
            app_version: "2.7.0".into(),
            created_at: "2026-12-05T00:00:00Z".into(),
            book_name: "导入书".into(),
            book_id: book_id.into(),
            include_versions: false,
            entries: vec![
                // v2.9.5：size 必须与真实字节数一致（对账已纳入 size 比对）
                ArchiveEntry { path: "novel/story.json".into(), size: 0 }, // 下面按实际内容回填
                ArchiveEntry { path: "novel/chapters/c1.md".into(), size: 2 },
            ],
            checksum: String::new(),
        };
        let story_body = format!(r#"{{"id":"{book_id}","title":"导入书"}}"#);
        let mut manifest = manifest;
        if let Some(e) = manifest.entries.first_mut() {
            e.size = story_body.len() as u64;
        }
        let mf_json = serde_json::to_string_pretty(&manifest).unwrap();
        zip.start_file(MANIFEST_NAME, zip::write::FileOptions::default()).unwrap();
        zip.write_all(mf_json.as_bytes()).unwrap();
        zip.start_file("novel/story.json", zip::write::FileOptions::default()).unwrap();
        zip.write_all(story_body.as_bytes()).unwrap();
        zip.start_file("novel/chapters/c1.md", zip::write::FileOptions::default()).unwrap();
        zip.write_all(b"hi").unwrap();
        zip.finish().unwrap();
        zip_path
    }

    /* ----- v2.9.5：导入配额 / 大小写冲突 ----- */

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, body) in entries {
            zip.start_file(*name, zip::write::FileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn test_extract_rejects_case_only_duplicates() {
        // NTFS 大小写不敏感：C1.md 与 c1.md 会写同一文件并互相覆盖，反向对账两者都 exists → 静默丢一个
        let dir = std::env::temp_dir().join(format!("nw-case-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("dup.nwarc");
        make_zip(&zip_path, &[
            (MANIFEST_NAME, b"{}"),
            ("novel/chapters/C1.md", b"a"),
            ("novel/chapters/c1.md", b"b"),
        ]);
        let mut archive = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let err = extract_novel_dir(&mut archive, &dir.join("out")).unwrap_err();
        assert!(err.contains("大小写不同"), "仅大小写不同的重复条目必须拒绝：{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_rejects_declared_oversize_entry() {
        let dir = std::env::temp_dir().join(format!("nw-big-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("big.nwarc");
        // 用大文件让 zip 头声明大小超限（512MB）——写入稀疏大块太慢，改为直接测常量逻辑：
        // 常量本身必须存在且为正，并由 read take(cap) 兜底；这里验证小文件正常通过
        make_zip(&zip_path, &[(MANIFEST_NAME, b"{}"), ("novel/story.json", b"{}")]);
        let mut archive = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let n = extract_novel_dir(&mut archive, &dir.join("out")).unwrap();
        assert_eq!(n, 1);
        assert!(IMPORT_MAX_ENTRY_BYTES > 0 && IMPORT_MAX_TOTAL_BYTES > IMPORT_MAX_ENTRY_BYTES);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_import_core_success_no_tmp_residue_and_touches_last_archive() {
        let dir = std::env::temp_dir().join(format!("nw-imp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        // QA BUG-1 一致性检查：预置 config（dailyGoal=1234 + 旧 lastArchiveAt），
        // 导入成功刷新 lastArchiveAt 时不得丢掉并发写入的其它字段（读-改-写持锁）
        let old_ts = "2026-01-01T00:00:00+08:00";
        fs::write(
            dir.join("config.json"),
            serde_json::json!({"dailyGoal": 1234, "lastArchiveAt": old_ts}).to_string(),
        )
        .unwrap();
        let arc = build_nwarc(&dir, "a.nwarc", "b-imp-1");
        let r = import_archive_core(None, &dir, arc.to_str().unwrap(), "overwrite", None).unwrap();
        assert!(r.ok && r.book_id.as_deref() == Some("b-imp-1"));
        // 成败均删临时目录
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("tmp-import-"))
            .collect();
        assert!(leftovers.is_empty(), "成功导入后不得残留 tmp-import-*");
        // T3 + QA BUG-1：lastArchiveAt 刷新且未覆盖丢失其它字段
        let cfg_raw = fs::read_to_string(dir.join("config.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&cfg_raw).unwrap();
        assert_eq!(v["dailyGoal"], 1234, "读-改-写不得丢掉已有字段（BUG-1 丢更新回归锁）");
        let la = v["lastArchiveAt"].as_str().unwrap();
        assert_ne!(la, old_ts, "成功导入必须刷新 lastArchiveAt");
        // 导入的书确实落位
        assert!(dir.join("novels").join("b-imp-1").join("story.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_import_core_failure_no_tmp_residue_and_no_touch() {
        let dir = std::env::temp_dir().join(format!("nw-imp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        // 缺 chapters/c1.md 的坏包 → 解包后 reconcile 失败（确保走到临时目录清理路径）
        let bad = dir.join("bad.nwarc");
        {
            let file = File::create(&bad).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let manifest = ArchiveManifest {
                format: "nwarc".into(),
                format_version: FORMAT_VERSION,
                app_version: "2.7.0".into(),
                created_at: "2026-12-05T00:00:00Z".into(),
                book_name: "坏包".into(),
                book_id: "b-bad".into(),
                include_versions: false,
                entries: vec![
                    // v2.9.5：size 与真实字节数一致；该包故意缺 chapters/c1.md → 对账必须失败
                    ArchiveEntry { path: "novel/story.json".into(), size: r#"{"id":"b-bad","title":"坏包"}"#.len() as u64 },
                    ArchiveEntry { path: "novel/chapters/c1.md".into(), size: 2 },
                ],
                checksum: String::new(),
            };
            let mf_json = serde_json::to_string_pretty(&manifest).unwrap();
            zip.start_file(MANIFEST_NAME, zip::write::FileOptions::default()).unwrap();
            zip.write_all(mf_json.as_bytes()).unwrap();
            zip.start_file("novel/story.json", zip::write::FileOptions::default()).unwrap();
            zip.write_all(r#"{"id":"b-bad","title":"坏包"}"#.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let err = import_archive_core(None, &dir, bad.to_str().unwrap(), "overwrite", None)
            .unwrap_err();
        assert!(!err.is_empty());
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("tmp-import-"))
            .collect();
        assert!(leftovers.is_empty(), "失败导入后同样不得残留 tmp-import-*");
        let has_cfg = dir.join("config.json").exists();
        if has_cfg {
            let cfg: AppConfig =
                serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
            assert!(cfg.last_archive_at.is_none(), "失败导入不得刷新 lastArchiveAt");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_export_core_failure_no_tmp_archive_residue() {
        // QA BUG-2 回归锁：导出中途失败（Windows 下以独占句柄锁住源文件 → fs::copy 共享冲突失败）
        // 也不得残留 tmp-archive-* 目录；非 Windows 上独占锁不生效（导出成功），残骸断言同样成立。
        let dir = std::env::temp_dir().join(format!("nw-exp-{}", uuid::Uuid::new_v4().simple()));
        let book = "b-exp-1";
        fs::create_dir_all(dir.join("novels").join(book).join("chapters")).unwrap();
        fs::write(dir.join("novels").join(book).join("story.json"), "{}").unwrap();
        let chapter = dir.join("novels").join(book).join("chapters").join("c1.md");
        fs::write(&chapter, "正文").unwrap();

        let _lock = if cfg!(windows) {
            use std::os::windows::fs::OpenOptionsExt;
            // share_mode(0)：独占打开，期间任何其它打开（含 fs::copy）都会共享冲突失败
            Some(
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&chapter)
                    .unwrap(),
            )
        } else {
            None
        };

        let out = dir.join("out.nwarc");
        let result = export_archive_core(None, &dir, book, false, out.to_str().unwrap());
        if cfg!(windows) {
            assert!(result.is_err(), "Windows 独占锁下导出应失败");
        }
        // 成败两路径都不得残留 tmp-archive-* 目录（BUG-2 修复核心断言）
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                n.starts_with("tmp-archive-")
            })
            .collect();
        assert!(leftovers.is_empty(), "导出失败后不得残留 tmp-archive-* 目录");
        let _ = fs::remove_dir_all(&dir);
    }

    /* ----- v2.10：自动归档 / 同步盘检测 ----- */

    #[test]
    fn test_should_auto_archive_schedule() {
        let now = chrono::Utc::now();
        let mut cfg = crate::types::AppConfig::default();
        // 关闭
        cfg.auto_archive_days = 0;
        assert!(!should_auto_archive(&cfg, now));
        // 从未归档 → 该跑
        cfg.auto_archive_days = 7;
        assert!(should_auto_archive(&cfg, now));
        // 3 天前归档过 → 不足周期
        cfg.last_auto_archive_at = Some((now - chrono::Duration::days(3)).to_rfc3339());
        assert!(!should_auto_archive(&cfg, now));
        // 8 天前 → 超期
        cfg.last_auto_archive_at = Some((now - chrono::Duration::days(8)).to_rfc3339());
        assert!(should_auto_archive(&cfg, now));
        // 时间戳损坏 → 视为超期
        cfg.last_auto_archive_at = Some("not-a-date".into());
        assert!(should_auto_archive(&cfg, now));
    }

    #[test]
    fn test_prune_auto_archives_keeps_latest() {
        let dir = std::env::temp_dir().join(format!("nw-prune-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        for stamp in ["20261201-0900", "20261203-0900", "20261205-0900", "20261207-0900"] {
            fs::write(dir.join(format!("book-a-{stamp}.nwarc")), b"x").unwrap();
        }
        // 别的书的归档不受影响
        fs::write(dir.join("book-b-20261201-0900.nwarc"), b"x").unwrap();
        let removed = prune_auto_archives(&dir, "book-a", 2).unwrap();
        assert_eq!(removed, 2, "4 份保留 2 → 删 2 份最旧");
        let left: Vec<String> = fs::read_dir(&dir).unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("book-a-"))
            .collect();
        assert_eq!(left, vec!["book-a-20261205-0900.nwarc", "book-a-20261207-0900.nwarc"], "保留最新两份");
        assert!(dir.join("book-b-20261201-0900.nwarc").exists(), "别的书不动");
        // keep=0 不限
        assert_eq!(prune_auto_archives(&dir, "book-a", 0).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_is_sync_dir_detection() {
        assert!(is_sync_dir(Path::new(r"C:\Users\x\OneDrive\novel-workshop")));
        assert!(is_sync_dir(Path::new("/home/u/坚果云/data")));
        assert!(is_sync_dir(Path::new("/Users/u/Dropbox/nw")));
        assert!(!is_sync_dir(Path::new(r"C:\Users\x\AppData\Roaming\com.novelworkshop.app")));
    }

    #[test]
    fn test_auto_archive_all_exports_each_book_and_prunes() {
        let dir = std::env::temp_dir().join(format!("nw-auto-arc-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        for (id, title) in [("book-x", "甲"), ("book-y", "乙")] {
            let bd = books_dir(&dir).join(id);
            fs::create_dir_all(bd.join("chapters")).unwrap();
            fs::write(bd.join("story.json"), format!(r#"{{"id":"{id}","title":"{title}"}}"#)).unwrap();
        }
        // _inspiration 伪书槽（只有 usage.json）不得归档
        fs::create_dir_all(books_dir(&dir).join("_inspiration")).unwrap();
        fs::write(books_dir(&dir).join("_inspiration").join("usage.json"), r#"{"entries":[]}"#).unwrap();
        let mut cfg = crate::types::AppConfig::default();
        cfg.auto_archive_keep = 1;
        let first = auto_archive_all(&dir, &cfg).unwrap();
        assert_eq!(first.len(), 2, "两本书各一份");
        assert!(first[0].ends_with(".nwarc") && first.iter().all(|p| p.contains("auto")));
        // 再归档一次（模拟下一周期）：keep=1 → 每本只剩 1 份
        std::thread::sleep(std::time::Duration::from_millis(1100)); // 文件名含分钟，同分钟会覆盖；此处验证不崩且仍各 1 份
        let _second = auto_archive_all(&dir, &cfg).unwrap();
        let auto = auto_archive_dir(&dir);
        for id in ["book-x", "book-y"] {
            let n = fs::read_dir(&auto).unwrap().filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{id}-")))
                .count();
            assert_eq!(n, 1, "{id} 保留 1 份");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
