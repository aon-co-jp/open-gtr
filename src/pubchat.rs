//! Public chat on the download page: no account, a one time password by email.
//! Messages are kept in memory only, are visible only to their own session and are
//! deleted after a short time. Nothing is written to disk or logged.
use crate::auth::{send_mail, Auth};
use poem::{
    handler,
    http::{header, HeaderMap, StatusCode},
    web::{Data, Json, Path},
    IntoResponse, Response,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a visitor stays logged in, and how long their messages are kept.
const LIFE: Duration = Duration::from_secs(2 * 3600);
/// The owner has no time limit; only the number of kept messages is capped.
const OWNER_MESSAGES: usize = 500;
const HOUR: Duration = Duration::from_secs(3600);
const MAILS_PER_HOUR: usize = 30;
const MAILS_PER_ADDRESS_HOUR: usize = 5;
const MAX_TEXT: usize = 4000;
const MAX_MESSAGES: usize = 20;
const MAX_WAITING: usize = 3;

struct Message {
    role: &'static str,
    text: String,
    at: Instant,
}

#[derive(Default)]
struct Room {
    messages: Vec<Message>,
    waiting: bool,
}

pub struct Chat {
    auth: Auth,
    rooms: Mutex<HashMap<String, Room>>,
    /// Sender IP and time of every code mail in the last hour.
    mails: Mutex<Vec<(String, Instant)>>,
    /// Sessions of the addresses in `GTR_OWNER_EMAILS`, kept in memory only.
    owners: Mutex<HashMap<String, String>>,
}

/// Is this address in the comma separated list?
fn listed(email: &str, list: &str) -> bool {
    let email = email.trim().to_ascii_lowercase();
    !email.is_empty() && list.split(',').any(|a| a.trim().to_ascii_lowercase() == email)
}

impl Chat {
    fn new() -> Self {
        Chat { auth: Auth::anyone(), rooms: Default::default(), mails: Default::default(), owners: Default::default() }
    }

    fn may_mail(&self, ip: &str) -> bool {
        let Ok(mut mails) = self.mails.lock() else { return false };
        mails.retain(|(_, at)| at.elapsed() < HOUR);
        if mails.len() >= MAILS_PER_HOUR || mails.iter().filter(|(from, _)| from == ip).count() >= MAILS_PER_ADDRESS_HOUR {
            return false;
        }
        mails.push((ip.to_string(), Instant::now()));
        true
    }

    fn purge(&self, life: Duration) {
        if let Ok(mut rooms) = self.rooms.lock() {
            rooms.retain(|key, room| {
                room.messages.retain(|m| key.starts_with("owner:") || m.at.elapsed() < life);
                room.waiting || !room.messages.is_empty()
            });
        }
    }

    /// The owner's conversation belongs to the address, so it is there after the next login too.
    fn room(&self, token: &str) -> String {
        let owner = self.owners.lock().ok().and_then(|o| o.get(token).map(|email| format!("owner:{email}")));
        owner.unwrap_or_else(|| token.to_string())
    }

    fn login(&self, token: &str, email: &str, owners: &str) -> bool {
        let owner = listed(email, owners);
        if owner {
            if let Ok(mut map) = self.owners.lock() {
                map.insert(token.to_string(), email.trim().to_ascii_lowercase());
            }
        }
        self.auth.set_life(token, if owner { Duration::MAX } else { LIFE });
        owner
    }

    fn history(&self, token: &str) -> Vec<Value> {
        self.purge(LIFE);
        let key = self.room(token);
        let Ok(rooms) = self.rooms.lock() else { return Vec::new() };
        rooms.get(&key).map(|r| r.messages.iter().map(|m| json!({ "role": m.role, "content": m.text })).collect()).unwrap_or_default()
    }

    fn waiting(&self, token: &str) -> bool {
        let key = self.room(token);
        self.rooms.lock().is_ok_and(|rooms| rooms.get(&key).is_some_and(|r| r.waiting))
    }

    /// Adds the question and returns what to send to the model.
    fn ask(&self, token: &str, text: &str) -> Result<Vec<Value>, &'static str> {
        self.purge(LIFE);
        let key = self.room(token);
        let keep = if key.starts_with("owner:") { OWNER_MESSAGES } else { MAX_MESSAGES };
        let mut rooms = self.rooms.lock().map_err(|_| "lock")?;
        if rooms.values().filter(|r| r.waiting).count() >= MAX_WAITING {
            return Err("混み合っています。少し待ってください。/ Busy, please wait a moment.");
        }
        let room = rooms.entry(key).or_default();
        if room.waiting {
            return Err("前の回答を待ってください。/ Wait for the last answer.");
        }
        room.messages.push(Message { role: "user", text: text.to_string(), at: Instant::now() });
        let extra = room.messages.len().saturating_sub(keep);
        room.messages.drain(..extra);
        room.waiting = true;
        let recent = room.messages.len().saturating_sub(5);
        Ok(room.messages[recent..].iter().map(|m| json!({ "role": m.role, "content": m.text })).collect())
    }

    fn answered(&self, token: &str, answer: Option<&str>) {
        let key = self.room(token);
        let Ok(mut rooms) = self.rooms.lock() else { return };
        // A logout while waiting removed the room: the late answer is dropped.
        let Some(room) = rooms.get_mut(&key) else { return };
        room.waiting = false;
        if let Some(text) = answer {
            room.messages.push(Message { role: "assistant", text: text.to_string(), at: Instant::now() });
        }
    }

    fn forget(&self, token: &str) {
        let key = self.room(token);
        self.auth.logout(token);
        if let Ok(mut owners) = self.owners.lock() {
            owners.remove(token);
        }
        if let Ok(mut rooms) = self.rooms.lock() {
            rooms.remove(&key);
        }
    }
}

pub fn shared() -> Arc<Chat> {
    static CHAT: OnceLock<Arc<Chat>> = OnceLock::new();
    CHAT.get_or_init(|| {
        let chat = Arc::new(Chat::new());
        let sweeper = chat.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            sweeper.purge(LIFE);
        });
        chat
    })
    .clone()
}

const IMAGE: &str = "You draw pictures. Answer with exactly one complete SVG document and nothing else: <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 800 600\">...</svg>. No scripts and no external references. Keep it under 60 elements.";
const VIDEO: &str = "You make short animations. Answer with exactly one complete animated SVG document and nothing else: <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 800 600\">...</svg>. Animate with <animate>, <animateTransform> or CSS keyframes that repeat forever. No scripts and no external references. Keep it under 60 elements.";

/// The drawing inside an answer, if it has a whole one.
fn svg_of(text: &str) -> Option<&str> {
    let from = text.find("<svg")?;
    let to = text.rfind("</svg>")? + "</svg>".len();
    text.get(from..to)
}

const BRIEF: &str = "Answer in the language of the user. Give the answer first, in at most three short sentences, unless the user asks for detail or for code.";

/// What the model gets for one request, and how long its answer may be.
fn prepare(mut messages: Vec<Value>, kind: &str) -> (Vec<Value>, u32) {
    let system = match kind {
        "image" | "image-edit" => IMAGE,
        "video" | "video-edit" => VIDEO,
        // Old drawings are long and say nothing in words: keep them out of a text chat.
        _ => {
            for message in &mut messages {
                if message["content"].as_str().is_some_and(|c| svg_of(c).is_some()) {
                    message["content"] = json!("[図 / drawing]");
                }
            }
            // Small devices write a few words a second, so a short answer arrives much sooner.
            messages.insert(0, json!({ "role": "system", "content": BRIEF }));
            return (messages, 250);
        }
    };
    let mut request = messages.last().and_then(|m| m["content"].as_str()).unwrap_or("").to_string();
    if kind.ends_with("-edit") {
        let last = messages.iter().rev().filter(|m| m["role"] == "assistant").find_map(|m| m["content"].as_str().and_then(svg_of));
        if let Some(drawing) = last {
            request = format!("Current drawing:\n{drawing}\n\nChange it like this and answer with the whole new SVG:\n{request}");
        }
    }
    (vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": request })], 1500)
}

fn model_answer((messages, max_tokens): (Vec<Value>, u32), owner: bool) -> Option<String> {
    let reply = ureq::post("http://127.0.0.1:4609/v1/chat/completions")
        .timeout(Duration::from_secs(480))
        .set("content-type", "application/json")
        .set("x-gtr-owner", if owner { "1" } else { "0" })
        .send_string(&json!({ "model": "default", "messages": messages, "max_tokens": max_tokens, "gtr_strong": true }).to_string())
        .ok()?
        .into_string()
        .ok()?;
    let reply: Value = serde_json::from_str(&reply).ok()?;
    reply["choices"][0]["message"]["content"].as_str().map(str::to_string)
}

/// The owner may choose Gemini or Sonnet; everyone else always gets the devices.
fn answer_with(messages: (Vec<Value>, u32), owner: bool, model: &str, effort: &str) -> Option<String> {
    if !owner || model.is_empty() {
        return model_answer(messages, owner);
    }
    let Some(id) = crate::cloud::chosen(model) else {
        return Some("ANTHROPIC_API_KEY が未設定です。/ The API key is not set.".to_string());
    };
    Some(match crate::cloud::ask(&id, messages.0, effort) {
        Ok((text, cost)) => format!("{text}\n\n({cost})"),
        Err(e) => e,
    })
}

fn out(status: StatusCode, body: Value) -> Response {
    Json(body).with_status(status).into_response()
}

fn error(status: StatusCode, message: &str) -> Response {
    out(status, json!({ "message": message }))
}

#[handler]
pub async fn call(Path(method): Path<String>, headers: &HeaderMap, Data(chat): Data<&Arc<Chat>>, Json(request): Json<Value>) -> Response {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    // Only a same site script can send JSON; a form on another site cannot.
    if header("content-type") != "application/json" {
        return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "send application/json");
    }
    let field = |name: &str| request[name].as_str().unwrap_or("").to_string();
    match method.as_str() {
        "RequestCode" => {
            // The reverse proxy appends the real sender at the end.
            let ip = header("x-forwarded-for").rsplit(',').next().unwrap_or("").trim();
            if !chat.may_mail(ip) {
                return error(StatusCode::TOO_MANY_REQUESTS, "しばらくしてからお試しください。/ Please try again later.");
            }
            let pending = match chat.auth.request(&field("email")) {
                Ok(pending) => pending,
                Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "error"),
            };
            if let Some((to, code)) = pending {
                let sent = tokio::task::spawn_blocking(move || send_mail(&to, &code)).await;
                if !matches!(sent, Ok(Ok(()))) {
                    return error(StatusCode::SERVICE_UNAVAILABLE, "メールを送れませんでした。/ The mail could not be sent.");
                }
            }
            out(StatusCode::OK, json!({}))
        }
        "Verify" => match chat.auth.verify(&field("email"), &field("code")) {
            Some(token) => {
                let owner = chat.login(&token, &field("email"), &std::env::var("GTR_OWNER_EMAILS").unwrap_or_default());
                let age = if owner { 400 * 24 * 3600 } else { LIFE.as_secs() };
                let cookie = format!("{}={token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age={age}", chat.auth.cookie_name());
                let mut response = out(StatusCode::OK, json!({}));
                if let Ok(value) = cookie.parse() {
                    response.headers_mut().insert(header::SET_COOKIE, value);
                }
                response
            }
            None => error(StatusCode::UNAUTHORIZED, "番号が違うか、期限切れです。/ Wrong or expired code."),
        },
        _ => {
            let Some(token) = chat.auth.token(header("cookie")) else {
                return error(StatusCode::UNAUTHORIZED, "ログインしてください。/ Please log in.");
            };
            match method.as_str() {
                "History" => {
                    let owner = chat.owners.lock().is_ok_and(|o| o.contains_key(&token));
                    out(StatusCode::OK, json!({ "items": chat.history(&token), "waiting": chat.waiting(&token), "owner": owner, "ai": if owner { crate::cloud::choices() } else { Vec::new() } }))
                }
                "Logout" => {
                    chat.forget(&token);
                    out(StatusCode::OK, json!({}))
                }
                "Send" => {
                    let text = field("text");
                    let text = text.trim();
                    if text.is_empty() || text.chars().count() > MAX_TEXT {
                        return error(StatusCode::BAD_REQUEST, "1〜4000文字で入力してください。/ Use 1 to 4000 characters.");
                    }
                    let messages = match chat.ask(&token, text) {
                        Ok(messages) => prepare(messages, &field("kind")),
                        Err(message) => return error(StatusCode::TOO_MANY_REQUESTS, message),
                    };
                    // Answered in the background: a proxy would cut a long request. The page polls History.
                    let (worker, room) = (chat.clone(), token.clone());
                    let (model, effort) = (field("model"), field("effort"));
                    let owner = chat.owners.lock().is_ok_and(|o| o.contains_key(&token));
                    tokio::task::spawn_blocking(move || {
                        let answer = answer_with(messages, owner, &model, &effort);
                        worker.answered(&room, Some(answer.as_deref().unwrap_or("AI に接続できません。/ The AI is not available.")));
                    });
                    out(StatusCode::OK, json!({}))
                }
                _ => error(StatusCode::NOT_FOUND, "unknown method"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_sees_only_its_own_messages_and_they_expire() {
        let chat = Chat::new();
        chat.ask("a", "secret of a").unwrap();
        chat.answered("a", Some("answer"));
        assert_eq!(chat.history("a").len(), 2);
        assert!(chat.history("b").is_empty());
        chat.purge(Duration::ZERO);
        assert!(chat.history("a").is_empty());
    }

    #[test]
    fn the_owner_keeps_the_conversation_and_visitors_do_not() {
        let chat = Chat::new();
        assert!(chat.login("a", "Me@example.com", "me@example.com"));
        assert!(!chat.login("v", "other@example.com", "me@example.com"));
        chat.ask("a", "q").unwrap();
        chat.answered("a", None);
        chat.ask("v", "q").unwrap();
        chat.answered("v", None);
        chat.purge(Duration::ZERO);
        assert!(chat.login("b", "me@example.com", "me@example.com"));
        assert_eq!(chat.history("b").len(), 1);
        assert!(chat.history("v").is_empty());
    }

    #[test]
    fn logout_deletes_and_drops_a_late_answer() {
        let chat = Chat::new();
        chat.ask("a", "q").unwrap();
        assert!(chat.ask("a", "again").is_err(), "one question at a time");
        chat.forget("a");
        chat.answered("a", Some("late"));
        assert!(chat.history("a").is_empty());
    }

    #[test]
    fn only_listed_addresses_are_owners() {
        assert!(listed(" Me@Example.com ", "a@example.com, me@example.com"));
        assert!(!listed("other@example.com", "me@example.com"));
        assert!(!listed("", ""));
    }

    #[test]
    fn mails_are_limited() {
        let chat = Chat::new();
        assert_eq!((0..10).filter(|_| chat.may_mail("1.2.3.4")).count(), MAILS_PER_ADDRESS_HOUR);
        assert_eq!((0..100).filter(|i| chat.may_mail(&i.to_string())).count(), MAILS_PER_HOUR - MAILS_PER_ADDRESS_HOUR);
    }

    #[test]
    fn anyone_can_ask_for_a_code_and_log_out() {
        let chat = Chat::new();
        assert!(chat.auth.request("not an address").unwrap().is_none());
        let (to, code) = chat.auth.request("someone@example.com").unwrap().unwrap();
        let token = chat.auth.verify(&to, &code).unwrap();
        assert_eq!(chat.auth.token(&format!("gtr_chat={token}")), Some(token.clone()));
        chat.forget(&token);
        assert!(chat.auth.token(&format!("gtr_chat={token}")).is_none());
    }

    #[test]
    fn a_drawing_is_changed_from_the_last_one_and_left_out_of_talk() {
        let history = vec![
            json!({ "role": "assistant", "content": "ok <svg a></svg> done" }),
            json!({ "role": "user", "content": "make it red" }),
        ];
        let (edit, long) = prepare(history.clone(), "image-edit");
        assert_eq!(edit.len(), 2);
        assert!(edit[1]["content"].as_str().unwrap().contains("<svg a></svg>"));
        assert!(long > 600);
        let (new, _) = prepare(history.clone(), "video");
        assert_eq!(new[1]["content"], "make it red");
        let (talk, short) = prepare(history, "");
        assert_eq!(talk[0]["role"], "system");
        assert_eq!(talk[1]["content"], "[図 / drawing]");
        assert!(short <= 600);
    }
}
