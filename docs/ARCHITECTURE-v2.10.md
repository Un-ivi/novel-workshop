# 小说工坊 v2.10 架构设计

> 作者：高见远（软件架构师） | 日期：2026-12-06 | 对应 PRD：docs/PRD-v2.10.md | 基线：v2.9.8（cargo 294/0、vitest 105/0、tsc 0）
> 主题：敢写长——预算与模型分级（P0-1/P0-2）、续写拼接与二分通用化（P0-3）、自动归档与同步盘提示（P0-4）、搭车四项（P1）

## 一、方案总览（零新依赖）

| 需求 | 方案 | 落点 |
|---|---|---|
| P0-1 预算 | 聚合 `usage.json` 按本地月过滤；`AppConfig` 存预算/单价/开关；`budget_guard` 在所有令牌占用前拦一道；前端进度条 + 导航小点 | types.rs / llm.rs / state.rs（guard 入口）/ StatsView / NavRail |
| P0-2 分级 | `LlmConfig.drafter: Option<Box<LlmConfig>>` 镜像 `editor`；`resolve_drafter()`；pipeline 各阶段按表取 config | types.rs / pipeline.rs / llm.rs（编辑器模式） |
| P0-3 续写拼接 | draft 截断 → `draft_continue_stage`（尾部 3000 字为上文）→ `join_tail` 去重叠 → 仍截断才放大重跑 | prompt.rs / pipeline.rs |
| P0-3 二分通用化 | `llm::call_json_bisect(range, call, split, depth)` 返回 `Vec<(Range, T)>`；audit / revision_analyze / world 三处接入 | llm.rs / audit.rs / revision.rs / inspiration.rs |
| P0-4 自动归档 | `archive::auto_archive_all(dir, cfg)`：超期 → 每本书导出到 `backups/auto/`，按书保留 N 份；`main.rs` 延迟 5s spawn | archive.rs / main.rs |
| P0-4 同步盘提示 | 启动读 `data_dir` 含同步盘关键词且 `!sync_dir_hint_shown` → emit `app://sync-hint`；前端横幅，关闭时回写 config | main.rs / App.tsx |
| P1-1 字数重算 | 访谈字数答案变化 → 同步 `bp.word_target` → `words_to_chapters` 重算 `chapter_count`，蓝图页提示 | InspireView.tsx（纯前端，后端函数已有） |
| P1-2 导出持锁 | `export_archive_core` 改"拷贝到暂存目录 → 按暂存算 size → 打包" | archive.rs |
| P1-3 流式 finish_reason | `stream_llm` 末帧解析 `finish_reason` 经 `llm://done` 透出；`Client` 加 `read_timeout(120s)` | llm.rs / store.ts |
| P1-4 预算取 min | `LlmConfig.max_output_tokens: Option<u32>`；`build_mode_messages` 后对返回的 max_tokens 做 `min` | llm.rs |

## 二、数据结构

```rust
// types.rs —— 全部 camelCase + default
pub struct LlmConfig {
    provider, base_url, api_key, model: String,
    editor: Option<Box<LlmConfig>>,          // 既有：审稿/修订
    drafter: Option<Box<LlmConfig>>,         // 新增：初稿/摘要/伏笔/人物/续写/润色/扩写
    price_input: f64,                        // 元 / 百万 token（0 = 未知）
    price_output: f64,
    max_output_tokens: Option<u32>,          // 模型输出上限（润色/扩写预算取 min）
}
pub struct AppConfig {
    llm (flatten), daily_goal, image_api, snapshot_cleanup_days, last_archive_at, archive_reminder_*,
    budget_monthly: f64,                     // 0 = 不限
    budget_unit: String,                     // "cny" | "token"
    budget_block: bool,                      // 达 100% 是否拦截（默认 false）
    auto_archive_days: u32,                  // 默认 7；0 = 关
    auto_archive_keep: u32,                  // 默认 8；0 = 不限
    last_auto_archive_at: Option<String>,
    sync_dir_hint_shown: bool,
}
pub struct BudgetOverview { used_cny, used_tokens, budget, unit, ratio, blocked, month_label }
```

`resolve_drafter` 与 `resolve_editor` 同构（留空字段回填主模型）。

## 三、接口

| 命令 / 函数 | 签名 | 说明 |
|---|---|---|
| `get_budget_overview` | `(state) -> BudgetOverview` | 聚合所有书 `usage.json` 本月条目；单价 0 时 `used_cny=0` 且 unit 回落 token |
| `set_budget` | `(state, budget, unit, block)` | 写 AppConfig（持锁读改写） |
| `save_prices` | 并入 `save_config`（`LlmConfig` 字段） | 无需新命令 |
| `auto_archive_now` | `(state) -> Result<Vec<String>>` | 手动触发（设置页按钮），返回导出路径 |
| `dismiss_sync_hint` | `(state)` | `sync_dir_hint_shown = true` |
| `llm::budget_guard(state) -> Result<(), String>` | 内部 | `budget_block && ratio >= 1.0` → Err |
| `llm::call_json_bisect` | `async fn <T: Clone>(range, call: impl Fn(Range)->Future<Option<T>>, split, depth_max) -> Vec<(Range, T)>` | 二分器；call 返回 None 即失败 |
| `prompt::draft_continue_stage(item, tail, ...)` | `-> (String, String, u32)` | 续写 prompt |
| `prompt::join_tail(head, tail) -> String` | 纯函数 | 按句末标点对齐去重叠，找不到直接拼接 |
| `archive::auto_archive_all(dir, cfg) -> Result<Vec<String>>` | 内部 | 超期检查 + 导出 + 淘汰 |
| `llm::stream_llm` 末帧 | `llm://done {requestId, error, finishReason?}` | 协议向后兼容 |

## 四、关键流程

### 4.1 预算拦截点
`TokenGuard::acquire` 不动；在**七个任务入口**取令牌前统一加 `llm::budget_guard(&state)?`（与 `take_inspiration_token` 并列）。编辑器流式 `llm_start` 同样前置。拦截文案："本月预算已用完，可在设置页调整预算或关闭拦截"。

### 4.2 draft 续写拼接
```
out = call_model_meta(drafter, draft_stage, max_tokens)
if out.truncated():
    (s2,u2,mt2) = draft_continue_stage(item, tail(out.text, 3000))
    cont = call_model_meta(drafter, s2, u2, mt2)   # stage = "draft_continue"
    merged = join_tail(out.text, cont.text)
    if !cont.truncated() && chars(merged) >= DRAFT_MIN: content = merged
    else: 放大 1.6 倍整篇重跑一次（2.9.2 兜底）
```

### 4.3 二分器语义
- `call(range)` 返回 `Some(T)` 即成功；`None` → 若 `depth < max` 则 `split(range)` 得 `(a,b)`，递归两半（栈序先 a 后 b 保证顺序），否则放弃该区间。
- 返回 `Vec<(Range, Option<T>)>`，调用方决定失败区间如何降级（audit 计 `parse_failed`，revision 跳过该章并提示，world 回落空条目）。
- 深度上限复用 inspiration 的 2。

### 4.4 自动归档时序
`main.rs setup` → `tauri::async_runtime::spawn(async { sleep(5s); auto_archive_all(dir, cfg) })`。
`auto_archive_all`：`auto_archive_days == 0` → 返回；`last_auto_archive_at` 距今 < N 天 → 返回；否则遍历 `list_books` 的目录名，逐本 `export_archive_core(dir, book_id, path, include_versions=false)` 写到 `backups/auto/<bookId>-<yyyyMMdd-HHmm>.nwarc`；按 `<bookId>-` 前缀分组保留最新 `keep` 份；成功后写 `last_auto_archive_at`。任一本书失败只 log，继续下一本。全程**不持** `write_lock`（导出改暂存方案后无竞态）。

### 4.5 导出暂存方案（P1-2）
`export_archive_core`：先 `copy_tree` 原书目录 → `<data>/tmp-export-<uuid>/`（排除 `backups/`），`collect_entries` 只扫暂存目录，zip 从暂存读。期间自动保存不影响一致性。

## 五、任务表（按序）

| # | 任务 | 文件 | 验收 |
|---|---|---|---|
| T1 | types：`LlmConfig` 四字段 + `AppConfig` 七字段 + `BudgetOverview` + `resolve_drafter` + serde 兼容测试 | types.rs | 旧 config.json 零迁移 |
| T2 | 预算：`month_usage` 聚合 + `budget_guard` + `get_budget_overview / set_budget` 命令；七入口 + `llm_start` 前置 guard | llm.rs, state.rs, 各入口 | 拦截时不发网络请求；单测聚合/周期边界 |
| T3 | 分级：pipeline 各阶段取 config；`stream_llm` 用 drafter | pipeline.rs, llm.rs | usage 里 model 字段正确 |
| T4 | 续写拼接：`draft_continue_stage` + `join_tail` + pipeline 接入 | prompt.rs, pipeline.rs | `join_tail` 单测：无重叠/有重叠/无标点 |
| T5 | `call_json_bisect` + 三处接入 | llm.rs, audit.rs, revision.rs, inspiration.rs | 二分器单测：全成功/半成功/全失败/深度上限 |
| T6 | 自动归档 + 同步盘提示 + `export_archive_core` 暂存 | archive.rs, main.rs, storage.rs | 单测：超期触发/不足不触发/保留份数淘汰/不含 _inspiration |
| T7 | P1-3/P1-4：流式 finish_reason + read_timeout + max_output_tokens 取 min | llm.rs | — |
| T8 | 前端：SettingsView 三区 / StatsView 预算条+撞顶卡 / NavRail 小点 / App 同步横幅 / InspireView 字数重算（P1-1）/ tauri.ts | 前端 | tsc 0 |
| T9 | 门禁 + 打包 2.10.0 | — | cargo/vitest/tsc/build 全绿 |

依赖：T1 → T2/T3/T4/T5/T6 并行 → T7 → T8 → T9。

## 六、决策记录
1. 预算聚合不另建账本：`usage.json` 已是权威，另建必对不上。
2. 拦截放 Rust 侧：前端拦不住并发/快捷键；文案统一中文短句。
3. `drafter` 用 `Option<Box<LlmConfig>>` 与 `editor` 同构：复用 `resolve_*` 的回填逻辑与 Settings 现有编辑模型 UI 模式。
4. 二分器返回 `Option<T>` 区间列表而非 `Result`：让调用方按业务决定失败语义（audit 计数 / revision 跳过 / world 留空）。
5. 自动归档固定目录 `backups/auto/`：目录选择器涉及权限与路径校验，v2.11 再开放。
