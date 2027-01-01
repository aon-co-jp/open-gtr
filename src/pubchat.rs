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

const LIFE: Duration = Duration::from_secs(30 * 60);
const HOUR: Duration = Duration::from_secs(3600);
const MAILS_PER_HOUR: usize = 30;
const MAILS_PER_ADDRESS_HOUR: usize = 5;
const MAX_TEXT: usize = 1000;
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
}

impl Chat {
    fn new() -> Self {
        Chat { auth: Auth::anyone(), rooms: Default::default(), mails: Default::default() }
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
            rooms.retain(|_, room| {
                room.messages.retain(|m| m.at.elapsed() < life);
                room.waiting || !room.messages.is_empty()
            });
        }
    }

    fn history(&self, token: &str) -> Vec<Value> {
        self.purge(LIFE);
        let Ok(rooms) = self.rooms.lock() else { return Vec::new() };
        rooms.get(token).map(|r| r.messages.iter().map(|m| json!({ "role": m.role, "content": m.text })).collect()).unwrap_or_default()
    }

    /// Adds the question and returns what to send to the model.
    fn ask(&self, token: &str, text: &str) -> Result<Vec<Value>, &'static str> {
        self.purge(LIFE);
        let mut rooms = self.rooms.lock().map_err(|_| "lock")?;
        if rooms.values().filter(|r| r.waiting).count() >= MAX_WAITING {
            return Err("混み合っています。少し待ってください。/ Busy, please wait a moment.");
        }
        let room = rooms.entry(token.to_string()).or_default();
        if room.waiting {
            return Err("前の回答を待ってください。/ Wait for the last answer.");
        }
        room.messages.push(Message { role: "user", text: text.to_string(), at: Instant::now() });
        let extra = room.messages.len().saturating_sub(MAX_MESSAGES);
        room.messages.drain(..extra);
        room.waiting = true;
        let recent = room.messages.len().saturating_sub(5);
        Ok(room.messages[recent..].iter().map(|m| json!({ "role": m.role, "content": m.text })).collect())
    }

    fn answered(&self, token: &str, answer: Option<&str>) {
        let Ok(mut rooms) = self.rooms.lock() else { return };
        // A logout while waiting removed the room: the late answer is dropped.
        let Some(room) = rooms.get_mut(token) else { return };
        room.waiting = false;
        if let Some(text) = answer {
            room.messages.push(Message { role: "assistant", text: text.to_string(), at: Instant::now() });
        }
    }

    fn forget(&self, token: &str) {
        self.auth.logout(token);
        if let Ok(mut rooms) = self.rooms.lock() {
            rooms.remove(token);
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

fn model_answer(messages: Vec<Value>) -> Option<String> {
    let reply = ureq::post("http://127.0.0.1:4609/v1/chat/completions")
        .timeout(Duration::from_secs(240))
        .set("content-type", "application/json")
        .send_string(&json!({ "model": "default", "messages": messages, "max_tokens": 250, "gtr_strong": true }).to_string())
        .ok()?
        .into_string()
        .ok()?;
    let reply: Value = serde_json::from_str(&reply).ok()?;
    reply["choices"][0]["message"]["content"].as_str().map(str::to_string)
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
                let cookie = format!("{}={token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=3600", chat.auth.cookie_name());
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
                "History" => out(StatusCode::OK, json!({ "items": chat.history(&token) })),
                "Logout" => {
                    chat.forget(&token);
                    out(StatusCode::OK, json!({}))
                }
                "Send" => {
                    let text = field("text");
                    let text = text.trim();
                    if text.is_empty() || text.chars().count() > MAX_TEXT {
                        return error(StatusCode::BAD_REQUEST, "1〜1000文字で入力してください。/ Use 1 to 1000 characters.");
                    }
                    let messages = match chat.ask(&token, text) {
                        Ok(messages) => messages,
                        Err(message) => return error(StatusCode::TOO_MANY_REQUESTS, message),
                    };
                    // Runs on even if the browser goes away, so the room never stays "waiting".
                    let (worker, room) = (chat.clone(), token.clone());
                    let answer = tokio::task::spawn_blocking(move || {
                        let answer = model_answer(messages);
                        worker.answered(&room, answer.as_deref());
                        answer
                    })
                    .await
                    .ok()
                    .flatten();
                    match answer {
                        Some(answer) => out(StatusCode::OK, json!({ "answer": answer })),
                        None => error(StatusCode::SERVICE_UNAVAILABLE, "AI に接続できません。/ The AI is not available."),
                    }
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
    fn logout_deletes_and_drops_a_late_answer() {
        let chat = Chat::new();
        chat.ask("a", "q").unwrap();
        assert!(chat.ask("a", "again").is_err(), "one question at a time");
        chat.forget("a");
        chat.answered("a", Some("late"));
        assert!(chat.history("a").is_empty());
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
}
