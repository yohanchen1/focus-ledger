#[path = "../../../audit/habitica_bridge.rs"]
pub mod bridge;
pub use bridge::{auth, cloud};
pub mod copilot;
pub mod standalone;

use std::{collections::HashMap, thread, time::Duration};

use chrono::Duration as ChronoDuration;
use serde::{Deserialize, Serialize};

use crate::desktop::Desktop;

pub const BONUS_CHUNK_MINUTES: i64 = 25;
pub const BONUS_CLOUD_ALIAS: &str = "fl_bonus_focus";
const CLOUD_RATE_LIMIT_GAP: Duration = Duration::from_millis(450);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpgProfile {
    pub mode: String, // "standalone" | "habitica"
    pub habitica_user_id: Option<String>,
    pub habitica_username: Option<String>,
    pub day_start_hour: u32,
    pub hp: f64,
    pub max_hp: f64,
    pub exp: f64,
    pub to_next_level: f64,
    pub gp: f64,
    pub lvl: i64,
    pub active_boss_key: String,
    pub active_boss_name: String,
    pub boss_hp: f64,
    pub boss_max_hp: f64,
    pub last_cron_date: Option<String>,
    pub auto_alloc_strategy: String, // "manual" | "mage_int" | "boss_str" | "survivor_con" | "focus_mirror"
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContract {
    pub project_id: i64,
    pub contract_type: String, // "daily" | "habit" | "todo" | "none"
    pub target_minutes: i64,
    pub difficulty: f64,
    pub weekdays_mask: u32,
    pub cloud_alias: Option<String>,
    #[serde(default = "default_attr")]
    pub attribute: String,     // "str" | "int" | "con" | "per"
    #[serde(default)]
    pub bound_task_id: Option<String>,
    #[serde(default)]
    pub bound_task_text: Option<String>,
    #[serde(default = "default_chunk_minutes")]
    pub chunk_minutes: i64,
}

fn default_attr() -> String {
    "int".to_owned()
}

fn default_chunk_minutes() -> i64 {
    BONUS_CHUNK_MINUTES
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpgRewardNotice {
    pub id: i64,
    pub headline: String,
    pub detail: String,
    pub boss_dmg: f64,
    pub drop_dialog: Option<String>,
    pub is_cloud: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionStatus {
    pub key: String,
    pub name: String,
    pub title: String,
    pub unlocked_count: usize,
    pub total_count: usize,
    pub growth_percent: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpgSnapshot {
    pub profile: RpgProfile,
    pub contracts: Vec<ProjectContract>,
    pub logical_date: String,
    pub today_minutes: HashMap<i64, i64>,
    pub total_minutes: HashMap<i64, i64>,
    pub completed_daily_ids: Vec<i64>,
    pub completed_todo_ids: Vec<i64>,
    pub companion: CompanionStatus,
    pub cloud_stats: Option<cloud::CloudUserStats>,
    pub party_quest: Option<cloud::PartyQuestInfo>,
    pub cloud_tasks: Vec<cloud::CloudTask>,
    pub spells: Vec<copilot::ClassSpellInfo>,
    pub stat_advice: Option<copilot::StatAllocationAdvice>,
    pub last_reward: Option<RpgRewardNotice>,
    pub pending_cloud_sync: usize,
}

pub fn build_companion_status(profile: &RpgProfile) -> CompanionStatus {
    let active = standalone::companion_for_level(profile.lvl);
    let unlocked_count = standalone::LOCAL_COMPANIONS
        .iter()
        .filter(|c| profile.lvl >= c.unlock_level)
        .count();
    let growth_percent = ((profile.exp / profile.to_next_level.max(1.0)) * 100.0)
        .clamp(0.0, 100.0)
        .round() as u32;
    CompanionStatus {
        key: active.key.to_owned(),
        name: active.name.to_owned(),
        title: active.title.to_owned(),
        unlocked_count,
        total_count: standalone::LOCAL_COMPANIONS.len(),
        growth_percent,
    }
}

/// Runs L1 cross-day cron + today's contract & bonus chunk reconciliation.
/// Returns the latest reward notice if anything newly settled.
pub fn reconcile(state: &Desktop) -> Result<Option<RpgRewardNotice>, String> {
    let _guard = state
        .rpg_sync_lock
        .lock()
        .map_err(|_| "RPG 对账引擎繁忙。".to_owned())?;

    let (mut profile, contracts, project_names) = {
        let ledger = state.ledger()?;
        let profile = ledger.rpg_profile()?;
        let contracts = ledger.project_contracts()?;
        let names = ledger.project_name_map()?;
        (profile, contracts, names)
    };

    let today = standalone::current_logical_date(profile.day_start_hour);
    let today_str = standalone::logical_date_string(today);
    let yesterday = today - ChronoDuration::days(1);
    let yesterday_str = standalone::logical_date_string(yesterday);

    // 1. Standalone cross-day cron: penalize yesterday's missed dailies once.
    if profile.mode == "standalone" {
        let needs_cron = match profile.last_cron_date.as_deref() {
            None => false, // First run seeds last_cron_date without retroactive penalty.
            Some(last) => last < yesterday_str.as_str(),
        };
        if needs_cron {
            let (y_start, y_end) = standalone::logical_day_bounds(yesterday, profile.day_start_hour);
            let y_minutes = state.ledger()?.project_minutes_in_range(y_start, y_end)?;
            for contract in &contracts {
                if contract.contract_type != "daily" {
                    continue;
                }
                if !standalone::weekday_matches_mask(yesterday, contract.weekdays_mask) {
                    continue;
                }
                let done = *y_minutes.get(&contract.project_id).unwrap_or(&0);
                if done < contract.target_minutes {
                    standalone::apply_missed_daily_penalty(
                        &mut profile.hp,
                        done,
                        contract.target_minutes,
                        contract.difficulty,
                    );
                }
            }
            profile.last_cron_date = Some(yesterday_str);
            state.ledger()?.save_rpg_profile(&profile)?;
        } else if profile.last_cron_date.is_none() {
            profile.last_cron_date = Some(today_str.clone());
            state.ledger()?.save_rpg_profile(&profile)?;
        }
    }

    // 2. Compute today's logical-day effective minutes & all-time cumulative minutes per project.
    let (day_start_ms, day_end_ms) = standalone::logical_day_bounds(today, profile.day_start_hour);
    let (today_minutes, total_minutes_map) = {
        let ledger = state.ledger()?;
        (
            ledger.project_minutes_in_range(day_start_ms, day_end_ms)?,
            ledger.project_minutes_total()?,
        )
    };

    let cloud_creds = if profile.mode == "habitica" {
        profile
            .habitica_user_id
            .as_deref()
            .and_then(|uid| auth::load_api_token(uid).ok().map(|token| (uid.to_owned(), token)))
    } else {
        None
    };

    struct PendingSlot {
        slot_key: String,
        project_name: String,
        minutes: i64,
        task_type: String, // "daily" | "habit" | "todo"
        difficulty: f64,
        attribute: String,
        weekdays_mask: u32,
        bound_task_id: Option<String>,
        cloud_alias: String,
        cloud_title: String,
        chunk_minutes: i64,
    }

    let mut to_settle: Vec<PendingSlot> = Vec::new();
    let mut retry_slots: Vec<PendingSlot> = Vec::new();
    {
        let ledger = state.ledger()?;
        let pending_cloud: std::collections::HashSet<String> = if cloud_creds.is_some() {
            ledger.rpg_pending_cloud_slots(&today_str)?.into_iter().collect()
        } else {
            std::collections::HashSet::new()
        };
        let done_todos: std::collections::HashSet<i64> =
            ledger.completed_todo_ids()?.into_iter().collect();

        for contract in &contracts {
            if contract.contract_type == "none" {
                continue;
            }
            let pname = project_names
                .get(&contract.project_id)
                .cloned()
                .unwrap_or_else(|| format!("项目 #{}", contract.project_id));
            let chunk_size = contract.chunk_minutes.max(5);

            // A. To-Do milestone: tracks cumulative total minutes across all days.
            if contract.contract_type == "todo" {
                let cum_min = *total_minutes_map.get(&contract.project_id).unwrap_or(&0);
                if cum_min >= contract.target_minutes && !done_todos.contains(&contract.project_id) {
                    let slot_key = format!("todo:{}", contract.project_id);
                    let alias = contract
                        .cloud_alias
                        .clone()
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| format!("fl_todo_p{}", contract.project_id));
                    let item = PendingSlot {
                        slot_key: slot_key.clone(),
                        project_name: pname.clone(),
                        minutes: cum_min,
                        task_type: "todo".into(),
                        difficulty: contract.difficulty,
                        attribute: contract.attribute.clone(),
                        weekdays_mask: 127,
                        bound_task_id: contract.bound_task_id.clone(),
                        cloud_alias: alias,
                        cloud_title: format!("🎯 [FL] {pname} (累计 {}m)", contract.target_minutes),
                        chunk_minutes: chunk_size,
                    };
                    if !ledger.rpg_slot_exists(&today_str, &slot_key)? {
                        to_settle.push(item);
                    } else if pending_cloud.contains(&slot_key) {
                        retry_slots.push(item);
                    }
                }
                continue;
            }

            let total_min = *today_minutes.get(&contract.project_id).unwrap_or(&0);
            if total_min <= 0 {
                continue;
            }

            // B. Daily contract: completes once per logical day, then overflow chunks score Habit.
            if contract.contract_type == "daily"
                && standalone::weekday_matches_mask(today, contract.weekdays_mask)
            {
                if total_min >= contract.target_minutes {
                    let slot_key = format!("daily:{}", contract.project_id);
                    let alias = contract
                        .cloud_alias
                        .clone()
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| format!("fl_daily_p{}", contract.project_id));
                    let item = PendingSlot {
                        slot_key: slot_key.clone(),
                        project_name: pname.clone(),
                        minutes: total_min,
                        task_type: "daily".into(),
                        difficulty: contract.difficulty,
                        attribute: contract.attribute.clone(),
                        weekdays_mask: contract.weekdays_mask,
                        bound_task_id: contract.bound_task_id.clone(),
                        cloud_alias: alias,
                        cloud_title: format!("⚡ [FL] {pname} (目标 {}m)", contract.target_minutes),
                        chunk_minutes: chunk_size,
                    };
                    if !ledger.rpg_slot_exists(&today_str, &slot_key)? {
                        to_settle.push(item);
                    } else if pending_cloud.contains(&slot_key) {
                        retry_slots.push(item);
                    }
                }
                let overflow = total_min - contract.target_minutes;
                if overflow >= chunk_size {
                    let chunks = overflow / chunk_size;
                    for chunk in 1..=chunks {
                        let slot_key = format!("bonus:{}:chunk_{chunk}", contract.project_id);
                        let item = PendingSlot {
                            slot_key: slot_key.clone(),
                            project_name: pname.clone(),
                            minutes: total_min,
                            task_type: "habit".into(),
                            difficulty: 0.5,
                            attribute: contract.attribute.clone(),
                            weekdays_mask: 127,
                            bound_task_id: None,
                            cloud_alias: BONUS_CLOUD_ALIAS.to_owned(),
                            cloud_title: "🔥 [FL] 超额专注连击 (+25m)".to_owned(),
                            chunk_minutes: chunk_size,
                        };
                        if !ledger.rpg_slot_exists(&today_str, &slot_key)? {
                            to_settle.push(item);
                        } else if pending_cloud.contains(&slot_key) {
                            retry_slots.push(item);
                        }
                    }
                }
            } else if matches!(contract.contract_type.as_str(), "habit" | "elective")
                && total_min >= chunk_size
            {
                // C. Habit contract: every `chunk_minutes` triggers +1 on bound Habit or dedicated `[FL]` Habit.
                let chunks = total_min / chunk_size;
                let alias = contract
                    .cloud_alias
                    .clone()
                    .filter(|a| !a.is_empty())
                    .unwrap_or_else(|| format!("fl_habit_p{}", contract.project_id));
                for chunk in 1..=chunks {
                    let slot_key = format!("bonus:{}:chunk_{chunk}", contract.project_id);
                    let item = PendingSlot {
                        slot_key: slot_key.clone(),
                        project_name: pname.clone(),
                        minutes: total_min,
                        task_type: "habit".into(),
                        difficulty: contract.difficulty.min(1.5),
                        attribute: contract.attribute.clone(),
                        weekdays_mask: 127,
                        bound_task_id: contract.bound_task_id.clone(),
                        cloud_alias: alias.clone(),
                        cloud_title: format!("🔥 [FL] {pname} (+{}m)", chunk_size),
                        chunk_minutes: chunk_size,
                    };
                    if !ledger.rpg_slot_exists(&today_str, &slot_key)? {
                        to_settle.push(item);
                    } else if pending_cloud.contains(&slot_key) {
                        retry_slots.push(item);
                    }
                }
            }
        }
    }

    let mut latest_notice: Option<RpgRewardNotice> = None;
    let mut cloud_calls = 0usize;
    let mut cloud_scored_any = false;

    // Reserve all newly earned slots before hitting the network.
    let mut work: Vec<PendingSlot> = Vec::new();
    for slot in to_settle {
        let inserted = state.ledger()?.insert_rpg_slot(
            &today_str,
            &slot.slot_key,
            slot.minutes,
            0,
            None,
        )?;
        if inserted {
            work.push(slot);
        }
    }
    work.extend(retry_slots);

    for slot in work {
        let is_one_shot = matches!(slot.task_type.as_str(), "daily" | "todo");
        if let Some((ref uid, ref token)) = cloud_creds {
            if cloud_calls > 0 {
                thread::sleep(CLOUD_RATE_LIMIT_GAP);
            }
            cloud_calls += 1;

            // If bound directly to an existing Habitica cloud task ID, use that exact ID
            // without creating any duplicate `[FL]` task!
            let (target_id, ensure_res) = if let Some(ref bound_id) = slot.bound_task_id {
                let checked = match cloud::check_task_completed(uid, token, bound_id) {
                    Ok(Some(done)) => Ok(done),
                    Ok(None) => {
                        // Bound task was deleted on Habitica; fall back to alias creation.
                        cloud::ensure_cloud_task(
                            uid,
                            token,
                            &slot.cloud_alias,
                            &slot.cloud_title,
                            &slot.task_type,
                            slot.difficulty,
                            &slot.attribute,
                            slot.weekdays_mask,
                        )
                    }
                    Err(e) => Err(e),
                };
                (bound_id.clone(), checked)
            } else {
                let res = cloud::ensure_cloud_task(
                    uid,
                    token,
                    &slot.cloud_alias,
                    &slot.cloud_title,
                    &slot.task_type,
                    slot.difficulty,
                    &slot.attribute,
                    slot.weekdays_mask,
                );
                (slot.cloud_alias.clone(), res)
            };

            match ensure_res {
                Ok(true) if is_one_shot => {
                    let notice = RpgRewardNotice {
                        id: chrono::Utc::now().timestamp_millis(),
                        headline: format!("{} 契约达成", slot.project_name),
                        detail: "Habitica 云端该任务已勾选，已自动对齐。".into(),
                        boss_dmg: 0.0,
                        drop_dialog: None,
                        is_cloud: true,
                    };
                    let reward_json = serde_json::to_string(&notice).ok();
                    state.ledger()?.mark_rpg_slot_synced(&today_str, &slot.slot_key, reward_json.as_deref())?;
                    latest_notice = Some(notice);
                }
                Ok(_) => {
                    thread::sleep(CLOUD_RATE_LIMIT_GAP);
                    cloud_calls += 1;
                    if let Ok(reward) = cloud::score_task_up(uid, token, &target_id) {
                        profile.hp = reward.hp;
                        profile.exp = reward.exp;
                        profile.gp = reward.gp;
                        profile.lvl = reward.lvl;
                        let _ = state.ledger()?.save_rpg_profile(&profile);
                        if let Ok(mut guard) = state.cloud_stats.lock() {
                            if let Some(ref mut stats) = *guard {
                                stats.hp = reward.hp;
                                stats.exp = reward.exp;
                                stats.gp = reward.gp;
                                stats.lvl = reward.lvl;
                            }
                        }
                        cloud_scored_any = true;
                        let headline = match slot.task_type.as_str() {
                            "daily" => format!("{} 日常契约达成", slot.project_name),
                            "todo" => format!("{} 待办里程碑达成", slot.project_name),
                            _ => format!("{} 习惯连击 (+{}m)", slot.project_name, slot.chunk_minutes),
                        };
                        let mut parts = vec!["已同步 Habitica".to_owned()];
                        if reward.quest_dmg > 0.05 {
                            parts.push(format!("对 Boss 造成 {:.1} 伤害", reward.quest_dmg));
                        }
                        if let Some(ref drop) = reward.drop_dialog {
                            parts.push(drop.clone());
                        }
                        let notice = RpgRewardNotice {
                            id: chrono::Utc::now().timestamp_millis(),
                            headline,
                            detail: parts.join(" · "),
                            boss_dmg: reward.quest_dmg,
                            drop_dialog: reward.drop_dialog,
                            is_cloud: true,
                        };
                        let reward_json = serde_json::to_string(&notice).ok();
                        let _ = state.ledger()?.mark_rpg_slot_synced(
                            &today_str,
                            &slot.slot_key,
                            reward_json.as_deref(),
                        );
                        latest_notice = Some(notice);
                    }
                }
                Err(_) => {
                    // Keep synced_cloud = 0 so a later sync retries when back online.
                }
            }
        } else {
            // L1 Standalone local engine.
            let settled = standalone::settle_local_reward(
                &mut profile.hp,
                profile.max_hp,
                &mut profile.exp,
                &mut profile.to_next_level,
                &mut profile.gp,
                &mut profile.lvl,
                &mut profile.active_boss_key,
                &mut profile.boss_hp,
                &mut profile.boss_max_hp,
                slot.difficulty,
            );
            profile.active_boss_name = standalone::boss_by_key(&profile.active_boss_key).name.to_owned();
            state.ledger()?.save_rpg_profile(&profile)?;
            let headline = match slot.task_type.as_str() {
                "daily" => format!("{} 日常契约达成", slot.project_name),
                "todo" => format!("{} 待办里程碑达成", slot.project_name),
                _ => format!("{} 专注连击 (+{}m)", slot.project_name, slot.chunk_minutes),
            };
            let mut parts = vec![
                format!("+{:.0} XP", settled.gained_exp),
                format!("+{:.1} 金币", settled.gained_gp),
                format!("对 Boss 造成 {:.1} 伤害", settled.boss_dmg),
            ];
            if let Some(boss) = settled.defeated_boss {
                parts.push(format!("击败了 {boss}！"));
            }
            if settled.leveled_up {
                parts.push(format!("升级至 Lv.{}（HP 回满）", profile.lvl));
            }
            let notice = RpgRewardNotice {
                id: chrono::Utc::now().timestamp_millis(),
                headline,
                detail: parts.join(" · "),
                boss_dmg: settled.boss_dmg,
                drop_dialog: None,
                is_cloud: false,
            };
            let reward_json = serde_json::to_string(&notice).ok();
            let _ = state.ledger()?.mark_rpg_slot_synced(&today_str, &slot.slot_key, reward_json.as_deref());
            latest_notice = Some(notice);
        }
    }

    if cloud_scored_any {
        thread::sleep(CLOUD_RATE_LIMIT_GAP);
        let _ = refresh_cloud_state(state);
    }

    if let Some(ref notice) = latest_notice {
        if let Ok(mut guard) = state.last_rpg_reward.lock() {
            *guard = Some(notice.clone());
        }
    }
    Ok(latest_notice)
}

/// Refreshes cloud user stats, party quest info, and all 4-pillar cloud tasks from Habitica.
/// If the user enabled an automatic stat-allocation strategy and has unallocated points, applies it too.
pub fn refresh_cloud_state(state: &Desktop) -> Result<(), String> {
    let mut profile = state.ledger()?.rpg_profile()?;
    if profile.mode != "habitica" {
        return Ok(());
    }
    let Some(uid) = profile.habitica_user_id.clone() else {
        return Ok(());
    };
    let token = auth::load_api_token(&uid)?;
    let mut stats = cloud::fetch_user_stats(&uid, &token)?;
    let party = cloud::fetch_party_quest(&uid, &token);

    // Optional automatic stat point allocation when user opted into a non-manual strategy.
    if stats.points > 0 && profile.auto_alloc_strategy != "manual" {
        let focus_mins = copilot::recent_attribute_minutes(state, profile.day_start_hour);
        let boss_active = party.as_ref().is_some_and(|p| p.active);
        let hp_ratio = stats.hp / stats.max_hp.max(1.0);
        let (alloc, _) = copilot::compute_deterministic_allocation(
            stats.points,
            &stats.class_name,
            &profile.auto_alloc_strategy,
            &focus_mins,
            boss_active,
            hp_ratio,
        );
        if alloc.iter().sum::<i64>() > 0 {
            thread::sleep(CLOUD_RATE_LIMIT_GAP);
            if cloud::allocate_stat_points(&uid, &token, alloc[0], alloc[1], alloc[2], alloc[3]).is_ok() {
                thread::sleep(CLOUD_RATE_LIMIT_GAP);
                if let Ok(refreshed) = cloud::fetch_user_stats(&uid, &token) {
                    stats = refreshed;
                }
            }
        }
    }

    profile.habitica_username = Some(stats.username.clone());
    profile.hp = stats.hp;
    profile.max_hp = stats.max_hp;
    profile.exp = stats.exp;
    profile.to_next_level = stats.to_next_level;
    profile.gp = stats.gp;
    profile.lvl = stats.lvl;
    profile.day_start_hour = stats.day_start;
    state.ledger()?.save_rpg_profile(&profile)?;
    if let Ok(mut guard) = state.cloud_stats.lock() {
        *guard = Some(stats);
    }
    if let Ok(mut guard) = state.party_quest.lock() {
        *guard = party;
    }

    thread::sleep(CLOUD_RATE_LIMIT_GAP);
    if let Ok(tasks) = cloud::fetch_user_tasks(&uid, &token) {
        if let Ok(mut guard) = state.cloud_tasks.lock() {
            *guard = tasks;
        }
    }
    Ok(())
}
