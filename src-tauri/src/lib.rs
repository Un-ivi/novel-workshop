// 小说工坊 v2.4 — Tauri 2.x 入口
//! 应用核心库：桌面端由 main.rs 调用 `run()`，移动端由 `mobile_entry_point` 进入。
//! 这样 Android/iOS 可以复用全部命令、流水线与存储逻辑。

mod analysis;
#[cfg(target_os = "android")]
mod keystore;
mod audit;
mod book_analysis;
mod characters;
mod cover;
mod archive;
mod foreshadow;
mod inject;
mod lint;
mod llm;
mod inspiration;
mod manuscript;
mod memory;
// perf 仅 dev/test 构建（release 不注册 perf 命令，避免死代码告警）
#[cfg(any(debug_assertions, test))]
mod perf;
mod pipeline;
mod prompt;
mod reference_index;
mod revision;
mod saf;
mod state;
mod storage;
mod types;
mod webdav;
mod worlds;

use std::path::PathBuf;
use tauri::Manager;
#[cfg(desktop)]
use std::path::Path;
#[cfg(desktop)]
use tauri::{WebviewUrl, WebviewWindowBuilder};

/// 计算 WebView2 用户数据目录（仅 debug 构建返回 Some）。
///
/// 背景：Tauri/WebView2 在 Windows 上通过 Win32 API（SHGetKnownFolderPath）
/// 解析用户数据目录，`set_var("LOCALAPPDATA")` 对其无效，因此改用
/// `WebviewWindowBuilder::data_directory` 显式指定项目内目录，
/// 规避受限环境禁写系统 %LOCALAPPDATA% 导致的启动 panic。
#[cfg(desktop)]
fn webview_data_directory() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        // release 构建走系统默认（AppData），不干预
        return None;
    }
    // 项目根 = src-tauri 的上级目录（与 state.rs 开发期数据目录同一来源）
    let project_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("CARGO_MANIFEST_DIR 必须存在父目录")
        .to_path_buf();
    let dir = project_root.join("data").join("appdata");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("创建 WebView2 数据目录失败：{e}（{dir:?}）");
        return None;
    }
    Some(dir)
}

/// 在 setup 阶段手工创建主窗口（tauri.conf.json 中 windows 数组已清空）。
/// 配置与原 tauri.conf.json 的 main 窗口一致：
/// title=小说工坊, 1360x880, min 1024x700, center。
#[cfg(desktop)]
fn create_main_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let mut builder = WebviewWindowBuilder::new(
        app,
        "main",
        // dev 下 devUrl 由 tauri dev 自动接管；打包后加载 dist/index.html
        WebviewUrl::App("index.html".into()),
    )
    .title("小说工坊")
    .inner_size(1360.0, 880.0)
    .min_inner_size(1024.0, 700.0)
    .center();

    // debug 构建重定向 WebView2 数据目录到项目内；release 保持默认
    if let Some(dir) = webview_data_directory() {
        builder = builder.data_directory(dir);
    }

    builder.build()?;
    Ok(())
}

/// v2.3（R4）：release 构建的数据目录 = 系统 AppData（tauri app_data_dir），
/// 并做旧版 CWD/data 一次性迁移；create_dir_all 等失败必须上报。
#[cfg(all(not(mobile), not(debug_assertions)))]
fn init_release_data_dir(app: &tauri::App) -> Result<(), String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("解析应用数据目录失败：{e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建 AppData 目录失败：{e}"))?;
    // v4.1.1：用户自定义数据目录优先；指针文件始终在 AppData，切换后重启仍能找到
    if let Some(custom) = storage::read_data_dir_pointer(&dir) {
        match std::fs::create_dir_all(custom.join("novels")) {
            Ok(()) => {
                // v4.5：启动时把书内旧风格卡汇入全局文风库（幂等）
                storage::migrate_stylecards_to_library(&custom);
                *app.state::<state::AppState>().data_dir.lock().unwrap() = custom;
                return Ok(());
            }
            Err(e) => eprintln!("自定义数据目录不可用，回退默认目录：{e}（{custom:?}）"),
        }
    }
    // v4.0.1（R-07）：identifier 由 .app 改为 .desktop，首次启动迁移旧目录数据
    if let Some(old_dir) = dir.parent().map(|p| p.join("com.novelworkshop.app")) {
        state::migrate_appdata_dir(&dir, &old_dir)?;
    }
    // 迁移旧版数据（exe 启动目录/data → AppData）；失败即报错启动中止
    let legacy = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("data");
    let _migrated = state::migrate_legacy_data(&dir, &legacy)?;
    // 最终确保目录结构就绪（novels/、chapters/、backups/ 由后续命令按需创建）
    std::fs::create_dir_all(dir.join("novels")).map_err(|e| format!("创建数据目录失败：{e}"))?;
    // v4.5：启动时把书内旧风格卡汇入全局文风库（幂等）
    storage::migrate_stylecards_to_library(&dir);
    *app.state::<state::AppState>().data_dir.lock().unwrap() = dir;
    Ok(())
}

/// v4.0.1（R-05）：Tauri 命令注册单一来源——release/debug 共用同一份清单，
/// debug 通过参数追加 perf 实测命令，避免此前两份列表漂移。
macro_rules! app_handlers {
    ($($extra:path),* $(,)?) => {
        tauri::generate_handler![
            // 存储层
            storage::list_books,
            storage::create_book,
            storage::load_story,
            storage::save_story,
            storage::create_chapter,
            storage::create_volume,
            storage::delete_chapter,
            storage::list_trash_chapters,
            storage::restore_trash_chapter,
            storage::empty_trash,
            storage::read_chapter,
            storage::save_chapter,
            storage::set_chapter_hook,
            storage::backup_chapter,
            storage::list_chapter_backups,
            storage::read_chapter_backup,
            storage::restore_chapter_backup,
            storage::export_book,
            storage::export_book_advanced,
            storage::export_epub,
            storage::export_epub_advanced,
            storage::export_outline,
            storage::get_writing_stats,
            storage::style_library_list,
            storage::style_library_save,
            storage::style_library_delete,
            storage::get_data_dir,
            storage::set_data_dir,
            // LLM
            llm::load_config,
            llm::get_budget_overview,
            llm::set_budget,
            llm::save_config,
            llm::list_models,
            llm::llm_run,
            llm::llm_abort,
            llm::llm_generate,
            llm::get_usage,
            // v2.4：每日写作目标（config.json dailyGoal）
            llm::get_daily_goal,
            llm::set_daily_goal,
            // 流水线
            pipeline::run_pipeline,
            pipeline::pipeline_abort,
            // 全书一致性审计
            audit::run_book_audit,
            audit::audit_abort,
            audit::set_audit_issue_status,
            // 伏笔
            foreshadow::ai_recognize_foreshadows,
            foreshadow::foreshadow_crud,
            // 分层记忆
            memory::memory_get,
            memory::memory_update,
            // v4.4：记忆自动维护（单章刷新 / 全书补全 / 中止）
            memory::memory_refresh_chapter,
            memory::memory_refresh_missing,
            memory::memory_refresh_volumes,
            memory::memory_refresh_abort,
            // 人物状态机
            characters::list_character_states,
            characters::update_character_state,
            characters::delete_character_state,
            // v4.1：人物关系（故事地图）
            characters::list_character_relations,
            characters::save_character_relation,
            characters::delete_character_relation,
            // v2.3：书籍分析
            analysis::analyze_book,
            analysis::analysis_abort,
            analysis::analysis_read_txt,
            analysis::get_analysis,
            // v2.4：拆书分析（风格卡）
            book_analysis::style_analyze,
            book_analysis::style_analyze_abort,
            book_analysis::stylecard_fill_characters,
            // v4.7：长书拆解（章节索引 + 按需检索问答）
            reference_index::ref_index_preview,
            reference_index::ref_index_list,
            reference_index::ref_index_start,
            reference_index::ref_index_resume,
            reference_index::ref_index_delete,
            reference_index::ref_index_abort,
            reference_index::ref_index_ask,
            reference_index::ref_index_chapter,
            // v2.5：改稿计划 CRUD（revisions/）
            storage::list_revisions,
            storage::load_revision,
            storage::save_revision,
            storage::delete_revision,
            // v2.5：全书改稿指令
            revision::analyze_revision,
            revision::run_revision,
            revision::revision_abort,
            // v2.5：一致性 lint 本地筛查
            lint::lint_book,
            lint::lint_ai_review,
            // v4.3：存量书稿导入（txt/md）
            manuscript::manuscript_preview,
            manuscript::import_manuscript,
            // v4.3：Android SAF 文件桥接（content:// → 临时文件 / 临时文件 → content://）
            saf::saf_import_temp,
            saf::saf_export_temp,
            saf::saf_publish_temp,
            saf::saf_cleanup_temp,
            // v4.4：WebDAV 同步
            webdav::webdav_config_get,
            webdav::webdav_config_save,
            webdav::webdav_test,
            webdav::webdav_sync,
            webdav::webdav_sync_upload,
            // v2.6：整书备份/导入归档
            archive::export_archive,
            archive::auto_archive_now,
            archive::set_auto_archive,
            archive::dismiss_sync_hint,
            archive::archive_check,
            archive::import_archive,
            // v2.6：多书世界观共享
            worlds::world_list,
            worlds::world_create,
            worlds::world_get,
            worlds::world_save_entry,
            worlds::world_delete_entry,
            worlds::world_delete,
            worlds::world_mount,
            worlds::world_unmount,
            worlds::world_exclude,
            worlds::world_derive,
            worlds::world_sync,
            // v4.0.1（R-09）：世界观独立导入/导出
            worlds::world_export,
            worlds::world_import,
            // v2.6：封面生成
            cover::cover_generate,
            cover::cover_import,
            cover::cover_remove,
            cover::cover_get,
            cover::cover_cancel,
            cover::image_api_get,
            cover::image_api_save,
            // v2.7：备份管理（设置/快照清理）
            storage::backup_settings_get,
            storage::backup_settings_save,
            storage::backup_snapshot_list,
            storage::backup_snapshot_delete,
            // v2.7：世界观条目冲突查询
            worlds::world_entry_conflict,
            // v2.8：灵感模式（访谈/蓝图/成书）
            inspiration::blueprint_draft_get,
            inspiration::blueprint_draft_save,
            inspiration::interview_generate,
            inspiration::blueprint_generate,
            inspiration::inspiration_abort,
            inspiration::blueprint_create_book,
            inspiration::blueprint_read,
            // v2.9：分区重生成 / 追问访谈 / 跨书风格卡 / 多草稿
            inspiration::blueprint_regen_section,
            inspiration::interview_followup,
            inspiration::style_list_all,
            inspiration::blueprint_draft_list,
            inspiration::blueprint_draft_delete,
            // v3.0：多卷规划 / 试写开篇
            inspiration::blueprint_preview_chapter,
            inspiration::blueprint_add_volume,
            inspiration::blueprint_remove_last_volume,
            // v3.1：旧草稿章号一键重排
            inspiration::blueprint_migrate_numbering,
            // v3.1：多卷生产力 + 成本预估
            inspiration::blueprint_insert_volume,
            inspiration::blueprint_move_volume,
            inspiration::blueprint_merge_volume,
            inspiration::blueprint_move_chapter,
            inspiration::blueprint_cost_estimate,
            // dev 构建追加的命令（release 为空）
            $($extra,)*
        ]
    };
}

/// v4.3：移动端数据目录——始终使用系统应用目录（Android 上没有可写的项目 data/）
#[cfg(mobile)]
fn init_mobile_data_dir(app: &tauri::App) -> Result<(), String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("解析应用数据目录失败：{e}"))?;
    std::fs::create_dir_all(dir.join("novels")).map_err(|e| format!("创建数据目录失败：{e}"))?;
    // v4.5：启动时把书内旧风格卡汇入全局文风库（幂等）
    storage::migrate_stylecards_to_library(&dir);
    *app.state::<state::AppState>().data_dir.lock().unwrap() = dir;
    Ok(())
}

/// 启动装配：初始化平台数据目录 → 清理 → 桌面创建主窗口
fn setup_app(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(mobile)]
    init_mobile_data_dir(app).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    #[cfg(all(not(mobile), not(debug_assertions)))]
    init_release_data_dir(app).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    startup_cleanup(app);
    #[cfg(desktop)]
    create_main_window(app)?;
    Ok(())
}

/// 应用入口：桌面由 main.rs 调用，移动端由 Tauri 的 JNI 入口调用。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // v2.5：perf 命令（generate_perf_book/measure_perf_ops）仅 dev 构建注册
    #[cfg(debug_assertions)]
    {
        main_with_perf();
        return;
    }
    #[cfg(not(debug_assertions))]
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(state::AppState::new())
        .invoke_handler(app_handlers!())
        .setup(setup_app)
        .run(tauri::generate_context!())
        .expect("小说工坊启动失败");
}

/// dev 构建入口：在 release 命令清单基础上追加 perf 实测命令
#[cfg(debug_assertions)]
fn main_with_perf() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(state::AppState::new())
        .invoke_handler(app_handlers!(perf::generate_perf_book, perf::measure_perf_ops))
        .setup(setup_app)
        .run(tauri::generate_context!())
        .expect("小说工坊启动失败");
}

/// v2.7：启动清理钩子 —— 按配置清理过期 pre-import 快照 + 清扫 tmp 残骸（静默，不阻塞启动）
fn startup_cleanup(app: &tauri::App) {
    let state = app.state::<state::AppState>();
    let dir = state.data_dir.lock().unwrap().clone();
    if dir.as_os_str().is_empty() {
        return;
    }
    let days = crate::llm::load_app_config_file(&state).snapshot_cleanup_days;
    let removed = storage::cleanup_expired_snapshots(&dir, days);
    storage::cleanup_tmp_files(&dir);
    if removed > 0 {
        eprintln!("启动清理：移除 {removed} 个过期备份快照");
    }

    // v2.10：延迟 5s 后在后台跑自动归档（超期才导出）+ 同步盘一次性提示；失败不影响启动
    let cfg = crate::llm::load_app_config_file(&state);
    if crate::archive::should_auto_archive(&cfg, chrono::Utc::now())
        || (crate::archive::is_sync_dir(&dir) && !cfg.sync_dir_hint_shown)
    {
        let app = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let state = app.state::<crate::state::AppState>();
            let dir = state.data_dir();
            let cfg = crate::llm::load_app_config_file(&state);
            crate::archive::startup_archive(&app, &dir, &cfg);
        });
    }
}
