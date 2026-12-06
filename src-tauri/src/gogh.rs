use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, UNIX_EPOCH},
};

use notify::{Event, RecursiveMode, Watcher};
use serde::Serialize;

use crate::decrypt::{self, DailyEntry};

const FOCUS_CACHE: &str = "LocalCaches/FocusStatisticsCacheData.bin";
const CLOUD_DIR: &str = "SteamCloudSynced";
const ACTIVITY_LOG: &str = "SaveData/ActivityLogData.bin";
const TIMER_PRESETS: &str = "TimerPresetSaveData.bin";
const RECHECK_INTERVAL: Duration = Duration::from_secs(3);
const WATCHED_RECHECK_INTERVAL: Duration = Duration::from_secs(15);
const WRITE_SETTLE_TIME: Duration = Duration::from_millis(150);
const METADATA_RELATIVE: &str = "gogh_Data/il2cpp_data/Metadata/global-metadata.dat";
const STEAM_LIBRARY_HINTS: [&str; 3] = [
    r"D:\Steam\steamapps\common\gogh Focus with Your Avatar",
    r"C:\Program Files (x86)\Steam\steamapps\common\gogh Focus with Your Avatar",
    r"C:\Program Files\Steam\steamapps\common\gogh Focus with Your Avatar",
];
const MINUTE_MS: i64 = 60_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub state: String,
    pub detail: String,
}

impl Capture {
    pub fn initial() -> Self {
        Self {
            state: "checking".into(),
            detail: "Checking for gogh's local files.".into(),
        }
    }

    fn unavailable(detail: &str) -> Self {
        Self {
            state: "manual".into(),
            detail: detail.into(),
        }
    }

    fn ready(detail: String) -> Self {
        Self {
            state: "verified".into(),
            detail,
        }
    }
}

/// One focus day read out of gogh's decrypted statistics cache.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusDay {
    /// Local midnight of the day, in epoch milliseconds.
    pub start_ms: i64,
    pub play_time_seconds: i32,
    pub timer_time_seconds: i32,
    pub timer_entries: i32,
}

/// Locates gogh's metadata, then decrypts the statistics cache.
pub struct Reader {
    passwords: decrypt::Passwords,
}

impl Reader {
    pub fn discover() -> Option<Self> {
        let metadata = locate_metadata()?;
        let passwords = decrypt::Passwords::from_metadata(&metadata)?;
        Some(Self { passwords })
    }

    /// Seeds the reader with keys found in an earlier run, so a restart does not have to
    /// search the game's metadata again.
    pub fn with_cached_keys(mut self, keys: Vec<String>) -> Self {
        if !keys.is_empty() {
            self.passwords.seed_cache(keys);
        }
        self
    }

    /// The keys that worked, for storing so the next run starts warm.
    pub fn cached_keys(&self) -> Vec<String> {
        self.passwords.cached_keys()
    }

    /// Reads the timer preset names the player defined in gogh, so the UI can offer them
    /// as one-tap labels.
    pub fn read_preset_names(&self, root: &Path) -> Vec<String> {
        let Some(path) = preset_data_path(root) else {
            return Vec::new();
        };
        let Ok(blob) = fs::read(&path) else {
            return Vec::new();
        };
        let Some((_password, plaintext)) =
            decrypt::decrypt_file(&blob, &self.passwords, decrypt::looks_like_preset_list)
        else {
            return Vec::new();
        };
        decrypt::parse_preset_names(&plaintext)
    }

    /// Decrypts and parses gogh's statistics cache once so callers can derive both
    /// daily totals and per-day summaries without running PBKDF2 twice.
    pub fn read_focus_statistics(&self, root: &Path) -> Option<Vec<DailyEntry>> {
        let cache = root.join(FOCUS_CACHE);
        let blob = fs::read(&cache).ok()?;
        let (_password, plaintext) =
            decrypt::decrypt_file(&blob, &self.passwords, decrypt::looks_like_focus_statistics)?;
        Some(decrypt::parse_focus_statistics(&plaintext))
    }

    /// Reads gogh's per-day timer totals together with the preset name it recorded.
    pub fn read_timer_entries(&self, root: &Path) -> Vec<decrypt::TimerEntry> {
        self.read_focus_statistics(root)
            .map(|entries| decrypt::flatten_timer_entries(&entries))
            .unwrap_or_default()
    }

    /// Reads every completed focus session from the activity log, as epoch milliseconds.
    /// A session is a `StartPomodoroTimer` event paired with the next
    /// `StopPomodoroTimer`, so pauses and abandoned timers never produce an interval.
    pub fn read_focus_sessions(&self, root: &Path) -> Vec<decrypt::FocusSession> {
        let Some(log) = activity_log_path(root) else {
            return Vec::new();
        };
        let Ok(blob) = fs::read(&log) else {
            return Vec::new();
        };
        let Some((_password, plaintext)) =
            decrypt::decrypt_file(&blob, &self.passwords, decrypt::looks_like_activity_log)
        else {
            return Vec::new();
        };
        decrypt::focus_sessions(&decrypt::parse_activity_log(&plaintext))
    }
}

/// Reads every completed focus session from the installed gogh, or an empty list when
/// gogh or its metadata is unavailable on this computer.
pub fn read_sessions() -> Vec<decrypt::FocusSession> {
    let Some(root) = save_root() else {
        return Vec::new();
    };
    let Some(reader) = Reader::discover() else {
        return Vec::new();
    };
    reader.read_focus_sessions(&root)
}

fn activity_log_path(root: &Path) -> Option<PathBuf> {
    let profiles = fs::read_dir(root.join(CLOUD_DIR)).ok()?;
    profiles
        .filter_map(Result::ok)
        .map(|profile| profile.path().join(ACTIVITY_LOG))
        .find(|candidate| candidate.is_file())
}

/// Locates the player's timer preset list inside the cloud save folder.
fn preset_data_path(root: &Path) -> Option<PathBuf> {
    let profiles = fs::read_dir(root.join(CLOUD_DIR)).ok()?;
    profiles
        .filter_map(Result::ok)
        .map(|profile| profile.path().join("SaveData").join(TIMER_PRESETS))
        .find(|candidate| candidate.is_file())
}

fn locate_metadata() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = STEAM_LIBRARY_HINTS.iter().map(PathBuf::from).collect();
    // Honour a Steam library on any drive by scanning the registry-free default roots.
    for drive in b'C'..=b'Z' {
        let letter = drive as char;
        roots.push(PathBuf::from(format!(
            r"{letter}:\Steam\steamapps\common\gogh Focus with Your Avatar"
        )));
        roots.push(PathBuf::from(format!(
            r"{letter}:\SteamLibrary\steamapps\common\gogh Focus with Your Avatar"
        )));
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        roots.push(PathBuf::from(profile).join(r"AppData\Local\Focus Ledger\gogh"));
    }
    roots
        .into_iter()
        .map(|root| root.join(METADATA_RELATIVE))
        .find(|candidate| candidate.is_file())
}

/// Passes available activity intervals, daily totals, and preset names to the ledger.
///
/// `initial_keys` seeds the decryption cache with keys found in an earlier run, and
/// `on_keys` reports the full set after a scan so the caller can persist new ones.
pub fn watch(
    on_status: impl Fn(Capture) + Send + 'static,
    on_sessions: impl Fn(&[decrypt::FocusSession], &[decrypt::TimerEntry], &[String]) + Send + 'static,
    on_keys: impl Fn(&[String]) + Send + 'static,
    initial_keys: Vec<String>,
) {
    thread::spawn(move || {
        let Some(root) = save_root() else {
            on_status(Capture::unavailable(
                "gogh's save folder was not found on this computer.",
            ));
            return;
        };
        let reader = Reader::discover().map(|reader| reader.with_cached_keys(initial_keys));
        if reader.is_none() {
            on_status(Capture::unavailable(
                "gogh's metadata was not found, so focus data cannot be read. Confirm sessions manually.",
            ));
        }
        watch_cache(root, reader, on_status, on_sessions, on_keys);
    });
}

fn watch_cache(
    root: PathBuf,
    reader: Option<Reader>,
    on_status: impl Fn(Capture),
    on_sessions: impl Fn(&[decrypt::FocusSession], &[decrypt::TimerEntry], &[String]),
    on_keys: impl Fn(&[String]),
) {
    let (wake, signals) = mpsc::sync_channel(1);
    let event_root = root.clone();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        let relevant = match result {
            Ok(event) => {
                event.need_rescan()
                    || (!event.kind.is_access()
                        && event
                            .paths
                            .iter()
                            .any(|path| is_watch_path(&event_root, path)))
            }
            Err(_) => true,
        };
        if relevant {
            let _ = wake.try_send(());
        }
    })
    .ok();
    let mut registered = false;
    let mut status_sent = false;
    // Decryption runs PBKDF2 per file, so re-reading on a blind timer burns CPU for
    // nothing. Track each source file's (size, mtime) and only decrypt the files that changed.
    let mut seen_activity: Option<(PathBuf, u64, u64)> = None;
    let mut seen_stats: Option<(PathBuf, u64, u64)> = None;
    let mut seen_presets: Option<(PathBuf, u64, u64)> = None;
    let mut cached_sessions: Vec<decrypt::FocusSession> = Vec::new();
    let mut cached_entries: Vec<decrypt::TimerEntry> = Vec::new();
    let mut cached_day_count: usize = 0;
    let mut cached_preset_names: Vec<String> = Vec::new();
    let mut reported_keys: Vec<String> = Vec::new();

    let file_stamp = |path: PathBuf| -> (PathBuf, u64, u64) {
        let stamp = fs::metadata(path.as_path())
            .and_then(|meta| {
                let modified = meta.modified()?
                    .duration_since(UNIX_EPOCH)
                    .map_err(std::io::Error::other)?
                    .as_millis() as u64;
                Ok((meta.len(), modified))
            })
            .unwrap_or((0, 0));
        (path, stamp.0, stamp.1)
    };

    loop {
        if let Some(watcher) = watcher.as_mut() {
            match (registered, root.is_dir()) {
                (false, true) => {
                    registered = watcher.watch(&root, RecursiveMode::Recursive).is_ok();
                }
                (true, false) => {
                    let _ = watcher.unwatch(&root);
                    registered = false;
                }
                _ => {}
            }
        }

        if let Some(reader) = reader.as_ref() {
            let stats_stamp = file_stamp(root.join(FOCUS_CACHE));
            let activity_stamp = file_stamp(
                activity_log_path(&root).unwrap_or_else(|| root.join(ACTIVITY_LOG)),
            );
            let presets_stamp = file_stamp(
                preset_data_path(&root).unwrap_or_else(|| root.join(TIMER_PRESETS)),
            );

            let activity_changed = seen_activity.as_ref() != Some(&activity_stamp);
            let stats_changed = seen_stats.as_ref() != Some(&stats_stamp);
            let presets_changed = seen_presets.as_ref() != Some(&presets_stamp);

            if activity_changed || stats_changed || presets_changed {
                if activity_changed {
                    seen_activity = Some(activity_stamp);
                    cached_sessions = reader.read_focus_sessions(&root);
                }
                if stats_changed {
                    seen_stats = Some(stats_stamp);
                    if let Some(stats) = reader.read_focus_statistics(&root) {
                        cached_day_count = stats
                            .iter()
                            .filter(|entry| entry.play_time_seconds > 0 || entry.timer_time_seconds > 0)
                            .count();
                        cached_entries = decrypt::flatten_timer_entries(&stats);
                    } else {
                        cached_day_count = 0;
                        cached_entries.clear();
                    }
                }
                if presets_changed {
                    seen_presets = Some(presets_stamp);
                    cached_preset_names = reader.read_preset_names(&root);
                }
                // Preset names come from two places: the ones gogh recorded in its daily
                // statistics and the player's full preset list. Their union is what the
                // UI offers as labels, so nothing the player defined is missing.
                let mut presets = cached_preset_names.clone();
                presets.extend(cached_entries.iter().map(|entry| entry.preset.clone()));
                presets.sort();
                presets.dedup();
                // every pass hands both lists to the ledger, which imports only new ones
                on_sessions(&cached_sessions, &cached_entries, &presets);
                if !status_sent && (!cached_sessions.is_empty() || cached_day_count > 0) {
                    status_sent = true;
                    on_status(Capture::ready(format!(
                        "Reading gogh's focus data: {} session(s) and {} day(s) with focus time.",
                        cached_sessions.len(),
                        cached_day_count
                    )));
                }
                // Persist any save key found during this pass so a restart starts warm.
                let keys = reader.cached_keys();
                if keys != reported_keys {
                    reported_keys = keys.clone();
                    on_keys(&keys);
                }
            }
        }

        let wait = if registered { WATCHED_RECHECK_INTERVAL } else { RECHECK_INTERVAL };
        match signals.recv_timeout(wait) {
            Ok(()) => {
                thread::sleep(WRITE_SETTLE_TIME);
                let _ = signals.try_recv();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(wait),
        }
    }
}

pub fn save_root() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let profile = PathBuf::from(env::var_os("USERPROFILE")?);
    profile
        .is_absolute()
        .then(|| profile.join("AppData/LocalLow/gogh Japan/gogh"))
}

fn is_watch_path(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    // Ignore Unity's constantly-flushed Player.log; only wake on actual save/cache files.
    if Path::new(FOCUS_CACHE).starts_with(relative) {
        return true;
    }
    relative.starts_with(CLOUD_DIR)
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name == "ActivityLogData.bin" || name == TIMER_PRESETS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_come_from_the_records_own_keydate() {
        // Records no longer need an anchor: each carries the day it belongs to, and
        // zero-activity days are dropped while days with time are kept as-is.
        let entries = vec![
            DailyEntry { day_ms: 1_763_280_000_000, play_time_seconds: 0, timer_time_seconds: 0, timer_list_count: 0, timers: vec![] },
            DailyEntry { day_ms: 1_763_289_600_000, play_time_seconds: 60, timer_time_seconds: 120, timer_list_count: 1, timers: vec![] },
            DailyEntry { day_ms: 1_763_298_240_000, play_time_seconds: 0, timer_time_seconds: 0, timer_list_count: 0, timers: vec![] },
        ];
        let days: Vec<FocusDay> = entries
            .iter()
            .filter(|entry| entry.play_time_seconds > 0 || entry.timer_time_seconds > 0)
            .map(|entry| FocusDay {
                start_ms: entry.day_ms,
                play_time_seconds: entry.play_time_seconds,
                timer_time_seconds: entry.timer_time_seconds,
                timer_entries: entry.timer_list_count,
            })
            .collect();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].start_ms, 1_763_289_600_000);
        assert_eq!(days[0].timer_time_seconds, 120);
    }

    #[test]
    fn watch_filter_ignores_player_log_and_accepts_save_files() {
        let root = Path::new(r"C:\Users\demo\AppData\LocalLow\gogh Japan\gogh");
        assert!(!is_watch_path(root, &root.join("Player.log")));
        assert!(!is_watch_path(root, &root.join(r"SteamCloudSynced\12345\SaveData\Unrelated.bin")));
        assert!(is_watch_path(root, &root.join(r"LocalCaches\FocusStatisticsCacheData.bin")));
        assert!(is_watch_path(root, &root.join(r"SteamCloudSynced\12345\SaveData\ActivityLogData.bin")));
        assert!(is_watch_path(root, &root.join(r"SteamCloudSynced\12345\SaveData\TimerPresetSaveData.bin")));
    }

}
