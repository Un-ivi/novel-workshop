# 小说工坊 v2.0（Tauri 2.x）架构设计 + 任务分解

> 作者：高见远（Gao）· 架构师 | 日期：2026-12-05
> 三个待明确事项已由主理人拍板：①毒舌编辑模型仅 Settings 全局配置；②流水线阶段开关为书级（story.pipeline）；③伏笔确认入口集中在 ForeshadowView 集中确认，不打断生成流。

## 1. 实现方案与目录结构
方案：Tauri 2.x 壳 + 复用 Electron renderer（React 组件零改动），`src/api/tauri.ts` 适配层实现 `window.api` 同名接口（invoke + listen）。IPC 层全部重写为 Rust 命令；LLM 请求、流水线、伏笔状态机、分层记忆均在 Rust 侧；n-gram/张力曲线为本地确定性算法放 shared TS（前端算，零 token）。

```
novel-workshop-tauri/
├─ package.json / vite.config.ts / tsconfig.json / tailwind.config.ts / index.html
├─ src-tauri/
│  ├─ Cargo.toml / tauri.conf.json / build.rs
│  └─ src/
│     ├─ main.rs            # 入口，注册命令与状态
│     ├─ state.rs           # AppState：data_dir、abort tokens、任务句柄
│     ├─ types.rs           # BookMeta/Story/ForeshadowItem 等 serde 模型
│     ├─ storage.rs         # 书籍/章节 CRUD、原子写(tmp+rename)+5份备份、v1→v2 迁移
│     ├─ llm.rs             # SSE 客户端：请求、流解析、abort、多预设
│     ├─ inject.rs          # 注入引擎移植（宪法常驻+关键词别称匹配+预算）
│     ├─ prompt.rs          # 各阶段 prompt 组装（章纲/初稿/毒舌/修订/摘要/钩子/张力）
│     ├─ pipeline.rs        # 章级流水线状态机编排
│     ├─ foreshadow.rs      # 伏笔登记表服务：AI识别入账、状态机、超期告警
│     └─ memory.rs          # 分层记忆：卷摘要/章档案/场景摘要读写
├─ src/
│  ├─ main.tsx / App.tsx / store.ts
│  ├─ api/tauri.ts          # window.api 适配层（invoke+listen）
│  ├─ shared/types.ts       # v2 类型（+pipeline/foreshadow/hook/tension/inspiration）
│  ├─ shared/inject.ts      # 保留（预算常量单一来源，Rust 侧同步引用）
│  ├─ shared/algorithms.ts  # ngram 重复检测 + 张力曲线/节拍器
│  └─ components/           # 拷贝 v1 组件 + 新增 ForeshadowView/PipelinePanel/HookPicker/InspirationBox/StatsView扩展
└─ data/novels/             # 开发期数据目录（tauri path 解析后可覆盖）
```

## 2. 数据结构变更（向前兼容）
- `ForeshadowItem { id, title, desc, keywords[], plantChapter, status: 'pending_confirm'|'planted'|'due'|'resolved', dueChapter?, resolvedChapter?, auto }`
- Story 新字段（serde `[serde(default)]`，读旧 story.json 自动补默认）：`pipeline { plan,draft,critique,revise 开关 + maxReviseRounds=2 }`、`foreshadows: ForeshadowItem[]`、`memory { volSummaries, sceneSummaries }`、`hooks { enabled, type }`、`tension { enabled, beatProfile }`、`inspiration: Fragment[]`；ChapterMeta 增 `summary/hook/tensionTarget`。
- LlmConfig 增可选 `editor?`（毒舌编辑预设，缺省回落主模型）。
- 迁移：`storage::load_story` 内 `migrate_v1_to_v2()`，写回时已是 v2。

## 3. Rust 设计
命令清单：
```
list_books() / load_story(book) / save_story(book, story) / list_chapters(book)
read_chapter(book, idx) / save_chapter(book, idx, md) / backup_chapter(...) / delete_chapter / export_book(book, path)
get_data_dir() / set_data_dir(path)
llm_run(cfg, req) -> spawn 流式任务 / llm_abort(task_id)
run_pipeline(book, idx) / pipeline_abort()
ai_recognize_foreshadows(book, idx, text) / foreshadow_crud(book, item|id, op)
memory_get(book, idx) / memory_update(book, idx, layer, text)
detect_repeats(text)  # 可选 Rust 版；默认前端 shared/algorithms.ts
```
事件（emit to window）：`llm://delta`、`llm://stage`（阶段切换+注入预览）、`llm://progress`、`llm://done`、`llm://error`、`pipeline://stage`、`foreshadow://updated`。
流水线状态机：`Idle→Plan(章纲+张力+伏笔债务注入)→Draft(初稿1500-2500字+记忆链注入)→Critique(毒舌编辑第二路出问题清单)→Revise(≤2轮，清单驱动)→Finalize(落盘+钩子3选1)→Summarize(摘要入链+记忆分层)→Idle`；每阶段可开关，关闭则直连下一阶段；全程 CancellationToken 可中断；阶段产物 emit `pipeline://stage`。
LLM SSE：`reqwest@0.12`（stream feature）+ `tokio` 手动解析 `data:` 行（不引 eventsource，减少依赖），`tokio-util::CancellationToken` 做 abort，`serde/serde_json` + `thiserror`。

## 4. 前端适配层映射（window.api → invoke/listen）
| v1 调用 | v2 实现 |
|---|---|
| api.loadBooks/saveStory/loadStory | invoke('list_books'/'load_story'/'save_story') |
| api.readChapter/saveChapter/backup/delete | invoke('read_chapter'…)，参数 camelCase 由 tauri 自动映射 snake_case |
| api.aiStream(req)/aiOnce/aiAbort | invoke('llm_run') + listen('llm://delta') / invoke('llm_abort') |
| api.onStreamDelta/onProgress 等回调 | listen('llm://delta'/'llm://progress')，适配层转为回调注册表，组件零改动 |
| api.genChapter/genStop | invoke('run_pipeline') + listen('pipeline://stage') |
| api.export | invoke('export_book') + tauri dialog 插件 |

## 5. 本地算法（shared/algorithms.ts）
- n-gram 重复检测：滑窗 n=4/6 字符，统计出现≥3次的窗口，过滤虚词开头窗，输出重复片段+位置+次数，高亮到编辑器。
- 张力曲线/节拍器：确定性函数 `expected(章内位置, 章在卷中的角色, 前章实际强度) → 0~10`，默认节拍模板（起0.3→承0.5→转0.9→合0.6），写进章纲 prompt 作为目标强度。

## 6. 任务列表（5 个，按依赖序）
| ID | 任务 | 文件 | 依赖 |
|---|---|---|---|
| T01 | 项目基础设施：Tauri 脚手架+依赖+v2 类型+适配层 | package.json/vite.config/tsconfig/tailwind/index.html, src-tauri/{Cargo.toml,tauri.conf.json,main.rs,state.rs}, src/{main.tsx,App.tsx,api/tauri.ts,shared/types.ts,shared/inject.ts} | — |
| T02 | Rust 数据层：存储/备份/迁移/数据目录 | src-tauri/{types.rs,storage.rs} | T01 |
| T03 | LLM SSE + 流水线引擎 + 注入/prompt + 伏笔/记忆服务 | src-tauri/{llm.rs,inject.rs,prompt.rs,pipeline.rs,foreshadow.rs,memory.rs} | T02 |
| T04 | 本地算法 + 复用组件移植 | shared/algorithms.ts, components/(v1 全量拷贝+store.ts 改造) | T01（运行时依赖 T03） |
| T05 | 新功能 UI + 集成联调 | ForeshadowView/PipelinePanel/HookPicker/InspirationBox/Editor 高亮/StatsView 扩展 | T03,T04 |

## 7. 共享知识
- 类型 camelCase：TS 直接用；Rust 侧 `#[serde(rename_all="camelCase")]`。
- 事件名统一 `域://事件`；载荷均为 JSON 对象，error 事件含 `{task_id, message}`。
- Rust 命令返回 `Result<T, String>`（前端 toast）；LLM 输出 JSON 解析容错：剥 ``` 围栏→JSON.parse 失败则正则提取首个 `{...}`，再失败降级为纯文本入账。
- 所有写入走原子写 + 5 份滚动备份；开发期数据目录 = 项目 `data/`（`get_data_dir/set_data_dir` 可覆盖）。
- 流水线每阶段产物必须落 story.json/chapter 前先 emit，前端可展示中间态。
