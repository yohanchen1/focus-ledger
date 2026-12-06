use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, TimeZone, Timelike};

pub struct LocalBoss {
    pub key: &'static str,
    pub name: &'static str,
    pub max_hp: f64,
}

pub struct LocalCompanion {
    pub key: &'static str,
    pub name: &'static str,
    pub title: &'static str,
    pub unlock_level: i64,
}

pub const LOCAL_COMPANIONS: &[LocalCompanion] = &[
    LocalCompanion { key: "amber-owl", name: "琥珀书枭", title: "夜读守望者", unlock_level: 1 },
    LocalCompanion { key: "pine-fox", name: "松烟赤狐", title: "林间拾薪者", unlock_level: 3 },
    LocalCompanion { key: "ink-crane", name: "墨羽松鹤", title: "静水流深客", unlock_level: 6 },
    LocalCompanion { key: "star-drake", name: "星灯幼龙", title: "破晓巡航者", unlock_level: 10 },
];

pub fn companion_for_level(lvl: i64) -> &'static LocalCompanion {
    LOCAL_COMPANIONS
        .iter()
        .rev()
        .find(|c| lvl >= c.unlock_level)
        .unwrap_or(&LOCAL_COMPANIONS[0])
}

pub const LOCAL_BOSSES: &[LocalBoss] = &[
    LocalBoss { key: "boss_procrastination_dragon", name: "拖延古龙", max_hp: 300.0 },
    LocalBoss { key: "boss_distraction_hydra", name: "分心九头蛇", max_hp: 450.0 },
    LocalBoss { key: "boss_fatigue_golem", name: "倦怠石像鬼", max_hp: 600.0 },
    LocalBoss { key: "boss_burnout_leviathan", name: "焦虑深海巨兽", max_hp: 800.0 },
];

pub fn boss_by_key(key: &str) -> &'static LocalBoss {
    LOCAL_BOSSES
        .iter()
        .find(|boss| boss.key == key)
        .unwrap_or(&LOCAL_BOSSES[0])
}

pub fn next_boss(current_key: &str) -> &'static LocalBoss {
    let index = LOCAL_BOSSES
        .iter()
        .position(|boss| boss.key == current_key)
        .map(|idx| (idx + 1) % LOCAL_BOSSES.len())
        .unwrap_or(0);
    &LOCAL_BOSSES[index]
}

/// Smooth quadratic XP curve for L1 standalone progression.
pub fn exp_to_next_level(lvl: i64) -> f64 {
    let l = lvl.max(1) as f64;
    (0.25 * l * l + 10.0 * l + 139.75).round()
}

pub struct LocalSettleResult {
    pub gained_exp: f64,
    pub gained_gp: f64,
    pub boss_dmg: f64,
    pub leveled_up: bool,
    pub defeated_boss: Option<String>,
}

/// Settles a local daily contract completion or 25m focus combo chunk.
pub fn settle_local_reward(
    hp: &mut f64,
    max_hp: f64,
    exp: &mut f64,
    to_next_level: &mut f64,
    gp: &mut f64,
    lvl: &mut i64,
    boss_key: &mut String,
    boss_hp: &mut f64,
    boss_max_hp: &mut f64,
    difficulty: f64,
) -> LocalSettleResult {
    let diff = difficulty.clamp(0.1, 3.0);
    let gained_exp = (15.0 * diff * 10.0).round() / 10.0;
    let gained_gp = (2.5 * diff * 10.0).round() / 10.0;
    let boss_dmg = (12.0 * diff * 10.0).round() / 10.0;

    *exp += gained_exp;
    *gp += gained_gp;
    *boss_hp = (*boss_hp - boss_dmg).max(0.0);

    let mut defeated_boss = None;
    if *boss_hp <= 0.01 {
        let current = boss_by_key(boss_key);
        defeated_boss = Some(current.name.to_owned());
        let next = next_boss(boss_key);
        *boss_key = next.key.to_owned();
        *boss_hp = next.max_hp;
        *boss_max_hp = next.max_hp;
        // Bonus bounty for slaying a Boss.
        *gp += 25.0;
        *exp += 40.0;
    }

    let mut leveled_up = false;
    loop {
        let need = exp_to_next_level(*lvl);
        *to_next_level = need;
        if *exp >= need {
            *exp -= need;
            *lvl += 1;
            *hp = max_hp;
            leveled_up = true;
        } else {
            break;
        }
    }
    *to_next_level = exp_to_next_level(*lvl);

    LocalSettleResult {
        gained_exp,
        gained_gp,
        boss_dmg,
        leveled_up,
        defeated_boss,
    }
}

/// Applies shortfall-proportional HP penalty when a daily contract was missed yesterday.
pub fn apply_missed_daily_penalty(hp: &mut f64, done_min: i64, target_min: i64, difficulty: f64) -> f64 {
    if target_min <= 0 || done_min >= target_min {
        return 0.0;
    }
    let shortfall_ratio = 1.0 - (done_min.max(0) as f64 / target_min as f64);
    let penalty = ((7.5 * difficulty.clamp(0.1, 3.0) * shortfall_ratio).max(1.0) * 10.0).round() / 10.0;
    let before = *hp;
    *hp = (*hp - penalty).max(1.0);
    ((before - *hp) * 10.0).round() / 10.0
}

/// Logical date (`YYYY-MM-DD`) aligned to `day_start_hour` (e.g. 04:00 for late-night study).
pub fn logical_date_for_ms(ms: i64, day_start_hour: u32) -> NaiveDate {
    let dt = Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now);
    let shifted = dt - ChronoDuration::hours(i64::from(day_start_hour.min(12)));
    shifted.date_naive()
}

pub fn logical_date_string(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// Returns `[start_ms, end_ms)` in epoch milliseconds for a logical date.
pub fn logical_day_bounds(date: NaiveDate, day_start_hour: u32) -> (i64, i64) {
    let hour = day_start_hour.min(12);
    let start_naive = date.and_hms_opt(hour, 0, 0).expect("valid day start");
    let end_naive = (date + ChronoDuration::days(1))
        .and_hms_opt(hour, 0, 0)
        .expect("valid next day start");
    let start_ms = Local
        .from_local_datetime(&start_naive)
        .earliest()
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0);
    let end_ms = Local
        .from_local_datetime(&end_naive)
        .earliest()
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(start_ms + 86_400_000);
    (start_ms, end_ms)
}

/// Monday=bit 0 .. Sunday=bit 6.
pub fn weekday_matches_mask(date: NaiveDate, mask: u32) -> bool {
    let bit = date.weekday().num_days_from_monday();
    (mask & (1 << bit)) != 0
}

pub fn current_logical_date(day_start_hour: u32) -> NaiveDate {
    let now = Local::now();
    let shifted = if now.hour() < day_start_hour.min(12) {
        now.date_naive() - ChronoDuration::days(1)
    } else {
        now.date_naive()
    };
    shifted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_curve_and_level_up_refills_hp() {
        let mut hp = 25.0;
        let mut exp = 140.0;
        let mut to_next = exp_to_next_level(1);
        let mut gp = 0.0;
        let mut lvl = 1;
        let mut boss_key = LOCAL_BOSSES[0].key.to_owned();
        let mut boss_hp = 300.0;
        let mut boss_max_hp = 300.0;

        let res = settle_local_reward(
            &mut hp, 50.0, &mut exp, &mut to_next, &mut gp, &mut lvl,
            &mut boss_key, &mut boss_hp, &mut boss_max_hp, 1.5,
        );
        assert!(res.leveled_up);
        assert_eq!(lvl, 2);
        assert_eq!(hp, 50.0);
        assert!(boss_hp < 300.0);
    }

    #[test]
    fn missed_daily_penalty_scales_with_shortfall_and_never_kills_below_one() {
        let mut hp = 50.0;
        let lost_half = apply_missed_daily_penalty(&mut hp, 75, 150, 2.0);
        assert_eq!(lost_half, 7.5);
        assert_eq!(hp, 42.5);

        let mut low_hp = 3.0;
        apply_missed_daily_penalty(&mut low_hp, 0, 150, 2.0);
        assert_eq!(low_hp, 1.0);
    }

    #[test]
    fn boss_defeat_rotates_to_next_boss() {
        let mut hp = 50.0;
        let mut exp = 0.0;
        let mut to_next = 150.0;
        let mut gp = 0.0;
        let mut lvl = 1;
        let mut boss_key = LOCAL_BOSSES[0].key.to_owned();
        let mut boss_hp = 10.0;
        let mut boss_max_hp = 300.0;

        let res = settle_local_reward(
            &mut hp, 50.0, &mut exp, &mut to_next, &mut gp, &mut lvl,
            &mut boss_key, &mut boss_hp, &mut boss_max_hp, 1.5,
        );
        assert_eq!(res.defeated_boss.as_deref(), Some("拖延古龙"));
        assert_eq!(boss_key, LOCAL_BOSSES[1].key);
        assert_eq!(boss_hp, LOCAL_BOSSES[1].max_hp);
    }

    #[test]
    fn logical_date_respects_day_start_hour_boundary() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        let (start, end) = logical_day_bounds(day, 4);
        // 04:00 belongs to 2026-12-06; one minute earlier (03:59) belongs to 2026-12-05.
        assert_eq!(logical_date_for_ms(start, 4), day);
        assert_eq!(logical_date_for_ms(start - 60_000, 4), day - ChronoDuration::days(1));
        assert_eq!(logical_date_for_ms(end - 60_000, 4), day);
    }
}
