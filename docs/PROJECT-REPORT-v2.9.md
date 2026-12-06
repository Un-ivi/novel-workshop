# 小说工坊 阶段性项目报告（v2.9.0）

> 生成时间：2026-12-05 · 交付总监：齐活林（Qi）
> 项目：D:\AI\gook\novel-workshop-tauri\（Tauri 2.x + React 18 + TS + Rust）
> 对应需求：docs/PRD-v2.9.md · 对应设计：docs/ARCHITECTURE-v2.9.md

---

## 一、总体状态

| 项目 | 状态 |
|------|------|
| 当前版本 | **v2.9.1**（含 v2.9.0 交付 + 细纲批截断补丁，见第八节；package.json / tauri.conf.json / Cargo.toml 三处同步） |
| 安装包 | **novel-workshop_2.9.0_x64-setup.exe**（NSIS / currentUser / 简体中文） |
| 回归状态 | **全绿**：cargo test 280/0 · vitest 105/0 · tsc 0 错 · vite build 成功（426.73 kB JS / gzip 121.96 kB） |
| 验收 | v2.9 增量四项（P0-1/P0-2/P0-3/P1-1）后端 + 前端双向独立验收，无阻塞项；审查提出的 P1 全部修复并带回归锁 |
| 测试规模 | cargo 266 → **280**（v2.9 实现 +10，收尾修复 +4）；vitest 105（未新增前端纯函数） |

---

## 二、版本演进脉络（v2.6 → v2.9）

| 版本 | 主题 | 关键交付 |
|------|------|---------|
| v2.6.0 | 整书归档 / 共享世界观 / 封面 | .nwarc 双向对账导入导出、共享世界观库挂载、封面生成与 EPUB 嵌入 |
| v2.7.0 | 打磨 | 两处 P3 修复（config 锁竞态、export tmp 残留）+ 回归锁 |
| v2.8.0 | 灵感模式 | 一段话 → AI 访谈（降级保底六问）→ 蓝图四区 → 原子成书 → 复用既有生成流水线 |
| **v2.9.0** | **精进轮** | **蓝图分区重生成 · 访谈继承既有文风/世界观 · 追问式访谈 · 多草稿管理** |

---

## 三、v2.9 增量功能（本次交付）

### P0-1 蓝图分区单独重新生成
- 四区（核心设定 / 世界观 / 分卷大纲 / 章节细纲）各有独立「↻ 重新生成」入口，保留原有「全部重新生成」为次按钮，两者均弹覆盖确认。
- `blueprint_regen_section(draft, region)` 仅覆盖目标区，其余三区（含手动编辑）逐字保留；进度事件协议不变（分区重生成时 `total=1`，细纲区为批数）。
- **卷与细纲解耦**：重卷只重出卷名 + 卷梗概，细纲不动，卷区出现「细纲基于旧卷梗概，建议重新生成细纲（一键）」提示条。
- 取消语义沿用互斥令牌：已完成批已落盘，文案「已取消，已完成部分已保留」。

### P0-2 访谈中选用既有风格卡 / 共享世界观
- `style_list_all()` 跨书列举风格卡（跳过隐藏目录、`_inspiration` 用量槽、`tmp-bp-*` 残留；按书 `updated_at` 降序、书内按卡 `created_at` 降序），标注来源书名。
- 访谈页折叠选区：风格卡单选（含「不使用」）+ 共享世界观多选（含全不选）；选定后蓝图四个 prompt 均附带资产摘要（`asset_brief`：风格卡 structure/prose 截断 400 字 + 共享库条目标题清单）。
- 成书时**深拷贝**风格卡进新书（新 id，随书归档自洽）并设 `story.style_card_id`；共享世界观按既有语义写 `story.shared_refs`；拷贝与赋值全部发生在暂存目录 rename 之前，**成书原子性不变**。
- 资产在成书前被删除 → 静默跳过，成书成功不报错；访谈页给「原资产已删除，成书时将自动跳过」提示。

### P0-3 追问式访谈（追加式，2 轮上限 + 三层降级）
- 访谈页尾部「✦ AI 追问一轮」按钮（含「还可追问 N 轮 · 每轮 2~4 题」）；追问题为**追加**的问题卡，复用既有 chips / 跳过 / 补充框渲染，一页表单主体不变。
- `clamp_followup` 纯函数：过滤 `dimension=length`、与既有题及批内去重、clamp ≤4、有效题 <2 判失败、kind 归一、`required=false`、id 由 Rust 重生成。
- 轮次上限 2 由前后端双保险（后端对第 3 轮直接 Err，取令牌之前即拒）。
- 三层降级全部返回 `Ok({questions:[], degraded:true})` 而非 Err：未配置 AI / 调用或解析失败（内置重试 1 次）/ 有效题不足——**不中断流程、不清空既有问答**，提示条「追问失败，可直接用当前问题生成蓝图」。

### P1-1 多草稿管理
- `blueprints.json` 升级为 `{ drafts: [...] }`（上限 10），旧单对象由 `normalize_draft_store` 自动包装，**零迁移**。
- 书架「继续灵感（N 个草稿）」入口条 + 草稿列表弹窗（蓝图书名 / 想法前 20 字、更新时间、删除、继续）；达上限提示清理并禁用「新建草稿」；新建 vs 继续分流。
- `blueprint_draft_list / delete`、`blueprint_draft_save` 按 id upsert；成书或放弃只删对应草稿，删空回落到 v2.8 无草稿态。

---

## 四、收尾轮修复（验收审查提出的 P1 / 低成本 P2）

| # | 问题 | 影响 | 修复 |
|---|------|------|------|
| 1 | 细纲重生成「先清空再逐批落盘」 | 中途取消会把未重跑章节**永久截断**，与「已完成部分已保留」文案相反，违反「条数恒合法」 | 引入纯函数 `seed_chapter_slots`：先按 `chapterCount` 造满槽位（旧条原位沿用、缺位补占位），每批**原位覆盖**自己区间；取消时落盘一次，条数恒等于 `chapter_count`；批间衔接的前 3 章标题改取「已重跑部分」 |
| 2 | `blueprint_draft_get` 取的是「最早创建」而非最近草稿 | 多草稿下取消/失败回读会读到**别的草稿**并串味 | 落盘前按 `updated_at` 降序排序（`drafts[0]` 恒为最近）；前端回读改为 `blueprintDraftList()` + 按 id 精确匹配（整体生成与分区重生成两条路径统一带 id 守卫） |
| 3 | 生成期间蓝图页输入未冻结 | 800ms 防抖会把「整份陈旧草稿」写回，覆盖后端刚落盘的分区 | `persistDraft` 在 `genBp / regenRegion` 期间直接短路；蓝图页内容区 `pointer-events-none`（进度条与取消按钮 `pointer-events-auto` 保持可点） |
| 4 | 卸载未清 800ms 防抖定时器 | 卸载后仍落盘并劫持 `activeDraftId` → 在 B 草稿成书/放弃会**删掉 A 草稿** | 挂载 effect 的 cleanup 清除定时器并置空 |
| 5 | 世界观 / 分卷区校验仅 `is_object()` | 模型返回 `{}` 或错误对象时**静默清空该区并返回成功** | 新增 `world_has_entries`（必须给 entries 数组，允许空数组=故意留空）与 `volume_has_content`（卷名+卷梗概均非空）；校验失败重试后 Err 并**保留原内容**，文案点明「已保留原内容」 |
| 6 | 草稿库读-改-写未整体持锁 | 分区重生成后台落盘 × 前端防抖保存并发 → 丢失更新（多草稿下整条草稿可能丢） | `save_draft_to / delete_draft_by_id / discard_draft_at` 全部把 `write_lock()` 上提到 load 之前，落盘走不加锁的 `save_draft_store_locked`（避免 Mutex 不可重入死锁） |
| 7 | 单条草稿损坏 → 整个 `drafts` 数组回落为空 | 多草稿下一处损坏就**全丢** | `normalize_draft_store` 改为逐项解析，坏项丢弃、好项保留 |
| 8 | 重复 `sharedWorldIds` 未去重 | `story.shared_refs` 重复 → 共享设定重复注入 | `attach_shared_refs` 幂等去重 |
| 9 | 成书资产参数取自 store 副本 | 勾选资产后 800ms 内点「创建这本书」会**静默漏挂接** | `createBookFromBlueprint(bp, draft)` 优先用组件内当前草稿（含尚未落盘的资产选择） |
| 10 | 「首次生成蓝图」无进度/无取消入口 | 300 章（15 批）只能干等或杀进程 | 访谈页生成期间补进度条 + 取消按钮（复用 `abortGenerate`） |
| 11 | 保存失败（含「已达上限 10」）静默吞掉 | 用户以为存上了其实没存 | `saveInspireDraft` 失败回滚乐观状态并上抛；组件统一 `.catch(noticeSaveError)`，区分「达上限」与「写盘失败」文案 |
| 12 | 书架删除草稿无二次确认 | 一次误点永久删除 | 加 `window.confirm` 二次确认（与工作台「放弃」一致） |
| 13 | `startInterview` 未 flush 挂起保存 | 与本次保存并发 → 出现重复/幽灵草稿（占 10 个名额） | 入口补 `flushSaveTimer()` |
| 14 | 核心区重生成时模型漏给书名 → 覆盖手改书名 | 手改书名被冲成「未命名灵感书」 | 仅在原书名为空时才回落默认名 |
| 15 | 问题集里没有字数题时追问被永久拦死 | 提示「请先回答字数预期」但界面上没有该题 | 前后端均改为「存在字数题且未答」才拦 |
| 16 | `loadStyleAssets` 用 `Promise.all` | 一侧失败两侧全空，已选资产被误判「已删除」 | 改 `Promise.allSettled` 各自降级 |
| 17 | 细纲批「在飞期间取消」仍把该在飞批写成占位 | 点取消会把当前这批（可能含手改）换成占位，与「已完成部分已保留」文案不符 | `call_and_parse` 返回后先查取消：已取消则不写占位，只落盘已完成部分并 `STOPPED` |
| 18 | 世界观校验只验「entries 是数组」 | 模型返回非空但全缺 `title` 的条目数组 → 解析为空 → 静默清空该区 | 非空数组追加「至少 1 条带标题」判定，否则重试后 Err 并保留原内容 |

**新增回归锁（cargo +4）**：`test_seed_chapter_slots_keeps_count_and_old_content`（条数恒合法 / 旧条沿用 / 缺位补占位）、`test_section_validators`（空对象与「非空但全缺标题」判无效、空数组放行）、`test_parse_core_preserves_other_sections`（核心区重生成其余三区逐字不变）、`test_normalize_draft_store_keeps_good_items`（坏项丢弃好项保留）；`attach_shared_refs` 去重断言并入既有资产测试。

**第二轮回验（修复后只读复核）**：上表 16 项逐条成立、无回退，无 P0/P1；复核另点出 2 条会触碰 PRD 验收语义的 P2（上表 17、18），已同样在本轮修掉并复跑门禁。

**其它已在代码层顺带处理**：`package.json` / `Cargo.toml` 描述串从 `v2.5` / `v2.0` 同步到 `v2.9`（此前只同步了三处版本号，描述串陈旧）。

---

## 五、质量保障记录

- 交付流程：PRD（许清楚）→ 架构（高见远，13 任务零新依赖）→ 实现（寇豆码）→ **双向独立验收**（后端 / 前端各一轮只读审查）→ 收尾修复 → 四道门禁复跑全绿 → 打包。
- 后端审查结论：四项增量的后端主体与 PRD 验收标准（后端可判定部分）**全部满足**；成书原子性、serde 兼容铁律、prompt 单一来源、令牌互斥均达标。
- 前端审查结论：界面元素齐备、主路径闭环成立、文案红线通过（无「提示词/token/prompt/LLM」术语）；风险集中在「生成期间写入隔离」与「多草稿下 v2.8 单槽假设泄漏」，已按第四节 1~4、9、11、13 修掉。
- 门禁口径不变：`cargo test` / `npx vitest run` / `tsc --noEmit` / `vite build`，任一红灯不打包。

---

## 六、遗留观察（P2/P3，均不阻塞，供裁决）

| # | 观察 | 建议 |
|---|------|------|
| 1 | 互斥令牌释放无归属校验/无 panic 兜底：`abort` 用 `take()` 提前放槽后，收尾方可能清掉后来任务的令牌 | 令牌带代数（`AtomicU64`）或 RAII guard 清槽；与 pipeline/audit 同一模式，非 v2.9 回归 |
| 2 | 追问轮次上限只读客户端上报的 `followupRounds`，后端不落盘不自增 | 把轮次自增放在后端 `interview_followup` 内并返回，前端只展示 |
| 3 | 资产列表无 loading / 失败态：拉取失败被当成「已删除」 | 加三态，失败时提示「资产列表加载失败，成书仍会按已选挂接」 |
| 4 | 「已删除资产置灰标注」目前是提示行，不是灰态选项行 | 保留一条 disabled 灰行显示原书名/卡名 + 「清除选择」 |
| 5 | 分区重生成进度显示「（1/1）」无意义 | 单区重生成只显示 message，不拼 region/total |
| 6 | `store` 每次保存后全量 `blueprintDraftList()`（10 份时有写放大） | 仅用 upsert 返回值局部更新列表 |
| 7 | 书架「继续灵感」入口条的 `setTimeout` 提示未在卸载时清理 | 补 cleanup（低危） |
| 8 | 追问错误文案统一为「追问失败…」，未区分「轮次已达上限」 | 按错误前缀分支给文案 |
| 9 | 已发出的 in-flight 保存完成后无条件抢 `activeDraftId`：卸载后该次保存仍可能劫持，随后在另一草稿「放弃/成书」会误删旧草稿（窗口为一次 IPC 往返） | 保存完成时校验归属（`activeDraftId` 等于本草稿或为空才写回） |
| 10 | 遗留命令 `blueprint_draft_discard` 仍注册，语义是「清空全部草稿」，前端已无调用方 | 下线或改为按 id 删除 |
| 11 | `normalize_draft_store` 会把结构性损坏对象解析成空草稿（id 为空）→ 书架该行不可删不可续，白占名额 | 解析后过滤 `id` 与 `idea` 均为空的项 |
| 12 | 蓝图存在后修改访谈字数答案不会重算章数（`resolve_word_target` 优先 `bp.wordTarget`），与访谈页「在字数题里换选即可」的提示不符 | 核心区重生成时同步重算章数，或改提示文案 |
| 13 | `updated_at` 用 RFC3339 字符串比较排序，依赖时间戳格式单一 | 比较解析后的时间，或统一落盘格式 |

---

## 七、v2.9.1 补丁：章节细纲批输出截断（真机暴露的 P0）

**现象**：用户用灵感模式成书后，蓝图四区里核心设定（4 卡）、世界观（9 条）、卷名/卷梗概都有内容，但**章节细纲 40 条全是占位**「第 N 章 /（生成失败，点击编辑补充要点）」。

**定位**（读用户真实数据 + 用量记录）：
- 蓝图与 story 均正常写入，40 章骨架齐备、正文为空（成书只搭骨架，属设计）。
- `novels/_inspiration/usage.json` 里细纲批的每次调用 **`completion` 恒等于 2600**（= `max_tokens` 上限）→ 输出被截断 → JSON 不闭合 → `parse_llm_json` 失败 → 重试同样截断 → 整批降级占位。40 章 = 2 批 → 全灭。
- 根因：`CHAPTER_BATCH = 20` 章/批 + 细纲批 `max_tokens = 2600`，20 章的 JSON（80~150 字/章要点）本来就装不下。单测里 LLM 是打桩的，所以自测绿、真机必挂。

**真机探测**（用用户同款 deepseek-chat 实调，`tools/probe-chapter-batch.mjs`）：
- 10 章 / 4000 tok → `finish_reason=stop`，completion 1222，JSON 完整；
- 20 章 / 4000 tok → `stop`，completion 2128，JSON 完整；
- 20 章 / 2600 tok → 截断（与线上现象一致）。

**修复**：
1. `CHAPTER_BATCH` 20 → **10**（单批输出留 3 倍余量）；新增 `CHAPTER_TOKENS = 4000`。
2. **截断自愈**：单批解析不到足量条目时，自动**二分该区间**重试（10→5→2→1），只有单章仍失败才占位；区间栈按章节顺序处理，保证「前 3 章标题」衔接锚点始终取自已生成部分。
3. 每个子区间完成即落盘，取消仍保留已完成部分、条数恒等于 `chapterCount`。

**遗留数据处理**：已有书的细纲占位不会自己变好，两条路——
- 关闭应用后跑 `tools/repair-outline-placeholders.mjs <bookId>`：按新参数重生成细纲，写回 `blueprint.json` + `story.json`（outline / 章节标题），写前备份到 `backups/pre-outline-repair-*`，章节 id 与已写字数不动；
- 或删掉这本、重走一次灵感流程（装 2.9.1 之后细纲能正常生成）。

---

## 八、v2.9.2：全项目审查与系统性修复

用户反馈「灵感的章节细纲批被截断」后，判断这类问题可能不止一处，于是做了一轮**全项目审查**：三路并行只读审计（① 全部 LLM 调用点的输出预算与截断处理；② Rust 后端 storage/archive/并发/校验；③ 前端 store/组件/纯函数），再按"真实缺陷"分级修复。

### 8.1 审查的核心结论

**全局根因：全项目没有任何一处解析 `finish_reason`。** `call_model` 只取 `choices[0].message.content`，只要非空就返回 `Ok`——"被 max_tokens 截断"与"正常写完"在后端和前端都无法区分。灵感细纲只是**唯一显形**的一处（因为它是 JSON + 条数可校验），其余调用点全靠"常量够不够大"。

### 8.2 本轮修复（P0 / P1）

| # | 级别 | 问题 | 修复 |
|---|------|------|------|
| 1 | **P0** | 归档导入 zip-slip：`is_safe_zip_path` 放行空路径组件，条目名 `novel//x.md` 通过校验后切出 `/x.md`，`PathBuf::join` 在 Windows 下保留盘符并替换其余部分 → **写到盘符根目录**（且反向对账也会被骗过） | 组件级严格校验：拒绝空组件、`.`、`..`；同时把原本断言"允许"的测试反转成回归锁 |
| 2 | **P0** | 润色/扩写流式写入的选区位运算：每帧用**已被上一帧改写**的 `content` 再切 `selEnd` → 从第二帧起吞字 + 重复，且随后自动保存落盘（必现） | 生成开始时快照 `base` + 选区，增量按 `base.slice(0,selStart)+buffer+base.slice(selEnd)` 幂等重算；并加"归属守卫"：切章后到达的增量直接丢弃 |
| 3 | **P0** | 正文/修订输出被截断时当"写完了"落盘（唯一校验是 `trim().is_empty()`） | `draft` 阶段：截断 → 放大 1.6 倍预算重跑一次，仍截断则保留较长版并在阶段事件里标 `truncated`；`revise` 阶段：截断 → **保留上一版正文**并提示，不覆盖原稿 |
| 4 | **P1** | 归档冲突导入选「另存为新书」100% 失败（`create_dir_all` 先建好了目录，紧接着 `if new_root.exists()` 恒真） | 存在性判断移到创建之前 |
| 5 | **P1** | 保存模型配置会抹掉 `config.json` 其它键（直接写裸 `LlmConfig`）→ 每日目标归零、封面 API 消失、备份提醒重新开始催 | 改为「读 AppConfig → 只替换 llm 段 → 持锁写回」 |
| 6 | **P1** | `llm_generate` 默认 1200 token 服务"生成 20 章大纲" → 必然截断，前端却报"请检查 API Key 与网络" | 默认 1200 → 2000；`aiDraftOutline` 显式传 4000 |
| 7 | **P1** | critique 1200 → 问题多必截断，解析失败后 verdict 落回 `pass`（"审不了"被当成"没问题"，静默跳过修订） | 提到 2000 |
| 8 | **P1** | characters 900 → 出场 ≥8 人时 JSON 截断，人物表不更新却 emit「已更新（N 人）」 | 提到 1600 |
| 9 | **P1** | audit 2000 + "解析失败也 `succeeded += 1`" → 整批 parse 失败仍报「审计完成，0 问题」 | 提到 3000、批大小 8 → 5、解析失败单独计数（全失败直接 Err，部分失败 emit `audit://warn`） |
| 10 | **P1** | 全书改稿分析 2500 token → 40 章书必然截断且无重试 | 提到 5000 |
| 11 | **P1** | 分层记忆 `take(order-1)` 少取一章 → 第 2 章永远拿不到第 1 章摘要（最相关的上下文丢失） | 改为 `take(order)` + 新增 2 条单测（含 5 章只保留最近 3 条、卷摘要注入） |
| 12 | **P1** | 世界观区 2200 token 且 prompt 不限条数 → 设定丰富的题材必截断；失败直接 Err 丢掉整区 | 提到 3000 + prompt 明确"5~8 条、每条 100~180 字" |
| 13 | **P1** | 生成非当前章时 `syncGeneratedChapter` 直接 return → story 元数据不回写，UI 一直显示「未生成」，用户反复重跑烧额度 | 无条件回写 story（带书籍 id 守卫），仅命中当前章才重读正文 |
| 14 | **P1** | 切章不重置光标/选区 → 上一章选区偏移带到新章，润色/扩写会替换错区间 | 切章重置 `cursorPos/selStart/selEnd`，并先停掉在飞的流式生成 |
| 15 | **P1** | 润色 1400 / 扩写 2000 固定预算 vs 选区上限 3000 字 → 长选区必截断（配合 #2 会吞掉原文尾部） | 按选区长度动态：`polish = 1.6×len+200`、`expand = 3.2×len+400`（上限 8k/12k） |
| 16 | **诊断** | 用量记录不含 `max_tokens / finish_reason / truncated`，截断只能靠"completion 恒等于某常量"肉眼发现 | `UsageEntry` 增三字段（旧 usage.json 零迁移）+ `LlmOut`/`call_model_meta` 透出 finish_reason + `LlmOut::truncated()` 判定（含 provider 不回 finish_reason 时的 99% 撞顶兜底） |

新增/更新回归锁：zip-slip 空组件（反转原断言）、`LlmOut::truncated` 四种判定、记忆链 off-by-one、审计批大小、各阶段 token 预算。门禁：**cargo 283/0 · vitest 105/0 · tsc 0 错 · vite build 成功**。

### 8.3 本轮已处理的历史数据

对用户已生成的《双面侦探》执行了 `tools/repair-outline-placeholders.mjs`：按新参数（10 章/批、4000 token）重跑四批，把 40 章细纲写回 `blueprint.json` 与 `story.json`（outline / 章节标题），写前备份到 `backups/pre-outline-repair-*`。校验结果：细纲占位 0、`outline ↔ chapterId` 全对齐、第 1 章已写的 692 字与章节 id 未动。

### 8.4 未修但已登记的遗留（下轮优先）

1. **`save_story` 整对象覆盖 + 前端长期持有旧快照**：流水线/审计期间任何 story 级编辑都可能回退 `chapterId/wordCount/悬空伏笔`。建议加 `updatedAt` 乐观锁或字段级命令（这是本轮审查里最值得先做的一条）。
2. **`persist` 中 `saving` 早退丢字**：保存飞行中再调用直接返回不排队；切章/生成前的"先落盘"可能落空。改为 Promise 队列。
3. **`openBook/closeBook` 只 abort 改稿**：审计/分析/流水线不随切书停止，结果会写回新书视图。
4. **`applyHook` 不 flush 脏缓冲**：读磁盘旧正文重写钩子，随后覆盖编辑器 → 当前章未保存编辑丢失。
5. **`is_valid_backup_name` 非 ASCII 时间戳 panic**（`stamp[..19]` 非字符边界）。
6. **`book_id/chapter_id` 拼路径校验不全**（`valid_book_id` 不拦 `:`、章节归属未校验）。
7. **导入无大小/条目数上限**（zip bomb）、大小写冲突条目静默覆盖、`<id>.old-*` 残留会被当成第二本书。
8. **导出静默吞错**：章节读失败导空、EPUB 非原子写留半成品。
9. **令牌 panic 泄漏**（pipeline/audit/revision/cover 四处，panic 后该功能永久"任务进行中"）。
10. 前端杂项：`OutlineView` 每次按键全量 `saveStory`（无防抖、可乱序）、`StatsView` 重复词扫描冻界面、`DiffPanel` 折叠丢首行上下文、`SettingLibrary` 宪法无法清空、别称输入吃掉「、」、`SettingsView` 连接测试监听泄漏、世界/知识/设定列表未虚拟化、若干 `void` 无 catch、`StatsView`/`PipelinePanel` 等既有页面仍有 "token/prompt" 字样（灵感界面已达标）。

---

## 九、v2.9.3：并发写一组（`save_story` / `persist` / 切书）

v2.9.2 审查里"最该先做"的一组，三条同源（都是"旧快照覆盖新数据"），一起改避免互相踩。

| # | 问题（原实现） | 修复 |
|---|------|------|
| 1 | **`save_story` 整对象覆盖**：前端长期持有旧 `story` 快照，流水线/审计/命令期间任何一次 story 级保存都会把磁盘上的 `outline[].chapterId`、章节 `wordCount/summary/hook/hooks/draft/tensionTarget`、`memory`、`foreshadows`、`character_states`、`audit` 回退；生成期间新建的章节会被旧快照**直接删掉**（章节从卷里消失、正文成孤儿文件） | 新增 `merge_pipeline_owned_fields`：保存前以磁盘为准合并"非人写字段"，**人写字段（书名/宪法/设定卡/知识库/大纲标题与要点/卷章标题/流水线与钩子配置/资产挂接）仍由前端覆盖**；磁盘上新增而快照里没有的章节一律保留。带单测（`test_merge_pipeline_owned_fields_keeps_disk_state`） |
| 2 | **`persist` 的 `saving` 早退**：保存飞行中再调用直接 `return`，不排队 → 切章/合书/生成前的"先落盘"落空，脏缓冲被后续写入覆盖 | 改为**串行队列**（`persistQueue` + `doPersist`）：调用即入队，执行时读最新 state，连续调用自然合并；回写前校验书籍身份（期间切书则丢弃回写，正文仍已落盘原书） |
| 3 | **切书只 abort 改稿**：`openBook/closeBook` 不停审计/分析/拆书/流水线/流式生成，旧任务跑完把旧书结果写回新书视图；`pipeline://stage` 事件无书籍过滤 | 新增 `abortAllBackground()`（AI 流式 / 流水线 / 审计 / 拆书 / 改稿）在 `openBook`、`closeBook` 统一调用并复位状态；`onPipelineStage` 增加 bookId 守卫 |
| 4 | `valid_book_id` 不拦 `:`（Windows 下 `Path::join` 会丢弃基路径）、控制字符、首尾点、设备保留名（CON/NUL…） | 全部拦截 + 单测（`test_valid_book_id_rejects_windows_hazards`） |
| 5 | `save_chapter_core` 不校验章节归属：前端串书时会把正文写进错书目录并"成功"返回 | 写入前校验章节存在于该书，否则 Err"章节不属于该书…" |
| 6 | `read_chapter_backup` 用非 ASCII 备份名可在 `stamp[..19]` 触发 `not a char boundary` panic（穿过 IPC 线程） | `is_valid_backup_name` 先判 ASCII 再切片；`backup_stamp_display` 改为 char 边界安全切片 |
| 7 | `applyHook` 不 flush 脏缓冲：`set_chapter_hook` 读磁盘正文整体重写，随后覆盖编辑器 → 刚打的字丢失 | 进入前 `await persist()` |

门禁：**cargo 285/0**（283 + 2）、vitest 105/0、tsc 0 错、vite build 成功。

---

## 十、v2.9.4：用户反馈的三个 UI 问题

| # | 问题 | 根因 | 修复 |
|---|------|------|------|
| 1 | **书架点「继续」无反应** | `openBook` 只把书装进内存，**从不切视图**——全仓库只有灵感成书（`createBookFromBlueprint`）会 `set view:'write'`；从书架开书界面纹丝不动。属 v2.0 起的既有缺陷，此前进入写作页全靠灵感流程，未暴露 | `openBook` 补 `view:'write'`（含 focusMode/cursor/选区重置）；`persist` 失败不再阻塞开书；`loadCharacterStates` 改为非阻塞；Home 卡片点击/Enter、草稿弹窗「继续」、「从一句话开始」四处调用全部 `.catch()` → 书架可见提示（"打开失败：书稿数据可能已损坏"），不再静默 |
| 2 | **左侧导航栏不美观** | `label.slice(0,2)` 截断：'灵感 · 大纲' 与 '灵感箱' 都显示"灵感"、"拆书风格卡"截成"拆书"、"共享世界观"截成"共享"；过时的 M3/M4 "解锁"徽标（功能实际全开放） | 独立 `short` 短标签字典（书架/写作/设定/世界/知识/大纲/伏笔/人物/审计/分析/风格/改稿/灵感/统计/设置，全部不重复）；删除 M 徽标；完整名称进 tooltip + `aria-label`；细化选中态（`ring-1 accent/25`）与悬停（图标 `group-hover:scale-110`、logo 按压反馈）；w-16 布局与位置零变化 |
| 3 | **"测试连接"按钮丑且报错会变形** | 测试结果文字内联在按钮行里：报错一长（HTTP 状态 + 300 字详情）整行被撑变形；监听器只在 done 里退订（超时/断流则泄漏），且无超时 → 永久"测试中" | 按钮固定 `w-32` 居中；结果**独立成行**，按结果着色（成功绿 / 失败红底提示条），文字可换行不再挤压按钮；监听句柄改 ref 管理 + 卸载清理；30 秒超时兜底（"连接超时（30 秒无响应）"） |

门禁：tsc 0 错 · vitest 105/0 · vite build 成功（纯前端改动，Rust 零变化，cargo 285/0 维持）。

---

## 十一、v2.9.5：导入/导出健壮性一组（提升方案第一批）

| # | 问题（原实现） | 修复 |
|---|------|------|
| 1 | **导入无配额（zip bomb）**：解包 `read_to_end` 全量进内存，manifest 的 size 从不校验；100KB 高压缩比恶意包可把磁盘写满、内存打爆 | 累计解压上限 2GB、条目数上限 2 万、单条声明大小上限 512MB；读取用 `Read::take(cap)` 限长（不信任 zip 头声明值） |
| 2 | **大小写冲突条目静默覆盖**：`chapters/C1.md` 与 `c1.md` 在 NTFS 写同一文件，反向对账两者都 `exists()` → 静默丢一章却显示"完好" | 解包前按小写归一查重，冲突即拒绝（回归锁 `test_extract_rejects_case_only_duplicates`） |
| 3 | **`<id>.old-*` 残留被当第二本书**：覆盖导入 `atomic_write(story.json)` 失败时 `?` 直接返回——旧目录已改名永不清理、新目录缺 story.json 成为"打不开的书"；`is_skippable_book_dir` 不认 `.old-` | 写 story.json 失败回滚（新目录销毁、旧目录改回）；`.old-` 纳入跳过规则与启动清理；书内 `chapters/backups/stylecards/revisions` 的 `tmp-*` 残片也一并清理 |
| 4 | **导出静默吞错**：章节读失败 `unwrap_or_default` 导出空串仍 `ok:true`；EPUB `File::create` 后生成失败留下损坏 `.epub`；`format` 任意值当 txt | 读失败（非 NotFound）即 Err 并列出缺失章号；EPUB 先写 `*.epub.tmp-uuid` + `sync_all`，成功后原子 rename，失败清理；format 白名单（txt/md） |
| 5 | **令牌 panic 泄漏**：pipeline/audit/analysis/stylecard/revision/cover/inspiration 七处 `占槽 → 跑任务 → *slot = None` 三段式，任务体 panic 时 `None` 永不执行 → 该功能此后永久"任务进行中"，只能重启应用；`abort` 用 `take()` 提前放槽还可能让收尾方误清新任务令牌；`cover` 不检查已有任务直接覆盖 | 新增 `state::TokenGuard` RAII 守卫（Drop 释放，含 panic 展开；**按代数只释放自己那一代**）；七处入口全部切换；七个 abort 改为 `cancel_slot()` 只取消不 take。+4 条回归锁（双占用拒绝 / cancel 后槽仍占用 / **catch_unwind 模拟 panic 后槽释放** / 代数守卫） |
| 6 | **对账只查存在性**：截断文件也能过对账 | 纳入 size 比对（三处 fixture 的 size 改为按真实字节数计算） |

门禁：**cargo 291/0**（285 + 4 guard + 2 配额）、vitest 105/0、tsc 0 错、vite build 成功。

> 过程记录：改 `state.rs` 的令牌槽类型时又踩了一次 PowerShell `Set-Content` 的中文 GBK 损坏坑（整文件乱码 + 行粘连），已用 write 工具全文重写修复并补全 4 条原测试。**规则重申：任何含中文的源文件只走 write/edit 工具，绝不用 pwsh 字符串替换。**

---

## 十二、v2.9.6：前端体验一组（提升方案第二批，**未打包**，攒着与后续一起出）

| # | 问题（原实现） | 修复 |
|---|------|------|
| 1 | **大纲页每键全量 `saveStory`**：300 章的书每敲一个字重写几百 KB，且并发无序（后 resolve 者覆盖前者） | store `setOutline/setOutlineHookType` 改为**乐观更新 + 800ms 防抖 + 串行队列**（`outlineSaveState`），落盘失败回退 pending 下次重试并提示；新增 `flushOutline()`，`openBook/closeBook/generateOne/generateAll` 动身前先 flush，防丢 |
| 2 | **统计页重复词扫描冻界面**：300 章 `Promise.all` + 百万字双滑窗同步跑 | 分批加载（并发 6）+ 每批让出事件循环；重计算前再让出一次 |
| 3 | **DiffPanel 折叠丢首行上下文**：折叠态只渲染尾部 2 行，左右栏行数与「+N/−N」不自洽 | 折叠态先渲染首部 2 行、按钮、再尾部 2 行 |
| 4 | **设定库故事宪法无法清空**：`value={draft \|\| story.constitution}` 删空瞬间回填旧值 | 改受控本地态（`useState(constitution)` + 随 story 同步），空串合法，blur 时按差异保存 |
| 5 | **别称输入吃掉「、」**：`value={join('、')}` + onChange 即时 split，只能录一个别称 | 抽共用 `AliasInput`（本地文本态，失焦/回车再 split），SettingLibrary / KnowledgeView 接入 |
| 6 | **零散 `void` 无 catch**：WorldView 挂载/卸载/排除失败是未处理拒绝、无提示 | 三处补 try/catch + `flash('xx失败：…')` |
| 7 | **文案红线**：StatsView/PipelinePanel/ForeshadowView/AuditView/StyleAnalyzeView/BookAnalysisView 共 16 处 "token/prompt/LLM" | 统一改为「消耗 / 额度 / 模型调用 / 写作上下文」 |
| 8 | **弹窗无 Esc / 无 aria**：ChapterHistoryPanel 标题写着「Esc 退出」但没实现；Home 草稿弹窗、知识/设定编辑弹窗都只能点遮罩 | 新增 `useEscape` hook，四处弹窗接入；补 `role="dialog" aria-modal aria-label` |
| — | **长列表虚拟化**（第二批 #6） | **未做**：接 `VirtualList` 需改 Sidebar 章节树结构，风险与收益不匹配本轮，留第三批搭车 |

门禁：tsc 0 错 · vitest 105/0 · vite build 成功（430.20 kB）。**本版未打包**（用户要求攒着一起出），源码版本号已升 2.9.6。

---

## 十三、v2.9.7：正确性收尾（提升方案第三批，**未打包**）

| # | 问题（原实现） | 修复 |
|---|------|------|
| 1 | **字数统计把中文标点各计 1 词**：3000 字章节系统性虚高 8~12%，每日目标/全书字数随之偏高 | `count_words` 新增 CJK 标点判定（0x3000–0x303F 与 0xFF00–0xFFEF），标点不计词；英文标点维持原规则。固化旧行为的 3 条断言同步改正 |
| 2 | **备份节流表无上限 + 时钟回拨下溢**：`LAST_BACKUP` 只增不删；`now - last` 回拨时下溢回绕 → 立刻备份并快速轮转掉好备份 | `saturating_sub`；超 1000 条时淘汰 1 小时前的记录 |
| 3 | **损坏 JSON 静默清空**：`blueprints.json / usage.json / writing.json` 解析失败直接回落空值，下一次保存就把损坏文件覆盖——用户数据无提示蒸发 | 新增 `storage::read_json_salvage`：损坏时先把原件改名 `.corrupt-<ts>` 保留现场再回落；三处接入 |
| 4 | **`list_books` 用 `story.id`**：旧版/手改缺 id 时补成 "unknown" → 书架出现打不开的幽灵书，且后续保存分裂出 `novels/unknown/` | `list_books` 以目录名为 id；`load_story_from` 在 id 缺失/不一致时按目录名回填，彻底消灭 "unknown" |
| 5 | **`world.json` 的 `entry_count` 读-改-写无锁**：并发保存两条条目互相覆盖计数 | `world_save_entry / world_delete_entry` 整体持 `write_lock`（已确认 `save_entry/load_entries` 内部无嵌套加锁） |
| 6 | **`blueprint_draft_discard`（清空全部草稿）仍注册**：多草稿下无鉴权边界，前端早已改用按 id 删除 | 命令、注册、前端 API 与类型声明四处一并下线 |
| 7 | **删章后伏笔/人物状态全书序号不重排**：`mark_overdue` 与 lint 规则 6 按错位序号判定（假"回收早于埋设"、债务告警指错章） | 新增纯函数 `shift_chapter_indices`：> 被删章的序号一律 −1；恰好落在被删章的伏笔保留编号并标记待确认；`delete_chapter` 删前记序号、删后重排。改稿计划是独立文件，执行时本就按 `chapter_idx` 校验存在性，不动 |
| — | 导出 format 白名单 | 已在 2.9.5 完成 |

门禁：**cargo 294/0**（291 + 3 回归锁：损坏文件保留现场 / 序号重排 / id 回填）、vitest 105/0、tsc 0 错、vite build 成功。**未打包**，源码版本号 2.9.7。

---

## 十四、v2.9.8：阶段性审查修复（**未打包**）

三路并行只读审查（后端复验 / 前端复验 / 产品展望）后的修复，详见 **docs/REVIEW-AND-ROADMAP.md**。要点：

- **回退 5 条**（均为最近几轮修复引入）：取消不即时（HTTP 期间不响应令牌，`select!` 修复）、`.old-*` 清理可能删掉原书唯一副本（先判断恢复）、大纲防抖快照回退设定卡/宪法（`saveStoryNow` 统一收口 16 处立即保存）、切章丢一次落盘（persist 改快照入队）、"磁盘新增章节一律保留"复活孤儿（前端导入后重载兜底）。
- **遗留 12 条**：Sidebar 动画延迟封顶（300 章末尾 9s 不可见）、AI 流式期间编辑器只读、改稿执行接截断护栏、初稿落盘前取消检查、合并白名单补 `cover`、`config.json` 损坏保留现场（最危险的 `unwrap_or_default`）、审稿解析失败不当 pass、垃圾草稿过滤、另存为新书失败回滚、二分深度上限、`removeChapter` 前 flush、`AliasInput`/`useEscape` 修正。
- 门禁：cargo 294/0 · vitest 105/0 · tsc 0 · build 成功。版本号三处升 2.9.8。

---

## 十五、v2.10.0：「敢写长」——成本与安全底线

对应 docs/PRD-v2.10.md / docs/ARCHITECTURE-v2.10.md。P0 四项 + P1 四项全部落地。

### P0-1 预算与预警
- `AppConfig` 增 `budget_monthly / budget_unit / budget_block`，`LlmConfig` 增 `price_input / price_output / max_output_tokens`（serde default 零迁移）。
- `llm::month_usage` 聚合所有书 `usage.json` 本月条目（按本地时区月份），`compute_budget_overview` 计算口径与比例；**单价为 0 时即便配置 cny 也自动回落"万 token"口径**并提示。
- `llm::budget_guard` 前置到 **8 个 LLM 入口**（7 个令牌槽 acquire 前 + `llm_generate` + 流式 `llm_run`），达 100% 且开拦截 → `Err("本月预算已用完…")`，**不发出网络请求**。
- UI：统计页用量页签顶部预算进度条（≥80% 黄 / ≥100% 红）+ 撞顶次数；导航「统计」图标右上角预警小点；设置页"预算与用量"卡片。

### P0-2 模型分级
- `LlmConfig.drafter: Option<Box<LlmConfig>>` 与 `editor` 同构；`resolve_drafter()` 镜像 `resolve_editor()`（留空字段回填主模型）。
- 流水线：`draft/summary/foreshadow/hook` 用 drafter，`critique/revise` 用 editor，`plan` 用主模型；编辑器续写/润色/扩写走 drafter。
- 设置页"写作模型"预设区（镜像毒舌编辑模型 UI）。+1 单测（回落语义）。

### P0-3 续写拼接 + 二分自愈通用化
- `prompt::draft_continue_stage` + `join_tail`（按句末标点找重叠锚点去重；找不到则去掉 head 末尾半句再拼）。pipeline draft 阶段：截断 → 续写拼接一次（stage=`draft_continue`）→ 仍截断才放大重跑（保留 2.9.2 兜底）。+1 单测 5 个用例。
- `llm::call_json_bisect(range, depth_max, call, split)` 通用二分器（RPITIT 写法零新依赖；深度上限 2 → 最坏 7 次调用而非 38 次）。**audit 已接入**（单批解析失败按章二分）。revision_analyze / inspiration world 两处**本轮未接**（收益小于风险，留 2.10.1）。+3 单测。

### P0-4 自动归档 + 同步盘提示
- `archive::auto_archive_all`：超期（`auto_archive_days`，默认 7）→ 每本书导出到 `backups/auto/<id>-<stamp>.nwarc`，按书保留 `auto_archive_keep` 份（默认 8）；跳过 `_inspiration`；失败只 log。`main.rs startup_cleanup` 后延迟 5s 后台跑。
- `is_sync_dir`：数据目录含 OneDrive/Dropbox/坚果云/iCloud/Google Drive 且未提示过 → emit `app://sync-hint`，前端顶部一次性横幅（可关闭，`dismiss_sync_hint` 记录）。
- 设置页备份管理区加自动归档两行 + 「立即归档」按钮。+4 单测。

### P1 搭车
- **P1-1 蓝图改字数重算章数**：`applyAnswer` 检测字数题变化且蓝图已存在 → 同步 `wordTarget`、按 `words_toChapters` 重算 `chapterCount`，细纲按新章数补占位/截断，提示"建议重新生成细纲"。
- **P1-2 导出持锁**：`export_archive_core` 改为先拷贝到暂存目录、再对暂存目录收集 size + 打包，期间自动保存不影响一致性。
- **P1-3 流式 finish_reason + 超时**：`stream_llm` 解析末帧 `finish_reason` 随 `llm://done` 透出；`read_timeout(120s)`；流式也走 `record_usage_ex`（撞顶可统计）。
- **P1-4 预算取 min**：润色/扩写动态预算对 `max_output_tokens` 取 min。

### 工程事故记录
- `vite build` 稳定 **StackOverflow**：根因是 **Tailwind v4 默认扫描 cwd 下所有非 gitignore 文件**，项目里 `.npm-cache/`（npm 镜像缓存，数万文件）与 `data/appdata/EBWebView` 不在默认忽略列表，oxide 引擎扫描时栈溢出。修复：`@import 'tailwindcss' source(none); @source './';` 显式限定只扫 `src/`。**副作用是好事**：build 从 12s 降到 0.6s，CSS 从 55KB 降到 48.9KB（去掉了缓存文件里误匹配的"类名"）。
- `applyAnswer` 初版把 `setNotice` 放进 `setDraft` 的 updater 内，React state updater 重入 → 改为在 updater 外计算并触发副作用。

### 门禁
**cargo 305/0**（294 + 11：drafter 回落 / 预算聚合 / 口径回落 / join_tail / 二分器×3 / 自动归档×4）· vitest 105/0 · tsc 0 · vite build 611ms（443KB）。

### 留给 2.10.1
- revision_analyze / inspiration world 接入 `call_json_bisect`（后端，半天）
- 流式前端收到 `finishReason=length` 时的"续写被截断，可再点一次"提示（事件已透出，UI 未接）
- `.npm-cache/` 移出项目目录或加 `.gitignore`（根治而非绕过）

---

## 十六、下一步建议

1. **体验验证**：`npm run tauri dev` 实跑四条新链路——分区只重生成细纲（取消后核对条数仍等于预计章数）、访谈继承拆书风格卡后第 1 章文风、追问两轮后入口消失、书架多草稿并行与删除。
2. **数据兼容抽查**：拿一份 v2.8 时期的 `blueprints.json`（单对象）启动确认自动包装 + 内容完整，再确认多草稿并存时不互相覆盖。
3. **下轮候选**：第六节 1~2（令牌与轮次的强一致）+ 3~4（资产三态与灰态行）→ 多卷规划（v2.8 已预留演进路径，需 `volumes: Vec<BlueprintVolume>` 破坏性重构，单独立项）。
4. **发布**：v2.9.0 安装包可直接分发（覆盖安装保留 `%APPDATA%` 数据目录，v2.0~v2.8 书稿与草稿自动兼容）。
