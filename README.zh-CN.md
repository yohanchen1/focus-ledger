<div align="center">

# Focus Ledger

专为 **gogh (Focus with Your Avatar)** 打造的本地优先专注日历、RPG 激励与托盘伴侣

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases/latest)
![License](https://img.shields.io/badge/license-Freeware-success)

[English](./README.md) · **简体中文** · [立即下载](https://github.com/yohanchen1/focus-ledger/releases/latest)

</div>

<p align="center">
  <img src="docs/screenshots/day.png" alt="日视图" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/week.png" alt="周视图" width="49%" />
  <img src="docs/screenshots/month.png" alt="月视图" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/models.png" alt="AI 归类引擎与督学人设设置" width="49%" />
  <img src="docs/screenshots/rpg.png" alt="RPG 伴侣、Boss 与 Habitica 联动设置" width="49%" />
</p>

> 界面截图使用内置演示数据（`?demo=1`）及无版权限制的原创演示插画生成，不包含任何真实个人数据。

## ✨ 功能特性

- 📅 **gogh 自动同步** — 只读解析本机专注统计记录；精确的时间区间自动落入日历，幂等导入绝不重复。
- 🏷️ **原生计时器名称保留** — 精准解析字符长度前缀，中文与多语言预设名称完整还原不乱码。
- 🧠 **三级本地智能归类** — 历史习惯记忆 → 可选本地 BGE 语义向量模型 → 关键词规则匹配；未命名记录保持留白，绝不强行乱归类。
- 🔌 **可选大模型引擎** — 支持接入任意 OpenAI 兼容接口（DeepSeek / OpenAI / Ollama）；一键拉取模型列表与余额，结果本地持久化记忆。
- ⚔️ **双模式 RPG 契约与 Habitica 官方深度联动** — 将专注项目映射为 Habitica **日常 / 习惯 / 待办**契约，并支持直接关联你已有的云端任务：
  - **L1 纯本地单机模式**：零账号依赖，内置本地经验、等级、HP 血条、本地伴侣解锁与单机 Boss 讨伐计算。
  - **L2 Habitica 云端同步模式**：官方 API v3 双向同步，完整透传官方像素穿搭立绘与小队队友，内置四栏同步任务板（习惯、含子清单日常、待办、金币奖励）、AI 属性加点军师、职业技能施法台与内嵌官网登录窗（支持 Google / Apple / 邮箱登录）。
- 💬 **AI 督学人设弹窗与无注册表开机自启** — 可自定义 AI 督学人设（毒舌嘲讽、魔鬼教官、温柔学姐或自定义提示词），察觉久未学习、检测到 `gogh` 长时间未启动或距离今日目标契约仍有缺口时弹出置顶督学卡；支持在设置中一键开关开机自启（基于用户启动目录快捷方式，不写注册表）。
- 🗓️ **全功能自定义日历** — 支持日 / 周 / 月 / 年视图，拖拽平移与缩放、时间块拆分与合并、`Ctrl+Z` 撤销、搜索与项目筛选，支持 5 分钟或 1 分钟粒度吸附。
- 🪟 **专注完成快捷卡片** — 计时结束自动弹出轻量悬浮卡：一键指定归属项目、裁剪有效时长、补充备注，并即时展示 RPG 伤害与掉落战报。
- 🌅 **本地动态与静态壁纸** — 支持自选本地图片或 GIF；高斯模糊在底层预先烘焙处理，避免界面空闲时持续消耗渲染算力。
- 📋 **自由选期专注报告** — 默认一键复制当日专注日报，下拉可不切换主日历、任意选择日报 / 周报 / 月报 / 年报或自定义起止日期生成 Markdown 总结。
- 🔒 **本地优先存储** — 基于本地 SQLite 数据库，支持 JSON/CSV 备份恢复；无强制账号要求、无后台遥测，所有格式元数据均在您的设备本地运行时解析。

## 🚀 快速开始

> **应用内更新**：打开 `设置 → 备份与更新 → 检查更新` 即可自动检测最新版本并原地覆盖升级。

前往 [**Releases**](https://github.com/yohanchen1/focus-ledger/releases/latest) 下载最新的 `.exe` 安装包并选择安装目录。Focus Ledger 会通过单用户配置文件记住您的安装路径以便后续无缝更新，不写入系统注册表；全新安装默认位于 `%LOCALAPPDATA%\FocusLedger`。

*运行环境：Windows 10/11 (x64) 及 WebView2 运行时（现代 Windows 系统均已内置）。*

## 🔒 隐私、联网边界与透明审计

- **严格只读的本地互操作** — Focus Ledger 仅在运行时只读观测您个人设备上产生的专注时间统计数据，绝不写入、修改或覆盖任何外部原始存档文件。
- **核心离线与明确的联网边界** — 专注同步、日历排期、本地分类以及 L1 单机 RPG 完全离线运行。软件仅在以下由您主动触发的场景下发起网络请求：
  1. 检查更新或首次下载本地 BGE 向量模型；
  2. 主动启用可选的远程 LLM 接口（启用后仅将待归类记录、督学进度摘要或任务匹配上下文发送至您自行配置的接口服务商）；
  3. 主动绑定可选的 Habitica 官方账号同步（公式角色穿搭与宠物图仅在联网展示时从官方 CDN 动态加载，安装包内不打包任何第三方精灵图素材）。
- **Habitica 接口安全与代码可审计** — 启用 Habitica 联动时，您的 API 凭证仅加密存储于 Windows 原生系统凭据管理器（`Keyring`）中，软件绝不保存明文密码。为遵循 Habitica 官方 API 透明性规范，所有与 Habitica API v3 交互的网络请求源码均已完整公开于本仓库 [`audit/habitica_bridge.rs`](./audit/habitica_bridge.rs) 供公开审查。

## 🗺️ 开发计划

- [x] 本地专注记录自动同步与三级分类
- [x] 双引擎支持（本地 BGE + 可选 LLM）与端点探测
- [x] 内置演示模式与无版权风险壁纸替换
- [x] 双模式 RPG 契约、Habitica 四栏任务同步与 AI 冒险军师
- [x] AI 督学人设弹窗与无注册表开机自启
- [ ] 更多语言与主题定制

## 🙏 致谢

- **[gogh: Focus with Your Avatar](https://store.steampowered.com/app/3213850/gogh_Focus_with_Your_Avatar/)** — 感谢 ambr, Inc. 与 gogh Japan 打造了如此治愈的专注陪伴体验，这也是 Focus Ledger 诞生的初衷。
- **[origin-space/event-calendar](https://github.com/origin-space/event-calendar)** *(MIT)* — 日/周视图中重叠时间块的阶梯叠层布局算法参考了该项目的优秀设计。
- **[BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5)** *(MIT)* & **[Tauri](https://tauri.app/)** *(MIT / Apache-2.0)* — 为本地离线语义分类与轻量桌面跨端底座提供支持。
- **[Habitica](https://habitica.com/)** — 感谢开放标准的 REST API v3 使专注时长游戏化联动成为可能（相关 RPG 像素美术资产若涉及均遵循 CC-BY-NC-SA 3.0 协议归 HabitRPG, Inc. 所有）。

## ⚠️ 免责声明

Focus Ledger 是独立开发的非官方桌面伴侣工具，与 ambr, Inc.、gogh Japan 及 HabitRPG, Inc. (Habitica) 无任何隶属、合作或官方背书关系。本软件仅在用户本机以只读方式统计专注时长，绝不修改任何外部程序文件。

## 📄 软件许可

Copyright © 2026 Yohanchen1. All rights reserved.

本软件为免费软件（**Freeware**），**仅供个人学习、时间管理与研究使用**。未经作者书面许可，严禁将本软件用于任何商业售卖、付费代装、未授权二次分发、重新打包或逆向修改。

位于 [`audit/habitica_bridge.rs`](./audit/habitica_bridge.rs) 的 Habitica 接口通信模块源码公开供透明性审查。注：早期历史版本（`<= v0.1.2`）基于 MIT 许可发布；自 `v0.1.3+` 起，所有二进制发行版均适用上述 Freeware 免费软件许可条款。联网展示的 Habitica 官方像素素材版权归属 Habitica（`CC-BY-NC-SA 3.0`）。
