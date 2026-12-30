//! Local web UI (Poem) with Connect style unary calls.
//! It only listens on 127.0.0.1 and only runs the media commands.
use crate::plan::{plan, Action};
use poem::{
    get, handler,
    http::{header, HeaderMap, StatusCode},
    listener::TcpListener,
    post,
    web::{Data, Json},
    EndpointExt, IntoResponse, Response, Route, Server,
};
use serde_json::{json, Value};
use std::path::{Component, Path};

#[derive(serde::Deserialize)]
struct RunRequest {
    args: Vec<String>,
}

fn reply(status: StatusCode, body: Value) -> Response {
    Json(body).with_status(status).into_response()
}

fn fail(status: StatusCode, code: &str, message: String) -> Response {
    reply(status, json!({ "code": code, "message": message }))
}

/// Refuse other host names (DNS rebinding) and non JSON posts (cross site forms).
fn check(headers: &HeaderMap, port: u16) -> Result<(), Response> {
    let get = |name| headers.get(name).and_then(|v: &poem::http::HeaderValue| v.to_str().ok()).unwrap_or("");
    let host = get(header::HOST);
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return Err(fail(StatusCode::FORBIDDEN, "permission_denied", "bad host".into()));
    }
    if get(header::CONTENT_TYPE) != "application/json" {
        return Err(fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid_argument", "send application/json".into()));
    }
    Ok(())
}

/// A file named from the web stays in the folder gtr was started in.
fn local_file(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none() && !name.contains(['\\', ':'])
}

/// Plans a web request, allowing only media commands with local file names.
fn web_plan(args: &[String]) -> Result<Action, String> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    // Positions of file names among the plain (non option) arguments.
    let files: &[usize] = match cmd {
        "image" | "video" | "speak" => &[2],
        "model3d" | "edit" => &[1, 2],
        "transcribe" => &[1],
        _ => return Err("this command is only available in the terminal".into()),
    };
    let mut plain = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--model" => {
                it.next();
            }
            "--download-ok" => {}
            _ => plain.push(a),
        }
    }
    for &i in files {
        let name = plain.get(i).ok_or("missing file name")?;
        if !local_file(name) {
            return Err(format!("use a plain file name: {name}"));
        }
    }
    if cmd != "transcribe" {
        let out = files.last().map(|&i| plain[i]).filter(|o| Path::new(o.as_str()).exists());
        if let Some(out) = out {
            return Err(format!("{out} already exists"));
        }
    }
    plan(args)
}

fn run_action(action: Action) -> Result<String, String> {
    match action {
        Action::Edit { input, output, op } => crate::edit(&input, &output, op).map(|()| "done".into()),
        Action::Exec { program, args } => {
            let out = std::process::Command::new(&program)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .output()
                .map_err(|e| format!("cannot start {program}: {e}"))?;
            let tail = |b: &[u8]| {
                let s = String::from_utf8_lossy(b);
                let skip = s.chars().count().saturating_sub(4000);
                s.chars().skip(skip).collect::<String>()
            };
            if out.status.success() {
                Ok(tail(&out.stdout))
            } else {
                Err(format!("{program} failed: {}", tail(&out.stderr)))
            }
        }
        _ => Err("not available here".into()),
    }
}

#[handler]
fn index() -> poem::web::Html<&'static str> {
    poem::web::Html(include_str!("index.html"))
}

#[handler]
async fn doctor(headers: &HeaderMap, port: Data<&u16>) -> Response {
    if let Err(r) = check(headers, *port.0) {
        return r;
    }
    let items = tokio::task::spawn_blocking(crate::doctor).await.unwrap_or_default();
    reply(StatusCode::OK, json!({ "items": items }))
}

#[handler]
async fn run(headers: &HeaderMap, port: Data<&u16>, body: poem::Body) -> Response {
    if let Err(r) = check(headers, *port.0) {
        return r;
    }
    let bad = |m: String| fail(StatusCode::BAD_REQUEST, "invalid_argument", m);
    let Ok(bytes) = body.into_bytes_limit(64 * 1024).await else {
        return bad("body too large".into());
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return bad("not UTF-8".into());
    };
    let request: RunRequest = match rjson::secure::from_str_secure(text, &rjson::secure::Limits::default()) {
        Ok(r) => r,
        Err(e) => return bad(e.to_string()),
    };
    let action = match web_plan(&request.args) {
        Ok(a) => a,
        Err(e) => return bad(e),
    };
    match tokio::task::spawn_blocking(move || run_action(action)).await {
        Ok(Ok(message)) => reply(StatusCode::OK, json!({ "message": message })),
        Ok(Err(e)) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

pub fn serve(port: u16) -> Result<(), String> {
    let app = Route::new()
        .at("/", get(index))
        .at("/open_gtr.Gtr/Doctor", post(doctor))
        .at("/open_gtr.Gtr/Run", post(run))
        .data(port);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    println!("open http://127.0.0.1:{port}/  (Ctrl+C to stop)");
    runtime
        .block_on(Server::new(TcpListener::bind(("127.0.0.1", port))).run(app))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &[&str]) -> Result<Action, String> {
        web_plan(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn web_cannot_start_agents_or_leave_the_folder() {
        assert!(p(&["code"]).is_err());
        assert!(p(&["debug"]).is_err());
        assert!(p(&["goose", "run"]).is_err());
        assert!(p(&["edit", "/etc/passwd", "x.png"]).is_err());
        assert!(p(&["edit", "a.png", "../x.png"]).is_err());
        assert!(p(&["image", "a/b cat", "c.png", "--model", "m", "--download-ok"]).is_ok());
        assert!(p(&["image", "cat", "--model", "c.png", "/tmp/x.png", "--download-ok"]).is_err());
    }

    #[test]
    fn other_hosts_and_form_posts_are_refused() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8199".parse().unwrap());
        h.insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
        assert!(check(&h, 8199).is_err());
        h.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        assert!(check(&h, 8199).is_ok());
        h.insert(header::HOST, "evil.example:8199".parse().unwrap());
        assert!(check(&h, 8199).is_err());
    }
}
