//! Login for the web page: a one time password sent by email.
//! Only the addresses in GTR_LOGIN_EMAILS can log in. Nothing is written to disk.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CODE_LIFE: Duration = Duration::from_secs(600);
const RESEND: Duration = Duration::from_secs(60);
const SESSION_LIFE: Duration = Duration::from_secs(12 * 3600);
const TRIES: u8 = 5;

struct Code {
    code: String,
    sent: Instant,
    tries: u8,
}

#[derive(Default)]
pub struct Auth {
    allowed: Vec<String>,
    codes: Mutex<HashMap<String, Code>>,
    sessions: Mutex<HashMap<String, (Instant, Duration)>>,
    /// Cookie name, so that the administrator session does not replace the user one.
    cookie: &'static str,
    /// Any address may ask for a code (the public chat).
    open: bool,
}

fn normal(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

impl Auth {
    /// `list` is comma separated. An empty list means no login (local use only).
    pub fn new(list: &str) -> Self {
        let allowed = list.split(',').map(normal).filter(|e| e.contains('@')).collect();
        Auth { allowed, cookie: "gtr", ..Default::default() }
    }

    /// The administrator login. Always required, also on this PC.
    pub fn admin(list: &str) -> Self {
        let list = if list.trim().is_empty() { "norukia.jp@gmail.com" } else { list };
        Auth { cookie: "gtr_admin", ..Auth::new(list) }
    }

    /// The public chat: no account, any address can receive a code.
    pub fn anyone() -> Self {
        Auth { cookie: "gtr_chat", open: true, ..Default::default() }
    }

    /// The session token in the cookie, if that session is still valid.
    pub fn token(&self, cookie_header: &str) -> Option<String> {
        let sessions = self.sessions.lock().ok()?;
        cookie_header
            .split(';')
            .filter_map(|c| c.trim().strip_prefix(self.cookie)?.strip_prefix('='))
            .find(|t| sessions.get(*t).is_some_and(|made| (made.0.elapsed() < made.1)))
            .map(str::to_string)
    }

    /// Sets how long this session lasts, counted from now (`Duration::MAX`: no limit).
    pub fn set_life(&self, token: &str, life: Duration) {
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(session) = sessions.get_mut(token) {
                *session = (Instant::now(), life);
            }
        }
    }

    pub fn logout(&self, token: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(token);
        }
    }

    pub fn cookie_name(&self) -> &'static str {
        self.cookie
    }

    pub fn required(&self) -> bool {
        !self.allowed.is_empty()
    }

    /// Makes a code to send. `None` for unknown addresses or too frequent requests, so the
    /// caller answers the same way in every case.
    pub fn request(&self, email: &str) -> Result<Option<(String, String)>, String> {
        let email = normal(email);
        let shaped = email.len() <= 254 && email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.')) && !email.contains(char::is_whitespace);
        if !(self.allowed.contains(&email) || self.open && shaped) {
            return Ok(None);
        }
        let mut codes = self.codes.lock().map_err(|_| "lock")?;
        if codes.get(&email).is_some_and(|c| c.sent.elapsed() < RESEND) {
            return Ok(None);
        }
        // Addresses are not kept longer than the code is valid.
        codes.retain(|_, c| c.sent.elapsed() < CODE_LIFE);
        let code = format!("{:06}", u64::from_le_bytes(random::<8>()?) % 1_000_000);
        codes.insert(email.clone(), Code { code: code.clone(), sent: Instant::now(), tries: 0 });
        Ok(Some((email, code)))
    }

    /// A right code works once and gives a session token.
    pub fn verify(&self, email: &str, code: &str) -> Option<String> {
        let email = normal(email);
        let mut codes = self.codes.lock().ok()?;
        let entry = codes.get_mut(&email)?;
        if entry.sent.elapsed() > CODE_LIFE || entry.tries >= TRIES {
            return None;
        }
        entry.tries += 1;
        if entry.code != code.trim() {
            return None;
        }
        // Keep the entry so a new mail still waits for RESEND, but the code cannot be reused.
        entry.tries = TRIES;
        let token: String = random::<32>().ok()?.iter().map(|b| format!("{b:02x}")).collect();
        let mut sessions = self.sessions.lock().ok()?;
        sessions.retain(|_, made| (made.0.elapsed() < made.1));
        sessions.insert(token.clone(), (Instant::now(), SESSION_LIFE));
        Some(token)
    }

    pub fn logged_in(&self, cookie_header: &str) -> bool {
        let Ok(sessions) = self.sessions.lock() else { return false };
        cookie_header
            .split(';')
            .filter_map(|c| c.trim().strip_prefix(self.cookie)?.strip_prefix('='))
            .any(|t| sessions.get(t).is_some_and(|made| (made.0.elapsed() < made.1)))
    }
}

/// Sends the code with the SMTP server in GTR_SMTP_URL (smtps://user:password@host).
pub fn send_mail(to: &str, code: &str) -> Result<(), String> {
    use lettre::{Message, SmtpTransport, Transport};
    let url = std::env::var("GTR_SMTP_URL").map_err(|_| "GTR_SMTP_URL is not set")?;
    let from = std::env::var("GTR_MAIL_FROM").map_err(|_| "GTR_MAIL_FROM is not set")?;
    let mail = Message::builder()
        .from(from.parse().map_err(|_| "bad GTR_MAIL_FROM")?)
        .to(to.parse().map_err(|_| "bad address")?)
        .subject("open-gtr ワンタイムパスワード / one-time password")
        .body(format!("{code}\n\n10分間有効です。心当たりが無ければ無視してください。\nValid for 10 minutes. Ignore this if you did not ask for it.\n"))
        .map_err(|e| e.to_string())?;
    // The error text may contain the URL, so it is not passed on.
    SmtpTransport::from_url(&url).map_err(|_| "bad GTR_SMTP_URL")?.build().send(&mail).map_err(|_| "the mail server refused the message")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_addresses_get_a_code_and_it_works_once() {
        let auth = Auth::new("Me@Example.com");
        assert!(auth.required() && !Auth::new("").required());
        assert!(auth.request("other@example.com").unwrap().is_none());
        let (to, code) = auth.request(" me@example.com").unwrap().unwrap();
        assert_eq!((to.as_str(), code.len()), ("me@example.com", 6));
        assert!(auth.request(&to).unwrap().is_none(), "resend too soon");
        let token = auth.verify(&to, &code).unwrap();
        assert!(auth.verify(&to, &code).is_none());
        assert!(auth.logged_in(&format!("a=1; gtr={token}")));
        assert!(!auth.logged_in("gtr=nope"));
    }

    #[test]
    fn admin_login_is_separate() {
        let admin = Auth::admin("");
        let (to, code) = admin.request("norukia.jp@gmail.com").unwrap().unwrap();
        let token = admin.verify(&to, &code).unwrap();
        assert!(admin.logged_in(&format!("gtr=x; gtr_admin={token}")));
        assert!(!admin.logged_in(&format!("gtr={token}")));
        assert!(!Auth::new("a@b.c").logged_in(&format!("gtr_admin={token}")));
    }

    #[test]
    fn five_wrong_codes_lock_the_code() {
        let auth = Auth::new("me@example.com");
        let (to, code) = auth.request("me@example.com").unwrap().unwrap();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..5 {
            assert!(auth.verify(&to, wrong).is_none());
        }
        assert!(auth.verify(&to, &code).is_none());
    }
}
