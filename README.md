<div align="center">
  <picture>
    <source media="(max-width: 600px)" srcset=".github/assets/novel-workshop-banner-mobile.svg" />
    <img src=".github/assets/novel-workshop-banner.svg" alt="小说工坊 · 把灵感，写成长篇" width="100%" />
  </picture>

  <br />

  <a href="https://github.com/Un-ivi/novel-workshop/releases/latest">
    <img src="https://img.shields.io/github/v/release/Un-ivi/novel-workshop?style=flat-square&label=Release&color=7C74E8" alt="Latest release" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20·%20GPUI-30334B?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 / 11 · GPUI" />
  <img src="https://img.shields.io/badge/Android-7.0%2B-30334B?style=flat-square&logo=android&logoColor=white" alt="Android 7.0+" />
  <img src="https://img.shields.io/badge/Built%20with-Tauri%202%20%2B%20GPUI-30334B?style=flat-square&logo=tauri&logoColor=white" alt="Built with Tauri 2 + GPUI" />

  <br /><br />

  <h3>不是只生成一段文字，<br />而是陪你把一个想法写成一本书。</h3>

  <p>
    从灵感访谈、多卷蓝图到逐章写作、记忆维护与全书改稿，<br />
    为真正想写长篇小说的人，提供一条完整、可控的创作链路。
  </p>

  <p>
    <a href="https://github.com/Un-ivi/novel-workshop/releases/latest">
      <img src="https://img.shields.io/badge/下载小说工坊-v4.7.14-6558D9?style=for-the-badge" alt="下载小说工坊 v4.7.14" />
    </a>
    <a href="#-从一个想法到一部长篇">
      <img src="https://img.shields.io/badge/探索功能-30334B?style=for-the-badge" alt="探索功能" />
    </a>
    <a href="https://github.com/Un-ivi/novel-workshop/issues">
      <img src="https://img.shields.io/badge/反馈问题-30334B?style=for-the-badge" alt="反馈问题" />
    </a>
  </p>
</div>

<br />

## ✨ 4.7.14 新变化

- **更新与悬浮窗修复**：应用内检查更新改用系统证书库，修复 HTTPS 证书校验失败；AI 助手悬浮面板可拖出窗口边缘，不遮挡正文。
- **Windows 版全新视觉**：PC 端升级为 Rust + GPUI 原生渲染，带来玻璃侧栏、时段问候书架、24 小时时光星盘与看板娘、可拖动悬浮 AI 助手面板与自动更新。
- **Android 版同步新版设计语言**：统一暮光色板、玻璃侧栏、书架星盘与看板娘、悬浮底部导航，并优化书籍分析页排版。
- **体验修复**：安装完成后自动启动并置前、深色模式原生标题栏、AI 面板点击穿透、退出同步等待收紧至 0.8 秒。

<br />

## 🗺️ 从一个想法，到一部长篇

<div align="center">
  <sub>灵感访谈</sub> → <sub>故事种子</sub> → <sub>多卷蓝图</sub> → <sub>三级大纲</sub> → <sub>逐章写作</sub> → <sub>记忆维护</sub> → <sub>全书审计</sub> → <sub>导出成书</sub>
</div>

<br />

| | 能力 | 说明 |
| :-: | :--- | :--- |
| 💡 | **把模糊想法理顺** | 灵感访谈追问题材、人物与冲突，逐步沉淀为故事种子和多卷蓝图——先想清楚写什么。 |
| 🗂️ | **让长篇有章可循** | 全书大纲、分卷大纲与章节细纲层层展开，故事圣经统一约束人物、世界观与叙事基调。 |
| ✍️ | **从第一章持续写下去** | AI 续写、选区润色、卡文助手与写作流水线协同，支持流式生成、自动修订、任务取消与中断恢复。 |
| 🧠 | **记住前文发生过什么** | 分层记忆自动维护人物状态、剧情档案、卷摘要与伏笔，支持单章刷新与缺失记忆批量补全。 |
| 🔍 | **写完后真正改得动** | 一致性审计、成稿体检、全书改稿指令、章节历史与差异对比，让修改不再推倒重来。 |
| 📚 | **让作品真正离开编辑器** | 导出 TXT、EPUB、创作地图与整书归档，支持封面生成、自动备份与回收站。 |

<br />

## 📦 下载与安装

| 平台 | 要求 | 最新版本 | 文件 |
| :--- | :--- | :--- | :--- |
| **Windows** | Windows 10 / 11，x64 | `v4.7.14` | [下载安装程序](https://github.com/Un-ivi/novel-workshop/releases/latest)（`nw-4.7.14-windows-x64.exe`） |
| **Android** | Android 7.0+，ARM64 | `v4.7.14` | [下载签名 APK](https://github.com/Un-ivi/novel-workshop/releases/latest)（`nw-4.7.14-android-arm64.apk`） |

<details>
  <summary><strong>安装前请查看</strong></summary>
  <br />

  - Windows 安装包暂未做代码签名。如 SmartScreen 提示，请确认发布仓库后选择“更多信息 → 仍要运行”。
  - Android 包使用发布密钥签名，可覆盖安装旧版；如曾安装调试版需先卸载（切换前请完成 WebDAV 同步或整书备份）。
  - 使用局域网 HTTP WebDAV 时，请仅在可信网络中连接；公网服务建议使用 HTTPS。
  - Windows 4.7.14 起支持应用内自动更新，设置页「版本与更新」也可手动检查。
</details>

<br />

## 📱 在你的设备上，继续同一个故事

| 平台 | 体验 |
| :--- | :--- |
| **Windows · GPUI 原生版** | 原生窗口与流畅渲染，适合长时间写作、全书管理与批量改稿；敏感密钥使用 Windows DPAPI 加密保存。 |
| **Android · Tauri 版** | 手机与平板自适应布局，保留专业模式、AI 写作与记忆维护；系统 SAF 导入导出，密钥由 Android Keystore 保护。 |
| **WebDAV 同步** | 支持坚果云、Nextcloud 与 Alist。启动、关书与退出时双向同步，保存后防抖上传；冲突时保留副本，不静默丢稿。 |

> **本地优先，不代表封闭。** 书稿默认保存在本机；只有你主动使用的模型服务和 WebDAV 会联网。同步使用你自己的存储，不需要注册小说工坊账号。

<br />

## 🔒 你的书稿，始终由你掌握

- **本地存储**：书籍、章节、设定与配置保存在设备本地，采用原子写入与备份机制。
- **密钥保护**：Windows 使用 DPAPI，Android 使用系统 Keystore，不明文展示 API Key 与 WebDAV 密码。
- **同步兜底**：覆盖本地前自动快照，两端同时修改会生成“同步冲突副本”；删除暂不传播。
- **模型可选**：兼容 OpenAI 风格接口，可分别配置主模型、编辑模型、写作模型与封面模型。

<br />

## 🧱 技术栈

| 端 | 技术 |
| :--- | :--- |
| **Windows（PC 原生版）** | Rust · GPUI · GPUI Component · 原生 Win32 标题栏 / 托盘 |
| **Android** | Tauri 2 · React 18 · TypeScript · Rust · Zustand · Tailwind CSS 4 |

<details>
  <summary><strong>本地开发与构建</strong></summary>
  <br />

  **环境要求**

  - Node.js 18+
  - Rust stable 工具链
  - Windows：WebView2（旧 Tauri 界面）、MSVC C++ 生成工具
  - Android：Android SDK / NDK、JDK 17

  **构建 Windows（GPUI 原生版）**

  ```bat
  cd src-gpui
  build.bat check
  build.bat test
  build.bat build --release
  ```

  **构建 Android（Tauri）**

  ```bash
  npm install
  npm run typecheck
  npm test
  npx tauri android build --apk --target aarch64
  ```

  **主要目录**

  ```text
  src-gpui/               Windows 原生版（Rust + GPUI）
  src/                    Tauri 前端页面、组件、状态管理与 API
  src-tauri/src/          Rust 后端、存储、LLM、同步与创作流水线
  src-tauri/gen/android/  Android 工程
  docs/                   产品、架构与历史发布文档
  tools/                  开发与诊断脚本
  ```
</details>

<details>
  <summary><strong>数据目录与旧版迁移</strong></summary>
  <br />

  - Windows 发布版数据目录：`%APPDATA%\com.novelworkshop.desktop`
  - 从旧版 `com.novelworkshop.app` 升级时，首次启动自动复制旧数据，旧目录保留。
  - 换机导入整书归档后，需要重新填写 API Key 和 WebDAV 密码；书稿内容不受影响。
</details>

<br />

<div align="center">
  <a href="https://github.com/Un-ivi/novel-workshop/releases">版本发布</a>
  ·
  <a href="https://github.com/Un-ivi/novel-workshop/issues">问题反馈</a>
  ·
  <a href="https://github.com/Un-ivi/novel-workshop">项目源码</a>
  <br /><br />
  <sub>小说工坊 · 让每一个值得写下的故事，都有机会成为长篇。</sub>
  <br />
  <sub>当前未指定开源许可证，默认保留所有权利。</sub>
</div>
