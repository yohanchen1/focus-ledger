use std::{collections::HashMap, path::Path, time::Duration};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::{classifier::{self, Project}, decrypt, nudge, rpg};

pub type LedgerResult<T> = Result<T, String>;
pub const MINUTE_MS: i64 = 60_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: i64,
    pub(crate) start_ms: i64,
    pub(crate) end_ms: i64,
    pub(crate) project_id: Option<i64>,
    pub(crate) note: String,
    is_imported: bool,
    pub(crate) source_name: Option<String>,
    source_color: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockEdit {
    id: Option<i64>,
    start_ms: i64,
    end_ms: i64,
    project_id: Option<i64>,
    note: String,
    /// The session's display name. gogh stores none for most saves, so the user can
    /// name a block here and it is remembered for the same timer name next time.
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionEdit {
    id: i64,
    minutes: Option<u32>,
    #[serde(default, deserialize_with = "requested_project")]
    project_id: Option<Option<i64>>,
    note: Option<String>,
}

fn requested_project<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<i64>>, D::Error> {
    // An omitted field keeps the current project. Explicit null clears it.
    Option::<i64>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyTotal {
    day_ms: i64,
    source_name: Option<String>,
    seconds: i64,
}

#[derive(Clone, Copy)]
pub struct SourceLabel<'a> {
    pub name: Option<&'a str>,
    pub color: Option<&'a str>,
}

pub struct Session<'a> {
    pub key: &'a str,
    pub start_ms: i64,
    pub end_ms: i64,
    pub label: SourceLabel<'a>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSession {
    id: i64,
    start_ms: i64,
    end_ms: i64,
    preset: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectEdit {
    id: Option<i64>,
    name: String,
    emoji: String,
    shortcut: String,
    color: String,
    /// Anchor phrases for the local BGE embedding model (the `keywords` column).
    #[serde(default, rename = "bgeKeywords", alias = "keywords")]
    pub bge_keywords: String,
    /// Natural-language rule for the LLM engine.
    #[serde(default, rename = "llmPrompt")]
    pub llm_prompt: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub snap_minutes: u32,
    pub blur_pixels: u32,
    pub glass_opacity: u32,
    /// The original image the user picked.
    pub wallpaper_path: Option<String>,
    /// The pre-blurred backdrop shown behind the panels. Baking it once here means
    /// the UI never runs a blur filter per frame.
    pub baked_wallpaper_path: Option<String>,
    pub semantic_model_enabled: bool,
    /// Optional cloud/local LLM classifier. Off unless the user configures it.
    pub llm_enabled: bool,
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    /// Accent colour for controls, and how strongly blocks take their project tint.
    pub accent_color: String,
    pub event_tint: u32,
    pub block_radius: u32,
    /// gogh's own timer preset names, discovered once and cached as a JSON array.
    pub gogh_presets: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    projects: Vec<ProjectEdit>,
    blocks: Vec<Block>,
    pending: Vec<PendingSession>,
    daily_totals: Vec<DailyTotal>,
    fallback_project_id: i64,
    pub(crate) preferences: Preferences,
}

pub struct Ledger {
    connection: Connection,
    fallback_project_id: i64,
}

const BLOCK_COLUMNS: &str = "id, start_ms, end_ms, project_id, note, is_imported, source_name, source_color";

fn db<T>(result: rusqlite::Result<T>) -> LedgerResult<T> {
    result.map_err(|error| error.to_string())
}

/// Standard base64, used to keep the cached save keys out of plain sight on disk.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(triple >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[triple as usize & 63] as char } else { '=' });
    }
    out
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        Some(match byte {
            b'A'..=b'Z' => (byte - b'A') as u32,
            b'a'..=b'z' => (byte - b'a') as u32 + 26,
            b'0'..=b'9' => (byte - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    let bytes: Vec<u8> = text.bytes().filter(|byte| *byte != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut buffer = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            buffer |= value(*byte)? << (18 - 6 * index);
        }
        out.push((buffer >> 16) as u8);
        if chunk.len() > 2 {
            out.push((buffer >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(buffer as u8);
        }
    }
    Some(out)
}

fn block_from_row(row: &Row<'_>) -> rusqlite::Result<Block> {
    Ok(Block {
        id: row.get(0)?,
        start_ms: row.get(1)?,
        end_ms: row.get(2)?,
        project_id: row.get(3)?,
        note: row.get(4)?,
        is_imported: row.get(5)?,
        source_name: row.get(6)?,
        source_color: row.get(7)?,
    })
}

fn valid_interval(start_ms: i64, end_ms: i64) -> LedgerResult<()> {
    const CALENDAR_LIMIT: i64 = 8_640_000_000_000_000;
    let range = -CALENDAR_LIMIT..=CALENDAR_LIMIT;
    if !range.contains(&start_ms)
        || !range.contains(&end_ms)
        || start_ms >= end_ms
        || start_ms % MINUTE_MS != 0
        || end_ms % MINUTE_MS != 0
    {
        return Err(
            "Choose a start and end on whole minutes, with the end after the start.".into(),
        );
    }
    Ok(())
}

fn get_block(connection: &Connection, id: i64) -> LedgerResult<Block> {
    db(connection
        .query_row(
            &format!("SELECT {BLOCK_COLUMNS} FROM blocks WHERE id = ?1"),
            [id],
            block_from_row,
        )
        .optional())?
    .ok_or_else(|| "That block no longer exists.".into())
}

fn insert_block(connection: &Connection, block: &BlockEdit, source: Option<SourceLabel<'_>>) -> LedgerResult<Block> {
    let name = source
        .and_then(|label| label.name)
        .or(block.name.as_deref())
        .filter(|name| classifier::timer_name(Some(name)).is_some());
    let color = source.and_then(|label| label.color).filter(|color| valid_color(color));
    db(connection.execute(
        "INSERT INTO blocks (start_ms, end_ms, project_id, note, is_imported, source_name, source_color)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![block.start_ms, block.end_ms, block.project_id, block.note, source.is_some(), name, color],
    ))?;
    get_block(connection, connection.last_insert_rowid())
}

fn valid_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|hex| {
        hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

fn infer_project_attribute(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if ["体能", "锻炼", "运动", "健身", "力线", "跑步", "力量", "体育", "gym", "workout"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "str";
    }
    if ["作息", "睡眠", "健康", "冥想", "习惯", "早起", "早睡", "护肝", "自律", "health"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "con";
    }
    if ["小说", "写作", "灵感", "阅读", "娱乐", "探索", "设计", "音乐", "乐理", "创作", "画"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "per";
    }
    "int"
}

fn update_block(connection: &Connection, id: i64, block: &BlockEdit) -> LedgerResult<()> {
    // Only an explicit name overwrites the recorded one; None keeps whatever gogh gave.
    if let Some(name) = block.name.as_deref() {
        let trimmed = classifier::timer_name(Some(name));
        db(connection.execute(
            "UPDATE blocks SET source_name = ?1 WHERE id = ?2", params![trimmed, id],
        ))?;
    }
    db(connection.execute(
        "UPDATE blocks SET start_ms = ?1, end_ms = ?2, project_id = ?3, note = ?4 WHERE id = ?5",
        params![block.start_ms, block.end_ms, block.project_id, block.note, id],
    ))?;
    Ok(())
}

fn project_exists(connection: &Connection, id: i64) -> bool {
    connection
        .query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)", [id], |row| row.get(0))
        .unwrap_or(false)
}

/// Local hour of day for an epoch-millisecond timestamp.
fn local_hour(ms: i64) -> u32 {
    use chrono::Timelike;
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|time| time.with_timezone(&chrono::Local).hour())
        .unwrap_or(12)
}

/// Local midnight of an instant, matching how `daily_totals.day_ms` is stored.
fn local_day_ms(ms: i64) -> i64 {
    use chrono::TimeZone;
    let Some(time) = chrono::Local.timestamp_millis_opt(ms).single() else { return 0 };
    let Some(midnight) = time.date_naive().and_hms_opt(0, 0, 0) else { return 0 };
    midnight
        .and_local_timezone(chrono::Local)
        .earliest()
        .map(|day| day.timestamp_millis())
        .unwrap_or(0)
}

/// Re-reads imported block timestamps after the local-time correction.
///
/// Earlier builds treated gogh's stored wall-clock ticks as UTC, which placed every
/// imported session eight hours late (a 18:40 session landed at 02:39 the next day).
/// The source keys still carry the raw values, so the blocks can be rebuilt exactly.
fn fix_import_times(connection: &Connection) -> LedgerResult<()> {
    let mut statement = db(connection.prepare(
        "SELECT b.id, i.source_key FROM blocks b
         JOIN imported_sessions i ON i.block_id = b.id
         WHERE i.source_key LIKE 'gogh-activity:%'",
    ))?;
    let rows: Vec<(i64, String)> = db(db(statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    }))?.collect())?;
    drop(statement);
    for (id, key) in rows {
        let Some((raw_start, raw_end)) = key.strip_prefix("gogh-activity:").and_then(|rest| rest.split_once(':')) else {
            continue;
        };
        let (Ok(raw_start), Ok(raw_end)) = (raw_start.parse::<i64>(), raw_end.parse::<i64>()) else {
            continue;
        };
        let start = decrypt::ticks_to_epoch_ms(raw_start);
        let end = decrypt::ticks_to_epoch_ms(raw_end);
        let start_ms = start.div_euclid(MINUTE_MS) * MINUTE_MS;
        let minutes = ((end - start) / MINUTE_MS).max(1);
        db(connection.execute(
            "UPDATE blocks SET start_ms = ?1, end_ms = ?2 WHERE id = ?3",
            params![start_ms, start_ms + minutes * MINUTE_MS, id],
        ))?;
    }
    // Daily totals are derived data: clearing them lets the next sync rewrite the
    // correct local day instead of keeping the shifted rows.
    db(connection.execute("DELETE FROM daily_totals", []))?;
    Ok(())
}

fn ensure_fallback_project(connection: &Connection) -> LedgerResult<i64> {
    let configured: Option<i64> = db(connection.query_row(
        "SELECT fallback_project_id FROM preferences WHERE id = 1", [], |row| row.get(0),
    ))?;
    if let Some(id) = configured {
        return Ok(id);
    }
    let existing = db(connection.query_row(
        "SELECT id FROM projects WHERE name = '其他' ORDER BY id LIMIT 1", [], |row| row.get(0),
    ).optional())?;
    let id = if let Some(id) = existing {
        id
    } else {
        db(connection.execute(
            "INSERT INTO projects (name, emoji, shortcut, color) VALUES (
                '其他', '◌', CASE WHEN EXISTS (SELECT 1 FROM projects WHERE shortcut = '0')
                THEN '' ELSE '0' END, '#7C8794'
             )", [],
        ))?;
        connection.last_insert_rowid()
    };
    db(connection.execute("UPDATE preferences SET fallback_project_id = ?1 WHERE id = 1", [id]))?;
    Ok(id)
}

fn migrate_legacy_aggregates(connection: &Connection) -> LedgerResult<()> {
    // Retain every existing block. Move the recognizably generated rows out of the
    // timeline while keeping their durations visible as daily totals.
    let mut statement = db(connection.prepare(
        "SELECT b.id, b.start_ms, b.end_ms, b.note, i.source_key
         FROM blocks b JOIN imported_sessions i ON i.block_id = b.id
         WHERE i.source_key LIKE 'gogh-preset:%' AND b.project_id IS NULL",
    ))?;
    let rows = db(statement.query_map([], |row| Ok((
        row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?,
        row.get::<_, String>(3)?, row.get::<_, String>(4)?,
    ))))?;
    for row in rows {
        let (id, start, end, note, key) = db(row)?;
        let Some((day, preset)) = key.strip_prefix("gogh-preset:").and_then(|key| key.split_once(':')) else {
            continue;
        };
        let Ok(day_ms) = day.parse::<i64>() else { continue };
        if note != preset || day_ms.checked_add(9 * 60 * MINUTE_MS) != Some(start) {
            continue;
        }
        db(connection.execute(
            "INSERT OR IGNORE INTO daily_totals (day_ms, preset, seconds) VALUES (?1, ?2, ?3)",
            params![day_ms, preset, (end - start) / 1000],
        ))?;
        db(connection.execute("UPDATE blocks SET archived_aggregate = 1 WHERE id = ?1", [id]))?;
    }
    Ok(())
}

impl Ledger {
    pub fn open(path: &Path) -> LedgerResult<Self> {
        let connection = db(Connection::open(path))?;
        db(connection.busy_timeout(Duration::from_secs(5)))?;
        db(connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA wal_autocheckpoint = 200;
             BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS projects (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL,
                 emoji TEXT NOT NULL,
                 shortcut TEXT NOT NULL COLLATE NOCASE UNIQUE,
                 color TEXT NOT NULL,
                 keywords TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS label_mapping (
                 label TEXT PRIMARY KEY,
                 project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE
             );
             CREATE TABLE IF NOT EXISTS blocks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
                 project_id INTEGER REFERENCES projects(id),
                 note TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS blocks_start ON blocks(start_ms, id);
             CREATE TABLE IF NOT EXISTS imported_sessions (
                source_key TEXT PRIMARY KEY,
                block_id INTEGER REFERENCES blocks(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS focus_sessions (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 source_key TEXT NOT NULL UNIQUE,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
                 placed INTEGER NOT NULL DEFAULT 0 CHECK (placed IN (0, 1))
             );
             CREATE TABLE IF NOT EXISTS preferences (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 snap_minutes INTEGER NOT NULL,
                 blur_pixels INTEGER NOT NULL,
                 glass_opacity INTEGER NOT NULL,
                 wallpaper_path TEXT
             );
             CREATE TABLE IF NOT EXISTS daily_totals (
                 day_ms INTEGER NOT NULL,
                 preset TEXT NOT NULL,
                 seconds INTEGER NOT NULL CHECK (seconds > 0),
                 PRIMARY KEY (day_ms, preset)
             );
             CREATE TABLE IF NOT EXISTS rpg_profile (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 mode TEXT NOT NULL DEFAULT 'standalone',
                 habitica_user_id TEXT,
                 habitica_username TEXT,
                 day_start_hour INTEGER NOT NULL DEFAULT 4,
                 hp REAL NOT NULL DEFAULT 50.0,
                 max_hp REAL NOT NULL DEFAULT 50.0,
                 exp REAL NOT NULL DEFAULT 0.0,
                 to_next_level REAL NOT NULL DEFAULT 150.0,
                 gp REAL NOT NULL DEFAULT 0.0,
                 lvl INTEGER NOT NULL DEFAULT 1,
                 active_boss_key TEXT NOT NULL DEFAULT 'boss_procrastination_dragon',
                 boss_hp REAL NOT NULL DEFAULT 300.0,
                 boss_max_hp REAL NOT NULL DEFAULT 300.0,
                 last_cron_date TEXT
             );
             CREATE TABLE IF NOT EXISTS project_contracts (
                 project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                 contract_type TEXT NOT NULL DEFAULT 'elective',
                 target_minutes INTEGER NOT NULL DEFAULT 60,
                 difficulty REAL NOT NULL DEFAULT 1.5,
                 weekdays_mask INTEGER NOT NULL DEFAULT 127,
                 cloud_alias TEXT UNIQUE
             );
             CREATE TABLE IF NOT EXISTS rpg_sync_ledger (
                 logical_date TEXT NOT NULL,
                 slot_key TEXT NOT NULL,
                 minutes_snapshot INTEGER NOT NULL,
                 synced_cloud INTEGER NOT NULL DEFAULT 0,
                 reward_json TEXT,
                 created_at INTEGER NOT NULL,
                 PRIMARY KEY (logical_date, slot_key)
             );
             INSERT OR IGNORE INTO rpg_profile (id) VALUES (1);",
        ))?;
        let mut migrate_totals = false;
        for (table, column, definition) in [
            ("focus_sessions", "preset", "preset TEXT"),
            ("projects", "keywords", "keywords TEXT NOT NULL DEFAULT ''"),
            ("projects", "seeded", "seeded INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "semantic_model_enabled", "semantic_model_enabled INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "fallback_project_id", "fallback_project_id INTEGER REFERENCES projects(id)"),
            ("preferences", "time_rules_enabled", "time_rules_enabled INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "time_rule_night", "time_rule_night INTEGER REFERENCES projects(id)"),
            ("preferences", "baked_wallpaper_path", "baked_wallpaper_path TEXT"),
            ("preferences", "times_fixed", "times_fixed INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "seed_version", "seed_version INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "dedupe_done", "dedupe_done INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "llm_enabled", "llm_enabled INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "llm_base_url", "llm_base_url TEXT NOT NULL DEFAULT ''"),
            ("preferences", "llm_api_key", "llm_api_key TEXT NOT NULL DEFAULT ''"),
            ("preferences", "llm_model", "llm_model TEXT NOT NULL DEFAULT ''"),
            ("preferences", "accent_color", "accent_color TEXT NOT NULL DEFAULT '#E8B15C'"),
            ("preferences", "event_tint", "event_tint INTEGER NOT NULL DEFAULT 22"),
            ("preferences", "block_radius", "block_radius INTEGER NOT NULL DEFAULT 6"),
            ("preferences", "gogh_presets", "gogh_presets TEXT NOT NULL DEFAULT ''"),
            ("preferences", "gogh_keys", "gogh_keys TEXT NOT NULL DEFAULT ''"),
            ("projects", "bge_keywords", "bge_keywords TEXT NOT NULL DEFAULT ''"),
            ("projects", "llm_prompt", "llm_prompt TEXT NOT NULL DEFAULT ''"),
            ("preferences", "time_rule_morning", "time_rule_morning INTEGER REFERENCES projects(id)"),
            ("preferences", "time_rule_afternoon", "time_rule_afternoon INTEGER REFERENCES projects(id)"),
            ("preferences", "time_rule_evening", "time_rule_evening INTEGER REFERENCES projects(id)"),
            ("blocks", "is_imported", "is_imported INTEGER NOT NULL DEFAULT 0"),
            ("blocks", "source_name", "source_name TEXT"),
            ("blocks", "source_color", "source_color TEXT"),
            ("blocks", "archived_aggregate", "archived_aggregate INTEGER NOT NULL DEFAULT 0"),
            ("rpg_profile", "auto_alloc_strategy", "auto_alloc_strategy TEXT NOT NULL DEFAULT 'manual'"),
            ("project_contracts", "attribute", "attribute TEXT NOT NULL DEFAULT ''"),
            ("project_contracts", "bound_task_id", "bound_task_id TEXT"),
            ("project_contracts", "bound_task_text", "bound_task_text TEXT"),
            ("project_contracts", "chunk_minutes", "chunk_minutes INTEGER NOT NULL DEFAULT 25"),
            ("preferences", "nudge_enabled", "nudge_enabled INTEGER NOT NULL DEFAULT 0"),
            ("preferences", "nudge_persona", "nudge_persona TEXT NOT NULL DEFAULT 'sarcastic'"),
            ("preferences", "nudge_custom_prompt", "nudge_custom_prompt TEXT NOT NULL DEFAULT ''"),
            ("preferences", "nudge_idle_minutes", "nudge_idle_minutes INTEGER NOT NULL DEFAULT 45"),
            ("preferences", "nudge_gogh_offline_minutes", "nudge_gogh_offline_minutes INTEGER NOT NULL DEFAULT 60"),
            ("preferences", "nudge_quiet_start", "nudge_quiet_start INTEGER NOT NULL DEFAULT 23"),
            ("preferences", "nudge_quiet_end", "nudge_quiet_end INTEGER NOT NULL DEFAULT 8"),
        ] {
            let present: bool = db(connection.query_row(
                &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = '{column}'"),
                [],
                |row| row.get::<_, i64>(0),
            ))? > 0;
            if !present {
                db(connection.execute(&format!("ALTER TABLE {table} ADD COLUMN {definition}"), []))?;
                migrate_totals |= column == "archived_aggregate";
            }
        }
        // The three shipped defaults, seeded only on a brand-new database.
        db(connection.execute_batch(
            "INSERT OR IGNORE INTO projects (id, name, emoji, shortcut, color, keywords, seeded)
             SELECT * FROM (
                 SELECT 1, '数学学习', '📐', '1', '#0B8043', '数学,高数,线代,数分,考研,刷题,证明', 1
                 UNION ALL SELECT 2, 'AI 编程', '✨', '2', '#176AA0', 'AI,论文,代码,实验,算法,LeetCode', 1
                 UNION ALL SELECT 3, '小说写作', '✍️', '3', '#E67C73', '小说,码字,大纲,创作,剧情,人物设定', 1
             ) WHERE NOT EXISTS (SELECT 1 FROM preferences WHERE id = 1);",
        ))?;
        // Seed the two prompt fields for the shipped projects, once per seed version,
        // so a later upgrade never overwrites a name the user edited themselves.
        let seed_version: i64 = db(connection.query_row(
            "SELECT COALESCE(seed_version, 0) FROM preferences WHERE id = 1", [], |row| row.get(0),
        )).unwrap_or(0);
        if seed_version < 2 {
            const SEEDS: [(&str, &str, &str, &str); 3] = [
                (
                    "数学学习", "📐", "#0B8043",
                    "数学考研,高等数学,线性代数,高等代数,数学分析,定理证明,刷题与习题,错题整理|||归类所有数学学习与考研复习任务，包括高等数学、线性代数、高等代数、数学分析的教材习题、定理证明、真题模考与错题整理。若计时器名称较模糊（如“刷题”、“看书”、“第三章”）且专注开始时间在上午，优先归入本项目。",
                ),
                (
                    "AI 编程", "✨", "#176AA0",
                    "人工智能,深度学习,机器学习,论文阅读,论文写作,arXiv,PyTorch,实验调参,算法刷题,LeetCode,Codeforces,写代码,调试|||归类所有人工智能与编程开发任务，包括深度学习与机器学习理论、论文阅读与写作、实验调参、Kaggle 竞赛、算法练习以及软件开发与调试。",
                ),
                (
                    "小说写作", "✍️", "#E67C73",
                    "小说写作,码字,大纲构思,人物设定,世界观,剧情推敲,修文改稿|||归类所有小说与文学写作任务，包括正文码字、大纲与世界观构思、人物设定、剧情推敲及修文改稿。若计时器名称为“第X章”、“码字”、“存稿”或晚间进行文学构思，归入本项目。",
                ),
            ];
            for (name, emoji, _color, packed) in SEEDS {
                let (bge, prompt) = packed.split_once("|||").unwrap_or((packed, ""));
                db(connection.execute(
                    "UPDATE projects SET emoji = ?2, keywords = ?3, llm_prompt = ?4, seeded = 1
                     WHERE name = ?1",
                    params![name, emoji, bge, prompt],
                ))?;
            }
            db(connection.execute("UPDATE preferences SET seed_version = 2 WHERE id = 1", []))?;
        }
        db(connection.execute(
            "INSERT OR IGNORE INTO preferences (id, snap_minutes, blur_pixels, glass_opacity, wallpaper_path)
             VALUES (1, 5, 12, 72, NULL)", [],
        ))?;
        let fallback_project_id = ensure_fallback_project(&connection)?;
        if migrate_totals {
            migrate_legacy_aggregates(&connection)?;
            db(connection.execute(
                "UPDATE blocks SET is_imported = 1, project_id = COALESCE(project_id, ?1)
                 WHERE archived_aggregate = 0 AND id IN (SELECT block_id FROM imported_sessions)",
                [fallback_project_id],
            ))?;
        }
        let already_fixed: bool = db(connection.query_row(
            "SELECT times_fixed FROM preferences WHERE id = 1", [], |row| row.get(0),
        ))?;
        if !already_fixed {
            fix_import_times(&connection)?;
            db(connection.execute("UPDATE preferences SET times_fixed = 1 WHERE id = 1", []))?;
        }
        // The import key used to be derived from the converted timestamp, so the
        // timezone fix duplicated every session once. Keep the earliest block of each
        // identical interval and drop the rest.
        let deduped: bool = db(connection.query_row(
            "SELECT dedupe_done FROM preferences WHERE id = 1", [], |row| row.get(0),
        ))?;
        if !deduped {
            // Keep the row that actually carries a source name; only fall back to the
            // lowest id when neither has one. Keeping purely by id deleted the named
            // copy and left the anonymous one, which is what made named sessions show
            // up as 未命名.
            db(connection.execute(
                "DELETE FROM blocks WHERE id IN (
                     SELECT b.id FROM blocks b
                     JOIN blocks keep
                       ON keep.start_ms = b.start_ms
                      AND keep.end_ms = b.end_ms
                      AND keep.is_imported = 1
                      AND (
                            (keep.source_name IS NOT NULL AND b.source_name IS NULL)
                         OR (keep.source_name IS NULL AND b.source_name IS NULL
                             AND keep.project_id IS NOT NULL AND b.project_id IS NULL)
                         OR (keep.source_name IS NULL AND b.source_name IS NULL
                             AND COALESCE(keep.project_id, 0) = COALESCE(b.project_id, 0)
                             AND keep.id < b.id)
                      )
                     WHERE b.is_imported = 1
                 )", [],
            ))?;
            db(connection.execute(
                "DELETE FROM imported_sessions WHERE block_id IS NULL OR block_id NOT IN (SELECT id FROM blocks)", [],
            ))?;
            db(connection.execute("UPDATE preferences SET dedupe_done = 1 WHERE id = 1", []))?;
        }
        // An earlier parser sliced gogh's length-prefixed strings by bytes instead of
        // characters, so a Chinese preset name was truncated into raw JSON such as
        // `{"TimerName":"阅读`. Those values are not names; clear them so the corrected
        // parser can write the real name back on the next import.
        db(connection.execute(
            "UPDATE blocks SET source_name = NULL
             WHERE source_name IS NOT NULL
               AND (source_name LIKE '{%' OR source_name LIKE '%\"')",
            [],
        ))?;
        db(connection.execute_batch("COMMIT;"))?;
        // Keep the WAL file compact across restarts so it cannot accumulate megabytes
        // of stale frames on a small database.
        let _ = connection.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        Ok(Self { connection, fallback_project_id })
    }

    pub fn classifier_projects(&self) -> LedgerResult<Vec<Project>> {
        let mut statement = db(self.connection.prepare(
            "SELECT id, name, COALESCE(keywords, '') FROM projects ORDER BY id",
        ))?;
        let projects = db(db(statement.query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                keywords: row.get(2)?,
            })
        }))?.collect())?;
        Ok(projects)
    }

    pub fn remembered_project(&self, name: &str) -> Option<i64> {
        classifier::remembered(&self.connection, name)
    }

    pub fn remember_project(&mut self, name: &str, project_id: i64) -> LedgerResult<()> {
        classifier::remember(&self.connection, name, Some(project_id))
    }

    pub fn snapshot(&self) -> LedgerResult<Snapshot> {
        let mut blocks = db(self.connection.prepare(&format!(
            "SELECT {BLOCK_COLUMNS} FROM blocks WHERE archived_aggregate = 0 ORDER BY start_ms, id"
        )))?;
        let mut projects = db(self
            .connection
            .prepare("SELECT id, name, emoji, shortcut, color, COALESCE(keywords, ''), COALESCE(llm_prompt, '')
                      FROM projects ORDER BY id"))?;
        let mut pending = db(self.connection.prepare(
            "SELECT id, start_ms, end_ms, preset FROM focus_sessions WHERE placed = 0 ORDER BY end_ms, id",
        ))?;
        let blocks = db(db(blocks.query_map([], block_from_row))?.collect())?;
        let projects = db(db(projects.query_map([], |row| {
            Ok(ProjectEdit {
                id: row.get(0)?,
                name: row.get(1)?,
                emoji: row.get(2)?,
                shortcut: row.get(3)?,
                color: row.get(4)?,
                bge_keywords: row.get(5)?,
                llm_prompt: row.get(6)?,
            })
        }))?
        .collect())?;
        let pending = db(db(pending.query_map([], |row| {
            Ok(PendingSession {
                id: row.get(0)?,
                start_ms: row.get(1)?,
                end_ms: row.get(2)?,
                preset: row.get(3)?,
            })
        }))?
        .collect())?;
        let mut totals = db(self.connection.prepare(
            "SELECT day_ms, preset, seconds FROM daily_totals ORDER BY day_ms, preset",
        ))?;
        let daily_totals = db(db(totals.query_map([], |row| {
            let preset: String = row.get(1)?;
            Ok(DailyTotal {
                day_ms: row.get(0)?,
                source_name: classifier::timer_name(Some(&preset)).map(str::to_owned),
                seconds: row.get(2)?,
            })
        }))?.collect())?;
        Ok(Snapshot {
            blocks,
            projects,
            pending,
            daily_totals,
            fallback_project_id: self.fallback_project_id,
            preferences: self.preferences()?,
        })
    }

    pub fn save_block(&mut self, block: BlockEdit) -> LedgerResult<Block> {
        valid_interval(block.start_ms, block.end_ms)?;
        let Some(id) = block.id else {
            return insert_block(&self.connection, &block, None);
        };
        let transaction = db(self.connection.transaction())?;
        let previous = get_block(&transaction, id)?;
        let requested_project = block.project_id;
        let block = BlockEdit {
            project_id: requested_project.or(previous.is_imported.then_some(self.fallback_project_id)),
            ..block
        };
        update_block(&transaction, id, &block)?;
        if let Some(name) = previous.source_name.filter(|_| previous.project_id != block.project_id) {
            classifier::remember(&transaction, &name, requested_project)?;
        }
        let saved = get_block(&transaction, id)?;
        db(transaction.commit())?;
        Ok(saved)
    }

    pub fn update_completion(&mut self, edit: CompletionEdit) -> LedgerResult<Block> {
        let transaction = db(self.connection.transaction())?;
        let previous = get_block(&transaction, edit.id)?;
        let start_ms = edit.minutes.map_or(previous.start_ms, |minutes| {
            previous.end_ms - i64::from(minutes) * MINUTE_MS
        });
        valid_interval(start_ms, previous.end_ms)?;
        let block = BlockEdit {
            id: Some(edit.id),
            start_ms,
            end_ms: previous.end_ms,
            project_id: edit.project_id.unwrap_or(previous.project_id)
                .or(previous.is_imported.then_some(self.fallback_project_id)),
            note: edit.note.unwrap_or(previous.note),
            name: None,
        };
        update_block(&transaction, edit.id, &block)?;
        if let (Some(name), Some(project_id)) = (previous.source_name, edit.project_id) {
            classifier::remember(&transaction, &name, project_id)?;
        }
        let saved = get_block(&transaction, edit.id)?;
        db(transaction.commit())?;
        Ok(saved)
    }

    pub fn delete_block(&mut self, id: i64) -> LedgerResult<()> {
        let transaction = db(self.connection.transaction())?;
        db(transaction.execute("UPDATE imported_sessions SET block_id = NULL WHERE block_id = ?1", [id]))?;
        db(transaction.execute("DELETE FROM blocks WHERE id = ?1", [id]))?;
        db(transaction.commit())
    }

    pub fn split_block(&mut self, id: i64, split_ms: i64) -> LedgerResult<()> {
        let transaction = db(self.connection.transaction())?;
        let block = get_block(&transaction, id)?;
        valid_interval(block.start_ms, split_ms)?;
        valid_interval(split_ms, block.end_ms)?;
        db(transaction.execute(
            "UPDATE blocks SET end_ms = ?1 WHERE id = ?2",
            params![split_ms, id],
        ))?;
        insert_block(
            &transaction,
            &BlockEdit {
                id: None,
                start_ms: split_ms,
                end_ms: block.end_ms,
                project_id: block.project_id,
                note: block.note,
                name: Some(block.source_name.clone().unwrap_or_default()),
            },
            block.is_imported.then_some(SourceLabel {
                name: block.source_name.as_deref(),
                color: block.source_color.as_deref(),
            }),
        )?;
        db(transaction.commit())
    }

    pub fn merge_blocks(&mut self, id: i64, adjacent_id: i64) -> LedgerResult<()> {
        let transaction = db(self.connection.transaction())?;
        let block = get_block(&transaction, id)?;
        let adjacent = get_block(&transaction, adjacent_id)?;
        let (first, second) = if block.end_ms == adjacent.start_ms {
            (&block, &adjacent)
        } else if adjacent.end_ms == block.start_ms {
            (&adjacent, &block)
        } else {
            return Err("Choose a block that touches the start or end of this one.".into());
        };
        let note = if first.note == second.note {
            first.note.clone()
        } else {
            [first.note.trim(), second.note.trim()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let label = if block.is_imported { &block } else { &adjacent };
        db(transaction.execute(
            "UPDATE blocks SET start_ms = ?1, end_ms = ?2, project_id = ?3, note = ?4,
             is_imported = ?5, source_name = ?6, source_color = ?7 WHERE id = ?8",
            params![first.start_ms, second.end_ms, block.project_id.or(adjacent.project_id), note,
                    label.is_imported, label.source_name, label.source_color, id],
        ))?;
        db(transaction.execute(
            "UPDATE imported_sessions SET block_id = ?1 WHERE block_id = ?2", params![id, adjacent_id],
        ))?;
        db(transaction.execute("DELETE FROM blocks WHERE id = ?1", [adjacent_id]))?;
        db(transaction.commit())
    }

    /// Returns None for a new source key, or whether an existing record needed an update.
    /// Brings an already-imported block up to date with what gogh now reports, without
    /// touching a block the user has edited.
    ///
    /// Returns `(block_id, name_filled, changed)` when the source key is known: the name
    /// is filled in only while it is empty, `name_filled` tells the caller that the
    /// corrected parser just recovered a name so the project can be re-derived, and
    /// `changed` says whether anything moved at all.
    pub fn refresh_imported_session(&mut self, session: &Session<'_>) -> LedgerResult<Option<(i64, bool, bool)>> {
        let existing: Option<(Option<i64>, Option<String>, Option<String>)> = db(self
            .connection
            .query_row(
                "SELECT i.block_id, b.source_name, b.source_color
                 FROM imported_sessions i
                 LEFT JOIN blocks b ON b.id = i.block_id
                 WHERE i.source_key = ?1",
                [session.key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional())?;
        let Some((Some(block_id), cur_name, cur_color)) = existing else {
            return Ok(None);
        };
        let name = session.label.name.filter(|name| classifier::timer_name(Some(name)).is_some());
        let color = session.label.color.filter(|color| valid_color(color));
        let needs_block_update =
            (cur_name.is_none() && name.is_some()) || (cur_color.is_none() && color.is_some());
        let updated = if needs_block_update {
            db(self.connection.execute(
                "UPDATE blocks SET source_name = COALESCE(source_name, ?1), source_color = COALESCE(source_color, ?2)
                 WHERE id = ?3 AND ((source_name IS NULL AND ?1 IS NOT NULL) OR (source_color IS NULL AND ?2 IS NOT NULL))",
                params![name, color, block_id],
            ))?
        } else {
            0
        };
        // Avoid acquiring an implicit write transaction when there is no unplaced pending row.
        let has_unplaced: bool = db(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM focus_sessions WHERE source_key = ?1 AND placed = 0)",
            [session.key],
            |row| row.get(0),
        ))?;
        let consumed = if has_unplaced {
            db(self.connection.execute(
                "UPDATE focus_sessions SET placed = 1 WHERE source_key = ?1 AND placed = 0",
                [session.key],
            ))?
        } else {
            0
        };
        Ok(Some((block_id, updated > 0, updated > 0 || consumed > 0)))
    }

    /// Moves an imported block to a project the classifier identified, but only while it
    /// still sits on the automatic fallback, so a project the user picked by hand is
    /// never overwritten.
    pub fn refile_imported_block(&mut self, block_id: i64, project_id: i64) -> LedgerResult<bool> {
        let changed = db(self.connection.execute(
            "UPDATE blocks SET project_id = ?1
             WHERE id = ?2 AND is_imported = 1
               AND (project_id IS NULL OR project_id = ?3)",
            params![project_id, block_id, self.fallback_project_id],
        ))?;
        Ok(changed > 0)
    }

    /// Fills unnamed imported blocks from gogh's own per-day timer statistics.
    ///
    /// gogh's activity log omits the timer name for some sessions — for example inside
    /// multiplayer rooms — but the statistics cache still accumulates per-preset seconds
    /// for every day. Reconcile the two ledgers:
    ///
    /// 1. *Single unaccounted preset*: sum the durations of the day's already-named
    ///    sessions per preset; whatever seconds remain on a preset belong to the unnamed
    ///    sessions. When exactly one named preset has seconds left over, every unnamed
    ///    session of that day used it.
    /// 2. *Duration match*: with several presets left over, an unnamed session whose
    ///    duration matches exactly one preset's remaining seconds (±120 s of rounding)
    ///    claims that preset, which is then deducted from the pool.
    ///
    /// Only gogh-recorded data is consulted, and only `source_name IS NULL` blocks are
    /// touched, so a name or project chosen by hand is never overwritten.
    pub fn recover_names_from_daily_totals(&mut self) -> LedgerResult<usize> {
        use std::collections::BTreeMap;
        let rows: Vec<(i64, i64, i64, String)> = {
            let mut statement = db(self.connection.prepare(
                "SELECT id, start_ms, end_ms, COALESCE(source_name, '') FROM blocks
                 WHERE is_imported = 1 ORDER BY start_ms, id",
            ))?;
            let rows = db(statement.query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            }))?;
            db(rows.collect())?
        };

        // Per local day: named seconds per preset, and the unnamed blocks.
        let mut named: BTreeMap<i64, BTreeMap<String, i64>> = BTreeMap::new();
        let mut unnamed: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
        for (id, start_ms, end_ms, source_name) in rows {
            let day = local_day_ms(start_ms);
            let minutes = ((end_ms - start_ms) / 60_000).max(1);
            if classifier::timer_name(Some(&source_name)).is_some() {
                *named.entry(day).or_default().entry(source_name).or_insert(0) += minutes * 60;
            } else if end_ms > start_ms {
                unnamed.entry(day).or_default().push((id, minutes));
            }
        }

        let projects = self.classifier_projects()?;
        let mut recovered = 0;
        for (day, blocks) in unnamed {
            let entries: Vec<(String, i64)> = {
                let mut statement = db(self.connection.prepare(
                    "SELECT preset, seconds FROM daily_totals WHERE day_ms = ?1",
                ))?;
                let rows = db(statement.query_map([day], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                }))?;
                db(rows.collect())?
            };
            // Real preset names only: the literal "untitled" is gogh's no-name marker.
            let mut pool: BTreeMap<String, i64> = entries
                .into_iter()
                .filter(|(preset, _)| classifier::timer_name(Some(preset)).is_some())
                .collect();
            if pool.is_empty() {
                continue;
            }
            // Subtract what the day's named sessions already account for.
            if let Some(spent) = named.get(&day) {
                for (preset, seconds) in spent {
                    if let Some(remaining) = pool.get_mut(preset) {
                        *remaining = (*remaining - *seconds).max(0);
                    }
                }
            }
            pool.retain(|_, seconds| *seconds > 0);
            if pool.is_empty() {
                continue;
            }

            let mut plan: Vec<(i64, String)> = Vec::new();
            if pool.len() == 1 {
                let preset = pool.keys().next().unwrap().clone();
                for (id, _) in blocks {
                    plan.push((id, preset.clone()));
                }
            } else if pool.len() == blocks.len() {
                // One-to-one by exact duration; ambiguous seconds skip the whole day.
                let mut available: Vec<(String, i64)> = pool.into_iter().collect();
                let mut matched = true;
                for (id, minutes) in &blocks {
                    let want = minutes * 60;
                    let hits: Vec<usize> = available
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, seconds))| (*seconds - want).abs() <= 120)
                        .map(|(index, _)| index)
                        .collect();
                    if hits.len() != 1 {
                        matched = false;
                        break;
                    }
                    let taken = available.remove(hits[0]);
                    plan.push((*id, taken.0));
                }
                if !matched {
                    continue;
                }
            } else {
                continue;
            }

            for (id, preset) in plan {
                let filled = db(self.connection.execute(
                    "UPDATE blocks SET source_name = ?1 WHERE id = ?2 AND source_name IS NULL",
                    params![preset, id],
                ))?;
                if filled == 0 {
                    continue;
                }
                recovered += 1;
                let project = classifier::remembered(&self.connection, &preset)
                    .or_else(|| classifier::keyword_match(&preset, &projects));
                if let Some(project) = project {
                    self.refile_imported_block(id, project)?;
                }
            }
        }
        Ok(recovered)
    }

    pub fn import_session(&mut self, session: &Session<'_>, suggestion: Option<i64>) -> LedgerResult<Option<Block>> {
        if self.refresh_imported_session(session)?.is_some() {
            return Ok(None);
        }
        valid_interval(session.start_ms, session.end_ms)?;
        // Read the rules before opening the transaction: the transaction borrows self.
        let rules = self.time_rules();
        let transaction = db(self.connection.transaction())?;
        let mut project_id = None;
        if let Some(name) = classifier::timer_name(session.label.name) {
            project_id = classifier::remembered(&transaction, name);
            if project_id.is_none() {
                project_id = db(transaction.query_row(
                    "SELECT id FROM projects WHERE id = ?1", [suggestion], |row| row.get(0),
                ).optional())?;
            }
        }
        // A record with no name falls to the time-of-day rule when the user enabled
        // one, and otherwise to the default 其他 project.
        if project_id.is_none() {
            project_id = rules.for_hour(local_hour(session.start_ms))
                .filter(|id| project_exists(&transaction, *id));
        }
        let block = insert_block(&transaction, &BlockEdit {
            id: None,
            start_ms: session.start_ms,
            end_ms: session.end_ms,
            project_id: project_id.or(Some(self.fallback_project_id)),
            note: String::new(),
            name: None,
        }, Some(session.label))?;
        db(transaction.execute(
            "INSERT INTO imported_sessions (source_key, block_id) VALUES (?1, ?2)",
            params![session.key, block.id],
        ))?;
        db(transaction.execute(
            "UPDATE focus_sessions SET placed = 1 WHERE source_key = ?1 AND placed = 0", [session.key],
        ))?;
        db(transaction.commit())?;
        Ok(Some(block))
    }

    /// Applies the time-of-day rules to already-imported unnamed blocks. Called when
    /// the rules change, because gogh's own log stores no preset name for most
    /// sessions and the rules are then the only signal available.
    pub fn reapply_time_rules(&mut self) -> LedgerResult<usize> {
        let rules = self.time_rules();
        if !rules.enabled {
            return Ok(0);
        }
        let mut statement = db(self.connection.prepare(
            "SELECT id, start_ms FROM blocks
             WHERE is_imported = 1 AND source_name IS NULL AND archived_aggregate = 0",
        ))?;
        let rows = db(statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))))?;
        let targets: Vec<(i64, i64)> = db(rows.collect())?;
        drop(statement);
        let mut changed = 0;
        for (id, start_ms) in targets {
            let Some(project_id) = rules.for_hour(local_hour(start_ms)) else { continue };
            if !project_exists(&self.connection, project_id) {
                continue;
            }
            changed += db(self.connection.execute(
                "UPDATE blocks SET project_id = ?1 WHERE id = ?2 AND project_id IS NOT ?1",
                params![project_id, id],
            ))?;
        }
        Ok(changed)
    }

    pub fn save_daily_total(&self, day_ms: i64, preset: &str, seconds: i64) -> LedgerResult<bool> {
        if day_ms <= 0 || seconds <= 0 {
            return Ok(false);
        }
        let changed = db(self.connection.execute(
            "INSERT INTO daily_totals (day_ms, preset, seconds) VALUES (?1, ?2, ?3)
             ON CONFLICT(day_ms, preset) DO UPDATE SET seconds = excluded.seconds
             WHERE seconds <> excluded.seconds",
            params![day_ms, preset, seconds],
        ))?;
        Ok(changed > 0)
    }

    /// Upserts a batch of daily totals in a single SQLite transaction, skipping the write
    /// transaction altogether when every incoming entry already matches disk.
    pub fn save_daily_totals_batch(&mut self, entries: &[(i64, &str, i64)]) -> LedgerResult<usize> {
        let valid: Vec<(i64, &str, i64)> = entries
            .iter()
            .copied()
            .filter(|&(day_ms, _, seconds)| day_ms > 0 && seconds > 0)
            .collect();
        if valid.is_empty() {
            return Ok(0);
        }
        let existing: HashMap<(i64, String), i64> = {
            let mut stmt = db(self.connection.prepare(
                "SELECT day_ms, preset, seconds FROM daily_totals",
            ))?;
            let rows = db(stmt.query_map([], |row| {
                Ok(((row.get::<_, i64>(0)?, row.get::<_, String>(1)?), row.get::<_, i64>(2)?))
            }))?;
            db(rows.collect())?
        };
        let dirty: Vec<(i64, &str, i64)> = valid
            .into_iter()
            .filter(|&(day_ms, preset, seconds)| {
                existing
                    .get(&(day_ms, preset.to_owned()))
                    .copied()
                    != Some(seconds)
            })
            .collect();
        if dirty.is_empty() {
            return Ok(0);
        }
        let tx = db(self.connection.transaction())?;
        let mut changed = 0usize;
        {
            let mut stmt = db(tx.prepare(
                "INSERT INTO daily_totals (day_ms, preset, seconds) VALUES (?1, ?2, ?3)
                 ON CONFLICT(day_ms, preset) DO UPDATE SET seconds = excluded.seconds
                 WHERE seconds <> excluded.seconds",
            ))?;
            for (day_ms, preset, seconds) in dirty {
                if db(stmt.execute(params![day_ms, preset, seconds]))? > 0 {
                    changed += 1;
                }
            }
        }
        db(tx.commit())?;
        Ok(changed)
    }

    /// Caches the timer preset names gogh itself uses, so the UI can offer them as one-tap
    /// labels. The list comes from gogh's own statistics file, not from anything invented
    /// here, so it stays accurate when the player renames a preset.
    pub fn save_gogh_presets(&self, presets: &[String]) -> LedgerResult<bool> {
        let mut names: Vec<String> = presets
            .iter()
            .filter_map(|preset| classifier::timer_name(Some(preset)))
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        if names.is_empty() {
            return Ok(false);
        }
        let encoded = serde_json::to_string(&names).map_err(|error| error.to_string())?;
        let current: String = db(self.connection.query_row(
            "SELECT COALESCE(gogh_presets, '') FROM preferences WHERE id = 1",
            [],
            |row| row.get(0),
        ))?;
        if current == encoded {
            return Ok(false);
        }
        db(self.connection.execute(
            "UPDATE preferences SET gogh_presets = ?1 WHERE id = 1",
            params![encoded],
        ))?;
        Ok(true)
    }

    /// Reads back the gogh save keys found in earlier runs.
    ///
    /// Each gogh save class has its own key, and finding one costs a scan through the
    /// game's metadata. Keeping them here means the app only pays that cost once, on the
    /// very first run of a fresh install.
    pub fn gogh_keys(&self) -> Vec<String> {
        let Ok(encoded) = self.connection.query_row(
            "SELECT COALESCE(gogh_keys, '') FROM preferences WHERE id = 1",
            [],
            |row| row.get::<_, String>(0),
        ) else {
            return Vec::new();
        };
        if encoded.is_empty() {
            return Vec::new();
        }
        let Some(bytes) = base64_decode(&encoded) else {
            return Vec::new();
        };
        // The stored blob is a mask byte, then each key as a u16 length followed by the
        // masked bytes. A length prefix is used rather than a fixed size because gogh's
        // keys are not all the same length.
        let Some((&mask, rest)) = bytes.split_first() else {
            return Vec::new();
        };
        let mut keys = Vec::new();
        let mut cursor = 0;
        while cursor + 2 <= rest.len() {
            let length = u16::from_le_bytes([rest[cursor], rest[cursor + 1]]) as usize;
            cursor += 2;
            if length == 0 || cursor + length > rest.len() {
                break;
            }
            let key: Vec<u8> = rest[cursor..cursor + length]
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ mask.wrapping_add(index as u8))
                .collect();
            cursor += length;
            if let Ok(text) = String::from_utf8(key) {
                if !text.is_empty() {
                    keys.push(text);
                }
            }
        }
        keys
    }

    /// Stores the gogh save keys for the next run, masked so they are not sitting on disk
    /// in the clear.
    pub fn save_gogh_keys(&self, keys: &[String]) -> LedgerResult<bool> {
        let mut unique: Vec<String> = Vec::new();
        for key in keys {
            if !key.is_empty() && !unique.contains(key) {
                unique.push(key.clone());
            }
        }
        if unique.is_empty() {
            return Ok(false);
        }
        let mask = 0x5Au8;
        let mut blob = vec![mask];
        for key in &unique {
            let bytes = key.as_bytes();
            blob.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
            blob.extend(
                bytes
                    .iter()
                    .enumerate()
                    .map(|(index, byte)| byte ^ mask.wrapping_add(index as u8)),
            );
        }
        let encoded = base64_encode(&blob);
        let current: String = db(self.connection.query_row(
            "SELECT COALESCE(gogh_keys, '') FROM preferences WHERE id = 1",
            [],
            |row| row.get(0),
        ))?;
        if current == encoded {
            return Ok(false);
        }
        db(self.connection.execute(
            "UPDATE preferences SET gogh_keys = ?1 WHERE id = 1",
            params![encoded],
        ))?;
        Ok(true)
    }

    pub fn add_pending(
        &mut self,
        start_ms: i64,
        end_ms: i64,
        source_key: &str,
    ) -> LedgerResult<bool> {
        self.add_pending_with_preset(start_ms, end_ms, source_key, None)
    }

    /// Queues a session together with the preset name gogh recorded for it.
    pub fn add_pending_with_preset(
        &mut self,
        start_ms: i64,
        end_ms: i64,
        source_key: &str,
        preset: Option<&str>,
    ) -> LedgerResult<bool> {
        valid_interval(start_ms, end_ms)?;
        let changes = db(self.connection.execute(
            "INSERT INTO focus_sessions (source_key, start_ms, end_ms, preset)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source_key) DO NOTHING",
            params![source_key, start_ms, end_ms, preset],
        ))?;
        if changes == 0 && preset.is_some() {
            // A later read may learn the preset name for a session queued earlier.
            db(self.connection.execute(
                "UPDATE focus_sessions SET preset = ?2 WHERE source_key = ?1 AND preset IS NULL",
                params![source_key, preset],
            ))?;
        }
        Ok(changes == 1)
    }

    pub fn place_pending(
        &mut self,
        id: i64,
        start_ms: i64,
        minutes: Option<u32>,
        project_id: Option<i64>,
        note: String,
    ) -> LedgerResult<Block> {
        let transaction = db(self.connection.transaction())?;
        let (actual_duration, source_key, preset): (i64, String, Option<String>) = db(transaction
            .query_row(
                "SELECT end_ms - start_ms, source_key, preset FROM focus_sessions WHERE id = ?1 AND placed = 0",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional())?
        .ok_or("This focus session has already been placed.")?;
        let duration = minutes.map_or(actual_duration, |minutes| i64::from(minutes) * MINUTE_MS);
        let end_ms = start_ms
            .checked_add(duration)
            .ok_or("The duration is out of range.")?;
        valid_interval(start_ms, end_ms)?;
        let source = (source_key.starts_with("gogh-") || preset.is_some()).then_some(SourceLabel {
            name: preset.as_deref(),
            color: None,
        });
        let saved = insert_block(
            &transaction,
            &BlockEdit {
                id: None, start_ms, end_ms,
                project_id: project_id.or(source.is_some().then_some(self.fallback_project_id)),
                note,
                name: None,
            },
            source,
        )?;
        if source.is_some() {
            db(transaction.execute(
                "INSERT OR IGNORE INTO imported_sessions (source_key, block_id) VALUES (?1, ?2)",
                params![source_key, saved.id],
            ))?;
            if let (Some(name), Some(project_id)) = (saved.source_name.as_deref(), project_id) {
                classifier::remember(&transaction, name, Some(project_id))?;
            }
        }
        db(transaction.execute("UPDATE focus_sessions SET placed = 1 WHERE id = ?1", [id]))?;
        db(transaction.commit())?;
        Ok(saved)
    }

    pub fn save_project(&mut self, project: ProjectEdit) -> LedgerResult<ProjectEdit> {
        let name = project.name.trim();
        let shortcut = project.shortcut.trim().to_ascii_uppercase();
        let color = project.color.trim().to_ascii_uppercase();
        if name.is_empty() || name.chars().count() > 60 {
            return Err("Enter a project name of 1 to 60 characters.".into());
        }
        let valid_shortcut = shortcut.len() == 1 && shortcut.as_bytes()[0].is_ascii_alphanumeric();
        let unbound_fallback = project.id == Some(self.fallback_project_id) && shortcut.is_empty();
        if !(valid_shortcut || unbound_fallback) {
            return Err("Use a single letter or digit as the project shortcut.".into());
        }
        if !valid_color(&color) {
            return Err("Enter a six-digit HEX color such as #0B8043.".into());
        }
        let shortcut_taken: bool = db(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE shortcut = ?1 AND id IS NOT ?2)",
            params![shortcut, project.id],
            |row| row.get(0),
        ))?;
        if shortcut_taken {
            return Err(format!(
                "The shortcut {shortcut} is already assigned to a project."
            ));
        }
        let emoji = project.emoji.trim();
        let id = if let Some(id) = project.id {
            let changes = db(self.connection.execute(
                "UPDATE projects SET name = ?1, emoji = ?2, shortcut = ?3, color = ?4,
                    keywords = ?5, llm_prompt = ?6, seeded = 1
                 WHERE id = ?7",
                params![name, emoji, shortcut, color, project.bge_keywords.trim(), project.llm_prompt.trim(), id],
            ))?;
            if changes == 0 {
                return Err("That project no longer exists.".into());
            }
            id
        } else {
            db(self.connection.execute(
                "INSERT INTO projects (name, emoji, shortcut, color, keywords, llm_prompt, seeded)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                params![name, emoji, shortcut, color, project.bge_keywords.trim(), project.llm_prompt.trim()],
            ))?;
            self.connection.last_insert_rowid()
        };
        Ok(ProjectEdit {
            id: Some(id),
            name: name.into(),
            emoji: emoji.into(),
            shortcut,
            color,
            bge_keywords: project.bge_keywords.trim().into(),
            llm_prompt: project.llm_prompt.trim().into(),
        })
    }

    pub fn delete_project(&mut self, id: i64) -> LedgerResult<()> {
        if id == self.fallback_project_id {
            return Err("The default fallback project is required for unmatched imports.".into());
        }
        let transaction = db(self.connection.transaction())?;
        db(transaction.execute(
            "UPDATE blocks SET project_id = CASE WHEN is_imported = 1 THEN ?2 ELSE NULL END
             WHERE project_id = ?1", params![id, self.fallback_project_id],
        ))?;
        // A time-of-day rule pointing at a deleted project must not leave a dangling id.
        for column in ["time_rule_night", "time_rule_morning", "time_rule_afternoon", "time_rule_evening"] {
            db(transaction.execute(
                &format!("UPDATE preferences SET {column} = NULL WHERE id = 1 AND {column} = ?1"), [id],
            ))?;
        }
        let changed = db(transaction.execute("DELETE FROM projects WHERE id = ?1", [id]))?;
        if changed == 0 {
            return Err("That project no longer exists.".into());
        }
        db(transaction.commit())
    }

    pub fn time_rules(&self) -> classifier::TimeRules {
        self.connection
            .query_row(
                "SELECT time_rules_enabled, time_rule_night, time_rule_morning,
                        time_rule_afternoon, time_rule_evening
                 FROM preferences WHERE id = 1",
                [],
                |row| {
                    Ok(classifier::TimeRules {
                        enabled: row.get::<_, bool>(0)?,
                        night: row.get(1)?,
                        morning: row.get(2)?,
                        afternoon: row.get(3)?,
                        evening: row.get(4)?,
                    })
                },
            )
            .unwrap_or_default()
    }

    pub fn save_time_rules(&mut self, rules: &classifier::TimeRules) -> LedgerResult<classifier::TimeRules> {
        let transaction = db(self.connection.transaction())?;
        for (column, value) in [
            ("time_rule_night", rules.night),
            ("time_rule_morning", rules.morning),
            ("time_rule_afternoon", rules.afternoon),
            ("time_rule_evening", rules.evening),
        ] {
            if let Some(id) = value {
                if !project_exists(&transaction, id) {
                    return Err("One of the time-of-day rules points at a project that no longer exists.".into());
                }
            }
            db(transaction.execute(
                &format!("UPDATE preferences SET {column} = ?1 WHERE id = 1"), [value],
            ))?;
        }
        db(transaction.execute(
            "UPDATE preferences SET time_rules_enabled = ?1 WHERE id = 1", [rules.enabled],
        ))?;
        db(transaction.commit())?;
        // Existing unnamed imports are re-filed immediately, so enabling a rule
        // visibly reorganises the calendar instead of only affecting future sessions.
        self.reapply_time_rules()?;
        Ok(self.time_rules())
    }

    pub fn preferences(&self) -> LedgerResult<Preferences> {
        db(self.connection.query_row(
            "SELECT snap_minutes, blur_pixels, glass_opacity, wallpaper_path,
                    baked_wallpaper_path, semantic_model_enabled,
                    llm_enabled, llm_base_url, llm_api_key, llm_model,
                    accent_color, event_tint, block_radius, COALESCE(gogh_presets, '')
             FROM preferences WHERE id = 1",
            [],
            |row| Ok(Preferences {
                snap_minutes: row.get(0)?,
                blur_pixels: row.get(1)?,
                glass_opacity: row.get(2)?,
                wallpaper_path: row.get(3)?,
                baked_wallpaper_path: row.get(4)?,
                semantic_model_enabled: row.get(5)?,
                llm_enabled: row.get(6)?,
                llm_base_url: row.get(7)?,
                llm_api_key: row.get(8)?,
                llm_model: row.get(9)?,
                accent_color: row.get(10)?,
                event_tint: row.get(11)?,
                block_radius: row.get(12)?,
                gogh_presets: row.get(13)?,
            }),
        ))
    }

    pub fn save_style(&mut self, accent: &str, tint: u32, radius: u32) -> LedgerResult<Preferences> {
        if !valid_color(accent) {
            return Err("Enter a six-digit HEX color for the accent.".into());
        }
        if !(8..=60).contains(&tint) || !(0..=16).contains(&radius) {
            return Err("Choose a tint between 8% and 60% and a radius between 0 and 16.".into());
        }
        db(self.connection.execute(
            "UPDATE preferences SET accent_color = ?1, event_tint = ?2, block_radius = ?3 WHERE id = 1",
            params![accent, tint, radius],
        ))?;
        self.preferences()
    }

    pub fn save_llm_config(
        &mut self,
        enabled: bool,
        base_url: &str,
        api_key: &str,
        model: &str,
    ) -> LedgerResult<Preferences> {
        db(self.connection.execute(
            "UPDATE preferences SET llm_enabled = ?1, llm_base_url = ?2, llm_api_key = ?3,
                    llm_model = ?4 WHERE id = 1",
            params![enabled, base_url.trim(), api_key.trim(), model.trim()],
        ))?;
        self.preferences()
    }

    pub fn nudge_config(&self) -> nudge::NudgeConfig {
        self.connection
            .query_row(
                "SELECT COALESCE(nudge_enabled, 0), COALESCE(nudge_persona, 'sarcastic'),
                        COALESCE(nudge_custom_prompt, ''), COALESCE(nudge_idle_minutes, 45),
                        COALESCE(nudge_gogh_offline_minutes, 60),
                        COALESCE(nudge_quiet_start, 23), COALESCE(nudge_quiet_end, 8)
                 FROM preferences WHERE id = 1",
                [],
                |row| {
                    Ok(nudge::NudgeConfig {
                        enabled: row.get::<_, bool>(0)?,
                        persona: row.get(1)?,
                        custom_prompt: row.get(2)?,
                        idle_minutes: row.get(3)?,
                        gogh_offline_minutes: row.get(4)?,
                        quiet_start: row.get(5)?,
                        quiet_end: row.get(6)?,
                    })
                },
            )
            .unwrap_or_default()
    }

    pub fn save_nudge_config(&mut self, cfg: &nudge::NudgeConfig) -> LedgerResult<nudge::NudgeConfig> {
        let persona = match cfg.persona.as_str() {
            "sarcastic" | "drill" | "gentle" | "tactician" | "custom" => cfg.persona.as_str(),
            _ => "sarcastic",
        };
        let idle = cfg.idle_minutes.clamp(10, 360);
        let offline = cfg.gogh_offline_minutes.clamp(10, 480);
        let q_start = cfg.quiet_start.min(23);
        let q_end = cfg.quiet_end.min(23);
        db(self.connection.execute(
            "UPDATE preferences
             SET nudge_enabled = ?1, nudge_persona = ?2, nudge_custom_prompt = ?3,
                 nudge_idle_minutes = ?4, nudge_gogh_offline_minutes = ?5,
                 nudge_quiet_start = ?6, nudge_quiet_end = ?7
             WHERE id = 1",
            params![cfg.enabled, persona, cfg.custom_prompt.trim(), idle, offline, q_start, q_end],
        ))?;
        Ok(self.nudge_config())
    }

    pub fn last_focus_end_ms(&self, since_ms: i64) -> LedgerResult<Option<i64>> {
        db(self.connection.query_row(
            "SELECT MAX(end_ms) FROM blocks WHERE archived_aggregate = 0 AND end_ms >= ?1",
            [since_ms],
            |row| row.get(0),
        ))
    }

    /// Projects with their natural-language rules, for the LLM prompt.
    pub fn llm_projects(&self) -> LedgerResult<Vec<(i64, String, String)>> {
        let mut statement = db(self.connection.prepare(
            "SELECT id, name, COALESCE(llm_prompt, '') FROM projects ORDER BY id",
        ))?;
        let rows = db(db(statement.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        }))?.collect())?;
        Ok(rows)
    }

    pub fn set_semantic_model(&mut self, enabled: bool) -> LedgerResult<()> {
        db(self.connection.execute("UPDATE preferences SET semantic_model_enabled = ?1 WHERE id = 1", [enabled]))?;
        Ok(())
    }

    pub fn save_preferences(
        &mut self,
        snap: u32,
        blur: u32,
        opacity: u32,
        baked: Option<&str>,
    ) -> LedgerResult<Preferences> {
        if !matches!(snap, 1 | 5) || blur > 40 || !(20..=95).contains(&opacity) {
            return Err(
                "Choose snap, blur, and glass opacity within their available ranges.".into(),
            );
        }
        db(self.connection.execute(
            "UPDATE preferences SET snap_minutes = ?1, blur_pixels = ?2, glass_opacity = ?3,
             baked_wallpaper_path = COALESCE(?4, baked_wallpaper_path) WHERE id = 1",
            params![snap, blur, opacity, baked],
        ))?;
        self.preferences()
    }

    pub fn set_wallpaper(
        &mut self,
        path: Option<&str>,
        baked: Option<&str>,
    ) -> LedgerResult<Preferences> {
        db(self.connection.execute(
            "UPDATE preferences SET wallpaper_path = ?1, baked_wallpaper_path = ?2 WHERE id = 1",
            params![path, baked],
        ))?;
        self.preferences()
    }

    /// Records the pre-blurred backdrop so the UI can show it without filtering.
    pub fn set_baked_wallpaper(&mut self, path: Option<&str>) -> LedgerResult<Preferences> {
        db(self.connection.execute(
            "UPDATE preferences SET baked_wallpaper_path = ?1 WHERE id = 1", [path],
        ))?;
        self.preferences()
    }

    // ── RPG & Habitica dual-engine persistence ───────────────────────────────

    pub fn rpg_profile(&self) -> LedgerResult<rpg::RpgProfile> {
        db(self.connection.query_row(
            "SELECT mode, habitica_user_id, habitica_username, day_start_hour,
                    hp, max_hp, exp, to_next_level, gp, lvl,
                    active_boss_key, boss_hp, boss_max_hp, last_cron_date,
                    COALESCE(auto_alloc_strategy, 'manual')
             FROM rpg_profile WHERE id = 1",
            [],
            |row| {
                let boss_key: String = row.get(10)?;
                let boss_name = rpg::standalone::boss_by_key(&boss_key).name.to_owned();
                Ok(rpg::RpgProfile {
                    mode: row.get(0)?,
                    habitica_user_id: row.get(1)?,
                    habitica_username: row.get(2)?,
                    day_start_hour: row.get(3)?,
                    hp: row.get(4)?,
                    max_hp: row.get(5)?,
                    exp: row.get(6)?,
                    to_next_level: row.get(7)?,
                    gp: row.get(8)?,
                    lvl: row.get(9)?,
                    active_boss_key: boss_key,
                    active_boss_name: boss_name,
                    boss_hp: row.get(11)?,
                    boss_max_hp: row.get(12)?,
                    last_cron_date: row.get(13)?,
                    auto_alloc_strategy: row.get(14)?,
                })
            },
        ))
    }

    pub fn save_rpg_profile(&self, profile: &rpg::RpgProfile) -> LedgerResult<()> {
        let strat = match profile.auto_alloc_strategy.as_str() {
            "mage_int" | "boss_str" | "survivor_con" | "focus_mirror" | "manual" => {
                profile.auto_alloc_strategy.as_str()
            }
            _ => "manual",
        };
        db(self.connection.execute(
            "UPDATE rpg_profile
             SET mode = ?1, habitica_user_id = ?2, habitica_username = ?3, day_start_hour = ?4,
                 hp = ?5, max_hp = ?6, exp = ?7, to_next_level = ?8, gp = ?9, lvl = ?10,
                 active_boss_key = ?11, boss_hp = ?12, boss_max_hp = ?13, last_cron_date = ?14,
                 auto_alloc_strategy = ?15
             WHERE id = 1",
            params![
                profile.mode,
                profile.habitica_user_id,
                profile.habitica_username,
                profile.day_start_hour.min(12),
                profile.hp,
                profile.max_hp,
                profile.exp,
                profile.to_next_level,
                profile.gp,
                profile.lvl,
                profile.active_boss_key,
                profile.boss_hp,
                profile.boss_max_hp,
                profile.last_cron_date,
                strat,
            ],
        ))?;
        Ok(())
    }

    pub fn project_contracts(&self) -> LedgerResult<Vec<rpg::ProjectContract>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT p.id, p.name,
                    COALESCE(c.contract_type, CASE WHEN p.id = ?1 THEN 'none' ELSE 'habit' END),
                    COALESCE(c.target_minutes, 60),
                    COALESCE(c.difficulty, 1.5),
                    COALESCE(c.weekdays_mask, 127),
                    c.cloud_alias,
                    COALESCE(c.attribute, ''),
                    c.bound_task_id,
                    c.bound_task_text,
                    COALESCE(c.chunk_minutes, 25)
             FROM projects p
             LEFT JOIN project_contracts c ON c.project_id = p.id
             ORDER BY p.id",
        ))?;
        let rows = db(stmt.query_map([self.fallback_project_id], |row| {
            let name: String = row.get(1)?;
            let raw_type: String = row.get(2)?;
            let normalized_type = if raw_type == "elective" {
                "habit".to_owned()
            } else {
                raw_type
            };
            let raw_attr: String = row.get(7)?;
            let attribute = match raw_attr.as_str() {
                "str" | "int" | "con" | "per" => raw_attr,
                _ => infer_project_attribute(&name).to_owned(),
            };
            Ok(rpg::ProjectContract {
                project_id: row.get(0)?,
                contract_type: normalized_type,
                target_minutes: row.get(3)?,
                difficulty: row.get(4)?,
                weekdays_mask: row.get(5)?,
                cloud_alias: row.get(6)?,
                attribute,
                bound_task_id: row.get(8)?,
                bound_task_text: row.get(9)?,
                chunk_minutes: row.get(10)?,
            })
        }))?;
        db(rows.collect())
    }

    pub fn save_project_contract(&mut self, contract: &rpg::ProjectContract) -> LedgerResult<rpg::ProjectContract> {
        if !project_exists(&self.connection, contract.project_id) {
            return Err("该项目已不存在。".into());
        }
        let kind = match contract.contract_type.as_str() {
            "daily" => "daily",
            "habit" | "elective" => "habit",
            "todo" => "todo",
            "none" => "none",
            _ => return Err("无效的契约类型。".into()),
        };
        let target = contract.target_minutes.clamp(5, 60_000);
        let diff = contract.difficulty.clamp(0.1, 2.0);
        let mask = contract.weekdays_mask & 127;
        let chunk = contract.chunk_minutes.clamp(5, 240);
        let attr = match contract.attribute.as_str() {
            "str" | "int" | "con" | "per" => contract.attribute.as_str(),
            _ => "int",
        };
        let bound_id = contract
            .bound_task_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let bound_text = if bound_id.is_some() {
            contract
                .bound_task_text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        let alias = match kind {
            "daily" => Some(format!("fl_daily_p{}", contract.project_id)),
            "habit" => Some(format!("fl_habit_p{}", contract.project_id)),
            "todo" => Some(format!("fl_todo_p{}", contract.project_id)),
            _ => None,
        };
        db(self.connection.execute(
            "INSERT INTO project_contracts
                (project_id, contract_type, target_minutes, difficulty, weekdays_mask, cloud_alias,
                 attribute, bound_task_id, bound_task_text, chunk_minutes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(project_id) DO UPDATE SET
                 contract_type = excluded.contract_type,
                 target_minutes = excluded.target_minutes,
                 difficulty = excluded.difficulty,
                 weekdays_mask = excluded.weekdays_mask,
                 cloud_alias = excluded.cloud_alias,
                 attribute = excluded.attribute,
                 bound_task_id = excluded.bound_task_id,
                 bound_task_text = excluded.bound_task_text,
                 chunk_minutes = excluded.chunk_minutes",
            params![
                contract.project_id,
                kind,
                target,
                diff,
                mask,
                alias,
                attr,
                bound_id,
                bound_text,
                chunk
            ],
        ))?;
        Ok(rpg::ProjectContract {
            project_id: contract.project_id,
            contract_type: kind.to_owned(),
            target_minutes: target,
            difficulty: diff,
            weekdays_mask: mask,
            cloud_alias: alias,
            attribute: attr.to_owned(),
            bound_task_id: bound_id,
            bound_task_text: bound_text,
            chunk_minutes: chunk,
        })
    }

    pub fn project_minutes_total(&self) -> LedgerResult<HashMap<i64, i64>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT project_id, start_ms, end_ms FROM blocks
             WHERE archived_aggregate = 0 AND project_id IS NOT NULL",
        ))?;
        let rows = db(stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?))
        }))?;
        let mut totals: HashMap<i64, i64> = HashMap::new();
        for row in rows {
            let (pid, s, e) = db(row)?;
            if e > s {
                let mins = (e - s + MINUTE_MS / 2) / MINUTE_MS;
                *totals.entry(pid).or_insert(0) += mins;
            }
        }
        Ok(totals)
    }

    pub fn blocks_in_range(&self, start_ms: i64, end_ms: i64) -> LedgerResult<Vec<Block>> {
        let mut stmt = db(self.connection.prepare(&format!(
            "SELECT {BLOCK_COLUMNS} FROM blocks
             WHERE archived_aggregate = 0 AND start_ms < ?2 AND end_ms > ?1
             ORDER BY start_ms, id"
        )))?;
        let rows = db(stmt.query_map(params![start_ms, end_ms], block_from_row))?;
        db(rows.collect())
    }

    pub fn completed_todo_ids(&self) -> LedgerResult<Vec<i64>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT DISTINCT slot_key FROM rpg_sync_ledger WHERE slot_key LIKE 'todo:%'",
        ))?;
        let rows = db(stmt.query_map([], |row| row.get::<_, String>(0)))?;
        let mut ids = Vec::new();
        for row in rows {
            let key = db(row)?;
            if let Some(id) = key.strip_prefix("todo:").and_then(|rest| rest.parse::<i64>().ok()) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    pub fn project_name_map(&self) -> LedgerResult<HashMap<i64, String>> {
        let mut stmt = db(self.connection.prepare("SELECT id, name FROM projects"))?;
        let rows = db(stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))))?;
        let mut map = HashMap::new();
        for row in rows {
            let (id, name) = db(row)?;
            map.insert(id, name);
        }
        Ok(map)
    }

    /// Clipped effective focus minutes per project inside `[start_ms, end_ms)`.
    pub fn project_minutes_in_range(&self, start_ms: i64, end_ms: i64) -> LedgerResult<HashMap<i64, i64>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT project_id, start_ms, end_ms FROM blocks
             WHERE archived_aggregate = 0 AND project_id IS NOT NULL
               AND start_ms < ?2 AND end_ms > ?1",
        ))?;
        let rows = db(stmt.query_map(params![start_ms, end_ms], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?))
        }))?;
        let mut totals: HashMap<i64, i64> = HashMap::new();
        for row in rows {
            let (pid, s, e) = db(row)?;
            let clipped_start = s.max(start_ms);
            let clipped_end = e.min(end_ms);
            if clipped_end > clipped_start {
                let mins = (clipped_end - clipped_start + MINUTE_MS / 2) / MINUTE_MS;
                *totals.entry(pid).or_insert(0) += mins;
            }
        }
        Ok(totals)
    }

    pub fn rpg_slot_exists(&self, logical_date: &str, slot_key: &str) -> LedgerResult<bool> {
        db(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM rpg_sync_ledger WHERE logical_date = ?1 AND slot_key = ?2)",
            params![logical_date, slot_key],
            |row| row.get(0),
        ))
    }

    pub fn insert_rpg_slot(
        &self,
        logical_date: &str,
        slot_key: &str,
        minutes_snapshot: i64,
        synced_cloud: i64,
        reward_json: Option<&str>,
    ) -> LedgerResult<bool> {
        let now = chrono::Utc::now().timestamp_millis();
        let changed = db(self.connection.execute(
            "INSERT OR IGNORE INTO rpg_sync_ledger
                (logical_date, slot_key, minutes_snapshot, synced_cloud, reward_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![logical_date, slot_key, minutes_snapshot, synced_cloud, reward_json, now],
        ))?;
        Ok(changed > 0)
    }

    pub fn mark_rpg_slot_synced(
        &self,
        logical_date: &str,
        slot_key: &str,
        reward_json: Option<&str>,
    ) -> LedgerResult<()> {
        db(self.connection.execute(
            "UPDATE rpg_sync_ledger SET synced_cloud = 1, reward_json = COALESCE(?3, reward_json)
             WHERE logical_date = ?1 AND slot_key = ?2",
            params![logical_date, slot_key, reward_json],
        ))?;
        Ok(())
    }

    pub fn rpg_pending_cloud_slots(&self, logical_date: &str) -> LedgerResult<Vec<String>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT slot_key FROM rpg_sync_ledger
             WHERE logical_date = ?1 AND synced_cloud = 0 ORDER BY created_at, slot_key",
        ))?;
        let rows = db(stmt.query_map([logical_date], |row| row.get::<_, String>(0)))?;
        db(rows.collect())
    }

    pub fn completed_daily_ids(&self, logical_date: &str) -> LedgerResult<Vec<i64>> {
        let mut stmt = db(self.connection.prepare(
            "SELECT slot_key FROM rpg_sync_ledger
             WHERE logical_date = ?1 AND slot_key LIKE 'daily:%'",
        ))?;
        let rows = db(stmt.query_map([logical_date], |row| row.get::<_, String>(0)))?;
        let mut ids = Vec::new();
        for row in rows {
            let key = db(row)?;
            if let Some(id) = key.strip_prefix("daily:").and_then(|rest| rest.parse::<i64>().ok()) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    pub fn pending_cloud_sync_count(&self, logical_date: &str) -> LedgerResult<usize> {
        let count: i64 = db(self.connection.query_row(
            "SELECT COUNT(*) FROM rpg_sync_ledger WHERE logical_date = ?1 AND synced_cloud = 0",
            [logical_date],
            |row| row.get(0),
        ))?;
        Ok(count.max(0) as usize)
    }

    // ── AI one-click reclassification for fallback/unassigned blocks ─────────

    pub fn fallback_blocks_in_range(&self, start_ms: i64, end_ms: i64) -> LedgerResult<Vec<Block>> {
        let mut stmt = db(self.connection.prepare(&format!(
            "SELECT {BLOCK_COLUMNS} FROM blocks
             WHERE archived_aggregate = 0
               AND start_ms < ?2 AND end_ms > ?1
               AND (project_id IS NULL OR project_id = ?3)
             ORDER BY start_ms, id"
        )))?;
        let rows = db(stmt.query_map(
            params![start_ms, end_ms, self.fallback_project_id],
            block_from_row,
        ))?;
        db(rows.collect())
    }

    pub fn refile_fallback_block(&mut self, block_id: i64, project_id: i64) -> LedgerResult<bool> {
        if project_id == self.fallback_project_id || !project_exists(&self.connection, project_id) {
            return Ok(false);
        }
        let changed = db(self.connection.execute(
            "UPDATE blocks SET project_id = ?1
             WHERE id = ?2 AND (project_id IS NULL OR project_id = ?3)",
            params![project_id, block_id, self.fallback_project_id],
        ))?;
        Ok(changed > 0)
    }

    // ── Backup export / import (JSON & CSV) ──────────────────────────────────

    pub fn export_backup_json(&self) -> LedgerResult<String> {
        let snap = self.snapshot()?;
        let contracts = self.project_contracts()?;
        let profile = self.rpg_profile()?;
        let payload = serde_json::json!({
            "format": "focus-ledger-backup-v1",
            "exportedAt": chrono::Utc::now().to_rfc3339(),
            "projects": snap.projects,
            "blocks": snap.blocks,
            "contracts": contracts,
            "rpgProfile": {
                "dayStartHour": profile.day_start_hour,
                "hp": profile.hp,
                "maxHp": profile.max_hp,
                "exp": profile.exp,
                "toNextLevel": profile.to_next_level,
                "gp": profile.gp,
                "lvl": profile.lvl,
                "activeBossKey": profile.active_boss_key,
                "bossHp": profile.boss_hp,
                "bossMaxHp": profile.boss_max_hp,
            },
        });
        serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())
    }

    pub fn export_blocks_csv(&self) -> LedgerResult<String> {
        let snap = self.snapshot()?;
        let names = self.project_name_map()?;
        let mut out = String::from("\u{FEFF}start,end,minutes,project,timer_name,note,imported\n");
        let esc = |s: &str| {
            if s.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_owned()
            }
        };
        for block in &snap.blocks {
            let fmt = |ms: i64| {
                chrono::DateTime::from_timestamp_millis(ms)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default()
            };
            let minutes = ((block.end_ms - block.start_ms) / MINUTE_MS).max(1);
            let pname = block
                .project_id
                .and_then(|id| names.get(&id))
                .map(String::as_str)
                .unwrap_or("未分类");
            let sname = block.source_name.as_deref().unwrap_or("");
            out.push_str(&format!(
                "{},{},{},{},{},{},{}\n",
                fmt(block.start_ms),
                fmt(block.end_ms),
                minutes,
                esc(pname),
                esc(sname),
                esc(&block.note),
                if block.is_imported { "true" } else { "false" }
            ));
        }
        Ok(out)
    }

    /// Merges projects and non-duplicate blocks from a Focus Ledger JSON backup.
    pub fn import_backup_json(&mut self, json_text: &str) -> LedgerResult<(usize, usize)> {
        let value: serde_json::Value =
            serde_json::from_str(json_text).map_err(|error| format!("备份文件 JSON 格式无效：{error}"))?;
        let mut imported_projects = 0usize;
        let mut imported_blocks = 0usize;
        let mut project_id_map: HashMap<i64, i64> = HashMap::new();

        // Map existing projects by name first.
        let existing_by_name: HashMap<String, i64> = {
            let mut stmt = db(self.connection.prepare("SELECT id, name FROM projects"))?;
            let rows = db(stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))))?;
            let mut map = HashMap::new();
            for row in rows {
                let (id, name) = db(row)?;
                map.insert(name, id);
            }
            map
        };

        if let Some(projects) = value["projects"].as_array() {
            for item in projects {
                let old_id = item["id"].as_i64().unwrap_or(0);
                let name = item["name"].as_str().unwrap_or("").trim();
                if name.is_empty() {
                    continue;
                }
                if let Some(&existing_id) = existing_by_name.get(name) {
                    if old_id > 0 {
                        project_id_map.insert(old_id, existing_id);
                    }
                    continue;
                }
                let emoji = item["emoji"].as_str().unwrap_or("📌");
                let color = item["color"].as_str().filter(|c| valid_color(c)).unwrap_or("#7C9CBF");
                let bge = item["bgeKeywords"].as_str().unwrap_or("");
                let prompt = item["llmPrompt"].as_str().unwrap_or("");
                // Find an unused shortcut or leave empty if unavailable.
                let mut shortcut = item["shortcut"].as_str().unwrap_or("").trim().to_ascii_uppercase();
                let taken: bool = shortcut.is_empty()
                    || db(self.connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM projects WHERE shortcut = ?1)",
                        [&shortcut],
                        |row| row.get(0),
                    ))?;
                if taken {
                    shortcut = "123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
                        .chars()
                        .map(|c| c.to_string())
                        .find(|cand| {
                            self.connection
                                .query_row(
                                    "SELECT EXISTS(SELECT 1 FROM projects WHERE shortcut = ?1)",
                                    [cand],
                                    |row| row.get::<_, bool>(0),
                                )
                                .unwrap_or(true)
                                == false
                        })
                        .unwrap_or_default();
                }
                if !shortcut.is_empty() {
                    db(self.connection.execute(
                        "INSERT INTO projects (name, emoji, shortcut, color, keywords, llm_prompt, seeded)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                        params![name, emoji, shortcut, color, bge, prompt],
                    ))?;
                    let new_id = self.connection.last_insert_rowid();
                    if old_id > 0 {
                        project_id_map.insert(old_id, new_id);
                    }
                    imported_projects += 1;
                }
            }
        }

        if let Some(blocks) = value["blocks"].as_array() {
            for item in blocks {
                let (Some(start_ms), Some(end_ms)) = (item["startMs"].as_i64(), item["endMs"].as_i64()) else {
                    continue;
                };
                if valid_interval(start_ms, end_ms).is_err() {
                    continue;
                }
                let exists: bool = db(self.connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM blocks WHERE start_ms = ?1 AND end_ms = ?2 AND archived_aggregate = 0)",
                    params![start_ms, end_ms],
                    |row| row.get(0),
                ))?;
                if exists {
                    continue;
                }
                let mapped_pid = item["projectId"]
                    .as_i64()
                    .and_then(|old| project_id_map.get(&old).copied().or_else(|| project_exists(&self.connection, old).then_some(old)));
                let note = item["note"].as_str().unwrap_or("");
                let is_imported = item["isImported"].as_bool().unwrap_or(false);
                let source_name = item["sourceName"].as_str();
                let source_color = item["sourceColor"].as_str().filter(|c| valid_color(c));
                db(self.connection.execute(
                    "INSERT INTO blocks (start_ms, end_ms, project_id, note, is_imported, source_name, source_color)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![start_ms, end_ms, mapped_pid, note, is_imported, source_name, source_color],
                ))?;
                imported_blocks += 1;
            }
        }

        Ok((imported_projects, imported_blocks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens a COPY of the live database (set FOCUS_LEDGER_TEST_DB) and reports what
    /// migration produced. Never touches the real file.
    #[test]
    #[ignore = "needs FOCUS_LEDGER_TEST_DB pointing at a disposable copy"]
    fn migrate_live_database_copy() {
        let path = std::env::var("FOCUS_LEDGER_TEST_DB").expect("set FOCUS_LEDGER_TEST_DB");
        let ledger = Ledger::open(Path::new(&path)).unwrap();
        let snapshot = ledger.snapshot().unwrap();
        println!(
            "blocks on timeline: {}, daily totals: {}, fallback project id: {} ({})",
            snapshot.blocks.len(),
            snapshot.daily_totals.len(),
            snapshot.fallback_project_id,
            snapshot.projects.iter().find(|p| p.id == Some(snapshot.fallback_project_id))
                .map(|p| p.name.as_str()).unwrap_or("?"),
        );
        let imported = snapshot.blocks.iter().filter(|block| block.is_imported).count();
        let named = snapshot.blocks.iter().filter(|block| block.source_name.is_some()).count();
        println!("imported blocks: {imported}, with source name: {named}");
        for block in snapshot.blocks.iter().take(4) {
            println!("  sample: source={:?} project={:?} {}-{}", block.source_name, block.project_id, block.start_ms, block.end_ms);
        }
    }

    #[test]
    fn time_rules_refile_existing_unnamed_imports() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let day = 1_763_289_600_000i64; // 2025-11-16 00:00 UTC
        // Two unnamed imports: one at 09:00 local-ish, one at 21:00.
        let morning = day + 9 * 60 * MINUTE_MS;
        let evening = day + 21 * 60 * MINUTE_MS;
        for (start, key) in [(morning, "gogh-activity:1"), (evening, "gogh-activity:2")] {
            ledger.import_session(&Session {
                key, start_ms: start, end_ms: start + 30 * MINUTE_MS,
                label: SourceLabel { name: None, color: None },
            }, None).unwrap();
        }
        let before = ledger.snapshot().unwrap();
        assert_eq!(before.blocks.len(), 2);
        // With rules off, both stay in the fallback project.
        assert!(before.blocks.iter().all(|b| b.project_id == Some(before.fallback_project_id)));

        // Enable rules: morning -> 1, evening -> 3.
        ledger.save_time_rules(&classifier::TimeRules {
            enabled: true, night: Some(2), morning: Some(1), afternoon: Some(1), evening: Some(3),
        }).unwrap();
        let after = ledger.snapshot().unwrap();
        // Expectations come from the same local clock the rules use, so the test does
        // not assume a particular UTC offset.
        for block in &after.blocks {
            let expected = match local_hour(block.start_ms) {
                0..=5 => Some(2),
                6..=17 => Some(1),
                _ => Some(3),
            };
            assert_eq!(block.project_id, expected, "block at hour {}", local_hour(block.start_ms));
        }

        // Turning the rules off must not undo an assignment the user now sees.
        ledger.save_time_rules(&classifier::TimeRules::default()).unwrap();
        let kept = ledger.snapshot().unwrap();
        assert_eq!(kept.blocks[0].project_id, after.blocks[0].project_id);
    }

    #[test]
    fn pending_session_is_consumed_once_even_if_source_replays() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        assert!(ledger.add_pending(0, 50 * MINUTE_MS, "focus-1").unwrap());
        let id = ledger.snapshot().unwrap().pending[0].id;
        let block = ledger
            .place_pending(id, 0, Some(45), Some(2), "run".into())
            .unwrap();
        assert_eq!(block.end_ms, 45 * MINUTE_MS);
        assert!(ledger
            .place_pending(id, 0, None, Some(1), String::new())
            .is_err());
        assert!(!ledger.add_pending(0, 50 * MINUTE_MS, "focus-1").unwrap());
        assert!(ledger.snapshot().unwrap().pending.is_empty());
    }

    #[test]
    fn gogh_keys_round_trip_masked() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        // Round trip through the masked storage: what comes back is what went in, and
        // the stored text is not the plaintext.
        assert!(ledger.save_gogh_keys(&["one".into(), "two-bytes-key".into()]).unwrap());
        let keys = ledger.gogh_keys();
        assert_eq!(keys, vec!["one".to_string(), "two-bytes-key".to_string()]);
        let stored: String = ledger
            .connection
            .query_row("SELECT gogh_keys FROM preferences WHERE id = 1", [], |row| row.get(0))
            .unwrap();
        assert!(!stored.contains("two-bytes-key"), "keys are stored masked, not in the clear");
        // Saving the same set again reports no change, so the watcher will not loop.
        assert!(!ledger.save_gogh_keys(&["one".into(), "two-bytes-key".into()]).unwrap());
        // A different set replaces the stored one.
        assert!(ledger.save_gogh_keys(&["three".into()]).unwrap());
        assert_eq!(ledger.gogh_keys(), vec!["three".to_string()]);
        // Duplicate keys collapse.
        assert!(!ledger.save_gogh_keys(&["three".into(), "three".into()]).unwrap());
        assert_eq!(ledger.gogh_keys(), vec!["three".to_string()]);
    }

    #[test]
    fn unnamed_sessions_recover_names_from_daily_totals() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let day = 1_763_289_600_000i64;
        let morning = day + 9 * 60 * MINUTE_MS;
        ledger.import_session(&Session {
            key: "g:1", start_ms: morning, end_ms: morning + 25 * MINUTE_MS,
            label: SourceLabel { name: None, color: None },
        }, None).unwrap();
        // The statistics ledger counts 25 minutes of 数学 that day; the activity log
        // recorded no name (as in multiplayer rooms).
        ledger.save_daily_total(local_day_ms(morning), "数学", 1500).unwrap();
        let recovered = ledger.recover_names_from_daily_totals().unwrap();
        assert_eq!(recovered, 1);
        let snap = ledger.snapshot().unwrap();
        assert_eq!(snap.blocks[0].source_name.as_deref(), Some("数学"));
        // 数学 anchors the seeded 数学学习 project, so the fallback block refiles.
        assert_eq!(snap.blocks[0].project_id, Some(1));
        // The reconciliation is idempotent: nothing is left to recover.
        assert_eq!(ledger.recover_names_from_daily_totals().unwrap(), 0);
    }

    #[test]
    fn multiplayer_room_sessions_recover_via_delta_reconciliation() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let day = 1_763_289_600_000i64;
        let morning = day + 9 * 60 * MINUTE_MS;
        let afternoon = day + 14 * 60 * MINUTE_MS;
        // Solo morning session logged with its preset; the afternoon room session is
        // the one gogh recorded without a name.
        ledger.import_session(&Session {
            key: "g:1", start_ms: morning, end_ms: morning + 25 * MINUTE_MS,
            label: SourceLabel { name: Some("数学"), color: None },
        }, None).unwrap();
        ledger.import_session(&Session {
            key: "g:2", start_ms: afternoon, end_ms: afternoon + 50 * MINUTE_MS,
            label: SourceLabel { name: None, color: None },
        }, None).unwrap();
        ledger.save_daily_total(local_day_ms(morning), "数学", 1500).unwrap();
        ledger.save_daily_total(local_day_ms(morning), "科研", 3000).unwrap();
        let recovered = ledger.recover_names_from_daily_totals().unwrap();
        assert_eq!(recovered, 1, "数学 is fully spent by the named session, so only 科研 remains");
        let snap = ledger.snapshot().unwrap();
        let room = snap.blocks.iter().find(|block| block.start_ms == afternoon).unwrap();
        assert_eq!(room.source_name.as_deref(), Some("科研"));
        // 科研 is not a keyword of any seeded project, so the project stays on the
        // fallback rather than being guessed.
        assert_eq!(room.project_id, Some(snap.fallback_project_id));
    }

    #[test]
    fn room_sessions_match_entries_one_to_one_by_duration() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let day = 1_763_289_600_000i64;
        let morning = day + 9 * 60 * MINUTE_MS;
        let afternoon = day + 14 * 60 * MINUTE_MS;
        for (key, start, minutes) in [("g:1", morning, 25), ("g:2", afternoon, 50)] {
            ledger.import_session(&Session {
                key, start_ms: start, end_ms: start + minutes * MINUTE_MS,
                label: SourceLabel { name: None, color: None },
            }, None).unwrap();
        }
        ledger.save_daily_total(local_day_ms(morning), "数学", 1500).unwrap();
        ledger.save_daily_total(local_day_ms(morning), "科研", 3000).unwrap();
        let recovered = ledger.recover_names_from_daily_totals().unwrap();
        assert_eq!(recovered, 2);
        let snap = ledger.snapshot().unwrap();
        let by_start = |start: i64| snap.blocks.iter().find(|block| block.start_ms == start).unwrap();
        assert_eq!(by_start(morning).source_name.as_deref(), Some("数学"));
        assert_eq!(by_start(afternoon).source_name.as_deref(), Some("科研"));
    }

    #[test]
    fn ambiguous_statistics_never_invent_a_name() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let day = 1_763_289_600_000i64;
        let morning = day + 9 * 60 * MINUTE_MS;
        ledger.import_session(&Session {
            key: "g:1", start_ms: morning, end_ms: morning + 25 * MINUTE_MS,
            label: SourceLabel { name: None, color: None },
        }, None).unwrap();
        // Two presets each claiming the same 25 minutes: the ledger cannot tell them
        // apart, so nothing is filled.
        ledger.save_daily_total(local_day_ms(morning), "数学", 1500).unwrap();
        ledger.save_daily_total(local_day_ms(morning), "科研", 1500).unwrap();
        let recovered = ledger.recover_names_from_daily_totals().unwrap();
        assert_eq!(recovered, 0);
        let snap = ledger.snapshot().unwrap();
        assert_eq!(snap.blocks[0].source_name, None);
    }

    #[test]
    fn gogh_presets_round_trip_deduped() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        assert!(ledger
            .save_gogh_presets(&["阅读".into(), "数学".into(), "阅读".into(), "untitled".into()])
            .unwrap());
        let stored: String = ledger
            .connection
            .query_row("SELECT gogh_presets FROM preferences WHERE id = 1", [], |row| row.get(0))
            .unwrap();
        let names: Vec<String> = serde_json::from_str(&stored).unwrap();
        // Sorted by code point, deduplicated, and the literal "untitled" is not a real
        // preset name.
        assert_eq!(names, vec!["数学".to_string(), "阅读".to_string()]);
        assert!(!ledger
            .save_gogh_presets(&["数学".into(), "阅读".into()])
            .unwrap(), "an unchanged list reports no update");
        // An empty list never wipes what gogh actually defines.
        assert!(!ledger.save_gogh_presets(&[]).unwrap());
        assert_eq!(names, vec!["数学".to_string(), "阅读".to_string()]);
    }

    #[test]
    fn split_and_merge_preserve_time_project_and_note() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let block = ledger
            .save_block(BlockEdit {
                id: None,
                start_ms: 0,
                end_ms: 31 * MINUTE_MS,
                project_id: Some(3),
                note: "完成初稿".into(),
                name: None,
            })
            .unwrap();
        assert!(ledger.split_block(block.id, block.end_ms).is_err());
        ledger.split_block(block.id, 15 * MINUTE_MS).unwrap();
        let blocks = ledger.snapshot().unwrap().blocks;
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].end_ms, blocks[1].start_ms);
        ledger.merge_blocks(block.id, blocks[1].id).unwrap();
        let merged = ledger.snapshot().unwrap().blocks;
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].end_ms, block.end_ms);
        assert_eq!(merged[0].project_id, block.project_id);
        assert_eq!(merged[0].note, block.note);
    }

    #[test]
    fn rpg_contracts_default_to_habit_and_sync_ledger_is_idempotent() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let contracts = ledger.project_contracts().unwrap();
        // Seeded projects default to habit (with smart inferred attribute); fallback (其他) defaults to none.
        assert!(contracts.iter().any(|c| c.project_id == 1 && c.contract_type == "habit" && c.attribute == "int"));
        assert!(contracts.iter().any(|c| c.project_id == 3 && c.attribute == "per"));
        assert!(contracts.iter().any(|c| c.project_id == ledger.fallback_project_id && c.contract_type == "none"));

        // Saving a daily contract assigns an ASCII cloud alias and keeps bound task metadata.
        let saved = ledger.save_project_contract(&rpg::ProjectContract {
            project_id: 1,
            contract_type: "daily".into(),
            target_minutes: 150,
            difficulty: 2.0,
            weekdays_mask: 31,
            cloud_alias: None,
            attribute: "int".into(),
            bound_task_id: Some("uuid-daily-math".into()),
            bound_task_text: Some("每日数学冲刺".into()),
            chunk_minutes: 30,
        }).unwrap();
        assert_eq!(saved.cloud_alias.as_deref(), Some("fl_daily_p1"));
        assert_eq!(saved.weekdays_mask, 31);
        assert_eq!(saved.bound_task_id.as_deref(), Some("uuid-daily-math"));
        assert_eq!(saved.chunk_minutes, 30);

        // Idempotent ledger lock: same (logical_date, slot_key) can only insert once.
        assert!(ledger.insert_rpg_slot("2026-12-06", "daily:1", 155, 0, None).unwrap());
        assert!(!ledger.insert_rpg_slot("2026-12-06", "daily:1", 180, 0, None).unwrap());
        assert_eq!(ledger.pending_cloud_sync_count("2026-12-06").unwrap(), 1);
        ledger.mark_rpg_slot_synced("2026-12-06", "daily:1", Some("{}")).unwrap();
        assert_eq!(ledger.pending_cloud_sync_count("2026-12-06").unwrap(), 0);
        assert_eq!(ledger.completed_daily_ids("2026-12-06").unwrap(), vec![1]);
    }

    #[test]
    fn backup_json_round_trip_deduplicates_existing_blocks() {
        let mut src = Ledger::open(Path::new(":memory:")).unwrap();
        src.save_block(BlockEdit {
            id: None,
            start_ms: 1_760_000_040_000,
            end_ms: 1_760_000_040_000 + 45 * MINUTE_MS,
            project_id: Some(1),
            note: "线性代数习题".into(),
            name: Some("线代".into()),
        }).unwrap();
        let json = src.export_backup_json().unwrap();
        let csv = src.export_blocks_csv().unwrap();
        assert!(csv.contains("线性代数习题"));
        assert!(csv.contains("线代"));

        let mut dst = Ledger::open(Path::new(":memory:")).unwrap();
        let (_, blocks1) = dst.import_backup_json(&json).unwrap();
        assert_eq!(blocks1, 1);
        // Re-importing the exact same backup must not create duplicates.
        let (_, blocks2) = dst.import_backup_json(&json).unwrap();
        assert_eq!(blocks2, 0);
    }

    #[test]
    fn save_daily_totals_batch_is_idempotent_and_skips_noop_writes() {
        let mut ledger = Ledger::open(Path::new(":memory:")).unwrap();
        let entries = [
            (1_760_000_000_000, "数学", 1800),
            (1_760_000_000_000, "英语", 1200),
            (1_760_086_400_000, "数学", 2400),
        ];
        assert_eq!(ledger.save_daily_totals_batch(&entries).unwrap(), 3);
        let before = ledger.connection.total_changes();
        // Repeating the identical batch must execute zero write statements.
        assert_eq!(ledger.save_daily_totals_batch(&entries).unwrap(), 0);
        assert_eq!(ledger.connection.total_changes(), before);

        // Updating a single entry writes only that one row.
        let updated = [
            (1_760_000_000_000, "数学", 1800),
            (1_760_000_000_000, "英语", 1500),
            (1_760_086_400_000, "数学", 2400),
        ];
        assert_eq!(ledger.save_daily_totals_batch(&updated).unwrap(), 1);
        assert_eq!(ledger.connection.total_changes(), before + 1);
    }
}
