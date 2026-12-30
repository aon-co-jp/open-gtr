//! Paid Claude models for the logged in web page. Off unless ANTHROPIC_API_KEY is set on the server.
//! Never used by `gtr api`, so other programs cannot spend money by accident.
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// (model id, label, USD per million input tokens, per million output tokens), list prices of 2026-12.
pub const MODELS: [(&str, &str, f64, f64); 3] = [
    ("claude-sonnet-5-6", "Sonnet 5.6", 2.0, 10.0),
    ("claude-opus-5-6", "Opus 5.6", 4.0, 20.0),
    ("claude-fable-5-2", "Fable 5.2", 8.0, 40.0),
];
const MAX_TOKENS: u64 = 8_000;

/// (day number, dollars spent). Kept in memory, so a restart starts again from zero.
static SPENT: Mutex<(u64, f64)> = Mutex::new((0, 0.0));

fn key() -> Option<String> {
    std::env::var("ANTHROPIC_API_KEY").ok().filter(|k| !k.is_empty())
}

pub fn available() -> Vec<Value> {
    if key().is_none() {
        return vec![];
    }
    MODELS.iter().map(|m| json!({"id": m.0, "label": m.1, "input": m.2, "output": m.3})).collect()
}

fn daily_limit() -> f64 {
    std::env::var("GTR_CLAUDE_DAILY_USD").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0)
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
    let Some(m) = MODELS.iter().find(|m| m.0 == model) else { return 0.0 };
    let tokens = |k: &str| usage[k].as_u64().unwrap_or(0) as f64;
    (tokens("input_tokens") * m.2 + tokens("output_tokens") * m.3) / 1e6
}

/// Returns the text and a note with the cost.
pub fn ask(model: &str, messages: Vec<Value>) -> Result<(String, String), String> {
    if !MODELS.iter().any(|m| m.0 == model) {
        return Err("unknown model".into());
    }
    let key = key().ok_or("ANTHROPIC_API_KEY is not set on the server")?;
    if add(0.0)? >= daily_limit() {
        return Err("1日の上限に達しました。 / Daily spending limit reached.".into());
    }
    let answer: Value = ureq::post("https://api.anthropic.com/v1/messages")
        .timeout(Duration::from_secs(600))
        .set("x-api-key", &key)
        .set("anthropic-version", "2023-06-01")
        .send_json(json!({"model": model, "max_tokens": MAX_TOKENS, "messages": messages}))
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Anthropic API answered {code}"),
            _ => "cannot reach the Anthropic API".into(),
        })?
        .into_json()
        .map_err(|e| e.to_string())?;
    let cost = price(model, &answer["usage"]);
    let total = add(cost)?;
    let text = text_of(&answer);
    if text.is_empty() {
        return Err(format!("no text in the answer (stop reason: {})", answer["stop_reason"].as_str().unwrap_or("unknown")));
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
        assert!(ask("claude-unknown", vec![]).is_err());
    }
}
