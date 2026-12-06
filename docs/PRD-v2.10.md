# 小说工坊 v2.10 增量 PRD

> 作者：许清楚（Xu）· 产品经理 | 日期：2026-12-06 | 状态：已评审（用户确认"准备 2.10"）
> 技术栈：Tauri 2.x + Rust 后端 + Vite/React 18/TS/Tailwind/Zustand 前端（沿用，不新增依赖）
> 范围：**仅描述相对 v2.9.8 的增量**。主题：**「敢写长」——成本与安全底线**
> 基线：v2.9.8 源码全绿（cargo 294/0、vitest 105/0、tsc 0 错），安装包已出。
> 依据：docs/REVIEW-AND-ROADMAP.md §三 路线图 v2.10 + §一"仍留的"

## 一、产品目标

v2.9 系列把"写"做到好用，但用户旅程里最痛的三个断点都跟"钱"和"丢稿"有关：

1. **算不起**：300 章全开流水线≈上千次模型调用，usage 页只有事后账单。用户没有预算、没有预警、不能按阶段选便宜模型。真实用户反馈"没 token 了"——这不是功能问题，是**成本不可控**。
2. **续写浪费**：正文被 `max_tokens` 截断时只会放大预算整篇重跑，一次截断等于白花一次的钱；审计/改稿分析/世界观生成的"二分自愈"只给了细纲一处。
3. **存不稳**：没有自动定期归档，只有"超过 N 天未备份提醒"；数据目录放在 OneDrive/坚果云 时，`atomic_write` 的 tmp+rename 会制造冲突副本，用户不知道。

**v2.10 目标**：让用户**算得起、存得稳**。以最小增量落地预算/模型分级/续写拼接/自动归档四件事，并顺手收掉 v2.9 审查"仍留的"里四条低成本项。

**成功标准**：用户能设定月预算并在达 80% 时收到预警、100% 时可选拦截；能让初稿/摘要走便宜模型、审稿/修订走贵模型；正文截断不再整篇重跑；每周自动多一份 .nwarc；同步盘用户在第一次写书前就知道风险。

## 二、用户故事

- 作为自费额度的作者，我在设置页填"本月 50 元"，侧栏/统计页显示"已用 38 / 50"，到 80% 时看到黄色预警，到 100% 时生成按钮被拦（可关）。
- 作为想省钱又不想降质量的作者，我把"毒舌编辑/修订"指向贵模型，"初稿/摘要/伏笔"指向便宜模型，一章的成本直接降一半，审稿质量不变。
- 作为写到 300 章的作者，初稿被截断时软件自动"接着写"补齐，而不是从头再生成一遍；审计批解析失败时自动二分而不是报"0 问题"。
- 作为把数据目录放在坚果云的作者，我第一次保存时看到一次性提示"同步盘可能与原子写冲突，建议把自动归档目录放到同步盘、数据目录放本地"；每周一开软件时发现 `backups/auto/` 多了一份上周的整书归档。

## 三、复用与新增边界

| 能力 | 处理方式 |
|---|---|
| `UsageEntry`（已有 `truncated/finish_reason/max_tokens`） | **复用**：预算统计直接按 `usage.json` 聚合，不另建账本 |
| `LlmConfig.editor` + `resolve_editor()`（types.rs:290） | **扩展**：`editor` 已是"毒舌编辑预设，留空回落主模型"。把它泛化为"分级预设"：新增 `LlmConfig.drafter`（初稿/摘要/伏笔/人物 用），`editor` 语义不变（审稿/修订用）。两者都"留空回落主模型" |
| `call_and_parse`（inspiration.rs）+ 细纲二分栈 | **重构复用**：抽成 `llm::call_json_bisect`，套到 audit / revision_analyze / inspiration world |
| `draft` 阶段截断护栏（pipeline.rs，2.9.2 的放大重跑） | **替换**：截断 → 续写拼接（一次），拼接后仍截断才放大重跑 |
| `archive.rs export_archive_core` + `last_archive_at` 节流 | **复用**：自动归档 = 启动时检查"距今 ≥ N 天"则调用导出到 `<data>/backups/auto/<书名>-<日期>.nwarc` |
| 设置页 `SettingsView`（901 行） | **小改**：新增"预算与模型分级"区、"自动归档"区；不重排现有区块 |
| `data_dir` 检测 | **新增**：启动时读 `data_dir` 路径，含 OneDrive/Dropbox/坚果云/iCloud 关键词则一次性提示（config 里记 `sync_dir_hint_shown`） |

**不动**：`Story`/`Volume`/`ChapterMeta` 结构、pipeline 状态机各阶段顺序、`DraftStore`、`blueprints.json` 格式。

## 四、需求池

### P0 —— 本轮必做

#### P0-1 预算与预警

**需求**：设置页可设"月预算"（单位二选一：元 / 万 token，默认元；0 = 不限）。统计页"用量"页签顶部显示本月已用 / 预算与进度条；达 80% 时侧栏（NavRail）显示黄色小点 + 统计页横幅；达 100% 时**可选**拦截所有 LLM 任务（开关，默认关——拦截是硬行为，默认只提示）。

**关键设计**：
- 费用换算：`usage.json` 只记 token 数不记价格。新增 `LlmConfig.price_input / price_output`（元 / 百万 token，默认 0 = 未知），费用 = Σ(prompt×in + completion×out)/1e6。价格为 0 时预算单位自动降级为"万 token"口径并提示"未配置单价，按 token 计"。
- 拦截点：`take_inspiration_token / TokenGuard::acquire` 之前统一过一道 `budget_guard()`（Rust 侧硬拦截，前端提示为软提示）。拦截返回 `Err("本月预算已用完，可在设置页调整预算或关闭拦截")`。
- 聚合口径：按 `UsageEntry.ts` 的月份过滤（本地时区），跨书汇总。
- **预算数据不落 usage.json**，只在 `AppConfig` 增 `budget_monthly / budget_unit / budget_block / price_input / price_output`。

**验收标准**：
1. 设置页可填预算与单价；单价为 0 时预算口径自动切 token 并有提示。
2. 统计页显示"本月已用 X / 预算 Y"进度条；80% 黄、100% 红。
3. 开启拦截后，达 100% 时点任何 AI 任务返回中文短句提示，不发出网络请求；关闭拦截只提示不拦。
4. 旧 config.json（无新字段）读取正常，新字段取默认。

#### P0-2 模型分级（阶段预设）

**需求**：设置页"AI 模型接入"下新增"分级预设"折叠区：**写作模型**（`drafter`：初稿/摘要/伏笔识别/人物状态/续写/润色/扩写）与**审稿模型**（`editor`：毒舌编辑/修订；语义沿用 v2）。两者都可"留空沿用主模型"。

**关键设计**：
- `LlmConfig` 增 `drafter: Option<LlmConfig>`（与现有 `editor` 同构；serde default）。`resolve_drafter()` 镜像 `resolve_editor()`。
- 流水线 `run_inner`：`draft/summary/foreshadow/characters` 阶段用 `drafter_config`，`critique/revise` 用 `editor_config`，`plan` 用主模型。编辑器四模式（`stream_llm`）用 `drafter_config`。
- 不改 `prompt.rs`（prompt 单一来源）；只改 pipeline.rs / llm.rs 取哪个 config。
- 保存配置时 `save_config_file` 已是"只替换 llm 段"（2.9.2 修），`drafter` 作为 `LlmConfig` 子字段自然随之写入。

**验收标准**：
1. 设置页可分别填写作/审稿模型；留空时显示"沿用主模型"。
2. 流水线跑一章，usage.json 里 draft/summary 阶段的 `model` 字段 = drafter 模型名，critique/revise = editor 模型名。
3. 续写/润色/扩写走 drafter。
4. 旧配置（无 drafter）读取正常，全部走主模型。

#### P0-3 续写拼接 + 二分自愈通用化

**需求**：
- **正文截断续写**：`draft` 阶段 `finish_reason=length` 时，不再放大预算整篇重跑，而是以已完成部分尾部 3000 字为上文、发一次"续写"调用（max_tokens 同原预算），拼接时去掉重叠（按句末标点对齐，找不到则直接拼接）。拼接结果仍截断 → 再放大 1.6 倍整篇重跑一次（保留 2.9.2 兜底）。
- **二分自愈通用化**：把 `inspiration.rs` 细纲的"区间栈 + 深度上限"抽成 `llm::call_json_bisect(range, call: impl Fn(range) -> Future<Option<T>>, split: impl Fn(range) -> (range, range), depth_max)`。套到三处：① audit 单批解析失败 → 按章二分（BATCH_SIZE=5 → 2~3 → 1）；② revision_analyze 解析失败 → 按章范围二分；③ inspiration world 解析失败 → 要求条数减半重试（"最多 4 条"→"最多 2 条"）。

**验收标准**：
1. draft 截断时发出的是"续写"调用（usage 里多一条 `stage=draft_continue`），拼接后正文长度 ≥ 原预算对应字数，无重复段。
2. audit 某批解析失败：自动二分后仍能拿到子批结果；全部子批失败才计 `parse_failed`。
3. revision_analyze 40 章书不再"分析失败"。
4. world 生成失败时降级到更少条数而不是直接 Err。

#### P0-4 自动归档 + 同步盘提示

**需求**：
- **自动归档**：设置页"备份管理"区新增"每 N 天自动导出整书归档（N 默认 7，0 = 关）"与"自动归档保留份数（默认 8，0 = 不限）"。应用启动时（`main.rs setup` 后延迟 5 秒）检查 `last_auto_archive_at`，超期则对**每本书**导出到 `<data>/backups/auto/<bookId>-<yyyyMMdd-HHmm>.nwarc`，超过保留份数的按书删最旧。
- **同步盘提示**：启动时若 `data_dir` 路径（不区分大小写）含 `onedrive / dropbox / nutstore / 坚果云 / icloud / google drive`，且未提示过（`AppConfig.sync_dir_hint_shown`），前端顶部显示一次性横幅："数据目录位于同步盘，原子写入可能与同步冲突产生副本文件。建议把数据目录放到本地、把自动归档目录放到同步盘。"可关闭不再提示。

**验收标准**：
1. 设置页可设自动归档周期与保留份数；默认开（7 天 / 8 份）。
2. 启动 5 秒后若超期，`backups/auto/` 出现每本书一份归档；不足周期不重复导出。
3. 超过保留份数时删最旧，不误删手动导出。
4. 数据目录在同步盘且首次启动：横幅出现；关闭后不再出现（config 记录）。
5. 自动归档失败（磁盘满等）不阻塞启动，仅 eprintln + 侧栏提示一次。

### P1 —— 搭车收尾（v2.9 审查"仍留的"低成本项）

| # | 项 | 说明 |
|---|---|---|
| P1-1 | 蓝图存在后改字数答案 → 重算章数 | `resolve_word_target` 优先 `bp.wordTarget` 导致改字数不生效。改为：访谈字数答案变化时同步 `bp.word_target` 并 `words_to_chapters` 重算 `chapter_count`，蓝图页提示"章数已按新字数更新，建议重新生成细纲" |
| P1-2 | 导出持锁 | `export_archive_core` 改为"拷贝到暂存目录 → 按暂存文件算 size → 打包"，期间不读原目录 |
| P1-3 | 流式 finish_reason + 客户端超时 | `stream_llm` 解析 `finish_reason`，经 `llm://done` 透出 `{finishReason}`；`reqwest` 加 `read_timeout(120s)`；前端续写收到 `length` 时提示"续写被截断，可再点一次" |
| P1-4 | 预算对模型上限取 min | 润色/扩写动态预算 `min(计算值, config.max_output_tokens.unwrap_or(计算值))`；`LlmConfig` 增可选 `max_output_tokens` |

### P2 —— 明确不做（本轮）

| # | 需求 | 理由 |
|---|---|---|
| P2-1 | 按阶段精确计价（每阶段不同价） | 流水线已支持两档模型，三档以上收益递减；等 usage 数据积累后再评估 |
| P2-2 | 自动降级到便宜模型（预算告急时） | 涉及质量预期变化，应由用户显式切换而非软件自动；v2.11 可评估"一键切换省额度预设" |
| P2-3 | 云端备份 | 与单机定位冲突；自动归档到本地目录已覆盖 90% 诉求 |

## 五、UI 说明

- **设置页**：在"AI 模型接入"卡片内新增折叠区"分级预设"（写作模型 / 审稿模型，各一组 baseUrl/apiKey/model，留空显示"沿用主模型"）；新增独立卡片"预算与用量"（月预算数值 + 单位切换 + 单价输入 + 达 100% 拦截开关）；"备份管理"卡片内加"自动归档"两行（周期 / 保留份数）。
- **统计页 · 用量页签**：顶部新增预算进度条（已用 / 预算，百分比；≥80% 黄、≥100% 红；单价为 0 时副标题注明"按 token 计"）；新增"撞顶次数"小卡（`truncated=true` 计数）。
- **NavRail**：预算 ≥80% 时在"统计"图标右上角显示小黄点（≥100% 红）。
- **全局横幅**：同步盘提示一次性横幅（可关闭）；自动归档失败一次性提示。
- **文案红线延续**：不出现"token/prompt/LLM"——预算单位为 token 时 UI 文案用"万 token"是**允许的计量单位**（与"术语红线"不冲突），其余一律"消耗 / 额度 / 模型"。

## 六、技术要点（给架构的边界）

1. **types.rs**：`LlmConfig` 增 `drafter: Option<LlmConfig>`、`max_output_tokens: Option<u32>`、`price_input: f64`、`price_output: f64`；`AppConfig` 增 `budget_monthly: f64`、`budget_unit: String`（"cny" | "token"）、`budget_block: bool`、`auto_archive_days: u32`、`auto_archive_keep: u32`、`last_auto_archive_at: Option<String>`、`sync_dir_hint_shown: bool`。全部 `camelCase + default`。
2. **llm.rs**：新增 `resolve_drafter()`；新增 `budget::month_usage(data_dir) -> (tokens, cny)` 与 `budget_guard(state)`；新增 `call_json_bisect`；`stream_llm` 透出 `finishReason` + `read_timeout`。
3. **pipeline.rs**：draft 阶段改"截断 → `prompt::draft_continue_stage` 拼接 → 仍截断才放大重跑"；各阶段取 `drafter/editor/主` 三者之一。
4. **audit.rs / revision.rs / inspiration.rs**：接入 `call_json_bisect`。
5. **archive.rs**：新增 `auto_archive_all(dir, cfg)`；`export_archive_core` 改暂存目录方案。
6. **main.rs**：setup 后 `tokio::spawn` 延迟 5s 跑 `auto_archive_all`（失败只 log）。
7. **前端**：`SettingsView` 三处新增；`StatsView` 预算条 + 撞顶卡；`NavRail` 小点；`App.tsx` 同步盘横幅；`api/tauri.ts` 新增 `getBudgetOverview / setBudget / autoArchiveNow`。
8. **serde 兼容铁律不变**；新纯函数（预算聚合、拼接重叠对齐、二分器、保留份数淘汰）必须单测；门禁全绿后打包。

## 七、决策记录

1. **预算默认只提示不拦截**：拦截是硬行为，误拦比超支更恼人；开关默认关，让用户主动选。
2. **单价用"元 / 百万 token"**：与 DeepSeek/智谱/阿里等国内厂商定价页口径一致，用户直接抄。
3. **模型分级只做两档（drafter/editor）**：现有 `editor` 语义不变，新增 `drafter` 镜像；三档以上等数据。
4. **续写拼接只做一次**：拼接两次以上重叠对齐风险陡增；仍截断走 2.9.2 的放大重跑兜底。
5. **自动归档放 `backups/auto/` 而非用户指定目录**：指定目录涉及目录选择器与权限，v2.10 先用固定目录（用户可改数据目录位置），v2.11 再开放。
6. **二分器用闭包而非 trait**：零新依赖、零泛型爆炸；`call_json_bisect` 返回 `Vec<(Range, T)>` 让调用方自己合并。

## 八、待确认问题（实现时若有分歧以此为准，否则按推荐）

1. 预算周期是否按"自然月"（推荐：是，按本地时区 1 日 0 点重置）？
2. 拦截范围是否包含"灵感模式"（推荐：包含，它也是 LLM 任务）？
3. 自动归档是否包含 `_inspiration` 伪书槽（推荐：不包含，它只有 usage.json）？
4. 续写拼接的"去重叠"按句末标点对齐，找不到标点时直接拼接（推荐：是，并在 usage 里记 `stage=draft_continue`）。
