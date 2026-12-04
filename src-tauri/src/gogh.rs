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

const PLAYER_LOG: &str = "Player.log";
const FOCUS_CACHE: &str = "LocalCaches/FocusStatisticsCacheData.bin";
const CLOUD_DIR: &str = "SteamCloudSynced";
const ACTIVITY_LOG: &str = "SaveData/ActivityLogData.bin";
const TIMER_PRESETS: &str = "TimerPresetSaveData.bin";
const RECHECK_INTERVAL: Duration = Duration::from_secs(3);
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

    /// Reads every day that carries focus time. The cache stores one record per day in
    /// ascending order with a uniform one-day step, so the newest record anchors the
    /// series to the file's own modification date.
    pub fn read_focus_days(&self, root: &Path) -> Option<Vec<FocusDay>> {
        let cache = root.join(FOCUS_CACHE);
        let blob = fs::read(&cache).ok()?;
        let (_password, plaintext) = decrypt::decrypt_file(&blob, &self.passwords, decrypt::looks_like_focus_statistics)?;
        let entries = decrypt::parse_focus_statistics(&plaintext);
        if entries.is_empty() {
            return None;
        }
        let anchor = local_midnight_ms(&cache)?;
        Some(entries_to_days(&entries, anchor))
    }

    /// Reads gogh's per-day timer totals together with the preset name it recorded.
    pub fn read_timer_entries(&self, root: &Path) -> Vec<decrypt::TimerEntry> {
        let Ok(blob) = fs::read(root.join(FOCUS_CACHE)) else {
            return Vec::new();
        };
        let Some((_password, plaintext)) =
            decrypt::decrypt_file(&blob, &self.passwords, decrypt::looks_like_focus_statistics)
        else {
            return Vec::new();
        };
        decrypt::parse_timer_entries(&plaintext)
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

fn entries_to_days(entries: &[DailyEntry], newest_day_ms: i64) -> Vec<FocusDay> {
    let last = entries.len() as i64 - 1;
    entries
        .iter()
        .filter(|entry| entry.play_time_seconds > 0 || entry.timer_time_seconds > 0)
        .map(|entry| FocusDay {
            start_ms: newest_day_ms - (last - entry.index as i64) * 86_400_000,
            play_time_seconds: entry.play_time_seconds,
            timer_time_seconds: entry.timer_time_seconds,
            timer_entries: entry.timer_list_count,
        })
        .collect()
}

fn local_midnight_ms(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let seconds = modified.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let local = chrono::DateTime::from_timestamp(seconds, 0)?.with_timezone(&chrono::Local);
    let date = local.date_naive();
    let midnight = date.and_hms_opt(0, 0, 0)?.and_local_timezone(chrono::Local).single()?;
    Some(midnight.timestamp_millis())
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
    // nothing. Track each source file's (size, mtime) and only decrypt when one changed.
    let mut seen: Vec<(PathBuf, u64, u64)> = Vec::new();
    let mut reported_keys: Vec<String> = Vec::new();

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
            let sources: [PathBuf; 2] = [
                root.join(FOCUS_CACHE),
                activity_log_path(&root).unwrap_or_else(|| root.join(ACTIVITY_LOG)),
            ];
            let mut current = Vec::with_capacity(sources.len());
            for path in &sources {
                let stamp = fs::metadata(path.as_path())
                    .and_then(|meta| {
                        let modified = meta.modified()?
                            .duration_since(UNIX_EPOCH)
                            .map_err(std::io::Error::other)?
                            .as_millis() as u64;
                        Ok((meta.len(), modified))
                    })
                    .unwrap_or((0, 0));
                current.push((path.clone(), stamp.0, stamp.1));
            }
            if current != seen {
                seen = current;
                let sessions = reader.read_focus_sessions(&root);
                let entries = reader.read_timer_entries(&root);
                // Preset names come from two places: the ones gogh recorded in its daily
                // statistics and the player's full preset list. Their union is what the
                // UI offers as labels, so nothing the player defined is missing.
                let mut presets = reader.read_preset_names(&root);
                presets.extend(entries.iter().map(|entry| entry.preset.clone()));
                presets.sort();
                presets.dedup();
                // every pass hands both lists to the ledger, which imports only new ones
                on_sessions(&sessions, &entries, &presets);
                let days = reader.read_focus_days(&root).unwrap_or_default();
                if !status_sent && (!sessions.is_empty() || !days.is_empty()) {
                    status_sent = true;
                    on_status(Capture::ready(format!(
                        "Reading gogh's focus data: {} session(s) and {} day(s) with focus time.",
                        sessions.len(),
                        days.len()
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

        match signals.recv_timeout(RECHECK_INTERVAL) {
            Ok(()) => {
                thread::sleep(WRITE_SETTLE_TIME);
                let _ = signals.try_recv();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(RECHECK_INTERVAL),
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
    if relative == Path::new(PLAYER_LOG) || Path::new(FOCUS_CACHE).starts_with(relative) {
        return true;
    }
    relative.starts_with(CLOUD_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_map_backwards_from_the_anchor() {
        let entries = vec![
            DailyEntry { index: 0, play_time_seconds: 0, timer_time_seconds: 0, timer_list_count: 0 },
            DailyEntry { index: 1, play_time_seconds: 60, timer_time_seconds: 120, timer_list_count: 1 },
            DailyEntry { index: 2, play_time_seconds: 0, timer_time_seconds: 0, timer_list_count: 0 },
        ];
        let anchor = 1_763_289_600_000; // 2025-11-14 UTC midnight
        let days = entries_to_days(&entries, anchor);
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].start_ms, anchor - 86_400_000);
        assert_eq!(days[0].timer_time_seconds, 120);
    }

}
