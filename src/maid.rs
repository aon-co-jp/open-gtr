//! maid-cafe.tokyo の知識(接客の英会話、国の首都・観光名所・名物など)を呼び出すたびに読む。
//! コピー・キャッシュ・保存はしない(データを増やさない)。正本は maid-cafe.tokyo 側。
use serde_json::{json, Value};
use std::time::Duration;

const SOURCE: &str = "https://maid-cafe.tokyo";
const MAX_ITEMS: usize = 10;

fn fetch(path: &str, body: Value) -> Result<Value, String> {
    let base = crate::llm::setting("GTR_MAID_URL", SOURCE);
    ureq::post(&format!("{base}/openenglish.{path}"))
        .timeout(Duration::from_secs(20))
        .send_json(body)
        .map_err(|e| format!("maid-cafe.tokyo did not answer: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())
}

/// 言語コード: 英小文字 2〜3 字、地域つきは `-XX`。
fn lang_ok(s: &str) -> bool {
    (2..=10).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
}

/// 本文かタグに、どれかの語を含む項目だけを残す。
fn matching(items: &[Value], query: &str) -> Vec<Value> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    items
        .iter()
        .filter(|item| {
            let text = format!("{} {}", item["text"], item["tags"]).to_lowercase();
            words.iter().any(|w| text.contains(w.as_str()))
        })
        .take(MAX_ITEMS)
        .cloned()
        .collect()
}

/// `{"lang":"fr"}` はその言語の国の情報、`{"query":"maid smile"}` は接客などの知識。
pub fn handle(request: &Value) -> Result<Value, (bool, String)> {
    let down = |e| (false, e);
    let lang = request["lang"].as_str().unwrap_or("");
    let query = request["query"].as_str().unwrap_or("").trim();
    if !lang.is_empty() {
        if !lang_ok(lang) {
            return Err((true, "bad lang".into()));
        }
        let mut answer = fetch("RegionInfo/RegionInfo", json!({ "lang": lang })).map_err(down)?;
        answer["source"] = json!(SOURCE);
        return Ok(answer);
    }
    if query.is_empty() || query.chars().count() > 200 {
        return Err((true, "set lang (country info) or query (1-200 characters)".into()));
    }
    let all = fetch("Knowledge/Export", json!({})).map_err(down)?;
    let items = all["items"].as_array().map(|a| matching(a, query)).unwrap_or_default();
    Ok(json!({ "items": items, "source": SOURCE }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_validates() {
        let items = [json!({"text": "Smile at guests", "tags": ["maid-cafe"]}), json!({"text": "tax", "tags": []})];
        assert_eq!(matching(&items, "SMILE").len(), 1);
        assert_eq!(matching(&items, "maid-cafe").len(), 1);
        assert!(matching(&items, "paris").is_empty());
        assert!(handle(&json!({})).unwrap_err().0);
        assert!(handle(&json!({"lang": "../x"})).unwrap_err().0);
    }

    #[test]
    #[ignore = "network"]
    fn live() {
        assert_eq!(handle(&json!({"lang": "fr"})).unwrap()["region"]["capital"], "Paris");
        assert!(!handle(&json!({"query": "maid"})).unwrap()["items"].as_array().unwrap().is_empty());
    }
}
