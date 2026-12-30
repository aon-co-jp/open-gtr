//! Paid cloud models (Claude, Gemini, DeepSeek) for the logged in web page. Each is off unless its
//! API key is set on the server. Never used by `gtr api`, so other programs cannot spend money.
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// (model id, label, USD per million input tokens, per million output tokens), list prices of
/// 2026-12. DeepSeek uses the peak price and Gemini 3.8 the 2027 price, so the limit errs high.
pub const MODELS: [(&str, &str, f64, f64); 7] = [
    ("deepseek-flash", "DeepSeek Flash", 0.3, 1.2),
    ("gemini-3.1-flash-lite", "Gemini 3.1 Flash-Lite", 0.25, 1.5),
    ("deepseek-v4-pro", "DeepSeek V4 Pro", 1.32, 3.96),
    ("gemini-3.8-flash", "Gemini 3.8 Flash", 1.5, 7.5),
    ("claude-sonnet-5-6", "Sonnet 5.6", 2.0, 10.0),
    ("claude-opus-5-6", "Opus 5.6", 4.0, 20.0),
    ("claude-fable-5-2", "Fable 5.2", 8.0, 40.0),
];
const MAX_TOKENS: u64 = 8_000;
const REFRESH: Duration = Duration::from_secs(6 * 3600);

/// The families that follow the provider's newest version: (row in MODELS, id before the version,
/// id after it). "deepseek-flash" is a name the provider itself moves, so it is not listed.
const FAMILIES: [(usize, &str, &str); 6] = [
    (1, "gemini-", "-flash-lite"),
    (2, "deepseek-v", "-pro"),
    (3, "gemini-", "-flash"),
    (4, "claude-sonnet-", ""),
    (5, "claude-opus-", ""),
    (6, "claude-fable-", ""),
];

/// (last check, newer model id found for each row of MODELS).
static NEWEST: Mutex<(Option<SystemTime>, [Option<String>; 7])> = Mutex::new((None, [const { None }; 7]));

/// [3, 8] for "gemini-3.8-flash". Previews and dated ids do not match.
fn version(id: &str, before: &str, after: &str) -> Option<Vec<u32>> {
    let middle = id.strip_prefix(before)?.strip_suffix(after)?;
    middle.split(['.', '-']).map(|n| n.parse().ok().filter(|n| *n < 100)).collect()
}

/// The newest id of the family that is above the built in one.
fn newer(ids: &[String], row: usize, before: &str, after: &str) -> Option<String> {
    let built_in = version(MODELS[row].0, before, after)?;
    ids.iter()
        .filter_map(|id| Some((version(id, before, after)?, id)))
        .filter(|(v, _)| *v > built_in)
        .max()
        .map(|(_, id)| id.clone())
}

/// Model ids the provider offers right now.
fn list(provider: Provider) -> Option<Vec<String>> {
    let key = provider.key()?;
    let url = match provider {
        Provider::Anthropic => "https://api.anthropic.com/v1/models?limit=1000",
        Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/models",
        Provider::DeepSeek => "https://api.deepseek.com/models",
    };
    let answer: Value = provider.sign(ureq::get(url).timeout(Duration::from_secs(10)), &key).call().ok()?.into_json().ok()?;
    Some(answer["data"].as_array()?.iter().filter_map(|m| m["id"].as_str()).map(|id| id.trim_start_matches("models/").to_string()).collect())
}

/// Asks the providers again when the last check is old. A failed check keeps what was known.
fn refresh() {
    {
        let Ok(mut newest) = NEWEST.lock() else { return };
        if newest.0.is_some_and(|t| t.elapsed().is_ok_and(|e| e < REFRESH)) {
            return;
        }
        newest.0 = Some(SystemTime::now());
    }
    for provider in [Provider::Anthropic, Provider::Gemini, Provider::DeepSeek] {
        let Some(ids) = list(provider) else { continue };
        let Ok(mut newest) = NEWEST.lock() else { return };
        for (row, before, after) in FAMILIES.iter().filter(|f| Provider::of(MODELS[f.0].0) == provider) {
            newest.1[*row] = newer(&ids, *row, before, after);
        }
    }
}

/// (id, label, input price, output price) in use now. The price of a version newer than this
/// program is not known, so it counts double toward the daily limit.
fn current() -> Vec<(String, String, f64, f64)> {
    let newest = NEWEST.lock().map(|n| n.1.clone()).unwrap_or([const { None }; 7]);
    MODELS
        .iter()
        .zip(newest)
        .map(|(m, id)| match id {
            Some(id) => (id.clone(), format!("{id} (新・料金は推定 / new, price estimated)"), m.2 * 2.0, m.3 * 2.0),
            None => (m.0.to_string(), m.1.to_string(), m.2, m.3),
        })
        .collect()
}

/// (day number, dollars spent), all providers together. Kept in memory, so a restart starts again.
static SPENT: Mutex<(u64, f64)> = Mutex::new((0, 0.0));

#[derive(Clone, Copy, PartialEq, Debug)]
enum Provider {
    Anthropic,
    Gemini,
    DeepSeek,
}

impl Provider {
    fn of(model: &str) -> Provider {
        if model.starts_with("claude-") {
            Provider::Anthropic
        } else if model.starts_with("gemini-") {
            Provider::Gemini
        } else {
            Provider::DeepSeek
        }
    }

    fn key_name(self) -> &'static str {
        match self {
            Provider::Anthropic => "ANTHROPIC_API_KEY",
            Provider::Gemini => "GEMINI_API_KEY",
            Provider::DeepSeek => "DEEPSEEK_API_KEY",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://api.anthropic.com/v1/messages",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            Provider::DeepSeek => "https://api.deepseek.com/chat/completions",
        }
    }

    fn key(self) -> Option<String> {
        std::env::var(self.key_name()).ok().filter(|k| !k.is_empty())
    }

    fn sign(self, request: ureq::Request, key: &str) -> ureq::Request {
        match self {
            Provider::Anthropic => request.set("x-api-key", key).set("anthropic-version", "2023-06-01"),
            _ => request.set("authorization", &format!("Bearer {key}")),
        }
    }
}

pub fn is_cloud(model: &str) -> bool {
    MODELS.iter().any(|m| m.0 == model) || current().iter().any(|m| m.0 == model)
}

pub fn available() -> Vec<Value> {
    refresh();
    current()
        .iter()
        .filter(|m| Provider::of(&m.0).key().is_some())
        .map(|m| json!({"id": m.0, "label": m.1, "input": m.2, "output": m.3}))
        .collect()
}

fn daily_limit() -> f64 {
    std::env::var("GTR_CLOUD_DAILY_USD").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0)
}
fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400)
}

/// Spent today, after dropping yesterday's total.
fn add(cost: f64) -> Result<f64, String> {
    let mut spent = SPENT.lock().map_err(|_| "lock")?;
    if spent.0 != today() {
        *spent = (today(), 0.0);
    }
    spent.1 += cost;
    Ok(spent.1)
}

fn price(model: &str, usage: &Value) -> f64 {
    let Some(m) = current().into_iter().find(|m| m.0 == model) else { return 0.0 };
    let tokens = |k: &str| usage[k].as_u64().unwrap_or(0);
    let (input, output) = if Provider::of(model) == Provider::Anthropic {
        (tokens("input_tokens"), tokens("output_tokens"))
    } else {
        // Thinking tokens may only show up in the total.
        let input = tokens("prompt_tokens");
        (input, tokens("completion_tokens").max(tokens("total_tokens").saturating_sub(input)))
    };
    (input as f64 * m.2 + output as f64 * m.3) / 1e6
}

/// Returns the text and a note with the cost.
pub fn ask(model: &str, messages: Vec<Value>) -> Result<(String, String), String> {
    if !is_cloud(model) {
        return Err("unknown model".into());
    }
    let provider = Provider::of(model);
    let key = provider.key().ok_or_else(|| format!("{} is not set on the server", provider.key_name()))?;
    if add(0.0)? >= daily_limit() {
        return Err("1日の上限に達しました。 / Daily spending limit reached.".into());
    }
    let request = provider.sign(ureq::post(provider.url()).timeout(Duration::from_secs(600)), &key);
    let answer: Value = request
        .send_json(json!({"model": model, "max_tokens": MAX_TOKENS, "messages": messages}))
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("{provider:?} API answered {code}"),
            _ => format!("cannot reach the {provider:?} API"),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    let cost = price(model, &answer["usage"]);
    let total = add(cost)?;
    let text = match provider {
        Provider::Anthropic => text_of(&answer),
        _ => answer["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string(),
    };
    if text.is_empty() {
        return Err("no text in the answer".into());
    }
    Ok((text, format!("約 ${cost:.4}(今日の合計 ${total:.2})")))
}

/// Text blocks only; thinking blocks are skipped.
fn text_of(answer: &Value) -> String {
    answer["content"]
        .as_array()
        .map(|a| a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_and_text_blocks() {
        let usage = json!({"input_tokens": 2000, "output_tokens": 1000});
        assert!((price("claude-sonnet-5-6", &usage) - 0.014).abs() < 1e-9);
        assert!((price("claude-fable-5-2", &usage) - 0.056).abs() < 1e-9);
        let answer = json!({"content": [{"type": "thinking", "thinking": "x"}, {"type": "text", "text": "hi"}]});
        assert_eq!(text_of(&answer), "hi");
        let usage = json!({"prompt_tokens": 1000, "completion_tokens": 500, "total_tokens": 3000});
        assert!((price("gemini-3.8-flash", &usage) - 0.0165).abs() < 1e-9);
        let usage = json!({"prompt_tokens": 2000, "completion_tokens": 1000});
        assert!((price("deepseek-flash", &usage) - 0.0018).abs() < 1e-9);
        assert_eq!(Provider::of("deepseek-v4-pro"), Provider::DeepSeek);
        let ids: Vec<String> = ["gemini-3.8-flash", "gemini-4.1-flash", "gemini-9.0-flash-preview", "gemini-5.0-flash-lite", "claude-sonnet-4-5-20250929", "claude-sonnet-5-10"].map(String::from).to_vec();
        assert_eq!(newer(&ids, 3, "gemini-", "-flash").as_deref(), Some("gemini-4.1-flash"));
        assert_eq!(newer(&ids, 4, "claude-sonnet-", "").as_deref(), Some("claude-sonnet-5-10"));
        assert_eq!(newer(&ids, 5, "claude-opus-", ""), None);
        assert!(ask("claude-unknown", vec![]).is_err());
    }
}
