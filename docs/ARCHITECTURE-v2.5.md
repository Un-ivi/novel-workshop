# 小说工坊 v2.5.0 增量架构设计 + 任务分解

> 作者：高见远（Gao）· 架构师 | 日期：2026-12-26 | 基于 PRD-v2.5 与 ARCHITECTURE-v2 / v2.4
> 五个待确认项裁决（均取保守方案）：
> ① **改稿执行走新 rewrite 命令**（详见 §1.2）：pipeline 是"章纲→初稿→毒舌→修订→钩子→摘要"的正向生成状态机，硬塞"旧正文+修改要点"进去要绕开 Plan/Draft 阶段并伪造中间态，耦合风险大于新写一个 ~150 行的精简命令。rewrite 复用既有 backup_chapter_file / save_chapter_core / llm 同步通道与 parse_llm_json，工作量可控。
> ② **执行前自动全书快照 = 是**：改稿执行器在首次执行某计划前，将全部受影响章（含 chapterId）通过既有 backup_chapter_file 机制逐章强制备份一次（force=true，独立于自动滚动备份），并在计划 JSON 记录 snapshotTaken=true。成本低于 0.5 天（纯复用），换来大改场景可整批回滚。
> ③ **搜索性能口径**：验收 = 打开/切换 < 200ms（含首次冷读）、全书搜索首次冷读放宽到 300ms、后续 < 200ms。理由：100 章 × 5000 字 ≈ 50 万字全量读盘 + 遍历，冷缓存下 IO 占大头属正常；实现上搜索命令首次调用后做进程内缓存（书未变更时复用），自然满足后续 < 200ms。
> ④ **lint 关键词表仅配置文件级**（lint_rules.json，不进 UI 编辑），UI 编辑看用户反馈再做。
> ⑤ **测试书入口仅 dev**：SettingsView "开发者工具" 折叠区按钮 + `#[cfg(debug_assertions)]` 门控注册 generate_perf_book 命令，release 构建不暴露（Tauri 命令注册在 debug 下条件包含；前端入口同时读 `import.meta.env.DEV` 隐藏）。

---

## Part A：系统设计

### 1. 实现方案与模块归属（三功能）

三个功能全部复用既有骨架（storage.rs WRITE_LOCK / 原子写 / 5 份滚动备份、llm.rs 同步通道 + parse_llm_json、prompt.rs 组装、`域://事件` 事件命名、AppState CancellationToken），**目标零新增第三方依赖**。

#### 1.1 性能实测 + 自研虚拟滚动

| 模块 | 归属 | 设计 |
|---|---|---|
| 测试书生成器 | 新 Rust 文件 `perf.rs`，命令 `generate_perf_book(chapters, wordsPerCh, foreshadowDensity)` | 纯程序化：句子模板循环拼接正文（段落池 × 章号轮转，保证重复率可控但规模真实）；同批构造完整 Story（章纲、人物状态含 updated_chapter 历史、伏笔表、分层记忆、writing.json），走 storage::save_story_to / save_chapter_core 正常落盘路径，保证与真实数据同构（能喂给 lint/audit/revision 全链路）。书名 `性能测试书_x章`，id 由 Rust 生成 |
| 指标采集 | 前端 `shared/perf.ts` 纯函数 + SettingsView 开发者面板 | wrapper 模式：`measure(op, fn)` 用 performance.now 打点，渲染类操作（打开书、切换章节）在 requestAnimationFrame 回调后再取一次时间，保证含首帧；三组结果存内存 + localStorage（最近一次），导出 JSON 按钮。Rust 侧 load_story/read_chapter 命令**不改签名**——对照耗时由 perf.rs 提供 `measure_perf_ops` 命令（Rust 内部自测三组操作并返回 elapsed_ms），避免污染生产命令 |
| 虚拟滚动 | 新前端 `shared/VirtualList.tsx` | 自研窗口化：容器 fixed 高度 + overflow-auto，onScroll 取 scrollTop；固定行高（章节树 ROW_H=34、设定库列表 ROW_H 由调用方传入，行高不可控的条目降级为普通渲染）；渲染视口 ±5 buffer 行，上下用 padding 占位撑总高。props：`items, rowHeight, renderRow, overscan=5`。接入点：Sidebar 章节树（平铺卷/章列表传入，卷头也占一行）与 SettingLibrary 列表。若 100 章实测三指标达标，虚拟滚动不接入（代码保留，降为 P2）——**先实测后接入** |

#### 1.2 全书改稿（Global Revision）

| 模块 | 归属 | 设计 |
|---|---|---|
| 计划存储 | `storage.rs` 扩展 revisions/ CRUD | `novels/<书>/revisions/<planId>.json`，list/load/save/delete，planId 由 Rust 生成（`rev_` 前缀），过 is_valid_stylecard_id 同款校验防路径穿越；写入持 WRITE_LOCK 仅落盘瞬间 |
| 计划分析 | 新 Rust 文件 `revision.rs` `analyze_revision(bookId, instruction, fromChapter?)` | **单次 LLM 调用**：输入 = 指令 + 章纲全表（>60 章压缩为每章一行）+ 人物状态表 → prompt 要求输出 JSON 数组 → parse_llm_json 容错解析 → 构造 RevisionPlan 落盘。CancellationToken 可取消（revision_analyze_abort）。本版不做分析侧 map-reduce |
| 执行编排 | `revision.rs` `run_revision(bookId, planId)` | 批次执行：取所有 approved 条目按 chapterIdx 升序，每批 ≤3 章串行；每批 prompt = 批内各章正文 + 各自 notes + 既有 revise 上下文（前情摘要/人物状态，复用 prompt.rs）；每批走**新 rewrite 通路**（llm 同步调用 → parse_llm_json/text → 每章先 backup_chapter_file(force=true) 再 save_chapter_core → 条目 state=executed、计划 JSON 批间落盘）。批间 emit `revision://progress {planId, current, total, chapterId}`。取消：置计划 status=paused 保留已执行章。中断续跑：run_revision 从第一个非 executed 的 approved 条目继续，已 executed 章不动 |
| rewrite 命令 | `revision.rs` 内部函数 + prompt.rs 新 `rewrite_prompt` | 决策见裁决①：新写精简命令（输入=旧正文+修改要点+上下文），复用备份/落盘/LLM 通道，不动 pipeline.rs 状态机 |
| 快照 | revision.rs 执行入口 | 首次执行计划前对全部 approved 章 backup_chapter_file(force=true)，plan.snapshotTaken=true 落盘（裁决②） |
| 前端 | 新 `RevisionView.tsx` + NavRail「改稿」入口 + 大纲工作台顶部快捷按钮 | 指令输入 → 分析（进度事件）→ 计划清单（逐章勾选默认全选、单章 notes 可编辑）→ 执行/暂停/续跑 → 进度条 + 历史计划列表（复用 v2.4 DiffPanel 看单章前后 diff：rewrite 前把原文存入备份，diff 直接读 chapter backup） |

#### 1.3 本地 lint 引擎

| 模块 | 归属 | 设计 |
|---|---|---|
| 规则引擎 | 新 Rust 文件 `lint.rs` | **纯函数**，零 LLM 零 IO（输入 = Story + 章节 meta + lint_rules.json 配置，输出 Vec\<LintFinding\>）。6 条规则（PRD 4.3 清单）各自独立 `fn rule_x(ctx) -> Vec<LintFinding>`，可独立单测；主入口 `lint_book(story, cfg)` 串联。关键词表（伤/愈/移动动作词、获得/丢失动词等）从 `novels/<书>/lint_rules.json` 读，缺省用内置默认表（serde default），文件不存在 = 全默认 + 规则全开 |
| AI 复核 | 复用 `audit.rs` 通路 | LintFinding 转 AuditIssue（issue kind 标 `local_lint`）→ 用户点单条/勾选批量「AI 复核」→ 走既有 audit 复核 prompt + llm 通路 → 结论写回 AuditIssue |
| UI | `AuditView.tsx` 新「本地筛查」页签 | invoke('lint_book') 秒级返回，表格列：人物/章/规则/证据/confidence；单条复核按钮 + 批量勾选复核；单条规则开关存 lint_rules.json |

### 2. 文件列表（新增 / 修改，相对项目根）

```
src-tauri/src/
├─ lint.rs                 # 【新增】6 条规则纯函数引擎 + 默认关键词表 + LintFinding
├─ revision.rs             # 【新增】计划分析(单次LLM) + 分批执行编排 + rewrite 通路 + 快照 + 续跑
├─ perf.rs                 # 【新增】generate_perf_book 程序化造书 + measure_perf_ops 自测计时
├─ prompt.rs               # 【修改】+ revision_analyze_prompt / rewrite_prompt / lint_ai_review 复用微调
├─ types.rs                # 【修改】+ RevisionPlan/RevisionItem/LintFinding/LintRules/PerfResult；Story 不加字段
├─ storage.rs              # 【修改】+ revisions/ CRUD（list/load/save/delete_revision）
├─ main.rs                 # 【修改】注册新命令（generate_perf_book 等在 cfg(debug_assertions) 条件注册）
src/
├─ shared/VirtualList.tsx  # 【新增】自研固定行高窗口化列表
├─ shared/perf.ts          # 【新增】measure wrapper（rAF 后置打点）+ 结果汇总/导出 JSON
├─ shared/VirtualList.test.tsx     # 【新增】vitest：窗口裁剪/滚动/buffer
├─ shared/types.ts         # 【修改】+ RevisionPlan/LintFinding/PerfResult 镜像类型
├─ api/tauri.ts            # 【修改】+ generate_perf_book/measure_perf_ops/revision_analyze/run_revision/revision CRUD/lint_book 等映射 + revision:// 回调
├─ components/SettingsView.tsx     # 【修改】开发者工具折叠区：生成测试书按钮(参数输入) + 性能指标表 + 导出
├─ components/Sidebar.tsx          # 【修改】章节树接入 VirtualList（按实测结果启用）
├─ components/SettingLibrary.tsx   # 【修改】列表接入 VirtualList（同上）
├─ components/RevisionView.tsx     # 【新增】改稿指令输入→计划→逐章确认→执行/暂停/续跑→历史
├─ components/NavRail.tsx          # 【修改】+「改稿」入口
├─ components/OutlineView.tsx      # 【修改】顶部快捷按钮 → RevisionView
├─ components/AuditView.tsx        # 【修改】+「本地筛查」页签（lint 表格 + AI 复核）
└─ components/store.ts             # 【修改】revisionView/lint 状态
data/  novels/<书>/lint_rules.json # 【可选】规则关键词配置（不存在=默认）
```

### 3. 数据结构（serde default 向前兼容）

```jsonc
// novels/<书>/revisions/<planId>.json —— 独立文件，不进 story.json
{
  "id": "rev_1735xxxx",        // Rust 生成
  "createdAt": "ISO 8601",
  "instruction": "从第 8 章开始主角改成女性",
  "status": "planned",          // planned | paused | completed
  "snapshotTaken": false,       // 首次执行前全书快照标记（裁决②）
  "items": [{
    "chapterId": "ch_xxx",      // 章节真实 id（防路径穿越；执行以 id 落盘）
    "chapterIdx": 7,            // 展示/排序用序号
    "impact": "high",           // high | medium | low
    "notes": "主角性别表述与称呼全部替换；关系线相应调整",   // 用户可编辑
    "state": "planned"          // planned | approved | executed
  }]
}
```

```rust
// lint 输出（不落盘，实时返回）
LintFinding {
  rule: String,          // "injury_motion" | "teleport" | "dead_recur" | "item_ghost" | "identity_drift" | "foreshadow_conflict"
  character: Option<String>,
  chapter_idx: usize,
  evidence: Vec<String>,   // 两处原文/状态摘要
  confidence: u8,          // 0~100，默认只报 ≥60
}
// lint_rules.json（serde default）
LintRules { enabled: HashMap<rule,bool> 默认全true, keywords: HashMap<rule, Vec<String>> 默认内置表 }
// perf
PerfResult { openMs, searchMs, searchColdMs, switchMs, chapterCount, ranAt }
```

兼容性约定：所有新结构 `#[serde(rename_all="camelCase")]` + 新字段 `#[serde(default)]`；RevisionPlan 加字段零迁移；LintRules 缺文件 = 默认表。Story/AppConfig 本次**不加任何字段**（改稿/lint/perf 全部旁路存储），旧书零影响。

```mermaid
classDiagram
    class RevisionPlan { +String id +String instruction +String status +bool snapshotTaken +Vec~RevisionItem~ items }
    class RevisionItem { +String chapterId +usize chapterIdx +String impact +String notes +String state }
    class RevisionEngine { +analyze(bookId, instruction) RevisionPlan +run(bookId, planId) +abort() -run_batch(items) -rewrite_one(chapterId, notes) -snapshot(items) }
    class Storage { +list_revisions(book) +load_revision(book,id) +save_revision(book,plan) +delete_revision(book,id) }
    class LintEngine { +lint_book(story, rules) Vec~LintFinding~ -rule_injury_motion(ctx) -rule_teleport(ctx) -rule_dead_recur(ctx) -rule_item_ghost(ctx) -rule_identity_drift(ctx) -rule_foreshadow_conflict(ctx) }
    class PerfGen { +generate_perf_book(chapters, words, density) +measure_perf_ops() PerfResult }
    class VirtualList { +items +rowHeight +renderRow +overscan }
    RevisionEngine --> Storage : 计划落盘(批间)
    RevisionEngine --> Llm : 分析1次 + rewrite 每章1次
    RevisionEngine --> Storage : backup_chapter_file 快照
    AuditView --> LintEngine : invoke lint_book
    AuditView --> Audit : AI复核复用通路
    Sidebar --> VirtualList : 章节树接入
```

### 4. 程序调用流程

**① 改稿：分析 → 批准 → 分批执行 → 中断续跑**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('revision_analyze', {bookId, instruction})
    Rust->>LLM: llm_generate(revision_analyze_prompt) 单次
    Rust->>Rust: parse_llm_json → RevisionPlan
    Rust->>Rust: storage.save_revision（id 由 Rust 生成）
    Rust-->>FE: 返回 plan（状态 planned）
    FE->>FE: 用户逐章勾选→approved、可编辑 notes
    FE->>Rust: invoke('run_revision', {bookId, planId})
    Rust->>Rust: snapshotTaken=false → 全部 approved 章 backup(force)
    loop 每批 ≤3 章（串行，approved 且未 executed）
        Rust->>LLM: llm_generate(rewrite_prompt(正文+notes+上下文))
        Rust->>Rust: parse 容错 → backup_chapter_file(force) → save_chapter_core
        Rust->>Rust: item.state=executed → save_revision（批间落盘）
        Rust-->>FE: emit revision://progress {planId, current, total}
    end
    Rust->>Rust: status=completed → save_revision
    Note over FE,Rust: 中途 cancel → status=paused；重开 App 后 run_revision 从第一个非 executed 的 approved 条目续跑
```

**② lint 扫描 → AI 复核**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('lint_book', {bookId})
    Rust->>Rust: 读 lint_rules.json（缺省默认表）
    Rust->>Rust: lint_book(story, rules) 纯函数，6 规则，confidence≥60
    Rust-->>FE: 返回 Vec<LintFinding>（零 LLM，秒级）
    FE->>FE: AuditView「本地筛查」页签展示
    FE->>Rust: invoke('audit_review_issues', {findings}) 勾选项
    Rust->>LLM: 复用 audit 通路逐项复核
    Rust-->>FE: 结论写回 AuditIssue
```

### 5. Anything UNCLEAR / 已拍板假设
- rewrite 输出以**纯文本正文**为主（parse_llm_json 失败即整段当正文），不做结构化校验——改稿是"重写全文"场景，JSON 结构化收益低。
- RevisionItem 的 chapterIdx 与 chapterId 以 chapterId 为准；LLM 分析输出按 idx 返回，落盘前由 Rust 换算并校验 id 存在性，不一致的条目丢弃并提示。
- lint 规则 6（伏笔时间线）读 foreshadows 既有 plantChapter/resolvedChapter，若存在"回收章已重写改号"的标记依赖 ChapterMeta 现有字段，实现时以实际字段为准（实现者可先落 1-5 条，规则 6 若字段缺失降级 P2）。
- measure_perf_ops 的 Rust 自测不含渲染（前端 wrapper 含渲染），面板表格两列对照展示，验收以前端含渲染口径为准。

---

## Part B：任务分解

### 6. 依赖包
**零新增依赖**。Rust 复用 reqwest/tokio/serde/tokio-util；前端 VirtualList/perf 自研纯 TS；vitest 锁 2.x；快照/备份/LLM 全复用既有设施。

### 7. 任务列表（5 个，按依赖序）

| ID | 任务 | 源文件 | 依赖 | 优先级 |
|---|---|---|---|---|
| T01 | 类型层 + 存储扩展：RevisionPlan/LintFinding/LintRules/PerfResult 类型（Rust+TS 镜像）+ revisions/ CRUD + tauri.ts 映射 | types.rs, storage.rs, shared/types.ts, api/tauri.ts | — | P0 |
| T02 | lint 引擎：6 规则纯函数 + 默认关键词表 + lint_book 命令 + Rust 单测 | lint.rs, main.rs（注册）, lint.rs 内 #[cfg(test)] | T01 | P0 |
| T03 | 改稿引擎：revision.rs（分析单次调用 + rewrite 通路 + 分批执行 + 快照 + 续跑/取消）+ prompt 组装 + 单测（批切分/续跑状态机） | revision.rs, prompt.rs, main.rs | T01 | P0 |
| T04 | perf + 虚拟滚动：perf.rs 造书/自测命令 + shared/perf.ts wrapper + VirtualList.tsx + 各自单测 | perf.rs, shared/perf.ts, shared/VirtualList.tsx, shared/VirtualList.test.tsx, main.rs（debug 门控注册） | T01 | P0 |
| T05 | UI 集成联调：RevisionView + NavRail/Outline 入口 + AuditView 本地筛查页签 + SettingsView 开发者面板 + Sidebar/SettingLibrary 接入虚拟滚动 + 端到端验收（100 章实测三指标） | RevisionView.tsx, NavRail.tsx, OutlineView.tsx, AuditView.tsx, SettingsView.tsx, Sidebar.tsx, SettingLibrary.tsx, store.ts | T02,T03,T04 | P0 |

### 8. 共享知识（跨文件约定）
- **事件命名**：沿用 `域://事件`，本版新增 `revision://progress`、`revision://done`、`revision://error`（载荷含 `{task_id, planId}` 便于 abort 关联）；lint/perf 同步命令无需事件。
- **LLM 容错**：revision 分析与 rewrite 输出统一走既有 `parse_llm_json`（剥围栏→JSON→正则提取→降级纯文本）；分析失败降级为提示用户重试，rewrite 失败该章不标 executed。
- **持锁纪律**：storage.rs WRITE_LOCK 仅在落盘瞬间持有（save_revision/save_chapter_core/backup）；LLM 调用与批间循环不持锁。CancellationToken 存 AppState，命令名 `revision_abort`。
- **防路径穿越**：planId/书 id 均由 Rust 生成（`rev_` 前缀），revisions 文件名过 is_valid_stylecard_id 同款校验；前端只传 id 不传路径。
- **serde default 零迁移**：所有新字段/新文件缺省即默认，旧书数据零改动；Story/AppConfig 本版不加字段。
- **执行前自动快照**：首次 run_revision 对全部 approved 章 backup_chapter_file(force=true)，复用既有备份机制，plan.snapshotTaken 标记。
- **环境坑（工程师必读）**：bash 用 `D:/` 正斜杠路径；cargo 工具链 `D:/AI/gook/.tooling`（`export CARGO_HOME=.../cargo RUSTUP_HOME=.../rustup PATH=.../cargo/bin:$PATH`）；tsc 用 `node node_modules/typescript/bin/tsc --noEmit`；vitest 锁 2.x 勿升级；测试命令 `cargo test` + `npx vitest run` + `npx vite build`。
- **验收口径**：100 章书（测试书生成）——打开 < 200ms、章节切换 < 200ms、全书搜索 < 200ms（首次冷读放宽 300ms）；以前端 wrapper（含 rAF 首帧）为准，Rust elapsed_ms 为对照列；结果可导出 JSON 回归。

### 9. 任务依赖图
```mermaid
graph LR
    T01[类型+存储+适配层] --> T02[lint 引擎]
    T01 --> T03[改稿引擎]
    T01 --> T04[perf+虚拟滚动]
    T02 --> T05[UI 集成联调]
    T03 --> T05
    T04 --> T05
```
