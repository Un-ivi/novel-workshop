# 小说工坊 v2.4.0 增量架构设计 + 任务分解

> 作者：高见远（Gao）· 架构师 | 日期：2026-12-20 | 基于 PRD-v2.4 与 ARCHITECTURE-v2
> 四个待确认项已按主理人拍板采用保守方案：①**单卡挂载**（Story.styleCardId 单引用）②**风格卡随书复制**，不做 App 级公共库 ③**本版不做 epub**，仅粘贴/txt ④**dailyGoal 全局**，放 config.json 不进 story.json。

## Part A：系统设计

### 1. 实现方案与模块归属

三个功能复用既有架构骨架，**零新增第三方依赖**：

| 功能 | 模块归属 | 说明 |
|---|---|---|
| 拆书分析 | 新 Rust 模块 `book_analysis.rs`（map-reduce 分批编排）+ `prompt.rs` 新增 stylecard prompt 组装函数 + `storage.rs` 风格卡文件 CRUD + `llm.rs` 复用同步调用通道 | 全书级（非章级），CancellationToken 可取消，事件复用 `域://事件` 命名风格 |
| 风格卡挂载注入 | `types.rs`（Story.styleCardId）、`storage.rs`（load/save stylecard）、`prompt.rs`（draft_stage 注入文风段）、`pipeline.rs`（钩子润色阶段注入 hooks 段） | 不动注入引擎 inject.rs |
| 行级 diff | 纯前端 `shared/diff.ts`（LCS + 段落锚点防退化）+ `DiffPanel.tsx` | 只读，零 IPC |
| 热力图 + dailyGoal | 纯前端 `StatsView.tsx` 新页签（读既有 writing.json daily）+ `config.json` 加 `dailyGoal` 字段（serde default） | Rust 仅需确认 config 读写透传新字段 |

**核心难点与对策**：
- 长文本分批：按段落边界切 ~8000 字/批（贪心：累计到阈值且遇 `\n` 切开），单批失败重试 1 次后跳过并标注，不阻塞整体；批次 >8 时 reduce 分两层。
- LLM 输出容错：复用既有 `parse_llm_json`（剥 ``` 围栏 → JSON.parse → 正则提取首个 `{...}` → 降级纯文本），批内摘句抽取失败则该维度留空。
- token 控制：注入的 stylecard 摘要（structure+prose+samples）截断至 ~800 token；hooks 段仅钩子润色阶段注入。
- 防卡顿：LCS 行数 >2000 时先按空行/段落锚点对齐再局部 LCS。

### 2. 文件列表（新增 / 修改，相对项目根）

```
src-tauri/src/
├─ book_analysis.rs        # 【新增】拆书 map-reduce 编排、分批切分、进度事件、取消、风格卡生成
├─ prompt.rs               # 【修改】+ style_batch_prompt / style_reduce_prompt / stylecard_inject_block
├─ types.rs                # 【修改】+ StyleCard 结构；Story + styleCardId: Option<String>；AppConfig + dailyGoal
├─ storage.rs              # 【修改】+ stylecard 文件 CRUD（stylecards/ 目录）、load/save_story 兼容 styleCardId、config.json 透传 dailyGoal
├─ main.rs                 # 【修改】注册新命令
├─ pipeline.rs             # 【修改】钩子润色阶段注入 stylecard hooks 段
src/
├─ api/tauri.ts            # 【修改】window.api 增 styleAnalyze/styleCard CRUD/getWritingData 等映射 + 事件回调
├─ shared/types.ts         # 【修改】+ StyleCard 类型、story.styleCardId、settings.dailyGoal
├─ shared/diff.ts          # 【新增】零依赖行级 LCS diff + 段落锚点分段
├─ shared/diff.test.ts     # 【新增】vitest 单测（对齐、折叠窗口、大文本退化）
├─ shared/heatmap.ts       # 【新增】daily → 26 周格子/周合计/连续天数（纯函数，可单测）
├─ components/StyleAnalyzeView.tsx  # 【新增】拆书入口 + 风格卡列表/挂载开关/重命名/删除/复制
├─ components/DiffPanel.tsx         # 【新增】双栏只读 diff 视图
├─ components/Editor.tsx           # 【修改】工具栏「对比初稿」按钮 + DiffPanel 挂载
├─ components/StatsView.tsx        # 【修改】新增热力图页签
├─ components/SettingsView.tsx     # 【修改】dailyGoal 输入
├─ components/NavRail.tsx          # 【修改】新入口图标（拆书=外书，与 BookAnalysisView 区分）
├─ components/store.ts             # 【修改】diffView 状态、stylecards 状态、settings.dailyGoal
```

### 3. 数据结构

```jsonc
// StyleCard —— novels/<书>/stylecards/<id>.json，serde(rename_all=camelCase)，独立文件不进 story.json
{
  "id": "sc_xxx", "name": "用户命名", "createdAt": "ISO 8601",
  "source": { "chars": 85000, "batches": 11 },
  "structure": "~200字 叙事结构/章节节奏",
  "hooks": "~150字 钩子风格",
  "characters": "~200字 人物出场与关系模式",
  "prose": "~200字 文风特征",
  "samples": ["摘句≤5条，每条≤120字"]
}
```

- `Story` 增 `styleCardId: Option<String>`（`#[serde(default)]` 向前兼容；单卡挂载；取消挂载 = 置 None）。随书复制：复制卡片生成新 id 写入目标书 stylecards/ 目录，两书互不影响。
- `AppConfig`（config.json）增 `dailyGoal: u32 = 0`（serde default，0=不启用）。全局，不按书。
- 旧数据兼容：所有新字段 `#[serde(default)]`；stylecards 目录不存在视为空列表。

```mermaid
classDiagram
    class StyleCard { +String id +String name +String createdAt +SourceInfo source +String structure +String hooks +String characters +String prose +Vec~String~samples }
    class Story { +Option~String~ styleCardId +...既有字段 }
    class AppConfig { +u32 dailyGoal +...既有字段 }
    class BookAnalysis { +run(book,text) +abort() -split_batches(text,8000) -map_batch(i,batch) -reduce(results) }
    class Storage { +list_stylecards(book) +load_stylecard(book,id) +save_stylecard(book,card) +delete_stylecard(book,id) +copy_stylecard(srcBook,id,dstBook) }
    class Diff { +diffLines(a,b) DiffRow[] -hash_line(s) -anchor_align(a,b) }
    class Heatmap { +buildGrid(daily,26w) Cell[] +weekTotals(daily) +streaks(daily) StreakInfo }
    Story "1" --> "0..1" StyleCard : styleCardId 挂载引用
    BookAnalysis --> Storage : 产出后落盘
    BookAnalysis --> Llm : 每批 aiOnce
```

### 4. 程序调用流程

**① 拆书 map-reduce：**
```mermaid
sequenceDiagram
    FE->>Rust: invoke('style_analyze', {bookId, text})
    Rust->>Rust: split_batches（段落边界, ~8000字/批）
    loop 每批 i/N（失败重试1次, 仍败跳过标注）
        Rust->>LLM: aiOnce(style_batch_prompt(batch))
        Rust->>FE: emit stylecard://progress {current,total,phase:'map'}
    end
    Rust->>Rust: 两层归并（>8批先组内归并）
    Rust->>LLM: aiOnce(style_reduce_prompt(merged))
    Rust->>Rust: parse_llm_json → StyleCard，storage.save_stylecard
    Rust->>FE: emit stylecard://done {cardId}
    Note over FE: invoke('list_stylecards') 刷新；取消走 style_analyze_abort (CancellationToken)
```
**② diff 数据流（零 IPC）**：Editor 点「对比初稿」（仅 meta.draft 存在）→ store 置 diffMode → DiffPanel 读 meta.draft 与当前正文 → shared/diff.diffLines（>2000 行走段落锚点）→ 双栏渲染 ±2 行折叠 → 退出恢复编辑态，全程无写操作。
**③ 热力图数据流（零 Rust 改动）**：StatsView 热力图页签 → invoke('get_writing_data', {bookId}) 读 writing.json.daily（既有命令/新增透传命令）→ shared/heatmap.ts 纯函数 → 5 档色阶格子 + 周柱状图 + 连续天数；dailyGoal>0 时算达成率，达标格描边。
**④ Draft 注入**：pipeline.draft_stage → load_story 取 styleCardId → storage.load_stylecard → prompt.rs 拼「文风参考」段（structure+prose+samples ≤800 token）→ 钩子润色阶段另注入 hooks 段。

### 5. Anything UNCLEAR / 已拍板假设
- 单批 LLM 输出 JSON schema：`{structure, hooks, characters, prose, samples[]}`，reduce 同构去重合并。
- 拆书输入 20 万字上限：前端提示 + 后端硬截断（防御双保险）。
- get_writing_data 若已有等价命令则复用，否则 storage.rs 加只读透传。
- 复制风格卡不复制到「全局库」；P2 的卡片摘要手动编辑 = 直接改 StyleCard 各字段后 save_stylecard。

## Part B：任务分解

### 6. 依赖包
**零新增依赖**。Rust 侧全复用（reqwest/tokio/serde/thiserror/tokio-util）；前端 diff/heatmap 均自研纯 TS；vitest 保持锁 2.x。

### 7. 任务列表（5 个，按依赖序）

| ID | 任务 | 源文件 | 依赖 | 优先级 |
|---|---|---|---|---|
| T01 | 类型层 + 存储：StyleCard/story.styleCardId/dailyGoal + stylecards CRUD + config 透传 | types.rs, storage.rs（+测试）, shared/types.ts | — | P0 |
| T02 | 拆书引擎：book_analysis.rs + prompt 组装 + 命令注册 | book_analysis.rs, prompt.rs, main.rs（+Rust 单测：分批切分/失败跳过） | T01 | P0 |
| T03 | 本地算法：diff + heatmap 及单测 | shared/diff.ts, shared/diff.test.ts, shared/heatmap.ts | — | P0/P1 |
| T04 | 适配层 + 拆书 UI：tauri.ts 映射 + StyleAnalyzeView + NavRail + store 状态 | api/tauri.ts, components/StyleAnalyzeView.tsx, NavRail.tsx, store.ts | T01,T02,T03 | P0 |
| T05 | 集成 UI：DiffPanel/Editor 入口 + 热力图页签 + SettingsView dailyGoal + prompt 注入联调 | DiffPanel.tsx, Editor.tsx, StatsView.tsx, SettingsView.tsx, pipeline.rs 注入改动（联调验证） | T03,T04 | P0/P1 |

（注：pipeline.rs 的注入代码量极小，归入 T05 联调；若提前可并入 T02。）

### 8. 共享知识
- 新字段一律 `#[serde(default)]` + camelCase rename，读旧数据零迁移。
- LLM JSON 解析统一走既有 `parse_llm_json` 容错链，禁止裸 serde 反序列化 LLM 输出。
- 事件命名 `域://事件`：本版新增 `stylecard://progress`、`stylecard://done`、`stylecard://error`，载荷含 `{task_id}` 便于 abort 关联。
- 长任务持 `write_lock` 仅在**落盘瞬间**获取（save_stylecard/save_story），分批 LLM 调用不持锁；CancellationToken 存 AppState。
- 防路径穿越：book_id/id 参数过既有 `valid_book_id` 类校验，stylecard id 由 Rust 生成（`sc_` 前缀 + 时间戳），前端只传 id 不传路径。
- 环境坑（工程师必读）：bash 用 `D:/` 正斜杠路径；cargo 工具链在 `D:/AI/gook/.tooling`；tsc 用 `node node_modules/typescript/bin/tsc`；vitest 锁 2.x 勿升级；测试命令 `cargo test` + `npx vitest run`。
- DiffPanel 只读铁律：不写 meta.draft、不动正文，退出仅恢复 UI 状态。

### 9. 任务依赖图
```mermaid
graph LR
    T01[类型+存储] --> T02[拆书引擎]
    T01 --> T04[适配层+拆书UI]
    T02 --> T04
    T03[diff+heatmap算法] --> T04
    T04 --> T05[DiffPanel/热力图/Settings/注入联调]
```
