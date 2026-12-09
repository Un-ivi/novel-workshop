//! v4.4：WebDAV 同步（无需自建服务器）
//!
//! 远端结构（相对用户填写的 WebDAV 根地址）：
//!   novel-workshop/manifest.json        书籍 / 共享世界观 / 全局文风库清单
//!   novel-workshop/books/<id>.nwarc     每本书一个整书归档
//!   novel-workshop/worlds/<id>.json     每个共享世界观库一个包
//!   novel-workshop/styles/<id>.json     每张文风卡一个 JSON
//!
//! 同步策略：按书比较 `story.updatedAt`，只传更新的那一侧；
//! 首次同步或两端都改过时视为冲突——把远端版本另存为「同步冲突副本」，
//! 本地版本上传为正式版本，绝不静默丢稿。删除不传播。
//!
//! Android 上使用系统网络权限（debug 包允许明文 HTTP；正式包建议 HTTPS）。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;
use crate::types::{BookMeta, StyleCard, WebdavConfig, WebdavSyncSummary, WorldMeta};
use crate::worlds::{build_world_package, import_world_package_with_id, WorldPackage};

/// 防止两端同时点「立即同步」
static SYNCING: AtomicBool = AtomicBool::new(false);

struct SyncFlag;
impl Drop for SyncFlag {
    fn drop(&mut self) {
        SYNCING.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoteManifest {
    format: String,
    version: u32,
    updated_at: String,
    books: BTreeMap<String, RemoteBook>,
    /// v4.4.5：共享世界观库清单（旧 manifest 无此字段 → 空表）
    worlds: BTreeMap<String, RemoteWorld>,
    /// v4.5：全局文风库清单（旧 manifest 无此字段 → 空表）
    styles: BTreeMap<String, RemoteStyle>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoteBook {
    id: String,
    title: String,
    updated_at: String,
    file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoteWorld {
    id: String,
    name: String,
    updated_at: String,
    file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RemoteStyle {
    id: String,
    name: String,
    updated_at: String,
    file_name: String,
}

#[derive(Clone, Serialize)]
struct SyncProgress {
    phase: String,
    current: u32,
    total: u32,
    message: String,
}

fn emit_progress(app: Option<&AppHandle>, phase: &str, current: u32, total: u32, message: &str) {
    let Some(app) = app else { return };
    let _ = app.emit(
        "webdav://progress",
        SyncProgress {
            phase: phase.to_string(),
            current,
            total,
            message: message.to_string(),
        },
    );
}

fn client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .user_agent(format!("NovelWorkshop/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))
}

/// 用户填写的根地址（去掉末尾斜杠并校验协议）
fn normalize_base(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/');
    if u.is_empty() {
        return Err("请先填写 WebDAV 地址".to_string());
    }
    if !u.starts_with("http://") && !u.starts_with("https://") {
        return Err("WebDAV 地址需要以 http:// 或 https:// 开头".to_string());
    }
    Ok(u.to_string())
}

fn sync_root(base: &str) -> String {
    format!("{base}/novel-workshop")
}

fn request(client: &Client, cfg: &WebdavConfig, method: Method, url: &str) -> reqwest::RequestBuilder {
    let rb = client.request(method, url);
    if cfg.username.is_empty() && cfg.password.is_empty() {
        rb
    } else {
        rb.basic_auth(&cfg.username, Some(&cfg.password))
    }
}

fn dav_method(name: &str) -> Method {
    Method::from_bytes(name.as_bytes()).unwrap_or(Method::GET)
}

fn http_err(action: &str, status: StatusCode) -> String {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            format!("{action}失败：认证被拒绝，请检查账号密码（坚果云需使用应用密码）")
        }
        StatusCode::NOT_FOUND => format!("{action}失败：远端路径不存在"),
        StatusCode::INSUFFICIENT_STORAGE => format!("{action}失败：远端空间不足"),
        _ => format!("{action}失败：HTTP {status}"),
    }
}

/// 创建集合；已存在（405）视为成功
async fn ensure_collection(client: &Client, cfg: &WebdavConfig, url: &str) -> Result<(), String> {
    let resp = request(client, cfg, dav_method("MKCOL"), url)
        .send()
        .await
        .map_err(|e| format!("连接 WebDAV 失败：{e}"))?;
    let st = resp.status();
    if st.is_success() || st == StatusCode::METHOD_NOT_ALLOWED {
        Ok(())
    } else {
        Err(http_err("创建同步目录", st))
    }
}

async fn fetch_manifest(
    client: &Client,
    cfg: &WebdavConfig,
    root: &str,
) -> Result<Option<RemoteManifest>, String> {
    let url = format!("{root}/manifest.json");
    let resp = request(client, cfg, Method::GET, &url)
        .send()
        .await
        .map_err(|e| format!("读取远端清单失败：{e}"))?;
    let st = resp.status();
    if st == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !st.is_success() {
        return Err(http_err("读取远端清单", st));
    }
    let text = resp.text().await.map_err(|e| format!("读取远端清单失败：{e}"))?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mf: RemoteManifest =
        serde_json::from_str(&text).map_err(|_| "远端 manifest.json 损坏，已停止同步".to_string())?;
    if !mf.format.is_empty() && mf.format != "nw-sync" {
        return Err("远端目录不是本应用的同步目录（manifest 格式不符）".to_string());
    }
    Ok(Some(mf))
}

async fn put_bytes(
    client: &Client,
    cfg: &WebdavConfig,
    url: &str,
    bytes: Vec<u8>,
    action: &str,
) -> Result<(), String> {
    let resp = request(client, cfg, Method::PUT, url)
        .body(bytes)
        .send()
        .await
        .map_err(|e| format!("{action}失败：{e}"))?;
    let st = resp.status();
    if st.is_success() {
        Ok(())
    } else {
        Err(http_err(action, st))
    }
}

/* ---------- 配置读写 ---------- */

#[tauri::command]
pub fn webdav_config_get(state: State<'_, AppState>) -> WebdavConfig {
    crate::llm::load_app_config_file(&state).webdav
}

#[tauri::command]
pub fn webdav_config_save(
    state: State<'_, AppState>,
    mut config: WebdavConfig,
) -> Result<WebdavConfig, String> {
    config.url = config.url.trim().trim_end_matches('/').to_string();
    let mut cfg = crate::llm::load_app_config_file(&state);
    // 地址没变时保留后端记录的最近同步时间；换地址必须清零，否则新服务器会被误判为已同步
    config.last_sync_at = if config.url == cfg.webdav.url {
        cfg.webdav.last_sync_at.clone()
    } else {
        None
    };
    cfg.webdav = config.clone();
    crate::llm::save_app_config_file(&state, &cfg)?;
    Ok(config)
}

/// 测试连接：只做 PROPFIND，不写入任何数据
#[tauri::command]
pub async fn webdav_test(url: String, username: String, password: String) -> Result<String, String> {
    let base = normalize_base(&url)?;
    let cfg = WebdavConfig {
        url: base.clone(),
        username,
        password,
        ..Default::default()
    };
    let client = client()?;
    let resp = request(&client, &cfg, dav_method("PROPFIND"), &base)
        .header("Depth", "0")
        .send()
        .await
        .map_err(|e| format!("连接失败：{e}"))?;
    let st = resp.status();
    if st.is_success() || st == StatusCode::MULTI_STATUS {
        Ok("连接成功".to_string())
    } else {
        Err(http_err("连接测试", st))
    }
}

/* ---------- 同步 ---------- */

fn collect_local_books(dir: &Path) -> Result<Vec<BookMeta>, String> {
    let root = crate::storage::books_dir(dir);
    let rd = fs::read_dir(&root).map_err(|e| format!("读取书库失败：{e}"))?;
    let mut out = Vec::new();
    for entry in rd.filter_map(|e| e.ok()) {
        let id = entry.file_name().to_string_lossy().to_string();
        if !entry.path().is_dir() || crate::storage::is_skippable_book_dir(&id) {
            continue;
        }
        if !entry.path().join("story.json").exists() {
            continue;
        }
        // 损坏的书跳过，不影响其它书同步
        if let Ok(story) = crate::storage::load_story_from(dir, &id) {
            out.push(BookMeta {
                id,
                title: story.title,
                updated_at: story.updated_at,
                total_chapters: 0,
                total_words: 0,
            });
        }
    }
    out.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
    Ok(out)
}

async fn upload_book(
    client: &Client,
    cfg: &WebdavConfig,
    root: &str,
    dir: &Path,
    book: &BookMeta,
) -> Result<(), String> {
    let tmp = dir.join(format!("tmp-sync-up-{}.nwarc", uuid::Uuid::new_v4().simple()));
    let tmp_str = tmp.to_string_lossy().to_string();
    let exported = crate::archive::export_archive_core(None, dir, &book.id, false, &tmp_str);
    let bytes = match exported {
        Ok(_) => fs::read(&tmp).map_err(|e| format!("读取待上传归档失败：{e}")),
        Err(e) => Err(e),
    };
    let _ = fs::remove_file(&tmp);
    let bytes = bytes?;
    let url = format!("{root}/books/{}.nwarc", book.id);
    put_bytes(client, cfg, &url, bytes, "上传书籍").await
}

async fn download_book(
    client: &Client,
    cfg: &WebdavConfig,
    root: &str,
    dir: &Path,
    book_id: &str,
) -> Result<std::path::PathBuf, String> {
    let url = format!("{root}/books/{book_id}.nwarc");
    let resp = request(client, cfg, Method::GET, &url)
        .send()
        .await
        .map_err(|e| format!("下载书籍失败：{e}"))?;
    let st = resp.status();
    if !st.is_success() {
        return Err(http_err("下载书籍", st));
    }
    let bytes = resp.bytes().await.map_err(|e| format!("下载书籍失败：{e}"))?;
    let tmp = dir.join(format!("tmp-sync-dl-{}.nwarc", uuid::Uuid::new_v4().simple()));
    fs::write(&tmp, &bytes).map_err(|e| format!("写入临时归档失败：{e}"))?;
    Ok(tmp)
}

/// 把下载的归档导入本机（overwrite 由导入核心自行做覆盖前快照）
fn import_downloaded(
    app: Option<&AppHandle>,
    dir: &Path,
    tmp: &Path,
    mode: &str,
    new_title: Option<&str>,
) -> Result<(), String> {
    let path = tmp.to_string_lossy().to_string();
    let r = crate::archive::import_archive_core(app, dir, &path, mode, new_title);
    let _ = fs::remove_file(tmp);
    r.map(|_| ())
}

/* ---------- v4.4.5：共享世界观库同步 ---------- */

/// 收集本地共享世界观库（目录名须与 world.json 的 id 一致，避免上传/覆盖错位）
fn collect_local_worlds(dir: &Path) -> Result<Vec<WorldMeta>, String> {
    let root = crate::storage::worlds_root(dir);
    let rd = match fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(_) => return Ok(Vec::new()), // 还没有任何世界观库
    };
    let mut out = Vec::new();
    for entry in rd.filter_map(|e| e.ok()) {
        let wroot = entry.path();
        if !wroot.is_dir() || !wroot.join("world.json").exists() {
            continue;
        }
        if let Ok(meta) = crate::worlds::load_world_meta(&wroot) {
            if entry.file_name().to_string_lossy() == meta.id {
                out.push(meta);
            }
        }
    }
    Ok(out)
}

/// 下载单个世界观库包（JSON）
async fn download_world_package(
    client: &Client,
    cfg: &WebdavConfig,
    root: &str,
    world_id: &str,
) -> Result<WorldPackage, String> {
    let url = format!("{root}/worlds/{world_id}.json");
    let resp = request(client, cfg, Method::GET, &url)
        .send()
        .await
        .map_err(|e| format!("下载世界观库失败：{e}"))?;
    let st = resp.status();
    if !st.is_success() {
        return Err(http_err("下载世界观库", st));
    }
    let text = resp.text().await.map_err(|e| format!("下载世界观库失败：{e}"))?;
    serde_json::from_str::<WorldPackage>(&text).map_err(|e| format!("世界观包解析失败：{e}"))
}

/* ---------- v4.5：全局文风库同步 ---------- */

/// 收集本地全局文风库（updatedAt 为空时由存储层用 createdAt 归一）
fn collect_local_styles(dir: &Path) -> Vec<StyleCard> {
    crate::storage::list_style_library_core(dir).unwrap_or_default()
}

/// 下载单张文风卡（JSON）
async fn download_style_card(
    client: &Client,
    cfg: &WebdavConfig,
    root: &str,
    card_id: &str,
) -> Result<StyleCard, String> {
    let url = format!("{root}/styles/{card_id}.json");
    let resp = request(client, cfg, Method::GET, &url)
        .send()
        .await
        .map_err(|e| format!("下载文风卡失败：{e}"))?;
    let st = resp.status();
    if !st.is_success() {
        return Err(http_err("下载文风卡", st));
    }
    let text = resp.text().await.map_err(|e| format!("下载文风卡失败：{e}"))?;
    serde_json::from_str::<StyleCard>(&text).map_err(|e| format!("文风卡解析失败：{e}"))
}

#[tauri::command]
pub async fn webdav_sync(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WebdavSyncSummary, String> {
    if SYNCING.swap(true, Ordering::SeqCst) {
        return Err("同步正在进行中，请稍候".to_string());
    }
    let _flag = SyncFlag;
    let cfg = crate::llm::load_app_config_file(&state).webdav;
    let summary = sync_core(&state.data_dir(), &cfg, Some(&app), true).await?;
    if summary.errors.is_empty() && !summary.last_sync_at.is_empty() {
        let mut app_cfg = crate::llm::load_app_config_file(&state);
        app_cfg.webdav.last_sync_at = Some(summary.last_sync_at.clone());
        crate::llm::save_app_config_file(&state, &app_cfg)?;
    }
    Ok(summary)
}

/// v4.4：仅上传模式——写作中保存后防抖调用。
/// 不下载、不导入、不推进 last_sync_at；远端自上次同步后有改动时直接跳过，
/// 交给关书/退出/手动触发的完整同步去处理冲突，避免覆盖正在编辑的书。
#[tauri::command]
pub async fn webdav_sync_upload(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WebdavSyncSummary, String> {
    if SYNCING.swap(true, Ordering::SeqCst) {
        return Err("同步正在进行中，请稍候".to_string());
    }
    let _flag = SyncFlag;
    let cfg = crate::llm::load_app_config_file(&state).webdav;
    sync_core(&state.data_dir(), &cfg, Some(&app), false).await
}

/// 同步核心：可在测试里直接对临时目录 + 本地假 WebDAV 服务驱动
pub(crate) async fn sync_core(
    dir: &Path,
    cfg: &WebdavConfig,
    app: Option<&AppHandle>,
    download: bool,
) -> Result<WebdavSyncSummary, String> {
    let base = normalize_base(&cfg.url)?;
    let root = sync_root(&base);
    let client = client()?;

    emit_progress(app, "prepare", 0, 1, "正在连接 WebDAV…");
    ensure_collection(&client, &cfg, &root).await?;
    ensure_collection(&client, &cfg, &format!("{root}/books")).await?;
    ensure_collection(&client, &cfg, &format!("{root}/worlds")).await?;
    ensure_collection(&client, &cfg, &format!("{root}/styles")).await?;

    let mut manifest = fetch_manifest(&client, &cfg, &root).await?.unwrap_or_default();
    manifest.format = "nw-sync".into();
    manifest.version = 1;

    let locals = collect_local_books(&dir)?;
    let local_ids: std::collections::BTreeSet<String> =
        locals.iter().map(|b| b.id.clone()).collect();
    let remote_only: Vec<RemoteBook> = manifest
        .books
        .values()
        .filter(|r| !local_ids.contains(&r.id))
        .cloned()
        .collect();

    // v4.4.5：共享世界观库（顶层 shared-worlds/，不随书打包）
    let local_worlds = collect_local_worlds(dir)?;
    let local_world_ids: std::collections::BTreeSet<String> =
        local_worlds.iter().map(|w| w.id.clone()).collect();
    let remote_only_worlds: Vec<RemoteWorld> = manifest
        .worlds
        .values()
        .filter(|r| !local_world_ids.contains(&r.id))
        .cloned()
        .collect();

    // v4.5：全局文风库（顶层 style-library/，不随书打包）
    let local_styles = collect_local_styles(dir);
    let local_style_ids: std::collections::BTreeSet<String> =
        local_styles.iter().map(|c| c.id.clone()).collect();
    let remote_only_styles: Vec<RemoteStyle> = manifest
        .styles
        .values()
        .filter(|r| !local_style_ids.contains(&r.id))
        .cloned()
        .collect();

    let book_total = if download {
        locals.len() + remote_only.len()
    } else {
        locals.len()
    };
    let world_total = if download {
        local_worlds.len() + remote_only_worlds.len()
    } else {
        local_worlds.len()
    };
    let style_total = if download {
        local_styles.len() + remote_only_styles.len()
    } else {
        local_styles.len()
    };
    let total = (book_total + world_total + style_total) as u32;
    let mut summary = WebdavSyncSummary::default();
    let last_sync = cfg.last_sync_at.clone();
    let mut current = 0u32;

    for book in &locals {
        current += 1;
        let remote = manifest.books.get(&book.id).cloned();
        let local_changed = match last_sync.as_deref() {
            Some(l) => book.updated_at.as_str() > l,
            None => true,
        };
        let remote_changed = match (&remote, last_sync.as_deref()) {
            (Some(r), Some(l)) => r.updated_at.as_str() > l,
            (Some(_), None) => true,
            _ => false,
        };
        let is_conflict = remote
            .as_ref()
            .map(|r| local_changed && remote_changed && r.updated_at != book.updated_at)
            .unwrap_or(false);

        if !download {
            // 仅上传：远端缺失则上传；远端自上次同步后有变化、或比本地新，一律跳过
            let remote_blocks = remote
                .as_ref()
                .map(|r| remote_changed || r.updated_at.as_str() >= book.updated_at.as_str())
                .unwrap_or(false);
            if remote_blocks {
                summary.skipped += 1;
                emit_progress(
                    app,
                    "done",
                    current,
                    total,
                    &format!("《{}》等待完整同步", book.title),
                );
                continue;
            }
        } else if let Some(r) = remote.as_ref() {
            if is_conflict {
                // 先把远端版本另存为冲突副本，再用本地版本覆盖远端
                let result = async {
                    let tmp = download_book(&client, &cfg, &root, &dir, &r.id).await?;
                    let title = format!(
                        "{}（同步冲突 {}）",
                        r.title,
                        chrono::Local::now().format("%m-%d %H:%M")
                    );
                    import_downloaded(app, dir, &tmp, crate::archive::MODE_RENAME, Some(&title))
                }
                .await;
                match result {
                    Ok(()) => {
                        summary.conflicts += 1;
                        emit_progress(
                            app,
                            "conflict",
                            current,
                            total,
                            &format!("《{}》发现两端修改，已保留冲突副本", book.title),
                        );
                    }
                    Err(e) => {
                        summary.errors.push(format!("《{}》冲突副本：{e}", book.title));
                        continue;
                    }
                }
            } else if book.updated_at <= r.updated_at {
                if book.updated_at < r.updated_at {
                    // 远端更新 → 覆盖本地（导入核心会先快照）
                    let result = async {
                        let tmp = download_book(&client, &cfg, &root, &dir, &r.id).await?;
                        import_downloaded(app, dir, &tmp, crate::archive::MODE_OVERWRITE, None)
                    }
                    .await;
                    match result {
                        Ok(()) => summary.downloaded += 1,
                        Err(e) => summary.errors.push(format!("《{}》下载：{e}", book.title)),
                    }
                } else {
                    summary.skipped += 1;
                }
                emit_progress(app, "done", current, total, &format!("《{}》已是最新", book.title));
                continue;
            }
        }

        // 本地更新 / 远端不存在 / 冲突处理后上传本地版本
        match upload_book(&client, &cfg, &root, &dir, book).await {
            Ok(()) => {
                summary.uploaded += 1;
                manifest.books.insert(
                    book.id.clone(),
                    RemoteBook {
                        id: book.id.clone(),
                        title: book.title.clone(),
                        updated_at: book.updated_at.clone(),
                        file_name: format!("books/{}.nwarc", book.id),
                    },
                );
                emit_progress(app, "upload", current, total, &format!("《{}》已上传", book.title));
            }
            Err(e) => summary.errors.push(format!("《{}》上传：{e}", book.title)),
        }
    }

    // 远端有、本地没有的书 → 下载为新书（仅完整同步；仅上传模式不导入）
    for rb in remote_only.iter().filter(|_| download).cloned() {
        current += 1;
        let result = async {
            let tmp = download_book(&client, &cfg, &root, &dir, &rb.id).await?;
            import_downloaded(app, dir, &tmp, crate::archive::MODE_OVERWRITE, None)
        }
        .await;
        match result {
            Ok(()) => {
                summary.downloaded += 1;
                emit_progress(app, "download", current, total, &format!("《{}》已下载", rb.title));
            }
            Err(e) => summary.errors.push(format!("《{}》下载：{e}", rb.title)),
        }
    }

    // v4.4.5：共享世界观库同步（与书同一套策略：按 updatedAt 单向传输，冲突留副本）
    for wm in &local_worlds {
        current += 1;
        let remote = manifest.worlds.get(&wm.id).cloned();
        let local_changed = match last_sync.as_deref() {
            Some(l) => wm.updated_at.as_str() > l,
            None => true,
        };
        let remote_changed = match (&remote, last_sync.as_deref()) {
            (Some(r), Some(l)) => r.updated_at.as_str() > l,
            (Some(_), None) => true,
            _ => false,
        };
        let is_conflict = remote
            .as_ref()
            .map(|r| local_changed && remote_changed && r.updated_at != wm.updated_at)
            .unwrap_or(false);

        if !download {
            let remote_blocks = remote
                .as_ref()
                .map(|r| remote_changed || r.updated_at.as_str() >= wm.updated_at.as_str())
                .unwrap_or(false);
            if remote_blocks {
                summary.skipped += 1;
                continue;
            }
        } else if let Some(r) = remote.as_ref() {
            if is_conflict {
                // 远端版本另存为新库副本（新 id），再用本地版本覆盖远端
                let result = async {
                    let pkg = download_world_package(&client, &cfg, &root, &r.id).await?;
                    let new_id = format!("w_{}", uuid::Uuid::new_v4().simple());
                    let title = format!(
                        "{}（同步冲突 {}）",
                        r.name,
                        chrono::Local::now().format("%m-%d %H:%M")
                    );
                    import_world_package_with_id(dir, &pkg, &new_id, Some(&title))
                }
                .await;
                match result {
                    Ok(_) => {
                        summary.conflicts += 1;
                        emit_progress(
                            app,
                            "conflict",
                            current,
                            total,
                            &format!("世界观库《{}》发现两端修改，已保留冲突副本", wm.name),
                        );
                    }
                    Err(e) => {
                        summary.errors.push(format!("世界观库《{}》冲突副本：{e}", wm.name));
                        continue;
                    }
                }
            } else if wm.updated_at <= r.updated_at {
                if wm.updated_at < r.updated_at {
                    let result = async {
                        let pkg = download_world_package(&client, &cfg, &root, &r.id).await?;
                        import_world_package_with_id(dir, &pkg, &r.id, None)
                    }
                    .await;
                    match result {
                        Ok(_) => summary.downloaded += 1,
                        Err(e) => summary.errors.push(format!("世界观库《{}》下载：{e}", wm.name)),
                    }
                } else {
                    summary.skipped += 1;
                }
                emit_progress(
                    app,
                    "done",
                    current,
                    total,
                    &format!("世界观库《{}》已是最新", wm.name),
                );
                continue;
            }
        }

        // 本地更新 / 远端不存在 / 冲突处理后上传本地版本
        let upload_result = async {
            let wroot = crate::storage::world_root(dir, &wm.id)?;
            let pkg = build_world_package(&wroot)?;
            let json = serde_json::to_string_pretty(&pkg)
                .map_err(|e| format!("序列化世界观包失败：{e}"))?;
            put_bytes(
                &client,
                &cfg,
                &format!("{root}/worlds/{}.json", wm.id),
                json.into_bytes(),
                "上传世界观库",
            )
            .await
        }
        .await;
        match upload_result {
            Ok(()) => {
                summary.uploaded += 1;
                manifest.worlds.insert(
                    wm.id.clone(),
                    RemoteWorld {
                        id: wm.id.clone(),
                        name: wm.name.clone(),
                        updated_at: wm.updated_at.clone(),
                        file_name: format!("worlds/{}.json", wm.id),
                    },
                );
                emit_progress(
                    app,
                    "upload",
                    current,
                    total,
                    &format!("世界观库《{}》已上传", wm.name),
                );
            }
            Err(e) => summary.errors.push(format!("世界观库《{}》上传：{e}", wm.name)),
        }
    }

    // 远端有、本地没有的世界观库 → 下载（仅完整同步）
    for rw in remote_only_worlds.iter().filter(|_| download).cloned() {
        current += 1;
        let result = async {
            let pkg = download_world_package(&client, &cfg, &root, &rw.id).await?;
            import_world_package_with_id(dir, &pkg, &rw.id, None)
        }
        .await;
        match result {
            Ok(_) => {
                summary.downloaded += 1;
                emit_progress(
                    app,
                    "download",
                    current,
                    total,
                    &format!("世界观库《{}》已下载", rw.name),
                );
            }
            Err(e) => summary.errors.push(format!("世界观库《{}》下载：{e}", rw.name)),
        }
    }

    // v4.5：全局文风库同步（同一套策略：按 updatedAt 单向传输，冲突留副本）
    for card in &local_styles {
        current += 1;
        let remote = manifest.styles.get(&card.id).cloned();
        let local_changed = match last_sync.as_deref() {
            Some(l) => card.updated_at.as_str() > l,
            None => true,
        };
        let remote_changed = match (&remote, last_sync.as_deref()) {
            (Some(r), Some(l)) => r.updated_at.as_str() > l,
            (Some(_), None) => true,
            _ => false,
        };
        let is_conflict = remote
            .as_ref()
            .map(|r| local_changed && remote_changed && r.updated_at != card.updated_at)
            .unwrap_or(false);

        if !download {
            let remote_blocks = remote
                .as_ref()
                .map(|r| remote_changed || r.updated_at.as_str() >= card.updated_at.as_str())
                .unwrap_or(false);
            if remote_blocks {
                summary.skipped += 1;
                continue;
            }
        } else if let Some(r) = remote.as_ref() {
            if is_conflict {
                // 远端版本另存为新文风卡（新 id），再用本地版本覆盖远端
                let result = async {
                    let mut copy = download_style_card(&client, &cfg, &root, &r.id).await?;
                    copy.id = crate::storage::new_stylecard_id();
                    copy.name = format!(
                        "{}（同步冲突 {}）",
                        r.name,
                        chrono::Local::now().format("%m-%d %H:%M")
                    );
                    copy.updated_at = chrono::Utc::now().to_rfc3339();
                    crate::storage::write_style_library_card(dir, &copy)
                }
                .await;
                match result {
                    Ok(()) => {
                        summary.conflicts += 1;
                        emit_progress(
                            app,
                            "conflict",
                            current,
                            total,
                            &format!("文风卡《{}》发现两端修改，已保留冲突副本", card.name),
                        );
                    }
                    Err(e) => {
                        summary.errors.push(format!("文风卡《{}》冲突副本：{e}", card.name));
                        continue;
                    }
                }
            } else if card.updated_at <= r.updated_at {
                if card.updated_at < r.updated_at {
                    let result = async {
                        let mut rc = download_style_card(&client, &cfg, &root, &r.id).await?;
                        // 保留远端 id 与 updatedAt，避免本端被误判为新改动
                        rc.id = r.id.clone();
                        crate::storage::write_style_library_card(dir, &rc)
                    }
                    .await;
                    match result {
                        Ok(()) => summary.downloaded += 1,
                        Err(e) => summary.errors.push(format!("文风卡《{}》下载：{e}", card.name)),
                    }
                } else {
                    summary.skipped += 1;
                }
                emit_progress(
                    app,
                    "done",
                    current,
                    total,
                    &format!("文风卡《{}》已是最新", card.name),
                );
                continue;
            }
        }

        // 本地更新 / 远端不存在 / 冲突处理后上传本地版本
        let upload_result = async {
            let json =
                serde_json::to_string_pretty(card).map_err(|e| format!("序列化文风卡失败：{e}"))?;
            put_bytes(
                &client,
                &cfg,
                &format!("{root}/styles/{}.json", card.id),
                json.into_bytes(),
                "上传文风卡",
            )
            .await
        }
        .await;
        match upload_result {
            Ok(()) => {
                summary.uploaded += 1;
                manifest.styles.insert(
                    card.id.clone(),
                    RemoteStyle {
                        id: card.id.clone(),
                        name: card.name.clone(),
                        updated_at: card.updated_at.clone(),
                        file_name: format!("styles/{}.json", card.id),
                    },
                );
                emit_progress(
                    app,
                    "upload",
                    current,
                    total,
                    &format!("文风卡《{}》已上传", card.name),
                );
            }
            Err(e) => summary.errors.push(format!("文风卡《{}》上传：{e}", card.name)),
        }
    }

    // 远端有、本地没有的文风卡 → 下载（仅完整同步）
    for rs in remote_only_styles.iter().filter(|_| download).cloned() {
        current += 1;
        let result = async {
            let mut rc = download_style_card(&client, &cfg, &root, &rs.id).await?;
            rc.id = rs.id.clone();
            crate::storage::write_style_library_card(dir, &rc)
        }
        .await;
        match result {
            Ok(()) => {
                summary.downloaded += 1;
                emit_progress(
                    app,
                    "download",
                    current,
                    total,
                    &format!("文风卡《{}》已下载", rs.name),
                );
            }
            Err(e) => summary.errors.push(format!("文风卡《{}》下载：{e}", rs.name)),
        }
    }

    manifest.updated_at = chrono::Utc::now().to_rfc3339();
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|e| format!("序列化远端清单失败：{e}"))?;
    put_bytes(
        &client,
        &cfg,
        &format!("{root}/manifest.json"),
        manifest_json.into_bytes(),
        "上传远端清单",
    )
    .await?;

    // 只有完整同步且全部成功才推进同步时间；仅上传模式绝不推进，
    // 否则会漏掉远端自上次完整同步以来的改动
    summary.last_sync_at = if summary.errors.is_empty() && download {
        chrono::Utc::now().to_rfc3339()
    } else {
        last_sync.clone().unwrap_or_default()
    };

    emit_progress(
        app,
        "done",
        total,
        total,
        &format!(
            "同步完成：上传 {}，下载 {}，冲突 {}，失败 {}",
            summary.uploaded,
            summary.downloaded,
            summary.conflicts,
            summary.errors.len()
        ),
    );
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;

    /* ---------- 本地假 WebDAV 服务（仅测试用，支持 MKCOL/PROPFIND/GET/PUT） ---------- */

    type DavStore = Arc<Mutex<HashMap<String, Vec<u8>>>>;

    fn handle_conn(mut stream: TcpStream, store: DavStore) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = Vec::new();
        let mut tmp = [0u8; 8192];
        let header_end = loop {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break p + 4;
            }
            match stream.read(&mut tmp) {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        };
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or_default();
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or_default().to_string();
        let target = parts.next().unwrap_or("/");
        let path = target.split('?').next().unwrap_or("/").to_string();
        let mut content_len = 0usize;
        for line in lines {
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
        while buf.len() < header_end + content_len {
            match stream.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        let body = buf
            .get(header_end..header_end + content_len)
            .unwrap_or_default()
            .to_vec();
        let (status, payload): (u16, Vec<u8>) = match method.as_str() {
            "MKCOL" => (201, Vec::new()),
            "PROPFIND" => (
                207,
                b"<?xml version=\"1.0\"?><D:multistatus xmlns:D=\"DAV:\"></D:multistatus>".to_vec(),
            ),
            "PUT" => {
                store.lock().unwrap().insert(path, body);
                (201, Vec::new())
            }
            "GET" => match store.lock().unwrap().get(&path) {
                Some(v) => (200, v.clone()),
                None => (404, Vec::new()),
            },
            _ => (405, Vec::new()),
        };
        let resp = format!(
            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.write_all(&payload);
    }

    fn start_fake_dav() -> (String, DavStore) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let store: DavStore = Arc::new(Mutex::new(HashMap::new()));
        let s = store.clone();
        thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { break };
                let s = s.clone();
                thread::spawn(move || handle_conn(stream, s));
            }
        });
        (addr, store)
    }

    /* ---------- 测试用书籍 ---------- */

    fn write_book(dir: &Path, id: &str, title: &str, updated_at: &str, content: &str) {
        let bd = dir.join("novels").join(id);
        fs::create_dir_all(bd.join("chapters")).unwrap();
        let story = serde_json::json!({
            "id": id,
            "title": title,
            "createdAt": updated_at,
            "updatedAt": updated_at,
            "volumes": [{
                "id": "v1",
                "title": "第一卷",
                "chapters": [{
                    "id": "c1",
                    "title": "第一章",
                    "wordCount": content.chars().count() as u64,
                    "updatedAt": updated_at
                }],
                "outline": ""
            }]
        });
        fs::write(
            bd.join("story.json"),
            serde_json::to_string_pretty(&story).unwrap(),
        )
        .unwrap();
        fs::write(bd.join("chapters").join("c1.md"), content).unwrap();
    }

    fn read_content(dir: &Path, id: &str) -> String {
        fs::read_to_string(
            dir.join("novels")
                .join(id)
                .join("chapters")
                .join("c1.md"),
        )
        .unwrap()
    }

    fn count_books(dir: &Path) -> usize {
        fs::read_dir(dir.join("novels"))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.path().join("story.json").exists())
                    .count()
            })
            .unwrap_or(0)
    }

    fn future_iso(secs: i64) -> String {
        (chrono::Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339()
    }

    /// v4.5：写一张全局文风卡（同步测试用）
    fn write_style(dir: &Path, id: &str, name: &str, updated_at: &str, prose: &str) {
        let card = StyleCard {
            id: id.into(),
            name: name.into(),
            created_at: updated_at.into(),
            updated_at: updated_at.into(),
            prose: prose.into(),
            ..Default::default()
        };
        crate::storage::write_style_library_card(dir, &card).unwrap();
    }

    fn style_prose(dir: &Path, id: &str) -> String {
        crate::storage::load_style_library_core(dir, id)
            .map(|c| c.prose)
            .unwrap_or_default()
    }

    fn style_count(dir: &Path) -> usize {
        crate::storage::list_style_library_core(dir).unwrap().len()
    }

    fn cfg_at(url: &str, last_sync_at: Option<String>) -> WebdavConfig {
        WebdavConfig {
            url: url.to_string(),
            last_sync_at,
            ..Default::default()
        }
    }

    /// 端到端：A 上传 → B 下载 → B 修改上传 → A 拉取 → 两端都改产生冲突副本
    #[tokio::test]
    async fn test_webdav_sync_roundtrip_and_conflict() {
        let (url, _store) = start_fake_dav();
        let base = std::env::temp_dir().join(format!(
            "nw-webdav-it-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let a = base.join("a");
        let b = base.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let id = "11111111-1111-4111-8111-111111111111";

        write_book(&a, id, "测试书", &future_iso(-3600), "第一版");
        let r1 = sync_core(
            &a,
            &WebdavConfig { url: url.clone(), ..Default::default() },
            None,
            true,
        )
        .await
        .expect("首次上传");
        assert_eq!((r1.uploaded, r1.downloaded, r1.conflicts), (1, 0, 0));
        assert!(r1.errors.is_empty(), "{:?}", r1.errors);

        let r2 = sync_core(
            &b,
            &WebdavConfig { url: url.clone(), ..Default::default() },
            None,
            true,
        )
        .await
        .expect("首次下载");
        assert_eq!(
            (r2.uploaded, r2.downloaded),
            (0, 1),
            "errors={:?}",
            r2.errors
        );
        assert_eq!(read_content(&b, id), "第一版");

        // B 修改后上传
        write_book(&b, id, "测试书", &future_iso(3600), "第二版");
        let r3 = sync_core(
            &b,
            &WebdavConfig {
                url: url.clone(),
                last_sync_at: Some(r2.last_sync_at.clone()),
                ..Default::default()
            },
            None,
            true,
        )
        .await
        .expect("B 上传修改");
        assert_eq!(r3.uploaded, 1);

        // A 拉取远端更新
        let r4 = sync_core(
            &a,
            &WebdavConfig {
                url: url.clone(),
                last_sync_at: Some(r1.last_sync_at.clone()),
                ..Default::default()
            },
            None,
            true,
        )
        .await
        .expect("A 拉取更新");
        assert_eq!(r4.downloaded, 1);
        assert_eq!(read_content(&a, id), "第二版");

        // 两端都改：A 先同步应保留远端版本为冲突副本
        write_book(&a, id, "测试书", &future_iso(7200), "A 改");
        let r5 = sync_core(
            &a,
            &WebdavConfig {
                url,
                last_sync_at: Some(r4.last_sync_at),
                ..Default::default()
            },
            None,
            true,
        )
        .await
        .expect("冲突同步");
        assert_eq!(r5.conflicts, 1, "{:?}", r5.errors);
        assert_eq!(read_content(&a, id), "A 改");
        assert_eq!(count_books(&a), 2, "冲突副本应保留为第二本书");

        let _ = fs::remove_dir_all(&base);
    }

    /// 仅上传模式：远端有尚未拉取的更新时必须跳过，不能覆盖对方
    #[tokio::test]
    async fn test_upload_only_skips_when_remote_changed() {
        let (url, _store) = start_fake_dav();
        let base = std::env::temp_dir().join(format!(
            "nw-webdav-uo-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let a = base.join("a");
        let b = base.join("b");
        let c = base.join("c");
        for d in [&a, &b, &c] {
            fs::create_dir_all(d).unwrap();
        }
        let id = "22222222-2222-4222-8222-222222222222";
        write_book(&a, id, "同步书", &future_iso(-3600), "A1");

        let r1 = sync_core(
            &a,
            &WebdavConfig { url: url.clone(), ..Default::default() },
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(r1.uploaded, 1);

        // B 拉取后修改并上传第二版
        let r2 = sync_core(
            &b,
            &WebdavConfig { url: url.clone(), ..Default::default() },
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(r2.downloaded, 1);
        write_book(&b, id, "同步书", &future_iso(3600), "B2");
        let r3 = sync_core(
            &b,
            &WebdavConfig {
                url: url.clone(),
                last_sync_at: Some(r2.last_sync_at.clone()),
                ..Default::default()
            },
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(r3.uploaded, 1);

        // A 本地也改过，但没拉取 B2 → 仅上传模式必须跳过
        write_book(&a, id, "同步书", &future_iso(7200), "A2");
        let r4 = sync_core(
            &a,
            &WebdavConfig {
                url: url.clone(),
                last_sync_at: Some(r1.last_sync_at),
                ..Default::default()
            },
            None,
            false,
        )
        .await
        .unwrap();
        assert_eq!(r4.uploaded, 0, "仅上传模式不应覆盖远端更新");
        assert!(r4.skipped >= 1);

        // 新设备完整同步应拿到 B2，而不是 A2
        let r5 = sync_core(
            &c,
            &WebdavConfig { url, ..Default::default() },
            None,
            true,
        )
        .await
        .unwrap();
        assert_eq!(r5.downloaded, 1);
        assert_eq!(read_content(&c, id), "B2");

        let _ = fs::remove_dir_all(&base);
    }

    /// v4.5：全局文风库端到端同步（上传 → 下载 → 修改同步 → 冲突留副本）
    #[tokio::test]
    async fn test_webdav_sync_styles_roundtrip_and_conflict() {
        let (url, _store) = start_fake_dav();
        let base = std::env::temp_dir().join(format!(
            "nw-webdav-style-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let a = base.join("a");
        let b = base.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let id = "sc_syncstyle1";

        write_style(&a, id, "源文风", &future_iso(-3600), "第一版文笔");
        let r1 = sync_core(&a, &cfg_at(&url, None), None, true)
            .await
            .expect("文风卡首次上传");
        assert_eq!((r1.uploaded, r1.downloaded, r1.conflicts), (1, 0, 0));
        assert!(r1.errors.is_empty(), "{:?}", r1.errors);

        let r2 = sync_core(&b, &cfg_at(&url, None), None, true)
            .await
            .expect("文风卡首次下载");
        assert_eq!(r2.downloaded, 1, "{:?}", r2.errors);
        assert_eq!(style_prose(&b, id), "第一版文笔");

        // B 修改后上传
        write_style(&b, id, "源文风改名", &future_iso(3600), "第二版文笔");
        let r3 = sync_core(&b, &cfg_at(&url, Some(r2.last_sync_at.clone())), None, true)
            .await
            .expect("B 上传文风修改");
        assert_eq!(r3.uploaded, 1, "{:?}", r3.errors);

        // A 拉取远端更新
        let r4 = sync_core(&a, &cfg_at(&url, Some(r1.last_sync_at.clone())), None, true)
            .await
            .expect("A 拉取文风更新");
        assert_eq!(r4.downloaded, 1, "{:?}", r4.errors);
        assert_eq!(style_prose(&a, id), "第二版文笔");

        // 两端都改：A 先同步应保留远端版本为冲突副本
        write_style(&a, id, "A 改文风", &future_iso(7200), "A 改文笔");
        let r5 = sync_core(&a, &cfg_at(&url, Some(r4.last_sync_at.clone())), None, true)
            .await
            .expect("文风冲突同步");
        assert_eq!(r5.conflicts, 1, "{:?}", r5.errors);
        assert_eq!(style_prose(&a, id), "A 改文笔");
        assert_eq!(style_count(&a), 2, "冲突副本应保留为第二张文风卡");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_normalize_base_rejects_empty_and_non_http() {
        assert!(normalize_base("").is_err());
        assert!(normalize_base("ftp://x").is_err());
        assert!(normalize_base("dav.jianguoyun.com/dav").is_err());
    }

    #[test]
    fn test_normalize_base_trims_slash() {
        assert_eq!(
            normalize_base(" https://dav.jianguoyun.com/dav/ ").unwrap(),
            "https://dav.jianguoyun.com/dav"
        );
    }

    #[test]
    fn test_manifest_roundtrip() {
        let mut mf = RemoteManifest {
            format: "nw-sync".into(),
            version: 1,
            updated_at: "2026-12-07T00:00:00Z".into(),
            ..Default::default()
        };
        mf.books.insert(
            "b1".into(),
            RemoteBook {
                id: "b1".into(),
                title: "书".into(),
                updated_at: "2026-12-07T00:00:01Z".into(),
                file_name: "books/b1.nwarc".into(),
            },
        );
        mf.styles.insert(
            "sc_1".into(),
            RemoteStyle {
                id: "sc_1".into(),
                name: "文风".into(),
                updated_at: "2026-12-07T00:00:02Z".into(),
                file_name: "styles/sc_1.json".into(),
            },
        );
        let json = serde_json::to_string(&mf).unwrap();
        assert!(json.contains("\"updatedAt\""));
        assert!(json.contains("\"styles\""));
        let back: RemoteManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(back.books.get("b1").unwrap().title, "书");
        assert_eq!(back.styles.get("sc_1").unwrap().name, "文风");
    }
}
