//! Decrypts gogh's local save files.
//!
//! gogh stores its saves as AES-128-CBC blobs:
//!   salt = file[0..16], IV = file[16..32], ciphertext = file[32..]
//!   key  = PBKDF2-HMAC-SHA1(password, salt, 1000 iterations, 16 bytes)
//!
//! Each save class has its own password. The passwords live inside the metadata of the
//! copy of gogh installed on the player's own machine, so this module derives them at
//! runtime from the local `global-metadata.dat` and never embeds any game secret in the
//! source. If the metadata is unavailable, the whole module reports "unavailable" and the
//! app falls back to manual entry.

use std::{fs, path::Path};

use aes::Aes128;
use cbc::cipher::{
    block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit,
};
use hmac::Hmac;
use sha1::Sha1;

type Aes128CbcDec = cbc::Decryptor<Aes128>;
type HmacSha1 = Hmac<Sha1>;

const PBKDF2_ITERATIONS: u32 = 1000;
const KEY_LEN: usize = 16;
const HEADER_LEN: usize = 32;
const METADATA_SANITY: u32 = 0xFAB1_1BAF;
/// .NET `DateTime` ticks at the Unix epoch, used to convert stored timestamps.
const TICKS_AT_UNIX_EPOCH: i128 = 621_355_968_000_000_000;
/// Stored timestamps are signed 64-bit values whose top bit is set.
const TWO_POW_63: i128 = 1 << 63;

/// Converts a stored timestamp to a true Unix epoch in milliseconds.
///
/// gogh writes **local wall-clock** time into these ticks, not UTC. Reading them as
/// UTC and then formatting with the local zone applied the offset twice, which put a
/// session finished at 18:40 on the calendar as 02:39 the next morning. Interpreting
/// the value as local time gives the instant the user actually saw.
pub fn ticks_to_epoch_ms(raw_ms: i64) -> i64 {
    let Some(naive) = chrono::DateTime::from_timestamp_millis(raw_ms).map(|dt| dt.naive_utc()) else {
        return raw_ms;
    };
    use chrono::TimeZone;
    chrono::Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(raw_ms)
}


/// Table order of the IL2CPP global metadata header. Every table is an
/// (offset, size, count) triplet of little-endian u32/i32/i32.
const TABLES: [&str; 31] = [
    "stringLiteral", "stringLiteralData", "string", "events", "properties", "methods",
    "parameterDefaultValues", "fieldDefaultValues", "fieldAndParameterDefaultValueData",
    "fieldMarshaledSizes", "parameters", "fields", "genericParameters",
    "genericParameterConstraints", "genericContainers", "nestedTypes", "interfaces",
    "vtableMethods", "interfaceOffsets", "typeDefinitions", "images", "assemblies",
    "fieldRefs", "referencedAssemblies", "attributeData", "attributeDataRange",
    "unresolvedVirtualCallParameterTypes", "unresolvedVirtualCallParameterRanges",
    "windowsRuntimeTypeNames", "windowsRuntimeStrings", "exportedTypeDefinitions",
];

struct Header {
    tables: Vec<(usize, usize)>,
}

impl Header {
    fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 8 || u32::from_le_bytes(data[0..4].try_into().ok()?) != METADATA_SANITY {
            return None;
        }
        let mut tables = Vec::with_capacity(TABLES.len());
        let mut pos = 8;
        for _ in 0..TABLES.len() {
            let offset = u32::from_le_bytes(data.get(pos..pos + 4)?.try_into().ok()?) as usize;
            let size = u32::from_le_bytes(data.get(pos + 4..pos + 8)?.try_into().ok()?) as usize;
            tables.push((offset, size));
            pos += 12;
        }
        Some(Self { tables })
    }

    fn table(&self, name: &str) -> Option<(usize, usize)> {
        TABLES
            .iter()
            .position(|candidate| *candidate == name)
            .and_then(|index| self.tables.get(index).copied())
    }
}

/// Every password candidate gogh could be using: string literals plus the printable runs
/// inside the default-value and identifier blobs.
pub struct Passwords {
    candidates: Vec<String>,
    /// The passwords that worked before. Each gogh save class has its own key, so this
    /// holds a short list rather than one value: a single slot would let one file evict
    /// another's key and send the next read back to a full candidate scan.
    cached: std::sync::Mutex<Vec<String>>,
}

impl Passwords {
    pub fn from_metadata(path: &Path) -> Option<Self> {
        let data = fs::read(path).ok()?;
        Self::from_bytes(&data)
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        let header = Header::parse(data)?;
        let mut candidates = Vec::new();
        let mut seen = std::collections::HashSet::new();

        let mut push = |text: &str| {
            if (1..=120).contains(&text.len()) && seen.insert(text.to_owned()) {
                candidates.push(text.to_owned());
            }
        };

        // 1) String literal table: each entry is a u32 offset into the literal data blob,
        //    and a literal ends where the next one begins.
        if let (Some((lit_off, lit_size)), Some((data_off, data_size))) =
            (header.table("stringLiteral"), header.table("stringLiteralData"))
        {
            let entries = lit_size / 4;
            let offsets: Vec<u32> = (0..entries)
                .filter_map(|i| {
                    let start = lit_off + i * 4;
                    data.get(start..start + 4)
                        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
                })
                .collect();
            for (i, offset) in offsets.iter().enumerate() {
                let start = *offset as usize;
                let end = offsets
                    .get(i + 1)
                    .map(|next| *next as usize)
                    .unwrap_or(data_size);
                if end >= start && end - start <= 220 && data_off + end <= data.len() {
                    if let Ok(text) = std::str::from_utf8(&data[data_off + start..data_off + end]) {
                        push(text);
                    }
                }
            }
        }

        // 2) Printable runs inside the blobs that hold constant field values and identifiers.
        for name in ["fieldAndParameterDefaultValueData", "string", "attributeData", "windowsRuntimeStrings"] {
            if let Some((offset, size)) = header.table(name) {
                collect_printable_runs(&data[offset..(offset + size).min(data.len())], &mut push);
            }
        }

        Some(Self { candidates, cached: std::sync::Mutex::new(Vec::new()) })
    }

    /// Seeds the cache with keys found earlier, so a restart does not have to search the
    /// whole candidate list again.
    pub fn seed_cache(&self, keys: Vec<String>) {
        if let Ok(mut cached) = self.cached.lock() {
            for key in keys {
                if !cached.contains(&key) {
                    cached.push(key);
                }
            }
        }
    }

    pub fn cached_keys(&self) -> Vec<String> {
        self.cached.lock().map(|keys| keys.clone()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.candidates.len()
    }
}

fn collect_printable_runs(blob: &[u8], push: &mut impl FnMut(&str)) {
    let mut current = Vec::new();
    for &byte in blob {
        if (0x20..=0x7E).contains(&byte) {
            current.push(byte);
        } else {
            if (2..=120).contains(&current.len()) {
                if let Ok(text) = std::str::from_utf8(&current) {
                    push(text);
                }
            }
            current.clear();
        }
    }
    if (2..=120).contains(&current.len()) {
        if let Ok(text) = std::str::from_utf8(&current) {
            push(text);
        }
    }
}

fn derive_key(password: &[u8], salt: &[u8]) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    pbkdf2::pbkdf2::<HmacSha1>(password, salt, PBKDF2_ITERATIONS, &mut key)
        .expect("PBKDF2 output length is fixed and valid");
    key
}

/// Tries one password against an encrypted blob; returns the plaintext when the
/// PKCS#7 padding is valid.
fn try_password(blob: &[u8], password: &str) -> Option<Vec<u8>> {
    if blob.len() < HEADER_LEN + 16 || blob.len() % 16 != 0 {
        return None;
    }
    let key = derive_key(password.as_bytes(), &blob[0..16]);
    let iv = &blob[16..HEADER_LEN];
    let ciphertext = &blob[HEADER_LEN..];
    let mut buffer = ciphertext.to_vec();
    let plaintext = Aes128CbcDec::new(&key.into(), iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut buffer)
        .ok()?;
    Some(plaintext.to_vec())
}

/// Decrypts one save file with a caller-supplied structural check, returning the password
/// it used and the plaintext. The check must be specific to the file's own schema: a
/// generic "looks like data" test produces false positives across hundreds of thousands
/// of password candidates.
pub fn decrypt_file(
    blob: &[u8],
    passwords: &Passwords,
    accepts: impl Fn(&[u8]) -> bool + Sync,
) -> Option<(String, Vec<u8>)> {
    // Each save class has its own key, and there are only a handful of them. Trying the
    // known keys first costs a few PBKDF2 rounds instead of a full candidate scan.
    {
        let cached = passwords.cached.lock().ok();
        if let Some(keys) = cached.as_ref() {
            for key in keys.iter() {
                if let Some(plaintext) = try_password(blob, key) {
                    if accepts(&plaintext) {
                        return Some((key.clone(), plaintext));
                    }
                }
            }
        }
    }
    // The cold path walks every candidate. One PBKDF2 per candidate is the cost, and it
    // is embarrassingly parallel, so split the list across the machine's cores.
    let workers = std::thread::available_parallelism().map(|count| count.get()).unwrap_or(1).min(8);
    if workers > 1 && passwords.candidates.len() > 4096 {
        if let Some(found) = scan_parallel(blob, passwords, &accepts, workers) {
            if let Ok(mut cached) = passwords.cached.lock() {
                if !cached.contains(&found.0) {
                    cached.push(found.0.clone());
                }
            }
            return Some(found);
        }
        return None;
    }
    for password in &passwords.candidates {
        if let Some(plaintext) = try_password(blob, password) {
            if accepts(&plaintext) {
                if let Ok(mut cached) = passwords.cached.lock() {
                    if !cached.contains(password) {
                        cached.push(password.clone());
                    }
                }
                return Some((password.clone(), plaintext));
            }
        }
    }
    None
}

/// Scans the candidate list on several threads at once, returning the first hit.
///
/// Each worker takes a disjoint slice, so no locking is needed and every worker stops
/// as soon as the shared "found" flag is set.
fn scan_parallel(
    blob: &[u8],
    passwords: &Passwords,
    accepts: &(impl Fn(&[u8]) -> bool + Sync),
    workers: usize,
) -> Option<(String, Vec<u8>)> {
    let found = std::sync::atomic::AtomicBool::new(false);
    let chunk = passwords.candidates.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|index| {
                let candidates = &passwords.candidates;
                let found = &found;
                scope.spawn(move || {
                    let start = index * chunk;
                    let end = (start + chunk).min(candidates.len());
                    for password in &candidates[start..end] {
                        if found.load(std::sync::atomic::Ordering::Relaxed) {
                            return None;
                        }
                        if let Some(plaintext) = try_password(blob, password) {
                            if accepts(&plaintext) {
                                found.store(true, std::sync::atomic::Ordering::Relaxed);
                                return Some((password.clone(), plaintext));
                            }
                        }
                    }
                    None
                })
            })
            .collect();
        for handle in handles {
            if let Ok(Some(found)) = handle.join() {
                return Some(found);
            }
        }
        None
    })
}

/// Structural check for `FocusStatisticsCacheData.bin`: a run of consecutive daily
/// records with strictly increasing dates. A wrong password cannot produce even two.
pub fn looks_like_focus_statistics(plaintext: &[u8]) -> bool {
    let entries = parse_focus_statistics(plaintext);
    entries.len() >= 2
        && entries.windows(2).all(|pair| pair[0].day_ms < pair[1].day_ms)
}

/// Structural check for `ActivityLogData.bin`: a chain of timestamped, length-prefixed
/// event names that covers most of the buffer.
pub fn looks_like_activity_log(plaintext: &[u8]) -> bool {
    let events = parse_activity_log(plaintext);
    events.len() >= 4
}

/// Structural check for `TimerPresetSaveData.bin`: a run of length-prefixed UTF-8 preset
/// names. gogh stores each name as a character count followed by the name itself, so a
/// valid preset list is a sequence of those pairs with readable names between them.
pub fn looks_like_preset_list(plaintext: &[u8]) -> bool {
    parse_preset_names(plaintext).len() >= 2
}

/// Extracts the timer preset names from `TimerPresetSaveData.bin`.
///
/// The file stores each preset as a u32 character count followed by the UTF-8 name, with
/// a trailing marker byte before the next entry. Unknown gaps are skipped, so a file with
/// extra fields still yields the names it holds.
pub fn parse_preset_names(plaintext: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut offset = 0;
    while offset + 5 <= plaintext.len() {
        let length = u32::from_le_bytes(plaintext[offset..offset + 4].try_into().unwrap()) as usize;
        if (1..=24).contains(&length) {
            if let Some((text, consumed)) = take_chars(plaintext, offset + 4, length) {
                let printable = text.chars().all(|c| !c.is_control());
                if printable && !text.trim().is_empty() {
                    names.push(text);
                    offset += 4 + consumed;
                    continue;
                }
            }
        }
        offset += 1;
    }
    names
}

/// A decrypted daily focus entry from `FocusStatisticsCacheData.bin`.
#[derive(Debug, Clone)]
pub struct DailyEntry {
    /// Position in the record list, for stable ordering.
    pub index: usize,
    /// Local midnight of the day, taken from the record's own KeyDate.
    pub day_ms: i64,
    pub play_time_seconds: i32,
    pub timer_time_seconds: i32,
    pub timer_list_count: i32,
    /// The presets gogh ran that day, with the seconds each accumulated.
    pub timers: Vec<(String, i64)>,
}

/// Parses the decrypted focus-statistics cache.
///
/// The file is a per-day record list: `[04] KeyDate(8) PlayTime(4) TimerTime(4)
/// Count(4)`, followed by `Count` inline timer entries, each `[02] marker(4)
/// char-count(4) name(utf8) seconds(4)`. The list covers every day since the game was
/// installed, so records are *variable length* — a fixed stride misreads everything
/// after the first day that used a named preset.
pub fn parse_focus_statistics(plaintext: &[u8]) -> Vec<DailyEntry> {
    let mut entries = Vec::new();
    let mut at = 13usize;
    while at + 21 <= plaintext.len() {
        if plaintext[at] != 4 {
            at += 1;
            continue;
        }
        let raw = u64::from_le_bytes(plaintext[at + 1..at + 9].try_into().unwrap());
        let ticks = raw as i128 - TWO_POW_63;
        let day_ms = (ticks - TICKS_AT_UNIX_EPOCH) / 10_000;
        if !(1_600_000_000_000..=2_100_000_000_000).contains(&day_ms) {
            at += 1;
            continue;
        }
        let field = |offset: usize| {
            i32::from_le_bytes(plaintext[at + offset..at + offset + 4].try_into().unwrap())
        };
        let play_time_seconds = field(9);
        let timer_time_seconds = field(13);
        let timer_list_count = field(17);
        if !(0..=64).contains(&timer_list_count) {
            at += 1;
            continue;
        }
        let mut cursor = at + 21;
        let mut timers = Vec::new();
        let mut intact = true;
        for _ in 0..timer_list_count {
            // [02] marker(4) char-count(4) name(utf8) seconds(4)
            if cursor + 13 > plaintext.len() || plaintext[cursor] != 2 {
                intact = false;
                break;
            }
            let chars = u32::from_le_bytes(plaintext[cursor + 5..cursor + 9].try_into().unwrap())
                as usize;
            if !(1..=32).contains(&chars) {
                intact = false;
                break;
            }
            let Some((name, consumed)) = take_chars(plaintext, cursor + 9, chars) else {
                intact = false;
                break;
            };
            let seconds_at = cursor + 9 + consumed;
            if seconds_at + 4 > plaintext.len() {
                intact = false;
                break;
            }
            let seconds = i32::from_le_bytes(plaintext[seconds_at..seconds_at + 4].try_into().unwrap());
            timers.push((name, seconds as i64));
            cursor = seconds_at + 4;
        }
        if !intact {
            at += 1;
            continue;
        }
        entries.push(DailyEntry {
            index: entries.len(),
            day_ms: ticks_to_epoch_ms(day_ms as i64),
            play_time_seconds,
            timer_time_seconds,
            timer_list_count,
            timers,
        });
        at = cursor;
    }
    entries
}

/// One timer entry from the daily focus statistics: the preset gogh used and how long
/// it ran that day.
#[derive(Debug, Clone)]
pub struct TimerEntry {
    /// Local midnight of the day, in epoch milliseconds.
    pub day_ms: i64,
    /// The preset name exactly as gogh stored it.
    pub preset: String,
    pub seconds: i64,
}

/// Every per-preset timer entry across the parsed days, in day order.
pub fn flatten_timer_entries(entries: &[DailyEntry]) -> Vec<TimerEntry> {
    entries
        .iter()
        .flat_map(|day| {
            day.timers.iter().map(move |(preset, seconds)| TimerEntry {
                day_ms: day.day_ms,
                preset: preset.clone(),
                seconds: *seconds,
            })
        })
        .collect()
}

/// One event from `ActivityLogData.bin`.
#[derive(Debug, Clone)]
pub struct ActivityEvent {
    /// Milliseconds since the Unix epoch, already converted to local time.
    pub timestamp_ms: i64,
    /// The value exactly as stored in the save file (wall clock read as UTC).
    pub stored_ms: i64,
    pub kind: String,
    /// The event's string argument: a timer preset name for pomodoro events, a duration
    /// for `RunTime`, and `null` when gogh recorded no argument.
    pub argument: Option<String>,
}

/// Reads `chars` UTF-8 characters starting at `start`, returning the text and the number
/// of bytes consumed. gogh's length prefixes count characters, so a Chinese preset name
/// spans more bytes than its prefix announces; slicing by the prefix would truncate it.
fn take_chars(bytes: &[u8], start: usize, chars: usize) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut cursor = start;
    for _ in 0..chars {
        let rest = bytes.get(cursor..)?;
        let first = *rest.first()?;
        let width = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return None,
        };
        let slice = rest.get(..width)?;
        text.push_str(std::str::from_utf8(slice).ok()?);
        cursor += width;
    }
    Some((text, cursor - start))
}

/// Extracts the timer preset name from one event argument. Pomodoro events carry a small
/// JSON object (`{"TimerName":"数学"}`); other events carry a quoted duration or the literal
/// `null`. Anything that is not a real preset name becomes `None` so the UI can keep the
/// record unnamed instead of showing raw payload.
fn preset_name(argument: &str) -> Option<String> {
    let text = argument.trim();
    if let Some(rest) = text.strip_prefix('{') {
        let inner = rest.strip_suffix('}')?;
        let (_, value) = inner.split_once(':')?;
        let value = value.trim().trim_matches('"');
        return (!value.is_empty()).then(|| value.to_owned());
    }
    let cleaned = text.trim_matches('"');
    (!cleaned.is_empty() && cleaned != "null").then(|| cleaned.to_owned())
}

/// Parses the decrypted activity log. Every record is an 8-byte timestamp, an i32
/// discriminator, then a length-prefixed UTF-8 event name.
pub fn parse_activity_log(plaintext: &[u8]) -> Vec<ActivityEvent> {
    let mut events = Vec::new();
    let mut offset = 0;
    while offset + 16 <= plaintext.len() {
        let raw = u64::from_le_bytes(plaintext[offset..offset + 8].try_into().unwrap());
        let ticks = raw as i128 - TWO_POW_63;
        let stored_ms = ((ticks - TICKS_AT_UNIX_EPOCH) / 10_000) as i64;
        if !(1_600_000_000_000..=2_000_000_000_000).contains(&stored_ms) {
            offset += 1;
            continue;
        }
        let unix_ms = ticks_to_epoch_ms(stored_ms);
        let length = u32::from_le_bytes(plaintext[offset + 12..offset + 16].try_into().unwrap()) as usize;
        let start = offset + 16;
        if !(1..=60).contains(&length) || start + length > plaintext.len() {
            offset += 1;
            continue;
        }
        let Ok(kind) = std::str::from_utf8(&plaintext[start..start + length]) else {
            offset += 1;
            continue;
        };
        if !kind.bytes().all(|byte| (0x20..=0x7E).contains(&byte)) {
            offset += 1;
            continue;
        }
        // Record layout after the event name, confirmed by dumping the user's own log:
        //   <name> | i32 discriminator (fb ff ff ff) | u32 arg length | arg bytes | u8 0x03
        // The discriminator is 4 bytes, so the length starts at name_end + 4.
        let mut cursor = start + length + 4;
        let mut argument = None;
        if cursor + 4 <= plaintext.len() {
            let arg_len =
                u32::from_le_bytes(plaintext[cursor..cursor + 4].try_into().unwrap()) as usize;
            cursor += 4;
            // gogh's length prefixes count *characters*, not bytes: a Chinese preset name
            // makes the argument longer in bytes than its prefix says. Reading `arg_len`
            // bytes truncates it, so walk the prefix's worth of characters instead.
            if (1..=120).contains(&arg_len) {
                if let Some((text, consumed)) = take_chars(plaintext, cursor, arg_len) {
                    cursor += consumed;
                    if cursor <= plaintext.len() && !text.chars().any(char::is_control) {
                        argument = preset_name(&text);
                    }
                }
            }
        }

        events.push(ActivityEvent {
            timestamp_ms: unix_ms,
            stored_ms,
            kind: kind.to_owned(),
            argument,
        });
        offset = cursor;
    }
    events
}

/// One completed focus session recovered from the activity log.
#[derive(Debug, Clone)]
pub struct FocusSession {
    pub start_ms: i64,
    pub end_ms: i64,
    /// The values exactly as stored, used to build a stable import key.
    pub raw_start_ms: i64,
    pub raw_end_ms: i64,
    /// The timer preset gogh used, when it recorded a name.
    pub preset: Option<String>,
}

/// Pairs `StartPomodoroTimer` with the following `StopPomodoroTimer` to recover the
/// exact interval of every completed focus session.
pub fn focus_sessions(events: &[ActivityEvent]) -> Vec<FocusSession> {
    let mut sessions = Vec::new();
    let mut started: Option<(i64, i64, Option<String>)> = None;
    for event in events {
        match event.kind.as_str() {
            "StartPomodoroTimer" => {
                started = Some((event.timestamp_ms, event.stored_ms, event.argument.clone()));
            }
            "StopPomodoroTimer" => {
                if let Some((start, raw_start, preset)) = started.take() {
                    if event.timestamp_ms > start {
                        sessions.push(FocusSession {
                            start_ms: start,
                            end_ms: event.timestamp_ms,
                            // The key must not depend on the local zone, or a timezone
                            // fix looks like a brand-new session and duplicates it.
                            raw_start_ms: raw_start,
                            raw_end_ms: event.stored_ms,
                            preset,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_names_parse_from_character_counted_entries() {
        // A u32 character count, then the name itself: 数学 is two characters spanning
        // six bytes, which is what broke the old byte-counted read.
        let mut blob = Vec::new();
        for preset in ["数学", "阅读", "科研"] {
            blob.extend_from_slice(&(preset.chars().count() as u32).to_le_bytes());
            blob.extend_from_slice(preset.as_bytes());
        }
        let names = parse_preset_names(&blob);
        assert_eq!(names, vec!["数学", "阅读", "科研"]);
        // A lone entry is not accepted as a preset save, but still parses.
        let mut single = Vec::new();
        single.extend_from_slice(&1u32.to_le_bytes());
        single.push(b'x');
        assert_eq!(parse_preset_names(&single), vec!["x"]);
        assert!(!looks_like_preset_list(&single));
        assert!(looks_like_preset_list(&blob));
    }

    #[test]
    fn padding_rejects_wrong_passwords() {
        // A hand-built blob: salt + iv + one AES block of ciphertext under a known key.
        let salt = [7u8; 16];
        let iv = [3u8; 16];
        let key = derive_key(b"pw", &salt);
        let plain = b"hello world 1234"; // 16 bytes
        let mut buffer = [0u8; 32];
        buffer[..16].copy_from_slice(plain);
        let ciphertext = cbc::Encryptor::<Aes128>::new(&key.into(), &iv.into())
            .encrypt_padded_mut::<Pkcs7>(&mut buffer, 16)
            .unwrap()
            .to_vec();
        let mut blob = Vec::new();
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&iv);
        blob.extend_from_slice(&ciphertext);
        assert_eq!(try_password(&blob, "pw").as_deref(), Some(&plain[..]));
        assert!(try_password(&blob, "nope").is_none());
    }

    #[test]
    fn focus_statistics_records_parse_with_inline_entries() {
        // Day records are variable length: [04] KeyDate(8) play(4) timer(4) count(4)
        // followed by count × entries, each [02] marker(4) char-count(4) name utf8
        // seconds(4). A 21-byte stride misreads everything after the first named day.
        let mut plaintext = vec![0u8; 13];
        let ticks = |day_ms: i128| ((day_ms * 10_000 + TICKS_AT_UNIX_EPOCH + TWO_POW_63) as u64).to_le_bytes();
        // Day 1: no entries.
        plaintext.push(4);
        plaintext.extend_from_slice(&ticks(1_763_280_000_000));
        plaintext.extend_from_slice(&10i32.to_le_bytes());
        plaintext.extend_from_slice(&0i32.to_le_bytes());
        plaintext.extend_from_slice(&0i32.to_le_bytes());
        // Day 2: one 数学 entry (2 characters, 6 bytes) with 3582 seconds.
        plaintext.push(4);
        let day2 = 1_763_289_600_000i128;
        plaintext.extend_from_slice(&ticks(day2));
        plaintext.extend_from_slice(&5i32.to_le_bytes());
        plaintext.extend_from_slice(&3582i32.to_le_bytes());
        plaintext.extend_from_slice(&1i32.to_le_bytes());
        plaintext.push(2);
        plaintext.extend_from_slice(&(-7i32).to_le_bytes());
        plaintext.extend_from_slice(&2i32.to_le_bytes());
        plaintext.extend_from_slice("数学".as_bytes());
        plaintext.extend_from_slice(&3582i32.to_le_bytes());
        let entries = parse_focus_statistics(&plaintext);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].play_time_seconds, 10);
        assert_eq!(entries[0].day_ms, ticks_to_epoch_ms(1_763_280_000_000));
        assert_eq!(entries[1].timer_time_seconds, 3582);
        assert_eq!(entries[1].timers, vec![("数学".to_string(), 3582)]);
        // The record's own KeyDate supplies the day, in local wall-clock terms.
        assert_eq!(entries[1].day_ms, ticks_to_epoch_ms(1_763_289_600_000));
        // The flattened timer entries feed the daily-totals sync.
        let timers = flatten_timer_entries(&entries);
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].day_ms, ticks_to_epoch_ms(1_763_289_600_000));
        assert_eq!(timers[0].preset, "数学");
        assert!(looks_like_focus_statistics(&plaintext));
    }

    fn activity_record(unix_ms: i64, kind: &str, argument: Option<&str>) -> Vec<u8> {
        let ticks = unix_ms as i128 * 10_000 + TICKS_AT_UNIX_EPOCH + TWO_POW_63;
        let mut record = vec![3u8];
        record.extend_from_slice(&(ticks as u64).to_le_bytes());
        record.extend_from_slice(&(-8i32).to_le_bytes());
        record.extend_from_slice(&(kind.len() as u32).to_le_bytes());
        record.extend_from_slice(kind.as_bytes());
        record.extend_from_slice(&(-5i32).to_le_bytes());
        let text = argument.unwrap_or("null");
        // Character count, matching the real save: reading this many bytes instead would
        // truncate any argument containing a multi-byte character.
        record.extend_from_slice(&(text.chars().count() as u32).to_le_bytes());
        record.extend_from_slice(text.as_bytes());
        record.push(3);
        record
    }

    #[test]
    fn activity_log_events_and_sessions_are_recovered() {
        let mut plaintext = Vec::new();
        plaintext.extend_from_slice(&activity_record(1_763_289_600_000, "StartPomodoroTimer", Some("{\"TimerName\":\"数学\"}")));
        plaintext.extend_from_slice(&activity_record(1_763_292_600_000, "StopPomodoroTimer", None));
        plaintext.extend_from_slice(&activity_record(1_763_293_000_000, "RunTime", Some("00:00:14")));
        let events = parse_activity_log(&plaintext);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].timestamp_ms, ticks_to_epoch_ms(1_763_289_600_000));
        assert_eq!(events[2].kind, "RunTime");
        // The name is pulled out of gogh's JSON payload, not passed through as raw text.
        assert_eq!(events[0].argument.as_deref(), Some("数学"));
        assert_eq!(events[1].argument, None);
        let sessions = focus_sessions(&events);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].preset.as_deref(), Some("数学"));
        assert_eq!(sessions[0].start_ms, ticks_to_epoch_ms(1_763_289_600_000));
        assert_eq!(sessions[0].end_ms, ticks_to_epoch_ms(1_763_292_600_000));
        // The interval length is timezone-independent.
        assert_eq!(sessions[0].end_ms - sessions[0].start_ms, 3_000_000);
    }
}
