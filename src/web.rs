//! Local web UI (Poem) with Connect style unary calls.
//! It only listens on 127.0.0.1 and only runs the media commands. To show it on a public site,
//! put a reverse proxy in front and set GTR_PUBLIC_HOSTS and GTR_LOGIN_EMAILS.
use crate::auth::Auth;
use crate::plan::{plan, Action};
use poem::web::Html;
use poem::{
    get, handler,
    http::{header, HeaderMap, StatusCode},
    listener::TcpListener,
    post,
    web::{Data, Json, Path as UrlPath},
    EndpointExt, IntoResponse, Response, Route, Server,
};
use serde_json::{json, Value};
use std::path::{Component, Path};
use std::sync::Arc;

struct Site {
    port: u16,
    public_hosts: Vec<String>,
    auth: Auth,
    admin: Auth,
    voices: crate::voice::Store,
}

fn value<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn host_ok(headers: &HeaderMap, site: &Site) -> bool {
    let host = value(headers, "host");
    host == format!("127.0.0.1:{}", site.port) || host == format!("localhost:{}", site.port) || site.public_hosts.iter().any(|h| h == host)
}

/// Right host and, when login is on, a valid session.
fn guard(headers: &HeaderMap, site: &Site, content_type: &str) -> Result<(), Response> {
    if !host_ok(headers, site) {
        return Err(fail(StatusCode::FORBIDDEN, "permission_denied", "bad host".into()));
    }
    if value(headers, "content-type") != content_type {
        return Err(fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid_argument", format!("send {content_type}")));
    }
    if site.auth.required() && !site.auth.logged_in(value(headers, "cookie")) {
        return Err(fail(StatusCode::UNAUTHORIZED, "unauthenticated", "log in first".into()));
    }
    Ok(())
}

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
fn index() -> poem::web::Html<String> {
    poem::web::Html(with_engines(include_str!("index.html")))
}

#[handler]
async fn doctor(headers: &HeaderMap, site: Data<&Arc<Site>>) -> Response {
    if let Err(r) = guard(headers, &site, "application/json") {
        return r;
    }
    let items = tokio::task::spawn_blocking(crate::doctor).await.unwrap_or_default();
    reply(StatusCode::OK, json!({ "items": items }))
}

#[handler]
async fn run(headers: &HeaderMap, site: Data<&Arc<Site>>, body: poem::Body) -> Response {
    if let Err(r) = guard(headers, &site, "application/json") {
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

const CONVERT_LIMIT: u64 = 2 << 30;

/// Converts an uploaded file, or a web address, and sends the result back.
/// Also from the owner's phone or tablet (guard: only the listed addresses can log in).
/// Over another host name, web addresses are refused: nobody there may make this PC fetch them.
#[handler]
async fn convert(headers: &HeaderMap, site: Data<&Arc<Site>>, body: poem::Body) -> Response {
    if let Err(r) = guard(headers, &site, "application/octet-stream") {
        return r;
    }
    let remote = site.public_hosts.iter().any(|h| h == value(headers, "host"));
    let bad = |m: String| fail(StatusCode::BAD_REQUEST, "invalid_argument", m);
    let from = value(headers, "x-from").to_ascii_lowercase();
    let to = value(headers, "x-to").to_string();
    let plain = |s: &str| (1..=5).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric());
    if !plain(&from) || !plain(&to) {
        return bad("bad file type".into());
    }
    if remote && from == "url" {
        return bad("web addresses can be converted only on the PC itself".into());
    }
    let number = |name, default| value(headers, name).parse().unwrap_or(default);
    let paper = value(headers, "x-paper");
    let options = crate::convert::Options {
        paper: if paper.is_empty() { "keep".into() } else { paper.into() },
        dpi: number("x-dpi", 150),
        page: number("x-page", 1),
    };
    let work = match crate::convert::Work::new() {
        Ok(w) => w,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
    };
    // Streamed to disk, since videos are large.
    let received = work.0.join(format!("input.{from}"));
    let saved = async {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut file = tokio::fs::File::create(&received).await?;
        let size = tokio::io::copy(&mut body.into_async_read().take(CONVERT_LIMIT + 1), &mut file).await?;
        file.flush().await?;
        Ok::<_, std::io::Error>(size)
    };
    match saved.await {
        Ok(size) if size <= CONVERT_LIMIT => {}
        Ok(_) => return bad("file too large (2GB)".into()),
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
    let name = to.clone();
    let done = tokio::task::spawn_blocking(move || {
        let source = if from == "url" {
            let url = std::fs::read_to_string(&received).map_err(|_| "bad address")?;
            let url = url.trim().to_string();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("enter an http or https address".to_string());
            }
            url
        } else {
            received.to_string_lossy().into_owned()
        };
        let made = crate::convert::convert(&source, &to, &options, &work.0)?;
        std::fs::read(made).map_err(|e| e.to_string())
    })
    .await;
    match done {
        Ok(Ok(data)) => data
            .with_content_type("application/octet-stream")
            .with_header("content-disposition", format!("attachment; filename=\"converted.{name}\""))
            .into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct LoginRequest {
    email: String,
    #[serde(default)]
    code: String,
}

fn send_code(headers: &HeaderMap, site: &Site, auth: &Auth, r: &LoginRequest) -> Response {
    if !host_ok(headers, site) || value(headers, "content-type") != "application/json" {
        return fail(StatusCode::FORBIDDEN, "permission_denied", "bad request".into());
    }
    match auth.request(&r.email) {
        Ok(Some((to, code))) => {
            // Sent in the background so the answer time does not tell which addresses exist.
            tokio::task::spawn_blocking(move || {
                if let Err(e) = crate::auth::send_mail(&to, &code) {
                    eprintln!("mail: {e}");
                }
            });
        }
        Ok(None) => {}
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
    }
    reply(StatusCode::OK, json!({ "message": "登録済みのアドレスなら送信しました。 / Sent, if the address is registered." }))
}

fn open_session(headers: &HeaderMap, site: &Site, auth: &Auth, r: &LoginRequest) -> Response {
    if !host_ok(headers, site) || value(headers, "content-type") != "application/json" {
        return fail(StatusCode::FORBIDDEN, "permission_denied", "bad request".into());
    }
    let Some(token) = auth.verify(&r.email, &r.code) else {
        return fail(StatusCode::UNAUTHORIZED, "unauthenticated", "コードが違うか期限切れです。 / Wrong or expired code.".into());
    };
    let secure = if site.public_hosts.is_empty() { "" } else { "; Secure" };
    let cookie = format!("{}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200{secure}", auth.cookie_name());
    reply(StatusCode::OK, json!({ "message": "ログインしました。 / Logged in." })).with_header("set-cookie", cookie).into_response()
}

/// Sends a one time password. The answer is the same for unknown addresses.
#[handler]
async fn request_code(headers: &HeaderMap, site: Data<&Arc<Site>>, Json(r): Json<LoginRequest>) -> Response {
    send_code(headers, &site, &site.auth, &r)
}

#[handler]
async fn verify_code(headers: &HeaderMap, site: Data<&Arc<Site>>, Json(r): Json<LoginRequest>) -> Response {
    open_session(headers, &site, &site.auth, &r)
}

/// Right host, right content type and an administrator session.
fn admin_guard(headers: &HeaderMap, site: &Site, content_type: &str) -> Result<(), Response> {
    if !host_ok(headers, site) || value(headers, "content-type") != content_type {
        return Err(fail(StatusCode::FORBIDDEN, "permission_denied", "bad request".into()));
    }
    if !site.admin.logged_in(value(headers, "cookie")) {
        return Err(fail(StatusCode::UNAUTHORIZED, "unauthenticated", "ログインしてください".into()));
    }
    Ok(())
}

#[handler]
async fn admin_request_code(headers: &HeaderMap, site: Data<&Arc<Site>>, Json(r): Json<LoginRequest>) -> Response {
    send_code(headers, &site, &site.admin, &r)
}

#[handler]
async fn admin_verify_code(headers: &HeaderMap, site: Data<&Arc<Site>>, Json(r): Json<LoginRequest>) -> Response {
    open_session(headers, &site, &site.admin, &r)
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct VoiceRequest {
    voice_id: String,
    name: String,
    consent: bool,
    text: String,
    index: usize,
}

#[handler]
async fn admin_voice(method: Data<&&'static str>, headers: &HeaderMap, site: Data<&Arc<Site>>, Json(r): Json<VoiceRequest>) -> Response {
    if let Err(response) = admin_guard(headers, &site, "application/json") {
        return response;
    }
    let (site, method) = (Arc::clone(*site), *method.0);
    let done = tokio::task::spawn_blocking(move || {
        let v = &site.voices;
        Ok::<_, String>(match method {
            "AdminVoices" => json!({ "voices": v.list() }),
            "AdminCreateVoice" => json!({ "id": v.create(&r.name, r.consent)? }),
            "AdminAddPhrase" => v.add_phrase(&r.voice_id, &r.text).map(|()| json!({}))?,
            "AdminDeleteVoice" => v.delete(&r.voice_id).map(|()| json!({}))?,
            "AdminSpeak" => {
                use base64::Engine;
                let program = std::env::var("GTR_VOICE_CMD").unwrap_or_default();
                json!({ "wav": base64::engine::general_purpose::STANDARD.encode(v.speak(&r.voice_id, r.index, &program)?) })
            }
            _ => return Err("no such method".into()),
        })
    })
    .await;
    match done {
        Ok(Ok(body)) => reply(StatusCode::OK, body),
        Ok(Err(e)) => fail(StatusCode::BAD_REQUEST, "invalid_argument", e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[handler]
async fn admin_upload(headers: &HeaderMap, site: Data<&Arc<Site>>, body: poem::Body) -> Response {
    if let Err(response) = admin_guard(headers, &site, "application/octet-stream") {
        return response;
    }
    let bad = |m: String| fail(StatusCode::BAD_REQUEST, "invalid_argument", m);
    let id = value(headers, "x-voice-id").to_string();
    let ext = value(headers, "x-ext").to_string();
    let number = value(headers, "x-index").parse().unwrap_or(0);
    let Ok(data) = body.into_bytes_limit(crate::voice::SAMPLE_LIMIT).await else {
        return bad("音声ファイルは20MBまでです".into());
    };
    match site.voices.add_sample(&id, number, &ext, &data) {
        Ok(()) => reply(StatusCode::OK, json!({})),
        Err(e) => bad(e),
    }
}

#[handler]
fn admin_page() -> Html<String> {
    Html(include_str!("admin.html").replace("<!--LOGO-->", include_str!("logo.html")))
}

/// Public read of maid-cafe.tokyo reference data, which is public there too. At most 4 at a time.
#[handler]
async fn maid_info(Json(request): Json<Value>) -> Response {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let Ok(_slot) = SLOTS.try_acquire() else {
        return fail(StatusCode::TOO_MANY_REQUESTS, "resource_exhausted", "busy, try again".into());
    };
    answer("MaidInfo".into(), request).await
}

/// Public search of the stocked news headlines: {"query": "..."}; empty gives the newest.
#[handler]
async fn news(Json(request): Json<Value>) -> Response {
    let query: String = request["query"].as_str().unwrap_or("").chars().take(100).collect();
    let items = tokio::task::spawn_blocking(move || {
        let file = std::path::Path::new(&crate::router::knowledge_file()).with_file_name("news.jsonl");
        let stock = std::fs::read_to_string(file).unwrap_or_default();
        let found: Vec<(String, String)> = if query.trim().is_empty() {
            stock
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter_map(|v| Some((v["url"].as_str()?.to_string(), v["text"].as_str()?.to_string())))
                .take(20)
                .collect()
        } else {
            crate::router::search(&query, &stock, 20)
        };
        found.into_iter().map(|(url, title)| serde_json::json!({"url": url, "title": title})).collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    Response::builder().content_type("application/json").body(serde_json::json!({ "items": items }).to_string())
}

/// Which model devices the router can reach right now: name, up or down, jobs running.
#[handler]
async fn devices_now() -> Response {
    let items = tokio::task::spawn_blocking(|| {
        let text = ureq::get("http://127.0.0.1:4609/health")
            .timeout(std::time::Duration::from_secs(6))
            .call()
            .ok()
            .and_then(|r| r.into_string().ok())
            .unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let f: Vec<&str> = line.split_whitespace().collect();
                let [_, _, state, busy, name] = f[..] else { return None };
                let busy: u32 = busy.strip_prefix("busy=")?.parse().ok()?;
                Some(serde_json::json!({"name": name, "up": state == "up", "busy": busy}))
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    Response::builder().content_type("application/json").body(serde_json::json!({ "items": items }).to_string())
}

/// The administrator page and its calls, for both the local UI and the public guide page.
fn admin_routes(app: Route) -> Route {
    let mut app = app
        .at("/admin", get(admin_page))
        .at("/open_gtr.Gtr/AdminRequestCode", post(admin_request_code))
        .at("/open_gtr.Gtr/AdminVerifyCode", post(admin_verify_code))
        .at("/open_gtr.Gtr/AdminUploadSample", post(admin_upload));
    for name in ["AdminVoices", "AdminCreateVoice", "AdminAddPhrase", "AdminDeleteVoice", "AdminSpeak"] {
        app = app.at(format!("/open_gtr.Gtr/{name}"), post(admin_voice.data(name)));
    }
    app
}

fn site(port: u16) -> Arc<Site> {
    let env = |name| std::env::var(name).unwrap_or_default();
    let public_hosts = env("GTR_PUBLIC_HOSTS").split(',').map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect();
    let voices = env("GTR_VOICE_DIR");
    let voices = crate::voice::Store(if voices.is_empty() { "voices".into() } else { voices.into() });
    Arc::new(Site { port, public_hosts, auth: Auth::new(&env("GTR_LOGIN_EMAILS")), admin: Auth::admin(&env("GTR_ADMIN_EMAILS")), voices })
}

const UPLOAD_LIMIT: u64 = 40 << 30;

/// Chat, translation and search for the logged in user of the page.
#[handler]
async fn assist(UrlPath(method): UrlPath<String>, headers: &HeaderMap, site: Data<&Arc<Site>>, Json(request): Json<Value>) -> Response {
    if let Err(r) = guard(headers, &site, "application/json") {
        return r;
    }
    if method == "CloudModels" {
        let models = tokio::task::spawn_blocking(crate::cloud::available).await.unwrap_or_default();
        return reply(StatusCode::OK, json!({ "models": models }));
    }
    if method == "Spec" {
        let (ram, vram) = tokio::task::spawn_blocking(crate::link::memory_totals).await.unwrap_or_default();
        return reply(StatusCode::OK, json!({ "ram_gib": ram, "vram_gib": vram }));
    }
    if method == "Diag" {
        let report = tokio::task::spawn_blocking(crate::tools::diagnose).await.unwrap_or_default();
        return reply(StatusCode::OK, json!({ "message": report }));
    }
    if method == "OpenCdImport" {
        return match open_cd_import() {
            Ok(message) => reply(StatusCode::OK, json!({ "message": message })),
            Err(e) => fail(StatusCode::SERVICE_UNAVAILABLE, "unavailable", e),
        };
    }
    if !matches!(method.as_str(), "Chat" | "Translate" | "Search" | "Research" | "MaidInfo") {
        return fail(StatusCode::NOT_FOUND, "not_found", "no such method".into());
    }
    answer(method, request).await
}

/// Starts Windows Media Player on this PC so the user can import an ordinary audio CD with
/// Windows' own function. Nothing here reads the disc or removes any protection.
fn open_cd_import() -> Result<&'static str, String> {
    if !cfg!(windows) {
        return Err("CD の取り込みは Windows 版だけです。/ CD import is available on Windows only.".into());
    }
    let root = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
    std::process::Command::new(Path::new(&root).join("Windows Media Player").join("wmplayer.exe"))
        .spawn()
        .map_err(|e| format!("Windows Media Player を起動できません / could not start Windows Media Player: {e}"))?;
    Ok("PC で Windows Media Player を開きました。/ Windows Media Player was opened on the PC.")
}

async fn answer(method: String, request: Value) -> Response {
    match tokio::task::spawn_blocking(move || crate::llm::handle(&method, &request)).await {
        Ok(Ok(body)) => reply(StatusCode::OK, body),
        Ok(Err((true, e))) => fail(StatusCode::BAD_REQUEST, "invalid_argument", e),
        Ok(Err((false, e))) => fail(StatusCode::SERVICE_UNAVAILABLE, "unavailable", e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// Saves an uploaded GGUF under ./models and registers it. The binary content type and the
/// custom header make browsers ask first, so other sites cannot post here.
#[handler]
async fn upload(headers: &HeaderMap, site: Data<&Arc<Site>>, body: poem::Body) -> Response {
    if let Err(r) = guard(headers, &site, "application/octet-stream") {
        return r;
    }
    let name = value(headers, "x-model-name").to_string();
    if !crate::llm::model_name_ok(&name) {
        return fail(StatusCode::BAD_REQUEST, "invalid_argument", "bad model name".into());
    }
    let saved = async {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::fs::create_dir_all("models").await?;
        let path = Path::new("models").join(format!("{}.gguf", name.replace(':', "_")));
        let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&path).await?;
        let mut reader = body.into_async_read().take(UPLOAD_LIMIT);
        tokio::io::copy(&mut reader, &mut file).await?;
        file.flush().await?;
        Ok::<_, std::io::Error>(path)
    };
    let path = match saved.await {
        Ok(p) => p,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    };
    match tokio::task::spawn_blocking(move || crate::llm::register(&name, &path)).await {
        Ok(Ok(())) => reply(StatusCode::OK, json!({ "message": "登録しました。 / Registered." })),
        Ok(Err(e)) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// The aruaru-llm compatible API. Only `gtr api` has it, and it is for programs on this PC:
/// never put a reverse proxy in front of it. (`gtr api`)
#[handler]
async fn llm(UrlPath(method): UrlPath<String>, headers: &HeaderMap, port: Data<&u16>, Json(mut request): Json<Value>) -> Response {
    let proxied = ["x-forwarded-for", "x-forwarded-host", "forwarded", "x-real-ip"].iter().any(|h| headers.contains_key(*h));
    if proxied {
        return fail(StatusCode::FORBIDDEN, "permission_denied", "local programs only".into());
    }
    if let Err(response) = check(headers, *port.0) {
        return response;
    }
    if let Some(fields) = request.as_object_mut() {
        fields.remove("model");
    }
    answer(method, request).await
}

fn start<E: poem::Endpoint + 'static>(app: E, port: u16) -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime
        .block_on(Server::new(TcpListener::bind(("127.0.0.1", port))).run(app))
        .map_err(|e| e.to_string())
}

#[handler]
fn healthz() -> &'static str {
    "ok"
}

pub fn serve_router(port: u16) -> Result<(), String> {
    start(crate::router::app()?, port)
}

pub fn serve_llm(port: u16) -> Result<(), String> {
    println!("LLM API on http://127.0.0.1:{port}/aruaru_llm.Llm/  (Ctrl+C to stop)");
    let app = Route::new()
        .at("/aruaru_llm.Llm/:method", post(llm))
        .at("/healthz", get(healthz))
        .data(port);
    start(app, port)
}

/// Both pages show the same comparison of the local engines.
fn with_engines(page: &str) -> String {
    page.replace("<!--LOGO-->", include_str!("logo.html")).replace("<!--ENGINES-->", include_str!("engines.html")).replace("<!--BRAIN-->", include_str!("brain.html")).replace("<!--CHANT-->", include_str!("chant.html")).replace("<!--MUSIC-->", include_str!("music.html")).replace("<!--CHAT-->", include_str!("chat.html")).replace("<!--REFS-->", include_str!("refs.html")).replace("<!--SEMI-->", include_str!("semi.html")).replace("<!--ATTACH-->", include_str!("attach.html")).replace("<!--VIDEO-->", include_str!("video.html"))
}

/// Opt in only, because it replaces a program on this PC. Uses mistral.rs's own updater.
fn update_engine() {
    if cfg!(windows) || std::env::var("GTR_ENGINE_AUTO_UPDATE").as_deref() != Ok("1") {
        return;
    }
    std::thread::spawn(|| match std::process::Command::new("mistralrs").arg("update").stdin(std::process::Stdio::null()).status() {
        Ok(status) if status.success() => println!("gtr: mistral.rs is up to date"),
        Ok(status) => eprintln!("gtr: mistralrs update failed ({status})"),
        Err(e) => eprintln!("gtr: cannot run mistralrs update: {e}"),
    });
}

#[handler]
fn guide() -> poem::web::Html<String> {
    poem::web::Html(with_engines(include_str!("guide.html")).replace("<!--PUBCHAT-->", include_str!("pubchat.html")))
}

const MANIFEST: &str = r##"{"name":"open-gtr","short_name":"open-gtr","start_url":"/","display":"standalone","background_color":"#020815","theme_color":"#020815","icons":[{"src":"/icon-192.png","sizes":"192x192","type":"image/png"},{"src":"/icon-512.png","sizes":"512x512","type":"image/png"}]}"##;

/// Network first, so a new page shows at once; the last copy is used when offline.
const SERVICE_WORKER: &str = "self.addEventListener('fetch',e=>{const u=new URL(e.request.url);if(e.request.method!=='GET'||u.origin!==location.origin)return;e.respondWith(fetch(e.request).then(r=>{if(r.ok){const c=r.clone();caches.open('gtr').then(k=>k.put(e.request,c));}return r;}).catch(()=>caches.match(e.request).then(r=>r||Response.error())));});";

#[handler]
fn manifest() -> impl IntoResponse {
    MANIFEST.with_content_type("application/manifest+json")
}

#[handler]
fn service_worker() -> impl IntoResponse {
    SERVICE_WORKER.with_content_type("text/javascript")
}

#[handler]
fn icon_small() -> impl IntoResponse {
    include_bytes!("../assets/icon-192.png").to_vec().with_content_type("image/png")
}

#[handler]
fn icon_large() -> impl IntoResponse {
    include_bytes!("../assets/icon-512.png").to_vec().with_content_type("image/png")
}

#[handler]
fn cad() -> poem::web::Html<String> {
    Html(with_engines(include_str!("cad.html")).replace("<!--GEO-->", include_str!("geo.html")))
}

#[handler]
fn crash() -> poem::web::Html<&'static str> {
    poem::web::Html(include_str!("crash.html"))
}

#[handler]
fn safety() -> poem::web::Html<String> {
    Html(include_str!("safety.html").replace("<!--REFS-->", include_str!("refs.html")))
}

macro_rules! chant {
    ($name:ident, $file:literal) => {
        #[handler]
        fn $name() -> Response {
            include_bytes!($file).to_vec().with_content_type("audio/mpeg").into_response()
        }
    };
}
chant!(chant_male, "../assets/voice-m.mp3");
chant!(chant_female, "../assets/voice-f.mp3");
chant!(newyear_male, "../assets/newyear-m.mp3");
chant!(newyear_female, "../assets/newyear-f.mp3");

fn page_routes() -> Route {
    Route::new()
        .at("/", get(guide))
        .at("/healthz", get(healthz))
        .at("/open_gtr.Gtr/MaidInfo", post(maid_info))
        .at("/open_gtr.Gtr/News", post(news))
        .at("/open_gtr.Gtr/Devices", post(devices_now))
        .at("/open_gtr.Chat/:method", post(crate::pubchat::call.data(crate::pubchat::shared())))
        .at("/cad", get(cad))
        .at("/crash", get(crash)).at("/safety", get(safety))
        .at("/chant-m.mp3", get(chant_male))
        .at("/chant-f.mp3", get(chant_female))
        .at("/newyear-m.mp3", get(newyear_male))
        .at("/newyear-f.mp3", get(newyear_female))
        .at("/manifest.webmanifest", get(manifest))
        .at("/sw.js", get(service_worker))
        .at("/icon-192.png", get(icon_small))
        .at("/icon-512.png", get(icon_large))
}

/// The public download guide. No forms, no model, no API, so it needs no login.
pub fn serve_page(port: u16) -> Result<(), String> {
    println!("guide page on http://127.0.0.1:{port}/  (Ctrl+C to stop)");
    start(admin_routes(page_routes()).data(site(port)), port)
}

pub fn serve(port: u16) -> Result<(), String> {
    let site = site(port);
    if !site.public_hosts.is_empty() && !site.auth.required() {
        return Err("set GTR_LOGIN_EMAILS before opening the page to other hosts".into());
    }
    let app = Route::new()
        .at("/", get(index))
        .at("/create", get(guide))
        .at("/cad", get(cad))
        .at("/crash", get(crash)).at("/safety", get(safety))
        .at("/chant-m.mp3", get(chant_male))
        .at("/chant-f.mp3", get(chant_female))
        .at("/newyear-m.mp3", get(newyear_male))
        .at("/newyear-f.mp3", get(newyear_female))
        .at("/open_gtr.Gtr/RequestCode", post(request_code))
        .at("/open_gtr.Gtr/VerifyCode", post(verify_code))
        .at("/open_gtr.Gtr/Doctor", post(doctor))
        .at("/open_gtr.Gtr/Run", post(run))
        .at("/open_gtr.Gtr/Upload", post(upload))
        .at("/open_gtr.Gtr/Convert", post(convert))
        .at("/open_gtr.Gtr/:method", post(assist));
    let app = admin_routes(app).data(site);
    update_engine();
    println!("open http://127.0.0.1:{port}/  (Ctrl+C to stop)");
    start(app, port)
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
