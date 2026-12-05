<div align="center">

# Focus Ledger

**为 gogh 打造的本地专注日历与托盘伴侣**

[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)](https://github.com/yohanchen1/focus-ledger/releases)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)

[English](README.md) · **简体中文** · [下载安装包](https://github.com/yohanchen1/focus-ledger/releases)

</div>

<p align="center">
  <img src="docs/screenshots/day.png" alt="日视图" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/week.png" width="49%" />
  <img src="docs/screenshots/month.png" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/models.png" width="100%" />
</p>

> 截图使用内置演示数据（`?demo=1`）：一个普通学生的整月日程，项目类型均为通用示例，不含任何真实用户内容。演示壁纸：[wallhaven 6l7d6q](https://wallhaven.cc/w/6l7d6q)，版权归原作者所有，仅作演示用途。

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

**自动更新**：设置 → 检查更新 一键升级到最新版本。


从 [Releases](https://github.com/yohanchen1/focus-ledger/releases) 下载 `FocusLedger_x.y.z_x64-setup.exe`，安装时可选目录；所选路径会记在用户目录文件中，供以后重装和自动更新使用，不写注册表。首次安装默认 `%LOCALAPPDATA%\FocusLedger`；从旧版第一次自动更新时会让你确认一次安装目录。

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
- [x] 演示数据截图
- [ ] 更多语言 / 主题

## ⚠️ 免责声明

Focus Ledger 是非官方的开源社区工具，与 ambr, Inc. / gogh Japan 无关联、未获认可或赞助。它只读取你设备上的本地专注数据，不修改任何游戏文件。

## 📄 许可证

[MIT](LICENSE)
