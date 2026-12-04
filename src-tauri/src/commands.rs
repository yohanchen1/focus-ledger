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
pub async fn get_snapshot(state: State<'_, Desktop>) -> LedgerResult<DesktopSnapshot> {
    desktop_snapshot(&state)
}

fn desktop_snapshot(state: &Desktop) -> LedgerResult<DesktopSnapshot> {
    // Read all SQLite fields under one lock. Release it before reading other state.
    let (ledger, time_rules, gogh_presets) = {
        let guard = ledger(state)?;
        let snapshot = guard.snapshot()?;
        let presets = serde_json::from_str(&snapshot.preferences.gogh_presets).unwrap_or_default();
        (snapshot, guard.time_rules(), presets)
    };
    let capture = state
        .capture
        .lock()
        .map_err(|_| "The gogh watcher is unavailable.")?
        .clone();
    let completion_block_id = state.completion_block_id.lock().ok().and_then(|id| *id);
    Ok(DesktopSnapshot {
        ledger,
        capture,
        shortcut: state.shortcut.clone(),
        model: state.model.status(),
        time_rules,
        gogh_presets,
        completion_block_id,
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
pub fn save_block(
    app: AppHandle,
    state: State<'_, Desktop>,
    block: BlockEdit,
) -> LedgerResult<Block> {
    update(&app, &state, |ledger| ledger.save_block(block))
}

/// Applies a partial edit to the block shown in the completion card. The end time
/// stays anchored: a duration change moves the start. Assigning a project also
/// remembers that choice for the session's timer name.
#[tauri::command]
pub fn update_completed_block(
    app: AppHandle,
    state: State<'_, Desktop>,
    edit: CompletionEdit,
) -> LedgerResult<Block> {
    update(&app, &state, |ledger| ledger.update_completion(edit))
}

#[tauri::command]
pub fn delete_block(app: AppHandle, state: State<'_, Desktop>, id: i64) -> LedgerResult<()> {
    update(&app, &state, |ledger| ledger.delete_block(id))
}

#[tauri::command]
pub fn split_block(
    app: AppHandle,
    state: State<'_, Desktop>,
    id: i64,
    split_ms: i64,
) -> LedgerResult<()> {
    update(&app, &state, |ledger| ledger.split_block(id, split_ms))
}

#[tauri::command]
pub fn merge_blocks(
    app: AppHandle,
    state: State<'_, Desktop>,
    id: i64,
    adjacent_id: i64,
) -> LedgerResult<()> {
    update(&app, &state, |ledger| ledger.merge_blocks(id, adjacent_id))
}

#[tauri::command]
pub fn place_pending(
    app: AppHandle,
    state: State<'_, Desktop>,
    id: i64,
    start_ms: i64,
    minutes: Option<u32>,
    project_id: Option<i64>,
    note: String,
) -> LedgerResult<Block> {
    update(&app, &state, |ledger| {
        ledger.place_pending(id, start_ms, minutes, project_id, note)
    })
}

#[tauri::command]
pub fn queue_focus(
    app: AppHandle,
    state: State<'_, Desktop>,
    end_ms: i64,
    minutes: u32,
) -> LedgerResult<bool> {
    let duration = i64::from(minutes) * crate::ledger::MINUTE_MS;
    let start_ms = end_ms
        .checked_sub(duration)
        .ok_or("The duration is out of range.")?;
    let source_key = format!("confirmed:{start_ms}:{end_ms}");
    update(&app, &state, |ledger| {
        ledger.add_pending(start_ms, end_ms, &source_key)
    })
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
pub fn save_project(
    app: AppHandle,
    state: State<'_, Desktop>,
    project: ProjectEdit,
) -> LedgerResult<ProjectEdit> {
    update(&app, &state, |ledger| ledger.save_project(project))
}

#[tauri::command]
pub fn delete_project(
    app: AppHandle,
    state: State<'_, Desktop>,
    id: i64,
) -> LedgerResult<()> {
    update(&app, &state, |ledger| ledger.delete_project(id))
}

/// Persists the optional time-of-day fallback for unnamed records. Rules are opt-in:
/// with `enabled` false, an unnamed record always lands in the default 其他 project.
#[tauri::command]
pub fn save_time_rules(
    app: AppHandle,
    state: State<'_, Desktop>,
    rules: TimeRules,
) -> LedgerResult<TimeRules> {
    update(&app, &state, |ledger| ledger.save_time_rules(&rules))
}

/// Turns the local semantic model on or off. Enabling also retries after a failure;
/// the download runs in the background and keyword matching covers the wait.
#[tauri::command]
pub fn set_semantic_model(
    app: AppHandle,
    state: State<'_, Desktop>,
    enabled: bool,
) -> LedgerResult<ModelStatus> {
    update(&app, &state, |ledger| ledger.set_semantic_model(enabled))?;
    let finished_app = app.clone();
    state
        .model
        .set_enabled(enabled, move || desktop::changed(&finished_app));
    Ok(state.model.status())
}

#[tauri::command]
pub fn save_style(
    app: AppHandle,
    state: State<'_, Desktop>,
    accent: String,
    event_tint: u32,
    block_radius: u32,
) -> LedgerResult<Preferences> {
    update(&app, &state, |ledger| ledger.save_style(&accent, event_tint, block_radius))
}

/// Persists the optional LLM endpoint. Leaving it disabled keeps the app fully offline.
#[tauri::command]
pub fn save_llm_config(
    app: AppHandle,
    state: State<'_, Desktop>,
    enabled: bool,
    base_url: String,
    api_key: String,
    model: String,
) -> LedgerResult<Preferences> {
    update(&app, &state, |ledger| {
        ledger.save_llm_config(enabled, &base_url, &api_key, &model)
    })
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
                wallpaper_dir: PathBuf::new(),
                wallpaper_update: tauri::async_runtime::Mutex::new(()),
                shortcut: String::new(),
                completion_block_id: Mutex::new(None),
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
