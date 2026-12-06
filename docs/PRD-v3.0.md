# 小说工坊 v3.0 PRD

> 作者：许清楚（Xu）· 产品经理 | 日期：2026-12-06 | 状态：已评审（用户"直接迭代到 3.0"）
> 技术栈：沿用（零新依赖）
> 范围：相对 v2.10.0 的增量。主题：**「多卷长篇」**——打破 75 万字硬顶，补齐灵感→正文最后一公里
> 基线：v2.10.0 全绿（cargo 305/0、vitest 105/0、tsc 0、build 0.6s），安装包已出

## 一、产品目标

v2.x 全系列的目标用户——写 50~300 万字网文的作者——在第七个断点被硬性截断：`words_to_chapters` clamp 300 章/75 万字，`Blueprint` 是单卷结构。写长篇的人要么拆成几本书手动管理（卷间伏笔、人物状态全部断裂），要么放弃。

**v3.0 目标**：让一本书真正容纳多卷，且不破坏 v2.x 积累的任何能力（流水线/审计/改稿/伏笔/人物状态/归档）。

三个成功标准：
1. 用户在灵感模式输入"200 万字"，能拿到 3~5 卷的完整规划，每卷独立生成细纲，成书后是一本多卷书。
2. 多卷书的伏笔/人物状态/审计/改稿/归档**全部照常工作**（它们本就按卷循环，`Story/Volume/ChapterMeta` 不动）。
3. 旧单卷书、旧草稿、旧归档**零迁移**。

## 二、用户故事

- 作为想写 200 万字的作者，我在访谈里填 200 万字，蓝图页显示"共 4 卷"，每卷一个 Tab，各有卷名/卷梗概/章节细纲，可单独重生成。
- 作为写到第 2 卷的作者，流水线写第 2 卷第 50 章时，前情提要/伏笔/人物状态自动跨卷取（本就如此，只是以前不可能有第 2 卷）。
- 作为已有 3 本单卷书的作者，升级后打开一切如旧；我想把其中一本扩成两卷，可以在蓝图页"添加一卷"。
- 作为想在成书前看看文风的作者，我在蓝图页点"试写开篇"，不建书就能看到第 1 章 800 字试写；满意再成书，试写稿可带入第 1 章。

## 三、复用与新增边界

| 能力 | 处理方式 |
|---|---|
| `Blueprint`（单卷结构） | **不动**。新增 `BlueprintVolume { title, summary, blueprint: Blueprint }`——每卷就是一份完整 Blueprint，`gen_core/gen_world/gen_volume/gen_chapter_batches` 零改动复用 |
| `InspirationDraft.blueprint: Option<Blueprint>` | **不动**。新增 `volumes: Vec<BlueprintVolume>`（serde default 空）。`volumes` 非空 = 多卷模式；为空 = 旧单卷模式（读 `blueprint`） |
| `blueprint_to_story(bp, book_id) -> Story` | **扩展为** `blueprint_set_to_story(core: &Blueprint, volumes: &[BlueprintVolume], book_id) -> Story`；旧函数保留为 wrapper（单卷 = 空 volumes） |
| 卷间衔接 | 生成第 k 卷时，把前 k−1 卷的 `volume_summary` + 主线 `premise/conflict/protagonist` 作为附加上下文拼入 `asset_brief`（走现有 `with_asset`，prompt 函数签名不变） |
| `words_to_chapters` clamp(20, 300) | **改为每卷 clamp**。总章数 = Σ 各卷章数；总字数 > 75 万 → 自动按每卷 ≤ 60 万切分（向下取整，至少 1 卷） |
| `Story / Volume / ChapterMeta` | **零改动**。pipeline/audit/revision/foreshadow/characters 本就按卷循环 |
| 分区重生成 `blueprint_regen_section(draft, region)` | 扩展 `volume_idx: Option<usize>`；None = 单卷/第 0 卷 |
| 试写开篇 | 新命令 `blueprint_preview_chapter(draft)`：复用 `draft_stage` prompt，走 `_inspiration` 记账，输出存 `InspirationDraft.preview_chapter: Option<String>`（serde default）。成书时若第 1 章为空则带入 |
| `.nwarc` 归档 | **零改动**（归档的是 `Story` 不是 Blueprint；`blueprint.json` 随书落盘的仍是单卷 core + volumes 数组） |

## 四、需求池

### P0 —— 本轮必做

#### P0-1 多卷规划

**需求**：灵感模式支持多卷。访谈字数 > 75 万时，蓝图页顶部出现卷 Tab（第 1 卷 / 第 2 卷 / …），每个 Tab 内是现有的四区（核心设定共享、世界观共享、分卷大纲独立、章节细纲独立）。

**关键设计**：
- **核心设定区 + 世界观区是全书共享的**（只生成一次，所有卷 Tab 显示同一份）；**分卷大纲 + 章节细纲按卷独立**。
- 卷规划：新增 `volume_plan_prompt(core, total_words, vol_count) -> Vec<{title, summary, word_target}>`——一次调用出所有卷的梗概（3~5 卷 × 150 字 ≈ 1500 token，预算 3000）。
- 每卷的 `Blueprint`：`title/genre/premise/...` 拷贝 core；`volume_title/volume_summary` 取卷规划；`word_target` 取卷规划；`chapter_count = words_to_chapters(vol.word_target)`；`chapters` 走现有 `gen_chapter_batches`（带前卷摘要作上下文）。
- `blueprint_create_book` 扩展：多卷时 `story.volumes = volumes.map(blueprint_to_volume)`；第 1 卷沿用旧映射（含 cards/knowledge/seed），后续卷只建 `Volume { chapters }`。
- 分区重生成的"卷"与"细纲"区带 `volume_idx`；"核心设定"/"世界观"区不带（全书共享）。
- 蓝图页可"添加一卷"（追加空卷，用户填卷名/梗概/字数后生成细纲）、"删除末卷"。

**验收标准**：
1. 访谈填 200 万字 → 蓝图页显示 N 卷 Tab，每卷有卷名/梗概/章数，总章数 = Σ。
2. 每卷可单独重生成"分卷大纲"或"章节细纲"，其他卷与其他区逐字不变。
3. 成书后 `story.volumes` 有 N 卷，各卷章节数 = 蓝图各卷 `chapter_count`；流水线在第 2 卷任意章照常运行。
4. 旧单卷草稿/书/归档读取与显示与 v2.10 完全一致。
5. 字数 ≤ 75 万时不出现卷 Tab（行为同 v2.10）。

#### P0-2 试写开篇

**需求**：蓝图页"创建这本书"旁增加"试写开篇"按钮：不建书，直接用第 1 卷第 1 章细纲生成 800 字左右试写，显示在蓝图页底部可编辑区。满意后成书，试写稿自动写入第 1 章正文。

**验收标准**：
1. 点"试写开篇"→ 进度 → 800±200 字试写出现在蓝图页；可编辑；随草稿保存。
2. 成书后第 1 章正文 = 试写稿（若用户没在蓝图页编辑过则原样）。
3. 试写失败/取消不阻塞成书（`preview_chapter` 保持 None）。
4. 用量记到 `_inspiration` 伪书槽，stage=`preview`。

#### P0-3 补 2.10.1 遗留缺陷

| # | 项 | 说明 |
|---|---|---|
| a | revision_analyze 接入 `call_json_bisect` | 40 章书改稿分析不再"分析失败" |
| b | inspiration world 接入二分 | world 生成失败 → 条数减半重试而非直接 Err |
| c | 流式截断前端提示 | `llm://done.finishReason === 'length'` → 提示"续写被截断，可再点一次" |
| d | `.npm-cache/` 移出项目目录 | 根治 Tailwind 扫描溢出（保留 `@source` 限定双保险） |
| e | 审查"仍留的"#6 | `onForeshadowUpdated/onRevisionDone` 用 `loadBook` 整本刷新前先 `flushOutline` |

### P1 —— 有余力则做

- **F 版本对比 Diff**（路线图 v2.11 G）：`ChapterHistoryPanel` 接 `DiffPanel`，任意两版对比。
- **J 风格卡/世界观导出导入**（路线图 v3.0 J）：JSON 单文件导出/导入。
- **I 键盘优先**（路线图 v3.0 I）：`Alt+数字` 导航、`Ctrl+←/→` 切章。

### P2 —— 明确不做（本轮）

| # | 需求 | 理由 |
|---|---|---|
| P2-1 | 跨卷伏笔预埋（规划阶段就把第 3 卷的伏笔埋进第 1 卷细纲） | 需要卷间细纲互相感知，生成成本翻倍；先用现有"伏笔登记表 + 债务告警"跨卷兜底 |
| P2-2 | 卷级分区重生成"核心设定/世界观"按卷独立 | 与"全书共享设定"的产品定位矛盾 |
| P2-3 | 多卷书的长列表虚拟化（路线图 v2.11 E） | 独立项，与多卷无依赖；3.0 先靠 Sidebar 动画封顶 + `content-visibility` 兜底 |

## 五、UI 说明

- **蓝图页**：标题下方若 `volumes.length > 1` 显示卷 Tab 条（`第 1 卷 · 卷名 · 40 章`），Tab 右侧 `＋ 添加一卷` / `⋯ 删除末卷`；Tab 内仍为四区折叠卡；"核心设定"与"世界观"两卡右上角标注"全书共享"。"分卷大纲"卡改名"本卷大纲"。
- **卷 Tab 切换**：不重置其他卷的编辑状态（各卷 `chapters/volume_title/volume_summary` 独立存于 `draft.volumes[i].blueprint`）。
- **试写开篇**：底部"创建这本书"旁次按钮"试写开篇"；试写稿出现在蓝图页最下方可编辑 textarea，带"重新试写 / 清空"。
- **文案红线**：不出现"提示词/token/prompt/LLM"。

## 六、技术要点（给架构）

1. **types.rs**：`BlueprintVolume { title, summary, word_target, blueprint: Blueprint }`；`InspirationDraft` 增 `volumes: Vec<BlueprintVolume>`、`preview_chapter: Option<String>`、`active_volume: usize`（前端用，后端 default 0）。
2. **inspiration.rs**：新增 `volume_plan_prompt` + `parse_volume_plan`；`blueprint_inner` 流程改为：core → world → 若 `vol_count > 1`：volume_plan → 逐卷 `gen_volume + gen_chapter_batches`（卷间上下文）→ 写 `draft.volumes`；否则走原单卷路径。`blueprint_to_story` 扩展为多卷映射。
3. **命令**：`blueprint_regen_section(draft, region, volume_idx: Option<usize>)`；新增 `blueprint_preview_chapter(draft)`、`blueprint_add_volume(draft)`、`blueprint_remove_last_volume(draft)`。
4. **blueprint.json**：随书落盘 `{ core: Blueprint, volumes: [...] }`？—— **不改**：`blueprint.json` 仍写 core（单卷兼容），volumes 写入 `blueprint-volumes.json`。`blueprint_read` 不变。
5. **serde 铁律**：全部 `camelCase + default`；旧草稿 `volumes=[]` → 单卷路径。
6. **测试**：`volume_plan` 解析、每卷 clamp、多卷映射、卷间上下文拼接、分区重生成带 volume_idx 的隔离性，必须单测。

## 七、决策记录

1. **每卷一份完整 Blueprint 而非扩 Blueprint 内部结构**：复用全部 gen_* 函数零改动；serde 零迁移（旧字段不动）；代价是核心设定在各卷 blueprint 里有冗余副本（前端只展示 core 的，无感）。
2. **核心设定/世界观全书共享**：多卷书的设定一致性由"单份 core"保证，避免各卷世界观漂移。
3. **总字数 > 75 万才进多卷模式**：≤ 75 万保持 v2.10 单卷行为，不让大多数用户面对多余的卷 Tab。
4. **卷规划一次调用出所有卷**：3~5 卷梗概一次生成质量更连贯（模型能看到全局），且省调用；预算 3000 充足。
5. **试写不建书**：避免"试写后不满意还要删书"；用 `_inspiration` 记账与访谈/蓝图一致。

## 八、待确认（实现时按推荐）

1. 自动切卷：推荐"每卷 ≤ 60 万字"（240 章，留余量），总字数 200 万 → 4 卷。
2. 用户能否手动改卷数：推荐 v3.0 允许"添加一卷/删除末卷"，不做任意拖拽。
3. 试写字数：推荐 800±200（prompt 要求 600~1000 字，max_tokens 2000）。
