# 小说工坊 架构文档 v2.7 —— 实用性收尾

> 作者：高见远（软件架构师） | 日期：2026-12-05 | 依据：docs/PRD-v2.7.md
> 基线：v2.6.0 全绿（cargo 230/0、vitest 105/0、tsc 零错）。本文仅描述相对 v2.6 的增量。

## 一、实现方案与技术选型

不引入新依赖、不引入新架构。六项需求全部落在既有模块内，技术选型逐项如下：

### 1. P0-1 pre-import 快照清理策略（Rust storage.rs + archive.rs + 前端 SettingsView）

- **存储位置**：快照在 `<data>/backups/pre-import-<ts>-<bookId>/`（storage.rs:90 `pre_import_snapshot`，目录名格式 `pre-import-{rfc3339 替换 : . 为 -}-{bookId}`）。
- **解析策略**：目录名严格以 `pre-import-` 开头并匹配 `pre-import-<ts>-<bookId>` 结构（`valid_book_id` 校验尾部 bookId），不匹配的目录一律不清理不显示——防止误删用户手建目录。
- **清理时机**：① 应用启动时（main.rs setup 阶段）后台执行一次；② 每次覆盖导入成功后顺带执行。均为异步/低优先级，失败静默（清理失败不阻塞任何主流程）。
- **配置**：`AppConfig` 新增 `snapshotCleanupDays: Option<u32>`（`None` = 永不清理；`Some(7)` 默认）。serde default 保证旧 config.json 零迁移（沿用 v2.4 flatten+default 双向兼容约定）。
- **命令**：`backup_snapshot_list`（列 时间戳/bookId/递归字节数）、`backup_snapshot_delete`（校验名格式后 `remove_dir_all`）、`backup_settings_get/save`（读写清理配置）。清理在 `WRITE_LOCK` 外执行（快照不在书目录内，与书写入无竞争；删除目录是自包含动作）。

### 2. P0-2 封面 url 型响应（Rust cover.rs）

- **响应解析**：`data[0]` 中 `b64_json` 与 `url` 二选一；都无时报 `"该网关返回格式不支持（响应缺少 b64_json / url）"`。
- **下载**：复用 reqwest，独立 client（超时 30s，`PRD 待确认#2` 采 20MB/30s）。双保险：`Content-Length` 预检 >20MB 直接拒绝；流式读取累计字节 >20MB 中途截断报错。
- **管线**：下载字节 → 既有 `normalize_to_png`（解码/缩放）→ `save_cover`（原子落盘）不变。
- **取消**：沿用 `state.cover_token`（CancellationToken），分阶段检查（见 §四 时序图），取消后不覆盖已有 cover.png。
- 请求体仍发送 `response_format: "b64_json"`（多数网关尊重它；对忽略它的网关自然回落 url）。

### 3. P0-3 world_save_entry 误覆盖保护（Rust worlds.rs + 前端 WorldView.tsx）

- **后端**：`world_save_entry` 新增 `overwrite: bool` 参数；新增查询命令 `world_entry_conflict(world_id, entry_id, title) -> WorldEntryConflict { exists, existing_title, name_matches }`。
- **冲突判定**（采 PRD 待确认#4 建议，简化）：目标 id 已存在即视为潜在冲突；`title` 与现有条目相同 → 视为"编辑本条目"直接放行；title 不同 → 必须 `overwrite=true` 才落盘，否则报错 `"条目 id 已存在（现有标题：X）"`。不做内容 diff。
- **前端**：保存前对"有 id 且非本条目原始 id"的保存先调 `world_entry_conflict`；冲突时弹三选一确认框（覆盖 / 另存为新条目=清空 id 重新保存 / 取消）。

### 4. P1-4 归档自动备份提醒（Rust archive.rs/types.rs + 前端 Sidebar）

- **数据源**：全局 `AppConfig` 新增 `lastArchiveAt: Option<String>`（RFC3339）。`export_archive` 成功收尾时、`import_archive` 成功（含 rename 另存与 overwrite）时刷新。全局共享（PRD 待确认#3 采建议）。
- **提醒配置**：`AppConfig` 新增 `archiveReminderEnabled: bool`（serde default true）、`archiveReminderDays: u32`（serde default 7）。
- **命令**：`backup_settings_get` 一并返回 `lastArchiveAt` 与提醒配置；`backup_settings_save` 写回。前端在书列表（Sidebar）按 `now - lastArchiveAt > days` 判断显示温和提醒条，点击触发导出对话框，`×` 仅本会话隐藏（内存态）。`lastArchiveAt` 为 None（从未备份）不打扰。

### 5. P1-5 封面取消粒度细化（Rust cover.rs）

- 取消检查点从"仅请求阶段 select"扩展为四个：请求发出前、收到响应后解析前、下载每个 chunk 后（url 路径）/ b64 解码前、`save_cover` 落盘前。任一命中即返回 `"封面生成已取消"`，不再写文件——`save_cover` 本身不动，在调用前检查，已有 cover.png 天然不被覆盖。
- 前端取消后复位 loading 态（既有 `cover://error` 事件 + 取消错误文案识别即可，无新 UI）。

### 6. P1-6 tmp 残骸防入包回归锁（Rust archive.rs 测试）

- 归档打包实际入口是 `copy_dir_recursive(&book_dir, &tmp_stage, filter_skip)` + `add_dir_to_zip`，tmp 残骸（`tmp-archive-*`、`tmp-import-*`、`*.tmp-*`）位于 data 根目录而非书目录，物理上不会进包——但此不变量目前无测试锁定。
- 补三类测试：① 构造含三类 tmp 名的书目录，断言 `collect_entries`+`add_dir_to_zip` 产物不含它们；② 断言 `cleanup_tmp_files` 清理三类模式文件；③ 断言 `import_archive` 使用的 `tmp-import-*` 目录在成败两路径后均被移除。

### 7. P2 顺手修（不设门禁）

随任务 T7 顺手处理：lint 词表补"死亡"（lint.rs）、改稿批间落盘时序（revision.rs）、切书 abort 改稿任务（前端 store）。

## 二、文件列表（相对 novel-workshop-tauri/）

| 操作 | 路径 | 内容 |
|---|---|---|
| 修改 | `src-tauri/src/types.rs` | `AppConfig` 增 4 字段；新增 `SnapshotInfo`、`BackupSettings`、`WorldEntryConflict` 结构体 |
| 修改 | `src-tauri/src/storage.rs` | 新增 `snapshots_root`、`parse_snapshot_name`、`snapshot_size`、`cleanup_expired_snapshots`、快照列表/删除辅助函数 |
| 修改 | `src-tauri/src/cover.rs` | 响应解析 b64/url 二选一、`download_image`、分阶段取消检查、错误文案 |
| 修改 | `src-tauri/src/worlds.rs` | `world_save_entry` 加 `overwrite` 参数、新增 `world_entry_conflict` 命令 |
| 修改 | `src-tauri/src/archive.rs` | 导出/导入成功刷新 `lastArchiveAt`；新增 tmp 回归锁测试 |
| 修改 | `src-tauri/src/llm.rs` | 新增 `backup_settings_get` / `backup_settings_save` / `backup_snapshot_list` / `backup_snapshot_delete` 命令的配置读写部分（或直接放 storage.rs，见 T1） |
| 修改 | `src-tauri/src/main.rs` | setup 挂启动清理；invoke_handler 注册 5 个新命令 |
| 修改 | `src-tauri/src/lint.rs`、`revision.rs` | 顺手修（P3） |
| 修改 | `src/api/tauri.ts` | 新 API：`backupSettingsGet/Save`、`backupSnapshotList/Delete`、`worldEntryConflict`；`worldSaveEntry` 加 overwrite 参数；类型定义 |
| 修改 | `src/components/SettingsView.tsx` | 新增"备份管理"折叠区（快照列表+手动删除+清理天数选择 7/30/永不）与"备份提醒"项（开关+天数） |
| 修改 | `src/components/WorldView.tsx` | 保存前冲突检查 + 三选一确认框 + 另存为新条目 |
| 修改 | `src/components/Sidebar.tsx` | 归档提醒条（超期未备份时显示，点击直达导出，× 本会话隐藏） |
| 修改 | `src/store.ts` | `lastArchiveAt` / 备份设置状态 |
| 修改 | `src/shared/types.ts` | 前端类型：`BackupSettings`、`SnapshotInfo`、`WorldEntryConflict` |

不新增文件；不新增 Cargo/npm 依赖（reqwest、zip、chrono、base64、uuid、tokio-util 均已有；前端无新库）。

## 三、数据结构与接口（类图）

```mermaid
classDiagram
    class AppConfig {
        +LlmConfig llm[flatten]
        +u32 dailyGoal
        +Option~ImageApiConfig~ imageApi
        +Option~u32~ snapshotCleanupDays
        +Option~String~ lastArchiveAt
        +bool archiveReminderEnabled
        +u32 archiveReminderDays
    }
    class SnapshotInfo {
        +String name
        +String bookId
        +String createdAt
        +u64 sizeBytes
    }
    class BackupSettings {
        +Option~String~ lastArchiveAt
        +Option~u32~ snapshotCleanupDays
        +bool archiveReminderEnabled
        +u32 archiveReminderDays
    }
    class WorldEntryConflict {
        +bool exists
        +String existingTitle
        +bool nameMatches
    }
    class CoverResult {
        +bool ok
        +Option~String~ path
        +Option~String~ error
    }
    class ImageApiConfig {
        +String baseUrl
        +String apiKey
        +String model
        +Option~String~ size
    }
    class WorldEntry {
        +String id
        +String kind
        +String title
        +Vec~String~ aliases
        +Vec~CardField~ fields
        +Option~String~ notes
        +String updatedAt
    }
    AppConfig *-- ImageApiConfig
    BackupSettings ..* AppConfig : 同源投影
    SnapshotInfo .. storage.rs : backup_snapshot_list 返回
    WorldEntryConflict .. worlds.rs : world_entry_conflict 返回
    CoverResult .. cover.rs : cover_generate / cover_import 返回
```

**新增/变更 Tauri 命令签名**（Rust 端，camelCase）：

| 命令 | 签名 | 返回 |
|---|---|---|
| `backup_settings_get` | `()` | `BackupSettings` |
| `backup_settings_save` | `(snapshotCleanupDays: Option<u32>, archiveReminderEnabled: bool, archiveReminderDays: u32)` | `()` |
| `backup_snapshot_list` | `()` | `Vec<SnapshotInfo>` |
| `backup_snapshot_delete` | `(name: String)` | `()` |
| `world_entry_conflict` | `(worldId, entryId, title)` | `WorldEntryConflict` |
| `world_save_entry`（变更） | `(worldId, entry, overwrite: bool)` | `WorldEntry` |

## 四、程序调用流程（时序图）

### 1. 封面生成（url 路径 + 分阶段取消）

```mermaid
sequenceDiagram
    participant UI as CoverPanel(前端)
    participant R as cover.rs
    participant GW as 图像网关
    participant IMG as 图片CDN
    participant FS as 磁盘

    UI->>R: cover_generate(bookId, prompt)
    R->>GW: POST /images/generations (response_format=b64_json)
    Note over R: 取消点①：请求期间 select token.cancelled()
    GW-->>R: 200 {data:[{url:...}]}（无 b64_json）
    Note over R: 取消点②：解析前检查
    R->>R: 解析 b64_json / url 二选一
    R->>IMG: GET url（独立 client, 30s 超时）
    R->>R: Content-Length 预检 ≤20MB
    loop 流式读取
        IMG-->>R: chunk
        R->>R: 累计 ≤20MB + 取消点③（每 chunk 后）
    end
    Note over R: 取消点④：save_cover 落盘前检查（取消则不动已有 cover.png）
    R->>FS: normalize_to_png → tmp + rename 原子落盘
    R-->>UI: Ok(path) / Err("封面生成已取消") / Err("网关返回格式不支持")
    R-->>UI: emit cover://done | cover://error
```

### 2. 世界观条目保存（冲突三选一）

```mermaid
sequenceDiagram
    participant UI as WorldView
    participant R as worlds.rs
    UI->>R: world_entry_conflict(worldId, entryId, title)
    alt id 不存在 或 title 与现有相同
        R-->>UI: {exists:false} 或 {exists:true, nameMatches:true}
        UI->>R: world_save_entry(worldId, entry, overwrite=true)
        R->>R: 直接 upsert
    else id 存在且 title 不同
        R-->>UI: {exists:true, existingTitle:X, nameMatches:false}
        UI->>UI: 确认框：覆盖 / 另存新条目 / 取消
        alt 覆盖
            UI->>R: world_save_entry(..., overwrite=true)
        else 另存
            UI->>R: world_save_entry(id:"", ..., overwrite=true)
            R->>R: 生成新 we_ id 落盘
        end
    end
    R-->>UI: Ok(entry) + emit world://updated
```

### 3. 快照自动清理 + 备份提醒

```mermaid
sequenceDiagram
    participant App as main.rs setup
    participant S as storage.rs
    participant C as config.json
    participant IA as import/export_archive
    participant SB as Sidebar(前端)

    App->>C: load AppConfig
    App->>S: cleanup_expired_snapshots(dir, days)
    Note over S: days=None 跳过；遍历 backups/ 解析 pre-import-<ts>-<bookId>；过期则 remove_dir_all；失败静默
    IA->>C: 成功后 save_app_config(lastArchiveAt=now)（导入还先触发一次清理）
    SB->>S: backup_settings_get()
    SB->>SB: now - lastArchiveAt > days 且 enabled 且 lastArchiveAt 非空 → 显示提醒条
    SB->>IA: 点击提醒 → 打开导出对话框
```

## 五、任务列表（实现顺序，含依赖）

| # | 任务 | 文件 | 依赖 |
|---|---|---|---|
| T1 | **配置层**：AppConfig 增 4 字段（serde default 零迁移）+ `BackupSettings`/`SnapshotInfo` 类型 + `backup_settings_get/save` 命令 + main.rs 注册；补 AppConfig serde 兼容测试 | types.rs, llm.rs, main.rs | — |
| T2 | **快照管理后端**：`snapshots_root`/`parse_snapshot_name`（严格校验）/`snapshot_size`/`cleanup_expired_snapshots` + `backup_snapshot_list`/`backup_snapshot_delete` 命令 + 启动清理钩子 + 单测（含手建目录不删、非法名跳过、7/30/永不三态） | storage.rs, main.rs | T1 |
| T3 | **归档时间戳**：export_archive / import_archive 成功路径刷新 `lastArchiveAt`（config 读-改-写）；补测试 | archive.rs | T1 |
| T4 | **tmp 回归锁**：三类 tmp 模式不入包/清理测试 ×3 | archive.rs | — （可与 T3 并行，同文件建议 T3 后） |
| T5 | **封面 url 支持 + 取消细化**：响应二选一解析、`download_image`（20MB/30s/流式上限）、四阶段取消检查、错误文案；单测（解析二选一、大小上限常量、取消不落盘路径的函数级测试） | cover.rs | — |
| T6 | **world_save_entry 冲突保护后端**：`overwrite` 参数 + `world_entry_conflict` 命令 + 单测（同 id 同名放行、同 id 异名拒、overwrite=true 放行、新建不受影响） | worlds.rs | — |
| T7 | **顺手修（P3，不设门禁）**：lint 词表补"死亡"；改稿批间落盘时序；切书 abort 改稿任务 | lint.rs, revision.rs, store.ts | — |
| T8 | **前端 API + 状态**：tauri.ts 新命令封装与类型；store.ts 增备份设置/lastArchiveAt | api/tauri.ts, store.ts, shared/types.ts | T1–T3, T5, T6 |
| T9 | **设置页备份管理区**：快照列表（时间/大小/删除）+ 清理天数选择（7/30/永不）+ "备份提醒"开关与天数 | SettingsView.tsx | T8 |
| T10 | **WorldView 冲突三选一**：保存前冲突检查、覆盖/另存/取消确认框 | WorldView.tsx | T8 |
| T11 | **Sidebar 备份提醒条**：超期判断、点击直达导出、× 本会话隐藏、从未备份不打扰 | Sidebar.tsx | T8 |
| T12 | **回归收尾**：cargo test / vitest / tsc 全绿；PRD 验收点核对 | — | T2–T11 |

## 六、依赖包列表

无新增。既有沿用：Rust——tauri 2.x、tokio、tokio-util（CancellationToken）、reqwest（json/stream）、zip、chrono、base64、uuid、serde/serde_json、image；前端——react 18、zustand、tailwind、vitest。

## 七、共享知识（跨文件约定）

1. **config.json 兼容铁律**：`AppConfig` 所有新字段必须带 serde default 且 camelCase；旧文件零迁移双向兼容（`#[serde(flatten)]` 的 llm 展平不动）。
2. **快照目录名契约**：`pre-import-<rfc3339 中 : . 换 ->-<bookId>`，由 `pre_import_snapshot` 生成；解析函数是唯一合法消费方，非此格式的 backups/ 子目录视为用户数据不碰。
3. **原子写**：所有 config/story/条目写盘一律 `atomic_write`（tmp+rename）；封面用 `save_cover` 既有原子路径，本轮不改其内部实现。
4. **取消令牌**：封面取消统一走 `state.cover_token`（`tokio_util::sync::CancellationToken`），`cover_cancel` 是唯一取消入口；检查点必须发生在任何 `fs::write`/`rename` 之前。
5. **WRITE_LOCK 语义**：书数据替换在 `write_lock()` 内；快照清理/快照删除在锁外（不触碰书目录）。config 读-改-写沿用 `load_app_config_file`/`save_app_config_file`（其内部已有互斥约定）。
6. **错误文案规范**：面向用户中文短句，url 不支持时报错须含"该网关返回格式不支持"；取消统一报"封面生成已取消"（前端据此复位）。
7. **事件**：沿用 `cover://done|error`、`archive://done|error|progress`、`world://updated`，不新增事件。
8. **命令注册**：所有新命令在 main.rs `invoke_handler` 同步登记；前端唯一入口 `src/api/tauri.ts`（组件不得直接 invoke）。
9. **测试位置**：Rust 单测在各模块 `#[cfg(test)] mod tests`；前端 vitest 在 `src/shared/*.test.ts`；新配置字段必须补 serde 兼容往返测试。

## 八、待明确事项

1. ~~快照清理默认 7 天~~、~~QA 后直接打包~~：已由主理人拍板，无遗留。
2. **快照自动清理的时间源**：目录名内时间戳（rfc3339）而非目录 mtime——Windows 下 mtime 可能被复制操作刷新，不可靠。按目录名时间戳实现，如对旧快照（v2.6 生成的）解析失败则跳过不删，仅提示用户可手动删除。**默认如此实现，如不同意请指出**。
3. **20MB/30s 下载上限**：按 PRD 待确认#2 建议值落地为常量（`MAX_DOWNLOAD_BYTES` / `DOWNLOAD_TIMEOUT_SECS`），后续可只调常量。
4. **`backup_settings_get/save` 放置模块**：倾向放 storage.rs（快照逻辑同处），llm.rs 只保留既有 config 读写复用。实现时定夺，不影响接口。
5. **world_entry_conflict 与 world_save_entry 的 TOCTOU**：查询与保存之间条目可能被改——保存端最终以 `overwrite` 参数为准兜底（后端强制校验），前端提示仅是体验优化，无双写风险。
