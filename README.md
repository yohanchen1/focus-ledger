<div align="center">

# Focus Ledger

**为 gogh 打造的本地专注日历与托盘伴侣**
**A local focus calendar & tray companion for gogh**

[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)](https://github.com/yohanchen1/focus-ledger/releases)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)

[简体中文](#-功能) · [English](#english) · [下载 / Download](https://github.com/yohanchen1/focus-ledger/releases)

</div>

---

## ✨ 功能

- **📅 自动同步 gogh 专注记录** — 只读解密本地存档，精确专注时段直接落上日历，幂等导入永不重复。
- **🏷️ 计时器名原样保留** — 正确解析 gogh 的字符计数前缀，中文预设名（数学 / 科研 / 弦…）不再截断。
- **🧠 三级本地分类** — 手动学习映射 → 本地 BGE 语义模型（可选）→ 关键词匹配；**未命名就是未命名，绝不强制识别**。
- **🔌 可选 LLM 引擎** — 任意 OpenAI 兼容接口（DeepSeek / OpenAI / Ollama），一键获取模型列表与余额，分类结果本地记忆。
- **🗓️ 自绘日历** — 日 / 周 / 月 / 年视图，拖拽移动、拉伸、拆分、合并，5 分钟 / 1 分钟吸附。
- **🪟 完成悬浮卡** — gogh 计时结束自动弹出右上角卡片，快捷归项目、调时长、写备注。
- **🌅 本地壁纸毛玻璃** — 自选图片 / GIF，Rust 预烘焙模糊，空闲时零 GPU 滤镜开销。
- **📋 一键专注日报** — 复制为 Markdown，保留 gogh 计时名，粘贴给任何 AI。
- **🔒 纯本地** — SQLite 存储，无账号、无云端、无遥测；密钥只在你自己的机器上运行时派生。

## 🚀 快速开始

从 [Releases](https://github.com/yohanchen1/focus-ledger/releases) 下载 `Focus.Ledger_x.y.z_x64-setup.exe`，双击安装（per-user，无需管理员）。

从源码构建：

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --bundles nsis
```

要求：Node.js ≥ 22、pnpm、Rust MSVC 工具链、WebView2 运行时。

## 🧠 工作原理

- gogh 将专注数据加密保存在本地（AES-128-CBC）。Focus Ledger 在**你的机器上**从 gogh 自身的 `global-metadata.dat` 运行时派生解密密钥，派生结果仅缓存于本地档案（落盘已混淆）。
- 仓库只包含格式解析与解密算法——无游戏资源、无提取密钥、无破解补丁。
- 全程只读，绝不修改游戏存档。

## 🗺️ 路线图

- [x] 自动同步与本地分类
- [x] 双引擎（BGE + LLM）与接口探测
- [ ] 界面截图与演示动图（项目完善后补充）
- [ ] 更多语言 / 主题

## ⚠️ 免责声明

Focus Ledger 是非官方的开源社区工具，与 ambr, Inc. / gogh Japan 无关联、未获认可或赞助。它只读取你设备上的本地专注数据，不修改任何游戏文件。

## 📄 许可证

[MIT](LICENSE)

---

<div align="center">

## English

</div>

**Focus Ledger** is a local-first focus calendar and tray companion for **gogh (Focus with Your Avatar)**. It reads the focus sessions gogh writes on your own machine, places them on a calendar, classifies them into your projects, and exports a daily Markdown report. Everything stays in local SQLite — no account, no cloud, no telemetry.

### ✨ Features

- **📅 Automatic gogh sync** — read-only decryption of local saves; exact focus intervals land on the calendar, idempotent imports never duplicate.
- **🏷️ Authentic timer names** — gogh's character-counted length prefixes are parsed correctly, so Chinese preset names survive intact.
- **🧠 Three-tier local classification** — learned mapping → optional local BGE semantic model → keyword matching; **unnamed records stay unnamed, never force-classified**.
- **🔌 Optional LLM engine** — any OpenAI-compatible endpoint (DeepSeek / OpenAI / Ollama); one click fetches the model list and balance, results are remembered locally.
- **🗓️ Custom calendar** — day / week / month / year views, drag to move and resize, split and merge, 5- or 1-minute snapping.
- **🪟 Completion card** — a HUD pops up when a gogh timer ends: assign a project, trim minutes, add a note.
- **🌅 Local wallpaper** — pick any image or GIF; blur is pre-baked in Rust so the glass UI costs nothing at idle.
- **📋 One-click daily report** — Markdown to your clipboard, gogh timer names included.
- **🔒 Fully local** — SQLite storage; decryption keys are derived on your machine at runtime.

### 🚀 Quick start

Grab the installer from [Releases](https://github.com/yohanchen1/focus-ledger/releases), or build from source:

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --bundles nsis
```

Requires Node.js ≥ 22, pnpm, the Rust MSVC toolchain, and the WebView2 runtime.

### 🧠 How it works

- gogh encrypts its focus data locally (AES-128-CBC). Focus Ledger derives the per-file keys **on your machine** from gogh's own `global-metadata.dat` at runtime; discovered keys are cached inside your profile only (masked at rest).
- The repository ships format-parsing and decryption algorithms only — no game assets, no extracted keys, no cracks.
- Strictly read-only: gogh save files are never modified.

### ⚠️ Disclaimer

Focus Ledger is an unofficial, open-source community tool, not affiliated with, endorsed, or sponsored by ambr, Inc. or gogh Japan. It only reads local focus statistics on your own device and never modifies game files.

### 📄 License

[MIT](LICENSE)
