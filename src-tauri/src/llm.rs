//! Optional LLM classifier.
//!
//! The local BGE model handles named timers offline. This engine covers two gaps it
//! cannot: names it is unsure about, and unnamed sessions that a written rule (for
//! example "morning sessions belong to maths") can still place correctly. It speaks the
//! OpenAI-compatible `/chat/completions` shape, so DeepSeek, OpenAI and a local Ollama
//! all work through the same configuration.

use std::time::Duration;

use serde::Deserialize;

/// A project as the model sees it.
pub struct RuleProject {
    pub id: i64,
    pub name: String,
    pub prompt: String,
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    content: String,
}

#[derive(Deserialize)]
struct Answer {
    project_id: Option<i64>,
}

const SYSTEM: &str = "你是一个专注记录归类器。根据给定的计时器名称、开始时间与用户为每个项目写下的归类规则，\
判断该专注时段属于哪个项目。只输出 JSON，形如 {\"project_id\": 3}；若规则都无法判断则输出 {\"project_id\": null}。\
不要解释，不要输出其他文字。";

/// Asks the configured endpoint which project a session belongs to.
///
/// Returns `Ok(None)` when the model declines to classify, so the caller falls back to
/// the default project instead of inventing an answer.
pub fn classify(
    base_url: &str,
    api_key: &str,
    model: &str,
    timer_name: Option<&str>,
    start_local: &str,
    projects: &[RuleProject],
) -> Result<Option<i64>, String> {
    if projects.is_empty() {
        return Ok(None);
    }
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() || model.trim().is_empty() {
        return Err("请先在设置里填写 LLM 接口地址与模型名。".into());
    }
    // A cloud endpoint without a key can only answer 401, so say so once instead of
    // failing on every session. Local servers (Ollama, LM Studio) need no key.
    let local = base.contains("127.0.0.1") || base.contains("localhost") || base.contains("[::1]");
    if api_key.trim().is_empty() && !local {
        return Err("LLM 已开启但还没有填 API Key，暂用本地 BGE 与时段规则。".into());
    }
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_owned()
    } else {
        format!("{base}/chat/completions")
    };

    let mut rules = String::new();
    for project in projects {
        rules.push_str(&format!(
            "- project_id={} 「{}」规则：{}\n",
            project.id,
            project.name,
            if project.prompt.trim().is_empty() { "（未填写，跳过该项目）" } else { project.prompt.trim() },
        ));
    }
    let user = format!(
        "计时器名称：{}\n开始时间：{}\n\n项目规则：\n{}",
        timer_name.unwrap_or("（未命名）"),
        start_local,
        rules,
    );

    let body = serde_json::json!({
        "model": model.trim(),
        "temperature": 0,
        "stream": false,
        "messages": [
            { "role": "system", "content": SYSTEM },
            { "role": "user", "content": user },
        ],
    });

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .new_agent();
    let mut request = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    // A local Ollama needs no key; an empty header would be rejected, hence the check.
    if !api_key.trim().is_empty() {
        request = request.header("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    let response = request
        .send_json(&body)
        .map_err(|error| format!("LLM 请求失败：{error}"))?;
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|error| format!("LLM 响应读取失败：{error}"))?;
    let completion: Completion =
        serde_json::from_str(&text).map_err(|_| format!("LLM 返回了无法解析的内容：{}", preview(&text)))?;
    let content = completion
        .choices
        .first()
        .map(|choice| choice.message.content.trim().to_owned())
        .ok_or("LLM 没有返回任何候选结果。")?;
    let json = extract_json(&content).ok_or_else(|| format!("LLM 输出不是 JSON：{}", preview(&content)))?;
    let answer: Answer = serde_json::from_str(json)
        .map_err(|_| format!("LLM 的 JSON 缺少 project_id：{}", preview(json)))?;
    // Only accept an id that was actually offered.
    Ok(answer.project_id.filter(|id| projects.iter().any(|project| project.id == *id)))
}

/// Generic OpenAI-compatible JSON completion helper shared by the classifier and RPG AI copilot.
pub fn complete_json(
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() || model.trim().is_empty() {
        return Err("请先在设置里填写 LLM 接口地址与模型名。".into());
    }
    let local = base.contains("127.0.0.1") || base.contains("localhost") || base.contains("[::1]");
    if api_key.trim().is_empty() && !local {
        return Err("LLM 已开启但还没有填 API Key。".into());
    }
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_owned()
    } else {
        format!("{base}/chat/completions")
    };
    let body = serde_json::json!({
        "model": model.trim(),
        "temperature": 0.2,
        "stream": false,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt },
        ],
    });
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent();
    let mut request = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    if !api_key.trim().is_empty() {
        request = request.header("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    let response = request
        .send_json(&body)
        .map_err(|error| format!("LLM 请求失败：{error}"))?;
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|error| format!("LLM 响应读取失败：{error}"))?;
    let completion: Completion =
        serde_json::from_str(&text).map_err(|_| format!("LLM 返回了无法解析的内容：{}", preview(&text)))?;
    let content = completion
        .choices
        .first()
        .map(|choice| choice.message.content.trim().to_owned())
        .ok_or("LLM 没有返回任何候选结果。")?;
    let json = extract_json(&content).ok_or_else(|| format!("LLM 输出不是 JSON：{}", preview(&content)))?;
    Ok(json.to_owned())
}

/// Pulls the first JSON object out of a reply, tolerating fences or stray prose.
fn extract_json(content: &str) -> Option<&str> {
    let start = content.find('{')?;
    let end = content.rfind('}')?;
    (end > start).then(|| &content[start..=end])
}

fn preview(text: &str) -> String {
    text.chars().take(160).collect()
}

/// What a provider reports about itself: the models the key can use, and a balance
/// string when the provider exposes one.
#[derive(Debug)]
pub struct EndpointInfo {
    pub models: Vec<String>,
    /// Human-readable balance ("余额：¥12.34"); `None` when the provider has no such API.
    pub balance: Option<String>,
}

/// Queries an OpenAI-compatible endpoint for its model list and, when available, the
/// account balance. DeepSeek exposes `/user/balance`; OpenAI and Ollama do not, which
/// degrades to `balance: None` rather than an error.
pub fn probe_endpoint(base_url: &str, api_key: &str) -> Result<EndpointInfo, String> {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("请先在设置里填写 LLM 接口地址。".into());
    }
    let local = base.contains("127.0.0.1") || base.contains("localhost") || base.contains("[::1]");
    if api_key.trim().is_empty() && !local {
        return Err("请先填写 API Key（本地 Ollama 可留空）。".into());
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .new_agent();

    let models_text = get(&agent, &format!("{base}/models"), api_key)?;
    let models = parse_models_json(&models_text)
        .map_err(|_| format!("接口返回了无法解析的模型列表：{}", preview(&models_text)))?;
    if models.is_empty() {
        return Err("接口在线，但没有返回任何模型。".into());
    }
    Ok(EndpointInfo { models, balance: fetch_balance(&agent, base, api_key) })
}

/// GETs a URL with an optional bearer key, mapping HTTP failures to plain messages.
fn get(agent: &ureq::Agent, url: &str, api_key: &str) -> Result<String, String> {
    let mut request = agent.get(url);
    if !api_key.trim().is_empty() {
        request = request.header("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    let response = request.call().map_err(|error| match error {
        ureq::Error::StatusCode(status) => match status {
            401 | 403 => format!("接口拒绝访问（{status}），请检查 API Key。"),
            404 => format!("接口没有 {url} 这个路径，请确认接口地址。"),
            _ => format!("接口返回了 {status}。"),
        },
        _ => format!("连接接口失败：{error}"),
    })?;
    response
        .into_body()
        .read_to_string()
        .map_err(|error| format!("接口响应读取失败：{error}"))
}

/// Parses an OpenAI `/models` reply, falling back to Ollama's native tag shape.
fn parse_models_json(text: &str) -> Result<Vec<String>, ()> {
    #[derive(Deserialize)]
    struct OpenAi {
        data: Vec<OpenAiModel>,
    }
    #[derive(Deserialize)]
    struct OpenAiModel {
        id: String,
    }
    #[derive(Deserialize)]
    struct Ollama {
        models: Vec<OllamaModel>,
    }
    #[derive(Deserialize)]
    struct OllamaModel {
        name: String,
    }
    if let Ok(list) = serde_json::from_str::<OpenAi>(text) {
        let mut ids: Vec<String> = list.data.into_iter().map(|model| model.id).collect();
        ids.sort();
        ids.dedup();
        return Ok(ids);
    }
    if let Ok(list) = serde_json::from_str::<Ollama>(text) {
        let mut ids: Vec<String> = list.models.into_iter().map(|model| model.name).collect();
        ids.sort();
        ids.dedup();
        return Ok(ids);
    }
    Err(())
}

/// Reads DeepSeek's `/user/balance`. Providers without such an endpoint (OpenAI, Ollama)
/// yield `None`, which the UI reports as “not offered” instead of an error.
fn fetch_balance(agent: &ureq::Agent, base: &str, api_key: &str) -> Option<String> {
    let mut candidates = vec![format!("{base}/user/balance")];
    // DeepSeek hosts the balance route on the bare host, while the chat base usually
    // carries a `/v1` suffix; try without it too.
    if let Some(root) = base.strip_suffix("/v1") {
        candidates.insert(0, format!("{root}/user/balance"));
    }
    for url in candidates {
        let mut request = agent.get(&url);
        if !api_key.trim().is_empty() {
            request = request.header("Authorization", &format!("Bearer {}", api_key.trim()));
        }
        let Ok(response) = request.call() else { continue };
        if response.status().as_u16() != 200 {
            continue;
        }
        let Ok(text) = response.into_body().read_to_string() else { continue };
        if let Some(balance) = parse_balance_json(&text) {
            return Some(balance);
        }
    }
    None
}

/// Formats the total balance from DeepSeek's reply; `None` when the shape is unfamiliar.
fn parse_balance_json(text: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        balance_infos: Vec<BalanceInfo>,
    }
    #[derive(Deserialize)]
    struct BalanceInfo {
        currency: String,
        total_balance: String,
    }
    let reply: Reply = serde_json::from_str(text).ok()?;
    let info = reply.balance_infos.first()?;
    let amount: f64 = info.total_balance.parse().ok()?;
    let symbol = match info.currency.as_str() {
        "CNY" => "¥",
        "USD" => "$",
        _ => "",
    };
    let shown = if symbol.is_empty() {
        format!("{} {}", info.total_balance, info.currency)
    } else {
        format!("{symbol}{amount:.2}")
    };
    Some(format!("余额：{shown}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_extracted_from_wrapped_replies() {
        assert_eq!(extract_json("```json\n{\"project_id\": 2}\n```"), Some("{\"project_id\": 2}"));
        assert_eq!(extract_json("答案：{\"project_id\": null} 完毕"), Some("{\"project_id\": null}"));
        assert_eq!(extract_json("no json here"), None);
    }

    #[test]
    fn an_unconfigured_endpoint_reports_a_usable_error() {
        let error = classify("", "", "", None, "", &[RuleProject { id: 1, name: "x".into(), prompt: "y".into() }])
            .unwrap_err();
        assert!(error.contains("设置"), "{error}");
    }

    #[test]
    fn models_parse_from_both_openai_and_ollama_shapes() {
        let openai = r#"{"object":"list","data":[{"id":"deepseek-reasoner"},{"id":"deepseek-chat"},{"id":"deepseek-chat"}]}"#;
        let mut ids = parse_models_json(openai).unwrap();
        assert_eq!(ids, vec!["deepseek-chat", "deepseek-reasoner"], "sorted and deduped");
        let ollama = r#"{"models":[{"name":"qwen2.5:7b"},{"name":"llama3.1:8b"}]}"#;
        ids = parse_models_json(ollama).unwrap();
        assert_eq!(ids, vec!["llama3.1:8b", "qwen2.5:7b"]);
        assert!(parse_models_json("not json").is_err());
    }

    #[test]
    fn balance_parses_and_formats_the_currency() {
        let reply = r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"110.00"}]}"#;
        assert_eq!(parse_balance_json(reply).as_deref(), Some("余额：¥110.00"));
        let usd = r#"{"balance_infos":[{"currency":"USD","total_balance":"5.5"}]}"#;
        assert_eq!(parse_balance_json(usd).as_deref(), Some("余额：$5.50"));
        // A provider without the endpoint returns JSON we do not recognise.
        assert_eq!(parse_balance_json(r#"{"error":"not found"}"#), None);
        assert_eq!(parse_balance_json("garbage"), None);
    }

    #[test]
    fn probe_requires_base_and_key() {
        let error = probe_endpoint("", "").unwrap_err();
        assert!(error.contains("接口地址"), "{error}");
        let error = probe_endpoint("https://api.deepseek.com", "").unwrap_err();
        assert!(error.contains("API Key"), "{error}");
    }
}
