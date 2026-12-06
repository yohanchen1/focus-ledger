<div align="center">

# Focus Ledger

为 **gogh (Focus with Your Avatar)** 打造的本地专注日历与托盘伴侣

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-success)](./LICENSE)

[English](./README.md) · **简体中文** · [下载安装包](https://github.com/yohanchen1/focus-ledger/releases/latest)

</div>

<p align="center">
  <img src="docs/screenshots/day.png" alt="日视图" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/week.png" alt="周视图" width="49%" />
  <img src="docs/screenshots/month.png" alt="月视图" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/models.png" alt="本地 BGE 与可选 LLM 设置" width="100%" />
</p>

> 截图使用内置演示模式（`?demo=1`）中的虚构学生日程。壁纸为 AI 生成的「雨夜窗边的温暖书房」。

## ✨ 功能

- 📅 **gogh 同步** — 从本机记录导入专注时段，保留已记录的计时器名称，并对重复导入去重。
- 🧠 **本地归类** — 使用已学习的映射、可选的本地 BGE 模型和关键词，将专注时段归入项目。
- 🔌 **可选 LLM** — 可接入 OpenAI 兼容接口辅助归类，获取模型列表和服务商提供的账户余额。
- 🗓️ **日历** — 支持日、周、月和年视图，可拖拽移动、拉伸、拆分和合并时段，支持 1 或 5 分钟吸附。
- 🪟 **完成卡片** — 查看已完成的时段，调整项目和时长，补充备注。
- 🌅 **本地壁纸** — 可选本地图片或 GIF，模糊效果提前处理。
- 📋 **专注日报** — 一键复制 Markdown 日报，包含时段明细、计时器名称和项目汇总。

## 🚀 快速开始

下载 Windows 安装包并选择安装目录。之后可通过 **设置 → 检查更新** 获取新版。[最新发布](https://github.com/yohanchen1/focus-ledger/releases/latest)

适用于 Windows 10 或 11（x64），需安装 Microsoft Edge WebView2 运行时。

## 🔒 隐私与联网

- Focus Ledger 以只读方式访问本机 gogh 专注记录，自己的日历和项目数据保存在本地 SQLite 中。
- 日历和统计可离线使用。已下载所需模型后，本地归类也可离线运行。检查更新、下载 BGE 模型和访问已配置的远程 LLM 接口需要联网。
- 使用远程 LLM 归类时，Focus Ledger 会向你配置的接口发送计时器名称（如有）、开始时间、项目 ID、项目名称和归类规则。

## 🗺️ 开发计划

- [ ] 专注目标和里程碑奖励
- [ ] 更多语言与主题

## ⚠️ 免责声明

Focus Ledger 是独立开发的非官方社区工具，与 ambr, Inc. 及 gogh Japan 无隶属、认可或赞助关系。它以只读方式访问你设备上的专注统计，绝不修改 gogh 文件。

## 📄 许可证

[MIT](./LICENSE)
