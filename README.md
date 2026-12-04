# Focus Ledger

Focus Ledger is an offline Windows tray companion and calendar for **gogh (Focus with Your Avatar)**. It reads the focus sessions gogh writes on your own machine, places them on a local calendar, classifies them into your projects, and exports a daily report as Markdown. Everything stays in local SQLite — no account, no cloud, no telemetry.

> **Disclaimer:** Focus Ledger is an unofficial, open-source community companion tool and is not affiliated with, endorsed, or sponsored by ambr, Inc. or gogh Japan. It only reads local focus statistics on your own device and never modifies any game files.

## Getting started

1. Install Focus Ledger on Windows x64 and launch it. Select the clock icon in the notification area to open the calendar. Closing a window returns the app to the tray.
2. Press **Alt + Space** for the focus card that pops up when a gogh timer finishes. If Windows or another app has registered that key, Focus Ledger tries **Ctrl + Alt + G**. The tray menu also has **Log a focus session**.
3. Assign the session with **1** for **数学学习**, **2** for **AI 编程**, or **3** for **小说写作** (rename these to anything you like in Settings). Press **Enter** to save. Use left/right or the wheel to adjust one minute and up/down or Shift + wheel to adjust five minutes. When entering a duration yourself, **Keep unassigned** puts it in the pending list for later placement.

gogh's exact focus intervals and per-day totals sync onto the calendar automatically as gogh writes them — completed sessions appear as calendar blocks, not in a waiting queue. When gogh recorded the timer preset name (for example 数学), the block keeps that name as its title.

## Calendar and appearance

Drag a block to move it, resize it from its edge, or drag across empty time to create a block. Drag a pending session onto a slot to place it. Select a block to edit the project, timer name, or note, nudge it in time, split it, or merge it with a block that touches either end. Day / week / month / year views, five-minute or one-minute snapping, and editable project colors, names, emoji, keywords, and keyboard shortcuts all live in Settings.

Choose a local image or GIF in **Settings**. Focus Ledger copies the image into its own wallpaper folder and pre-blurs it in Rust, so the glass UI never filters per frame. Adjust blur from 0–40 px and glass opacity from 20–95%.

## Daily report

Click **复制专注日报** (copy daily report) in the day view header. The export uses local time, includes per-project totals, and keeps the gogh timer name whenever it adds information:

```markdown
# 2026-12-04 专注日报

**总专注时长**：2 小时 32 分钟（共 10 个时段）

## 时段明细
- 09:09–09:25 · 数学学习（gogh：数学） · 16 分钟
  备注：真题模考
- 20:03–21:43 · 小说写作（gogh：弦） · 1 小时 40 分钟

## 项目汇总
- 数学学习：26 分钟
- 小说写作：1 小时 46 分钟
```

Paste it anywhere — the report is just text on your clipboard.

## Automatic project assignment

Every named import is classified locally, in this order:

1. **Learned mapping** — a timer name you assigned by hand (card, editor, or settings) wins.
2. **Local semantic model** — optional, off by default. `BAAI/bge-small-zh-v1.5` runs in-process via FastEmbed; project names and keywords are embedded once and cached, and a named timer matches the closest project above a confidence floor and margin. The model (~95 MB) downloads in the background to `%APPDATA%\FocusLedger\models` the first time you enable it in Settings; keyword matching covers the wait and a failed download can be retried from the same switch.
3. **Optional LLM engine** — also off by default. Any OpenAI-compatible endpoint works (DeepSeek, OpenAI, a local Ollama); the engine only sees the timer name, the start time, and the classification rules you wrote for your projects. **获取模型与额度** fetches the endpoint's model list (click a chip to pick one; reasoning models get a 思考 badge) and, when the provider exposes it, the account balance. Classification results are remembered locally, so the same timer name is instant and offline next time.
4. **Keyword matching** — exact containment first, then word-boundary matching for short preset labels (`数学` matches the keyword `数学考研`; a mid-word hit such as `分类` inside `Graph分类` is rejected), then ordered-subsequence matching, which catches Chinese abbreviations (`线代` inside `线性代数`) without matching noise.

Unmatched named sessions, and every unnamed or `untitled` session, go to the default **其他** project — Focus Ledger never guesses a name that gogh did not record. The session's own preset name stays the record's title; the project only colors and groups it.

### gogh sometimes stores no timer name

Verified against real saves: some `StartPomodoroTimer` events carry a JSON argument with the preset name (`{"TimerName":"数学"}`), and some carry no argument at all — gogh simply did not record one. Unnamed records stay **未命名** and are never force-classified. Two ways to give them a project:

- **Assign once by hand** — set a project on any block and the same timer name is remembered for next time.
- **Time-of-day rules** (Settings → 时段兜底规则, off by default) — file unnamed records by the hour they started, e.g. 上午 → 数学学习 and 晚上 → 小说写作. Enabling a rule immediately re-files existing unnamed imports. These rules are opt-in precisely because they infer a project the record itself does not state.

## gogh and local storage

The app watches `%USERPROFILE%\AppData\LocalLow\gogh Japan\gogh` and syncs as gogh writes. Your database and copied wallpapers live under `%LOCALAPPDATA%\app.focusledger.desktop`.

Press **导入 gogh 历史** to place every exact session on the calendar with the timer preset name gogh recorded. Imports are keyed, so repeated syncs never duplicate a block, and later syncs fill in preset names for older imports when the activity log provides them.

## Build

Use Node.js 22 or newer, pnpm, the Rust MSVC toolchain, Windows SDK, and Microsoft Edge WebView2. Run from the project folder.

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
pnpm tauri build --bundles nsis
```

The installer builds under `src-tauri/target/release/bundle/nsis/`. Windows uses the WebView2 runtime to render the calendar.

### Troubleshooting

**Calendar buttons do not respond.** WebView2 suspends rendering and input for windows it believes are occluded. Window-magnifier tools (for example Magpie) clone windows and can trip that detection, so the app looks fine but clicks and keys are swallowed. Focus Ledger starts its WebView with occlusion detection disabled (`--disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding`); if buttons ever go dead again, check whether a screen-magnifier or overlay tool was started after the app.

## How gogh's focus data is read

gogh keeps its saves under `%USERPROFILE%\AppData\LocalLow\gogh Japan\gogh`. Each file is an AES-128-CBC blob: the first 16 bytes are the PBKDF2 salt, the next 16 are the IV, and the rest is ciphertext. The key is `PBKDF2-HMAC-SHA1(password, salt, 1000 iterations, 16 bytes)`.

Every save class uses its own password, and those passwords live inside the metadata of the copy of gogh installed on **your** machine. Focus Ledger derives them at runtime by parsing `global-metadata.dat` from your own gogh install, then caches the discovered keys locally (masked at rest) so the next launch skips the search. This repository contains only the parsing and decryption algorithms — no game assets, no keys, nothing extracted from the game.

Two files matter for the calendar:

- `SaveData/ActivityLogData.bin` holds timestamped events. `StartPomodoroTimer` paired with the following `StopPomodoroTimer` gives the exact interval of every completed focus session; the start event's JSON argument carries the timer preset name.
- `LocalCaches/FocusStatisticsCacheData.bin` holds per-day preset totals (one fixed 21-byte record per day and timer). Days that only appear here are shown as **day summaries** — they carry no start/end times, so they are never invented as timeline blocks.
- `SaveData/TimerPresetSaveData.bin` holds the player's own timer preset list; Focus Ledger reads it so one-tap naming offers exactly the presets you defined in gogh.

Note on string encodings: gogh's length prefixes count **UTF-8 characters, not bytes**, so a Chinese preset name spans more bytes than its prefix announces. The parsers here decode by character count for that reason.

## Legal & compliance notes

Focus Ledger reads save data that gogh encrypts locally. To respect that boundary, the tool **never ships any game-derived secret**: on first launch it derives the file passwords by parsing the metadata of the copy of gogh installed on **your own machine** (read-only), and caches them only inside your own profile. The repository therefore contains only format-handling algorithms — no game assets, no extracted keys, no artwork. The built-in background is a pure CSS gradient; use **Settings → Choose image** to pick your own gogh room screenshot as wallpaper.

Focus Ledger is read-only: it never writes to, repairs, or fabricates gogh save files.

## License

[MIT](LICENSE)
