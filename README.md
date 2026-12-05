<div align="center">

# Focus Ledger

A local-first focus calendar & tray companion for **gogh (Focus with Your Avatar)**

[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)](https://github.com/yohanchen1/focus-ledger/releases)
[![Release](https://img.shields.io/github/v/release/yohanchen1/focus-ledger)](https://github.com/yohanchen1/focus-ledger/releases)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)

**English** · [简体中文](README.zh-CN.md) · [Download](https://github.com/yohanchen1/focus-ledger/releases)

</div>

<p align="center">
  <img src="docs/screenshots/day.png" alt="Day view" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/week.png" width="49%" />
  <img src="docs/screenshots/month.png" width="49%" />
</p>

<p align="center">
  <img src="docs/screenshots/models.png" width="100%" />
</p>

> Screenshots use the built-in demo data (`?demo=1`) — an ordinary student month with generic project types, no real user data. Demo wallpaper: [wallhaven 6l7d6q](https://wallhaven.cc/w/6l7d6q), artwork © its author, bundled for the demo only.

---

## ✨ Features

- **📅 Automatic gogh sync** — read-only decryption of local saves; exact focus intervals land on the calendar, idempotent imports never duplicate.
- **🏷️ Authentic timer names** — gogh's character-counted length prefixes are parsed correctly, so Chinese preset names survive intact.
- **🧠 Three-tier local classification** — learned mapping → optional local BGE semantic model → keyword matching; **unnamed records stay unnamed, never force-classified**.
- **🔌 Optional LLM engine** — any OpenAI-compatible endpoint (DeepSeek / OpenAI / Ollama); one click fetches the model list and balance, results are remembered locally.
- **🗓️ Custom calendar** — day / week / month / year views, drag to move and resize, split and merge, 5- or 1-minute snapping.
- **🪟 Completion card** — a HUD pops up when a gogh timer ends: assign a project, trim minutes, add a note.
- **🌅 Local wallpaper** — pick any image or GIF; blur is pre-baked in Rust so the glass UI costs nothing at idle.
- **📋 One-click daily report** — Markdown to your clipboard, gogh timer names included.
- **🔒 Fully local** — SQLite storage; no account, no cloud, no telemetry; decryption keys are derived on your machine at runtime.

## 🚀 Quick start

**Updates**: Settings → 检查更新 finds the newest release and installs it in place.


Grab the installer from [Releases](https://github.com/yohanchen1/focus-ledger/releases) and choose an install folder. Focus Ledger remembers that folder for future reinstalls and updates in a per-user file, without registry entries; a clean install defaults to `%LOCALAPPDATA%\FocusLedger`. Updating from an older build may ask for the folder once. You can also build from source:

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --bundles nsis
```

Requires Node.js ≥ 22, pnpm, the Rust MSVC toolchain, and the WebView2 runtime.

## 🧠 How it works

- gogh encrypts its focus data locally (AES-128-CBC). Focus Ledger derives the per-file keys **on your machine** from gogh's own `global-metadata.dat` at runtime; discovered keys are cached inside your profile only (masked at rest).
- The repository ships format-parsing and decryption algorithms only — no game assets, no extracted keys, no cracks.
- Strictly read-only: gogh save files are never modified.

## 🗺️ Roadmap

- [x] Automatic sync and local classification
- [x] Dual engines (BGE + LLM) with endpoint probing
- [x] Screenshots from the demo fixture
- [ ] More languages / themes

## ⚠️ Disclaimer

Focus Ledger is an unofficial, open-source community tool, not affiliated with, endorsed, or sponsored by ambr, Inc. or gogh Japan. It only reads local focus statistics on your own device and never modifies game files.

## 📄 License

[MIT](LICENSE)
