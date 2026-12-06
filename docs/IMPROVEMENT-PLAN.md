# 小说工坊 提升方案（v2.9.4 之后）

> 整理时间：2026-12-06 · 依据：v2.9.2 三路全项目审查（LLM 预算 / Rust 后端 / 前端）遗留项 + 真机反馈
> 已完成部分见 docs/PROJECT-REPORT-v2.9.md §四/§七/§八/§九/§十（2.9.0 → 2.9.4 共 40+ 项修复）

## 已交付（v2.9.0 → v2.9.4，摘要）

| 版本 | 内容 |
|---|---|
| 2.9.0 | 精进轮：蓝图分区重生成、访谈继承文风/世界观、追问式访谈、多草稿 |
| 2.9.1 | 章节细纲批截断 P0（批 20→10、上限 2600→4000、二分自愈） |
| 2.9.2 | 全项目审查 16 项：zip-slip、润色/扩写流式吞字、截断护栏（draft/revise）、各阶段 token 预算、finish_reason 诊断、记忆链 off-by-one、审计误计成功等 |
| 2.9.3 | 并发写一组：save_story 字段保护、persist 串行队列、切书全量 abort、book_id/chapter_id 校验、备份名 panic |
| 2.9.4 | 书架「继续」不切视图（v2.0 起既有缺陷）、导航栏短标签去 M 徽标、测试连接按钮重做（定宽/结果独立行/30s 超时） |

---

## 第一批：导入 / 导出健壮性 —— ✅ 已完成（v2.9.5，2026-12-06）

全部六项落地，cargo 291/0。详见 docs/PROJECT-REPORT-v2.9.md §十一。

| # | 问题 | 现状证据 | 修法 |
|---|------|---------|------|
| 1 | 导入无配额（zip bomb） | archive.rs 解包 `read_to_end` 全量进内存，manifest 的 size 从不校验 | 累计解压字节上限（2GB）+ 条目数上限 + 单条 `take()` 限长 |
| 2 | 大小写冲突条目静默覆盖 | `C1.md` 与 `c1.md` 在 NTFS 写同一文件，对账仍"完好" | 解包前 lowercase 归一查重，冲突拒绝 |
| 3 | `<id>.old-*` 残留被当第二本书 | 覆盖导入在目录换位后、story.json 重写失败时直接 return，旧目录永不清理；`is_skippable_book_dir` 不认 `.old-` | 替换收进闭包失败回滚；跳过规则 + 启动清理加 `.old-` |
| 4 | 导出静默吞错 | 章节读失败导出空串仍 `ok:true`；EPUB `File::create` 后生成失败留半成品且非原子 | 读失败即 Err（列缺失章号）；EPUB 先写 tmp 再 rename，失败清理 |
| 5 | 令牌 panic 泄漏 | pipeline/audit/revision/cover 四处 `*token = None` 不保证执行，panic 后功能永久"任务进行中" | RAII guard（Drop 清槽），四处统一 |
| 6 | manifest 对账只查存在性 | 截断文件也能过对账 | 对账纳入 size 比对 |

## 第二批：前端体验 —— ✅ 已完成（v2.9.6，2026-12-06，未打包）

8/9 项落地（长列表虚拟化留第三批搭车），tsc 0 / vitest 105 / build 成功。详见 docs/PROJECT-REPORT-v2.9.md §十二。

| # | 问题 | 修法 |
|---|------|------|
| 1 | OutlineView 每次按键全量 `saveStory`（300 章 = 每字几百 KB 落盘，且并发可乱序） | 本地 draft + 800ms 防抖，或串行队列 |
| 2 | StatsView 重复词扫描冻界面（300 章 ×150 万字双滑窗同步跑） | 分批 await（并发 6~8）或移 Rust 侧 |
| 3 | DiffPanel 折叠丢首行上下文、与 PipelinePanel 两套 diff 实现 | 补 `slice(0,2)`；统一到 diff.ts |
| 4 | SettingLibrary 故事宪法无法清空（`value={draft \|\| story.constitution}` 删空即回填） | 本地 state 受控，空串合法 |
| 5 | 别称输入吃掉「、」分隔符（KnowledgeView / SettingLibrary 即时 split） | 本地文本态，失焦再 split（WorldView 已有正解） |
| 6 | 长列表未虚拟化（Sidebar 300 章、知识库、伏笔表全量 DOM；入场动画延迟上限 9s） | 接 VirtualList（先卷分组），或动画延迟 clamp 0.3s |
| 7 | 零散 `void` 无 catch（WorldView/CharacterStateView/Home 等） | 统一 `run(fn)` 包装，区分"可重试 / 已降级 / 已删除"文案 |
| 8 | 文案红线：StatsView/PipelinePanel/ForeshadowView/StyleAnalyzeView 等仍有 "token/prompt/LLM" 字样（灵感界面已达标） | 统一替换为「消耗 / 模型调用 / 写作上下文」 |
| 9 | 弹窗无 role/aria/Esc（Home 两弹窗、ChapterHistoryPanel 的 title 写着"Esc 退出"但没实现） | 补 role="dialog" + Esc + 初始聚焦 |

## 第三批：正确性收尾 —— ✅ 已完成（v2.9.7，2026-12-06，未打包）

8/8 落地（导出白名单已于 2.9.5 完成），cargo 294/0。详见 docs/PROJECT-REPORT-v2.9.md §十三。

| # | 问题 | 修法 |
|---|------|------|
| 1 | 字数统计把中文标点各计 1 词（系统性偏高 8~12%） | `count_words` 排除标点（注意有测试把现状固化，需同步改） |
| 2 | 备份节流表无上限 + 时钟回拨下溢 | 定期清理 LAST_BACKUP；`saturating_sub` |
| 3 | 损坏文件静默清空（blueprints.json / usage.json / writing.json） | 损坏时改名 `.corrupt-<ts>` 保留现场再回落默认 |
| 4 | `list_books` 用 `story.id` 而非目录名（缺 id → "unknown" 书架幽灵） | 以目录名为 id + 不一致提示 |
| 5 | `world.json` entry_count 读改写无锁；config 类保存读不加锁 | 补 `write_lock()` |
| 6 | 导出 format 任意值当 txt | 白名单校验 |
| 7 | `blueprint_draft_discard`（清空全部草稿）已无前端调用 | 下线命令 |
| 8 | 删章后伏笔/改稿全书序号不重排（债务告警指错章） | 删章时序号 -1，或改章节 id 派生 |

## 第四批：AI 质量与体验 —— 🟡 部分完成（v2.10.0，2026-12-06）

| # | 内容 | 状态 |
|---|---|---|
| 1 | 二分重试抽成通用 `call_json_bisect` | ✅ 已抽出并接入 audit；revision_analyze / inspiration world **留 2.10.1** |
| 2 | usage 页"撞顶次数"列 | ✅ 统计页预算条下方显示 |
| 3 | 蓝图存在后改字数 → 重算章数 | ✅ |
| 4 | 长任务流式进度 | ❌ 未做 |
| 5 | 多卷规划 | ❌ 单独立项（3.0） |
| 6 | draft 截断"续写拼接" | ✅ `draft_continue_stage` + `join_tail` |

v2.10.0 另含路线图 P0：预算与预警、模型分级、自动归档、同步盘提示。详见 docs/PROJECT-REPORT-v2.9.md §十五。

| # | 内容 | 说明 |
|---|------|------|
| 1 | 把细纲的二分重试抽成通用 `call_and_parse_bisect` | 套到 audit（按章二分）、revision_analyze（按章分片）、inspiration world（按条数减半），所有"临界但有自愈" |
| 2 | usage 页加"撞顶次数"列 | UsageEntry 已有 truncated 字段，前端一行表格 |
| 3 | 蓝图存在后修改字数答案 → 重算章数 | 现在 `resolve_word_target` 优先 bp.wordTarget，改了不生效，与访谈页提示矛盾 |
| 4 | 大纲/改稿分析的流式进度 | 现在长任务只有批级进度 |
| 5 | **多卷规划**（单独立项） | `volumes: Vec<BlueprintVolume>` 破坏性重构，牵动分批生成/成书映射/蓝图 UI；v2.8 已预留演进路径，clamp 75 万字兜底 |
| 6 | AI 正文流中断恢复 / finish_reason=length 时续写补齐 | draft 已有放大重跑，可升级为"续写拼接"省 token |

## 排期建议

- **2.9.5 = 第一批**（纯后端、低风险、不花额度，我随时可做）
- **2.9.6 = 第二批**（前端，tsc/vitest 兜底）
- 第三批搭车分布进上面两版
- 第四批等你充值后按需立项，多卷规划单独立项
