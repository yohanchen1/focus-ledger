use std::{path::PathBuf, sync::Mutex, time::Duration};

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::NewWindowResponse,
    window::{Effect, EffectsBuilder},
    App, AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::{
    classifier::{self, Project},
    decrypt::{FocusSession, TimerEntry},
    gogh::{self, Capture},
    ledger::{Block, Ledger, LedgerResult, Session, SourceLabel, MINUTE_MS},
    llm, nudge, rpg,
};

pub struct Desktop {
    pub ledger: Mutex<Ledger>,
    pub capture: Mutex<Capture>,
    pub model: classifier::Model,
    pub data_dir: PathBuf,
    pub wallpaper_dir: PathBuf,
    pub wallpaper_update: tauri::async_runtime::Mutex<()>,
    pub shortcut: String,
    pub completion_block_id: Mutex<Option<i64>>,
    pub rpg_sync_lock: Mutex<()>,
    pub last_rpg_reward: Mutex<Option<rpg::RpgRewardNotice>>,
    pub cloud_stats: Mutex<Option<rpg::cloud::CloudUserStats>>,
    pub party_quest: Mutex<Option<rpg::cloud::PartyQuestInfo>>,
    pub cloud_tasks: Mutex<Vec<rpg::cloud::CloudTask>>,
    pub latest_nudge: Mutex<Option<nudge::NudgePayload>>,
    pub nudge_snooze_until: Mutex<i64>,
    pub gogh_running: Mutex<bool>,
}

pub struct SyncReport {
    pub intervals: usize,
    pub daily_totals: usize,
    pub updated: bool,
    latest_insert: Option<(i64, i64)>,
}

impl Desktop {
    pub fn ledger(&self) -> LedgerResult<std::sync::MutexGuard<'_, Ledger>> {
        self.ledger.lock().map_err(|_| "The focus ledger is unavailable.".into())
    }

    fn record_session(&self, session: &Session<'_>, projects: &[Project]) -> LedgerResult<(Option<Block>, bool)> {
        let name = classifier::timer_name(session.label.name);
        // Bring an existing import up to date first. A name recovered by the corrected
        // parser may now identify a project; only a confident match moves the block, and
        // only while it still sits on the automatic fallback, so a project the user
        // picked by hand is never overwritten.
        let refreshed = {
            let mut ledger = self.ledger()?;
            ledger.refresh_imported_session(session)?
        };
        if let Some((block_id, name_filled, changed)) = refreshed {
            if name_filled {
                if let Some(id) = self.suggest(session, name, projects) {
                    let mut ledger = self.ledger()?;
                    ledger.refile_imported_block(block_id, id)?;
                }
            }
            return Ok((None, changed));
        }
        let needs_suggestion = {
            let ledger = self.ledger()?;
            name.is_some_and(|name| ledger.remembered_project(name).is_none()) || name.is_none()
        };
        let suggestion = if needs_suggestion {
            self.suggest(session, name, projects)
        } else {
            None
        };
        // A confident LLM answer for a named timer is worth remembering, so the same
        // name is instant and offline next time.
        if let (Some(id), Some(name)) = (suggestion, name) {
            let _ = self.ledger()?.remember_project(name, id);
        }
        Ok((self.ledger()?.import_session(session, suggestion)?, false))
    }

    /// BGE first, then the LLM for what the local model cannot settle.
    ///
    /// Unnamed sessions skip BGE entirely (there is no text to embed) and go straight to
    /// the LLM, whose prompt carries the user's time-of-day rules.
    fn suggest(&self, session: &Session<'_>, name: Option<&str>, projects: &[Project]) -> Option<i64> {
        if let Some(name) = name {
            if let Some(id) = self.model.suggest(name, projects) {
                return Some(id);
            }
        }
        let (enabled, base_url, api_key, model, rules) = {
            let ledger = self.ledger().ok()?;
            let preferences = ledger.preferences().ok()?;
            let rules = ledger.llm_projects().ok()?;
            (preferences.llm_enabled, preferences.llm_base_url, preferences.llm_api_key,
             preferences.llm_model, rules)
        };
        if !enabled {
            return None;
        }
        // An enabled toggle with no endpoint can only fail, and it would fail on every
        // session. Treat it as off so classification stays local and instant.
        if base_url.trim().is_empty() || model.trim().is_empty() {
            return None;
        }
        let rule_projects: Vec<llm::RuleProject> = rules
            .into_iter()
            .map(|(id, name, prompt)| llm::RuleProject { id, name, prompt })
            .collect();
        let start_local = chrono::DateTime::from_timestamp_millis(session.start_ms)
            .map(|time| time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        match llm::classify(&base_url, &api_key, &model, name, &start_local, &rule_projects) {
            Ok(answer) => answer,
            Err(detail) => {
                // Surface the reason once on the capture line instead of failing silently.
                if let Ok(mut capture) = self.capture.lock() {
                    if capture.detail != detail {
                        *capture = crate::gogh::Capture { state: "error".into(), detail };
                    }
                }
                None
            }
        }
    }

    pub fn sync_history(&self, sessions: &[FocusSession], entries: &[TimerEntry], presets: &[String]) -> LedgerResult<SyncReport> {
        let projects = self.ledger()?.classifier_projects()?;
        let mut report = SyncReport { intervals: 0, daily_totals: 0, updated: false, latest_insert: None };
        for source in sessions {
            if source.end_ms <= source.start_ms { continue; }
            let start_ms = source.start_ms.div_euclid(MINUTE_MS) * MINUTE_MS;
            let minutes = ((source.end_ms - source.start_ms) / MINUTE_MS).max(1);
            let key = format!("gogh-activity:{}:{}", source.raw_start_ms, source.raw_end_ms);
            let (inserted, updated) = self.record_session(&Session {
                key: &key,
                start_ms,
                end_ms: start_ms + minutes * MINUTE_MS,
                label: SourceLabel { name: source.preset.as_deref(), color: None },
            }, &projects)?;
            report.updated |= updated;
            if let Some(block) = inserted {
                report.intervals += 1;
                report.latest_insert = report.latest_insert.max(Some((source.end_ms, block.id)));
            }
        }
        let mut ledger = self.ledger()?;
        let batch: Vec<(i64, &str, i64)> = entries
            .iter()
            .map(|entry| (entry.day_ms, entry.preset.as_str(), entry.seconds))
            .collect();
        report.daily_totals = ledger.save_daily_totals_batch(&batch)?;
        if ledger.save_gogh_presets(presets)? {
            report.updated = true;
        }
        // The activity log omits timer names for some sessions (multiplayer rooms), but
        // the statistics cache still counts per-preset seconds per day — reconcile the
        // two ledgers to name what gogh's log left unnamed.
        if ledger.recover_names_from_daily_totals()? > 0 {
            report.updated = true;
        }
        Ok(report)
    }

    /// Re-runs remembered labels → BGE/keywords → LLM → time-of-day rules on every
    /// block currently sitting on the fallback/unassigned bucket inside `[start_ms, end_ms)`.
    pub fn reclassify_fallback_blocks(&self, start_ms: i64, end_ms: i64) -> LedgerResult<usize> {
        let (targets, projects, rules) = {
            let ledger = self.ledger()?;
            (
                ledger.fallback_blocks_in_range(start_ms, end_ms)?,
                ledger.classifier_projects()?,
                ledger.time_rules(),
            )
        };
        let mut updated = 0usize;
        for block in targets {
            let name = classifier::timer_name(block.source_name.as_deref());
            let mut chosen = name.and_then(|label| self.ledger().ok()?.remembered_project(label));
            if chosen.is_none() {
                let probe = Session {
                    key: "reclassify",
                    start_ms: block.start_ms,
                    end_ms: block.end_ms,
                    label: SourceLabel { name, color: None },
                };
                chosen = self.suggest(&probe, name, &projects);
            }
            if chosen.is_none() && name.is_none() {
                use chrono::Timelike;
                let hour = chrono::DateTime::from_timestamp_millis(block.start_ms)
                    .map(|dt| dt.with_timezone(&chrono::Local).hour())
                    .unwrap_or(12);
                chosen = rules.for_hour(hour);
            }
            if let Some(project_id) = chosen {
                if self.ledger()?.refile_fallback_block(block.id, project_id)? {
                    updated += 1;
                }
            }
        }
        Ok(updated)
    }
}

pub fn changed(app: &AppHandle) {
    let _ = app.emit("ledger-updated", ());
}

/// Runs RPG reconciliation in the background unless the completion HUD is still active
/// (so the user can finish trimming duration before cloud check-ins fire).
pub fn spawn_rpg_reconcile(app: &AppHandle, force: bool) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = handle.state::<Desktop>();
        if !force {
            let hud_active = state
                .completion_block_id
                .lock()
                .ok()
                .and_then(|id| *id)
                .is_some();
            if hud_active {
                return;
            }
        }
        if let Ok(Some(notice)) = rpg::reconcile(&state) {
            let _ = handle.emit("rpg-reward", &notice);
            changed(&handle);
        }
    });
}

/// Opens a compact mobile-proportioned (420x780) Habitica web window for equipment,
/// pets, and party boss battles. When `auto_bind` is true, watches the Habitica web
/// session after login and captures the user's own `apiId` + `apiToken` via a local
/// non-network navigation callback (never exposing Tauri IPC to the external origin).
pub fn open_habitica_window(app: &AppHandle, auto_bind: bool) -> LedgerResult<()> {
    if let Some(existing) = app.get_webview_window("habitica") {
        if !auto_bind {
            let _ = existing.unminimize();
            existing.show().map_err(|error| error.to_string())?;
            existing.set_focus().map_err(|error| error.to_string())?;
            return Ok(());
        }
        let _ = existing.close();
    }
    let target_url = if auto_bind {
        "https://habitica.com/login"
    } else {
        "https://habitica.com"
    };
    let url = WebviewUrl::External(
        tauri::Url::parse(target_url).map_err(|error| error.to_string())?,
    );
    let mut builder = WebviewWindowBuilder::new(app, "habitica", url)
        .title(if auto_bind {
            "Habitica · 登录后自动绑定"
        } else {
            "Habitica · 角色与小队"
        })
        .inner_size(480.0, 800.0)
        .min_inner_size(400.0, 600.0)
        .center()
        .on_new_window(|popup_url, _features| {
            // Allow OAuth popups (Google / Apple sign-in) so window.opener stays intact.
            if matches!(popup_url.scheme(), "https" | "http" | "about") {
                NewWindowResponse::Allow
            } else {
                NewWindowResponse::Deny
            }
        });

    if auto_bind {
        let capture_script = r#"
(() => {
  if (window.__flHabiticaWatcher) return;
  window.__flHabiticaWatcher = true;
  let sent = false;
  const check = () => {
    if (sent) return;
    if (!location.hostname.endsWith('habitica.com')) return;
    try {
      const raw = localStorage.getItem('habit-mobile-settings');
      if (!raw) return;
      const parsed = JSON.parse(raw);
      const uid = parsed?.auth?.apiId || parsed?.auth?.userId;
      const token = parsed?.auth?.apiToken;
      if (typeof uid === 'string' && uid.length > 10 && typeof token === 'string' && token.length > 10) {
        sent = true;
        const payload = encodeURIComponent(JSON.stringify({ uid, token }));
        window.location.href = 'focusledger-auth://bind#' + payload;
      }
    } catch (_) {}
  };
  window.setInterval(check, 1200);
  window.addEventListener('load', check);
  check();
})();
"#;
        let handle = app.clone();
        builder = builder
            .initialization_script(capture_script)
            .on_navigation(move |nav_url| {
                if nav_url.scheme() != "focusledger-auth" {
                    return true;
                }
                if let Some(fragment) = nav_url.fragment() {
                    let decoded = percent_decode(fragment);
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&decoded) {
                        if let (Some(uid), Some(token)) = (
                            parsed["uid"].as_str().map(str::to_owned),
                            parsed["token"].as_str().map(str::to_owned),
                        ) {
                            let bg = handle.clone();
                            std::thread::spawn(move || {
                                if let Ok(account) = rpg::auth::bind_with_token(&uid, &token) {
                                    let state = bg.state::<Desktop>();
                                    if let Ok(ledger) = state.ledger() {
                                        if let Ok(mut profile) = ledger.rpg_profile() {
                                            profile.mode = "habitica".into();
                                            profile.habitica_user_id = Some(account.user_id.clone());
                                            profile.habitica_username = Some(account.username.clone());
                                            profile.day_start_hour = account.day_start;
                                            let _ = ledger.save_rpg_profile(&profile);
                                        }
                                    }
                                    let _ = rpg::refresh_cloud_state(&state);
                                    let _ = rpg::reconcile(&state);
                                    let _ = bg.emit(
                                        "rpg-reward",
                                        &rpg::RpgRewardNotice {
                                            id: chrono::Utc::now().timestamp_millis(),
                                            headline: format!("⚔️ 已自动绑定 Habitica：{}", account.username),
                                            detail: format!("已同步官方数值，跨日结算点对齐为凌晨 {}:00", account.day_start),
                                            boss_dmg: 0.0,
                                            drop_dialog: None,
                                            is_cloud: true,
                                        },
                                    );
                                    if let Some(w) = bg.get_webview_window("habitica") {
                                        let _ = w.set_title("Habitica · 已自动绑定");
                                    }
                                    changed(&bg);
                                }
                            });
                        }
                    }
                }
                false
            });
    }

    let win = builder
        .build()
        .map_err(|error| format!("无法打开 Habitica 窗口：{error}"))?;
    let _ = win.set_focus();
    Ok(())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn window(app: &AppHandle, label: &str) -> LedgerResult<WebviewWindow> {
    app.get_webview_window(label)
        .ok_or_else(|| format!("The {label} window is unavailable."))
}

pub fn open_calendar(app: &AppHandle) -> LedgerResult<()> {
    let calendar = window(app, "main")?;
    calendar.unminimize().map_err(|error| error.to_string())?;
    calendar.show().map_err(|error| error.to_string())?;
    calendar.set_focus().map_err(|error| error.to_string())
}

fn ensure_quick_window(app: &AppHandle) -> LedgerResult<WebviewWindow> {
    if let Some(existing) = app.get_webview_window("quick") {
        return Ok(existing);
    }
    let card = WebviewWindowBuilder::new(app, "quick", WebviewUrl::App("index.html?view=quick".into()))
        .title("Focus Ledger")
        .inner_size(320.0, 84.0)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .transparent(false)
        .shadow(false)
        .visible(false)
        .build()
        .map_err(|error| error.to_string())?;
    style_quick_window(&card);
    Ok(card)
}

fn ensure_nudge_window(app: &AppHandle) -> LedgerResult<WebviewWindow> {
    if let Some(existing) = app.get_webview_window("nudge") {
        return Ok(existing);
    }
    let win = WebviewWindowBuilder::new(app, "nudge", WebviewUrl::App("index.html?view=nudge".into()))
        .title("Focus Ledger · AI 督学")
        .inner_size(384.0, 252.0)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(true)
        .transparent(false)
        .shadow(false)
        .visible(false)
        .build()
        .map_err(|error| error.to_string())?;
    let effects = EffectsBuilder::new().effect(Effect::Acrylic).build();
    let _ = win.set_effects(effects);
    style_quick_window(&win);
    Ok(win)
}

pub fn hide_quick(app: &AppHandle) -> LedgerResult<()> {
    let Some(card) = app.get_webview_window("quick") else {
        return Ok(());
    };
    card.hide().map_err(|error| error.to_string())?;
    // Release DWM Acrylic composition while hidden so WebView2/DWM stays at 0% GPU.
    let _ = card.set_effects(None);
    if let Ok(mut id) = app.state::<Desktop>().completion_block_id.lock() {
        *id = None;
    }
    // Tell the card's webview to unmount its React tree and mute background IPC updates.
    let _ = card.emit("card-hidden", ());
    card.set_focusable(false).map_err(|error| error.to_string())?;
    // Now that the completion HUD is closed, settle any newly qualified RPG contracts.
    spawn_rpg_reconcile(app, true);
    Ok(())
}

fn position_nudge(card: &WebviewWindow) -> tauri::Result<()> {
    let monitor = card.primary_monitor()?;
    if let Some(monitor) = monitor {
        let work = monitor.work_area();
        let scale = monitor.scale_factor();
        let width = (384.0 * scale).round() as i32;
        let height = (252.0 * scale).round() as i32;
        let inset = (20.0 * scale).round() as i32;
        let x = work.position.x + (work.size.width as i32 - width - inset).max(0);
        let y = work.position.y + (work.size.height as i32 - height - inset).max(0);
        card.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

pub fn show_nudge(app: &AppHandle, payload: nudge::NudgePayload) -> LedgerResult<()> {
    if let Ok(mut guard) = app.state::<Desktop>().latest_nudge.lock() {
        *guard = Some(payload.clone());
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Ok(win) = ensure_nudge_window(&handle) {
            let _ = position_nudge(&win);
            let _ = win.show();
            let _ = win.emit("nudge-opened", &payload);
        }
    });
    Ok(())
}

pub fn hide_nudge(app: &AppHandle, snooze_minutes: Option<u32>) -> LedgerResult<()> {
    if let Some(mins) = snooze_minutes {
        if mins > 0 {
            let until = chrono::Utc::now().timestamp_millis() + i64::from(mins.min(480)) * MINUTE_MS;
            if let Ok(mut guard) = app.state::<Desktop>().nudge_snooze_until.lock() {
                *guard = until;
            }
        }
    }
    if let Ok(mut guard) = app.state::<Desktop>().latest_nudge.lock() {
        *guard = None;
    }
    if let Some(win) = app.get_webview_window("nudge") {
        // Destroy the transient nudge WebView so its renderer process and Acrylic surface
        // consume 0 RAM and 0 GPU while idle.
        let _ = win.close();
    }
    Ok(())
}

fn position_quick(card: &WebviewWindow) -> tauri::Result<()> {
    let cursor = card.cursor_position()?;
    let monitor = card
        .monitor_from_point(cursor.x, cursor.y)?
        .or(card.primary_monitor()?);
    if let Some(monitor) = monitor {
        let work = monitor.work_area();
        let width = (320.0 * monitor.scale_factor()).round() as i32;
        let inset = (20.0 * monitor.scale_factor()).round() as i32;
        let x = work.position.x + (work.size.width as i32 - width - inset).max(0);
        let y = work.position.y + inset;
        card.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

pub fn focus_quick(app: &AppHandle) -> LedgerResult<()> {
    let card = window(app, "quick")?;
    card.set_focusable(true)
        .map_err(|error| error.to_string())?;
    card.set_focus().map_err(|error| error.to_string())
}

pub fn open_quick(app: &AppHandle, activate: bool) -> LedgerResult<()> {
    let card = ensure_quick_window(app)?;
    if card.is_visible().unwrap_or(false) {
        return if activate { focus_quick(app) } else { Ok(()) };
    }
    let effects = EffectsBuilder::new().effect(Effect::Acrylic).build();
    let _ = card.set_effects(effects);
    style_quick_window(&card);
    let _ = position_quick(&card);
    card.set_focusable(activate)
        .map_err(|error| error.to_string())?;
    card.show().map_err(|error| error.to_string())?;
    if activate {
        card.set_focus().map_err(|error| error.to_string())?;
    }
    let _ = card.emit("card-opened", ());
    Ok(())
}

fn show_completion(app: &AppHandle, block_id: i64) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<Desktop>();
        if let Ok(mut id) = state.completion_block_id.lock() {
            *id = Some(block_id);
        }
        if let Some(card) = handle.get_webview_window("quick") {
            if card.is_visible().unwrap_or(false) {
                let _ = card.emit("card-opened", ());
                return;
            }
        }
        let _ = open_quick(&handle, false);
    });
}

fn register_shortcut(app: &AppHandle) -> String {
    let bindings = [
        (
            Shortcut::new(Some(Modifiers::ALT), Code::Space),
            "Alt + Space",
        ),
        (
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyG),
            "Ctrl + Alt + G",
        ),
    ];
    for (shortcut, label) in bindings {
        let registration = app
            .global_shortcut()
            .on_shortcut(shortcut, |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    let _ = open_quick(app, true);
                }
            });
        if registration.is_ok() {
            return label.into();
        }
    }
    "Tray menu".into()
}

/// Rounds the quick window's corners and drops the system 1px border, so the acrylic
/// glass card reads as a floating pill instead of a square sheet with a white rim.
///
/// The webview card fills the window edge to edge; Windows clips the whole sheet to
/// the rounded corner preference, which is what gives the pill its shape.
#[cfg(windows)]
fn style_quick_window(card: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWA_COLOR_NONE, DWMWCP_ROUND,
    };
    let Ok(hwnd) = card.hwnd() else { return };
    let hwnd = hwnd.0 as HWND;
    let round: i32 = DWMWCP_ROUND as i32;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &round as *const i32 as *const core::ffi::c_void,
            4,
        )
    };
    let none = DWMWA_COLOR_NONE;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &none as *const u32 as *const core::ffi::c_void,
            4,
        )
    };
}

#[cfg(not(windows))]
fn style_quick_window(_card: &WebviewWindow) {}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {    let calendar = MenuItem::with_id(app, "calendar", "Open Focus Ledger", true, None::<&str>)?;
    let quick = MenuItem::with_id(app, "quick", "Log a focus session", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&calendar, &quick, &quit])?;
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))?;
    let tray = TrayIconBuilder::with_id("focus-ledger")
        .icon(icon)
        .tooltip("Focus Ledger")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "calendar" => {
                let _ = open_calendar(app);
            }
            "quick" => {
                let _ = open_quick(app, true);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = open_calendar(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(tray);
    Ok(())
}

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    let directory = handle.path().app_local_data_dir()?;
    std::fs::create_dir_all(&directory)?;
    let ledger = Ledger::open(&directory.join("ledger.sqlite3")).map_err(std::io::Error::other)?;
    let enabled = ledger.preferences().map_err(std::io::Error::other)?.semantic_model_enabled;
    let saved_keys = ledger.gogh_keys();
    let model_cache = handle.path().data_dir()?.join("FocusLedger").join("models");
    let shortcut = register_shortcut(handle);
    app.manage(Desktop {
        ledger: Mutex::new(ledger),
        capture: Mutex::new(Capture::initial()),
        model: classifier::Model::new(model_cache),
        data_dir: directory.clone(),
        wallpaper_dir: directory.join("wallpapers"),
        wallpaper_update: tauri::async_runtime::Mutex::new(()),
        shortcut,
        completion_block_id: Mutex::new(None),
        rpg_sync_lock: Mutex::new(()),
        last_rpg_reward: Mutex::new(None),
        cloud_stats: Mutex::new(None),
        party_quest: Mutex::new(None),
        cloud_tasks: Mutex::new(Vec::new()),
        latest_nudge: Mutex::new(None),
        nudge_snooze_until: Mutex::new(0),
        gogh_running: Mutex::new(nudge::is_gogh_running()),
    });
    if std::env::args().any(|arg| arg == "--minimized") {
        if let Some(main_win) = handle.get_webview_window("main") {
            let _ = main_win.hide();
        }
    }
    setup_tray(handle)?;
    let ready_handle = handle.clone();
    handle.state::<Desktop>().model.set_enabled(enabled, move || changed(&ready_handle));

    // Background AI Study Persona Nudge watcher (checks gogh running state & idle gaps every 60s).
    let nudge_handle = handle.clone();
    std::thread::spawn(move || {
        let mut gogh_offline_since_ms = chrono::Utc::now().timestamp_millis();
        let mut last_nudge_ms = 0i64;
        loop {
            std::thread::sleep(Duration::from_secs(60));
            let state = nudge_handle.state::<Desktop>();
            let running = nudge::is_gogh_running();
            let now_ms = chrono::Utc::now().timestamp_millis();
            if running {
                gogh_offline_since_ms = now_ms;
            }
            if let Ok(mut guard) = state.gogh_running.lock() {
                if *guard != running {
                    *guard = running;
                    changed(&nudge_handle);
                }
            }
            let gogh_offline_mins = ((now_ms - gogh_offline_since_ms) / MINUTE_MS).max(0);
            let snooze_until = state.nudge_snooze_until.lock().map(|g| *g).unwrap_or(0);
            if let Some(trigger) = nudge::check_should_nudge(
                &state,
                running,
                gogh_offline_mins,
                last_nudge_ms,
                snooze_until,
            ) {
                if let Ok(payload) = nudge::build_nudge_payload(&state, trigger, running, gogh_offline_mins) {
                    last_nudge_ms = now_ms;
                    let _ = show_nudge(&nudge_handle, payload);
                }
            }
        }
    });

    // Periodic RPG sync & startup cross-day cron / cloud refresh.
    let rpg_handle = handle.clone();
    std::thread::spawn(move || {
        let state = rpg_handle.state::<Desktop>();
        let _ = rpg::refresh_cloud_state(&state);
        if let Ok(Some(notice)) = rpg::reconcile(&state) {
            let _ = rpg_handle.emit("rpg-reward", &notice);
        }
        changed(&rpg_handle);
        loop {
            std::thread::sleep(Duration::from_secs(600));
            let state = rpg_handle.state::<Desktop>();
            if rpg::refresh_cloud_state(&state).is_ok() {
                let _ = rpg::reconcile(&state);
                changed(&rpg_handle);
            }
        }
    });

    let wallpaper_app = handle.clone();
    tauri::async_runtime::spawn(async move {
        let state = wallpaper_app.state::<Desktop>();
        let _ = crate::commands::prepare_saved_wallpaper(&wallpaper_app, &state).await;
    });
    let status_handle = handle.clone();
    let sync_handle = handle.clone();
    let keys_handle = handle.clone();
    let started_at = chrono::Utc::now().timestamp_millis();
    gogh::watch(
        move |status| {
            let state = status_handle.state::<Desktop>();
            let updated = state.capture.lock().is_ok_and(|mut capture| {
                let updated = capture.state != status.state || capture.detail != status.detail;
                if updated { *capture = status; }
                updated
            });
            if updated { changed(&status_handle); }
        },
        move |sessions, entries, presets| {
            let state = sync_handle.state::<Desktop>();
            match state.sync_history(sessions, entries, presets) {
                Ok(report) => {
                    if report.intervals > 0 || report.daily_totals > 0 || report.updated {
                        changed(&sync_handle);
                    }
                    if let Some((end_ms, id)) = report.latest_insert.filter(|(end_ms, _)| *end_ms >= started_at) {
                        if end_ms <= chrono::Utc::now().timestamp_millis() {
                            show_completion(&sync_handle, id);
                        }
                    } else if report.intervals > 0 {
                        spawn_rpg_reconcile(&sync_handle, false);
                    }
                }
                Err(error) => {
                    if let Ok(mut capture) = state.capture.lock() {
                        *capture = Capture { state: "error".into(), detail: error };
                    }
                    changed(&sync_handle);
                }
            }
        },
        move |keys| {
            // A save key found during this run is stored so the next run skips the
            // candidate scan entirely. The lock guard is dropped before the UI is
            // notified, so the borrow never crosses the statement boundary.
            let state = keys_handle.state::<Desktop>();
            let saved = match state.ledger.lock() {
                Ok(mut ledger) => ledger.save_gogh_keys(keys).ok(),
                Err(_) => None,
            };
            if saved == Some(true) {
                changed(&keys_handle);
            }
        },
        saved_keys,
    );
    Ok(())
}

pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if matches!(window.label(), "main" | "quick") {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}
