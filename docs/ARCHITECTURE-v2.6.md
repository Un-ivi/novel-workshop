# 小说工坊 v2.6.0 增量架构设计 + 任务分解

> 作者：高见远（Gao）· 架构师 | 日期：2026-12-31 | 基于 PRD-v2.6 与 ARCHITECTURE-v2 / v2.4 / v2.5
> PRD 第六节 6 个待确认项裁决（均取保守方案）：
> ① **zip crate（deflate）**——正文/JSON 全文本，deflate 收益 60-80%，体积增量约 +1MB 可接受（见 §1.0）。
> ② **归档仅手动入口**，不做自动备份提醒（反馈后再议）。
> ③ **WorldEntry.type 与知识库类型枚举对齐**（character/faction/location/rule/misc 为知识库枚举超集，注入时一套语义，不做双映射）。
> ④ **派生副本记录 derivedFrom: Option\<String\>**（成本≈0，为 v2.7 回写预留）。
> ⑤ **封面长边固定 2048px**，不做用户可调（EPUB 平台 1600-2500 范围内）。
> ⑥ **覆盖快照存 `novels/<书>/versions/pre-import-<ts>/`**（可回滚，纳入既有备份体系）。

---

## Part A：系统设计

### 0. zip crate 选型裁决

**采用 `zip` crate 0.6.x，压缩方式 deflate。**

| 维度 | zip crate (deflate) | 零依赖 STORE-only |
|---|---|---|
| 体积 | 文本压缩 60-80%，50MB 书 → ~12MB 归档 | 原样 50MB，网盘/传输成本高 |
| 依赖增量 | zip + flate2/miniz_oxide（miniz_oxide 纯 Rust 无 C 工具链风险），编译增 ~30s，二进制 +~1MB | 0 |
| 实现 | write_zip/read_zip 十几行成熟 API，含 CRC 校验 | 自写 zip 结构解析（中央目录/local header/data descriptor），导入路径易埋雷 |

裁决理由：本项目二进制已含 Tauri+reqwest，+1MB 相对增益小；导入解析自写 zip 属高危（一个 off-by-one 坏整书恢复），**宁可依赖不冒险**。Cargo.toml 加 `zip = "0.6"`（default features 含 deflate），关闭 aes-zip 特性减小体积。

### 1. 实现方案与模块归属（三功能）

全部复用既有骨架（storage.rs WRITE_LOCK / 原子写 / 5 份滚动备份、llm.rs 同步通道 + parse_llm_json、`域://事件` 命名、AppState CancellationToken、防穿越 id 校验），除 zip 外零新增依赖。

#### 1.1 整书备份/导出归档 —— 新 Rust 模块 `archive.rs`

| 点 | 设计 |
|---|---|
| 导出 `export_archive(bookId, targetPath, opts)` | 持 WRITE_LOCK 收集 `novels/<书>/` 全目录文件清单（walk，排除 `*.tmp`），构造 ArchiveManifest（formatVersion=1，entries 含相对路径数组，checksum=sha256 异或/拼接全文件 sha256——用 zip crate 读回校验，**不引入 sha2 依赖**：checksum 字段 v1 置空串，导入时逐文件 CRC 校验兜底，保守方案：**v1 不做全档 sha256，依赖 zip 内建 CRC32 + manifest entries 对账**）；逐文件 `zip.add_file` deflate，manifest 最后写入；opts `{includeVersions: bool}` 默认 true，P2 轻量模式复用同参数；进度按已打包字节/总字节 emit `archive://progress`。目标路径经 dialog 插件由前端传入（tauri dialog 既有用法） |
| 校验预检 `archive_check(path)` | 只读打开 zip → 读 manifest.json → 返回 `{formatVersion, appVersion, bookName, bookId, entryCount, missingDirs[], compatible}`，不落盘。formatVersion > 1 → 拒绝；< 1 不存在（v1 首版） |
| 导入 `import_archive(path, mode, newBookName?)` | ①解包到 `data/tmp-import-<ts>/` ②manifest entries 对账，缺失目录按代码内默认结构补齐 ③`story.json` 可 parse 校验（拿 bookId/bookName）④冲突：mode = `overwrite`（先整目录 copy 到 `versions/pre-import-<ts>/` 快照，再 rename 原子替换）/ `rename`（bookId 重生成、bookName 加后缀、目录名 Rust 生成）/ `cancel` 由前端在 archive_check 结果上先问用户 ⑤失败整体回滚：临时目录删除、快照还原，emit `archive://error`。全程持 WRITE_LOCK 的仅替换瞬间 |
| 事件 | `archive://progress` / `archive://done` / `archive://error`（payload 含 `{phase, current, total}`） |

#### 1.2 多书世界观共享 —— 新 Rust 模块 `worlds.rs` + storage 扩展

| 点 | 设计 |
|---|---|
| 存储 | 顶层 `shared-worlds/<worldId>/world.json`（库元信息）+ `entries/<entryId>.json`（独立 JSON，与 v2.4 风格卡同构）。worldId/entryId 由 Rust 生成（`w_`/`e_` 前缀），过 is_valid_stylecard_id 同款校验 |
| CRUD | worlds.rs 提供 world_list / world_create / world_save_entry / world_delete_entry / world_delete（删除前查挂载书清单返回，前端二次确认）/ world_get |
| 挂载 | `Story.sharedRefs: Vec<WorldRef>`（serde default 新字段），WorldRef `{worldId, excluded: Vec<String>, syncedAt: Option<String>}`；命令 world_mount(bookId, worldId) / world_unmount / world_exclude(bookId, worldId, entryId) |
| 注入 | prompt.rs 新 `world_inject_block`：读挂载库全部条目（排除 excluded），**拼接在本书设定块之后**，每条标注 `[共享·<库名>]`；同名条目本书优先（共享条目被本书同名条目覆盖则不输出，Rust 侧按 name 去重） |
| 同步 | `world_sync(bookId)`：比对书侧 syncedAt 与各 entry.updatedAt，刷新 syncedAt = now（条目只读引用、实时读盘，无本地副本，"同步"= 清零提示）；上游更新提示 = 前端对比 syncedAt/updatedAt 计数徽标 |
| 派生副本 | `world_derive(bookId, worldId, entryId)`：读共享条目 → 复制为本书设定卡（新 id，`derivedFrom: Option<String>` 记来源，`worldSourceName` 记库名），此后独立编辑不回写 |
| 事件 | `world://updated`（共享库变更后挂载书前端刷新只读视图） |

#### 1.3 封面生成 —— 新 Rust 模块 `cover.rs`

| 点 | 设计 |
|---|---|
| API 配置 | `config.json` 增 `imageApi: Option<{baseUrl, apiKey, model, size?}>`（serde default；key 存储沿用既有 LLM key 加密通道）。仅 SettingsView「可选功能」折叠区配置 |
| 生成 `cover_generate(bookId, prompt)` | 同步命令：reqwest POST `<baseUrl>/images/generations`（OpenAI 格式，b64_json=true）→ 解 base64 → 缩放至 ≤2048px（**零依赖裁决：image crate 仅解码 PNG→原始尺寸超限则按比例缩回**，image crate 解码 feature 轻量，~+2MB，也可退化为"API 请求时直接指定 size=1024x1792 类参数由服务端出图、本地仅对超限文件警告"——**采用前者 image crate**，本地导入路径也需要缩放，共用一处）→ 写 `novels/<书>/cover.png`（原子写）→ story.cover = "cover.png" 相对路径。CancellationToken 可取消，超时 120s，失败明确报错并前端引导本地导入。prompt 缺省由前端从书名+简介拼，不进流水线 |
| 本地导入 `cover_import(bookId, srcPath)` | dialog 选文件（png/jpg/webp）→ 解码 → 缩放 ≤2048 → 同路径落盘。保底路径，与生成共用存储 |
| EPUB 嵌入 | export（既有 export_book）扩展：story.cover 存在且文件可读 → 写入 EPUB `images/cover.png` + OPF manifest `properties="cover-image"` + `<meta name="cover" content="cover">`；缺失则维持现状不报错 |
| 事件 | 生成是单次同步调用，无需流式事件；仅复用命令返回值 |

### 2. 文件列表（新增 / 修改，相对项目根）

```
src-tauri/src/
├─ archive.rs              # 【新增】export_archive/archive_check/import_archive + manifest + 临时目录解包原子替换
├─ worlds.rs               # 【新增】shared-worlds CRUD + 挂载/排除/同步/派生副本
├─ cover.rs                # 【新增】cover_generate/cover_import + 图像缩放
├─ types.rs                # 【修改】+ ArchiveManifest/WorldMeta/WorldEntry/WorldRef；Story + sharedRefs: Vec<WorldRef>（default）、cover: Option<String>（default）；AppConfig + imageApi: Option<ImageApiConfig>（default）
├─ storage.rs              # 【修改】+ shared-worlds 目录 CRUD 透传 + tmp-import 清理 + versions/pre-import-* 快照函数
├─ prompt.rs               # 【修改】+ world_inject_block（本书设定后拼接、同名去重）
├─ export.rs (或既有导出模块) # 【修改】EPUB cover-image 嵌入
├─ main.rs                 # 【修改】注册新命令（archive/worlds/cover 全量）
├─ Cargo.toml              # 【修改】+ zip = "0.6"、image = "0.25"（default-features 关闭，仅 png/jpeg/webp decode + imageops resize）
src/
├─ api/tauri.ts            # 【修改】+ archive/worlds/cover 命令映射 + archive://、world:// 事件回调
├─ shared/types.ts         # 【修改】+ ArchiveManifest/WorldEntry/WorldRef/ImageApiConfig 镜像类型；story.sharedRefs/cover
├─ components/SettingsView.tsx      # 【修改】「可选功能」折叠区：imageApi 配置 + 整书导出/导入入口
├─ components/WorldView.tsx         # 【新增】共享世界观库管理：库列表/条目编辑/挂载开关/排除/同步/派生
├─ components/SettingLibrary.tsx    # 【修改】共享条目只读渲染 + 「共享」徽标 + 派生副本按钮
├─ components/BookList.tsx (书列表) # 【修改】每书「导出归档」入口
├─ components/Editor.tsx 或 Sidebar # 【修改】「生成封面/导入封面」按钮 + 封面预览
├─ components/store.ts              # 【修改】worldView 状态、归档进度状态
```

### 3. 数据结构（serde default 零迁移）

```jsonc
// ArchiveManifest —— .nwarc 内 manifest.json
{
  "format": "nwarc", "formatVersion": 1,
  "appVersion": "2.6.0", "createdAt": "ISO 8601",
  "bookName": "...", "bookId": "bk_xxx",
  "includeVersions": true,
  "entries": ["novel/story.json", "novel/chapters/...", ...],
  "checksum": ""        // v1 预留空串；完整性靠 zip CRC32 + entries 对账
}

// shared-worlds/<worldId>/world.json
{ "id": "w_xxx", "name": "九州系列", "createdAt": "..." }

// shared-worlds/<worldId>/entries/<entryId>.json（type 与知识库枚举对齐）
{ "id": "e_xxx", "type": "character|faction|location|rule|misc",
  "name": "...", "content": "...", "createdAt": "...", "updatedAt": "..." }

// Story 新增字段（均 #[serde(default)]）
"sharedRefs": [{ "worldId": "w_xxx", "excluded": ["e_yyy"], "syncedAt": "..." }],
"cover": "cover.png"          // Option<String>，相对 novels/<书>/ 路径

// 本书设定卡新增（派生副本标记，serde default）
"derivedFrom": "e_xxx", "worldSourceName": "九州系列"

// config.json 新增
"imageApi": { "baseUrl": "https://api.xxx.com/v1", "apiKey": "...", "model": "...", "size": "1024x1792" }  // Option
```

兼容性：全部 `#[serde(rename_all="camelCase")]` + 新字段 default；旧 story.json/config.json 零改动即可读；`shared-worlds/` 目录不存在 = 空库；v2.7 回写可凭 derivedFrom 直查，无需迁移。

```mermaid
classDiagram
    class ArchiveManifest { +String format +u32 formatVersion +String appVersion +String bookId +String bookName +Vec~String~ entries +String checksum }
    class Archive { +export_archive(bookId, path, opts) +archive_check(path) CheckResult +import_archive(path, mode, newName) -snapshot_existing(book) -unpack_to_tmp(path) -atomic_replace(tmp, book) }
    class WorldMeta { +String id +String name +String createdAt }
    class WorldEntry { +String id +String type +String name +String content +String updatedAt }
    class WorldRef { +String worldId +Vec~String~ excluded +Option~String~ syncedAt }
    class Worlds { +world_list/create/delete +world_save_entry/delete_entry +world_mount/unmount/exclude +world_sync(bookId) +world_derive(bookId, worldId, entryId) }
    class Cover { +cover_generate(bookId, prompt) +cover_import(bookId, srcPath) -resize_le_2048(bytes) }
    class Story { +Vec~WorldRef~ sharedRefs +Option~String~ cover +Option~String~ styleCardId }
    Story "n" --> "n" WorldMeta : sharedRefs 挂载
    WorldMeta "1" --> "*" WorldEntry : entries/
    Archive --> Storage : 快照/替换
    Worlds --> Storage : shared-worlds CRUD
    Cover --> LlmConfig : imageApi 复用加密通道
```

### 4. 程序调用流程

**① 归档导出/导入**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('export_archive', {bookId, targetPath})
    Rust->>Rust: WRITE_LOCK 收集文件清单 → ArchiveManifest
    loop 逐文件 deflate 打包
        Rust-->>FE: emit archive://progress {phase:'pack', current, total}
    end
    Rust-->>FE: emit archive://done

    FE->>Rust: invoke('archive_check', {path})
    Rust-->>FE: {bookName, formatVersion, compatible}
    FE->>FE: 重名书 → 用户选 覆盖/另存/取消
    FE->>Rust: invoke('import_archive', {path, mode, newBookName?})
    Rust->>Rust: 解包 data/tmp-import-<ts>/
    Rust->>Rust: manifest 对账补缺 → story.json parse 校验
    alt mode=overwrite
        Rust->>Rust: copy 旧书目录 → versions/pre-import-<ts>/ 快照
    end
    Rust->>Rust: rename 原子替换（失败回滚+快照还原）
    Rust-->>FE: emit archive://done / archive://error
```

**② 共享库挂载与 prompt 注入**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('world_mount', {bookId, worldId})
    Rust->>Rust: story.sharedRefs += WorldRef{syncedAt:now} → save_story
    Note over FE,Rust: 日常写作：每次流水线/prompt 组装时
    Rust->>Rust: 读 story.sharedRefs → 逐库读 entries（排除 excluded）
    Rust->>Rust: 与本书设定同名去重（本书优先）
    Rust->>Rust: world_inject_block 拼在本书设定块之后，标注 [共享·库名]
    Note over FE,Rust: 共享库条目 updatedAt > 书侧 syncedAt → 前端徽标计数，用户点同步 → world_sync 刷新 syncedAt
```

**③ 封面生成 / 导入**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('cover_generate', {bookId, prompt})
    Rust->>ImageAPI: POST {baseUrl}/images/generations {model, prompt, size, b64_json}
    ImageAPI-->>Rust: b64 PNG
    Rust->>Rust: 解码 → 超过 2048px 缩放 → 原子写 novels/<书>/cover.png
    Rust->>Rust: story.cover = "cover.png" → save_story
    Rust-->>FE: 返回 ok（失败报错 → FE 引导 cover_import）
    FE->>Rust: invoke('cover_import', {bookId, srcPath})  # 保底
    Rust->>Rust: 解码/缩放 → 同路径落盘
    Note over FE,Rust: 导出 EPUB 时若 cover 可读 → images/cover.png + OPF cover-image；无封面静默跳过
```

### 5. Anything UNCLEAR / 待明确事项

1. **checksum 字段**：v1 置空串（预留 schema 位），完整性靠 zip CRC32 + entries 对账；若实测大归档需更强校验，v1.1 引入 sha2 crate 增量补。
2. **归档是否含 shared-worlds/ 引用的库**：本版不打包共享库（书侧 ref 在导入新机器上可能悬空——**悬空引用降级为警告不阻断**，UI 显示"共享库缺失，请单独导出/重建"）。是否提供"连库打包"选项留 v2.7。
3. **image crate vs 服务端出图**：生成路径可请求服务端按指定 size 出图省缩放，但本地导入路径（任意尺寸）必须有本地缩放，故统一本地 image crate 缩放，覆盖两路径。
4. EPUB 嵌入的导出模块实际文件名以工程现状为准（设计按既有 export 通路扩展，不动导出主流程）。
5. world_derive 产出的"本书设定卡"落到既有设定卡体系还是知识库体系，实现时按两库 UI 结构选就近者（类型枚举已对齐，语义无冲突）。

---

## Part B：任务分解

### 6. 依赖包

```
- zip@0.6 (Rust crate): 归档打包/解包，deflate 压缩；理由：文本压缩收益 60-80%，成熟 API + 内建 CRC，二进制 +~1MB（关闭 aes 特性）
- image@0.25 (Rust crate, default-features=false, features=[png,jpeg,webp]): 封面解码/缩放；二进制 +~2MB，本地导入保底路径必需
```
前端零新增依赖。vitest 锁 2.x。

### 7. 任务列表（5 个，按依赖序）

| ID | 任务 | 源文件 | 依赖 | 优先级 |
|---|---|---|---|---|
| T01 | 基础设施：依赖引入（zip/image）+ 类型层（ArchiveManifest/WorldMeta/WorldEntry/WorldRef/ImageApiConfig + Story.sharedRefs/cover + 设定卡 derivedFrom）+ storage 扩展（shared-worlds CRUD、versions/pre-import 快照、tmp 清理）+ tauri.ts/types.ts 镜像映射 | Cargo.toml, types.rs, storage.rs, shared/types.ts, api/tauri.ts | — | P0 |
| T02 | 归档模块：archive.rs（export_archive/archive_check/import_archive + 临时目录解包→校验→原子替换→回滚）+ 命令注册 + Rust 单测（manifest 对账、重名三模式、坏 zip 回滚） | archive.rs, main.rs | T01 | P0 |
| T03 | 共享世界观：worlds.rs（库/条目 CRUD、挂载/排除/同步/派生副本）+ prompt.rs world_inject_block（同名去重、本书优先）+ world://updated + 单测（注入顺序/排除/去重） | worlds.rs, prompt.rs, types.rs(补), main.rs | T01 | P0 |
| T04 | 封面模块：cover.rs（cover_generate HTTP 调用 + cover_import + ≤2048 缩放 + 原子落盘）+ imageApi 配置读写（加密 key）+ EPUB cover-image 嵌入 + 单测（缩放/无封面跳过） | cover.rs, export 通路, main.rs, Cargo.toml(补) | T01 | P1 |
| T05 | UI 集成联调：SettingsView（imageApi 折叠区 + 导出/导入入口 + 归档进度）+ WorldView 全新页 + SettingLibrary 共享徽标/派生 + 书列表导出入口 + 封面按钮预览 + 端到端验收（导出→删书→导入恢复；双书挂载改一处生效） | SettingsView.tsx, WorldView.tsx, SettingLibrary.tsx, BookList.tsx, Editor.tsx/Sidebar.tsx, store.ts | T02,T03,T04 | P0 |

### 8. 共享知识（跨文件约定）

- **事件命名**：沿用 `域://事件`。新增 `archive://progress|done|error`（payload `{phase, current, total}`）、`world://updated`。封面为同步命令，无事件。
- **持锁纪律**：WRITE_LOCK 仅落盘/替换瞬间持有；打包遍历、HTTP 调用、临时目录解包均不持锁；导入原子替换（rename）与快照 copy 是唯一长持锁段，量级为目录 rename。
- **防路径穿越**：bookId/worldId/entryId 全由 Rust 生成（`w_`/`e_` 前缀），文件名过 is_valid_stylecard_id 同款校验；归档 entries 相对路径导入前校验不得含 `..`/绝对路径/盘符，防 zip-slip。
- **LLM/API 容错**：图像调用超时 120s + CancellationToken；失败明确报错不静默重试，前端引导本地导入保底。共享条目注入为纯文本拼装，不走 parse_llm_json。
- **serde default 零迁移**：所有新字段/新目录缺省即默认；旧书/旧 config 零改动；归档 manifest.formatVersion 是唯一兼容闸门（>1 拒绝，缺失项按默认结构补）。
- **环境坑（工程师必读）**：bash 用 `D:/` 正斜杠路径；cargo 工具链 `export CARGO_HOME=D:/AI/gook/.tooling/cargo RUSTUP_HOME=D:/AI/gook/.tooling/rustup PATH=/d/AI/gook/.tooling/cargo/bin:$PATH`；tsc 用 `node node_modules/typescript/bin/tsc --noEmit`；vitest 锁 2.x 勿升级；测试命令 `cargo test` + `npx vitest run` + `npx vite build`。
- **验收口径**：50MB 书导出 < 10s；导入覆盖后数据与快照前一致且旧书可从 versions/pre-import-* 恢复；zip-slip 恶意路径样例被拒；双书挂载共享库改条目两书注入均更新；无 key 时封面入口仅显示本地导入；无封面 EPUB 导出零报错。

### 9. 任务依赖图
```mermaid
graph LR
    T01[依赖+类型+存储扩展] --> T02[归档 archive.rs]
    T01 --> T03[共享世界观 worlds.rs]
    T01 --> T04[封面 cover.rs]
    T02 --> T05[UI 集成联调]
    T03 --> T05
    T04 --> T05
```
