use std::{path::{Path, PathBuf}, sync::MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;

use crate::{
    classifier::{ModelStatus, TimeRules},
    desktop::{self, Desktop},
    gogh,
    ledger::{
        Block, BlockEdit, CompletionEdit, Ledger, LedgerResult, Preferences, ProjectEdit, Snapshot,
    },
    nudge::{self, NudgeConfig, NudgePayload},
    rpg::{self, ProjectContract, RpgRewardNotice, RpgSnapshot},
    wallpaper,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSnapshot {
    #[serde(flatten)]
    ledger: Snapshot,
    capture: gogh::Capture,
    shortcut: String,
    model: ModelStatus,
    time_rules: TimeRules,
    /// gogh's own timer preset names, for one-click naming.
    gogh_presets: Vec<String>,
    completion_block_id: Option<i64>,
    rpg: RpgSnapshot,
    autostart_enabled: bool,
    nudge_config: NudgeConfig,
    latest_nudge: Option<NudgePayload>,
    gogh_running: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    intervals: usize,
    daily_totals: usize,
    updated: usize,
}

fn ledger(state: &Desktop) -> LedgerResult<MutexGuard<'_, Ledger>> {
    state
        .ledger
        .lock()
        .map_err(|_| "The focus ledger is unavailable.".into())
}

fn update<T>(
    app: &AppHandle,
    state: &Desktop,
    change: impl FnOnce(&mut Ledger) -> LedgerResult<T>,
) -> LedgerResult<T> {
    let result = change(&mut *ledger(state)?)?;
    desktop::changed(app);
    Ok(result)
}

async fn update_async<T: Send + 'static>(
    app: AppHandle,
    change: impl FnOnce(&mut Ledger) -> LedgerResult<T> + Send + 'static,
) -> LedgerResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        update(&app, &state, change)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Receives frontend diagnostics so a blank window can be diagnosed from a log file.
#[tauri::command]
pub fn log_frontend(app: AppHandle, message: String) {
    use std::io::Write;
    let path = app
        .path()
        .app_log_dir()
        .or_else(|_| app.path().app_local_data_dir())
        .unwrap_or_default()
        .join("frontend.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{message}");
    }
}

#[tauri::command]
pub async fn get_snapshot(app: AppHandle) -> LedgerResult<DesktopSnapshot> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        desktop_snapshot(&state)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn desktop_snapshot(state: &Desktop) -> LedgerResult<DesktopSnapshot> {
    // Read all SQLite fields (including 7-day RPG attribute totals) under ONE single lock.
    let (ledger, time_rules, gogh_presets, nudge_config, rpg_base) = {
        let guard = ledger(state)?;
        let snapshot = guard.snapshot()?;
        let presets = serde_json::from_str(&snapshot.preferences.gogh_presets).unwrap_or_default();
        let nudge_cfg = guard.nudge_config();
        let profile = guard.rpg_profile()?;
        let contracts = guard.project_contracts()?;
        let today = rpg::standalone::current_logical_date(profile.day_start_hour);
        let logical_date = rpg::standalone::logical_date_string(today);
        let (day_start, day_end) = rpg::standalone::logical_day_bounds(today, profile.day_start_hour);
        let today_minutes = guard.project_minutes_in_range(day_start, day_end)?;
        let total_minutes = guard.project_minutes_total()?;
        let completed_daily_ids = guard.completed_daily_ids(&logical_date)?;
        let completed_todo_ids = guard.completed_todo_ids()?;
        let pending_cloud_sync = if profile.mode == "habitica" {
            guard.pending_cloud_sync_count(&logical_date)?
        } else {
            0
        };
        let recent_attr_mins = if profile.mode == "habitica" {
            Some(rpg::copilot::recent_attribute_minutes_from_ledger(
                &guard,
                &contracts,
                profile.day_start_hour,
            ))
        } else {
            None
        };
        (
            snapshot,
            guard.time_rules(),
            presets,
            nudge_cfg,
            (
                profile,
                contracts,
                logical_date,
                today_minutes,
                total_minutes,
                completed_daily_ids,
                completed_todo_ids,
                pending_cloud_sync,
                recent_attr_mins,
            ),
        )
    };
    let capture = state
        .capture
        .lock()
        .map_err(|_| "The gogh watcher is unavailable.")?
        .clone();
    let completion_block_id = state.completion_block_id.lock().ok().and_then(|id| *id);
    let cloud_stats = state.cloud_stats.lock().ok().and_then(|s| s.clone());
    let party_quest = state.party_quest.lock().ok().and_then(|q| q.clone());
    let cloud_tasks = state.cloud_tasks.lock().ok().map(|t| t.clone()).unwrap_or_default();
    let last_reward = state.last_rpg_reward.lock().ok().and_then(|r| r.clone());
    let (
        profile,
        contracts,
        logical_date,
        today_minutes,
        total_minutes,
        completed_daily_ids,
        completed_todo_ids,
        pending_cloud_sync,
        recent_attr_mins,
    ) = rpg_base;
    let companion = rpg::build_companion_status(&profile);
    let spells = cloud_stats
        .as_ref()
        .map(|stats| rpg::copilot::build_class_spells(stats, party_quest.as_ref(), &cloud_tasks))
        .unwrap_or_default();
    let boss_active = party_quest.as_ref().is_some_and(|p| p.active);
    let stat_advice = cloud_stats.as_ref().map(|stats| {
        rpg::copilot::recommend_stat_allocation_offline(
            &profile,
            stats,
            boss_active,
            recent_attr_mins.unwrap_or_default(),
            None,
        )
    });
    let latest_nudge = state.latest_nudge.lock().ok().and_then(|n| n.clone());
    let gogh_running = state.gogh_running.lock().map(|g| *g).unwrap_or(false);
    Ok(DesktopSnapshot {
        ledger,
        capture,
        shortcut: state.shortcut.clone(),
        model: state.model.status(),
        time_rules,
        gogh_presets,
        completion_block_id,
        rpg: RpgSnapshot {
            profile,
            contracts,
            logical_date,
            today_minutes,
            total_minutes,
            completed_daily_ids,
            completed_todo_ids,
            companion,
            cloud_stats,
            party_quest,
            cloud_tasks,
            spells,
            stat_advice,
            last_reward,
            pending_cloud_sync,
        },
        autostart_enabled: nudge::is_autostart_enabled(),
        nudge_config,
        latest_nudge,
        gogh_running,
    })
}

/// Imports activity intervals and daily summaries without blocking the window.
#[tauri::command]
pub async fn import_gogh_history(app: AppHandle) -> LedgerResult<ImportReport> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = gogh::save_root().ok_or("gogh's save folder was not found on this computer.")?;
        // Seed the decryption cache with keys from an earlier run so the import does not
        // have to search the metadata again.
        let saved_keys = {
            let state = app.state::<Desktop>();
            state.ledger.lock().ok().map(|ledger| ledger.gogh_keys()).unwrap_or_default()
        };
        let reader = gogh::Reader::discover()
            .map(|reader| reader.with_cached_keys(saved_keys))
            .ok_or(
            "gogh's metadata was not found on this computer, so its focus history cannot be read.",
        )?;
        let sessions = reader.read_focus_sessions(&root);
        let entries = reader.read_timer_entries(&root);
        let mut presets = reader.read_preset_names(&root);
        presets.extend(entries.iter().map(|entry| entry.preset.clone()));
        presets.sort();
        presets.dedup();
        // Keep any save key found during this import for the next run.
        let keys = reader.cached_keys();
        if !keys.is_empty() {
            let state = app.state::<Desktop>();
            let stored = match state.ledger.lock() {
                Ok(mut ledger) => ledger.save_gogh_keys(&keys).ok(),
                Err(_) => None,
            };
            let _ = stored;
        }
        let state = app.state::<Desktop>();
        let report = state.sync_history(&sessions, &entries, &presets)?;
        desktop::changed(&app);
        desktop::spawn_rpg_reconcile(&app, false);
        Ok(ImportReport {
            intervals: report.intervals,
            daily_totals: report.daily_totals,
            updated: usize::from(report.updated),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn save_block(
    app: AppHandle,
    block: BlockEdit,
) -> LedgerResult<Block> {
    let saved = update_async(app.clone(), move |ledger| ledger.save_block(block)).await?;
    desktop::spawn_rpg_reconcile(&app, false);
    Ok(saved)
}

/// Applies a partial edit to the block shown in the completion card. The end time
/// stays anchored: a duration change moves the start. Assigning a project also
/// remembers that choice for the session's timer name.
#[tauri::command]
pub async fn update_completed_block(
    app: AppHandle,
    edit: CompletionEdit,
) -> LedgerResult<Block> {
    update_async(app, move |ledger| ledger.update_completion(edit)).await
}

#[tauri::command]
pub async fn delete_block(app: AppHandle, id: i64) -> LedgerResult<()> {
    update_async(app, move |ledger| ledger.delete_block(id)).await
}

#[tauri::command]
pub async fn split_block(
    app: AppHandle,
    id: i64,
    split_ms: i64,
) -> LedgerResult<()> {
    update_async(app, move |ledger| ledger.split_block(id, split_ms)).await
}

#[tauri::command]
pub async fn merge_blocks(
    app: AppHandle,
    id: i64,
    adjacent_id: i64,
) -> LedgerResult<()> {
    update_async(app, move |ledger| ledger.merge_blocks(id, adjacent_id)).await
}

#[tauri::command]
pub async fn place_pending(
    app: AppHandle,
    id: i64,
    start_ms: i64,
    minutes: Option<u32>,
    project_id: Option<i64>,
    note: String,
) -> LedgerResult<Block> {
    let saved = update_async(app.clone(), move |ledger| {
        ledger.place_pending(id, start_ms, minutes, project_id, note)
    })
    .await?;
    desktop::spawn_rpg_reconcile(&app, false);
    Ok(saved)
}

#[tauri::command]
pub async fn queue_focus(
    app: AppHandle,
    end_ms: i64,
    minutes: u32,
) -> LedgerResult<bool> {
    let duration = i64::from(minutes) * crate::ledger::MINUTE_MS;
    let start_ms = end_ms
        .checked_sub(duration)
        .ok_or("The duration is out of range.")?;
    let source_key = format!("confirmed:{start_ms}:{end_ms}");
    update_async(app, move |ledger| {
        ledger.add_pending(start_ms, end_ms, &source_key)
    })
    .await
}

async fn bake_wallpaper(source: &str, directory: &Path, blur: u32) -> LedgerResult<PathBuf> {
    let source = PathBuf::from(source);
    let directory = directory.to_owned();
    tauri::async_runtime::spawn_blocking(move || wallpaper::bake_blurred(&source, &directory, blur))
        .await
        .map_err(|error| error.to_string())?
}

/// Creates a static image for wallpapers saved before baking was introduced.
pub async fn prepare_saved_wallpaper(app: &AppHandle, state: &Desktop) -> LedgerResult<()> {
    let _wallpaper_update = state.wallpaper_update.lock().await;
    let preferences = ledger(state)?.preferences()?;
    let Some(source) = preferences.wallpaper_path.as_deref() else { return Ok(()) };
    if preferences.baked_wallpaper_path.as_deref().is_some_and(|path| Path::new(path).is_file()) {
        return Ok(());
    }
    let baked = bake_wallpaper(source, &state.wallpaper_dir, preferences.blur_pixels).await?;
    if let Err(error) = update(app, state, |ledger| ledger.set_baked_wallpaper(baked.to_str())) {
        wallpaper::discard(Some(&baked), &state.wallpaper_dir);
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub async fn save_preferences(
    app: AppHandle,
    state: State<'_, Desktop>,
    snap_minutes: u32,
    blur_pixels: u32,
    glass_opacity: u32,
) -> LedgerResult<Preferences> {
    let _wallpaper_update = state.wallpaper_update.lock().await;
    let previous = ledger(&state)?.preferences()?;
    let baked = match previous.wallpaper_path.as_deref() {
        Some(source) if blur_pixels <= 40 && blur_pixels != previous.blur_pixels => {
            Some(bake_wallpaper(source, &state.wallpaper_dir, blur_pixels).await?)
        }
        _ => None,
    };
    let result = update(&app, &state, |ledger| {
        ledger.save_preferences(snap_minutes, blur_pixels, glass_opacity, baked.as_deref().and_then(Path::to_str))
    });
    if baked.is_some() {
        let discard = if result.is_ok() {
            previous.baked_wallpaper_path.as_deref().map(Path::new)
        } else {
            baked.as_deref()
        };
        wallpaper::discard(discard, &state.wallpaper_dir);
    }
    result
}

#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    project: ProjectEdit,
) -> LedgerResult<ProjectEdit> {
    update_async(app, move |ledger| ledger.save_project(project)).await
}

#[tauri::command]
pub async fn delete_project(
    app: AppHandle,
    id: i64,
) -> LedgerResult<()> {
    update_async(app, move |ledger| ledger.delete_project(id)).await
}

/// Persists the optional time-of-day fallback for unnamed records. Rules are opt-in:
/// with `enabled` false, an unnamed record always lands in the default 其他 project.
#[tauri::command]
pub async fn save_time_rules(
    app: AppHandle,
    rules: TimeRules,
) -> LedgerResult<TimeRules> {
    update_async(app, move |ledger| ledger.save_time_rules(&rules)).await
}

/// Turns the local semantic model on or off. Enabling also retries after a failure;
/// the download runs in the background and keyword matching covers the wait.
#[tauri::command]
pub async fn set_semantic_model(
    app: AppHandle,
    enabled: bool,
) -> LedgerResult<ModelStatus> {
    update_async(app.clone(), move |ledger| ledger.set_semantic_model(enabled)).await?;
    let state = app.state::<Desktop>();
    let finished_app = app.clone();
    state
        .model
        .set_enabled(enabled, move || desktop::changed(&finished_app));
    Ok(state.model.status())
}

#[tauri::command]
pub async fn save_style(
    app: AppHandle,
    accent: String,
    event_tint: u32,
    block_radius: u32,
) -> LedgerResult<Preferences> {
    update_async(app, move |ledger| ledger.save_style(&accent, event_tint, block_radius)).await
}

/// Persists the optional LLM endpoint. Leaving it disabled keeps the app fully offline.
#[tauri::command]
pub async fn save_llm_config(
    app: AppHandle,
    enabled: bool,
    base_url: String,
    api_key: String,
    model: String,
) -> LedgerResult<Preferences> {
    update_async(app, move |ledger| {
        ledger.save_llm_config(enabled, &base_url, &api_key, &model)
    })
    .await
}

/// The models a provider offers, plus its balance when the provider exposes one.
#[derive(Serialize)]
pub struct LlmEndpointInfo {
    models: Vec<String>,
    balance: Option<String>,
}

/// Asks the configured endpoint what it offers, so the user picks a model instead of
/// typing one. The values come from the form itself: a freshly typed key must work
/// before the blur-triggered save runs.
#[tauri::command]
pub async fn fetch_llm_info(base_url: String, api_key: String) -> Result<LlmEndpointInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::llm::probe_endpoint(&base_url, &api_key).map(|info| LlmEndpointInfo {
            models: info.models,
            balance: info.balance,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn choose_wallpaper(
    app: AppHandle,
    state: State<'_, Desktop>,
) -> LedgerResult<Preferences> {
    let directory = state.wallpaper_dir.clone();
    let picker_app = app.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let dialog = picker_app
            .dialog()
            .file()
            .add_filter("Wallpaper images", wallpaper::IMAGE_EXTENSIONS);
        dialog.blocking_pick_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(selected) = selected else {
        return ledger(&state)?.preferences();
    };
    let source = selected.into_path().map_err(|error| error.to_string())?;
    let _wallpaper_update = state.wallpaper_update.lock().await;
    let previous = ledger(&state)?.preferences()?;
    let blur = previous.blur_pixels;
    let (destination, baked) = tauri::async_runtime::spawn_blocking(move || {
        let destination = wallpaper::copy_image(&source, &directory)?;
        match wallpaper::bake_blurred(&destination, &directory, blur) {
            Ok(baked) => Ok((destination, baked)),
            Err(error) => {
                wallpaper::discard(Some(&destination), &directory);
                Err(error)
            }
        }
    })
    .await
    .map_err(|error| error.to_string())??;
    let result = update(&app, &state, |ledger| {
        ledger.set_wallpaper(destination.to_str(), baked.to_str())
    });
    match result {
        Ok(preferences) => {
            discard_wallpaper(&state, &previous);
            Ok(preferences)
        }
        Err(error) => {
            wallpaper::discard(Some(&destination), &state.wallpaper_dir);
            wallpaper::discard(Some(&baked), &state.wallpaper_dir);
            Err(error)
        }
    }
}

fn discard_wallpaper(state: &Desktop, previous: &Preferences) {
    for path in [&previous.wallpaper_path, &previous.baked_wallpaper_path] {
        wallpaper::discard(path.as_deref().map(Path::new), &state.wallpaper_dir);
    }
}

#[tauri::command]
pub async fn clear_wallpaper(app: AppHandle, state: State<'_, Desktop>) -> LedgerResult<Preferences> {
    let _wallpaper_update = state.wallpaper_update.lock().await;
    let previous = ledger(&state)?.preferences()?;
    let preferences = update(&app, &state, |ledger| ledger.set_wallpaper(None, None))?;
    discard_wallpaper(&state, &previous);
    Ok(preferences)
}

#[tauri::command]
pub fn copy_summary(app: AppHandle, text: String) -> LedgerResult<()> {
    app.clipboard()
        .write_text(text)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn show_calendar(app: AppHandle) -> LedgerResult<()> {
    desktop::open_calendar(&app)
}

#[tauri::command]
pub fn show_card(app: AppHandle) -> LedgerResult<()> {
    desktop::open_quick(&app, true)
}

#[tauri::command]
pub fn focus_card(app: AppHandle) -> LedgerResult<()> {
    desktop::focus_quick(&app)
}

#[tauri::command]
pub fn hide_card(app: AppHandle) -> LedgerResult<()> {
    desktop::hide_quick(&app)
}

// ── RPG & Habitica commands ──────────────────────────────────────────────────

#[tauri::command]
pub async fn save_project_contract(
    app: AppHandle,
    contract: ProjectContract,
) -> LedgerResult<ProjectContract> {
    let saved = update_async(app.clone(), move |ledger| ledger.save_project_contract(&contract)).await?;
    desktop::spawn_rpg_reconcile(&app, false);
    Ok(saved)
}

#[tauri::command]
pub async fn rpg_login_password(
    app: AppHandle,
    username: String,
    password: String,
) -> LedgerResult<rpg::auth::HabiticaAccount> {
    tauri::async_runtime::spawn_blocking(move || {
        let account = rpg::auth::login_with_password(&username, &password)?;
        let state = app.state::<Desktop>();
        {
            let ledger = state.ledger()?;
            let mut profile = ledger.rpg_profile()?;
            profile.mode = "habitica".into();
            profile.habitica_user_id = Some(account.user_id.clone());
            profile.habitica_username = Some(account.username.clone());
            profile.day_start_hour = account.day_start;
            ledger.save_rpg_profile(&profile)?;
        }
        let _ = rpg::refresh_cloud_state(&state);
        let _ = rpg::reconcile(&state);
        desktop::changed(&app);
        Ok(account)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_bind_token(
    app: AppHandle,
    user_id: String,
    api_token: String,
) -> LedgerResult<rpg::auth::HabiticaAccount> {
    tauri::async_runtime::spawn_blocking(move || {
        let account = rpg::auth::bind_with_token(&user_id, &api_token)?;
        let state = app.state::<Desktop>();
        {
            let ledger = state.ledger()?;
            let mut profile = ledger.rpg_profile()?;
            profile.mode = "habitica".into();
            profile.habitica_user_id = Some(account.user_id.clone());
            profile.habitica_username = Some(account.username.clone());
            profile.day_start_hour = account.day_start;
            ledger.save_rpg_profile(&profile)?;
        }
        let _ = rpg::refresh_cloud_state(&state);
        let _ = rpg::reconcile(&state);
        desktop::changed(&app);
        Ok(account)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_disconnect(app: AppHandle) -> LedgerResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let old_uid = {
            let ledger = ledger(&state)?;
            let mut profile = ledger.rpg_profile()?;
            let uid = profile.habitica_user_id.take();
            profile.mode = "standalone".into();
            profile.habitica_username = None;
            ledger.save_rpg_profile(&profile)?;
            uid
        };
        if let Some(uid) = old_uid {
            rpg::auth::delete_credentials(&uid);
        }
        if let Ok(mut guard) = state.cloud_stats.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = state.party_quest.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = state.cloud_tasks.lock() {
            guard.clear();
        }
        desktop::changed(&app);
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_set_day_start(app: AppHandle, hour: u32) -> LedgerResult<()> {
    update_async(app, move |ledger| {
        let mut profile = ledger.rpg_profile()?;
        profile.day_start_hour = hour.min(12);
        ledger.save_rpg_profile(&profile)
    })
    .await
}

#[tauri::command]
pub async fn rpg_set_alloc_strategy(app: AppHandle, strategy: String) -> LedgerResult<()> {
    update_async(app, move |ledger| {
        let mut profile = ledger.rpg_profile()?;
        profile.auto_alloc_strategy = strategy;
        ledger.save_rpg_profile(&profile)
    })
    .await
}

fn load_bound_creds(state: &Desktop) -> LedgerResult<(String, String)> {
    let profile = state.ledger()?.rpg_profile()?;
    if profile.mode != "habitica" {
        return Err("请先绑定 Habitica 账号。".into());
    }
    let uid = profile
        .habitica_user_id
        .ok_or_else(|| "未找到已绑定的 Habitica User ID。".to_owned())?;
    let token = rpg::auth::load_api_token(&uid)?;
    Ok((uid, token))
}

#[tauri::command]
pub async fn rpg_stat_advice(
    app: AppHandle,
    strategy: Option<String>,
    use_llm: Option<bool>,
) -> LedgerResult<rpg::copilot::StatAllocationAdvice> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        rpg::copilot::recommend_stat_allocation(&state, strategy.as_deref(), use_llm.unwrap_or(false))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_allocate_stats(
    app: AppHandle,
    add_str: i64,
    add_int: i64,
    add_con: i64,
    add_per: i64,
) -> LedgerResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let (uid, token) = load_bound_creds(&state)?;
        rpg::cloud::allocate_stat_points(&uid, &token, add_str, add_int, add_con, add_per)?;
        let _ = rpg::refresh_cloud_state(&state);
        desktop::changed(&app);
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_cast_spell(
    app: AppHandle,
    spell_id: String,
    target_id: Option<String>,
) -> LedgerResult<rpg::cloud::CastSpellResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let (uid, token) = load_bound_creds(&state)?;
        let result = rpg::cloud::cast_class_spell(&uid, &token, &spell_id, target_id.as_deref())?;
        let _ = rpg::refresh_cloud_state(&state);
        desktop::changed(&app);
        Ok(result)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_score_cloud_task(
    app: AppHandle,
    task_id: String,
    direction: String,
) -> LedgerResult<rpg::cloud::ScoreReward> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let (uid, token) = load_bound_creds(&state)?;
        let reward = rpg::cloud::score_task_direction(&uid, &token, &task_id, &direction)?;
        let _ = rpg::refresh_cloud_state(&state);
        desktop::changed(&app);
        Ok(reward)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_score_checklist(
    app: AppHandle,
    task_id: String,
    item_id: String,
) -> LedgerResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let (uid, token) = load_bound_creds(&state)?;
        rpg::cloud::score_checklist_item(&uid, &token, &task_id, &item_id)?;
        let _ = rpg::refresh_cloud_state(&state);
        desktop::changed(&app);
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_create_cloud_task(
    app: AppHandle,
    text: String,
    task_type: String,
    notes: String,
    priority: f64,
    attribute: String,
    weekdays_mask: u32,
    cost: f64,
) -> LedgerResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let (uid, token) = load_bound_creds(&state)?;
        rpg::cloud::create_cloud_task(
            &uid,
            &token,
            &text,
            &task_type,
            &notes,
            priority,
            &attribute,
            weekdays_mask,
            cost,
        )?;
        let _ = rpg::refresh_cloud_state(&state);
        desktop::changed(&app);
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_ai_match_today(app: AppHandle) -> LedgerResult<Vec<rpg::copilot::TaskMatchSuggestion>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        rpg::copilot::ai_match_today_tasks(&state)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_sync_now(app: AppHandle) -> LedgerResult<Option<RpgRewardNotice>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let _ = rpg::refresh_cloud_state(&state);
        let notice = rpg::reconcile(&state)?;
        desktop::changed(&app);
        Ok(notice)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn rpg_reconcile(app: AppHandle) -> LedgerResult<Option<RpgRewardNotice>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let notice = rpg::reconcile(&state)?;
        if notice.is_some() {
            desktop::changed(&app);
        }
        Ok(notice)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn open_habitica_window(app: AppHandle, auto_bind: Option<bool>) -> LedgerResult<()> {
    desktop::open_habitica_window(&app, auto_bind.unwrap_or(false))
}

// ── AI one-click reclassification ────────────────────────────────────────────

#[tauri::command]
pub async fn reclassify_fallback_blocks(
    app: AppHandle,
    start_ms: i64,
    end_ms: i64,
) -> LedgerResult<usize> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let count = state.reclassify_fallback_blocks(start_ms, end_ms)?;
        if count > 0 {
            desktop::changed(&app);
            desktop::spawn_rpg_reconcile(&app, false);
        }
        Ok(count)
    })
    .await
    .map_err(|error| error.to_string())?
}

// ── Data backup & export ─────────────────────────────────────────────────────

#[tauri::command]
pub async fn export_backup_json(app: AppHandle) -> LedgerResult<Option<String>> {
    let json = {
        let state = app.state::<Desktop>();
        let out = ledger(&state)?.export_backup_json()?;
        out
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M").to_string();
    let default_name = format!("focus-ledger-backup-{stamp}.json");
    let picker_app = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        picker_app
            .dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("JSON backup", &["json"])
            .blocking_save_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(target) = target else { return Ok(None) };
    let path = target.into_path().map_err(|error| error.to_string())?;
    std::fs::write(&path, json).map_err(|error| format!("写入备份文件失败：{error}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn export_blocks_csv(app: AppHandle) -> LedgerResult<Option<String>> {
    let csv = {
        let state = app.state::<Desktop>();
        let out = ledger(&state)?.export_blocks_csv()?;
        out
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M").to_string();
    let default_name = format!("focus-ledger-{stamp}.csv");
    let picker_app = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        picker_app
            .dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("CSV spreadsheet", &["csv"])
            .blocking_save_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(target) = target else { return Ok(None) };
    let path = target.into_path().map_err(|error| error.to_string())?;
    std::fs::write(&path, csv).map_err(|error| format!("写入 CSV 文件失败：{error}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupImportReport {
    pub projects: usize,
    pub blocks: usize,
}

#[tauri::command]
pub async fn import_backup_json(app: AppHandle) -> LedgerResult<Option<BackupImportReport>> {
    let picker_app = app.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        picker_app
            .dialog()
            .file()
            .add_filter("JSON backup", &["json"])
            .blocking_pick_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(selected) = selected else { return Ok(None) };
    let path = selected.into_path().map_err(|error| error.to_string())?;
    let text = std::fs::read_to_string(&path).map_err(|error| format!("读取备份文件失败：{error}"))?;
    let state = app.state::<Desktop>();
    let (projects, blocks) = update(&app, &state, |ledger| ledger.import_backup_json(&text))?;
    Ok(Some(BackupImportReport { projects, blocks }))
}

#[tauri::command]
pub fn open_data_dir(state: State<'_, Desktop>) -> LedgerResult<()> {
    let dir = &state.data_dir;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|error| format!("无法打开数据目录：{error}"))?;
    }
    Ok(())
}

// ── Auto-start & AI Study Persona Nudge ──────────────────────────────────────

#[tauri::command]
pub async fn set_autostart(app: AppHandle, enabled: bool) -> LedgerResult<bool> {
    let result = tauri::async_runtime::spawn_blocking(move || nudge::set_autostart(enabled))
        .await
        .map_err(|error| error.to_string())??;
    desktop::changed(&app);
    Ok(result)
}

#[tauri::command]
pub async fn save_nudge_config(
    app: AppHandle,
    config: NudgeConfig,
) -> LedgerResult<NudgeConfig> {
    update_async(app, move |ledger| ledger.save_nudge_config(&config)).await
}

#[tauri::command]
pub async fn trigger_nudge_test(app: AppHandle) -> LedgerResult<NudgePayload> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let running = nudge::is_gogh_running();
        if let Ok(mut guard) = state.gogh_running.lock() {
            *guard = running;
        }
        let trigger = if running { "manual" } else { "gogh_offline" };
        let payload = nudge::build_nudge_payload(&state, trigger, running, if running { 0 } else { 75 })?;
        desktop::show_nudge(&app, payload.clone())?;
        Ok(payload)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn dismiss_nudge(app: AppHandle, snooze_minutes: Option<u32>) -> LedgerResult<()> {
    desktop::hide_nudge(&app, snooze_minutes)
}

#[cfg(test)]
mod tests {
    use std::{sync::{mpsc, Mutex}, thread, time::Duration};

    use super::*;
    use crate::classifier::Model;

    #[test]
    fn snapshot_completes_and_releases_the_ledger() {
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let state = Desktop {
                ledger: Mutex::new(Ledger::open(Path::new(":memory:")).unwrap()),
                capture: Mutex::new(gogh::Capture::initial()),
                model: Model::new(PathBuf::new()),
                data_dir: PathBuf::new(),
                wallpaper_dir: PathBuf::new(),
                wallpaper_update: tauri::async_runtime::Mutex::new(()),
                shortcut: String::new(),
                completion_block_id: Mutex::new(None),
                rpg_sync_lock: Mutex::new(()),
                last_rpg_reward: Mutex::new(None),
                cloud_stats: Mutex::new(None),
                party_quest: Mutex::new(None),
                cloud_tasks: Mutex::new(Vec::new()),
                latest_nudge: Mutex::new(None),
                nudge_snooze_until: Mutex::new(0),
                gogh_running: Mutex::new(false),
            };
            let result = desktop_snapshot(&state).map(|_| state.ledger.try_lock().is_ok());
            send.send(result).unwrap();
        });
        let released = receive.recv_timeout(Duration::from_secs(5))
            .expect("a desktop snapshot must not deadlock")
            .expect("snapshot succeeds");
        assert!(released, "the ledger is available after reading the snapshot");
    }
}
