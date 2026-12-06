# 小说工坊 · Novel Workshop

> 本地优先的 AI 长篇小说创作工作台 —— Tauri 2 + React + Rust

从一句模糊想法到可连载的长篇：灵感访谈、多卷蓝图、三级大纲、逐章生成、全书审计与改稿，覆盖创作全流程。书稿与配置保存在本机，不经过第三方服务器（模型请求除外）。

## 功能特性

- **灵感模式**：访谈澄清 → 生成多卷蓝图 → 卷规划确认 → 逐卷生成章细纲 → 一键成书；占位章纲会被拦截，避免误创建正式书。
- **三级大纲与故事圣经**：全书大纲、分卷大纲、章纲；故事圣经统一约束人物、世界观与主线。
- **写作流水线**：计划 → 初稿 → 毒舌审稿 → 自动修订；支持取消、分卷落盘与中断恢复。
- **跨卷一致性**：创作地图（故事圣经 + 大纲）注入写作、审计与改稿链路；支持导出创作地图 Markdown。
- **全书审计与改稿**：一致性检查、全书改稿指令、章节历史与差异对比。
- **世界观与设定**：设定卡、世界观库共享 / 派生 / 同步，支持独立 JSON 导入导出。
- **素材与风格**：拆书分析生成风格卡、伏笔管理、人物状态机、分层记忆。
- **书架与统计**：多书管理、写作统计、每日目标、用量与成本预算。
- **导出与备份**：TXT、EPUB、创作地图；整书备份 / 导入归档；封面生成。
- **安全**：Windows 下 API Key 使用 DPAPI 加密保存，旧明文自动迁移。

## 技术栈

| 层 | 技术 |
| --- | --- |
| 前端 | React 18、TypeScript、Vite、Zustand、Tailwind CSS 4 |
| 后端 | Rust、Tauri 2、Tokio、Reqwest（rustls）、serde |
| 存储 | 本地 JSON / 文件目录，原子写与备份 |
| 测试 | Vitest（前端）、Rust 内置测试（后端） |

模型侧兼容 OpenAI 风格接口，已验证 DeepSeek `deepseek-chat`；可在设置中配置主模型、编辑模型、写作模型与封面模型。

## 目录结构

```text
src/                    前端：页面组件、状态管理、Tauri API 封装
src-tauri/src/          Rust 后端：LLM、流水线、存储、审计、改稿、世界观等
src-tauri/tauri.conf.json
docs/                   产品、架构、发布与审查文档
tools/                  开发与诊断脚本
```

## 环境要求

- Node.js 18+
- Rust（stable 工具链）
- Windows 10/11，安装 WebView2 与 MSVC C++ 生成工具（Tauri 2 前置）

## 开发运行

```bash
npm install
npm run tauri dev
```

仅调试前端：`npm run dev`。

## 构建安装包

```bash
npm run tauri build
```

NSIS 安装包输出到 `src-tauri/target/release/bundle/nsis/`。

## 测试与校验

```bash
npm run typecheck
npm test
cd src-tauri && cargo test
```

## 数据与安全

- 发布版数据目录：`%APPDATA%\com.novelworkshop.desktop`
- 从旧版 `com.novelworkshop.app` 升级时，首次启动自动复制旧数据到新目录（旧目录保留）。
- `config.json` 中的 API Key 以 `dpapi:<base64>` 形式加密存储；旧明文在下次保存时自动迁移。
- 换机导入归档时，DPAPI 密文无法解密，需要重新填写 API Key（书稿内容不受影响）。

## 文档

- [4.0 发布说明](docs/RELEASE-NOTES-v4.0.md)
- [4.0.1 发布说明](docs/RELEASE-NOTES-v4.0.1.md)
- [4.1.0 发布说明](docs/RELEASE-NOTES-v4.1.0.md)
- [4.0 阶段审查报告](docs/STAGE-REVIEW-v4.0.md)

## 许可证

当前未指定开源许可证，默认保留所有权利。如需开源分发，请补充 `LICENSE`。
