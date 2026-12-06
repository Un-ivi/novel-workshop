# 小说工坊 架构文档 v2.8 —— 灵感模式

> 作者：高见远（软件架构师） | 日期：2026-12-05 | 依据：docs/PRD-v2.8.md
> 基线：v2.7.0 全绿交付（cargo 243/0、vitest 105/0、tsc 零错）。本文仅描述相对 v2.7 的增量。

## 一、实现方案与技术选型

不引入新依赖、不新建提示词系统。核心判断沿 PRD 决策 2：灵感模式的本质是把 constitution/cards/knowledge/outline/seed 这五样"提示词原料"填对，既有 pipeline/prompt 组装逻辑天然生效。新增一个后端模块 `inspiration.rs` + 一个前端视图，全部走既有 LLM 通路、原子写、写锁、取消令牌约定。

### 1. 数据与存储（P0-2/P0-6）

- **草稿单槽**：`data/blueprints.json` 存一个 `InspirationDraft`（顶层对象而非数组，P0 单草稿槽；P1 多草稿时升级为 `{ drafts: [...] }`，serde default 兼容）。文件不存在 = 无进行中草稿；放弃 = 删文件；成书 = 删文件。
- **自动保存双通道**：① 前端在想法/答案/蓝图编辑变更后 debounce 800ms 调 `blueprint_draft_save`；② 后端蓝图生成每完成一个分区立即主动 save 一次（取消/崩溃最多丢当前分区）。
- **蓝图原文随书**：成书时蓝图原文（生成后用户可能已编辑的最终版）写入 `novels/<bookId>/blueprint.json`，随归档 `.nwarc` 自然打包带走（archive 复制整个书目录）。不放 story.json，避免 Story 结构膨胀与零迁移负担。

### 2. LLM 命令设计（P0-3/P0-4）

三条非流式命令，全部走 `llm::call_model`（主模型，决策已拍板）+ `prompt::parse_llm_json` 容错，usage 归账 `stage="inspiration"`：

| 命令 | 输入 | 调用次数 | 失败路径 |
|---|---|---|---|
| `interview_generate(idea)` | 想法一段话 | 1 次 | 解析失败自动重试 1 次 → 仍失败降级**固定保底六问**（类型/主角/主角目标/爽点/字数/世界观要点，Rust 常量定义），`fallbackUsed=true` 前端提示"已切换为通用问题"，流程不中断 |
| `blueprint_generate(draft)` | 访谈档案 | 2 + N 次（见下） | 单区失败重试 1 次 → 仍失败该区报错、保留已完成区，用户可整体重生成或手动编辑 |
| `blueprint_create_book(blueprint)` | 用户确认的蓝图 | 0 次（纯落盘） | 任何 IO 失败 → 不建书、草稿保留、可重试 |

**蓝图生成拆调用**（降低巨型 JSON 解析失败率）：

- **调用 A · 核心设定区**：产 `{ title, genre, premise, protagonist, conflict, tone, worldBrief, constitution, cards:[{kind,title,aliases,fields:[{label,value}],notes}] }`。constitution 末尾由 Rust 追加节奏行："全书约 X 万字，共 N 章，每章目标约 2500 字，起承转合推进"。
- **调用 B · 世界观区**：产 `{ entries:[{kind,title,aliases,content}] }`，允许空数组（现世文可无世界观，决策已拍板）。kind 限定 character/faction/location/rule/misc（对齐既有 WE_* 枚举）。
- **调用 C · 卷大纲 + 章节细纲**：先 1 次产 `{ volumeTitle, volumeSummary }`；再按 **20 章/批** 分批产 `{ chapters:[{title,summary,hookType}] }`，每批携带 seed 简报 + 宪法 + 卷梗概 + 前批末 3 章标题作衔接。批数 N = ceil(chapterCount/20)。
- **章节数换算**（Rust 纯函数 `words_to_chapters`，拍板规则）：`chapterCount = clamp(ceil(words/2500), 20, 300)`；20 万字→80 章，50 万字→200 章（P0 单卷容纳）。hookType 枚举：悬念反转/危机/谜团/情绪爆点（对齐 HooksConfig 注释）。
- 单批解析失败重试 1 次，仍失败该批降级为占位条目（`{title:"第 X 章", summary:"（生成失败，点击编辑补充要点）", hookType:null}`）——保证 PRD 验收"条数≥1、每条含标题与要点"恒成立，P1-2 分区重生成可补。

**取消**：`state.inspiration_token: Mutex<Option<CancellationToken>>`（对齐 pipeline_token 模式），命令 `inspiration_abort`。蓝图生成在每次 call_model 前与每区解析后检查 token；取消后已完成分区已随 ② 通道落盘，前端复位 loading，文案"已取消，已完成部分已保留"。同一时刻只允许一个灵感 LLM 任务（interview 与 blueprint 共用该 token，互斥）。

**用量归账**：灵感阶段尚无书，usage 记入伪书 `novels/_inspiration/usage.json`（`UsageCtx::new(dir, "_inspiration", "inspiration", None)`）。`list_books` 因该目录无 story.json 天然跳过；`get_usage("_inspiration")` 可查，P0 不在 UI 展示，仅为"开一本书花了多少"留数据底座。

### 3. 蓝图 → Story 映射（P0-5，本轮核心契约）

Rust 纯函数 `blueprint_to_story(blueprint, book_id) -> Story`（可单测，无 IO）：

| 蓝图区 | Story 目标 | 填充规则 |
|---|---|---|
| `title` | `story.title` | AI 建议或用户改后的书名 |
| `constitution` | `story.constitution` | 全文直填（含 Rust 追加的节奏行） |
| `cards[]` | `story.cards`（SettingCard） | `id` Rust 生成（uuid）、`kind` character/world/plot 原样、`fields` 直填、主角卡 `always_inject: Some(true)` 其余 None、`derived_from: None` |
| `worldEntries[]` | `story.knowledge`（KnowledgeItem，即书内世界观库/知识库） | `id` uuid、`content` 直填、`aliases` 直填、`pinned: Some(false)`；**区留空则不建任何条目** |
| `volumeTitle` | `volumes[0].title` | P0 固定单卷（决策已拍板），create_book 既有"第一卷"改用蓝图卷名 |
| `chapters[]` | `outline[]` + `volumes[0].chapters[]` **双写互链** | 每个 `BlueprintChapter` 生成一个 `OutlineItem{id, title, summary, chapter_id: Some(c.id), hook_type: Some(hookType), tension_target: None}` 和一个 `ChapterMeta{id, title, word_count:0, draft:None, …}`，outline.chapter_id 与章 id 互链——pipeline 对已关联章直接重写（pipeline.rs:120 既有分支），第 1 章开箱即生成 |
| `genre/premise/protagonist/worldBrief/conflict/tone` | `story.seed: Some(StorySeed)` | seed.world 取 worldBrief（蓝图世界观摘要，非条目列表） |

其余 Story 字段（pipeline/foreshadows/memory/hooks/tension/inspiration/character_states/shared_refs/cover）走既有默认值，与手动新建的书完全一致——**成书后不存在任何"灵感书"特殊分支**。

### 4. 成书原子性（P0-6）

多文件写无法单靠 atomic_write 保证原子，采用 **暂存目录 + rename**：

1. `valid` 校验：书名非空、`chapters.len() >= 1`、每条 title/summary 非空（前端提交前后端各校验一次）。
2. 写入暂存目录 `novels/.tmp-bp-<uuid8>/`：story.json + blueprint.json + chapters/c_N.md（空文件）。
3. 任一步失败 → `remove_dir_all` 暂存目录，返回错误，**不产生任何新书痕迹**，草稿仍在。
4. 全部成功 → `fs::rename` 暂存目录为正式 uuid 目录（同卷目录 rename，原子性由 OS 保证）→ 删除 blueprints.json 草稿 → 返回 Story，前端 `openBook` 落入 Workspace。
5. `list_books` 防御：跳过 `.` 开头及含 `tmp-bp-` 的目录名（崩溃残留暂存目录永不入架，下次启动 `cleanup_tmp_files` 顺带清理——它已清理 `*.tmp-*`，补充 `.tmp-bp-*` 目录模式）。

### 5. 前端：灵感工作台三阶段向导（P0-1/P0-2/P0-3）

- 新视图 id `'inspire'`（与既有碎片箱 `'inspiration'` 命名隔离），组件 `src/components/InspireView.tsx`，App.tsx renderView 挂载。入口仅书架（不入 NavRail，用户从"从一句话开始"进来，完成后自然落入 Workspace，Esc/返回按钮回书架）。
- **状态机**（`stateDiagram` 见 §四.4）：视图本地 `step: 'idea' | 'interview' | 'blueprint'` + 异步标志 `generatingQuestions / generatingBlueprint`；后端草稿 `stage: 'thinking' | 'answered' | 'blueprinted'` 与步骤一一对应。挂载时 `blueprint_draft_get` 有草稿则按 stage 直跳对应步骤（中断恢复）。前进允许，后退自由（想法文本全程可回看可改，PRD P0-2）。
- **访谈页渲染**：问题卡纵向列表；`kind=single` 渲染单选 chips、`kind=multi` 多选 chips、`kind=text` 纯文本框；每题附文本补充框（chips 选中值与文本拼接为答案）；非必答题显示"跳过"（answer 记空串）；字数题必答（保底推荐 chips：10 万/20 万/30 万/50 万，默认选 20 万）。问题数由后端 clamp 到 5~10。
- **蓝图页**：四个可折叠分区卡（核心设定/世界观/分卷大纲/章节细纲），textarea 直改绑定 blueprint 对象字段；右上"重新生成"（P0 仅整体，点击弹确认后重跑 `blueprint_generate`，覆盖前确认）；底部"创建这本书"（校验书名非空）+ "放弃"（确认后 `blueprint_draft_discard` + 回书架）。世界观区为空时显示"本区留空，成书不建世界观条目"。文案红线：全用"设定/大纲/细纲/问题"，不出现"提示词/token/prompt"。
- **书架改动**（Home.tsx）：新建弹窗顶部两张模式卡「快速新建」（现状表单）与「从一句话开始」（视觉主推，点击进 `'inspire'`）；存在草稿时书架顶部渲染"继续灵感：《AI 建议书名或想法前 20 字》"入口条（点击进 `'inspire'` 直跳恢复步骤）。灵感模式全程不调用 `create_book`，取消不留垃圾数据（PRD P0-1）。
- **成书后查看**：Sidebar 标题区加"蓝图"小按钮，打开只读弹窗 `BlueprintViewer.tsx`（`blueprint_read(bookId)` 渲染四区纯文本，无编辑能力——成书后一切修改走既有编辑视图，决策 3）。

### 6. 命令清单（main.rs 注册）

| 命令 | 签名 | 返回 | 同步性 |
|---|---|---|---|
| `blueprint_draft_get` | `()` | `Option<InspirationDraft>` | 同步 |
| `blueprint_draft_save` | `(draft: InspirationDraft)` | `()` | 同步 |
| `blueprint_draft_discard` | `()` | `()` | 同步 |
| `interview_generate` | `(idea: String)` | `InterviewResult { questions, fallbackUsed }` | async 可取消 |
| `blueprint_generate` | `(draft: InspirationDraft)` | `InspirationDraft`（含 blueprint） | async 可取消，emit 进度 |
| `inspiration_abort` | `()` | `()` | 同步 |
| `blueprint_create_book` | `(blueprint: Blueprint)` | `Story` | 同步（暂存+rename） |
| `blueprint_read` | `(bookId: String)` | `Option<Blueprint>` | 同步 |

## 二、文件列表（相对 novel-workshop-tauri/）

| 操作 | 路径 | 内容 |
|---|---|---|
| 新增 | `src-tauri/src/inspiration.rs` | 全部灵感后端：数据结构借用 types.rs、保底六问常量、`words_to_chapters`、`blueprint_to_story`、三组 prompt 组装、7 个 Tauri 命令、暂存目录成书逻辑、单测 |
| 修改 | `src-tauri/src/types.rs` | 新增 `InspirationDraft`、`InterviewQuestion`、`InterviewResult`、`Blueprint`、`BlueprintCard`、`BlueprintWorldEntry`、`BlueprintChapter`（serde camelCase + default） |
| 修改 | `src-tauri/src/state.rs` | `AppState` 增 `inspiration_token: Mutex<Option<CancellationToken>>` |
| 修改 | `src-tauri/src/storage.rs` | `blueprint_path(data_dir, book_id)` 路径工具；`list_books` 跳过 `.`/`tmp-bp-` 目录；`cleanup_tmp_files` 补 `.tmp-bp-*` 目录清理 |
| 修改 | `src-tauri/src/main.rs` | invoke_handler 注册 8 个新命令 |
| 新增 | `src/components/InspireView.tsx` | 灵感工作台三阶段向导（想法/访谈/蓝图） |
| 新增 | `src/components/BlueprintViewer.tsx` | 成书后蓝图原文只读弹窗 |
| 修改 | `src/App.tsx` | renderView 增 `'inspire'` 分支 |
| 修改 | `src/store.ts` | `View` 增 `'inspire'`；增 `inspireDraft` 状态与 `loadInspireDraft / openInspire / discardInspire / createBookFromBlueprint` actions |
| 修改 | `src/components/Home.tsx` | 新建弹窗双模式卡 + 草稿"继续灵感"入口条 |
| 修改 | `src/components/Sidebar.tsx` | 标题区"蓝图"按钮（打开 BlueprintViewer） |
| 修改 | `src/api/tauri.ts` | 8 个新命令封装 + `inspiration://progress` 事件监听封装 |
| 修改 | `src/shared/types.ts` | 前端类型：`InspirationDraft`、`InterviewQuestion`、`InterviewResult`、`Blueprint`、`BlueprintCard`、`BlueprintWorldEntry`、`BlueprintChapter`、`InspirationProgressEvent` |

不新增 Cargo/npm 依赖。

## 三、数据结构与接口（类图）

```mermaid
classDiagram
    class InspirationDraft {
        +String id
        +String stage  // thinking | answered | blueprinted
        +String idea
        +Vec~InterviewQuestion~ questions
        +Vec~String~ answers
        +bool fallbackUsed
        +Option~Blueprint~ blueprint
        +String createdAt
        +String updatedAt
    }
    class InterviewQuestion {
        +String id
        +String text
        +String kind  // single | multi | text
        +Vec~String~ options
        +bool required
        +String dimension  // genre|protagonist|goal|hook|world|length
    }
    class InterviewResult {
        +Vec~InterviewQuestion~ questions
        +bool fallbackUsed
    }
    class Blueprint {
        +String title
        +String genre
        +String premise
        +String protagonist
        +String conflict
        +String tone
        +String worldBrief
        +u32 wordTarget
        +u32 chapterCount
        +String constitution
        +Vec~BlueprintCard~ cards
        +Vec~BlueprintWorldEntry~ worldEntries
        +String volumeTitle
        +String volumeSummary
        +Vec~BlueprintChapter~ chapters
    }
    class BlueprintCard {
        +String kind  // character|world|plot
        +String title
        +Vec~String~ aliases
        +Vec~CardField~ fields
        +Option~String~ notes
    }
    class BlueprintWorldEntry {
        +String kind  // character|faction|location|rule|misc
        +String title
        +Vec~String~ aliases
        +String content
    }
    class BlueprintChapter {
        +String title
        +String summary
        +Option~String~ hookType
    }
    class Story {
        +String title
        +String constitution
        +Vec~SettingCard~ cards
        +Option~StorySeed~ seed
        +Vec~KnowledgeItem~ knowledge
        +Vec~Volume~ volumes
        +Vec~OutlineItem~ outline
    }
    class SettingCard {
        +String kind
        +String title
        +Vec~CardField~ fields
        +Option~bool~ alwaysInject
    }
    class KnowledgeItem {
        +String title
        +Vec~String~ aliases
        +String content
    }
    class OutlineItem {
        +String title
        +String summary
        +Option~String~ chapterId
        +Option~String~ hookType
    }
    InspirationDraft *-- InterviewQuestion
    InspirationDraft o-- Blueprint
    InterviewResult .. InterviewQuestion : interview_generate 返回
    Blueprint *-- BlueprintCard
    Blueprint *-- BlueprintWorldEntry
    Blueprint *-- BlueprintChapter
    Blueprint ..> Story : blueprint_to_story 映射
    Story *-- SettingCard
    Story *-- KnowledgeItem
    Story *-- OutlineItem
```

**既有结构零改动**：Story / StorySeed / OutlineItem / Volume / SettingCard / KnowledgeItem / CardField 均不动；新增结构全部 serde `camelCase + default`，`blueprints.json` 旧/缺字段零迁移。

## 四、程序调用流程（时序图）

### 1. AI 访谈（含重试与降级）

```mermaid
sequenceDiagram
    participant UI as InspireView(访谈页)
    participant S as store.ts
    participant R as inspiration.rs
    participant L as llm::call_model
    participant FS as blueprints.json

    UI->>R: interview_generate(idea)
    R->>L: call_model(访谈问题 prompt, 主模型, stage=inspiration→_inspiration)
    L-->>R: 文本输出
    alt parse_llm_json 成功 且 questions 1..10 条
        R->>R: clamp 到 5~10 题（不足补保底维度题）
    else 解析失败
        R->>L: 重试 1 次
        alt 仍失败
            R->>R: 降级固定保底六问（fallbackUsed=true）
        end
    end
    R-->>UI: InterviewResult{questions, fallbackUsed}
    UI->>S: 保存 draft(stage=thinking) → S->>FS: blueprint_draft_save（debounce）
    Note over UI: fallbackUsed=true 时显示"已切换为通用问题"
    UI->>FS: 逐题作答期间 draft_save（answers 实时留存）
```

### 2. 蓝图生成（分区分批 + 取消保留已完成区）

```mermaid
sequenceDiagram
    participant UI as InspireView(蓝图页)
    participant R as inspiration.rs
    participant L as llm::call_model
    participant FS as blueprints.json

    UI->>R: blueprint_generate(draft)
    R->>R: 取 inspiration_token；words_to_chapters(wordTarget)=N
    R->>L: 调用A：核心设定（constitution+cards+seed+书名）
    R->>R: parse_llm_json（失败重试1次）→ 追加节奏行到 constitution
    R->>FS: draft_save（区1 已落盘）
    R-->>UI: emit inspiration://progress(1)
    R->>L: 调用B：世界观条目（允许空数组）
    R->>FS: draft_save（区2）
    R-->>UI: emit inspiration://progress(2)
    R->>L: 调用C0：卷名+卷梗概
    loop 每批 20 章（N 批）
        R->>L: 调用C：章细纲批（带前批末3章标题衔接）
        alt 批解析失败重试1次仍失败
            R->>R: 该批降级占位条目（title+待补要点）
        end
        R->>FS: draft_save（区3 累计）
        R-->>UI: emit inspiration://progress(批次 k/N)
    end
    alt 任意 call 前或解析后 token 已取消
        R-->>UI: Err("已取消，已完成部分已保留")（已完成区已在 FS）
    else 全部完成
        R-->>UI: Ok(draft{stage=blueprinted, blueprint})
    end
    Note over UI: 四区 textarea 直改 → debounce draft_save；"重新生成"弹确认后重跑
```

### 3. 确认成书（暂存目录原子落盘，失败不建残书）

```mermaid
sequenceDiagram
    participant UI as InspireView
    participant S as store.ts
    participant R as inspiration.rs
    participant FS as data/novels/

    UI->>UI: 前端校验（书名非空、章细纲≥1、每条 title/summary 非空）
    UI->>R: blueprint_create_book(blueprint)
    R->>R: 后端再校验（同上）→ 校验失败返回错误，草稿保留
    R->>R: blueprint_to_story(blueprint, uuid) 内存构建
    R->>FS: mkdir novels/.tmp-bp-<id>/
    R->>FS: 写 story.json + blueprint.json + chapters/c_N.md（各 atomic_write）
    alt 任一步失败
        R->>FS: remove_dir_all(暂存目录)
        R-->>UI: Err("创建书籍失败，请重试")（无新书痕迹，草稿原样）
    else 全部成功
        R->>FS: rename(.tmp-bp-<id> → <uuid>)
        R->>FS: 删除 blueprints.json 草稿
        R-->>UI: Ok(Story)
    end
    UI->>S: openBook(id) → view='write'，第 1 章直接跑既有流水线
    Note over FS: 崩溃残留的 .tmp-bp-* 由 list_books 跳过 + cleanup_tmp_files 清理
```

### 4. 灵感工作台 UI 状态机

```mermaid
stateDiagram-v2
    [*] --> idea : 书架「从一句话开始」/ 继续灵感
    idea --> idea : 编辑想法（debounce 存草稿 stage=thinking）
    idea --> interview : 开始访谈（interview_generate 成功/降级）
    idea --> interview : 草稿恢复（draft.questions 非空）
    interview --> interview : 作答/跳过（answers 实时存）
    interview --> blueprint : 生成蓝图（blueprint_generate 成功 stage=blueprinted）
    interview --> idea : 返回改想法
    blueprint --> blueprint : 四区编辑 / 整体重生成 / 取消保留已完成区
    blueprint --> idea : 放弃（确认→discard→回书架）
    blueprint --> [*] : 创建这本书（成书→Workspace，草稿删除）
    idea --> [*] : 书架关闭弹窗（无草稿则无任何残留）
```

## 五、任务列表（实现顺序，含依赖）

| # | 任务 | 文件 | 依赖 |
|---|---|---|---|
| T1 | **类型层**：types.rs 新增 7 个结构（serde camelCase+default）+ serde roundtrip/旧缺字段兼容测试；state.rs 增 `inspiration_token` | types.rs, state.rs | — |
| T2 | **纯函数与映射**：保底六问常量、`words_to_chapters`（clamp 20..300）、`blueprint_to_story`（seed/constitution/cards/knowledge/outline+ChapterMeta 互链）、`blueprint_path`；单测覆盖映射一一对应、世界观留空不建条目、chapter_id 双向链接 | inspiration.rs, storage.rs | T1 |
| T3 | **草稿槽命令**：`blueprint_draft_get/save/discard`（WRITE_LOCK + atomic_write，单槽覆盖）；单测（存取删 roundtrip、损坏文件回落 None） | inspiration.rs, main.rs | T1 |
| T4 | **访谈命令**：`interview_generate`（call_model + parse_llm_json + 重试 1 次 + clamp 5..10 + 保底六问降级 + usage 归账 `_inspiration`）；`inspiration_abort`；单测（clamp、降级集、JSON 容错路径） | inspiration.rs, main.rs | T2, T3 |
| T5 | **蓝图生成命令**：`blueprint_generate`（区 A/B + 卷概要 + 20 章/批分批、每区/每批后 draft_save + progress 事件、取消检查点、失败批占位降级）；单测（words_to_chapters 边界、占位降级结构、prompt 组装含衔接上下文） | inspiration.rs, main.rs | T4 |
| T6 | **成书原子命令**：`blueprint_create_book`（双端校验、暂存目录+rename、失败清理、删草稿）；`blueprint_read`；storage.rs `list_books` 跳过 `.tmp-bp-*`/`.`、`cleanup_tmp_files` 补目录模式；单测（成功结构齐全、中途失败无残书、list_books 防御） | inspiration.rs, storage.rs, main.rs | T2, T3 |
| T7 | **前端 API + 状态**：tauri.ts 8 命令封装 + progress 事件；shared/types.ts 类型；store.ts `View` 增 `'inspire'`、inspireDraft 状态与 4 个 actions | api/tauri.ts, shared/types.ts, store.ts | T3–T6 |
| T8 | **灵感工作台视图**：InspireView.tsx 三阶段向导（状态机、chips/跳过/必答、四区编辑折叠卡、整体重生成确认、放弃确认、降级与取消文案、草稿恢复直跳） | components/InspireView.tsx | T7 |
| T9 | **书架入口**：Home.tsx 双模式新建弹窗 + "继续灵感"入口条；App.tsx 挂载 'inspire' | Home.tsx, App.tsx | T7 |
| T10 | **成书后查看**：Sidebar 蓝图按钮 + BlueprintViewer 只读弹窗 | Sidebar.tsx, components/BlueprintViewer.tsx | T7 |
| T11 | **回归收尾**：cargo test / vitest / tsc 全绿；PRD P0-1~P0-6 验收点逐条核对（含零提示词闭环：成书后对第 1 章跑流水线） | — | T2–T10 |

## 六、依赖包列表

**无新增**。沿用：Rust——tauri 2.x、tokio、tokio-util（CancellationToken）、reqwest、serde/serde_json、uuid、chrono；前端——react 18、zustand、tailwind、vitest。Cargo.toml / package.json 零改动。

## 七、共享知识（跨文件约定）

1. **命名红线**：新模块统一 `blueprint`/`inspire` 语义——后端文件 inspiration.rs、命令 `blueprint_*`/`interview_*`、事件 `inspiration://progress`、前端 view `'inspire'`、组件 InspireView.tsx；与既有灵感碎片箱（InspirationFragment / view `'inspiration'` / InspirationBox.tsx）**零交集、不共用任何 store 字段与事件名**。
2. **serde 兼容铁律**：新增结构全部 `#[serde(rename_all = "camelCase", default)]`；`blueprints.json` 顶层是单对象（Option），缺文件/损坏文件一律回落 None，不阻塞启动。
3. **WRITE_LOCK 语义**：blueprints.json 读-改-写、成书暂存序列在 `write_lock()` 内；`blueprint_create_book` 的目录 rename 也在锁内（防止与并发 create_book 竞争）。所有落盘走 `atomic_write`。
4. **LLM 通路**：访谈/蓝图一律 `llm::call_model` 非流式 + `prompt::parse_llm_json`，不自建解析；失败路径顺序恒为「解析 → 重试 1 次 → 降级（访谈=保底六问 / 蓝图=区级报错或占位条目）」。取消错误统一字符串 `"STOPPED"`（前端翻译为"已取消，已完成部分已保留"）。
5. **usage 约定**：灵感阶段 stage=`"inspiration"`、bookId=`"_inspiration"` 伪书槽（list_books 天然跳过）；成书后章节生成沿用既有按书记账，P0 不回填。
6. **事件规范**：仅新增 `inspiration://progress {stage, message, region, total}`；访谈为阻塞式返回不 emit；沿用「域://事件」命名。
7. **命令注册**：8 个新命令在 main.rs invoke_handler 登记（release 与 debug 两份清单都要加）；前端唯一入口 `src/api/tauri.ts`，组件不得直接 invoke。
8. **文案红线**：InspireView / BlueprintViewer 内不出现"提示词/token/prompt/LLM"，统一"设定/大纲/细纲/问题/生成"；错误文案中文短句，区分"生成失败可重试"与"已降级为手动填写"，不暴露原始报错栈。
9. **成书后无特殊分支**：灵感书与手动书在 Story 层完全同构（蓝图原文只是书目录里多一个 blueprint.json）；蓝图查看为只读，所有后续修改走既有视图。
10. **测试位置**：Rust 单测在 inspiration.rs/storage.rs 模块内 `#[cfg(test)]`；前端 vitest 在 `src/shared/*.test.ts`；新增 serde 结构必须补 roundtrip + 旧缺字段兼容测试。

## 八、待明确事项

1. **灵感用量伪书槽 `_inspiration`**：P0 将访谈/蓝图 token 记入 `novels/_inspiration/usage.json`（不展示）。若主理人希望 P0 干脆不记账，删掉 UsageCtx 传参即可，不影响其他设计。**默认按记账实现**。
2. **章细纲分批粒度 20 章/批 + 失败批占位降级**：占位条目满足 PRD 格式验收但内容为空，需用户手填或等 P1-2 分区重生成。若希望"失败即整体报错重来"，改动集中在 `blueprint_generate` 一处。**默认按占位降级实现**（更符合"取消保留已完成区"的精神）。
3. **章节数上限 300**：单卷 300 章（75 万字）为 P0 上限，超出提示"预期过大，建议拆多卷（P1）"。上限值是常量，可调。
4. **蓝图查看入口位置**：Sidebar 标题区"蓝图"按钮 + 只读弹窗（PRD 建议挂 Sidebar，采建议）。若主理人希望挂在书籍信息区，仅 T10 移动入口，BlueprintViewer 组件不变。
5. **书名生成失败兜底**：调用 A 若未产出可用 title（空串），后端回落 `titles = "未命名灵感书"` 并在前端蓝图页书名字段高亮提示用户命名——不阻塞成书。
6. **多卷数据结构预留**：Blueprint 已按单卷字段设计（volumeTitle/volumeSummary/chapters）；P1-5 多卷时改为 `volumes: Vec<BlueprintVolume>`，届时 blueprint_to_story 同步扩卷循环，InspirationDraft serde default 保证旧草稿零迁移。
