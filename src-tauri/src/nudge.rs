//! AI Study Persona Nudge Engine, `gogh` process detector, and registry-free Windows auto-start.

use std::path::PathBuf;

use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};

use crate::{desktop::Desktop, llm, rpg};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NudgeConfig {
    pub enabled: bool,
    /// "sarcastic" | "drill" | "gentle" | "tactician" | "custom"
    pub persona: String,
    pub custom_prompt: String,
    pub idle_minutes: u32,
    pub gogh_offline_minutes: u32,
    pub quiet_start: u32,
    pub quiet_end: u32,
}

impl Default for NudgeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            persona: "sarcastic".into(),
            custom_prompt: String::new(),
            idle_minutes: 45,
            gogh_offline_minutes: 60,
            quiet_start: 23,
            quiet_end: 8,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetGap {
    pub project_id: i64,
    pub project_name: String,
    pub contract_type: String,
    pub done_minutes: i64,
    pub target_minutes: i64,
    pub remaining_minutes: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NudgePayload {
    pub id: i64,
    pub persona: String,
    pub persona_label: String,
    pub trigger_kind: String, // "idle" | "gogh_offline" | "target_gap" | "manual"
    pub title: String,
    pub message: String,
    pub gogh_running: bool,
    pub idle_minutes: i64,
    pub today_minutes: i64,
    pub target_gaps: Vec<TargetGap>,
    pub used_llm: bool,
}

pub fn persona_label(persona: &str) -> &'static str {
    match persona {
        "sarcastic" => "毒舌督学",
        "drill" => "魔鬼教官",
        "gentle" => "温柔学姐",
        "tactician" => "战术军师",
        "custom" => "自定义人设",
        _ => "AI 督学",
    }
}

// ── Registry-free Windows Startup Shortcut ───────────────────────────────────

#[cfg(windows)]
fn startup_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("Focus Ledger.lnk"),
    )
}

#[cfg(not(windows))]
fn startup_shortcut_path() -> Option<PathBuf> {
    None
}

pub fn is_autostart_enabled() -> bool {
    startup_shortcut_path().is_some_and(|p| p.is_file())
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<bool, String> {
    let lnk = startup_shortcut_path().ok_or("无法定位 Windows 启动目录。")?;
    if !enabled {
        if lnk.exists() {
            std::fs::remove_file(&lnk).map_err(|e| format!("移除开机自启快捷方式失败：{e}"))?;
        }
        return Ok(false);
    }
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    let work_dir = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    let esc = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.Arguments = '--minimized'; \
         $s.WorkingDirectory = '{}'; \
         $s.Description = 'Focus Ledger — gogh focus companion'; \
         $s.Save()",
        esc(&lnk),
        esc(&exe),
        esc(work_dir),
    );
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("创建开机自启快捷方式失败：{e}"))?;
    if !status.success() {
        return Err("创建 Windows 启动快捷方式未成功，请重试。".into());
    }
    Ok(true)
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool) -> Result<bool, String> {
    Err("开机自启仅在 Windows 桌面端支持。".into())
}

// ── gogh Process Presence Detection ──────────────────────────────────────────

#[cfg(windows)]
pub fn is_gogh_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let img = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                if img == "gogh.exe"
                    || img.starts_with("gogh ")
                    || img.starts_with("gogh-")
                    || img.starts_with("gogh_")
                {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn is_gogh_running() -> bool {
    false
}

pub fn in_quiet_hours(hour: u32, quiet_start: u32, quiet_end: u32) -> bool {
    if quiet_start == quiet_end {
        return false;
    }
    if quiet_start < quiet_end {
        hour >= quiet_start && hour < quiet_end
    } else {
        hour >= quiet_start || hour < quiet_end
    }
}

pub fn compute_target_gaps(state: &Desktop, day_start_hour: u32) -> (i64, i64, Vec<TargetGap>) {
    let today = rpg::standalone::current_logical_date(day_start_hour);
    let (day_start_ms, day_end_ms) = rpg::standalone::logical_day_bounds(today, day_start_hour);
    let now_ms = chrono::Utc::now().timestamp_millis();

    let Ok(ledger) = state.ledger() else {
        return (0, 0, Vec::new());
    };
    let today_mins_map = ledger.project_minutes_in_range(day_start_ms, day_end_ms).unwrap_or_default();
    let total_mins_map = ledger.project_minutes_total().unwrap_or_default();
    let contracts = ledger.project_contracts().unwrap_or_default();
    let names = ledger.project_name_map().unwrap_or_default();
    let last_end_ms = ledger.last_focus_end_ms(day_start_ms).unwrap_or(None);

    let today_total: i64 = today_mins_map.values().sum();
    let idle_minutes = match last_end_ms {
        Some(end) if now_ms > end => ((now_ms - end) / 60_000).max(0),
        _ => ((now_ms - day_start_ms) / 60_000).clamp(0, 1440),
    };

    let mut gaps = Vec::new();
    for c in contracts {
        let pname = names
            .get(&c.project_id)
            .cloned()
            .unwrap_or_else(|| format!("项目 #{}", c.project_id));
        if c.contract_type == "daily" && rpg::standalone::weekday_matches_mask(today, c.weekdays_mask) {
            let done = *today_mins_map.get(&c.project_id).unwrap_or(&0);
            if done < c.target_minutes {
                gaps.push(TargetGap {
                    project_id: c.project_id,
                    project_name: pname,
                    contract_type: "daily".into(),
                    done_minutes: done,
                    target_minutes: c.target_minutes,
                    remaining_minutes: c.target_minutes - done,
                });
            }
        } else if c.contract_type == "todo" {
            let done = *total_mins_map.get(&c.project_id).unwrap_or(&0);
            if done < c.target_minutes {
                gaps.push(TargetGap {
                    project_id: c.project_id,
                    project_name: pname,
                    contract_type: "todo".into(),
                    done_minutes: done,
                    target_minutes: c.target_minutes,
                    remaining_minutes: c.target_minutes - done,
                });
            }
        }
    }
    // Sort dailies first, then largest remaining minutes.
    gaps.sort_by(|a, b| {
        let a_daily = a.contract_type == "daily";
        let b_daily = b.contract_type == "daily";
        b_daily
            .cmp(&a_daily)
            .then_with(|| b.remaining_minutes.cmp(&a.remaining_minutes))
    });
    gaps.truncate(4);
    (today_total, idle_minutes, gaps)
}

#[derive(Deserialize)]
struct LlmNudgeReply {
    title: String,
    message: String,
}

fn format_mins_zh(mins: i64) -> String {
    if mins < 60 {
        format!("{mins} 分钟")
    } else {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("{h} 小时")
        } else {
            format!("{h} 小时 {m} 分钟")
        }
    }
}

fn persona_system_prompt(config: &NudgeConfig) -> String {
    let style = match config.persona.as_str() {
        "sarcastic" => "你是傲娇毒舌的二次元督学搭档，喜欢喊用户「杂鱼」「拖延症患者」，用犀利又带点调侃的毒舌吐槽戳穿对方摸鱼、不开 gogh 计时、目标进度落后，但不说脏话、不人身攻击，最终要把对方推去立刻开始专注。",
        "drill" => "你是硬核铁血的魔鬼教官，说话短促有力、雷厉风行，直接报出欠账分钟数和未开机时间，命令对方立刻启动 gogh 执行今日计划。",
        "gentle" => "你是温柔体贴的知心学姐，语气轻柔鼓励，先体谅对方辛苦，再温柔提醒距离目标还有一点进度，邀请对方打开 gogh 先来一个轻松的 25 分钟番茄。",
        "tactician" => "你是冷静理性的 Habitica 战术军师，结合血量、经验、副本 Boss 与今日剩余目标分钟数给出简明精准的行动指令。",
        "custom" if !config.custom_prompt.trim().is_empty() => config.custom_prompt.trim(),
        _ => "你是毒舌督学搭档，用风趣犀利的口吻提醒用户立刻去学习。",
    };
    format!(
        "{style}\n请根据下方真实学习数据生成一条桌面弹窗提醒。严格只输出 JSON：{{\"title\":\"6-14字短标题\",\"message\":\"30-75字正文，必须自然提及至少一个真实数据（如离某个目标项目还差多久、或 gogh 没开/已摸鱼多久）\"}}。不要输出代码块或多余解释。"
    )
}

fn offline_fallback_message(
    persona: &str,
    trigger_kind: &str,
    gogh_running: bool,
    gogh_offline_mins: i64,
    idle_mins: i64,
    today_mins: i64,
    gaps: &[TargetGap],
) -> (String, String) {
    let top_gap = gaps.first();
    let gap_phrase = match top_gap {
        Some(g) => format!("「{}」还差 {}（已学 {}m / 目标 {}m）", g.project_name, format_mins_zh(g.remaining_minutes), g.done_minutes, g.target_minutes),
        None => format!("今天累计只学了 {}", format_mins_zh(today_mins)),
    };

    match persona {
        "drill" => {
            let title = if !gogh_running { "警报：gogh 尚未启动" } else { "摸鱼超时，立即归队" };
            let msg = if !gogh_running {
                format!("gogh 已离线 {}，{}。少找借口，30 秒内打开计时器开始第一轮专注！", format_mins_zh(gogh_offline_mins.max(idle_mins)), gap_phrase)
            } else {
                format!("距上次专注已中断 {}，{}。立刻回到工位推进下一段 25 分钟！", format_mins_zh(idle_mins), gap_phrase)
            };
            (title.into(), msg)
        }
        "gentle" => {
            let title = if !gogh_running { "要打开 gogh 一起学一会儿吗" } else { "休息得差不多啦" };
            let msg = if !gogh_running {
                format!("看你有一阵没开 gogh 了，{}。不用有压力，先打开放首白噪音学 25 分钟好不好？", gap_phrase)
            } else {
                format!("已经休息 {} 啦，{}。咱们慢慢推进，现在开启下一个番茄刚刚好。", format_mins_zh(idle_mins), gap_phrase)
            };
            (title.into(), msg)
        }
        "tactician" => {
            let title = "战局提醒 · 契约待推进";
            let msg = if !gogh_running {
                format!("监测到 gogh 未运行（已空转 {}），{}。立即启动专注即可补齐今日进度并防跨日扣血。", format_mins_zh(gogh_offline_mins.max(idle_mins)), gap_phrase)
            } else {
                format!("距离上次专注已过 {}，{}。建议立即投入 25 分钟触发连击收益。", format_mins_zh(idle_mins), gap_phrase)
            };
            (title.into(), msg)
        }
        _ => {
            // sarcastic & custom fallback
            let title = if trigger_kind == "gogh_offline" || !gogh_running {
                "杂鱼，gogh 都要积灰了！"
            } else {
                "杂鱼快去学习，摸鱼上瘾了？"
            };
            let msg = if !gogh_running {
                format!(
                    "不会吧不会吧，gogh 已经 {} 没开机了，{}，这进度明天等着被 Habitica 扣血吗？快滚去打开 gogh！",
                    format_mins_zh(gogh_offline_mins.max(idle_mins).max(1)),
                    gap_phrase,
                )
            } else {
                format!(
                    "杂鱼已经发呆摸鱼 {} 了哦～{}，再划水今天目标就彻底寄了，麻溜开个番茄！",
                    format_mins_zh(idle_mins.max(1)),
                    gap_phrase,
                )
            };
            (title.into(), msg)
        }
    }
}

/// Generates a rich persona nudge payload (using configured LLM when available, offline persona fallback otherwise).
pub fn build_nudge_payload(
    state: &Desktop,
    trigger_kind: &str,
    gogh_running: bool,
    gogh_offline_mins: i64,
) -> Result<NudgePayload, String> {
    let (config, prefs, profile) = {
        let ledger = state.ledger()?;
        (ledger.nudge_config(), ledger.preferences()?, ledger.rpg_profile()?)
    };
    let (today_minutes, idle_minutes, target_gaps) = compute_target_gaps(state, profile.day_start_hour);

    let (mut title, mut message) = offline_fallback_message(
        &config.persona,
        trigger_kind,
        gogh_running,
        gogh_offline_mins,
        idle_minutes,
        today_minutes,
        &target_gaps,
    );
    let mut used_llm = false;

    if prefs.llm_enabled && !prefs.llm_base_url.trim().is_empty() {
        let gaps_desc = if target_gaps.is_empty() {
            "今日未配置必做日常契约，或必做契约已全部达标".to_owned()
        } else {
            target_gaps
                .iter()
                .map(|g| {
                    format!(
                        "- {}（{}）：已学 {} 分钟 / 目标 {} 分钟，还差 {} 分钟",
                        g.project_name,
                        if g.contract_type == "daily" { "今日日常" } else { "累计待办" },
                        g.done_minutes,
                        g.target_minutes,
                        g.remaining_minutes,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let user_prompt = format!(
            "当前时间：{}\n触发原因：{}\ngogh 专注软件是否运行：{}\ngogh 离线时长：{} 分钟\n距上次专注结束摸鱼时长：{} 分钟\n今日总专注时长：{} 分钟\n角色状态：Lv.{}，HP {:.0}/{:.0}\n未达标的目标项目缺口：\n{}",
            Local::now().format("%H:%M"),
            trigger_kind,
            if gogh_running { "正在运行" } else { "未启动" },
            gogh_offline_mins,
            idle_minutes,
            today_minutes,
            profile.lvl,
            profile.hp,
            profile.max_hp,
            gaps_desc,
        );
        let sys = persona_system_prompt(&config);
        if let Ok(json) = llm::complete_json(
            &prefs.llm_base_url,
            &prefs.llm_api_key,
            &prefs.llm_model,
            &sys,
            &user_prompt,
        ) {
            if let Ok(parsed) = serde_json::from_str::<LlmNudgeReply>(&json) {
                if !parsed.message.trim().is_empty() {
                    if !parsed.title.trim().is_empty() {
                        title = parsed.title.trim().to_owned();
                    }
                    message = parsed.message.trim().to_owned();
                    used_llm = true;
                }
            }
        }
    }

    Ok(NudgePayload {
        id: chrono::Utc::now().timestamp_millis(),
        persona: config.persona.clone(),
        persona_label: persona_label(&config.persona).to_owned(),
        trigger_kind: trigger_kind.to_owned(),
        title,
        message,
        gogh_running,
        idle_minutes,
        today_minutes,
        target_gaps,
        used_llm,
    })
}

/// Evaluates whether an automatic background nudge should fire right now.
pub fn check_should_nudge(
    state: &Desktop,
    gogh_running: bool,
    gogh_offline_mins: i64,
    last_nudge_ms: i64,
    snooze_until_ms: i64,
) -> Option<&'static str> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    if now_ms < snooze_until_ms {
        return None;
    }
    let (config, day_start) = {
        let Ok(ledger) = state.ledger() else { return None };
        let cfg = ledger.nudge_config();
        let ds = ledger.rpg_profile().map(|p| p.day_start_hour).unwrap_or(4);
        (cfg, ds)
    };
    if !config.enabled {
        return None;
    }
    let hour = Local::now().hour();
    if in_quiet_hours(hour, config.quiet_start, config.quiet_end) {
        return None;
    }
    let cooldown_ms = i64::from(config.idle_minutes.max(15)) * 60_000;
    if last_nudge_ms > 0 && (now_ms - last_nudge_ms) < cooldown_ms {
        return None;
    }

    let (_today_mins, idle_mins, gaps) = compute_target_gaps(state, day_start);
    let has_gap_or_zero = !gaps.is_empty() || idle_mins >= i64::from(config.idle_minutes);

    if !gogh_running && gogh_offline_mins >= i64::from(config.gogh_offline_minutes.max(15)) {
        return Some("gogh_offline");
    }
    if idle_mins >= i64::from(config.idle_minutes.max(15)) && has_gap_or_zero {
        return Some(if !gaps.is_empty() { "target_gap" } else { "idle" });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_handles_overnight_and_daytime_ranges() {
        assert!(in_quiet_hours(23, 23, 8));
        assert!(in_quiet_hours(3, 23, 8));
        assert!(!in_quiet_hours(8, 23, 8));
        assert!(!in_quiet_hours(14, 23, 8));
        assert!(in_quiet_hours(13, 12, 15));
        assert!(!in_quiet_hours(15, 12, 15));
        assert!(!in_quiet_hours(10, 0, 0));
    }
}
