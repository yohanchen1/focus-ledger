<div align="center">

# Focus Ledger

A local-first focus calendar and tray companion for **gogh (Focus with Your Avatar)**

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-success)](./LICENSE)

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
  <img src="docs/screenshots/models.png" alt="Local BGE and optional LLM settings" width="100%" />
</p>

> The screenshots show a fictional student schedule from the built-in demo (`?demo=1`). The wallpaper is an AI-generated illustration of a study on a rainy night.

## ✨ Features

- 📅 **gogh sync** — Import focus sessions from local gogh records, preserve recorded timer names, and deduplicate repeated imports.
- 🧠 **Local classification** — Group sessions by project using learned mappings, an optional local BGE model, and keyword matching.
- 🔌 **Optional LLM** — Connect an OpenAI-compatible endpoint to classify sessions. Fetch its model list and, where supported, account balance.
- 🗓️ **Calendar** — Switch between day, week, month, and year. Move, resize, split, and merge blocks with 1- or 5-minute snapping.
- 🪟 **Completion card** — Review completed sessions, assign a project, adjust the duration, and add notes.
- 🌅 **Local wallpaper** — Choose an image or GIF. Wallpaper blur is precomputed for display.
- 📋 **Daily report** — Copy a Markdown summary with timer names, session details, and project totals.

## 🚀 Quick start

Download the Windows installer and choose an installation folder. Use **Settings → 检查更新** to check for updates. [Latest release](https://github.com/yohanchen1/focus-ledger/releases/latest)

Requires Windows 10 or 11 (x64) with Microsoft Edge WebView2 Runtime.

## 🔒 Privacy and network use

- Focus Ledger reads gogh focus records locally in read-only mode and stores its own calendar and projects in SQLite.
- The calendar, statistics, and local classification work offline once any enabled local model is present. Checking for updates, downloading the BGE model, and accessing a configured remote LLM endpoint require a network connection.
- When a remote LLM classifies a session, Focus Ledger sends the timer name when available, the start time, and the project IDs, names, and classification rules to the endpoint you configure.

## 🗺️ Roadmap

- [ ] Focus goals and milestone rewards
- [ ] More languages and themes

## ⚠️ Disclaimer

Focus Ledger is an independent, unofficial community companion and is not affiliated with, endorsed, or sponsored by ambr, Inc. or gogh Japan. It reads local focus statistics on your device and never modifies gogh files.

## 📄 License

[MIT](./LICENSE)
