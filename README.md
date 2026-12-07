<div align="center">
  <img src=".github/assets/novel-workshop-banner.svg" alt="小说工坊 · 把灵感，写成长篇" width="100%" />

  <br />

  <a href="https://github.com/Un-ivi/novel-workshop/releases/latest">
    <img src="https://img.shields.io/github/v/release/Un-ivi/novel-workshop?style=flat-square&label=Release&color=7C74E8" alt="Latest release" />
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-30334B?style=flat-square&logo=windows&logoColor=white" alt="Windows 10 / 11" />
  <img src="https://img.shields.io/badge/Android-7.0%2B-30334B?style=flat-square&logo=android&logoColor=white" alt="Android 7.0+" />
  <img src="https://img.shields.io/badge/Built%20with-Tauri%202-30334B?style=flat-square&logo=tauri&logoColor=white" alt="Built with Tauri 2" />

  <br /><br />

  <strong>不是只生成一段文字，而是陪你把一个想法写成一本书。</strong>

  <p>
    从灵感访谈、多卷蓝图到逐章写作、记忆维护与全书改稿，<br />
    为真正想写长篇小说的人，提供一条完整、可控的创作链路。
  </p>

  <p>
    <a href="https://github.com/Un-ivi/novel-workshop/releases/latest"><strong>下载最新正式版</strong></a>
    ·
    <a href="#从一个想法到一部长篇">探索功能</a>
    ·
    <a href="https://github.com/Un-ivi/novel-workshop/issues">反馈问题</a>
  </p>
</div>

<br />

## 从一个想法，到一部长篇

<div align="center">
  <strong>灵感访谈 → 故事种子 → 多卷蓝图 → 三级大纲 → 逐章写作 → 记忆维护 → 全书审计 → 导出成书</strong>
</div>

<br />

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>01 · 把模糊想法理顺</h3>
      <p>通过灵感访谈追问题材、人物与冲突，逐步形成故事种子和多卷蓝图。不是直接生成一大段文字，而是先想清楚要写什么。</p>
    </td>
    <td width="33%" valign="top">
      <h3>02 · 让长篇有章可循</h3>
      <p>全书大纲、分卷大纲与章节细纲层层展开，配合故事圣经统一约束人物、世界观、主线和叙事基调。</p>
    </td>
    <td width="33%" valign="top">
      <h3>03 · 从第一章持续写下去</h3>
      <p>AI 续写、选区润色、卡文助手与写作流水线协同工作，支持流式生成、自动修订、取消任务与中断恢复。</p>
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h3>04 · 记住前文发生过什么</h3>
      <p>分层记忆自动维护人物状态、剧情档案、卷摘要与伏笔，支持单章刷新和缺失记忆批量补全，减少长篇后文“失忆”。</p>
    </td>
    <td width="33%" valign="top">
      <h3>05 · 写完后真正改得动</h3>
      <p>一致性审计、成稿体检、全书改稿指令、章节历史与差异对比，让修改不再意味着推倒重来。</p>
    </td>
    <td width="33%" valign="top">
      <h3>06 · 让作品真正离开编辑器</h3>
      <p>导出 TXT、EPUB、创作地图与整书归档，支持封面生成、自动备份和回收站，作品始终有路可退。</p>
    </td>
  </tr>
</table>

## 在你的设备上，继续同一个故事

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>Windows</h3>
      <p>完整桌面创作体验，适合长时间写作、全书管理与批量改稿。敏感密钥使用 Windows DPAPI 加密保存。</p>
    </td>
    <td width="33%" valign="top">
      <h3>Android</h3>
      <p>手机与平板自适应布局，保留专业模式、AI 写作和记忆维护。通过系统 SAF 导入导出，密钥由 Android Keystore 保护。</p>
    </td>
    <td width="33%" valign="top">
      <h3>WebDAV 同步</h3>
      <p>支持坚果云、Nextcloud 与 Alist。启动、关书与 Windows 退出时双向同步，保存后防抖上传；冲突时保留副本，不静默丢稿。</p>
    </td>
  </tr>
</table>

> **本地优先，不代表封闭。** 书稿默认保存在本机；只有你主动使用的模型服务和 WebDAV 会联网。同步使用你自己的存储，不需要注册小说工坊账号。

## 下载与安装

<div align="center">
  <a href="https://github.com/Un-ivi/novel-workshop/releases/latest">
    <img src="https://img.shields.io/badge/下载小说工坊-v4.4.0-756DE0?style=for-the-badge" alt="下载小说工坊 v4.4.0" />
  </a>
</div>

<br />

| 平台 | 适用设备 | 安装包 |
| --- | --- | --- |
| Windows | Windows 10 / 11，x64 | [下载 NSIS 安装包](https://github.com/Un-ivi/novel-workshop/releases/latest) |
| Android | Android 7.0 及以上，ARM64 | [下载签名 APK](https://github.com/Un-ivi/novel-workshop/releases/latest) |

<details>
  <summary><strong>安装前请查看</strong></summary>
  <br />

  - Windows 安装包暂未做代码签名。如 SmartScreen 提示，请确认发布仓库后选择“更多信息 → 仍要运行”。
  - Android 正式版与调试版签名不同，不能直接覆盖安装。切换前请先完成 WebDAV 同步或整书备份。
  - 使用局域网 HTTP WebDAV 时，请仅在可信网络中连接；公网服务建议使用 HTTPS。
</details>

## 你的书稿，始终由你掌握

- **本地存储**：书籍、章节、设定与配置保存在设备本地，采用原子写入与备份机制。
- **密钥保护**：Windows 使用 DPAPI，Android 使用系统 Keystore，不明文展示 API Key 与 WebDAV 密码。
- **同步兜底**：覆盖本地前自动快照，两端同时修改会生成“同步冲突副本”；删除暂不传播。
- **模型可选**：兼容 OpenAI 风格接口，可分别配置主模型、编辑模型、写作模型与封面模型。

## 技术栈

<div align="center">
  <strong>Tauri 2 · React 18 · TypeScript · Rust · Zustand · Tailwind CSS 4</strong>
  <br />
  <sub>同一套核心能力，服务 Windows 与 Android。</sub>
</div>

<details>
  <summary><strong>本地开发与构建</strong></summary>
  <br />

  **环境要求**

  - Node.js 18+
  - Rust stable 工具链
  - Windows 开发需安装 WebView2 与 MSVC C++ 生成工具

  **启动开发环境**

  ```bash
  npm install
  npm run tauri dev
  ```

  **构建与测试**

  ```bash
  npm run tauri build
  npm run typecheck
  npm test
  cd src-tauri && cargo test
  ```

  **主要目录**

  ```text
  src/                    前端页面、组件、状态管理与 Tauri API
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
