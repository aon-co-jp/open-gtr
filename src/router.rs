//! `gtr router`: one OpenAI-compatible endpoint on 127.0.0.1 in front of several
//! model servers (the PC and phones, each reached through its own SSH tunnel).
//! Dead devices are skipped, the least busy one is used, and on failure the next
//! one is tried. The request body is forwarded unchanged.
use poem::{get, handler, http::StatusCode, post, web::Data, Body, EndpointExt, Response, Route};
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
pub fn order(backends: &[Backend]) -> Vec<usize> {
    let mut list: Vec<usize> = (0..backends.len()).collect();
    list.sort_by_key(|&i| {
        (backends[i].busy.load(Ordering::SeqCst), std::cmp::Reverse(backends[i].strength))
    });
    list
}

fn alive(port: u16) -> bool {
    ureq::get(&format!("http://127.0.0.1:{port}/health")).timeout(Duration::from_secs(2)).call().is_ok()
}

fn forward(backends: &[Backend], body: &str) -> (u16, String) {
    for i in order(backends) {
        let backend = &backends[i];
        if !alive(backend.port) {
            continue;
        }
        backend.busy.fetch_add(1, Ordering::SeqCst);
        let result = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", backend.port))
            .timeout(Duration::from_secs(115))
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
    (503, r#"{"error":"no model device is connected"}"#.to_string())
}

#[handler]
async fn complete(body: Body, Data(backends): Data<&Arc<Vec<Backend>>>) -> Response {
    let backends = backends.clone();
    let bytes = match body.into_bytes_limit(MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return Response::builder().status(StatusCode::PAYLOAD_TOO_LARGE).finish(),
    };
    let request: String = String::from_utf8_lossy(&bytes).into_owned();
    let (code, text): (u16, String) = tokio::task::spawn_blocking(move || forward(&backends, &request))
        .await
        .unwrap_or((500, String::new()));
    Response::builder()
        .status(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY))
        .content_type("application/json")
        .body(text)
}

#[handler]
async fn devices(Data(backends): Data<&Arc<Vec<Backend>>>) -> String {
    let backends = backends.clone();
    tokio::task::spawn_blocking(move || {
        let lines: Vec<String> = backends
            .iter()
            .map(|b| format!("{} strength={} {}", b.port, b.strength, if alive(b.port) { "up" } else { "down" }))
            .collect();
        lines.join("\n")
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
    fn idle_and_strong_devices_come_first() {
        let b = parse_backends("4601:7,4602:3,4603:1").unwrap();
        assert_eq!(order(&b), [0, 1, 2]);
        b[0].busy.store(1, Ordering::SeqCst);
        assert_eq!(order(&b), [1, 2, 0]);
        assert!(parse_backends("4601").is_err());
    }

    #[test]
    fn no_device_gives_503() {
        let b = parse_backends("1:1").unwrap();
        assert_eq!(forward(&b, "{}").0, 503);
    }
}
