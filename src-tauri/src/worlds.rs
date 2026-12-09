//! v2.6：多书世界观共享
//!
//! 顶层 data/shared-worlds/<worldId>/ 独立存储（world.json + entries/<entryId>.json）。
//! 引用只读：书侧整库挂载（story.sharedRefs）+ 排除单条；不回写共享库。
//! 派生副本：world_derive 把共享条目复制为本书设定卡（derivedFrom 记录来源，可自由改）。
//! 上游更新仅提示（world_sync 对账，不自动改写本书设定）。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;
use crate::storage::{
    atomic_write, load_story_from, save_story_to, valid_book_id, world_root, worlds_root,
    write_lock,
};
use crate::types::{
    is_valid_world_entry_type, CardField, SettingCard, Story, WorldEntry, WorldMeta, WorldRef,
    WorldSummary,
};

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/* ---------- 路径 ---------- */

fn world_meta_path(root: &PathBuf) -> PathBuf {
    root.join("world.json")
}

fn entries_dir(root: &PathBuf) -> PathBuf {
    let d = root.join("entries");
    let _ = fs::create_dir_all(&d);
    d
}

fn entry_path(root: &PathBuf, entry_id: &str) -> Result<PathBuf, String> {
    if entry_id.len() <= 3
        || !entry_id.starts_with("we_")
        || entry_id.contains('/')
        || entry_id.contains('\\')
        || entry_id.contains("..")
        || entry_id.contains('.')
    {
        return Err(format!("非法的世界观条目标识：{entry_id}"));
    }
    Ok(entries_dir(root).join(format!("{entry_id}.json")))
}

/* ---------- 读写 ---------- */

pub(crate) fn load_world_meta(root: &PathBuf) -> Result<WorldMeta, String> {
    let raw = fs::read_to_string(world_meta_path(root))
        .map_err(|_| "世界观库不存在".to_string())?;
    serde_json::from_str(&raw).map_err(|e| format!("world.json 解析失败：{e}"))
}

fn save_world_meta(root: &PathBuf, meta: &mut WorldMeta) -> Result<(), String> {
    meta.updated_at = now_iso();
    let json = serde_json::to_string_pretty(meta).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&world_meta_path(root), &json)
}

fn load_entries(root: &PathBuf) -> Vec<WorldEntry> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(entries_dir(root)) {
        for item in rd.filter_map(|e| e.ok()) {
            let p = item.path();
            if !p.extension().map(|x| x == "json").unwrap_or(false) {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(e) = serde_json::from_str::<WorldEntry>(&raw) {
                    out.push(e);
                }
            }
        }
    }
    out.sort_by(|a, b| a.updated_at.cmp(&b.updated_at).then(a.title.cmp(&b.title)));
    out
}

fn save_entry(root: &PathBuf, entry: &WorldEntry) -> Result<(), String> {
    let json = serde_json::to_string_pretty(entry).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&entry_path(root, &entry.id)?, &json)
}

fn emit_updated(app: &AppHandle, world_id: &str) {
    let _ = app.emit("world://updated", world_id.to_string());
}

/* ---------- v4.0.1（R-09）：世界观独立导入/导出（JSON 包） ---------- */

pub const WORLD_PKG_FORMAT: &str = "nw-world";
pub const WORLD_PKG_VERSION: u32 = 1;

/// 导出的世界观包：库 id 不写入（导入时重新生成）；
/// 条目 id 随包携带（v4.4.5 起），同步按原 id 覆盖时用于保留书侧 excluded 引用。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WorldPackageMeta {
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WorldPackageEntry {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub fields: Vec<CardField>,
    pub notes: Option<String>,
    pub updated_at: String,
    /// 条目 id（旧导出文件无此字段时为空，导入/同步会补生成）
    pub id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WorldPackage {
    pub format: String,
    pub version: u32,
    pub meta: WorldPackageMeta,
    pub entries: Vec<WorldPackageEntry>,
}

/// 读取一个库并构造导出包（纯 IO，可单测）
pub(crate) fn build_world_package(root: &PathBuf) -> Result<WorldPackage, String> {
    let meta = load_world_meta(root)?;
    let entries = load_entries(root)
        .into_iter()
        .map(|e| WorldPackageEntry {
            kind: e.kind,
            title: e.title,
            aliases: e.aliases,
            fields: e.fields,
            notes: e.notes,
            updated_at: e.updated_at,
            id: e.id,
        })
        .collect();
    Ok(WorldPackage {
        format: WORLD_PKG_FORMAT.to_string(),
        version: WORLD_PKG_VERSION,
        meta: WorldPackageMeta { name: meta.name, created_at: meta.created_at, updated_at: meta.updated_at },
        entries,
    })
}

/// 把导入包写成新库：库 id 与条目 id 全部重新生成（纯 IO，调用方须持 WRITE_LOCK，可单测）
fn import_world_package(data_dir: &PathBuf, pkg: &WorldPackage) -> Result<WorldMeta, String> {
    if pkg.format != WORLD_PKG_FORMAT {
        return Err(format!("不是小说工坊世界观文件（format={}）", pkg.format));
    }
    if pkg.version > WORLD_PKG_VERSION {
        return Err(format!("世界观文件版本过新（v{}），请升级应用", pkg.version));
    }
    let id = format!("w_{}", uuid::Uuid::new_v4().simple());
    let root = worlds_root(data_dir).join(&id);
    fs::create_dir_all(entries_dir(&root)).map_err(|e| format!("创建库目录失败：{e}"))?;
    let now = now_iso();
    let mut imported = 0u32;
    for e in &pkg.entries {
        let title = e.title.trim();
        if title.is_empty() || !is_valid_world_entry_type(&e.kind) {
            continue; // 跳过无效条目，不让整包失败
        }
        let entry = WorldEntry {
            id: format!("we_{}", uuid::Uuid::new_v4().simple()),
            kind: e.kind.clone(),
            title: title.to_string(),
            aliases: e.aliases.clone(),
            fields: e.fields.clone(),
            notes: e.notes.clone(),
            updated_at: now.clone(),
        };
        save_entry(&root, &entry)?;
        imported += 1;
    }
    if imported == 0 {
        let _ = fs::remove_dir_all(&root);
        return Err("世界观文件里没有有效条目".to_string());
    }
    let name = if pkg.meta.name.trim().is_empty() { "导入的世界观" } else { pkg.meta.name.trim() };
    let mut meta = WorldMeta {
        id,
        name: name.to_string(),
        created_at: now.clone(),
        updated_at: now,
        entry_count: imported,
    };
    save_world_meta(&root, &mut meta)?;
    Ok(meta)
}

/// v4.4.5 同步专用：按**指定库 id** 覆盖写入（保留条目 id 与远端 updatedAt）。
/// 与 `import_world_package` 的区别：库 id 固定（书侧 sharedRefs 挂载关系不变）、
/// 条目 id 尽量保留（书侧 excluded 按条目 id 排除，重新生成会让排除失效）、
/// 直接写 world.json 而不走 save_world_meta（避免把 updatedAt 改成当前时间导致重复上传）。
pub(crate) fn import_world_package_with_id(
    data_dir: &std::path::Path,
    pkg: &WorldPackage,
    target_id: &str,
    name_override: Option<&str>,
) -> Result<WorldMeta, String> {
    if pkg.format != WORLD_PKG_FORMAT {
        return Err(format!("不是小说工坊世界观文件（format={}）", pkg.format));
    }
    if pkg.version > WORLD_PKG_VERSION {
        return Err(format!("世界观文件版本过新（v{}），请升级应用", pkg.version));
    }
    if target_id.len() <= 2
        || !target_id.starts_with("w_")
        || target_id.contains('/')
        || target_id.contains('\\')
        || target_id.contains("..")
        || target_id.contains('.')
    {
        return Err(format!("非法的世界观库标识：{target_id}"));
    }
    let root = worlds_root(data_dir).join(target_id);
    // 覆盖重建：远端已删除的条目不应残留在本地
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(entries_dir(&root)).map_err(|e| format!("创建库目录失败：{e}"))?;
    let now = now_iso();
    let mut imported = 0u32;
    for e in &pkg.entries {
        let title = e.title.trim();
        if title.is_empty() || !is_valid_world_entry_type(&e.kind) {
            continue;
        }
        // 保留条目 id；缺失或非法时才新生成
        let entry_id = if e.id.starts_with("we_")
            && e.id.len() > 3
            && !e.id.contains('.')
            && !e.id.contains('/')
            && !e.id.contains('\\')
        {
            e.id.clone()
        } else {
            format!("we_{}", uuid::Uuid::new_v4().simple())
        };
        let entry = WorldEntry {
            id: entry_id,
            kind: e.kind.clone(),
            title: title.to_string(),
            aliases: e.aliases.clone(),
            fields: e.fields.clone(),
            notes: e.notes.clone(),
            updated_at: if e.updated_at.is_empty() { now.clone() } else { e.updated_at.clone() },
        };
        save_entry(&root, &entry)?;
        imported += 1;
    }
    let name = name_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let n = pkg.meta.name.trim();
            if n.is_empty() { None } else { Some(n.to_string()) }
        })
        .unwrap_or_else(|| "同步的世界观".to_string());
    let meta = WorldMeta {
        id: target_id.to_string(),
        name,
        created_at: if pkg.meta.created_at.is_empty() { now.clone() } else { pkg.meta.created_at.clone() },
        updated_at: if pkg.meta.updated_at.is_empty() { now } else { pkg.meta.updated_at.clone() },
        entry_count: imported,
    };
    let json = serde_json::to_string_pretty(&meta).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&world_meta_path(&root), &json)?;
    Ok(meta)
}
#[tauri::command]
pub fn world_export(state: State<'_, AppState>, world_id: String, path: String) -> Result<(), String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let pkg = build_world_package(&root)?;
    let json = serde_json::to_string_pretty(&pkg).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&PathBuf::from(path), &json)
}

/// 从 JSON 文件导入为新世界观库（库名沿用包内名称；id 全新生成）
#[tauri::command]
pub fn world_import(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<WorldMeta, String> {
    let raw = fs::read_to_string(&path).map_err(|e| format!("读取文件失败：{e}"))?;
    let pkg: WorldPackage = serde_json::from_str(&raw).map_err(|e| format!("世界观文件解析失败：{e}"))?;
    let dir = state.data_dir();
    let _g = write_lock();
    let meta = import_world_package(&dir, &pkg)?;
    emit_updated(&app, &meta.id);
    Ok(meta)
}

/* ---------- 共享库 CRUD ---------- */

/// 列出全部共享世界观库（含条目清单，供挂载前预览）
#[tauri::command]
pub fn world_list(state: State<'_, AppState>) -> Result<Vec<WorldSummary>, String> {
    let dir = state.data_dir();
    let root = worlds_root(&dir);
    let mut out: Vec<WorldSummary> = Vec::new();
    if let Ok(rd) = fs::read_dir(&root) {
        for item in rd.filter_map(|e| e.ok()) {
            let wroot = item.path();
            if !wroot.is_dir() || !wroot.join("world.json").exists() {
                continue;
            }
            if let Ok(meta) = load_world_meta(&wroot) {
                let entries = load_entries(&wroot);
                let mut meta = meta;
                meta.entry_count = entries.len() as u32;
                out.push(WorldSummary { meta, entries });
            }
        }
    }
    out.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
    Ok(out)
}

/// 创建共享世界观库
#[tauri::command]
pub fn world_create(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<WorldMeta, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("库名不能为空".to_string());
    }
    let dir = state.data_dir();
    let id = format!("w_{}", uuid::Uuid::new_v4().simple());
    let root = worlds_root(&dir).join(&id);
    fs::create_dir_all(entries_dir(&root)).map_err(|e| format!("创建库目录失败：{e}"))?;
    let now = now_iso();
    let meta = WorldMeta {
        id: id.clone(),
        name,
        created_at: now.clone(),
        updated_at: now,
        entry_count: 0,
    };
    let json = serde_json::to_string_pretty(&meta).map_err(|e| format!("序列化失败：{e}"))?;
    atomic_write(&world_meta_path(&root), &json)?;
    emit_updated(&app, &id);
    Ok(meta)
}

/// 读取单个库（含全部条目）
#[tauri::command]
pub fn world_get(state: State<'_, AppState>, world_id: String) -> Result<WorldSummary, String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let mut meta = load_world_meta(&root)?;
    let entries = load_entries(&root);
    meta.entry_count = entries.len() as u32;
    Ok(WorldSummary { meta, entries })
}

/// v2.7 T6 纯校验：id 已存在且标题不同时必须显式 overwrite=true（后端强制，不信任前端）。
/// 返回 Ok(true) 表示本次为覆盖不同名已有条目；Ok(false) 表示新建/同名更新/无冲突。
pub fn validate_entry_overwrite(
    existing: Option<&WorldEntry>,
    new_title: &str,
    overwrite: bool,
) -> Result<bool, String> {
    match existing {
        None => Ok(false),
        Some(e) if e.title == new_title => Ok(false),
        Some(e) if overwrite => {
            let _ = e;
            Ok(true)
        }
        Some(e) => Err(format!(
            "条目 {} 已存在且标题不同（「{}」≠「{}」）：如需覆盖请选择覆盖保存",
            e.id, e.title, new_title
        )),
    }
}

/// 查询条目冲突状态（前端保存前弹三选一确认框用）
#[tauri::command]
pub fn world_entry_conflict(
    state: State<'_, AppState>,
    world_id: String,
    entry_id: String,
    title: String,
) -> Result<crate::types::WorldEntryConflict, String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let title = title.trim().to_string();
    let existing = if entry_id.is_empty() {
        None
    } else {
        let p = entry_path(&root, &entry_id)?;
        fs::read_to_string(p).ok().and_then(|raw| serde_json::from_str::<WorldEntry>(&raw).ok())
    };
    match existing {
        None => Ok(crate::types::WorldEntryConflict {
            exists: false,
            existing_title: String::new(),
            name_matches: false,
        }),
        Some(e) => Ok(crate::types::WorldEntryConflict {
            exists: true,
            existing_title: e.title.clone(),
            name_matches: e.title == title,
        }),
    }
}

/// 新建 / 更新共享条目（id 为空时 Rust 生成 `we_` 前缀 id；
/// v2.7：id 已存在且标题不同时必须 overwrite=true，否则后端拒绝保存）
#[tauri::command]
pub fn world_save_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    world_id: String,
    mut entry: WorldEntry,
    overwrite: Option<bool>,
) -> Result<WorldEntry, String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    if !is_valid_world_entry_type(&entry.kind) {
        return Err(format!("非法的条目类型：{}", entry.kind));
    }
    let title = entry.title.trim().to_string();
    if title.is_empty() {
        return Err("条目标题不能为空".to_string());
    }
    entry.title = title;
    // v2.9.7：读 meta → 写条目 → 重算 entry_count → 写 meta 是读-改-写序列，整体持锁
    // （此前无锁，并发保存两条条目会互相覆盖 entry_count）
    let _g = write_lock();
    let mut meta = load_world_meta(&root)?;
    let existing = if entry.id.is_empty() {
        entry.id = format!("we_{}", uuid::Uuid::new_v4().simple());
        None
    } else {
        // 更新已有条目：校验存在性 + T6 覆盖强制校验
        let p = entry_path(&root, &entry.id)?;
        let cur = fs::read_to_string(&p)
            .ok()
            .and_then(|raw| serde_json::from_str::<WorldEntry>(&raw).ok());
        validate_entry_overwrite(cur.as_ref(), &entry.title, overwrite.unwrap_or(false))?;
        cur
    };
    let _ = existing;
    entry.updated_at = now_iso();
    save_entry(&root, &entry)?;
    let entries = load_entries(&root);
    meta.entry_count = entries.len() as u32;
    save_world_meta(&root, &mut meta)?;
    emit_updated(&app, &world_id);
    Ok(entry)
}

/// 删除共享条目（书侧派生副本不受影响；引用由书侧排除/挂载关系决定）
#[tauri::command]
pub fn world_delete_entry(app: AppHandle, state: State<'_, AppState>, world_id: String, entry_id: String) -> Result<(), String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let p = entry_path(&root, &entry_id)?;
    let _g = write_lock(); // v2.9.7：删除 + 重算 entry_count 读-改-写持锁
    fs::remove_file(p).map_err(|e| format!("删除条目失败：{e}"))?;
    let mut meta = load_world_meta(&root)?;
    meta.entry_count = load_entries(&root).len() as u32;
    save_world_meta(&root, &mut meta)?;
    emit_updated(&app, &world_id);
    Ok(())
}

/// 删除整个共享库（书侧引用变孤儿，注入时自动跳过不存在的库）
#[tauri::command]
pub fn world_delete(app: AppHandle, state: State<'_, AppState>, world_id: String) -> Result<(), String> {
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    fs::remove_dir_all(root).map_err(|e| format!("删除库失败：{e}"))?;
    emit_updated(&app, &world_id);
    Ok(())
}

/* ---------- 书侧挂载 / 排除 ---------- */

fn find_ref_mut<'a>(story: &'a mut Story, world_id: &str) -> Option<&'a mut WorldRef> {
    story.shared_refs.iter_mut().find(|r| r.world_id == world_id)
}

/// 整库挂载到书（已挂载则幂等返回原 story）
#[tauri::command]
pub fn world_mount(state: State<'_, AppState>, book_id: String, world_id: String) -> Result<Story, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    world_root(&dir, &world_id)?; // 库必须存在
    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    if find_ref_mut(&mut story, &world_id).is_none() {
        story.shared_refs.push(WorldRef {
            world_id: world_id.clone(),
            excluded: vec![],
            synced_at: None,
        });
        save_story_to(&dir, &mut story)?;
    }
    Ok(story)
}

/// 卸载整库（保留派生副本设定卡）
#[tauri::command]
pub fn world_unmount(state: State<'_, AppState>, book_id: String, world_id: String) -> Result<Story, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    story.shared_refs.retain(|r| r.world_id != world_id);
    save_story_to(&dir, &mut story)?;
    Ok(story)
}

/// 书侧排除/恢复单条共享条目（引用只读原则：仅控制是否注入）
#[tauri::command]
pub fn world_exclude(
    state: State<'_, AppState>,
    book_id: String,
    world_id: String,
    entry_id: String,
    excluded: bool,
) -> Result<Story, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    {
        let reference = find_ref_mut(&mut story, &world_id)
            .ok_or_else(|| format!("该书未挂载世界观库：{world_id}"))?;
        let has = reference.excluded.iter().any(|e| e == &entry_id);
        if excluded && !has {
            reference.excluded.push(entry_id);
        } else if !excluded {
            reference.excluded.retain(|e| e != &entry_id);
        }
    }
    save_story_to(&dir, &mut story)?;
    Ok(story)
}

/* ---------- 派生副本 / 上游更新提示 ---------- */

/// 把共享条目复制为本书设定卡（kind 映射：rule/misc → world，faction/location → world，
/// character → character），derivedFrom 记录来源条目 id，之后可自由改（不回写共享库）
#[tauri::command]
pub fn world_derive(state: State<'_, AppState>, book_id: String, world_id: String, entry_id: String) -> Result<SettingCard, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let p = entry_path(&root, &entry_id)?;
    let raw = fs::read_to_string(p).map_err(|e| format!("读取条目失败：{e}"))?;
    let entry: WorldEntry = serde_json::from_str(&raw).map_err(|e| format!("条目解析失败：{e}"))?;
    let meta = load_world_meta(&root)?;
    let card_kind = if entry.kind == crate::types::WE_CHARACTER { "character" } else { "world" };
    let card = SettingCard {
        id: uuid::Uuid::new_v4().to_string(),
        kind: card_kind.to_string(),
        title: entry.title.clone(),
        aliases: entry.aliases.clone(),
        fields: entry.fields.clone(),
        notes: entry.notes.clone(),
        always_inject: Some(true),
        updated_at: now_iso(),
        derived_from: Some(entry.id.clone()),
        world_source_name: Some(meta.name.clone()),
    };
    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    if story.cards.iter().any(|c| c.derived_from.as_deref() == Some(entry.id.as_str())) {
        return Err("该书已存在此条目的派生副本".to_string());
    }
    story.cards.push(card.clone());
    save_story_to(&dir, &mut story)?;
    Ok(card)
}

/// 上游更新对账（仅提示，不自动改写）：
/// 对每本书侧派生卡，比较其来源条目的 updated_at 与派生卡 updated_at。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldSyncReport {
    /// 上游更新过的条目（title 列表，前端展示提示）
    pub updates: Vec<String>,
    /// 挂载库中被书侧排除/缺失的条目 id
    pub missing: Vec<String>,
    pub synced_at: String,
}

#[tauri::command]
pub fn world_sync(state: State<'_, AppState>, book_id: String, world_id: String) -> Result<WorldSyncReport, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let root = world_root(&dir, &world_id)?;
    let entries = load_entries(&root);
    let mut report = WorldSyncReport::default();

    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    // 派生卡对账
    for card in story.cards.iter().filter(|c| c.derived_from.is_some()) {
        let src_id = card.derived_from.as_deref().unwrap_or("");
        if let Some(upstream) = entries.iter().find(|e| e.id == src_id) {
            if upstream.updated_at > card.updated_at {
                report.updates.push(upstream.title.clone());
            }
        }
    }
    // 挂载完整性：上游被删的条目
    let now = now_iso();
    report.synced_at = now.clone();
    if let Some(reference) = story.shared_refs.iter_mut().find(|r| r.world_id == world_id) {
        for ex in &reference.excluded {
            if !entries.iter().any(|e| e.id == *ex) {
                report.missing.push(ex.clone());
            }
        }
        // 清理缺失条目的排除记录，并记录同步时间
        reference
            .excluded
            .retain(|e| entries.iter().any(|u| u.id == *e));
        reference.synced_at = Some(now);
    }
    save_story_to(&dir, &mut story)?;
    Ok(report)
}

/// 收集本书全部挂载共享库的注入块（排除单条 + 缺失库自动跳过；
/// 本书设定同名覆盖，拼接于本书设定之后）。供流水线/编辑 prompt 使用。
pub fn collect_shared_injection(data_dir: &std::path::Path, story: &Story) -> String {
    let mut items: Vec<crate::prompt::SharedWorldItem> = Vec::new();
    for r in &story.shared_refs {
        let Ok(root) = world_root(data_dir, &r.world_id) else { continue };
        let Ok(meta) = load_world_meta(&root) else { continue };
        for e in load_entries(&root) {
            if r.excluded.iter().any(|x| x == &e.id) {
                continue;
            }
            items.push(crate::prompt::SharedWorldItem {
                world_name: meta.name.clone(),
                entry: e,
            });
        }
    }
    if items.is_empty() {
        return String::new();
    }
    crate::prompt::world_inject_block(&story.cards, &items)
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CardField, WE_FACTION};
    fn tmp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("nw-world-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_entry_path_rejects_traversal() {
        let root = tmp_dir();
        assert!(entry_path(&root, "we_abc123").is_ok());
        assert!(entry_path(&root, "evil").is_err(), "非 we_ 前缀拒绝");
        assert!(entry_path(&root, "we_../x").is_err(), "拒绝 .. 穿越");
        assert!(entry_path(&root, "we_a/b").is_err(), "拒绝路径分隔符");
        assert!(entry_path(&root, "we_a.b.json").is_err(), "拒绝伪装扩展名");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_entry_save_load_roundtrip() {
        let root = tmp_dir();
        let entry = WorldEntry {
            id: format!("we_{}", uuid::Uuid::new_v4().simple()),
            kind: WE_FACTION.into(),
            title: "青云宗".into(),
            aliases: vec!["青宗".into()],
            fields: vec![CardField { label: "立场".into(), value: "正道".into() }],
            notes: Some("主角宗门".into()),
            updated_at: now_iso(),
        };
        save_entry(&root, &entry).unwrap();
        let loaded = load_entries(&root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "青云宗");
        assert_eq!(loaded[0].kind, "faction");
        assert_eq!(loaded[0].fields[0].value, "正道");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_type_validation() {
        assert!(is_valid_world_entry_type("character"));
        assert!(is_valid_world_entry_type("misc"));
        assert!(!is_valid_world_entry_type("monster"));
    }

    /* ---------- v2.7 T6：覆盖强制校验 ---------- */

    #[test]
    fn test_validate_entry_overwrite_rules() {
        let e = qa_entry("we_e1", "旧标题", &[]);
        // 新建（无已有条目）：不要求 overwrite
        assert_eq!(validate_entry_overwrite(None, "新标题", false).unwrap(), false);
        // 同名更新：不要求 overwrite
        assert_eq!(validate_entry_overwrite(Some(&e), "旧标题", false).unwrap(), false);
        // id 存在且标题不同、未 overwrite → 拒绝
        assert!(validate_entry_overwrite(Some(&e), "新标题", false).is_err());
        // 显式 overwrite=true → 放行
        assert_eq!(validate_entry_overwrite(Some(&e), "新标题", true).unwrap(), true);
    }

    /* ---------- QA 补充：collect_shared_injection 集成测试 ---------- */

    fn qa_entry(id: &str, title: &str, aliases: &[&str]) -> WorldEntry {
        WorldEntry {
            id: id.to_string(),
            kind: "location".into(),
            title: title.into(),
            aliases: aliases.iter().map(|s| s.to_string()).collect(),
            fields: vec![CardField { label: "气候".into(), value: "多雨".into() }],
            notes: None,
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn test_qa_collect_shared_injection_exclude_and_override() {
        let dir = tmp_dir();
        let wid = "w_qatest1";
        let root = world_root(&dir, wid).unwrap();
        fs::create_dir_all(root.join("entries")).unwrap();
        let meta = WorldMeta {
            id: wid.into(),
            name: "东陆".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            entry_count: 0,
        };
        fs::write(
            world_meta_path(&root),
            serde_json::to_string_pretty(&meta).unwrap(),
        )
        .unwrap();
        save_entry(&root, &qa_entry("we_e1", "临安城", &["安城"])).unwrap();
        save_entry(&root, &qa_entry("we_e2", "青云宗", &[])).unwrap();
        save_entry(&root, &qa_entry("we_e3", "被排除城", &[])).unwrap();

        let mut story = Story::default();
        story.shared_refs.push(WorldRef {
            world_id: wid.into(),
            excluded: vec!["we_e3".into()],
            synced_at: None,
        });
        // 本书设定同名覆盖（含别称覆盖：本书卡别称「安城」→ 临安城整条跳过）
        story.cards.push(SettingCard {
            title: "别的城".into(),
            aliases: vec!["安城".into()],
            ..Default::default()
        });

        let block = collect_shared_injection(&dir, &story);
        assert!(block.contains("[共享·东陆] 青云宗"), "未被排除且不同名 → 注入");
        assert!(!block.contains("临安城"), "本书别称命中 → 整条覆盖");
        assert!(!block.contains("被排除城"), "书侧排除 → 不注入");
        assert!(block.contains("冲突以本书为准"), "共享块标注只读语义");

        // 缺失库自动跳过：指向不存在的库 id
        let mut story2 = Story::default();
        story2.shared_refs.push(WorldRef {
            world_id: "w_missing99".into(),
            excluded: vec![],
            synced_at: None,
        });
        assert_eq!(collect_shared_injection(&dir, &story2), "", "缺失库静默跳过");

        // 未挂载任何库 → 空
        assert_eq!(collect_shared_injection(&dir, &Story::default()), "");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_qa_world_root_validation() {
        let dir = tmp_dir();
        assert!(world_root(&dir, "w_abc").is_ok());
        assert!(world_root(&dir, "wx").is_err(), "非 w_ 前缀");
        assert!(world_root(&dir, "w_a/b").is_err());
        assert!(world_root(&dir, "w_a..b").is_err(), ".. 拒绝");
        assert!(world_root(&dir, "w_.hidden").is_err(), "含点拒绝");
        assert!(world_root(&dir, "w_").is_err(), "过短");
        let _ = fs::remove_dir_all(&dir);
    }

    /// v4.0.1（R-09）：导出包 → 导入为新库，id 全部重建，内容完整保留
    #[test]
    fn test_world_package_export_import_roundtrip() {
        let dir = tmp_dir();
        let wid = "w_export1";
        let root = world_root(&dir, wid).unwrap();
        fs::create_dir_all(root.join("entries")).unwrap();
        let meta = WorldMeta {
            id: wid.into(),
            name: "东陆世界观".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            entry_count: 0,
        };
        fs::write(world_meta_path(&root), serde_json::to_string_pretty(&meta).unwrap()).unwrap();
        save_entry(&root, &qa_entry("we_e1", "临安城", &["安城"])).unwrap();
        save_entry(&root, &qa_entry("we_e2", "青云宗", &[])).unwrap();

        let pkg = build_world_package(&root).unwrap();
        assert_eq!(pkg.format, WORLD_PKG_FORMAT);
        assert_eq!(pkg.version, WORLD_PKG_VERSION);
        assert_eq!(pkg.meta.name, "东陆世界观");
        assert_eq!(pkg.entries.len(), 2);

        // 模拟导入到独立数据目录（新库 + 新条目 id）
        let target = tmp_dir();
        let imported = import_world_package(&target, &pkg).unwrap();
        assert_ne!(imported.id, wid, "库 id 必须重新生成");
        assert_eq!(imported.name, "东陆世界观");
        assert_eq!(imported.entry_count, 2);
        let new_root = world_root(&target, &imported.id).unwrap();
        let entries = load_entries(&new_root);
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.id.starts_with("we_") && e.id != "we_e1" && e.id != "we_e2"));
        assert!(entries.iter().any(|e| e.title == "临安城" && e.aliases == vec!["安城".to_string()]));

        // 非法 format 拒绝
        let mut bad = pkg.clone();
        bad.format = "other".into();
        assert!(import_world_package(&target, &bad).is_err());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn test_world_package_sync_import_keeps_id_and_entries() {
        let dir = tmp_dir();
        let target = tmp_dir();
        let wid = "w_sync1";
        let root = world_root(&dir, wid).unwrap();
        fs::create_dir_all(root.join("entries")).unwrap();
        let meta = WorldMeta {
            id: wid.into(),
            name: "同步世界观".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-02T03:04:05Z".into(),
            entry_count: 2,
        };
        fs::write(world_meta_path(&root), serde_json::to_string_pretty(&meta).unwrap()).unwrap();
        save_entry(&root, &qa_entry("we_s1", "临安城", &["安城"])).unwrap();
        save_entry(&root, &qa_entry("we_s2", "青云宗", &[])).unwrap();
        let pkg = build_world_package(&root).unwrap();
        assert!(pkg.entries.iter().all(|e| e.id.starts_with("we_s")), "导出包应携带条目 id");

        // 按原 id 写入另一个数据目录：库 id / 条目 id / 更新时间都要保留
        let written = import_world_package_with_id(&target, &pkg, wid, None).unwrap();
        assert_eq!(written.id, wid, "同步必须保留库 id（书侧 sharedRefs 挂载关系不变）");
        assert_eq!(
            written.updated_at, "2026-01-02T03:04:05Z",
            "同步必须保留远端更新时间，否则下次比较会误判为本地更新而反复上传"
        );
        let nroot = world_root(&target, wid).unwrap();
        let mut ids: Vec<String> = load_entries(&nroot).into_iter().map(|e| e.id).collect();
        ids.sort();
        assert_eq!(
            ids,
            vec!["we_s1".to_string(), "we_s2".to_string()],
            "条目 id 必须保留（书侧 excluded 按条目 id 排除）"
        );

        // 非法库 id 拒绝（防路径穿越）
        assert!(import_world_package_with_id(&target, &pkg, "../evil", None).is_err());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&target);
    }
}
