# 小说工坊 v2.9 架构设计文档

> 作者：高见远（软件架构师） | 日期：2026-12-05 | 对应 PRD：docs/PRD-v2.9.md | 基线：v2.8.0 全绿（cargo 266/0、vitest 105/0、tsc 零错）
> 主题：精进轮——蓝图分区重生成（P0-1）、访谈资产选用（P0-2）、追问式访谈（P0-3）、多草稿管理（P1-1，本轮顺带做，见 §9 成本评估）

## 一、实现方案与技术选型

### 1.1 总体策略

**零新依赖、零破坏性重构**。全部增量在既有架构槽位内完成：

| 需求 | 方案 | 技术要点 |
|---|---|---|
| P0-1 分区重生成 | **重构提取**：把 `blueprint_inner` 内四段生成逻辑提取为 `gen_core / gen_world / gen_volume / gen_chapter_batches` 四个共用函数；整体生成与单区重生成共用同一批函数，prompt 单一来源 | 新命令 `blueprint_regen_section(draft, region)`；沿用互斥令牌 + 进度事件 + 每区落盘 + 失败批占位降级 |
| P0-2 资产选用 | `InspirationDraft` 增 `styleCardRef`/`sharedWorldIds` 字段（serde camelCase+default 零迁移）；新命令 `style_list_all()` 跨书列举；`blueprint_create_book` 增可选参数，成书时**深拷贝**风格卡进新书 + 写 `story.shared_refs` | prompt 附加资产摘要（`asset_brief`）；缺失资产静默跳过；pipeline.rs:214 既有注入逻辑零改动 |
| P0-3 追问访谈 | 新命令 `interview_followup(draft)`，纯函数 `clamp_followup` 做 2~4 题 clamp + 去重 + dimension≠length 强制 | 追加-only：只往 `questions/answers` 尾部追加；`followupRounds` 计数后端强制 ≤2；三层降级不中断 |
| P1-1 多草稿 | `blueprints.json` 升级为 `DraftStore { drafts: Vec<InspirationDraft> }`（上限 10）；load 层旧单对象自动包装 | 新命令 `blueprint_draft_list/delete`；书架草稿列表弹窗 |

### 1.2 关键决策（回答 PRD §八待确认）

1. **追问轮次上限 2 轮、每轮 2~4 问**：采纳。不做"改答前题"建议（保持追加-only，实现简单且降级天然成立）。
2. **风格卡跨书列举 + 成书拷贝**：采纳拷贝方案。理由：全局风格卡库是 storage 结构性改动，本轮成本不成比例；拷贝使成书后随书归档自洽，与 pipeline 既有 `style_card_id` 注入完全兼容。
3. **卷与细纲解耦**：采纳。重卷只重出卷名+卷梗概；前端在卷区显示提示条 + "一键重跑细纲"。
4. **资产缺失静默降级**：采纳。成书前校验资产存在性，缺失则跳过该资产继续成书。
5. **多卷规划不做**：确认拍板。`words_to_chapters` clamp 不动；>75 万字提示在前端做（访谈字数题答案或蓝图 wordTarget > 750000 时一次性提示）。
6. **多草稿上限 10、书架弹窗**：采纳。
7. **P1-1 本轮顺带做**：结论=**做**（评估见 §9）。

### 1.3 技术选型说明

- **不新增任何 crate/npm 依赖**：uuid、serde、tokio_util、chrono、zustand 均已就位。
- **共用函数签名**：引入轻量上下文结构 `BpCtx<'a>`（config/usage/token/app/data_dir 打包传递），避免四函数各自 5+ 参数。
- **追问降级返回结构**：`FollowupResult { questions, degraded }` 而非 Err——"未配置 AI/调用失败/解析失败"是业务降级不是命令错误，前端只需展示提示条，不进 catch 分支。仅"轮次达上限/字数题未答"返回 Err（校验语义）。
- **blueprint_create_book 参数扩展用 Option**：`styleCardRef: Option<StyleCardRef>`、`sharedWorldIds: Option<Vec<String>>`，旧调用方（若有）不传即等价 v2.8 行为，前端 invoke 一处改动。
- **资产摘要注入点**：`asset_brief(data_dir, draft) -> String` 在每次生成任务开始时解析一次（缺失即跳过），作为一段附加上下文拼入 core/world/volume/chapter 四个 prompt 的 user 消息，保持 prompt 函数纯函数性质（便于测试红线断言）。

## 二、文件列表及相对路径

### 新增

无新文件。全部增量落在既有文件内（保持 v2.8 的"灵感逻辑集中在 inspiration.rs"的组织方式）。

### 修改

| 文件 | 改动 |
|---|---|
| `src-tauri/src/types.rs` | ① `InspirationDraft` 增 `followup_rounds: u32`、`style_card_ref: Option<StyleCardRef>`、`shared_world_ids: Vec<String>`；② 新增 `StyleCardRef`、`FollowupResult`、`StyleCardListItem`、`DraftStore`（P1）；③ serde roundtrip + 旧文件兼容测试 |
| `src-tauri/src/inspiration.rs` | ① 提取 `BpCtx` + `gen_core/gen_world/gen_volume/gen_chapter_batches`；② `blueprint_inner` 改为顺序调用四函数（行为等价）；③ 新命令 `blueprint_regen_section`、`interview_followup`、`style_list_all`、`blueprint_draft_list/delete`（P1）；④ 纯函数 `clamp_followup`、`asset_brief`、`normalize_draft_store`（P1）+ 单测；⑤ `blueprint_create_book` 增参数与资产挂接/深拷贝/降级 |
| `src-tauri/src/main.rs` | invoke_handler 两处（生产 + 测试）注册 5 个新命令 |
| `src/shared/types.ts` | 前端类型同步：`InspirationDraft` 新字段、`StyleCardRef`、`FollowupResult`、`StyleCardListItem`、`BlueprintRegion`、`DraftStore`（P1） |
| `src/api/tauri.ts` | 新增 `blueprintRegenSection`、`interviewFollowup`、`styleListAll`、`blueprintDraftList/Delete`（P1）；`blueprintCreateBook` 增两个可选参数 |
| `src/store.ts` | ① `inspireDraft` → `inspireDrafts: InspirationDraft[]` + `openInspire(id?)`（P1）；② `createBookFromBlueprint(bp, draft)` 透传资产参数；③ 新增 `regenSection`、`followUp`、`loadStyleAssets` action |
| `src/components/InspireView.tsx` | ① 蓝图页四区独立"重新生成"小按钮 + 覆盖确认 + 底部"全部重新生成"次按钮 + 卷区提示条；② 访谈页资产选区（风格卡单选 + 共享世界观多选）；③ 追问按钮 + 轮次提示 + 降级提示条；④ >75 万字一次性提示 |
| `src/components/Home.tsx` | （P1）"继续灵感"入口条改为草稿列表弹窗（名称/更新时间/删除/继续），≥1 草稿显示 |

### 明确不动

`pipeline.rs`（风格卡注入）、`worlds.rs`（world_list/挂载语义）、`storage.rs`（风格卡 CRUD 原样复用，仅新增跨书遍历的辅助读）、`llm.rs`、`words_to_chapters`、`blueprint_to_story`（仅在调用方补 shared_refs 赋值，函数本体不动）。

## 三、数据结构和接口（类图）

```mermaid
classDiagram
    class InspirationDraft {
        +String id
        +String stage
        +String idea
        +Vec~InterviewQuestion~ questions
        +Vec~String~ answers
        +bool fallback_used
        +Blueprint blueprint
        +u32 followup_rounds 「新增 default=0」
        +Option~StyleCardRef~ style_card_ref 「新增」
        +Vec~String~ shared_world_ids 「新增 default=[]」
        +String created_at
        +String updated_at
    }
    class StyleCardRef {
        +String book_id
        +String card_id
    }
    class InterviewQuestion {
        +String id
        +String text
        +String kind
        +Vec~String~ options
        +bool required
        +String dimension
    }
    class Blueprint {
        +String title genre premise protagonist conflict tone
        +String world_brief constitution
        +u32 word_target chapter_count
        +Vec~BlueprintCard~ cards
        +Vec~BlueprintWorldEntry~ world_entries
        +String volume_title volume_summary
        +Vec~BlueprintChapter~ chapters
    }
    class FollowupResult {
        +Vec~InterviewQuestion~ questions
        +bool degraded 「true=降级，questions 为空」
    }
    class StyleCardListItem {
        +String book_id
        +String book_title
        +StyleCard card
    }
    class DraftStore {
        +Vec~InspirationDraft~ drafts 「上限 10」
    }
    class Story {
        +Option~String~ style_card_id 「成书时指向拷贝卡」
        +Vec~WorldRef~ shared_refs 「成书时按 sharedWorldIds 写入」
    }
    class WorldRef {
        +String world_id
        +Vec~String~ excluded
        +Option~String~ synced_at
    }
    InspirationDraft *-- InterviewQuestion
    InspirationDraft o-- Blueprint
    InspirationDraft o-- StyleCardRef
    DraftStore *-- InspirationDraft
    StyleCardListItem o-- StyleCard
    Story o-- WorldRef
```

### 新增/扩展命令接口

| 命令 | 签名 | 返回 | 语义 |
|---|---|---|---|
| `blueprint_regen_section` | `(app, state, draft: InspirationDraft, region: String)` | `Result<InspirationDraft, String>` | region ∈ core\|world\|volume\|chapters；仅覆盖目标区，其余区（含手改）逐字保留；返回更新后的草稿 |
| `interview_followup` | `(state, draft: InspirationDraft)` | `Result<FollowupResult, String>` | 降级返回 `{questions: [], degraded: true}`；轮次达上限/length 未答返回 Err |
| `style_list_all` | `(state)` | `Result<Vec<StyleCardListItem>, String>` | 跨书列举风格卡，按书 updated_at 降序、书内按卡自然序 |
| `blueprint_create_book` | `(state, blueprint, styleCardRef: Option<StyleCardRef>, sharedWorldIds: Option<Vec<String>>)` | `Result<Story, String>` | 扩展参数可选；资产缺失静默跳过 |
| `blueprint_draft_list` (P1) | `(state)` | `Result<Vec<InspirationDraft>, String>` | 读 DraftStore，旧单对象自动包装 |
| `blueprint_draft_delete` (P1) | `(state, draft_id: String)` | `Result<(), String>` | 仅删对应项；文件只剩 0 项时删除文件（回到 v2.8 无草稿态） |

既有 `blueprint_draft_save` 语义升级（P1）：按 `draft.id` upsert（无 id 新增），达上限 10 返回 Err("草稿已达上限 10 个，请先清理不需要的草稿")；`blueprint_draft_get` 保留返回 `drafts[0]`（兼容期）。`blueprint_draft_discard` 保留（清空全部）。

## 四、程序调用流程（时序图）

### 4.1 分区重生成（P0-1）

```mermaid
sequenceDiagram
    participant U as 用户
    participant IV as InspireView
    participant API as api/tauri.ts
    participant RS as inspiration.rs
    participant LLM as llm.rs

    U->>IV: 点击某区"重新生成"
    IV->>IV: 弹覆盖确认（该区将被覆盖）
    U->>IV: 确认
    IV->>API: blueprintRegenSection(draft, region)
    API->>RS: blueprint_regen_section(draft, region)
    RS->>RS: take_inspiration_token（互斥，占用则 Err）
    RS->>RS: 校验 region / draft.blueprint 存在
    RS->>RS: asset_brief 解析资产摘要（缺失跳过）
    Note over RS: bp = draft.blueprint.clone()
    alt region = core
        RS->>LLM: gen_core → call_and_parse(core_prompt+资产摘要)
        RS->>RS: parse_core + 节奏行幂等追加（仅改 core 字段）
    else region = world
        RS->>LLM: gen_world → call_and_parse
    else region = volume
        RS->>LLM: gen_volume（仅改 volumeTitle/volumeSummary，不动细纲）
    else region = chapters
        loop 每批 20 章
            RS->>LLM: gen_chapter_batches → call_and_parse
            RS->>RS: 失败批 → 占位降级；取消 → 已完成批保留
        end
    end
    RS->>RS: save_draft_to（每区完成即落盘）
    RS-->>API: Ok(更新后的 draft)
    API-->>IV: 返回 draft
    IV->>IV: setDraft(result)；region=volume 时显示"细纲基于旧卷梗概"提示条
    IV->>U: 其余三区逐字不变
```

**整体生成路径**：`blueprint_generate` → `blueprint_inner` 顺序调用同一批 `gen_*` 函数，每区完成 `save_draft_to` + `emit_progress`（region/total 语义不变）。分区重生成时进度事件 total=1（chapters 区 total=批数），前端仅展示 message 文案，无需区分。

**取消语义**：取消令牌沿用 `state.inspiration_token`；`gen_chapter_batches` 内每批前检查 cancelled，已完成批已随进度落盘，返回 `Err("STOPPED")`，前端文案"已取消，已完成部分已保留"。

**失败批占位**：`gen_chapter_batches` 内沿用"解析失败/不足 → 占位补齐到 expected 条数"，重生成细纲后条数恒等于 `bp.chapter_count`（若手改过章数则等于当前 bp.chapters 目标数，按 `bp.chapter_count` 重置为准——细纲重生成按蓝图当前 chapterCount 重跑全部分批）。

### 4.2 追问式访谈（P0-3）

```mermaid
sequenceDiagram
    participant U as 用户
    participant IV as InspireView
    participant RS as inspiration.rs
    participant LLM as llm.rs

    U->>IV: 点击"AI 追问一轮"
    IV->>IV: 前置校验：轮次<2？length 已答？
    Note over IV: length 未答 → 提示"先回答字数预期"，不发请求
    IV->>RS: interview_followup(draft)
    RS->>RS: take_inspiration_token（互斥）
    RS->>RS: followup_rounds >= 2 → Err(轮次达上限)
    alt 未配置 AI
        RS-->>IV: Ok({questions:[], degraded:true})
    else 调用失败 / JSON 解析失败（重试 1 次仍失败 / 有效题 <2）
        RS-->>IV: Ok({questions:[], degraded:true})
    else 成功
        RS->>RS: clamp_followup（2~4 题、去重、dimension≠length、kind 规范化）
        RS-->>IV: Ok({questions:[2~4题], degraded:false})
    end
    IV->>IV: degraded → 提示条"追问失败，可直接用当前问题生成蓝图"（列表原样保留）
    IV->>IV: 成功 → questions/answers 尾部追加空答案，followupRounds+1，防抖落盘
    IV->>U: 追问题卡复用 QuestionCard（chips/跳过/补充框）
```

**追问 prompt**：输入 = 想法 + `qa_text(draft)`（全部问答转录，含已答追问题）；system 要求输出 `{"questions":[...]}` 且 dimension 不得为 length、每题针对回答中的含糊之处。max_tokens=1200，走 `call_and_parse`（内置重试 1 次）。

**合并/去重**（`clamp_followup` 纯函数）：① 过滤 `dimension=="length"` 与空 text 题；② 按题目文本 trim 后与既有 questions 及本批内去重；③ 数量 clamp 到 ≤4；④ 有效题 <2 视为解析失败（触发降级）；⑤ kind 非法归一为 text；⑥ id 全部由 Rust 重新生成（uuid）。

**轮次计数**：`draft.followupRounds` 由前端在成功合并后 +1 并落盘；后端每次以传入 draft 的计数为准强制拒绝第 3 轮。中断恢复：字段随草稿 serde 持久化，恢复后按钮状态由 `followupRounds >= 2` 推导，无需额外迁移。

### 4.3 资产选用与成书（P0-2）

```mermaid
sequenceDiagram
    participant IV as InspireView(访谈页)
    participant ST as store.ts
    participant RS as inspiration.rs
    participant SO as storage.rs
    participant WO as worlds.rs

    IV->>ST: styleListAll() / 既有 worldList()
    ST->>RS: style_list_all
    RS->>SO: 遍历 novels/<bookId>/（跳过隐藏/_inspiration/tmp 目录）
    RS->>SO: 读 story.json title + list_stylecards_core(book)
    RS-->>ST: [{bookId, bookTitle, card}]（按书 updated_at 降序）
    Note over IV: 单选风格卡（含"不使用"）+ 多选共享库（含全不选）
    IV->>ST: 保存 draft.styleCardRef / draft.sharedWorldIds

    Note over IV: 生成蓝图时（整体或分区）
    RS->>RS: asset_brief：风格卡 structure/prose 截断 400 字；共享库条目标题清单
    RS->>RS: 拼入四个 prompt 的 user 消息（注明已挂接，避免重复设定）

    Note over IV: 成书
    IV->>ST: createBookFromBlueprint(bp, draft)
    ST->>RS: blueprint_create_book(bp, styleCardRef, sharedWorldIds)
    RS->>SO: load_stylecard_core(srcBook, cardId)
    alt 风格卡存在
        RS->>RS: 深拷贝卡（新 id）写入 tmp_dir/stylecards/<新id>.json；story.style_card_id=新id
    else 已删除
        RS->>RS: 静默跳过（不设 style_card_id，不报错）
    end
    loop 每个 sharedWorldId
        RS->>WO: 校验共享库仍存在
        alt 存在
            RS->>RS: story.shared_refs.push(WorldRef{world_id, excluded:[], synced_at:None})
        else 已删除
            RS->>RS: 静默跳过
        end
    end
    RS->>RS: 暂存目录写入（story.json 含资产挂接）→ rename 原子成书
    RS-->>ST: Ok(story)——pipeline.rs:214 风格注入零改动自动生效
```

**原子性影响评估**：资产拷贝与 shared_refs 赋值都发生在**暂存目录 rename 之前**（story.json 序列化前改内存结构、卡文件写进 tmp_dir），因此成书原子性不变——rename 成功则资产齐备，失败则清残留无任何痕迹。唯一新增 IO 是一次卡文件读 + 一次卡文件写，可忽略。

**style_list_all 性能**：单人使用、书籍量级为几十；每书读 story.json（仅取 title/updated_at）+ 风格卡目录，全量遍历 < 50ms 量级，无缓存必要。排序：书按 `story.updated_at` 降序（最近编辑的书在前），书内卡按 created_at 降序。

### 4.4 多草稿（P1-1）

```mermaid
sequenceDiagram
    participant U as 用户
    participant H as Home(书架)
    participant ST as store.ts
    participant RS as inspiration.rs

    H->>ST: blueprintDraftList()
    RS->>RS: load_draft_store：{drafts:[...]} 直读；旧单对象 → 包装进 drafts[0]
    RS-->>H: 草稿列表（≥1 显示入口条）
    U->>H: 点开草稿弹窗（名称=蓝图书名或想法前20字 / 更新时间 / 删除 / 继续）
    U->>H: 继续某草稿
    ST->>ST: activeDraftId=id；view='inspire'（InspireView 按 id 恢复）
    U->>H: 新建灵感（已有草稿时）
    H->>U: 弹层"继续上次 / 新建草稿"
    Note over ST: 新建：emptyDraft（id 空）→ 保存时后端补 id 并 upsert
    U->>H: 成书 / 放弃
    ST->>RS: blueprint_draft_delete(id)（仅删对应项）
```

**向后兼容**：`normalize_draft_store(Value) -> DraftStore`——顶层是对象且含 `drafts` 数组键 → 直接解析；否则尝试按单 `InspirationDraft` 解析后包装。损坏文件回落空 store（沿用"缺文件/损坏不阻塞启动"）。文件仍为单文件 `blueprints.json`，WRITE_LOCK + atomic_write 不变。

## 五、任务列表（按实现顺序，含依赖）

| # | 任务 | 文件 | 依赖 | 验收要点 |
|---|---|---|---|---|
| T1 | **types.rs 数据结构扩展**：InspirationDraft 三新字段 + StyleCardRef/FollowupResult/StyleCardListItem/DraftStore + serde roundtrip 与旧 JSON 兼容单测 | types.rs | — | 旧草稿 JSON（无新键）反序列化成功且新字段取默认值 |
| T2 | **蓝图生成函数重构**：提取 BpCtx + gen_core/gen_world/gen_volume/gen_chapter_batches；blueprint_inner 改为顺序调用；行为等价（既有测试全过） | inspiration.rs | T1 | prompt 单一来源；每区落盘/进度/取消/占位降级语义逐条与 v2.8 相同 |
| T3 | **blueprint_regen_section 命令**：region 校验、仅覆盖目标区、互斥令牌、进度事件、卷/细纲解耦；纯函数 `validate_region` + 单测 | inspiration.rs, main.rs | T2 | 重生成某区后其余三区逐字不变；取消保已完成部分 |
| T4 | **interview_followup 命令**：clamp_followup 纯函数（clamp/去重/dimension≠length/kind 归一）+ 三层降级 + 轮次强制；单测覆盖全部降级分支 | inspiration.rs, main.rs | T1 | 第 3 轮请求直接拒绝；未配置 AI/调用失败/解析失败返回 degraded 不清空既有问题 |
| T5 | **style_list_all 命令**：跨书遍历 + 排序 + 非法目录跳过；单测（临时目录构造多书多卡） | inspiration.rs, storage.rs(辅助读), main.rs | T1 | 列表含来源书名；隐藏/_inspiration/tmp 目录不出现 |
| T6 | **blueprint_create_book 扩展**：可选参数、资产存在性校验、深拷贝卡、shared_refs 写入、缺失静默跳过；单测（存在/缺失两分支、成书暂存布局不变） | inspiration.rs | T1 | 资产齐备时 story.style_card_id 指向拷贝卡；缺失时成书成功无报错 |
| T7 | **P1 DraftStore 升级**：normalize_draft_store + save 改 upsert（上限10）+ blueprint_draft_list/delete；单测（旧单对象包装、上限、按 id 删除） | inspiration.rs, main.rs | T1 | 旧文件升级草稿完整保留；成书/放弃仅删对应项 |
| T8 | **前端类型与 API 层**：shared/types.ts 同步 + api/tauri.ts 新增 5 个封装 + blueprintCreateBook 参数扩展 | shared/types.ts, api/tauri.ts | T3~T7 | tsc 零错 |
| T9 | **InspireView 蓝图页**：四区独立重生成按钮 + 覆盖确认 + 进度/取消复用 + 卷区提示条 + "全部重新生成"次按钮 + >75 万字提示 | InspireView.tsx | T8 | 四区入口齐备；其余区手改内容重生成后逐字不变 |
| T10 | **InspireView 访谈页**：资产选区（折叠、单选/多选、"不使用"、已删除置灰）+ 追问按钮/轮次提示/降级提示条 | InspireView.tsx | T8 | 追问后既有题与答案不变；2 轮后入口隐藏 |
| T11 | **store.ts 扩展**：regenSection/followUp/loadStyleAssets action；createBookFromBlueprint 透传资产 | store.ts | T8 | 生成中冻结输入（沿用 BUG-3 flushSaveTimer 约定） |
| T12 | **P1 书架多草稿 UI**：store 状态 inspireDrafts/activeDraftId + Home 草稿弹窗 + InspireView 按 id 恢复 | store.ts, Home.tsx, InspireView.tsx | T7, T11 | 多草稿互不覆盖；达上限提示清理 |
| T13 | **全量回归**：cargo test / vitest / tsc 三绿 + prompt 红线测试（新 prompt 无术语）+ 文案红线自查 | — | T9~T12 | cargo ≥266+新增、vitest 105+新增、tsc 零错 |

依赖图：T1 → (T2 → T3) / T4 / T5 / T6 / T7 → T8 → (T9, T10, T11) → T12 → T13。T3~T7 可并行；T9/T10/T11 可并行。

## 六、依赖包列表

**无新增依赖**。Rust 侧继续使用 serde / serde_json / uuid / tokio-util / chrono / tauri / tokio（Cargo.toml 零改动）；前端继续使用 react / zustand / tailwind（package.json 零改动）。

## 七、共享知识（跨文件约定）

1. **serde 铁律**：所有新增结构体/字段一律 `#[serde(rename_all = "camelCase", default)]`；旧文件缺键零迁移。前端 `shared/types.ts` 字段名与后端 camelCase 序列化严格对齐。
2. **命名红线**：新命令/类型只落在 `blueprint_* / interview_* / style_* / DraftStore` 命名空间，与灵感碎片箱 `InspirationBox / InspirationFragment / inspiration_*`（analysis.rs 既有碎片箱域）**零交集**；`inspiration.rs` 文件名沿用 v2.8（文件头注释已声明其管辖"灵感模式"而非碎片箱）。
3. **互斥令牌**：所有新 LLM 命令入口 `take_inspiration_token` / 出口 `clear_inspiration_token`，取消错误统一返回字符串 `"STOPPED"`；前端 `aborted(e)` 判定沿用。
4. **用量归账**：一律 `UsageCtx::new(data_dir, "_inspiration", "inspiration", None)`。
5. **进度事件**：`inspiration://progress` 载荷 `{stage, message, region, total}` 不变；分区重生成时 total=1（chapters=批数），前端只读 message。
6. **落盘时机**：每个区/每批完成即 `save_draft_to`（WRITE_LOCK + atomic_write）；前端生成中冻结表单输入并 flushSaveTimer（BUG-3 约定沿用）。
7. **prompt 红线**：新 prompt 与用户可见文案不得出现"提示词/token/prompt/LLM"等术语；错误文案中文短句，区分"生成失败可重试 / 已降级可继续 / 资产已删除已跳过"。
8. **占位降级文案**：`PLACEHOLDER_SUMMARY` 复用；细纲重生成后失败批同样占位，条数恒合法。
9. **成书原子性**：所有成书写入（含资产拷贝）必须发生在 tmp_dir 内、rename 之前；write_lock 持锁范围不变。
10. **测试约定**：新纯函数必须单测（validate_region、clamp_followup、asset_brief、normalize_draft_store、style_list_all 排序/过滤）；serde roundtrip + 旧文件兼容测试必补；prompt 红线测试扩展覆盖 followup prompt。

## 八、待明确事项

1. **细纲重生成的章数基准**：本设计取"按蓝图当前 `chapterCount` 重跑全部分批，bp.chapters 重置"。若用户手改过章节数（增删章），重生成细纲会回到 chapterCount 对应条数并丢弃手改增删——与"该区将被覆盖"的确认语义一致，但建议产品在确认弹窗文案中明示"将恢复为预计章数"。若希望"保留手改章数只重写要点"，需给 chapter_batch_prompt 增加自定义区间参数，成本略增，可后续迭代。
2. **卷区提示条的持久化**：重卷后"细纲基于旧卷梗概"提示为前端会话内状态，不持久化（中断恢复后提示消失）。如需跨会话提示，需在 Blueprint 增字段，本轮从简不做。
3. **追问题是否允许 required=true**：本设计允许 AI 返回 required 标记但 clamp 不强制；追问原则上应全部非必答（用户可不答直接生成蓝图），如产品希望强制非必答，在 clamp_followup 中统一置 required=false，一行改动。
4. **style_list_all 是否需要"最近使用"标记**：暂不做，排序以书 updated_at 降序近似"最近活跃"。如需精确"最近成书用过的卡"，需跨书记录使用时间，本轮不做。

## 九、P1-1 成本评估结论

**结论：做**。依据：

- **后端成本低**：DraftStore 包装 + upsert + 按 id 删除 + load 层兼容约 120 行（含单测），全部集中在 inspiration.rs 草稿槽小节，与 P0 逻辑无耦合。
- **前端成本中等但可控**：主要工作量在 store.ts 的 `inspireDraft → inspireDrafts + activeDraftId` 状态迁移与 Home 弹窗；InspireView 本身按 `activeDraftId` 恢复的改动很小（openInspire 传入 id，挂载时从列表取对应草稿）。
- **风险点**：store 迁移涉及 `loadInspireDraft/openInspire/saveInspireDraft/discardInspire/createBookFromBlueprint` 五个 action 的签名语义，需同步 Home.tsx 与 App.tsx 调用点，属机械改动，tsc 全量校验兜底。
- **排期建议**：T7/T12 排在 P0 三项全部合入之后（任务表已按此排列），若 P0 回归发现问题可单独 revert 而不伤 P0。

## 十、交付物清单（对照 PRD §四验收）

- P0-1：T2/T3/T9 → 验收 1~5（四区入口、其余区逐字不变、解耦提示、取消保留、互斥+记账）。
- P0-2：T5/T6/T10/T11 → 验收 1~5（跨书列表含书名、蓝图呼应资产、style_card_id 指向拷贝卡、缺失静默跳过、旧草稿兼容）。
- P0-3：T4/T10 → 验收 1~5（追加 2~4 题不变旧题、2 轮上限双端强制、三层降级、不追问行为同 v2.8、中断恢复还原轮次与追问题）。
- P1-1：T7/T12 → 验收 1~4（多草稿并存、旧文件升级保留、按项删除、上限提示）。
