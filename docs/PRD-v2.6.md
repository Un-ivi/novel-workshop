# 小说工坊 v2.6 增量 PRD

> 作者：许清楚（Xu）· 产品经理 | 日期：2026-12-31 | 状态：待评审
> 技术栈：Tauri 2.x + Rust 后端 + Vite/React 18/TS/Tailwind/Zustand 前端（沿用）
> 范围：**仅描述相对 v2.5.0 的增量**。三个功能：整书备份/导出归档（防丢稿）、多书世界观共享（系列设定集）、封面生成（可选功能，含本地图片保底）。

## 一、产品目标
1. **稿子丢不了**：一键把整本书（正文+设定+伏笔+审计+版本备份+风格卡+改稿计划）打包为单个归档文件，支持导入恢复——硬盘坏/换电脑/误删，一档保全部。
2. **系列共享一个世界观**：建立「共享世界观库」，多本书挂载引用同一套设定卡/知识库条目，写系列小说时主角团、魔法体系、地理设定只维护一份，跨书一致。
3. **书有封面**：可选接入图像生成 API 一键生成封面（用户自配 key），或导入本地图片作为封面；导出 EPUB 时自动嵌入。

## 二、用户故事
- 作为作者，我每月想一键导出一个整书归档文件存到网盘，这样电脑坏了也能完整恢复，包括版本备份和审计记录。
- 作为作者，换新电脑后我想导入归档恢复这本书，系统在重名/版本不符时给出明确提示让我选择合并或另存，这样恢复过程不会悄悄覆盖数据。
- 作为系列作者，我想把"主角团+魔法体系"建成共享世界观库，第二本、第三本书直接挂载引用，这样改一处设定三部书都生效，不用逐书同步。
- 作为系列作者，某本书里想微调共享设定时，我可以选择"派生副本到本书"，这样共享库保持权威、本书有自由度，互不干扰。
- 作为作者，我想在设置页配好图像 API key 后一键生成封面图，生成结果不满意可以直接传本地图片顶上，这样总能有封面可导出。

## 三、需求池

| 优先级 | 需求 | 侧别 |
|---|---|---|
| P0 | 整书归档导出：一键把 `novels/<书>/` 全目录（正文、story.json、设定卡、伏笔表、审计、versions/ 备份、writing.json、stylecards/、revisions/、摘要等）打包为单 zip（.nwarc），含 manifest（见 4.1） | Rust（新 archive.rs，zip 打包）+ 前端（书列表/设置页入口 + 进度） |
| P0 | 归档导入恢复：选择 .nwarc → 校验 manifest → 恢复到 `novels/<书>/`。冲突策略见 4.2：版本不符降级警告、缺目录按 manifest 清单补默认结构、重名书三选一（覆盖/另存新名/取消），**任何写入前先快照现有书目录** | Rust（校验+解包+原子替换）+ 前端（导入向导：校验结果→冲突选择→进度→完成） |
| P0 | 共享世界观库：顶层 `shared-worlds/<库id>/` 存共享设定卡与知识库条目（独立 JSON，风格同 v2.4 风格卡）；支持创建多库（如"九州系列"） | Rust（storage 扩展，新顶层命名空间）+ 前端（WorldView 管理 UI） |
| P0 | 跨书挂载引用：书侧存引用列表 `sharedRefs: [{worldId, entryIds}]`（serde default 向前兼容）；挂载后共享条目在设定/知识库视图中只读展示（带"共享"徽标），**注入 prompt 时与本书设定合并** | Rust（prompt.rs 注入合并）+ 前端（挂载开关 + 只读渲染） |
| P1 | 引用→派生副本：书内可把某条共享设定"复制为本卡"，此后独立编辑（单向脱离，不回写共享库）；共享库条目修改后书侧显示"上游已更新"提示，用户手动点"同步"更新本地只读视图 | Rust + 前端 |
| P1 | 封面生成（可选功能）：设置页配置 image API（base_url + api_key + model，兼容 OpenAI images 端点格式）→ 写作页/导出页"生成封面"按钮，输入提示词（默认从书名+简介拼）→ 生成 PNG 存 `novels/<书>/cover.png`，story.json 记录 `cover: Option<String>` 路径引用 | Rust（新 cover.rs，HTTP 调用图像 API，仅用户显式触发）+ 前端（SettingsView API 配置 + 封面入口） |
| P1 | 本地图片封面（保底路径）：文件选择器导入 jpg/png/webp，缩放至 ≤2048px 长边后存 cover.png，与生成路径同存储 | Rust（图像缩放）+ 前端 |
| P1 | EPUB 封面嵌入：导出 EPUB 时若存在封面文件则写入 cover image + manifest 元数据（兼容主流阅读器）；无封面则维持现状不报错 | Rust（export 扩展） |
| P2 | 共享库条目删除保护：删除前检查有哪些书挂载，列出受影响书需二次确认 | Rust + 前端 |
| P2 | 归档进度与压缩级别选项：大书（>50MB）显示打包进度；可选"不含版本备份"轻量模式 | Rust + 前端 |
| P2 | 封面重新生成/多候选：一次生成 2-3 张供挑选，落盘选定一张（其余不入库） | Rust + 前端 |

## 四、技术要点（架构师输入）

### 4.1 归档格式（.nwarc = Novel Workshop Archive）
- **容器**：zip。工具选型由架构师裁决：`zip` crate（依赖多）vs 零依赖 STORE 方案；建议 zip crate（deflate 压缩对文本收益大，Rust 生态成熟）；若坚持零依赖，可退 STORE-only zip（仅打包不压缩，体积大但格式简单）。
- **结构**：
```
<书名>.nwarc (zip)
├── manifest.json          # 见下
└── novel/                 # novels/<书>/ 目录原样镜像
    ├── story.json
    ├── writing.json
    ├── chapters/ versions/ stylecards/ revisions/ ...（既有结构全量）
```
- **manifest.json**：
```jsonc
{
  "format": "nwarc", "formatVersion": 1,      // 归档格式版本，向前兼容闸门
  "appVersion": "2.6.0",
  "createdAt": "...",
  "bookName": "...", "bookId": "...",
  "entries": ["novel/story.json", ...],       // 清单，导入时对账补缺
  "checksum": "sha256(全文件列表)"             // 可选，防损坏
}
```
- **导入兼容策略**：① formatVersion > 当前支持 → 拒绝并提示"归档来自更新版本"；② formatVersion < 当前 → 允许，缺失目录/文件按 manifest + 代码内默认结构补齐（沿用既有 serde default 思路）；③ 重名书 → 三选一：覆盖（先快照旧书目录到 versions/ 或临时目录，可回退）/ 另存新名（改目录名与 bookName，bookId 重生成）/ 取消；④ 解包到临时目录 → 校验 story.json 可解析 → 原子替换（rename），失败则整体回滚不留半本。

### 4.2 共享世界观库
- **存储位置**：顶层 `shared-worlds/<库id>/`，与 `novels/` 平级——理由：与 v2.4"风格卡独立 JSON、Story 仅存引用"的约定同构；库不隶属任何一本书，删除书不影响共享库。
- **数据结构（建议）**：
```jsonc
// shared-worlds/<worldId>/world.json     # 库元信息
{ "id": "w_xxx", "name": "九州系列", "createdAt": "..." }
// shared-worlds/<worldId>/entries/<id>.json   # 每条独立 JSON（同设定卡风格）
{ "id": "e_xxx", "type": "character|faction|location|rule|misc", "name": "...", "content": "...", "updatedAt": "..." }
```
- **引用粒度**：**整库挂载 + 书侧可选排除单条**（而非单卡挑选挂载）。理由：系列场景下"挂一套世界观"是自然心智；书侧 ref 记录 `{worldId, excluded: [], syncedAt}`，粒度实现简单且语义清晰。书侧引用默认**只读**，修改走"派生副本"（单向脱离）；"可同步回写共享库"本版不做，避免多书写冲突仲裁（见决策 4）。
- **冲突处理**：引用条目书内不可编辑（UI 灰置 + "派生副本"按钮）；prompt 注入时共享条目排在本书设定之后（本书设定优先级更高，同名时本书覆盖共享，并在注入注释中标注来源）。上游更新提示 = 书侧 `syncedAt < entry.updatedAt` 的条目计数，用户手动点同步拉新。

### 4.3 封面
- **API 建议**：配置 `base_url + api_key + model + size`，请求体按 OpenAI images 端点格式（`/images/generations`），兼容 OpenAI 官方及各类 OpenAI-compatible 网关（与既有 LLM 配置 base_url 模式一致，用户心智统一）。仅设置页入口，默认隐藏（"可选功能"折叠区），不配 key 则入口只显示"导入本地图片"。
- **存储**：`novels/<书>/cover.png`（生成/导入统一落此路径，统一 ≤2048px 长边）；story.json 加 `cover: Option<String>`（相对路径引用，serde default 向前兼容）。API 失败/超时给出明确报错并引导走本地导入保底。
- **EPUB 嵌入**：封面以 `cover-image` 属性标记写入 OPF manifest + `<meta name="cover">`，图片本身放入 EPUB 内 images/ 目录（标准做法，Kindle/Apple Books/微信读书均识别）；仅 MD/TXT 导出不嵌（无意义）。
- **安全**：API key 与既有 LLM key 同等加密存储；图像调用不经流水线，仅用户显式触发，不参与任何自动流程。

## 五、决策记录
1. 归档为**整书 zip 单文件**而非目录快照——单文件才好进网盘/移动硬盘；manifest.formatVersion 是唯一的向前兼容闸门，导入缺项按默认结构补齐（沿用 serde default 哲学）。
2. 导入覆盖前**强制快照**现有书目录 + 临时目录解包→校验→原子替换，任何失败整体回滚——导入路径是"写用户主数据"的高危操作，宁慢勿坏。
3. 共享世界观库放 `novels/` 平级顶层 `shared-worlds/`，条目独立 JSON（与风格卡同构）；**整库挂载 + 排除项**的粒度，比逐条挑选更贴系列写作心智且实现简单。
4. 引用**只读 + 派生副本**，不做双向同步/回写——多书回写的冲突仲裁成本高、场景少，v2.6 明确不做；上游更新仅提示、手动同步。
5. 封面走 OpenAI-compatible images 端点（base_url 可配，与 LLM 配置心智一致），用户自配自担成本；**本地导入是并列 P1 保底**，不是降级项——API 不稳定时主路径即它。
6. 封面生成仅设置页配置、显式触发，不进流水线不自动化；EPUB 嵌封面按标准 cover-image 机制，无封面不报错。

## 六、待确认问题
1. zip crate（deflate，依赖较重）vs 零依赖 STORE-only zip：请架构师权衡体积收益与依赖洁癖，给出选型；建议 zip crate。
2. 归档是否纳入"自动备份"体系（如每周提醒导出）？本版建议仅手动入口，提醒功能看反馈。
3. 共享世界观库与知识库（KnowledgeBase）的关系：共享条目 type 是否需要与知识库条目类型对齐枚举？建议对齐，避免注入时两套语义。
4. 派生副本是否需要记录来源条目 id（便于未来做"回写共享库"的 v2.7 预留）？建议记录 `derivedFrom: Option<String>`，成本≈0。
5. 封面尺寸固定 2048px 长边是否够（EPUB 各平台推荐 1600-2500px）？是否需要用户可调？建议首发固定值。
6. 重名书"覆盖"的快照存哪里：versions/ 下带标记，还是临时目录由用户手动清理？建议 versions/（可回滚）。
