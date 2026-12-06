# 小说工坊 4.0 阶段审查报告

- 审查日期：2026-12-06
- 审查版本：4.0.0
- 审查范围：M1 稳定底座、M2 多卷生产力、M3 故事圣经/三级大纲/跨卷一致性/卷规划确认/创作地图导出，以及 4.0 发布收尾
- 审查方式：代码静态审查、自动化门禁、真实 API 验证、构建产物核验
- 结论：**功能验收通过，发布就绪；建议先修复 R-01（占位章纲可被误创建为正式书）后再广泛分发，R-02（API Key 明文）排入 4.0.1。**

---

## 1. 交付物与版本

| 项目 | 结果 |
| --- | --- |
| 应用版本 | 4.0.0（`package.json`、`tauri.conf.json`、`Cargo.toml`、`Cargo.lock` 一致） |
| 安装包 | `novel-workshop_4.0.0_x64-setup.exe`，4.10 MiB |
| 安装包路径 | `src-tauri/target/release/bundle/nsis/` |
| 发布说明 | `docs/RELEASE-NOTES-v4.0.md` |
| 代码规模 | 前端约 15,488 行（ts/tsx），Rust 约 17,886 行（src） |

---

## 2. 需求验收

### 2.1 M1 稳定底座

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 全书章号连续统一 | `inspiration.rs` 的 `split_chapter_number` / `renumber_chapters` / `renumber_volume_titles`；前端 Sidebar 按 `volumeOffset` 显示 | 通过 |
| 旧草稿一键重排 | `blueprint_migrate_numbering` 命令（`main.rs` 已注册双处） | 通过 |
| 卷级中断恢复 | `VolumeSync` + `upsert_volume_sync` + `persist_chapter_progress` | 通过 |
| 蓝图成本预估 | `CostEstimate` / `estimate_blueprint_tokens` / `blueprint_cost_estimate`，前端 `costSig` 自动刷新 | 通过 |
| 卷摘要进入记忆 | `blueprint_to_story`（单卷）/ `blueprint_set_to_story`（多卷）写入 `memory.volSummaries` | 通过 |

### 2.2 M2 多卷生产力

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 卷增删/移动/合并 | `blueprint_insert_volume` / `blueprint_move_volume` / `blueprint_merge_volume`，`main.rs` 双处注册 | 通过 |
| 章节跨卷移动 | `blueprint_move_chapter` + 前端逐章 ◀▶ | 通过 |
| 卷工具栏与重排 | `InspireView.tsx` 卷 Tab 工具栏 | 通过 |
| 卷摘要注入 | 多卷成书时先清空再写入 `volSummaries` | 通过 |

### 2.3 M3 故事圣经 + 三级大纲

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 故事圣经数据模型 | `types.rs` 新增 `StoryBible`，`Story.bible` serde 默认 | 通过 |
| 三级大纲数据模型 | `Story.bookOutline`（L1）、`Volume.outline`（L2）、既有 `OutlineItem`（L3） | 通过 |
| 老书兼容 | 全部新字段 `#[serde(default)]`；`test_story_shared_refs_and_cover_serde_default` 已覆盖 | 通过 |
| 蓝图自动初始化 | 单卷：卷梗概 → 全书/本卷大纲；多卷：按卷汇总全书大纲 | 通过 |
| 故事圣经编辑页 | `StoryBibleView.tsx`，8 字段，600ms 防抖自动保存 | 通过 |
| 两级大纲编辑 | `OutlineView.tsx` 新增 L1/L2 编辑区，多卷可切换，防抖保存 | 通过 |
| 导航与路由 | `NavRail.tsx` 新增「故事圣经」；`App.tsx` 新增 `bible` 路由 | 通过 |

### 2.4 M3 跨卷一致性

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 创作地图上下文 | `prompt.rs::canon_text`：圣经 + 全书大纲 + 本章所在卷大纲 | 通过 |
| 注入写作链路 | `plan_stage`、`draft_stage`、`critique_stage` 均携带创作地图 | 通过 |
| 注入审计链路 | `audit_stage` 新增 `canon` 参数；`audit.rs` 传入全书创作地图 | 通过 |
| 单测覆盖 | `test_canon_text_bible_outlines_and_volume_scope`、`test_audit_stage_sections_and_truncation` | 通过 |

### 2.5 M3 创作地图导出

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 导出命令 | `storage.rs::export_outline_core` + `export_outline` 命令，`main.rs` 双处注册 | 通过 |
| 导出内容 | 故事圣经、全书大纲、分卷大纲、章纲；不含正文 | 通过 |
| 前端入口 | `OutlineView.tsx`「导出创作地图」，走保存对话框 | 通过 |
| 大书规模 | `test_export_outline_large_multi_volume_scale`：12 卷 × 120 章 = 1440 章，末章编号正确 | 通过 |

### 2.6 M3 卷规划确认后生成

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 两阶段生成 | `blueprint_generate` 新增 `planOnly`；`placeholder_volumes` 只产出卷规划与占位章纲 | 通过 |
| 全局连续编号 | 占位章纲按卷序累计偏移 | 通过 |
| 确认后逐卷生成 | 蓝图页检测占位章纲，显示「生成本卷章纲」CTA | 通过 |
| 前端入口 | 访谈页「先只生成卷规划」开关 | 通过 |
| 单测覆盖 | `test_placeholder_volumes_global_numbering` | 通过 |

### 2.7 多书共享世界观

| 验收项 | 实现证据 | 结论 |
| --- | --- | --- |
| 整库挂载/排除 | `worlds.rs` + `Story.sharedRefs` | 已具备（v2.6） |
| 派生副本/更新对账 | 现有 `worldSourceName` / `WorldSyncReport` 流程 | 已具备（v2.6） |
| 独立导入/导出文件 | 暂无 | 未纳入本轮 |

---

## 3. 质量门禁

| 门禁 | 结果 | 说明 |
| --- | --- | --- |
| `cargo test` | **321 passed / 0 failed / 1 ignored** | ignored 为真实 API 验证用例，默认不跑 |
| `npm test`（vitest） | **105 passed** | 7 个测试文件 |
| `npm run typecheck` | 通过 | `tsc --noEmit` |
| `npm run build` | 通过 | Vite 生产构建，466 KB JS / 49 KB CSS |
| `npm run tauri build` | 通过 | 生成 4.0.0 NSIS 安装包 |
| 真实 API 验证 | 通过 | DeepSeek `deepseek-chat`，1 次调用 |

### 3.1 构建告警（非阻断）

- Release 构建 14 条 warning：`perf.rs` 未使用的导入/常量/函数、`revision.rs::outline_text` 未使用、`PerfResult` 未构造等。
- 测试编译 2 条 warning：`llm.rs:944` 闭包参数 `lo` / `hi` 未使用。
- 以上均为死代码/未使用导入，不影响功能，但会降低告警信噪比，建议 4.1 清理。

---

## 4. 真实 API 卷规划验证

- 配置来源：应用同款 `config.json`（`%APPDATA%\com.novelworkshop.app`）。
- 模型：DeepSeek `deepseek-chat`。
- 输入：末世 + 美食经营；目标 130 万字，系统拆为 3 卷（433,334 / 433,333 / 433,333 字）。
- 链路：与 App 完全相同的 `volume_plan_prompt` → `call_model` → `parse_llm_json` → `parse_volume_plan`。

| 卷 | 卷名 | 梗概字数 | 主线 |
| --- | --- | --- | --- |
| 1 | 烟火初燃 | 229 | 逃出废墟，收服流民建营地，卷末击退铁锤帮 |
| 2 | 五味围城 | 254 | 疫情与“新秩序联盟”双重压力，老赵重伤 |
| 3 | 长桌余香 | 252 | 主动结盟、策反敌营，终局长桌会议 |

**结论**：3/3 卷解析成功，无缺卷/占位补齐；跨卷主线、人物延续与卷末高潮均成立。模型字数未被采信，最终字数仍由系统均分控制。

---

## 5. 风险与缺陷清单

| ID | 级别 | 问题 | 证据 | 建议 |
| --- | --- | --- | --- | --- |
| R-01 | **P1** | 卷规划模式产生的占位章纲可通过成书校验，用户可能在未生成细纲时直接创建正式书 | `placeholder_volumes` 使用非空占位摘要；`validate_blueprint_set` 只校验摘要非空（`inspiration.rs:561-579`） | 增加 `generated` 标记或在成书校验中识别占位摘要并拦截；前端成书按钮同步禁用 |
| R-02 | **P1** | LLM API Key 以明文保存在 `config.json` | `llm.rs` 直接读写 JSON；本机配置可读出 35 位 key | 4.0.1 使用 Windows DPAPI / keyring 加密；文档提示风险 |
| R-03 | P2 | 前后端通过固定占位文案耦合 | 后端 `PLACEHOLDER_SUMMARY` 常量；前端 `InspireView.tsx` 比较同一中文串 | 改为布尔字段/枚举或共享常量，避免文案改动导致 CTA 失效 |
| R-04 | P2 | 创作地图未注入全书改稿/重写链路 | `revise_stage` / `rewrite_prompt` 无 canon 参数 | 4.1 将 canon 注入改稿与重写 prompt |
| R-05 | P2 | Tauri 命令注册列表在 release/debug 两处重复 | `main.rs` 122/274、215/367、230/382 等成对出现 | 合并为单一 `generate_handler!` 列表或宏，降低漂移风险 |
| R-06 | P2 | 发布构建存在 14 条死代码/未使用告警 | `cargo build --release` 输出 | 清理 `perf.rs`、`revision::outline_text`、`PerfResult` 等 |
| R-07 | P3 | bundle identifier 以 `.app` 结尾 | `tauri build` 警告 `com.novelworkshop.app` | 改为 `com.novelworkshop.desktop`（需评估升级路径） |
| R-08 | P3 | 缺少 UI/E2E 测试与 store 动作测试 | 当前仅 Rust 单测 + vitest 纯函数测试 | 4.1 增加关键流程 E2E：访谈 → 卷规划 → 确认 → 生成章纲 |
| R-09 | P3 | 共享世界观无独立导入/导出文件 | 仅支持库内挂载/派生 | 视需求排入 4.2 |
| R-10 | P3 | 卷规划确认流程主要靠人工验证 | 单测覆盖占位编号，真实 API 覆盖解析；未覆盖 UI 串联 | 结合 R-08 补 E2E |

### 5.1 积极面

- **兼容性设计扎实**：新字段全部 serde 默认，旧 `story.json` 零迁移。
- **Prompt 单一来源**：整体生成与分区重生成复用同一批 `gen_*` 函数，降低分叉。
- **边界测试充分**：路径穿越、归档校验、备份、原子写、截断、取消令牌等均有单测。
- **可中断设计**：生成过程分卷落盘，取消/失败保留已完成部分。
- **真实 API 已验证**：不是只依赖 mock，卷规划链路端到端可用。

---

## 6. 发布检查单

- [x] 版本号统一为 4.0.0
- [x] 发布说明完成
- [x] Rust/前端测试、类型检查、生产构建通过
- [x] NSIS 安装包生成
- [x] 真实 API 卷规划验证通过
- [ ] 安装包内人工冒烟：故事圣经 → 三级大纲 → 卷规划确认 → 逐卷生成
- [ ] 决策 R-01 / R-02 的修复排期

---

## 7. 结论与建议

**验收结论**：M1/M2/M3 功能项全部落地，自动化门禁与真实 API 验证通过，4.0 具备发布条件。

**发布建议**：
1. 广泛分发前修复 **R-01**（占位章纲误成书），成本低、收益高。
2. **R-02**（密钥明文）进入 4.0.1 安全迭代。
3. 其余 P2/P3 项纳入 4.1 工程整理与技术债清理。

**4.1 建议主题**：数据正确性 + 安全加固 + 测试补位。
- P0：占位章纲拦截、密钥加密。
- P1：canon 注入改稿链路、关键流程 E2E。
- P2：合并命令注册列表、清理构建告警、共享世界观导入导出。
- P3：时间线视图、长书 UI 性能剖析。

---

## 8. 4.0.1 修复记录（R-01 ~ R-10）

| ID | 状态 | 修复内容 |
| --- | --- | --- |
| R-01 | 已修复 | `BlueprintChapter.placeholder` 标志；`validate_blueprint(_set)` 拒绝占位章纲；前端成书按钮禁用并提示；补单测与集成测试 |
| R-02 | 已修复 | `config.json` 的 `apiKey`（主/编辑/写作/封面）使用 Windows DPAPI 加密，格式 `dpapi:<base64>`；旧明文兼容并在保存时迁移；补加解密与落盘测试 |
| R-03 | 已修复 | 去除前后端固定占位文案耦合，统一以 `placeholder` 布尔字段判断；旧草稿读入时按旧文案回填 |
| R-04 | 已修复 | `revise_stage` / `rewrite_prompt` 增加 canon 参数并注入创作地图；更新流水线与改稿调用及测试 |
| R-05 | 已修复 | `main.rs` 新增 `app_handlers!` 宏，release/debug 共用命令清单，debug 仅追加 perf 命令 |
| R-06 | 已修复 | `perf` 模块按 `debug_assertions/test` 门控；`revision::outline_text` 仅测试编译；清理测试闭包未用参数 |
| R-07 | 已修复 | identifier 改为 `com.novelworkshop.desktop`；发布版启动迁移旧 `com.novelworkshop.app` 数据目录（只复制不删除），补迁移测试 |
| R-08 | 已修复 | 新增 store 动作测试（故事圣经 / 全书大纲 / 本卷大纲，mock `window.api`） |
| R-09 | 已修复 | 共享世界观独立导入/导出 JSON 包（`format: nw-world`）；导入重建全部 id；WorldView 增加按钮；补 Rust 往返测试 |
| R-10 | 已修复 | 新增「卷规划占位 → 禁止成书 → 替换章纲后可成书」集成测试 |

**4.0.1 门禁**：`cargo test` 328 passed / 1 ignored；`npm test` 110 passed；typecheck、build、tauri build 通过。详见 `docs/RELEASE-NOTES-v4.0.1.md`。


---

## 附录：关键文件

- 数据模型：`src-tauri/src/types.rs`
- 蓝图与卷规划：`src-tauri/src/inspiration.rs`
- 写作 Prompt：`src-tauri/src/prompt.rs`
- 流水线：`src-tauri/src/pipeline.rs`
- 全书审计：`src-tauri/src/audit.rs`
- 导出：`src-tauri/src/storage.rs`
- 命令注册：`src-tauri/src/main.rs`
- 状态与动作：`src/store.ts`
- 故事圣经：`src/components/StoryBibleView.tsx`
- 大纲与三级编辑：`src/components/OutlineView.tsx`
- 灵感与卷规划：`src/components/InspireView.tsx`
- 发布说明：`docs/RELEASE-NOTES-v4.0.md`
