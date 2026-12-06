<div align="center">

# Focus Ledger

A local-first focus calendar, RPG companion & tray utility for **gogh (Focus with Your Avatar)**

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases/latest)
![License](https://img.shields.io/badge/license-Freeware-success)

**English** · [简体中文](./README.zh-CN.md) · [Download](https://github.com/yohanchen1/focus-ledger/releases/latest)

</div>

<p align="center">
  <img src="docs/screenshots/day.png" alt="Day view" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/week.png" alt="Week view" width="49%" />
  <img src="docs/screenshots/month.png" alt="Month view" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/models.png" alt="AI classification and persona study nudge settings" width="49%" />
  <img src="docs/screenshots/rpg.png" alt="RPG companions, Boss and Habitica sync settings" width="49%" />
</p>

> Screenshots use the built-in demo fixture (`?demo=1`) with original royalty-free illustration assets, containing no real user data.

## ✨ Features

- 📅 **Automatic gogh sync** — read-only parsing of local focus telemetry; exact focus intervals land on the calendar, and idempotent imports never duplicate.
- 🏷️ **Authentic timer names** — character-counted length prefixes are parsed accurately, keeping CJK and Unicode preset names intact.
- 🧠 **Three-tier local classification** — learned mapping → optional local BGE semantic model → keyword matching; unnamed records stay unnamed and are never force-classified.
- 🔌 **Optional LLM engine** — connect any OpenAI-compatible endpoint (DeepSeek / OpenAI / Ollama); one click fetches model lists and account balance, caching results locally.
- ⚔️ **Dual-mode RPG & Habitica sync** — map projects to Habitica **Daily / Habit / To-Do** contracts, or bind directly to your existing cloud tasks without duplicates:
  - **Standalone mode (L1):** built-in offline RPG progression with local XP, levels, HP, companions, and Boss milestones.
  - **Habitica Cloud mode (L2):** official Habitica API v3 sync, layered official avatar & party rendering, 4-pillar synced task board (Habits, Dailies with Checklists, To-Dos, Rewards), AI stat-allocation copilot, class skill casting, and an embedded Habitica side window with Google / Apple / password login.
- 💬 **Customizable AI Study Nudge & Auto-Start** — configure an AI persona (sharp-tongued, strict drillmaster, gentle senior, or custom prompt) that notices long idle gaps, reminds you when `gogh` hasn't been opened, and reports exact remaining minutes toward today's target contracts; includes registry-free Windows startup launch.
- 🗓️ **Custom calendar** — day / week / month / year views, drag to move and resize, split and merge blocks, `Ctrl+Z` undo, search & project filter, with 5- or 1-minute snapping.
- 🪟 **Completion card** — a lightweight HUD pops up when a focus timer ends: assign a project, trim minutes, add a note, and view instant RPG drop/damage feedback.
- 🌅 **Local wallpaper** — pick any local image or GIF; Gaussian blur is pre-baked in the backend to avoid continuous rendering overhead when idle.
- 📋 **Flexible focus reports** — one-click Markdown export for today's daily report, or freely choose any specific day, week, month, year, or custom date range.
- 🔒 **Local-first storage** — SQLite database with JSON/CSV backup & restore; no forced account, no telemetry; runtime format metadata is resolved locally on your own device.

## 🚀 Quick start

> **Updates:** `Settings → 备份与更新 → 检查更新` automatically checks for the newest release and installs it in place.

Download the latest installer (`.exe`) from [**Releases**](https://github.com/yohanchen1/focus-ledger/releases/latest) and choose an installation folder. Focus Ledger remembers that folder for future updates in a per-user config file without writing registry keys; a clean install defaults to `%LOCALAPPDATA%\FocusLedger`.

*Requires Windows 10/11 (x64) with the Microsoft Edge WebView2 runtime (pre-installed on modern Windows).*

## 🔒 Privacy, Network & Interoperability

- **Strictly read-only local interoperability** — Focus Ledger only observes focus statistics generated on your own device at runtime and never modifies or writes back to external save files.
- **Offline core & explicit network boundaries** — core focus tracking, calendar scheduling, local keyword/BGE classification, and L1 standalone RPG run completely offline. Network requests occur only when you:
  1. Check for updates or perform a one-time download of the local BGE model.
  2. Enable an optional remote LLM endpoint (which sends only the relevant timer/task context and your rules to your chosen provider).
  3. Enable optional Habitica Cloud sync (official avatar/pet art is loaded remotely from Habitica's CDN at runtime and is not bundled in the installer).
- **Auditable Habitica API integration** — when Habitica sync is enabled, your API Token is encrypted inside the native Windows Credential Manager (`Keyring`); passwords are never stored. In compliance with Habitica API transparency guidelines, the complete network module interacting with Habitica API v3 is published in [`audit/habitica_bridge.rs`](./audit/habitica_bridge.rs) for public review.

## 🗺️ Roadmap

- [x] Automatic sync and three-tier local classification
- [x] Dual engines (BGE + LLM) with endpoint probing
- [x] Built-in demo mode with royalty-free wallpaper
- [x] Dual-mode RPG contracts, Habitica API v3 4-pillar sync & AI Copilot
- [x] Customizable AI persona study nudges & registry-free Windows auto-start
- [ ] More languages / themes

## 🙏 Acknowledgments

- **[gogh: Focus with Your Avatar](https://store.steampowered.com/app/3213850/gogh_Focus_with_Your_Avatar/)** — Special thanks to ambr, Inc. and gogh Japan for creating such a cozy focus companion experience that inspired this tool.
- **[origin-space/event-calendar](https://github.com/origin-space/event-calendar)** *(MIT)* — The cascaded overlap layout calculation in the day/week time grid was inspired by their clean calendar implementation.
- **[BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5)** *(MIT)* & **[Tauri](https://tauri.app/)** *(MIT / Apache-2.0)* — For powering offline semantic classification and the lightweight desktop runtime.
- **[Habitica](https://habitica.com/)** — For providing the open REST API v3 that powers gamified focus contracts (any referenced RPG pixel art assets remain the property of HabitRPG, Inc. under CC-BY-NC-SA 3.0).

## ⚠️ Disclaimer

Focus Ledger is an independent, unofficial desktop companion tool and is not affiliated with, endorsed, or sponsored by ambr, Inc., gogh Japan, or HabitRPG, Inc. (Habitica). It only reads local focus statistics on your own device and never modifies external application files.

## 📄 License

Copyright © 2026 Yohanchen1. All rights reserved.

Focus Ledger is provided free of charge **for personal use, study, and research purposes only** (Freeware). Commercial sale, paid installation services, unauthorized redistribution, repackaging, or reverse engineering of the binary installer is strictly prohibited without prior written permission.

The auditable Habitica API client module located in [`audit/habitica_bridge.rs`](./audit/habitica_bridge.rs) is made available for source review. Note that earlier versions (`<= v0.1.2`) were released under the MIT License; starting from `v0.1.3+`, binary releases are distributed under the Freeware terms above. Official Habitica artwork displayed remotely when linked belongs to Habitica (`CC-BY-NC-SA 3.0`).
