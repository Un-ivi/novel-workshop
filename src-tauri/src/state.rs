//! 全局应用状态：数据目录、LLM 任务取消令牌、流水线/审计/分析取消令牌
//! v2.3（R4）：release 构建数据目录 = 系统 AppData（tauri app_data_dir），
//! 首次启动自动迁移旧版 CWD/data 数据；debug 构建保持项目 data/ 不变

use std::{collections::HashMap, path::PathBuf, sync::Mutex};

use tokio_util::sync::CancellationToken;

/// 取消令牌槽：(令牌, 代数)。代数用于 RAII 守卫"只释放自己那一代"
pub type TokenSlot = Mutex<Option<(CancellationToken, u64)>>;

pub struct AppState {
    /// 数据目录（开发期默认项目根 data/，可通过 set_data_dir 覆盖）
    pub data_dir: Mutex<PathBuf>,
    /// 进行中的流式 LLM 任务：requestId → 取消令牌
    pub llm_tasks: Mutex<HashMap<String, CancellationToken>>,
    /// 当前流水线任务的取消令牌（同一时刻只允许一条流水线）
    pub pipeline_token: TokenSlot,
    /// 当前审计任务的取消令牌（同一时刻只允许一次审计）
    pub audit_token: TokenSlot,
    /// 当前书籍分析任务的取消令牌（同一时刻只允许一次分析，v2.3）
    pub analysis_token: TokenSlot,
    /// 当前拆书分析任务的取消令牌（同一时刻只允许一次拆书，v2.4）
    pub stylecard_token: TokenSlot,
    /// 当前改稿执行任务的取消令牌（同一时刻只允许一次改稿执行，v2.5）
    pub revision_token: TokenSlot,
    /// 当前封面生成任务的取消令牌（同一时刻只允许一次生成，v2.6；120s 超时可取消）
    pub cover_token: TokenSlot,
    /// 当前灵感任务（访谈/蓝图生成共用，互斥）的取消令牌（v2.8）
    pub inspiration_token: TokenSlot,
    /// 当前记忆维护任务的取消令牌（v4.4）
    pub memory_token: TokenSlot,
    /// 当前长书索引任务的取消令牌（v4.7）
    pub refindex_token: TokenSlot,
}

impl AppState {
    pub fn new() -> Self {
        // 开发期：项目根目录 data/（与 v1 Electron 版一致，用户可见可直接备份）。
        // release 的目录由 main.rs setup 阶段解析 app_data_dir 后填入（需要 AppHandle）。
        let dir = if cfg!(debug_assertions) {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map(|p| p.join("data"))
                .unwrap_or_else(|| PathBuf::from("data"))
        } else {
            PathBuf::new()
        };
        if cfg!(debug_assertions) {
            if let Err(e) = std::fs::create_dir_all(dir.join("novels")) {
                eprintln!("创建数据目录失败：{e}（{:?}）", dir.join("novels"));
            }
        }
        Self {
            data_dir: Mutex::new(dir),
            llm_tasks: Mutex::new(HashMap::new()),
            pipeline_token: Mutex::new(None),
            audit_token: Mutex::new(None),
            analysis_token: Mutex::new(None),
            stylecard_token: Mutex::new(None),
            revision_token: Mutex::new(None),
            cover_token: Mutex::new(None),
            inspiration_token: Mutex::new(None),
            memory_token: Mutex::new(None),
            refindex_token: Mutex::new(None),
        }
    }

    /// 取当前数据目录快照
    pub fn data_dir(&self) -> PathBuf {
        self.data_dir.lock().unwrap().clone()
    }
}

/// v2.9.5：取消令牌槽的 RAII 占用守卫。
/// 此前各任务 `占槽 → 跑任务 → *slot = None` 三段式：任务体 panic 时 `None` 永不执行，
/// 该功能此后永远报"已有任务在运行中"，只能重启应用。
/// 守卫在 Drop 时释放槽（正常返回、`?` 早退、panic 展开都会走到），且**只释放自己那一代**——
/// 防止收尾方误清掉别的任务刚占的令牌。
pub struct TokenGuard<'a> {
    slot: &'a TokenSlot,
    gen: u64,
    token: CancellationToken,
}

impl std::fmt::Debug for TokenGuard<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenGuard").field("gen", &self.gen).finish_non_exhaustive()
    }
}

static TOKEN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl<'a> TokenGuard<'a> {
    /// 占用槽：已有任务则 Err（文案由调用方给定）
    pub fn acquire(slot: &'a TokenSlot, busy_msg: &str) -> Result<Self, String> {
        let mut g = slot.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some() {
            return Err(busy_msg.to_string());
        }
        let gen = TOKEN_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let token = CancellationToken::new();
        *g = Some((token.clone(), gen));
        Ok(TokenGuard { slot, gen, token })
    }

    pub fn token(&self) -> &CancellationToken {
        &self.token
    }

    /// 取消槽里当前的令牌（供 abort 调用）。令牌留在槽里，由持有者的 guard 释放
    pub fn cancel_slot(slot: &TokenSlot) {
        if let Some((t, _)) = slot.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            t.cancel();
        }
    }
}

impl Drop for TokenGuard<'_> {
    fn drop(&mut self) {
        let mut g = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        // 只释放自己占的那一代：槽里若已被换成别的任务（gen 不同），不动它
        if g.as_ref().map(|(_, gen)| *gen == self.gen).unwrap_or(false) {
            *g = None;
        }
    }
}

/// v2.3（R4）旧版数据迁移：
/// - 新目录 novels/ 为空（没有任何 story.json）且旧目录（exe 启动目录/data）存在书籍时，
///   把旧 novels/* 与 config.json 复制到新目录（已存在的目标文件跳过，不覆盖新数据）。
/// - create_dir_all 等错误必须上报，不能吞掉。
pub fn migrate_legacy_data(new_dir: &std::path::Path, legacy_dir: &std::path::Path) -> Result<bool, String> {
    let new_novels = new_dir.join("novels");
    std::fs::create_dir_all(&new_novels).map_err(|e| format!("创建数据目录失败：{e}（{}）", new_novels.display()))?;

    let legacy_novels = legacy_dir.join("novels");
    let has_legacy_books = std::fs::read_dir(&legacy_novels)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .any(|e| e.path().join("story.json").exists())
        })
        .unwrap_or(false);
    if !has_legacy_books {
        return Ok(false);
    }
    // 新目录已有书则视为已迁移/已使用，跳过（避免覆盖用户数据）
    let new_has_books = std::fs::read_dir(&new_novels)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .any(|e| e.path().join("story.json").exists())
        })
        .unwrap_or(false);
    if new_has_books {
        return Ok(false);
    }

    // 复制整棵 novels 树（已存在的文件跳过）
    copy_tree_skip_existing(&legacy_novels, &new_novels)?;
    // config.json（API Key 等本地配置）
    let legacy_cfg = legacy_dir.join("config.json");
    let new_cfg = new_dir.join("config.json");
    if legacy_cfg.exists() && !new_cfg.exists() {
        std::fs::copy(&legacy_cfg, &new_cfg).map_err(|e| format!("迁移 config.json 失败：{e}"))?;
    }
    eprintln!("已迁移旧版数据：{} → {}", legacy_dir.display(), new_dir.display());
    Ok(true)
}

/// 递归复制目录；目标已存在的文件跳过；IO 错误上报
fn copy_tree_skip_existing(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败：{e}（{}）", dst.display()))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("读取目录失败：{e}（{}）", src.display()))? {
        let entry = entry.map_err(|e| format!("遍历目录失败：{e}"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_tree_skip_existing(&from, &to)?;
        } else if !to.exists() {
            std::fs::copy(&from, &to).map_err(|e| format!("复制文件失败：{e}（{}）", from.display()))?;
        }
    }
    Ok(())
}

/// v4.0.1（R-07）：bundle identifier 从 com.novelworkshop.app 改为 com.novelworkshop.desktop 后，
/// 发布版首次启动把旧 AppData 目录整体复制到新目录（只复制、不删除旧数据）。
/// 仅当新目录尚未使用（无 config.json 且无任何书籍）且旧目录存在时执行。
pub fn migrate_appdata_dir(new_dir: &std::path::Path, old_dir: &std::path::Path) -> Result<bool, String> {
    if !old_dir.exists() {
        return Ok(false);
    }
    let new_has_books = std::fs::read_dir(new_dir.join("novels"))
        .map(|rd| rd.filter_map(|e| e.ok()).any(|e| e.path().join("story.json").exists()))
        .unwrap_or(false);
    if new_has_books || new_dir.join("config.json").exists() {
        return Ok(false); // 新目录已使用，不覆盖
    }
    copy_tree_skip_existing(old_dir, new_dir)?;
    eprintln!("已迁移旧 AppData 数据目录：{} → {}", old_dir.display(), new_dir.display());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nw-state-test-{tag}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple()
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

    fn make_legacy_book(root: &Path, id: &str, title: &str) {
        let dir = root.join("novels").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("story.json"), format!(r#"{{"id":"{id}","title":"{title}"}}"#)).unwrap();
        fs::write(root.join("config.json"), r#"{"apiKey":"sk-old"}"#).unwrap();
    }

    #[test]
    fn test_migrate_copies_legacy_books_when_new_empty() {
        let legacy = TempDir::new("mig-legacy");
        let new = TempDir::new("mig-new");
        make_legacy_book(legacy.path(), "book-a", "旧书甲");
        make_legacy_book(legacy.path(), "book-b", "旧书乙");
        let migrated = migrate_legacy_data(new.path(), legacy.path()).unwrap();
        assert!(migrated, "新目录为空且旧目录有书 → 应执行迁移");
        assert!(new.path().join("novels/book-a/story.json").exists());
        assert!(new.path().join("novels/book-b/story.json").exists());
        assert!(new.path().join("config.json").exists());
        let cfg = fs::read_to_string(new.path().join("config.json")).unwrap();
        assert!(cfg.contains("sk-old"));
    }

    #[test]
    fn test_migrate_noop_when_new_dir_has_books() {
        let legacy = TempDir::new("mig2-legacy");
        let new = TempDir::new("mig2-new");
        make_legacy_book(legacy.path(), "book-old", "旧书");
        // 新目录已有一本书
        make_legacy_book(new.path(), "book-new", "新书");
        let migrated = migrate_legacy_data(new.path(), legacy.path()).unwrap();
        assert!(!migrated, "新目录已有书 → 不应迁移覆盖");
        assert!(!new.path().join("novels/book-old").exists(), "旧书不应被复制进来");
    }

    #[test]
    fn test_migrate_noop_when_legacy_empty_or_missing() {
        let legacy = TempDir::new("mig3-legacy");
        let new = TempDir::new("mig3-new");
        // 旧目录不存在
        let missing = legacy.path().join("does-not-exist");
        assert!(!migrate_legacy_data(new.path(), &missing).unwrap());
        // 旧 novels 存在但没有书
        fs::create_dir_all(legacy.path().join("novels")).unwrap();
        assert!(!migrate_legacy_data(new.path(), legacy.path()).unwrap());
    }

    /// v4.0.1（R-07）：identifier 变更后旧 AppData 目录整体迁移，新目录已使用则跳过
    #[test]
    fn test_migrate_appdata_dir_copies_and_skips_when_used() {
        let old = TempDir::new("appdata-old");
        let new = TempDir::new("appdata-new");
        make_legacy_book(old.path(), "book-old", "旧书");
        fs::create_dir_all(old.path().join("backups")).unwrap();
        fs::write(old.path().join("backups/snap.zip"), b"zip").unwrap();

        let migrated = migrate_appdata_dir(new.path(), old.path()).unwrap();
        assert!(migrated, "新目录为空 → 应复制旧 AppData");
        assert!(new.path().join("novels/book-old/story.json").exists());
        assert!(new.path().join("backups/snap.zip").exists());
        assert!(new.path().join("config.json").exists());

        // 再跑一次：新目录已使用 → 不重复复制
        assert!(!migrate_appdata_dir(new.path(), old.path()).unwrap());
        // 旧目录不存在 → false
        assert!(!migrate_appdata_dir(new.path(), &old.path().join("missing")).unwrap());
    }

    #[test]
    fn test_migrate_preserves_existing_new_files() {
        let legacy = TempDir::new("mig4-legacy");
        let new = TempDir::new("mig4-new");
        make_legacy_book(legacy.path(), "book-a", "旧书");
        // 新目录同 id 但内容不同（比如用户已在新位置改过）→ 跳过不覆盖
        let dir = new.path().join("novels/book-a");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("story.json"), r#"{"id":"book-a","title":"新版"}"#).unwrap();
        let migrated = migrate_legacy_data(new.path(), legacy.path()).unwrap();
        assert!(!migrated, "新目录已有书（即使同 id）→ 整体跳过");
        let raw = fs::read_to_string(dir.join("story.json")).unwrap();
        assert!(raw.contains("新版"), "已有文件不被覆盖");
    }

    /* ----- v2.9.5：令牌槽 RAII 守卫 ----- */

    #[test]
    fn test_token_guard_releases_on_drop_and_rejects_double_acquire() {
        let slot: TokenSlot = Mutex::new(None);
        let g1 = TokenGuard::acquire(&slot, "忙").unwrap();
        // 守卫存活期间 → 第二次拒绝
        let err = TokenGuard::acquire(&slot, "已有任务在运行中").unwrap_err();
        assert_eq!(err, "已有任务在运行中");
        assert!(slot.lock().unwrap().is_some());
        // 守卫 drop → 槽释放，可再次占用
        drop(g1);
        assert!(slot.lock().unwrap().is_none(), "drop 后槽必须释放");
        let g2 = TokenGuard::acquire(&slot, "忙").unwrap();
        assert!(!g2.token().is_cancelled());
        drop(g2);
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn test_token_guard_cancel_slot_cancles_but_keeps_slot() {
        let slot: TokenSlot = Mutex::new(None);
        let g = TokenGuard::acquire(&slot, "忙").unwrap();
        TokenGuard::cancel_slot(&slot);
        assert!(g.token().is_cancelled(), "cancel_slot 取消持有者的令牌");
        assert!(slot.lock().unwrap().is_some(), "槽仍被占用（由 guard 释放，而非 abort）");
        drop(g);
        assert!(slot.lock().unwrap().is_none());
        // 取消后可再次占用
        assert!(TokenGuard::acquire(&slot, "忙").is_ok());
    }

    /// panic 展开也能释放：用 catch_unwind 模拟任务体 panic
    #[test]
    fn test_token_guard_releases_on_panic() {
        let slot: std::sync::Arc<TokenSlot> = std::sync::Arc::new(Mutex::new(None));
        let slot2 = slot.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _g = TokenGuard::acquire(&slot2, "忙").unwrap();
            panic!("模拟任务体 panic");
        }));
        assert!(result.is_err(), "panic 应被捕获");
        assert!(slot.lock().unwrap().is_none(), "panic 后槽必须释放，否则该功能永久「任务进行中」");
    }

    /// 代数守卫：旧 guard 不会误清掉新任务占的槽
    #[test]
    fn test_token_guard_only_releases_own_generation() {
        let slot: TokenSlot = Mutex::new(None);
        let g1 = TokenGuard::acquire(&slot, "忙").unwrap();
        // 模拟外部强行把槽换掉（例如另一路径直接写入），再 drop g1
        {
            let mut s = slot.lock().unwrap();
            *s = Some((CancellationToken::new(), 999));
        }
        drop(g1);
        let s = slot.lock().unwrap();
        assert!(s.is_some(), "g1 不应清掉别的代");
        assert_eq!(s.as_ref().unwrap().1, 999);
    }
}
