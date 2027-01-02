//! `gtr router`: one OpenAI-compatible endpoint on 127.0.0.1 in front of several
//! model servers (the PC and phones, each reached through its own SSH tunnel).
//! Dead devices are skipped, the least busy one is used, and on failure the next
//! one is tried. The request body is forwarded unchanged.
//!
//! Ports listed in `GTR_ROUTER_OWNER_PORTS` (for example `4602`) answer only
//! requests with the header `x-gtr-owner: 1`. Empty or unset: all are shared.
use poem::{get, handler, http::{HeaderMap, StatusCode}, post, web::Data, Body, EndpointExt, Response, Route};
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const MAX_BODY: usize = 1 << 20;

pub struct Backend {
    pub port: u16,
    pub strength: u32,
    busy: AtomicUsize,
}

/// `port:strength,port:strength` (larger strength = better answers).
pub fn parse_backends(text: &str) -> Result<Vec<Backend>, String> {
    text.split(',')
        .map(|item| {
            let (port, strength) = item.trim().split_once(':').ok_or("use port:strength")?;
            Ok(Backend {
                port: port.parse().map_err(|_| format!("bad port {port}"))?,
                strength: strength.parse().map_err(|_| format!("bad strength {strength}"))?,
                busy: AtomicUsize::new(0),
            })
        })
        .collect()
}

/// Order to try: idle before busy, then the strongest first.
/// Heavy work starts with the strongest device, light work with a smaller one
/// so that the strongest stays free.
pub fn order(backends: &[Backend], heavy: bool) -> Vec<usize> {
    let mut list: Vec<usize> = (0..backends.len()).collect();
    list.sort_by_key(|&i| {
        let strength = i64::from(backends[i].strength);
        (backends[i].busy.load(Ordering::SeqCst), if heavy { -strength } else { strength })
    });
    list
}

/// Long questions, long answers and development work need the strongest model.
fn is_heavy(body: &str) -> bool {
    let request: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let question = request["messages"]
        .as_array()
        .and_then(|m| m.iter().rev().find(|m| m["role"] == "user"))
        .and_then(|m| m["content"].as_str())
        .unwrap_or("")
        .to_lowercase();
    // The public chat asks for the author's PC first while it is on.
    request["gtr_strong"].as_bool() == Some(true)
        || request["max_tokens"].as_u64().unwrap_or(0) > 600
        || question.chars().count() > 200
        || ["```", "コード", "プログラム", "設計", "翻訳", "要約", "code", "translate", "summar"]
            .iter()
            .any(|word| question.contains(word))
}

fn alive(port: u16) -> bool {
    ureq::get(&format!("http://127.0.0.1:{port}/health")).timeout(Duration::from_secs(2)).call().is_ok()
}

/// `GTR_ROUTER_OWNER_PORTS`: comma separated tunnel ports kept for the owner.
pub fn parse_ports(text: &str) -> Vec<u16> {
    text.split(',').filter_map(|p| p.trim().parse().ok()).collect()
}

fn may_use(port: u16, owner: bool, owner_ports: &[u16]) -> bool {
    owner || !owner_ports.contains(&port)
}

fn forward(backends: &[Backend], body: &str, owner: bool) -> (u16, String) {
    // A drawing is long: give it more time than a short answer.
    let long = serde_json::from_str::<serde_json::Value>(body).is_ok_and(|r| r["max_tokens"].as_u64().unwrap_or(0) > 600);
    let wait = Duration::from_secs(if long { 450 } else { 115 });
    for i in order(backends, is_heavy(body)) {
        let backend = &backends[i];
        if !may_use(backend.port, owner, &parse_ports(&std::env::var("GTR_ROUTER_OWNER_PORTS").unwrap_or_default())) || !alive(backend.port) {
            continue;
        }
        backend.busy.fetch_add(1, Ordering::SeqCst);
        let result = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", backend.port))
            .timeout(wait)
            .set("content-type", "application/json")
            .send_string(body);
        backend.busy.fetch_sub(1, Ordering::SeqCst);
        match result {
            Ok(reply) => match reply.into_string() {
                Ok(text) => return (200, text),
                Err(_) => continue,
            },
            // A bad request is bad everywhere: return it instead of trying the others.
            Err(ureq::Error::Status(code, reply)) if (400..500).contains(&code) => {
                return (code, reply.into_string().unwrap_or_default())
            }
            Err(_) => continue,
        }
    }
    fallback(body, &knowledge_file())
}

pub fn knowledge_file() -> String {
    std::env::var("GTR_KNOWLEDGE").unwrap_or_else(|_| "/var/lib/gtr-knowledge/knowledge.jsonl".to_string())
}

/// Two-character pieces: works for Japanese (no spaces) and for English words.
fn pieces(text: &str) -> HashSet<(char, char)> {
    let chars: Vec<char> = text.to_lowercase().chars().collect();
    chars
        .windows(2)
        .filter(|w| w.iter().all(|c| c.is_alphanumeric()))
        // Pairs of hiragana are mostly grammar ("です", "ます") and match everything.
        .filter(|w| !w.iter().all(|c| ('\u{3041}'..='\u{309f}').contains(c)))
        .map(|w| (w[0], w[1]))
        .collect()
}

/// Site knowledge plus the stocked news headlines, which sit next to it (news.jsonl).
pub fn load_knowledge(file: &str) -> String {
    let news = std::path::Path::new(file).with_file_name("news.jsonl");
    let mut all = std::fs::read_to_string(file).unwrap_or_default();
    all.push('\n');
    all.push_str(&std::fs::read_to_string(news).unwrap_or_default());
    all
}

/// The best passages (one JSON object per line: url, text). Ties keep file order.
pub fn search(question: &str, knowledge: &str, limit: usize) -> Vec<(String, String)> {
    let wanted = pieces(question);
    let mut found: Vec<(usize, String, String)> = knowledge
        .lines()
        .filter_map(|line| {
            let item: serde_json::Value = serde_json::from_str(line).ok()?;
            let text = item["text"].as_str()?.to_string();
            let url = item["url"].as_str()?.to_string();
            let score = pieces(&text).intersection(&wanted).count();
            (score >= 2.min(wanted.len()).max(1)).then_some((score, url, text))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.truncate(limit);
    found.into_iter().map(|(_, url, text)| (url, text)).collect()
}

const STOPPED: &str = "時間外のため AI は停止中です。サイトの予備知識から引用してご案内します。\nThe AI is stopped outside operating hours. Here are quotes from our site knowledge.\n";

/// No model device: answer by quoting the site knowledge, without generating text.
fn fallback(body: &str, file: &str) -> (u16, String) {
    let request: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let question = request["messages"]
        .as_array()
        .and_then(|m| m.iter().rev().find(|m| m["role"] == "user"))
        .and_then(|m| m["content"].as_str());
    let Some(question) = question else {
        return (503, r#"{"error":"no model device is connected"}"#.to_string());
    };
    let found = search(question, &load_knowledge(file), 3);
    let mut answer = String::from(STOPPED);
    if found.is_empty() {
        answer.push_str("申し訳ございません。該当する情報が見つかりませんでした。");
    }
    for (url, text) in found {
        answer.push_str(&format!("\n「{text}」\n出典: {url}\n"));
    }
    let reply = serde_json::json!({"choices": [{"index": 0, "finish_reason": "stop",
        "message": {"role": "assistant", "content": answer}}]});
    (200, reply.to_string())
}

#[handler]
async fn complete(headers: &HeaderMap, body: Body, Data(backends): Data<&Arc<Vec<Backend>>>) -> Response {
    let owner = headers.get("x-gtr-owner").is_some_and(|v| v == "1");
    let backends = backends.clone();
    let bytes = match body.into_bytes_limit(MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return Response::builder().status(StatusCode::PAYLOAD_TOO_LARGE).finish(),
    };
    let request: String = String::from_utf8_lossy(&bytes).into_owned();
    let (code, text): (u16, String) = tokio::task::spawn_blocking(move || forward(&backends, &request, owner))
        .await
        .unwrap_or((500, String::new()));
    Response::builder()
        .status(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY))
        .content_type("application/json")
        .body(text)
}

/// Device names by tunnel port, as set up on the VPS.
fn name(port: u16) -> &'static str {
    match port {
        4601 => "PC",
        4602 => "phone1",
        4603 => "phone2",
        4604 => "phone3",
        _ => "device",
    }
}

#[handler]
async fn devices(Data(backends): Data<&Arc<Vec<Backend>>>) -> String {
    let backends = backends.clone();
    tokio::task::spawn_blocking(move || {
        // Checked side by side so that switched off devices do not add up their timeouts.
        let up: Vec<bool> = std::thread::scope(|scope| {
            let checks: Vec<_> = backends.iter().map(|b| scope.spawn(move || alive(b.port))).collect();
            checks.into_iter().map(|c| c.join().unwrap_or(false)).collect()
        });
        backends
            .iter()
            .zip(up)
            .map(|(b, up)| {
                let state = if up { "up" } else { "down" };
                format!("{} strength={} {state} busy={} {}", b.port, b.strength, b.busy.load(Ordering::SeqCst), name(b.port))
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
    .await
    .unwrap_or_default()
}

pub fn app() -> Result<impl poem::Endpoint, String> {
    let text = std::env::var("GTR_ROUTER_BACKENDS").unwrap_or_else(|_| "4601:7,4602:3,4603:2,4604:1".to_string());
    let backends = Arc::new(parse_backends(&text)?);
    Ok(Route::new()
        .at("/v1/chat/completions", post(complete))
        .at("/health", get(devices))
        .data(backends))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_ports_are_only_for_the_owner() {
        let ports = parse_ports("4602, x,4603");
        assert_eq!(ports, [4602, 4603]);
        assert!(!may_use(4602, false, &ports));
        assert!(may_use(4602, true, &ports));
        assert!(may_use(4601, false, &ports));
        assert!(may_use(4602, false, &[]));
    }

    #[test]
    fn idle_and_strong_devices_come_first() {
        let b = parse_backends("4601:7,4602:3,4603:1").unwrap();
        assert_eq!(order(&b, true), [0, 1, 2]);
        assert_eq!(order(&b, false), [2, 1, 0]);
        b[0].busy.store(1, Ordering::SeqCst);
        assert_eq!(order(&b, true), [1, 2, 0]);
        assert!(!is_heavy("{}"));
        assert!(parse_backends("4601").is_err());
    }

    #[test]
    fn no_device_and_no_question_gives_503() {
        let b = parse_backends("1:1").unwrap();
        assert_eq!(forward(&b, "{}", false).0, 503);
    }

    #[test]
    fn quotes_the_matching_passage_when_no_device_is_up() {
        let knowledge = "{\"url\":\"https://a\",\"text\":\"営業時間は10時から18時です\"}\n{\"url\":\"https://b\",\"text\":\"英会話の研修アプリです\"}";
        let found = search("営業時間を教えてください", knowledge, 3);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "https://a");
        let reply = fallback(r#"{"messages":[{"role":"user","content":"天気は"}]}"#, "/nonexistent");
        assert_eq!(reply.0, 200);
    }
}
