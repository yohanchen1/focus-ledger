//! =============================================================================
//! Focus Ledger — Habitica API 通信与凭据安全模块（透明公示文件）
//! Focus Ledger — Habitica API Bridge & Credential Security Module (Auditable)
//! =============================================================================
//!
//! 本文件是 Focus Ledger 与 Habitica 通信的【唯一实际编译源码】（通过 Rust `#[path]`
//! 直接参与客户端构建，与发布安装包内的二进制代码严格一致）。
//!
//! ## 安全与隐私承诺（可逐行审计）
//! 1. **仅直连 Habitica 官方 HTTPS 接口**，不经过任何第三方中转服务器：
//!    - `POST https://habitica.com/api/v3/user/auth/local/login`（账号密码换取 API Token）
//!    - `GET  https://habitica.com/api/v3/user`（校验凭证、读取角色状态与 `dayStart`）
//!    - `GET  https://habitica.com/api/v3/groups/party`（读取小队名称与当前 Boss 血量）
//!    - `GET  https://habitica.com/api/v3/groups/party/members?includeAllPublicFields=true`（读取小队成员伤害榜）
//!    - `GET  https://habitica.com/api/v3/tasks/{alias}`（查询 `[FL]` 托管任务是否已存在/已勾选）
//!    - `POST https://habitica.com/api/v3/tasks/user`（首次不存在时创建 `[FL]` Daily 或 Habit）
//!    - `POST https://habitica.com/api/v3/tasks/{alias}/score/up`（时长达标/每满 25 分钟打卡）
//! 2. **密码绝不落盘、绝不写日志**：仅在内存完成本次 HTTPS 登录请求后即销毁。
//! 3. **API Token 仅存操作系统凭据库**：通过 `keyring` 锁入 Windows Credential Manager
//!    （服务名 `com.yohanchen.focusledger.habitica`），绝不写入明文配置文件或 SQLite。
//! 4. **严格遵守 Habitica API v3 规范**：所有请求携带 `x-client` 请求头；上层状态机通过
//!    SQLite 幂等锁（`rpg_sync_ledger`）防重，并串行间隔 ≥450ms 发送防触发 30 次/分钟限流。
//! 5. **零 GPL 源码引入**：仅通过公开 REST JSON 接口通信，未复制 Habitica 仓库代码。
//! =============================================================================

pub mod auth {
    use keyring::Entry;
    use serde::{Deserialize, Serialize};
    use std::time::Duration;

    /// Habitica API v3 requires `x-client: <UUID>-<AppName>` on every third-party call.
    pub const X_CLIENT_ID: &str = "4b5e68f6-2050-48cd-874f-2eb7b905d688-FocusLedger";
    const KEYRING_SERVICE: &str = "com.yohanchen.focusledger.habitica";

    #[derive(Deserialize)]
    struct AuthEnvelope {
        data: AuthData,
    }

    #[derive(Deserialize)]
    struct AuthData {
        id: String,
        #[serde(rename = "apiToken")]
        api_token: String,
        username: Option<String>,
    }

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct HabiticaAccount {
        pub user_id: String,
        pub username: String,
        pub day_start: u32,
    }

    pub fn http_agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .new_agent()
    }

    /// Logs in with Habitica username/email + password; password is never persisted.
    pub fn login_with_password(username: &str, password: &str) -> Result<HabiticaAccount, String> {
        let user = username.trim();
        if user.is_empty() || password.is_empty() {
            return Err("请填写 Habitica 账号/邮箱与密码。".into());
        }
        let agent = http_agent();
        let response = agent
            .post("https://habitica.com/api/v3/user/auth/local/login")
            .header("x-client", X_CLIENT_ID)
            .header("Content-Type", "application/json")
            .send_json(&serde_json::json!({
                "username": user,
                "password": password,
            }))
            .map_err(|error| match error {
                ureq::Error::StatusCode(401 | 403) => {
                    "账号或密码错误（若使用 Google/Apple 注册，请使用官网窗自动绑定或 API Token 绑定）。".into()
                }
                other => format!("连接 Habitica 失败：{other}"),
            })?;
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("读取登录响应失败：{error}"))?;
        let parsed: AuthEnvelope =
            serde_json::from_str(&text).map_err(|error| format!("解析 Habitica 登录响应失败：{error}"))?;
        save_credentials(&parsed.data.id, &parsed.data.api_token)?;
        let fallback_name = parsed.data.username.unwrap_or_else(|| user.to_owned());
        let day_start = super::cloud::fetch_user_stats(&parsed.data.id, &parsed.data.api_token)
            .map(|stats| stats.day_start)
            .unwrap_or(4);
        Ok(HabiticaAccount {
            user_id: parsed.data.id,
            username: fallback_name,
            day_start,
        })
    }

    /// Verifies a User ID + API Token against `/api/v3/user`, then locks the token in Windows Credential Manager.
    pub fn bind_with_token(user_id: &str, api_token: &str) -> Result<HabiticaAccount, String> {
        let uid = user_id.trim();
        let token = api_token.trim();
        if uid.is_empty() || token.is_empty() {
            return Err("请填写 Habitica User ID 和 API Token。".into());
        }
        let stats = super::cloud::fetch_user_stats(uid, token)?;
        save_credentials(uid, token)?;
        Ok(HabiticaAccount {
            user_id: uid.to_owned(),
            username: stats.username,
            day_start: stats.day_start,
        })
    }

    pub fn save_credentials(user_id: &str, api_token: &str) -> Result<(), String> {
        let entry = Entry::new(KEYRING_SERVICE, user_id).map_err(|error| error.to_string())?;
        entry
            .set_password(api_token)
            .map_err(|error| format!("写入系统凭据管理器失败：{error}"))
    }

    pub fn load_api_token(user_id: &str) -> Result<String, String> {
        let entry = Entry::new(KEYRING_SERVICE, user_id).map_err(|error| error.to_string())?;
        entry
            .get_password()
            .map_err(|error| format!("未找到 Habitica 系统凭据，请重新绑定：{error}"))
    }

    pub fn delete_credentials(user_id: &str) {
        if let Ok(entry) = Entry::new(KEYRING_SERVICE, user_id) {
            let _ = entry.delete_credential();
        }
    }
}

pub mod cloud {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    use super::auth::{http_agent, X_CLIENT_ID};

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct ScoreReward {
        pub hp: f64,
        pub exp: f64,
        pub gp: f64,
        pub lvl: i64,
        pub quest_dmg: f64,
        pub drop_dialog: Option<String>,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct NamedCount {
        pub key: String,
        pub count: i64,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct AvatarLook {
        pub size: String,
        pub skin: String,
        pub shirt: String,
        pub chair: Option<String>,
        pub background: Option<String>,
        pub sleep: bool,
        pub use_costume: bool,
        pub hair_color: String,
        pub hair_base: i64,
        pub hair_bangs: i64,
        pub hair_mustache: i64,
        pub hair_beard: i64,
        pub hair_flower: i64,
        pub armor: Option<String>,
        pub head: Option<String>,
        pub head_accessory: Option<String>,
        pub eyewear: Option<String>,
        pub body: Option<String>,
        pub back: Option<String>,
        pub weapon: Option<String>,
        pub shield: Option<String>,
        pub current_pet: Option<String>,
        pub current_mount: Option<String>,
        pub visual_buff: Option<String>,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct CloudUserStats {
        pub username: String,
        pub class_name: String,
        pub hp: f64,
        pub max_hp: f64,
        pub mp: f64,
        pub max_mp: f64,
        pub exp: f64,
        pub to_next_level: f64,
        pub gp: f64,
        pub gems: i64,
        pub lvl: i64,
        pub day_start: u32,
        pub current_pet: Option<String>,
        pub current_mount: Option<String>,
        pub pet_count: usize,
        pub mount_count: usize,
        pub egg_count: i64,
        pub potion_count: i64,
        pub food_count: i64,
        pub owned_pets: Vec<String>,
        pub eggs: Vec<NamedCount>,
        pub avatar: AvatarLook,
        pub points: i64,
        pub stat_str: i64,
        pub stat_int: i64,
        pub stat_con: i64,
        pub stat_per: i64,
        pub buff_str: i64,
        pub buff_int: i64,
        pub buff_con: i64,
        pub buff_per: i64,
        pub auto_allocate: bool,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct CloudChecklistItem {
        pub id: String,
        pub text: String,
        pub completed: bool,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct CloudTask {
        pub id: String,
        pub alias: Option<String>,
        pub task_type: String, // "habit" | "daily" | "todo" | "reward"
        pub text: String,
        pub notes: String,
        pub priority: f64,
        pub attribute: String,
        pub value: f64,
        pub completed: bool,
        pub is_due: bool,
        pub streak: i64,
        pub up: bool,
        pub down: bool,
        pub counter_up: i64,
        pub counter_down: i64,
        pub date: Option<String>,
        pub cost: f64,
        pub checklist: Vec<CloudChecklistItem>,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct CastSpellResult {
        pub mp: f64,
        pub hp: f64,
        pub exp: f64,
        pub gp: f64,
        pub boss_dmg: f64,
        pub message: String,
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct PartyMemberDamage {
        pub name: String,
        pub class_name: String,
        pub lvl: i64,
        pub hp: f64,
        pub max_hp: f64,
        pub mp: f64,
        pub max_mp: f64,
        pub pending_damage: f64,
        pub current_pet: Option<String>,
        pub current_mount: Option<String>,
        pub avatar: AvatarLook,
    }

    fn clean_gear_slot(val: &Value) -> Option<String> {
        let s = val.as_str()?.trim();
        if s.is_empty() || s == "none" || s.ends_with("_base_0") {
            return None;
        }
        Some(s.to_owned())
    }

    fn extract_avatar_look(data: &Value, class_name: &str) -> AvatarLook {
        let prefs = &data["preferences"];
        let hair = &prefs["hair"];
        let items = &data["items"];
        let use_costume = prefs["costume"].as_bool().unwrap_or(false);
        let gear = if use_costume {
            &items["gear"]["costume"]
        } else {
            &items["gear"]["equipped"]
        };
        let buffs = &data["stats"]["buffs"];
        let visual_buff = if buffs["snowball"].as_bool().unwrap_or(false) {
            Some(format!("avatar_snowball_{class_name}"))
        } else if buffs["spookySparkles"].as_bool().unwrap_or(false) {
            Some("ghost".to_owned())
        } else if buffs["shinySeed"].as_bool().unwrap_or(false) {
            Some(format!("avatar_floral_{class_name}"))
        } else if buffs["seafoam"].as_bool().unwrap_or(false) {
            Some("seafoam_star".to_owned())
        } else {
            None
        };
        let size = match prefs["size"].as_str() {
            Some("broad") => "broad".to_owned(),
            _ => "slim".to_owned(),
        };
        AvatarLook {
            size,
            skin: prefs["skin"].as_str().filter(|s| !s.is_empty()).unwrap_or("f5a76e").to_owned(),
            shirt: prefs["shirt"].as_str().filter(|s| !s.is_empty()).unwrap_or("black").to_owned(),
            chair: prefs["chair"]
                .as_str()
                .filter(|s| !s.is_empty() && *s != "none")
                .map(str::to_owned),
            background: prefs["background"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            sleep: prefs["sleep"].as_bool().unwrap_or(false),
            use_costume,
            hair_color: hair["color"].as_str().filter(|s| !s.is_empty()).unwrap_or("brown").to_owned(),
            hair_base: hair["base"].as_i64().unwrap_or(0),
            hair_bangs: hair["bangs"].as_i64().unwrap_or(0),
            hair_mustache: hair["mustache"].as_i64().unwrap_or(0),
            hair_beard: hair["beard"].as_i64().unwrap_or(0),
            hair_flower: hair["flower"].as_i64().unwrap_or(0),
            armor: clean_gear_slot(&gear["armor"]),
            head: clean_gear_slot(&gear["head"]),
            head_accessory: clean_gear_slot(&gear["headAccessory"]),
            eyewear: clean_gear_slot(&gear["eyewear"]),
            body: clean_gear_slot(&gear["body"]),
            back: clean_gear_slot(&gear["back"]),
            weapon: clean_gear_slot(&gear["weapon"]),
            shield: clean_gear_slot(&gear["shield"]),
            current_pet: items["currentPet"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned),
            current_mount: items["currentMount"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned),
            visual_buff,
        }
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct PartyQuestInfo {
        pub party_name: String,
        pub quest_key: Option<String>,
        pub boss_hp: Option<f64>,
        pub boss_rage: Option<f64>,
        pub active: bool,
        pub member_count: usize,
        pub members: Vec<PartyMemberDamage>,
    }

    fn send_get(agent: &ureq::Agent, url: &str, user_id: &str, api_token: &str) -> Result<Value, String> {
        let resp = agent
            .get(url)
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .call()
            .map_err(|error| match error {
                ureq::Error::StatusCode(401 | 403) => "Habitica 凭证无效或已过期，请重新绑定。".into(),
                ureq::Error::StatusCode(429) => "Habitica API 触发限流，稍后自动重试。".into(),
                ureq::Error::StatusCode(code) => format!("Habitica 接口返回 HTTP {code}"),
                other => format!("连接 Habitica 失败：{other}"),
            })?;
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|error| format!("读取 Habitica 响应失败：{error}"))?;
        serde_json::from_str(&text).map_err(|error| format!("解析 Habitica 响应失败：{error}"))
    }

    pub fn fetch_user_stats(user_id: &str, api_token: &str) -> Result<CloudUserStats, String> {
        let agent = http_agent();
        let v = send_get(&agent, "https://habitica.com/api/v3/user", user_id, api_token)?;
        let data = &v["data"];
        let stats = &data["stats"];
        let username = data["profile"]["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| data["auth"]["local"]["username"].as_str())
            .unwrap_or("Habitica 冒险者")
            .to_owned();
        let day_start = data["preferences"]["dayStart"]
            .as_u64()
            .map(|h| (h as u32).min(12))
            .unwrap_or(4);
        let class_name = stats["class"].as_str().unwrap_or("warrior").to_owned();
        let gems = (data["balance"].as_f64().unwrap_or(0.0) * 4.0).round() as i64;
        let items = &data["items"];
        let current_pet = items["currentPet"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        let current_mount = items["currentMount"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        let mut owned_pets: Vec<String> = items["pets"]
            .as_object()
            .map(|obj| {
                obj.iter()
                    .filter(|(_, val)| val.as_i64().unwrap_or(0) > 0)
                    .map(|(k, _)| k.clone())
                    .collect()
            })
            .unwrap_or_default();
        owned_pets.sort();
        let pet_count = owned_pets.len();
        owned_pets.truncate(24);
        let mount_count = items["mounts"]
            .as_object()
            .map(|obj| obj.values().filter(|val| val.as_bool().unwrap_or(false)).count())
            .unwrap_or(0);
        let mut eggs: Vec<NamedCount> = items["eggs"]
            .as_object()
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, val)| {
                        let c = val.as_i64().unwrap_or(0);
                        (c > 0).then(|| NamedCount { key: k.clone(), count: c })
                    })
                    .collect()
            })
            .unwrap_or_default();
        eggs.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
        let egg_count: i64 = eggs.iter().map(|e| e.count).sum();
        eggs.truncate(8);
        let potion_count: i64 = items["hatchingPotions"]
            .as_object()
            .map(|obj| obj.values().filter_map(Value::as_i64).filter(|v| *v > 0).sum())
            .unwrap_or(0);
        let food_count: i64 = items["food"]
            .as_object()
            .map(|obj| obj.values().filter_map(Value::as_i64).filter(|v| *v > 0).sum())
            .unwrap_or(0);

        let avatar = extract_avatar_look(data, &class_name);
        let buffs = &stats["buffs"];
        Ok(CloudUserStats {
            username,
            class_name,
            hp: stats["hp"].as_f64().unwrap_or(50.0),
            max_hp: stats["maxHealth"].as_f64().unwrap_or(50.0),
            mp: stats["mp"].as_f64().unwrap_or(0.0),
            max_mp: stats["maxMP"].as_f64().unwrap_or(30.0),
            exp: stats["exp"].as_f64().unwrap_or(0.0),
            to_next_level: stats["toNextLevel"].as_f64().unwrap_or(150.0),
            gp: stats["gp"].as_f64().unwrap_or(0.0),
            gems,
            lvl: stats["lvl"].as_i64().unwrap_or(1),
            day_start,
            current_pet,
            current_mount,
            pet_count,
            mount_count,
            egg_count,
            potion_count,
            food_count,
            owned_pets,
            eggs,
            avatar,
            points: stats["points"].as_i64().unwrap_or(0).max(0),
            stat_str: stats["str"].as_i64().unwrap_or(0),
            stat_int: stats["int"].as_i64().unwrap_or(0),
            stat_con: stats["con"].as_i64().unwrap_or(0),
            stat_per: stats["per"].as_i64().unwrap_or(0),
            buff_str: buffs["str"].as_f64().unwrap_or(0.0).round() as i64,
            buff_int: buffs["int"].as_f64().unwrap_or(0.0).round() as i64,
            buff_con: buffs["con"].as_f64().unwrap_or(0.0).round() as i64,
            buff_per: buffs["per"].as_f64().unwrap_or(0.0).round() as i64,
            auto_allocate: data["preferences"]["automaticAllocation"].as_bool().unwrap_or(false),
        })
    }

    pub fn fetch_party_quest(user_id: &str, api_token: &str) -> Option<PartyQuestInfo> {
        let agent = http_agent();
        let v = send_get(&agent, "https://habitica.com/api/v3/groups/party", user_id, api_token).ok()?;
        let data = &v["data"];
        let party_name = data["name"].as_str().unwrap_or("我的小队").to_owned();
        let member_count = data["memberCount"].as_u64().unwrap_or(1) as usize;
        let quest = &data["quest"];
        let active = quest["active"].as_bool().unwrap_or(false);
        let quest_key = quest["key"].as_str().map(str::to_owned);
        let boss_hp = quest["progress"]["hp"].as_f64();
        let boss_rage = quest["progress"]["rage"].as_f64();
        let mut members: Vec<PartyMemberDamage> = Vec::new();
        if let Ok(mv) = send_get(
            &agent,
            "https://habitica.com/api/v3/groups/party/members?includeAllPublicFields=true",
            user_id,
            api_token,
        ) {
            if let Some(arr) = mv["data"].as_array() {
                for member in arr {
                    let name = member["profile"]["name"]
                        .as_str()
                        .or_else(|| member["auth"]["local"]["username"].as_str())
                        .unwrap_or("队友")
                        .to_owned();
                    let mstats = &member["stats"];
                    let mitems = &member["items"];
                    let pending_damage = member["party"]["quest"]["progress"]["up"]
                        .as_f64()
                        .unwrap_or(0.0);
                    let mclass = mstats["class"].as_str().unwrap_or("warrior").to_owned();
                    let mavatar = extract_avatar_look(member, &mclass);
                    members.push(PartyMemberDamage {
                        name,
                        class_name: mclass,
                        lvl: mstats["lvl"].as_i64().unwrap_or(1),
                        hp: mstats["hp"].as_f64().unwrap_or(50.0),
                        max_hp: mstats["maxHealth"].as_f64().unwrap_or(50.0),
                        mp: mstats["mp"].as_f64().unwrap_or(0.0),
                        max_mp: mstats["maxMP"].as_f64().unwrap_or(30.0),
                        pending_damage,
                        current_pet: mitems["currentPet"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
                        current_mount: mitems["currentMount"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
                        avatar: mavatar,
                    });
                }
                members.sort_by(|a, b| b.pending_damage.total_cmp(&a.pending_damage));
                members.truncate(12);
            }
        }
        Some(PartyQuestInfo {
            party_name,
            quest_key,
            boss_hp,
            boss_rage,
            active,
            member_count,
            members,
        })
    }

    fn repeat_object(mask: u32) -> Value {
        let m = if mask == 0 { 127 } else { mask };
        serde_json::json!({
            "m":  (m & (1 << 0)) != 0,
            "t":  (m & (1 << 1)) != 0,
            "w":  (m & (1 << 2)) != 0,
            "th": (m & (1 << 3)) != 0,
            "f":  (m & (1 << 4)) != 0,
            "s":  (m & (1 << 5)) != 0,
            "su": (m & (1 << 6)) != 0,
        })
    }

    fn clean_attr(attr: &str) -> &'static str {
        match attr {
            "str" => "str",
            "con" => "con",
            "per" => "per",
            _ => "int",
        }
    }

    /// Fetches all active user tasks across all 4 official Habitica pillars:
    /// Habits, Dailies, To-Dos, and Rewards.
    pub fn fetch_user_tasks(user_id: &str, api_token: &str) -> Result<Vec<CloudTask>, String> {
        let agent = http_agent();
        let v = send_get(&agent, "https://habitica.com/api/v3/tasks/user", user_id, api_token)?;
        let Some(arr) = v["data"].as_array() else {
            return Ok(Vec::new());
        };
        let mut tasks = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(id) = item["id"].as_str().or_else(|| item["_id"].as_str()) else {
                continue;
            };
            let task_type = item["type"].as_str().unwrap_or("todo").to_owned();
            let checklist = item["checklist"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|ci| {
                            Some(CloudChecklistItem {
                                id: ci["id"].as_str()?.to_owned(),
                                text: ci["text"].as_str().unwrap_or("").to_owned(),
                                completed: ci["completed"].as_bool().unwrap_or(false),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            tasks.push(CloudTask {
                id: id.to_owned(),
                alias: item["alias"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
                task_type,
                text: item["text"].as_str().unwrap_or("").to_owned(),
                notes: item["notes"].as_str().unwrap_or("").to_owned(),
                priority: item["priority"].as_f64().unwrap_or(1.0),
                attribute: item["attribute"].as_str().unwrap_or("str").to_owned(),
                value: item["value"].as_f64().unwrap_or(0.0),
                completed: item["completed"].as_bool().unwrap_or(false),
                is_due: item["isDue"].as_bool().unwrap_or(true),
                streak: item["streak"].as_i64().unwrap_or(0),
                up: item["up"].as_bool().unwrap_or(true),
                down: item["down"].as_bool().unwrap_or(false),
                counter_up: item["counterUp"].as_i64().unwrap_or(0),
                counter_down: item["counterDown"].as_i64().unwrap_or(0),
                date: item["date"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
                cost: item["value"].as_f64().unwrap_or(0.0),
                checklist,
            });
        }
        Ok(tasks)
    }

    /// Checks whether a cloud task (by UUID or alias) exists and is already completed.
    /// Returns `Ok(None)` if the task returns HTTP 404.
    pub fn check_task_completed(user_id: &str, api_token: &str, id_or_alias: &str) -> Result<Option<bool>, String> {
        let agent = http_agent();
        let check_url = format!("https://habitica.com/api/v3/tasks/{id_or_alias}");
        match agent
            .get(&check_url)
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .call()
        {
            Ok(resp) => {
                let text = resp.into_body().read_to_string().map_err(|e| e.to_string())?;
                let body: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                Ok(Some(body["data"]["completed"].as_bool().unwrap_or(false)))
            }
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(ureq::Error::StatusCode(429)) => Err("Habitica API 触发限流，稍后自动重试。".into()),
            Err(other) => Err(format!("查询云端任务失败：{other}")),
        }
    }

    /// Ensures `[FL]` daily / habit / todo task exists by ASCII alias with full official metadata
    /// (`repeat` weekday mask, `attribute`, `priority`).
    /// Returns `Ok(true)` if an existing daily/todo was already checked off on Habitica.
    pub fn ensure_cloud_task(
        user_id: &str,
        api_token: &str,
        alias: &str,
        title: &str,
        task_type: &str,
        priority: f64,
        attribute: &str,
        weekdays_mask: u32,
    ) -> Result<bool, String> {
        if let Some(already_completed) = check_task_completed(user_id, api_token, alias)? {
            return Ok(already_completed);
        }

        let attr = clean_attr(attribute);
        let payload = match task_type {
            "daily" => serde_json::json!({
                "text": title,
                "type": "daily",
                "alias": alias,
                "priority": priority,
                "attribute": attr,
                "frequency": "weekly",
                "everyX": 1,
                "repeat": repeat_object(weekdays_mask),
                "notes": "由 Focus Ledger 自动托管：当日专注时长达标后自动完成"
            }),
            "todo" => serde_json::json!({
                "text": title,
                "type": "todo",
                "alias": alias,
                "priority": priority,
                "attribute": attr,
                "notes": "由 Focus Ledger 自动托管：累计专注时长达标后自动完成"
            }),
            _ => serde_json::json!({
                "text": title,
                "type": "habit",
                "alias": alias,
                "up": true,
                "down": false,
                "priority": priority,
                "attribute": attr,
                "notes": "由 Focus Ledger 自动托管：每次专注块达标自动 +1"
            }),
        };

        let agent = http_agent();
        let create_resp = agent
            .post("https://habitica.com/api/v3/tasks/user")
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_json(&payload)
            .map_err(|error| format!("创建云端任务失败：{error}"))?;
        let _ = create_resp.into_body().read_to_string();
        Ok(false)
    }

    /// Creates a user-authored task directly in Habitica (Habit / Daily / To-Do / Reward).
    pub fn create_cloud_task(
        user_id: &str,
        api_token: &str,
        text: &str,
        task_type: &str,
        notes: &str,
        priority: f64,
        attribute: &str,
        weekdays_mask: u32,
        cost: f64,
    ) -> Result<(), String> {
        let title = text.trim();
        if title.is_empty() {
            return Err("请输入任务名称。".into());
        }
        let attr = clean_attr(attribute);
        let payload = match task_type {
            "daily" => serde_json::json!({
                "text": title,
                "type": "daily",
                "notes": notes,
                "priority": priority,
                "attribute": attr,
                "frequency": "weekly",
                "everyX": 1,
                "repeat": repeat_object(weekdays_mask),
            }),
            "habit" => serde_json::json!({
                "text": title,
                "type": "habit",
                "notes": notes,
                "up": true,
                "down": true,
                "priority": priority,
                "attribute": attr,
            }),
            "reward" => serde_json::json!({
                "text": title,
                "type": "reward",
                "notes": notes,
                "value": cost.max(1.0),
            }),
            _ => serde_json::json!({
                "text": title,
                "type": "todo",
                "notes": notes,
                "priority": priority,
                "attribute": attr,
            }),
        };
        let agent = http_agent();
        let resp = agent
            .post("https://habitica.com/api/v3/tasks/user")
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_json(&payload)
            .map_err(|error| format!("新建 Habitica 任务失败：{error}"))?;
        let _ = resp.into_body().read_to_string();
        Ok(())
    }

    /// Scores any cloud task (`up` or `down`) by UUID or alias.
    pub fn score_task_direction(
        user_id: &str,
        api_token: &str,
        id_or_alias: &str,
        direction: &str,
    ) -> Result<ScoreReward, String> {
        let dir = if direction == "down" { "down" } else { "up" };
        let agent = http_agent();
        let url = format!("https://habitica.com/api/v3/tasks/{id_or_alias}/score/{dir}");
        let resp = agent
            .post(&url)
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_empty()
            .map_err(|error| match error {
                ureq::Error::StatusCode(401 | 403) => "Habitica 凭证无效或金币/状态不足。".into(),
                ureq::Error::StatusCode(429) => "Habitica API 触发限流，稍后自动重试。".into(),
                other => format!("云端打卡失败：{other}"),
            })?;
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|error| error.to_string())?;
        let v: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        let d = &v["data"];
        let quest_dmg = d["_tmp"]["quest"]["progressDelta"].as_f64().unwrap_or(0.0);
        let drop_dialog = d["_tmp"]["drop"]["dialog"].as_str().map(str::to_owned);
        Ok(ScoreReward {
            hp: d["hp"].as_f64().unwrap_or(50.0),
            exp: d["exp"].as_f64().unwrap_or(0.0),
            gp: d["gp"].as_f64().unwrap_or(0.0),
            lvl: d["lvl"].as_i64().unwrap_or(1),
            quest_dmg,
            drop_dialog,
        })
    }

    /// Convenience alias for `score_task_direction(..., "up")`.
    pub fn score_task_up(user_id: &str, api_token: &str, id_or_alias: &str) -> Result<ScoreReward, String> {
        score_task_direction(user_id, api_token, id_or_alias, "up")
    }

    /// Toggles a checklist item inside a Daily or To-Do.
    pub fn score_checklist_item(
        user_id: &str,
        api_token: &str,
        task_id: &str,
        item_id: &str,
    ) -> Result<(), String> {
        let agent = http_agent();
        let url = format!("https://habitica.com/api/v3/tasks/{task_id}/checklist/{item_id}/score");
        let resp = agent
            .post(&url)
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_empty()
            .map_err(|error| format!("勾选子清单失败：{error}"))?;
        let _ = resp.into_body().read_to_string();
        Ok(())
    }

    /// Allocates multiple stat points (`str`, `int`, `con`, `per`) in one API call.
    pub fn allocate_stat_points(
        user_id: &str,
        api_token: &str,
        add_str: i64,
        add_int: i64,
        add_con: i64,
        add_per: i64,
    ) -> Result<(), String> {
        let total = add_str.max(0) + add_int.max(0) + add_con.max(0) + add_per.max(0);
        if total <= 0 {
            return Err("没有需要分配的属性点。".into());
        }
        let agent = http_agent();
        let payload = serde_json::json!({
            "stats": {
                "str": add_str.max(0),
                "int": add_int.max(0),
                "con": add_con.max(0),
                "per": add_per.max(0),
            }
        });
        let resp = agent
            .post("https://habitica.com/api/v3/user/allocate-bulk")
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_json(&payload)
            .map_err(|error| format!("分配属性点失败：{error}"))?;
        let _ = resp.into_body().read_to_string();
        Ok(())
    }

    /// Casts a Habitica class spell (`POST /api/v3/user/class/cast/{spellId}?targetId=...`).
    pub fn cast_class_spell(
        user_id: &str,
        api_token: &str,
        spell_id: &str,
        target_id: Option<&str>,
    ) -> Result<CastSpellResult, String> {
        let spell = spell_id.trim();
        if spell.is_empty() || !spell.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("无效的技能标识。".into());
        }
        let mut url = format!("https://habitica.com/api/v3/user/class/cast/{spell}");
        if let Some(tid) = target_id.map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("?targetId=");
            url.push_str(tid);
        }
        let agent = http_agent();
        let resp = agent
            .post(&url)
            .header("x-client", X_CLIENT_ID)
            .header("x-api-user", user_id)
            .header("x-api-key", api_token)
            .header("Content-Type", "application/json")
            .send_empty()
            .map_err(|error| match error {
                ureq::Error::StatusCode(401) => "法力值不足、尚未解锁该技能或目标无效。".into(),
                ureq::Error::StatusCode(400 | 404) => "请先选择有效的技能施放目标任务。".into(),
                ureq::Error::StatusCode(429) => "Habitica API 触发限流，稍后重试。".into(),
                other => format!("施放技能失败：{other}"),
            })?;
        let text = resp
            .into_body()
            .read_to_string()
            .map_err(|error| error.to_string())?;
        let v: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        let user = &v["data"]["user"]["stats"];
        let boss_dmg = v["data"]["user"]["party"]["quest"]["progress"]["up"]
            .as_f64()
            .unwrap_or(0.0);
        let msg = v["message"].as_str().unwrap_or("技能施放成功").to_owned();
        Ok(CastSpellResult {
            mp: user["mp"].as_f64().unwrap_or(0.0),
            hp: user["hp"].as_f64().unwrap_or(50.0),
            exp: user["exp"].as_f64().unwrap_or(0.0),
            gp: user["gp"].as_f64().unwrap_or(0.0),
            boss_dmg,
            message: msg,
        })
    }
}
