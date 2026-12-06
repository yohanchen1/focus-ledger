//! Habitica RPG AI Copilot:
//! 1. Stat point allocation recommendations (deterministic + optional LLM refinement)
//! 2. Official 4-class x 4-spell tactical panel with full-MP & Boss recommendations
//! 3. Daily focus-to-Habitica task & checklist matching (LLM + offline fuzzy fallback)

use std::collections::{HashMap, HashSet};

use chrono::Duration as ChronoDuration;
use serde::{Deserialize, Serialize};

use crate::{desktop::Desktop, ledger::Ledger, llm};

use super::{
    cloud::{CloudTask, CloudUserStats, PartyQuestInfo},
    standalone, ProjectContract, RpgProfile,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatAllocationAdvice {
    pub available_points: i64,
    pub strategy: String,
    pub add_str: i64,
    pub add_int: i64,
    pub add_con: i64,
    pub add_per: i64,
    pub rationale: String,
    pub focus_attr_minutes: HashMap<String, i64>,
    pub used_llm: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassSpellInfo {
    pub id: String,
    pub name: String,
    pub mana: i64,
    pub unlock_level: i64,
    pub target_type: String, // "task" | "party" | "self"
    pub description: String,
    pub unlocked: bool,
    pub can_cast: bool,
    pub recommended: bool,
    pub recommend_reason: Option<String>,
    pub suggested_target_id: Option<String>,
    pub suggested_target_text: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskMatchSuggestion {
    pub task_id: String,
    pub task_type: String,
    pub task_text: String,
    pub checklist_item_id: Option<String>,
    pub checklist_text: Option<String>,
    pub reason: String,
    pub confidence: f64,
}

/// Computes recent 7-day focus minutes grouped by each project's configured RPG attribute (`str`/`int`/`con`/`per`)
/// using an already-locked `Ledger` and pre-loaded contracts (avoids extra SQLite lock acquisitions in snapshots).
pub fn recent_attribute_minutes_from_ledger(
    ledger: &Ledger,
    contracts: &[ProjectContract],
    day_start_hour: u32,
) -> HashMap<String, i64> {
    let mut out = HashMap::from([
        ("str".to_owned(), 0),
        ("int".to_owned(), 0),
        ("con".to_owned(), 0),
        ("per".to_owned(), 0),
    ]);
    let today = standalone::current_logical_date(day_start_hour);
    let week_ago = today - ChronoDuration::days(6);
    let (start_ms, _) = standalone::logical_day_bounds(week_ago, day_start_hour);
    let (_, end_ms) = standalone::logical_day_bounds(today, day_start_hour);

    let Ok(minutes) = ledger.project_minutes_in_range(start_ms, end_ms) else { return out };
    let attr_by_project: HashMap<i64, &str> = contracts
        .iter()
        .map(|c| (c.project_id, c.attribute.as_str()))
        .collect();
    for (pid, mins) in minutes {
        let attr = attr_by_project.get(&pid).copied().unwrap_or("int");
        if let Some(entry) = out.get_mut(attr) {
            *entry += mins;
        }
    }
    out
}

/// Computes recent 7-day focus minutes grouped by each project's configured RPG attribute (`str`/`int`/`con`/`per`).
pub fn recent_attribute_minutes(state: &Desktop, day_start_hour: u32) -> HashMap<String, i64> {
    let Ok(ledger) = state.ledger() else {
        return HashMap::from([
            ("str".to_owned(), 0),
            ("int".to_owned(), 0),
            ("con".to_owned(), 0),
            ("per".to_owned(), 0),
        ]);
    };
    let contracts = ledger.project_contracts().unwrap_or_default();
    recent_attribute_minutes_from_ledger(&ledger, &contracts, day_start_hour)
}

/// Pure deterministic stat advice computed from already-fetched snapshot state (zero extra locks).
pub fn recommend_stat_allocation_offline(
    profile: &RpgProfile,
    stats: &CloudUserStats,
    boss_active: bool,
    focus_mins: HashMap<String, i64>,
    strategy_override: Option<&str>,
) -> StatAllocationAdvice {
    let hp_ratio = stats.hp / stats.max_hp.max(1.0);
    let strategy = strategy_override
        .filter(|s| !s.is_empty())
        .unwrap_or(&profile.auto_alloc_strategy)
        .to_owned();
    let (alloc, rationale) = compute_deterministic_allocation(
        stats.points,
        &stats.class_name,
        &strategy,
        &focus_mins,
        boss_active,
        hp_ratio,
    );
    StatAllocationAdvice {
        available_points: stats.points,
        strategy,
        add_str: alloc[0],
        add_int: alloc[1],
        add_con: alloc[2],
        add_per: alloc[3],
        rationale,
        focus_attr_minutes: focus_mins,
        used_llm: false,
    }
}

/// Distributes `points` deterministically across `(str, int, con, per)` by normalized weights.
fn distribute_by_weights(points: i64, weights: [f64; 4]) -> [i64; 4] {
    if points <= 0 {
        return [0, 0, 0, 0];
    }
    let sum: f64 = weights.iter().copied().sum();
    let norm = if sum <= 0.0001 {
        [0.25, 0.25, 0.25, 0.25]
    } else {
        [
            weights[0] / sum,
            weights[1] / sum,
            weights[2] / sum,
            weights[3] / sum,
        ]
    };
    let mut alloc = [0i64; 4];
    let mut remainders = [(0usize, 0.0f64); 4];
    let mut used = 0i64;
    for i in 0..4 {
        let exact = norm[i] * points as f64;
        let floor = exact.floor() as i64;
        alloc[i] = floor;
        used += floor;
        remainders[i] = (i, exact - floor as f64);
    }
    remainders.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut rem = points - used;
    for (idx, _) in remainders {
        if rem <= 0 {
            break;
        }
        alloc[idx] += 1;
        rem -= 1;
    }
    alloc
}

pub fn compute_deterministic_allocation(
    points: i64,
    class_name: &str,
    strategy: &str,
    focus_mins: &HashMap<String, i64>,
    boss_active: bool,
    hp_ratio: f64,
) -> ([i64; 4], String) {
    let cls = class_name.to_lowercase();
    let weights = match strategy {
        "mage_int" => [0.0, 0.72, 0.0, 0.28],
        "boss_str" => {
            if cls == "wizard" || cls == "mage" {
                // Mage Boss damage (Fireball) scales off INT!
                [0.25, 0.75, 0.0, 0.0]
            } else {
                [0.70, 0.30, 0.0, 0.0]
            }
        }
        "survivor_con" => match cls.as_str() {
            "wizard" | "mage" | "healer" => [0.0, 0.40, 0.60, 0.0],
            "rogue" => [0.0, 0.0, 0.60, 0.40],
            _ => [0.40, 0.0, 0.60, 0.0],
        },
        "focus_mirror" => {
            let s = *focus_mins.get("str").unwrap_or(&0) as f64;
            let i = *focus_mins.get("int").unwrap_or(&0) as f64;
            let c = *focus_mins.get("con").unwrap_or(&0) as f64;
            let p = *focus_mins.get("per").unwrap_or(&0) as f64;
            if s + i + c + p > 0.0 {
                [s, i, c, p]
            } else {
                [0.2, 0.5, 0.1, 0.2]
            }
        }
        _ => {
            // Smart default tailored to class + HP safety + Boss presence.
            let mut w = match cls.as_str() {
                "wizard" | "mage" => [0.0, 0.70, 0.05, 0.25],
                "rogue" => [0.25, 0.10, 0.05, 0.60],
                "healer" => [0.0, 0.45, 0.50, 0.05],
                _ => [0.60, 0.20, 0.15, 0.05],
            };
            if boss_active {
                if cls == "wizard" || cls == "mage" {
                    w[1] += 0.20;
                } else {
                    w[0] += 0.25;
                }
            }
            if hp_ratio < 0.55 {
                w[2] += 0.35;
            }
            w
        }
    };

    let alloc = distribute_by_weights(points, weights);
    let reason = if points <= 0 {
        "当前没有未分配的属性点，升级后会自动生成最优加点方案。".to_owned()
    } else {
        match strategy {
            "mage_int" => format!(
                "冲级法师流：主堆智力 INT（+{0}）拉高经验加成与法力上限，副点感知 PER（+{1}）提升宠物蛋与金币掉率。",
                alloc[1], alloc[3]
            ),
            "boss_str" => format!(
                "副本输出流：针对当前职业强化 Boss 伤害主属性（STR +{0} / INT +{1}），加速小队推本。",
                alloc[0], alloc[1]
            ),
            "survivor_con" => format!(
                "熬夜护肝流：优先堆体质 CON（+{0}）大幅降低漏签扣血风险，兼顾主属性成长。",
                alloc[2]
            ),
            "focus_mirror" => format!(
                "按你近 7 天真实专注时长分布写实加点（STR +{0} · INT +{1} · CON +{2} · PER +{3}）。",
                alloc[0], alloc[1], alloc[2], alloc[3]
            ),
            _ => {
                let mut notes = Vec::new();
                if hp_ratio < 0.55 {
                    notes.push("当前血量偏低已补足体质防猝死");
                }
                if boss_active {
                    notes.push("小队正在讨伐副本已倾斜输出属性");
                }
                if notes.is_empty() {
                    notes.push("贴合当前职业主属性与收益曲线");
                }
                format!(
                    "智能推荐（{}）：STR +{} · INT +{} · CON +{} · PER +{}。",
                    notes.join("，"),
                    alloc[0],
                    alloc[1],
                    alloc[2],
                    alloc[3]
                )
            }
        }
    };
    (alloc, reason)
}

#[derive(Deserialize)]
struct LlmStatReply {
    str: i64,
    int: i64,
    con: i64,
    per: i64,
    rationale: String,
}

/// Produces a stat allocation recommendation, optionally asking the configured LLM to refine
/// both the distribution and the tactical explanation based on the user's real focus pattern.
pub fn recommend_stat_allocation(
    state: &Desktop,
    strategy_override: Option<&str>,
    use_llm: bool,
) -> Result<StatAllocationAdvice, String> {
    let (profile, prefs) = {
        let ledger = state.ledger()?;
        (ledger.rpg_profile()?, ledger.preferences()?)
    };
    let stats = state
        .cloud_stats
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or_else(|| "请先绑定并同步 Habitica 账号后再使用属性加点军师。".to_owned())?;
    let party = state.party_quest.lock().ok().and_then(|g| g.clone());
    let boss_active = party.as_ref().is_some_and(|p| p.active);
    let hp_ratio = stats.hp / stats.max_hp.max(1.0);
    let focus_mins = recent_attribute_minutes(state, profile.day_start_hour);
    let strategy = strategy_override
        .filter(|s| !s.is_empty())
        .unwrap_or(&profile.auto_alloc_strategy)
        .to_owned();

    let (mut alloc, mut rationale) = compute_deterministic_allocation(
        stats.points,
        &stats.class_name,
        &strategy,
        &focus_mins,
        boss_active,
        hp_ratio,
    );
    let mut used_llm = false;

    if use_llm && stats.points > 0 && prefs.llm_enabled && !prefs.llm_base_url.trim().is_empty() {
        let sys = "你是 Habitica RPG 策略军师。根据玩家职业、当前四维属性、未分配点数、血蓝状态、小队是否正在打 Boss 以及近 7 天真实专注时长分布，给出最优属性分配方案。\
只输出 JSON：{\"str\": 0, \"int\": 2, \"con\": 0, \"per\": 1, \"rationale\": \"1-2句简明中文建议\"}。\
四个整数必须非负且总和严格等于未分配点数。";
        let user_prompt = format!(
            "职业：{}，等级：Lv.{}\n当前属性：STR {} (+{}), INT {} (+{}), CON {} (+{}), PER {} (+{})\n未分配点数：{}\n生命值：{:.0}/{:.0}，法力值：{:.0}/{:.0}\n小队副本进行中：{}\n偏好流派：{}\n近7天专注时长分布（分钟）：STR={}, INT={}, CON={}, PER={}",
            stats.class_name,
            stats.lvl,
            stats.stat_str,
            stats.buff_str,
            stats.stat_int,
            stats.buff_int,
            stats.stat_con,
            stats.buff_con,
            stats.stat_per,
            stats.buff_per,
            stats.points,
            stats.hp,
            stats.max_hp,
            stats.mp,
            stats.max_mp,
            if boss_active { "是" } else { "否" },
            strategy,
            focus_mins.get("str").unwrap_or(&0),
            focus_mins.get("int").unwrap_or(&0),
            focus_mins.get("con").unwrap_or(&0),
            focus_mins.get("per").unwrap_or(&0),
        );
        if let Ok(json) = llm::complete_json(
            &prefs.llm_base_url,
            &prefs.llm_api_key,
            &prefs.llm_model,
            sys,
            &user_prompt,
        ) {
            if let Ok(parsed) = serde_json::from_str::<LlmStatReply>(&json) {
                let valid = parsed.str >= 0
                    && parsed.int >= 0
                    && parsed.con >= 0
                    && parsed.per >= 0
                    && (parsed.str + parsed.int + parsed.con + parsed.per) == stats.points;
                if valid && !parsed.rationale.trim().is_empty() {
                    alloc = [parsed.str, parsed.int, parsed.con, parsed.per];
                    rationale = parsed.rationale.trim().to_owned();
                    used_llm = true;
                }
            }
        }
    }

    Ok(StatAllocationAdvice {
        available_points: stats.points,
        strategy,
        add_str: alloc[0],
        add_int: alloc[1],
        add_con: alloc[2],
        add_per: alloc[3],
        rationale,
        focus_attr_minutes: focus_mins,
        used_llm,
    })
}

/// Builds the official 4-spell tactical list for the user's current Habitica class,
/// automatically selecting the highest-value blue task for task-targeted spells.
pub fn build_class_spells(
    stats: &CloudUserStats,
    party: Option<&PartyQuestInfo>,
    tasks: &[CloudTask],
) -> Vec<ClassSpellInfo> {
    let cls = stats.class_name.to_lowercase();
    let mp_ratio = stats.mp / stats.max_mp.max(1.0);
    let boss_active = party.is_some_and(|p| p.active);
    let teammate_low_hp = party.is_some_and(|p| {
        p.members
            .iter()
            .any(|m| (m.hp / m.max_hp.max(1.0)) < 0.65)
    });
    let teammate_low_mp = party.is_some_and(|p| {
        p.members
            .iter()
            .any(|m| m.name != stats.username && (m.mp / m.max_mp.max(1.0)) < 0.55)
    });
    let has_party = party.is_some_and(|p| p.member_count > 1);

    // Best task target for task-targeted spells (Fireball / Backstab / Pickpocket / Smash):
    // Habitica scales spell reward directly with task `value` (bluer = higher reward).
    let best_task = tasks
        .iter()
        .filter(|t| t.task_type != "reward")
        .max_by(|a, b| a.value.total_cmp(&b.value));

    struct SpellDef {
        id: &'static str,
        name: &'static str,
        mana: i64,
        unlock_level: i64,
        target_type: &'static str,
        description: &'static str,
    }

    let defs: [SpellDef; 4] = match cls.as_str() {
        "wizard" | "mage" => [
            SpellDef {
                id: "fireball",
                name: "爆发火焰",
                mana: 10,
                unlock_level: 11,
                target_type: "task",
                description: "对高价值蓝任务施放：获得额外 XP 并对 Boss 造成高额法伤",
            },
            SpellDef {
                id: "mpheal",
                name: "以太涌动",
                mana: 30,
                unlock_level: 12,
                target_type: "party",
                description: "为全体队友恢复大量法力值 MP（自己除外）",
            },
            SpellDef {
                id: "earth",
                name: "地震",
                mana: 35,
                unlock_level: 13,
                target_type: "party",
                description: "提升全队智力 INT，大幅放大今日经验获取与回蓝效率",
            },
            SpellDef {
                id: "frost",
                name: "寒冰凝视",
                mana: 40,
                unlock_level: 14,
                target_type: "self",
                description: "冻结所有日常连击，今晚即便漏签也不中断连胜天数",
            },
        ],
        "rogue" => [
            SpellDef {
                id: "pickPocket",
                name: "顺手牵羊",
                mana: 10,
                unlock_level: 11,
                target_type: "task",
                description: "从高价值任务中立即获取额外金币 GP",
            },
            SpellDef {
                id: "backStab",
                name: "背刺",
                mana: 15,
                unlock_level: 12,
                target_type: "task",
                description: "对蓝任务发动强力暴击，赚取大量 XP/金币并重创 Boss",
            },
            SpellDef {
                id: "toolsOfTrade",
                name: "行窃工具",
                mana: 25,
                unlock_level: 13,
                target_type: "party",
                description: "提升全队感知 PER，拉高宠物蛋、食物与金币掉率",
            },
            SpellDef {
                id: "stealth",
                name: "潜行",
                mana: 45,
                unlock_level: 14,
                target_type: "self",
                description: "今晚免疫部分未完成日常任务的扣血惩罚",
            },
        ],
        "healer" => [
            SpellDef {
                id: "heal",
                name: "治愈之光",
                mana: 15,
                unlock_level: 11,
                target_type: "self",
                description: "立即回复自身生命值 HP",
            },
            SpellDef {
                id: "brightness",
                name: "炽热光芒",
                mana: 15,
                unlock_level: 12,
                target_type: "self",
                description: "将所有任务向蓝色净化，降低红任务带来的伤害",
            },
            SpellDef {
                id: "protectAura",
                name: "守护光环",
                mana: 30,
                unlock_level: 13,
                target_type: "party",
                description: "为全队施加体质 CON 护盾，减少漏签与 Boss 反击伤害",
            },
            SpellDef {
                id: "healAll",
                name: "祝福",
                mana: 25,
                unlock_level: 14,
                target_type: "party",
                description: "立即为全体队友回复生命值 HP",
            },
        ],
        _ => [
            SpellDef {
                id: "smash",
                name: "野蛮猛击",
                mana: 10,
                unlock_level: 11,
                target_type: "task",
                description: "让任务变蓝并对当前副本 Boss 造成强力打击",
            },
            SpellDef {
                id: "defensiveStance",
                name: "防御姿态",
                mana: 25,
                unlock_level: 12,
                target_type: "self",
                description: "提升自身体质 CON，减少漏签与 Boss 伤害",
            },
            SpellDef {
                id: "valorousPresence",
                name: "英勇威压",
                mana: 20,
                unlock_level: 13,
                target_type: "party",
                description: "提升全队力量 STR，显著提高小队暴击与 Boss 伤害",
            },
            SpellDef {
                id: "intimidate",
                name: "威吓凝视",
                mana: 15,
                unlock_level: 14,
                target_type: "party",
                description: "提升全队体质 CON，稳住全队血线",
            },
        ],
    };

    defs.into_iter()
        .map(|d| {
            let unlocked = stats.lvl >= d.unlock_level;
            let has_mana = stats.mp + 0.01 >= d.mana as f64;
            let needs_task = d.target_type == "task";
            let can_cast = unlocked && has_mana && (!needs_task || best_task.is_some());

            let recommend_reason = if !can_cast {
                None
            } else {
                match d.id {
                    "fireball" if boss_active => Some("Boss 副本进行中，火球可同步打伤害与刷经验".into()),
                    "fireball" if mp_ratio >= 0.8 => Some("法力即将溢出，建议释放爆发火焰换取额外经验".into()),
                    "earth" if !boss_active && mp_ratio >= 0.75 => Some("满蓝优先给全队挂智力 Buff，放大今日收益".into()),
                    "mpheal" if has_party && teammate_low_mp => Some("队友法力偏低，释放以太涌动支援小队".into()),
                    "smash" | "backStab" if boss_active => Some("Boss 副本进行中，适合倾泻法力打爆发伤害".into()),
                    "toolsOfTrade" if mp_ratio >= 0.8 => Some("满蓝可给全队加感知，提升刷蛋与金币掉率".into()),
                    "valorousPresence" if boss_active => Some("先挂英勇威压再打卡，放大全队 Boss 伤害".into()),
                    "healAll" if has_party && teammate_low_hp => Some("有队友血量低于 65%，建议施放全队祝福回血".into()),
                    "heal" if (stats.hp / stats.max_hp.max(1.0)) < 0.65 => Some("当前自身血量偏低，建议立即回血".into()),
                    _ => None,
                }
            };

            ClassSpellInfo {
                id: d.id.to_owned(),
                name: d.name.to_owned(),
                mana: d.mana,
                unlock_level: d.unlock_level,
                target_type: d.target_type.to_owned(),
                description: d.description.to_owned(),
                unlocked,
                can_cast,
                recommended: recommend_reason.is_some(),
                recommend_reason,
                suggested_target_id: needs_task.then(|| best_task.map(|t| t.id.clone())).flatten(),
                suggested_target_text: needs_task.then(|| best_task.map(|t| t.text.clone())).flatten(),
            }
        })
        .collect()
}

#[derive(Deserialize)]
struct LlmMatchEnvelope {
    matches: Vec<LlmMatchItem>,
}

#[derive(Deserialize)]
struct LlmMatchItem {
    #[serde(rename = "taskId")]
    task_id: String,
    #[serde(rename = "checklistItemId")]
    checklist_item_id: Option<String>,
    reason: String,
    confidence: Option<f64>,
}

/// Matches today's FocusLedger focus sessions against uncompleted cloud Habitica Dailies,
/// To-Dos, and Checklist items. Uses the user's configured LLM when available and falls back
/// to fast deterministic keyword / project-binding matching when offline.
pub fn ai_match_today_tasks(state: &Desktop) -> Result<Vec<TaskMatchSuggestion>, String> {
    let (profile, prefs, blocks, project_names, contracts) = {
        let ledger = state.ledger()?;
        let profile = ledger.rpg_profile()?;
        let today = standalone::current_logical_date(profile.day_start_hour);
        let (start_ms, end_ms) = standalone::logical_day_bounds(today, profile.day_start_hour);
        (
            profile,
            ledger.preferences()?,
            ledger.blocks_in_range(start_ms, end_ms)?,
            ledger.project_name_map()?,
            ledger.project_contracts()?,
        )
    };

    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let tasks = state
        .cloud_tasks
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
    if tasks.is_empty() {
        return Err("尚未拉取到 Habitica 云端任务，请先点击「同步」。".into());
    }

    // Candidate tasks: due uncompleted dailies + uncompleted todos.
    let candidates: Vec<&CloudTask> = tasks
        .iter()
        .filter(|t| {
            (t.task_type == "daily" && t.is_due && !t.completed)
                || (t.task_type == "todo" && !t.completed)
        })
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let mut session_lines = Vec::new();
    let mut active_project_ids = HashSet::new();
    let mut session_tokens: Vec<String> = Vec::new();
    for b in &blocks {
        let mins = ((b.end_ms - b.start_ms).max(60_000) + 30_000) / 60_000;
        let pname = b
            .project_id
            .and_then(|id| project_names.get(&id).cloned())
            .unwrap_or_else(|| "未分类".into());
        if let Some(id) = b.project_id {
            active_project_ids.insert(id);
        }
        let title = b.source_name.as_deref().unwrap_or("未命名");
        let note = b.note.trim();
        session_lines.push(format!(
            "- 项目「{pname}」| 计时器「{title}」| 时长 {mins} 分钟{}",
            if note.is_empty() {
                String::new()
            } else {
                format!(" | 备注：{note}")
            }
        ));
        for piece in [pname.as_str(), title, note] {
            for tok in piece
                .split(|c: char| !c.is_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&c))
                .filter(|s| s.chars().count() >= 2)
            {
                session_tokens.push(tok.to_lowercase());
            }
        }
    }

    // 1. Try LLM matching first if enabled.
    if prefs.llm_enabled && !prefs.llm_base_url.trim().is_empty() {
        let mut task_lines = Vec::new();
        for t in candidates.iter().take(45) {
            let kind = if t.task_type == "daily" { "日常" } else { "待办" };
            let note_snip: String = t.notes.chars().take(60).collect();
            task_lines.push(format!(
                "- taskId={} [{}] 「{}」{}",
                t.id,
                kind,
                t.text.trim(),
                if note_snip.is_empty() {
                    String::new()
                } else {
                    format!("（备注：{}）", note_snip.replace('\n', " "))
                }
            ));
            for ci in t.checklist.iter().filter(|c| !c.completed) {
                task_lines.push(format!(
                    "  * checklistItemId={} 子项：「{}」",
                    ci.id,
                    ci.text.trim()
                ));
            }
        }

        let sys = "你是专注记录与 Habitica 任务对账助手。对照用户今日已完成的专注时段，从候选未完成 Habitica 日常/待办/子清单中，找出**确实已由今日专注推进或完成**的任务。\
宁缺毋滥，不要胡乱猜测无关任务。只输出 JSON：\
{\"matches\":[{\"taskId\":\"...\",\"checklistItemId\":null,\"confidence\":0.85,\"reason\":\"简明中文依据\"}]}。\
若无匹配项则输出 {\"matches\":[]}。";
        let user_prompt = format!(
            "今日（逻辑日 {}）专注记录：\n{}\n\n候选未完成 Habitica 任务：\n{}",
            standalone::logical_date_string(standalone::current_logical_date(profile.day_start_hour)),
            session_lines.join("\n"),
            task_lines.join("\n"),
        );

        if let Ok(json) = llm::complete_json(
            &prefs.llm_base_url,
            &prefs.llm_api_key,
            &prefs.llm_model,
            sys,
            &user_prompt,
        ) {
            if let Ok(parsed) = serde_json::from_str::<LlmMatchEnvelope>(&json) {
                let by_id: HashMap<&str, &CloudTask> =
                    candidates.iter().map(|t| (t.id.as_str(), *t)).collect();
                let mut results = Vec::new();
                for m in parsed.matches {
                    let Some(task) = by_id.get(m.task_id.as_str()) else {
                        continue;
                    };
                    let (ci_id, ci_text) = match m.checklist_item_id.as_deref() {
                        Some(cid) if !cid.is_empty() => match task.checklist.iter().find(|c| c.id == cid && !c.completed) {
                            Some(ci) => (Some(ci.id.clone()), Some(ci.text.clone())),
                            None => (None, None),
                        },
                        _ => (None, None),
                    };
                    results.push(TaskMatchSuggestion {
                        task_id: task.id.clone(),
                        task_type: task.task_type.clone(),
                        task_text: task.text.clone(),
                        checklist_item_id: ci_id,
                        checklist_text: ci_text,
                        reason: m.reason,
                        confidence: m.confidence.unwrap_or(0.8).clamp(0.1, 1.0),
                    });
                }
                return Ok(results);
            }
        }
    }

    // 2. Deterministic offline fallback (bound project tasks + token overlap).
    let bound_ids: HashSet<String> = contracts
        .iter()
        .filter(|c| active_project_ids.contains(&c.project_id))
        .filter_map(|c| c.bound_task_id.clone())
        .collect();

    let mut fallback = Vec::new();
    for t in candidates {
        if bound_ids.contains(&t.id) {
            fallback.push(TaskMatchSuggestion {
                task_id: t.id.clone(),
                task_type: t.task_type.clone(),
                task_text: t.text.clone(),
                checklist_item_id: None,
                checklist_text: None,
                reason: "该任务已绑定今日有专注记录的项目".into(),
                confidence: 0.92,
            });
            continue;
        }
        let hay = format!("{} {}", t.text, t.notes).to_lowercase();
        if let Some(hit) = session_tokens.iter().find(|tok| hay.contains(tok.as_str())) {
            fallback.push(TaskMatchSuggestion {
                task_id: t.id.clone(),
                task_type: t.task_type.clone(),
                task_text: t.text.clone(),
                checklist_item_id: None,
                checklist_text: None,
                reason: format!("今日专注关键词「{hit}」命中该任务"),
                confidence: 0.72,
            });
        }
    }
    fallback.truncate(8);
    Ok(fallback)
}
