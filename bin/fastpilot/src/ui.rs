//! `fastpilot ui`: the local settings and device page (C1+C2), served by this binary.
//!
//! - Listens on 127.0.0.1 only, on a random port (`--port N` to pick one).
//! - The link printed at start carries a one-time code (valid 10 minutes). Opening it trades the
//!   code for a session cookie with a different random value (HttpOnly, SameSite=Strict) and
//!   redirects to the page without it; the code is then spent. The browser is opened through a
//!   local redirect file (owner-only), so the code never appears in another process' arguments.
//!   Every request needs that cookie, a `Host` of 127.0.0.1/localhost on this port (no DNS
//!   rebinding) and, when a browser sends one, our own `Origin`. Changes are POSTs with JSON from
//!   our own Origin only.
//! - E3 (v0.7): a session lasts until the browser closes, at most 12 hours. A browser the person
//!   chose to remember keeps a key in this page's localStorage (bound to this port; a cookie on
//!   127.0.0.1 is sent to every port) and trades it for a new session on its next visit; see
//!   `browsers.rs`. The port is kept, so a bookmark keeps working.
//! - Run it yourself, not through an agent: whoever holds the session can loosen the limits.
//! - Everything (HTML, CSS, JS, icons, fonts) is inside the binary: no CDN, works offline.
//! - Changes made here are the user's: they may loosen guard rails, and like every change they
//!   apply from the next run (running fastpilot processes keep the rails they started with).
//!   Secret values are never read or sent: only the names in `vars`.
//! - Live (C7a): running sessions and their steps from `~/.fastpilot/live` (see
//!   `fastpilot_core::live`), and the screen of web sessions on fastpilot's own Chrome as an MJPEG
//!   stream that exists only while the page shows it. The browser's DevTools address stays here.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use fastpilot_core::config::{self, Source};
use serde_json::{Value, json};

use crate::doctor;

type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;

pub struct Ui {
    /// The one-time code of the printed link, until it is used or expires.
    code: std::sync::Mutex<Option<(String, std::time::Instant)>>,
    /// Session cookies handed out (for the code, or for a remembered browser's key), each with
    /// when it was made and the remembered browser it belongs to.
    sessions: std::sync::Mutex<std::collections::HashMap<String, Session>>,
    port: u16,
}

#[derive(Clone)]
struct Session {
    at: std::time::Instant,
    /// Wall-clock start too: `Instant` does not count sleep on macOS (Security, #178 L3).
    wall: std::time::SystemTime,
    browser: Option<String>,
}

impl Session {
    fn fresh(&self) -> bool {
        self.at.elapsed() < SESSION_TTL && self.wall.elapsed().is_ok_and(|e| e < SESSION_TTL)
    }
}

/// How long the printed link works.
const CODE_TTL: std::time::Duration = std::time::Duration::from_secs(600);
/// How long a session cookie works, even with the browser left open (Security, E3).
const SESSION_TTL: std::time::Duration = std::time::Duration::from_secs(12 * 3600);

const USAGE: &str = "usage: fastpilot ui [--no-open] [--port N]

Opens the dashboard (Chat, Live, Schedules, Settings, Device, …) in your browser, on this computer only.
  --no-open   only print the link, without opening a browser
  --port N    use port N (1024-65535); default: a free port

The link works once, for 10 minutes. Start fastpilot ui yourself, not through an AI agent:
whoever opens that page can loosen the Limits.";

impl Ui {
    pub fn new(port: u16) -> Res<Self> {
        Ok(Self { code: std::sync::Mutex::new(Some((random_hex(32)?, std::time::Instant::now()))), sessions: Default::default(), port })
    }

    /// A new session cookie value (never the code, never a browser key).
    fn new_session(&self, browser: Option<String>) -> Res<String> {
        let token = random_hex(32)?;
        let mut all = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|_, s| s.fresh());
        all.insert(token.clone(), Session { at: std::time::Instant::now(), wall: std::time::SystemTime::now(), browser });
        Ok(token)
    }

    /// The session for a cookie value, if it is ours and not older than 12 hours.
    fn session(&self, token: &str) -> Option<(String, Session)> {
        let all = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().find(|(t, s)| same(t, token) && s.fresh()).map(|(t, s)| (t.clone(), s.clone()))
    }

    /// Sign out the sessions of forgotten browsers.
    fn drop_browsers(&self, ids: &[String]) {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, s| s.browser.as_ref().is_none_or(|b| !ids.contains(b)));
    }

    /// Forget all: every other session ends too, remembered or not (#178 L4).
    fn drop_all_but(&self, keep: &str) {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).retain(|t, _| t == keep);
    }

    fn bind(&self, token: &str, browser: &str) {
        if let Some(s) = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).get_mut(token) {
            s.browser = Some(browser.to_owned());
        }
    }

    /// E1: a new one-time link code (the old one stops working), for `fastpilot` typed again
    /// while this dashboard runs.
    fn renew_code(&self) -> Res<String> {
        let c = random_hex(32)?;
        *self.code.lock().unwrap_or_else(|e| e.into_inner()) = Some((c.clone(), std::time::Instant::now()));
        Ok(c)
    }

    fn code(&self) -> String {
        self.code.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(c, _)| c.clone()).unwrap_or_default()
    }

    /// Spend the code: true once, for the right code within its time.
    fn redeem(&self, given: &str) -> bool {
        let mut slot = self.code.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            Some((c, at)) if same(c, given) && at.elapsed() < CODE_TTL => {
                *slot = None;
                true
            }
            _ => false,
        }
    }
}

/// Settings the page shows and changes; nothing else can be written through it.
const KEYS: &[&str] = &[
    "model_replay",
    "model_explore",
    "allowed_domains",
    "confirm_actions",
    "block_actions",
    "allow_app_install",
    "allow_app_reset",
    "allow_physical_devices",
    "allow_device_settings",
    "allow_eval_script",
    "allow_takeover",
    "upload_dirs",
    "state_expire_days",
    "max_steps",
    "test_timeout",
    "vars",
];

/// Print a usage problem as plain text (not a Rust error value) and exit 2.
fn fail_args(why: &str) -> ! {
    eprintln!("fastpilot ui: {why}\n\n{USAGE}");
    std::process::exit(2);
}

/// Print why the page cannot start and exit 1.
fn fail(why: &str) -> ! {
    eprintln!("fastpilot ui: {why}");
    std::process::exit(1);
}

pub async fn ui(args: &[String]) -> Res<()> {
    let mut port: u16 = 0;
    let mut open = true;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" | "help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--no-open" => open = false,
            "--port" => {
                let Some(v) = it.next() else { fail_args("--port needs a number (1024-65535)") };
                port = v.parse::<u16>().ok().filter(|p| *p >= 1024).unwrap_or_else(|| fail_args(&format!("--port {v}: use a number from 1024 to 65535")));
            }
            other => fail_args(&format!("unknown option `{other}`")),
        }
    }
    // E6: work in the current app's folder (or this project folder, listed as a Repo app).
    crate::apps::enter(true);
    // E1/PW1: only what a person starts from here (a Chat turn, Run now, run on all platforms) gets
    // this dashboard's ask folder ([`person_env`]); a schedule or a terminal run has no one to ask
    // and never waits (Security PW1 L2: a positive marker, never inherited by everything).
    // v0.7.1 FC8: agents from before get their explicit skill list (General QA + what they had).
    for name in crate::control::migrate_skills() {
        tracing::info!(agent = %name, "skills: General QA plus the specialist skills it had");
    }
    // Security #208 L1: a key only this dashboard knows (owner-only file, new each start), so only
    // its own Chat can name the app whose passwords Chat's fastpilot uses.
    if let Ok(k) = random_hex(16)
        && crate::filestore::write_atomic(&crate::browsers::dir(), "app-key", k.as_bytes(), true).is_ok()
    {
        let _ = APP_KEY.set(k);
    }
    // E3: the port of the last start, so a bookmark keeps working; a free one if it is taken now.
    let saved = std::fs::read_to_string(crate::browsers::dir().join("port")).ok().and_then(|p| p.trim().parse::<u16>().ok()).filter(|p| *p >= 1024);
    let mut moved = None;
    if port == 0
        && let Some(p) = saved
    {
        match tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
            Ok(l) => {
                drop(l);
                port = p;
            }
            Err(_) => moved = Some(p),
        }
    }
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            fail(&format!("port {port} is already in use (another fastpilot ui?): pick another one with --port, or leave --port out to get a free one"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            fail(&format!("port {port} is not allowed for this user: pick 1024 to 65535, or leave --port out"))
        }
        Err(e) => fail(&format!("cannot open 127.0.0.1:{port}: {e}")),
    };
    let port = listener.local_addr()?.port();
    if moved.is_none() {
        save_port(port);
    }
    let state = Arc::new(Ui::new(port)?);
    let url = format!("http://127.0.0.1:{port}/?code={}", state.code());
    // E1: `fastpilot` typed again finds this dashboard (and only its own user's) through the
    // pidfile, and asks it for a fresh link with SIGUSR1.
    // The handler exists before the pidfile names us: SIGUSR1's default action would end the
    // dashboard (Security, #198 L1).
    #[cfg(unix)]
    {
        let st = state.clone();
        let sig = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined1());
        tokio::spawn(async move {
            let Ok(mut sig) = sig else { return };
            while sig.recv().await.is_some() {
                if let Ok(c) = st.renew_code() {
                    crate::one::hand_out(&format!("http://127.0.0.1:{}/?code={c}", st.port));
                }
            }
        });
    }
    crate::one::announce(port);
    // Whoever started us may stop reading stdout after the link (a script, a test): a closed pipe
    // must not take the server down, so nothing here panics on a failed write.
    let say = |text: &str| {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}").and_then(|()| out.flush());
    };
    if open {
        match open_browser(&url) {
            Ok(()) => say(&format!("fastpilot ui: opened in your browser. If it did not open, use this link (once, within 10 minutes):\n{url}")),
            Err(e) => say(&format!("fastpilot ui: could not open a browser ({e}); open this link (once, within 10 minutes):\n{url}")),
        }
    } else {
        say(&url);
        say("fastpilot ui: open the link above once, within 10 minutes (only this computer can).");
    }
    if let Some(p) = moved {
        // Whatever holds the bookmark's address could read the keys a remembered browser keeps
        // there, so they stop working (#178 L2).
        let forgotten = crate::browsers::forget(None).map(|g| g.len()).unwrap_or(0);
        say(&format!("fastpilot ui: port {p} is in use (another fastpilot ui?), so this one is on {port} for now; bookmarks of {p} open the other one."));
        if forgotten > 0 {
            say(&format!("fastpilot ui: for safety, the {forgotten} remembered browser{} must sign in again with the link above: the program on port {p} could read their keys.", if forgotten == 1 { "" } else { "s" }));
        }
    }
    say("Ctrl-C stops it.");
    tokio::spawn(keep_takeovers());
    // PW1: the passwords runs ask for (saved only after the page took them, 3 tries).
    tokio::spawn(crate::asks_api::watch());
    axum::serve(listener, router(state)).await?;
    Ok(())
}

/// Keep the port for the next start (`~/.fastpilot/ui/port`, owner-only folder).
fn save_port(port: u16) {
    let d = crate::browsers::dir();
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    if b.create(&d).is_ok() {
        let _ = std::fs::write(d.join("port"), format!("{port}\n"));
    }
}

pub fn router(state: Arc<Ui>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .route("/api/settings", get(settings).post(change))
        .route("/api/browsers", get(browsers_api).post(browsers_change))
        .route("/api/doctor", get(doctor_api))
        .route("/api/fix", get(crate::fix::api_state).post(crate::fix::api_change))
        .route("/api/ios/setup", get(crate::iphone::api_state).post(crate::iphone::api_change))
        .route("/api/ios/apps", get(crate::iphone::api_apps))
        .route("/api/integrations", get(integrations_api))
        .route("/api/apps", get(apps_list).post(apps_change))
        .route("/api/secrets", get(secrets_list).post(secrets_change))
        .route("/api/map", get(map_api).post(map_change))
        .route("/api/run-all", get(run_all_info).post(run_all_start))
        .route("/api/map/thumb", get(map_thumb))
        .route("/api/jira", get(crate::jira_api::state).post(crate::jira_api::change))
        .route("/oauth/atlassian/callback", get(crate::jira_api::callback))
        .route("/api/live", get(live_api))
        .route("/api/live/frames", get(frames))
        .route("/api/live/control", post(control_api))
        .route("/api/live/limit", post(live_limit))
        .route("/api/schedules", get(schedules_api).post(schedules_change))
        .route("/api/schedules/report", get(schedule_report))
        .route("/api/chat", get(chat_api).post(chat_send))
        .route("/api/chat/decide", post(chat_decide))
        .route("/api/chat/run", post(chat_run))
        .route("/api/chat/undo", post(chat_undo))
        .route("/api/codes", get(codes_list).post(codes_answer))
        .route("/api/asks", get(crate::asks_api::list).post(crate::asks_api::change))
        .route("/api/chats", get(chats_api))
        .route("/api/claude/signin", post(claude_signin))
        .route("/api/agents", get(agents_api).post(agents_change))
        .route("/api/skills", get(skills_api))
        .route("/api/agent-skills", get(agent_skills_api).post(agent_skills_change))
        .route("/api/provider", get(provider_api).post(provider_change))
        .route("/api/providers", get(providers_api).post(providers_change))
        .route("/api/agent-model", get(agent_model_api).post(agent_model_change))
        .route("/api/history", get(crate::history_api::list).post(crate::history_api::change))
        .route("/api/removed", get(removed_list).post(removed_restore))
        .route("/api/undo", post(undo_api))
        .route("/api/report", get(report_file).post(report_make))
        .route("/api/history/report", get(crate::history_api::report))
        .route("/api/history/chat", get(crate::history_api::conversation))
        .route("/api/memory", get(crate::memory_api::list).post(crate::memory_api::change))
        .route("/api/notes", get(crate::memory_api::notes_list).post(crate::memory_api::notes_change))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Security #208 L1: this dashboard's app key (see `apps::scope_named`).
pub static APP_KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn random_hex(bytes: usize) -> Res<String> {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Open `url` in the default browser through an owner-only redirect file, so the link (and its
/// code) is not in the opener's arguments, where other processes could read it.
pub(crate) fn open_browser(url: &str) -> Res<()> {
    let dir = std::env::temp_dir().join(format!("fastpilot-ui-{}", random_hex(8)?));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&dir)?;
    let file = dir.join("open.html");
    {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&file)?;
        write!(f, r#"<!doctype html><meta charset="utf-8"><meta name="referrer" content="no-referrer"><meta http-equiv="refresh" content="0;url={url}"><title>fastpilot</title>"#)?;
    }
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let spawned = std::process::Command::new(opener).arg(&file).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    // The browser reads it right away; the code in it works once anyway.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        let _ = std::fs::remove_dir_all(dir);
    });
    spawned.map(|_| ()).map_err(|e| format!("{opener}: {e}").into())
}

/// Same length and bytes, without an early exit on the first difference.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn cookie_name(port: u16) -> String {
    format!("fp_ui_{port}")
}

fn refuse(status: StatusCode, why: &str) -> Response {
    let mut r = (status, format!("fastpilot ui: {why}\n")).into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    r
}

/// Host, Origin, token / cookie and, for changes, JSON from our own page.
async fn guard(State(ui): State<Arc<Ui>>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let ours = [format!("127.0.0.1:{}", ui.port), format!("localhost:{}", ui.port)];
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if !ours.iter().any(|o| o == host) {
        return refuse(StatusCode::MISDIRECTED_REQUEST, "wrong host: open the 127.0.0.1 link that `fastpilot` printed");
    }
    // localhost is another origin with its own localStorage, and [::1] is not ours (#178 L1): the
    // page moves to 127.0.0.1, and a key is never traded or handed out under localhost.
    if host != ours[0] {
        if req.method() == Method::GET && req.uri().path() == "/" {
            let to = format!("http://{}{}", ours[0], req.uri().path_and_query().map(|p| p.as_str()).unwrap_or("/"));
            return Response::builder().status(StatusCode::SEE_OTHER).header(header::LOCATION, to).body(Body::empty()).unwrap_or_default();
        }
        if req.uri().path() == "/api/unlock" {
            return refuse(StatusCode::MISDIRECTED_REQUEST, "open the dashboard at its 127.0.0.1 address");
        }
    }
    let origin = headers.get(header::ORIGIN).and_then(|h| h.to_str().ok());
    if let Some(o) = origin
        && !ours.iter().any(|h| o == format!("http://{h}"))
    {
        return refuse(StatusCode::FORBIDDEN, "requests from other sites are refused");
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let json = headers.get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).is_some_and(|c| c.starts_with("application/json"));
        if origin.is_none() || !json {
            return refuse(StatusCode::FORBIDDEN, "changes are only accepted from the fastpilot ui page");
        }
    }
    // E5: the browser back from Atlassian's sign-in. Its `code` is Atlassian's, not the dashboard's
    // access code, and a cross-site return carries no SameSite=Strict cookie: the single-use
    // `state` this dashboard handed out is checked by the handler instead.
    if req.method() == Method::GET && req.uri().path() == "/oauth/atlassian/callback" {
        let mut r = next.run(req).await;
        harden(&mut r);
        return r;
    }
    let code = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("code="))).map(str::to_owned);
    let current = cookie(headers, &cookie_name(ui.port)).and_then(|c| ui.session(&c));
    let cookie_ok = current.is_some();
    if let Some(code) = code {
        if req.method() != Method::GET || req.uri().path() != "/" {
            return refuse(StatusCode::UNAUTHORIZED, "the access code only opens the page");
        }
        if !ui.redeem(&code) {
            if cookie_ok {
                // Already in: an old link (reload, history) just goes to the page.
                return Response::builder().status(StatusCode::SEE_OTHER).header(header::LOCATION, "/").body(Body::empty()).unwrap_or_default();
            }
            return refuse(
                StatusCode::UNAUTHORIZED,
                "this link was already used or has expired (it works once, for 10 minutes). Run `fastpilot ui` again for a new link.",
            );
        }
        // Trade the code for a session cookie, and drop it from the address bar. E2: open on the
        // Chat of the app in use.
        let mut r = Response::builder().status(StatusCode::SEE_OTHER).header(header::LOCATION, start_page()).body(Body::empty()).unwrap_or_default();
        set_session(&ui, &mut r, None);
        return r;
    }
    if !cookie_ok {
        let path = req.uri().path().to_owned();
        // E3: a remembered browser trades its key (localStorage) for a session.
        if req.method() == Method::POST && path == "/api/unlock" {
            let body = axum::body::to_bytes(req.into_body(), 4096).await.unwrap_or_default();
            let key = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["key"].as_str().map(str::to_owned)).unwrap_or_default();
            let mut r = match crate::browsers::unlock(&key) {
                Some(b) => {
                    let mut r = axum::Json(json!({ "ok": true, "until_ms": b.until_ms() })).into_response();
                    set_session(&ui, &mut r, Some(b.id));
                    r
                }
                None => (StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "this browser is not remembered (forgotten, or its 30 days ended)" }))).into_response(),
            };
            harden(&mut r);
            return r;
        }
        // The page that tries that, or says how to sign in; and only what it needs to look right.
        if req.method() == Method::GET {
            if path == "/" {
                let mut r = (StatusCode::UNAUTHORIZED, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], include_str!("../ui/unlock.html")).into_response();
                harden(&mut r);
                return r;
            }
            if path == "/assets/unlock.js" || path == "/assets/app.css" || path == "/assets/logo.svg" || path.starts_with("/assets/fonts/") {
                let mut r = next.run(req).await;
                harden(&mut r);
                return r;
            }
        }
        return refuse(StatusCode::UNAUTHORIZED, "open the link that `fastpilot` printed (it holds a one-time access code)");
    }
    let mut r = next.run(req).await;
    harden(&mut r);
    r
}

/// A new session cookie on `r`: HttpOnly, SameSite=Strict, ended with the browser (and after 12
/// hours by the server).
fn set_session(ui: &Ui, r: &mut Response, browser: Option<String>) {
    if let Ok(token) = ui.new_session(browser)
        && let Ok(v) = HeaderValue::from_str(&format!("{}={token}; HttpOnly; SameSite=Strict; Path=/", cookie_name(ui.port)))
    {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
}

fn harden(r: &mut Response) {
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    // A route with its own, stricter policy (a sandboxed run report) keeps it.
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'; img-src 'self' data: blob:; style-src 'self'; script-src 'self'; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
        );
    }
}

// ---- remembered browsers (E3) --------------------------------------------------------------

fn current_session(ui: &Ui, headers: &HeaderMap) -> Option<(String, Session)> {
    cookie(headers, &cookie_name(ui.port)).and_then(|c| ui.session(&c))
}

/// The remembered browsers (never a key or hash), and which one this is.
async fn browsers_api(State(ui): State<Arc<Ui>>, headers: HeaderMap) -> Response {
    let here = current_session(&ui, &headers).and_then(|(_, s)| s.browser);
    let list: Vec<Value> = crate::browsers::list()
        .iter()
        .map(|b| json!({ "id": b.id, "label": b.label, "created_ms": b.created_ms, "last_ms": b.last_ms, "until_ms": b.until_ms(), "current": here.as_deref() == Some(b.id.as_str()) }))
        .collect();
    let here = here.filter(|h| list.iter().any(|b| b["id"] == h.as_str()));
    axum::Json(json!({ "browsers": list, "current": here, "port": ui.port })).into_response()
}

/// `{action: remember}` (the key is returned once, for this browser's localStorage), `{action:
/// forget, id}`, `{action: forget_all}`.
async fn browsers_change(State(ui): State<Arc<Ui>>, headers: HeaderMap, axum::Json(body): axum::Json<Value>) -> Response {
    let Some((token, session)) = current_session(&ui, &headers) else {
        return refuse(StatusCode::UNAUTHORIZED, "sign in first");
    };
    let result: Result<Value, String> = match body["action"].as_str().unwrap_or("") {
        "remember" => (|| {
            // The key lives in the page's localStorage: only ever under http://127.0.0.1:<port>,
            // the address this dashboard owns (#178 L1).
            if headers.get(header::HOST).and_then(|h| h.to_str().ok()) != Some(format!("127.0.0.1:{}", ui.port).as_str()) {
                return Err(format!("open the dashboard at http://127.0.0.1:{} to remember this browser", ui.port));
            }
            if let Some(b) = session.browser.as_deref().and_then(|id| crate::browsers::list().into_iter().find(|b| b.id == id)) {
                return Ok(json!({ "id": b.id, "label": b.label, "until_ms": b.until_ms(), "already": true }));
            }
            let key = random_hex(32).map_err(|e| e.to_string())?;
            let id = random_hex(4).map_err(|e| e.to_string())?;
            let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
            let b = crate::browsers::remember(&key, &crate::browsers::label(ua), &id)?;
            ui.bind(&token, &b.id);
            Ok(json!({ "id": b.id, "label": b.label, "until_ms": b.until_ms(), "key": key }))
        })(),
        "forget" => {
            let id = body["id"].as_str().unwrap_or("");
            crate::browsers::forget(Some(id)).map(|gone| {
                ui.drop_browsers(&gone);
                json!({ "forgotten": gone.len(), "signed_out": session.browser.as_deref() == Some(id) && !gone.is_empty() })
            })
        }
        "forget_all" => crate::browsers::forget(None).map(|gone| {
            ui.drop_browsers(&gone);
            ui.drop_all_but(&token);
            json!({ "forgotten": gone.len(), "signed_out": session.browser.as_ref().is_some_and(|b| gone.contains(b)) })
        }),
        _ => Err("unknown action".into()),
    };
    match result {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::BAD_REQUEST, &e),
    }
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == name).then(|| v.to_owned())
    })
}

// ---- Model AI: OpenAI-compatible provider (B2) --------------------------------------------

/// The `provider` settings as the file has them now (this process pinned them at start), the
/// presets, and whether a key is stored; never the key.
async fn provider_api() -> Response {
    let file = |k: &str| match config::current(k) {
        Source::File(v) | Source::Env(v) => Some(v),
        Source::Default => None,
    };
    let name = file("provider").unwrap_or_else(|| "claude".into());
    let presets: Vec<Value> = config::PROVIDERS.iter().map(|(p, url)| json!({ "name": p, "base_url": url })).collect();
    let env = |k: &str| std::env::var(k).is_ok_and(|v| !v.is_empty());
    let key = (name != "claude").then(|| {
        json!({ "has": crate::keystore::has(&name), "where": crate::keystore::backend().describe(), "origin": crate::keystore::origin(&name) })
    });
    axum::Json(json!({
        "provider": name,
        "base_url": file("provider_base_url"),
        "model": file("provider_model"),
        "presets": presets,
        "key": key,
        "env": { "provider": env("FASTPILOT_PROVIDER") || env("FASTPILOT_PROVIDER_BASE_URL") || env("FASTPILOT_PROVIDER_MODEL"), "key": env("FASTPILOT_PROVIDER_API_KEY") },
    }))
    .into_response()
}

/// `{action: save, provider, base_url, model, key?}`, `{action: delete-key}`, `{action: test}`.
/// The key arrives only in this POST body and is handed to the key store, never echoed.
async fn provider_change(axum::Json(body): axum::Json<Value>) -> Response {
    let text = |k: &str| body[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let current = || match config::current("provider") {
        Source::File(v) | Source::Env(v) => v,
        Source::Default => "claude".into(),
    };
    let result: Result<Value, String> = match body["action"].as_str().unwrap_or("") {
        "save" => (|| {
            if let Err(e) = config::check() {
                return Err(format!("the settings file is damaged; fix it first: {e}"));
            }
            for k in ["FASTPILOT_PROVIDER", "FASTPILOT_PROVIDER_BASE_URL", "FASTPILOT_PROVIDER_MODEL"] {
                if std::env::var(k).is_ok_and(|v| !v.is_empty()) {
                    return Err(format!("{k} is set in the environment, which wins over the settings file: change it there"));
                }
            }
            let name = text("provider").unwrap_or_else(|| "claude".into());
            let preset = config::PROVIDERS.iter().find(|(p, _)| *p == name).ok_or("unknown provider")?;
            if name == "claude" {
                for k in ["provider", "provider_base_url", "provider_model"] {
                    config::write(k, None)?;
                }
                return Ok(json!({ "message": "Tests run with Claude Code again." }));
            }
            let (url, model) = (text("base_url"), text("model"));
            // Hosted presets talk to their own server only; a preset's own URL is stored as "unset",
            // so switching provider never leaves the previous server behind.
            let hosted = matches!(name.as_str(), "openai" | "openrouter" | "groq");
            let url = if hosted || url.as_deref().map(config::origin) == Some(preset.1.and_then(config::origin)) { None } else { url };
            if url.is_none() && preset.1.is_none() {
                return Err("enter the Base URL of the custom provider".into());
            }
            let model = model.ok_or("enter the model id, for example gpt-4.1-mini or llama3.1")?;
            // Values are checked by the settings themselves (https, no credentials, model id).
            config::write("provider_base_url", url.as_deref())?;
            config::write("provider_model", Some(&model))?;
            config::write("provider", Some(&name))?;
            let mut message = format!("Saved: {name} · {model}.");
            if let Some(key) = text("key") {
                let place = crate::keystore::set(&name, &key)?;
                message.push_str(&format!(" The API key is saved in {place}."));
            } else if crate::keystore::has(&name) {
                // A key saved for another server is not sent here (the run says so); say it now.
                let now = url.as_deref().or(preset.1).and_then(config::origin);
                if let Some(saved) = crate::keystore::origin(&name).filter(|o| Some(o) != now.as_ref()) {
                    message.push_str(&format!(" The {name} API key was saved for {saved}, not this server: enter the API key again."));
                }
            }
            Ok(json!({ "message": message }))
        })(),
        "delete-key" => {
            let name = current();
            crate::keystore::delete(&name).map(|()| json!({ "message": format!("The {name} API key was deleted.") }))
        }
        // A new process: it reads the settings as saved now (this one pinned them at start).
        "test" => match std::env::current_exe() {
            Ok(exe) => {
                let out = tokio::process::Command::new(exe).args(["config", "test-provider"]).stdin(std::process::Stdio::null()).kill_on_drop(true).output();
                match tokio::time::timeout(std::time::Duration::from_secs(90), out).await {
                    Ok(Ok(o)) => {
                        let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().to_owned();
                        if o.status.success() { Ok(json!({ "message": said })) } else { Err(said) }
                    }
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err("the provider did not answer within 90 seconds".into()),
                }
            }
            Err(e) => Err(e.to_string()),
        },
        _ => Err("unknown command".into()),
    };
    match result {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

// ---- E8 + E6 (v0.7.2): providers and models per agent -------------------------------------

/// An error as the Model tab and Settings › AI model show it: the T8 sentence and its code.
fn said_no(f: &crate::control::Fail) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(json!({ "error": f.msg, "code": f.code }))).into_response()
}

/// Settings › AI model and the picker: the connected providers (never a key), the Add list and the
/// default models. No network call except looking for Ollama on this Mac (≤ 0.5 s).
async fn providers_api() -> Response {
    let rows = crate::models::rows().await;
    axum::Json(json!({
        "providers": rows.iter().map(crate::models::row_json).collect::<Vec<_>>(),
        "addable": crate::models::addable(),
        "defaults": { "replay": crate::models::choice_json(&crate::models::default_choice(crate::models::Role::Replay)), "explore": crate::models::choice_json(&crate::models::default_choice(crate::models::Role::Explore)) },
        "keys_kept_in": crate::keystore::backend().describe(),
    }))
    .into_response()
}

/// `{action: add|edit, provider, key?, base_url?, model_id?}`, `{action: remove, provider}`,
/// `{action: refresh, provider?}`. The key arrives only in this body, goes to the key store tied to
/// the provider's own address, and is never sent back.
async fn providers_change(axum::Json(body): axum::Json<Value>) -> Response {
    use crate::models;
    let text = |k: &str| body[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let provider = text("provider").unwrap_or_default();
    let row_of = |rows: &[models::Row], id: &str| rows.iter().find(|r| r.id == models::canonical(id)).map(models::row_json);
    match body["action"].as_str().unwrap_or("") {
        a @ ("add" | "edit") => {
            if a == "edit" && models::entry(&provider).is_none() && models::canonical(&provider) != "ollama" {
                return said_no(&models::not_connected(&provider, crate::control::Surface::Cli));
            }
            match models::add(&provider, text("base_url").as_deref(), text("key"), text("model_id").as_deref()).await {
                Ok(added) => {
                    let rows = models::rows().await;
                    let note = added.lines.iter().find(|l| l.starts_with("Chat and tests that use")).cloned();
                    axum::Json(json!({ "message": added.done.line, "note": note, "lines": added.lines, "undo": added.done.undo, "provider": row_of(&rows, &provider) })).into_response()
                }
                // G7 (design parity): the dashboard has no command to run again; the key is pasted.
                Err(f) if f.code == "key_not_accepted" => said_no(&crate::control::fail(f.code, f.msg.replace("Check it and run the command again.", "Check it and paste it again."))),
                Err(f) => said_no(&f),
            }
        }
        "remove" => match models::remove(&provider) {
            Ok((line, lines, agents)) => axum::Json(json!({ "message": line, "lines": lines, "agents": agents })).into_response(),
            Err(f) => said_no(&f),
        },
        "refresh" => {
            let which = text("provider");
            match models::refresh(which.as_deref()).await {
                Ok(results) => {
                    let rows = models::rows().await;
                    let said: Vec<(bool, &'static str, String)> = results.iter().map(|(id, r)| models::refresh_line(id, r, crate::control::Surface::Cli)).collect();
                    match (which, said.as_slice()) {
                        (Some(_), [(false, code, msg)]) => said_no(&crate::control::fail(code, msg.clone())),
                        (Some(p), [(true, _, msg)]) => axum::Json(json!({ "message": msg, "provider": row_of(&rows, &p) })).into_response(),
                        _ => axum::Json(json!({ "messages": said.iter().map(|x| &x.2).collect::<Vec<_>>(), "providers": rows.iter().map(models::row_json).collect::<Vec<_>>() })).into_response(),
                    }
                }
                Err(f) => said_no(&f),
            }
        }
        _ => said_no(&crate::control::fail("usage", "Unknown action")),
    }
}

/// The Model tab (`?agent=ID`) or, without an agent, the default models in Settings.
async fn agent_model_api(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    use crate::models::{self, Role};
    let agent = match q.get("agent").filter(|a| !a.is_empty()) {
        Some(id) => match crate::control::resolve_agent(id) {
            Ok(a) => Some(a),
            Err(f) => return said_no(&f),
        },
        None => None,
    };
    let defaults = json!({ "replay": models::choice_json(&models::default_choice(Role::Replay)), "explore": models::choice_json(&models::default_choice(Role::Explore)) });
    axum::Json(json!({
        "agent": agent.as_ref().map(|a| a.id.clone()),
        "name": agent.as_ref().map(|a| a.name.clone()),
        "replay": models::role_json(agent.as_ref(), Role::Replay),
        "explore": models::role_json(agent.as_ref(), Role::Explore),
        "defaults": defaults,
    }))
    .into_response()
}

/// `{agent, replay?, explore?}` or `{default: true, replay?, explore?}`: a model is what the CLI
/// takes ("haiku", "openrouter:deepseek/x", "default"). Applies at once, with Undo.
async fn agent_model_change(axum::Json(body): axum::Json<Value>) -> Response {
    let text = |k: &str| body[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let (replay, explore, agent, default) = (text("replay"), text("explore"), text("agent"), body["default"] == true);
    let r = tokio::task::spawn_blocking(move || match (agent, default) {
        (Some(_), true) => Err(crate::control::fail("default_with_agent", "--default changes every agent’s default. Leave the agent name out, or leave --default out. Nothing changed.")),
        (Some(a), false) => crate::models::change_agent(&a, replay.as_deref(), explore.as_deref(), crate::control::Surface::Cli),
        (None, _) => crate::models::change_default(replay.as_deref(), explore.as_deref(), crate::control::Surface::Cli),
    })
    .await
    .unwrap_or_else(|e| Err(crate::control::fail("failed", e.to_string())));
    match r {
        Ok(c) => axum::Json(json!({ "message": c.done.line, "lines": c.lines, "undo": c.done.undo })).into_response(),
        Err(f) => said_no(&f),
    }
}

// ---- E9: reports of a run -----------------------------------------------------------------

/// `?id=<History id>&kind=html|md[&download=1]`: the report fastpilot made for that run, only from
/// its own folder. The page is served with a policy that allows nothing but its inlined images.
async fn report_file(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let id = q.get("id").map(String::as_str).unwrap_or("");
    let kind = if q.get("kind").map(String::as_str) == Some("md") { "md" } else { "html" };
    let Some(path) = crate::reports::file(id, kind) else { return refuse(StatusCode::NOT_FOUND, "There is no report of this run yet. Make one first.") };
    let Ok(body) = std::fs::read(&path) else { return refuse(StatusCode::NOT_FOUND, "The report could not be read.") };
    let ty = if kind == "md" { "text/markdown; charset=utf-8" } else { "text/html; charset=utf-8" };
    let mut r = ([(header::CONTENT_TYPE, ty)], body).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; img-src data:; style-src 'unsafe-inline'; sandbox"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if q.contains_key("download") {
        let name = if kind == "md" { "attachment; filename=\"fastpilot-report.md\"" } else { "attachment; filename=\"fastpilot-report.html\"" };
        h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static(name));
    }
    r
}

/// `{id?}`: make (or make again) the report of a run; the newest run without an id.
async fn report_make(axum::Json(body): axum::Json<Value>) -> Response {
    let id = body["id"].as_str().map(str::to_owned);
    match tokio::task::spawn_blocking(move || crate::reports::make(id.as_deref(), crate::control::Surface::Mcp)).await {
        Ok(Ok(made)) => axum::Json(json!({ "message": made.line, "id": made.id, "note": crate::reports::NOTE })).into_response(),
        Ok(Err(f)) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &f.msg),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ---- Chat (C4) ----------------------------------------------------------------------------

/// `?agent=ID&chat=ID`: that chat of the agent (no chat: the agent's latest; none: an empty one).
async fn chat_api(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let agent = q.get("agent").cloned().unwrap_or_else(|| crate::agents::DEFAULT.into());
    axum::Json(crate::chat::state(&agent, q.get("chat").map(String::as_str))).into_response()
}

/// v0.7.1 FC4: `?agent=ID`: the agent's chats for the sidebar, newest first.
async fn chats_api(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let agent = q.get("agent").cloned().unwrap_or_else(|| crate::agents::DEFAULT.into());
    axum::Json(json!({ "agent": agent, "chats": crate::chat::chats(&agent) })).into_response()
}

/// FC4 first minutes, "Sign in to Claude": Claude Code's own sign-in. On a Mac a Terminal window
/// opens running `claude` (it asks to log in on its first start); elsewhere the page shows the
/// command. A fixed command: nothing from the page or the request goes into it.
async fn claude_signin() -> Response {
    let bin = crate::run::claude_bin();
    let quoted = format!("'{}'", bin.replace('\'', "'\\''"));
    if cfg!(target_os = "macos") {
        let script = format!("tell application \"Terminal\" to do script \"{}\"", quoted.replace('\\', "\\\\").replace('"', "\\\""));
        let opened = std::process::Command::new("osascript").args(["-e", &script, "-e", "tell application \"Terminal\" to activate"]).status().is_ok_and(|s| s.success());
        if opened {
            return axum::Json(json!({ "opened": true, "message": "Terminal opened with Claude Code. Sign in there, then come back here." })).into_response();
        }
    }
    axum::Json(json!({ "opened": false, "message": format!("Open Terminal and run {bin}, sign in there, then come back here.") })).into_response()
}

fn agent_of(body: &Value) -> String {
    body["agent"].as_str().filter(|a| !a.is_empty()).unwrap_or(crate::agents::DEFAULT).to_owned()
}

/// `{agent?, chat?, message}` starts the bot's answer in that chat (no chat: the agent's latest, or a
/// new one; `new: true`: a new one); `{agent?, reset: true}`: the next message starts a new chat.
/// FC4: `{agent?, chat, action: stop}` stops its answer; `{agent?, chat, action: remove}` removes it
/// (kept 7 days, Undo). E15: a message while the chat answers is queued; `{agent?, chat, action:
/// unqueue|requeue, id}` removes a queued one, or puts it back.
async fn chat_send(axum::Json(body): axum::Json<Value>) -> Response {
    let agent = agent_of(&body);
    let chat = body["chat"].as_str();
    match body["action"].as_str() {
        Some("stop") => {
            return match crate::chat::stop(&agent, chat.unwrap_or("")) {
                Ok(m) => axum::Json(json!({ "message": m, "chat": crate::chat::state(&agent, chat) })).into_response(),
                Err(e) => refuse(StatusCode::CONFLICT, &e),
            };
        }
        Some("remove") => {
            return match crate::chat::remove(&agent, chat.unwrap_or("")) {
                Ok((line, undo)) => axum::Json(json!({ "message": line, "undo": undo })).into_response(),
                Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
            };
        }
        // E15: Remove a queued follow-up, and its Undo.
        Some(a @ ("unqueue" | "requeue")) => {
            return match crate::chat::unqueue(&agent, chat.unwrap_or(""), body["id"].as_str().unwrap_or(""), a == "requeue") {
                Ok(m) => axum::Json(json!({ "message": m, "chat": crate::chat::state(&agent, chat) })).into_response(),
                Err(e) => refuse(StatusCode::CONFLICT, &e),
            };
        }
        Some(_) => return refuse(StatusCode::BAD_REQUEST, "Unknown chat action."),
        None => {}
    }
    if body["reset"] == true || body["new"] == true {
        let _ = crate::chat::reset(&agent);
        if body["reset"] == true {
            return axum::Json(crate::chat::state(&agent, None)).into_response();
        }
    }
    let text = body["message"].as_str().unwrap_or("");
    // FC4 "+ New agent": its first message says what it tests; the agent is made from it.
    let (agent, made) = if agent == "new" {
        if text.trim().is_empty() {
            return refuse(StatusCode::CONFLICT, "Say what this agent should test.");
        }
        match crate::control::create_agent_from(text, None) {
            Ok((a, done)) => (a.id, Some(done)),
            Err(f) => return refuse(StatusCode::UNPROCESSABLE_ENTITY, &f.msg),
        }
    } else {
        (agent, None)
    };
    let to = if body["new"] == true || made.is_some() { None } else { chat };
    // `typed`: the page sends what its message box held (not Try again, a card or a button).
    match crate::chat::send(&agent, to, text, body["typed"] == true) {
        Ok(key) => {
            let mut v = crate::chat::chat_state(&key);
            if let Some(d) = made {
                v["created"] = json!({ "line": d.line, "undo": d.undo });
            }
            axum::Json(v).into_response()
        }
        Err(e) => refuse(StatusCode::CONFLICT, &e),
    }
}

/// `{id, apply, mode?, edit?, confirm?}`: the user's click on a proposal card (`confirm`: the
/// word the user typed on a card that asks for one, D9).
async fn chat_decide(axum::Json(body): axum::Json<Value>) -> Response {
    let Some(id) = body["id"].as_str() else { return refuse(StatusCode::BAD_REQUEST, "id is required") };
    let edit = body.get("edit").filter(|e| e.is_object());
    // v0.6: a Jira card is sent from here, with the token only in this process.
    let r = match crate::chat::decide_jira(id, body["apply"] == true, body["mode"].as_str(), edit).await {
        Some(r) => r,
        None => crate::chat::decide(id, body["apply"] == true, body["mode"].as_str(), edit, body["confirm"].as_str()),
    };
    match r {
        Ok(msg) => axum::Json(json!({ "message": msg, "chat": crate::chat::card_state(id) })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// E1: where runs started from this dashboard ask for one-time codes (owner-only).
fn code_dir() -> std::path::PathBuf {
    crate::browsers::dir().join("codes")
}

/// E1/PW1 (Security L2): the ask folder for a run a person started from this dashboard; a run
/// started without it (a schedule, a terminal) never asks anyone. `(name, value)` for its env.
pub(crate) fn person_env() -> (&'static str, String) {
    (fastpilot_core::codes::ENV, code_dir().display().to_string())
}

/// [`person_env`] for a run started here for a person, when there is someone to ask: this is the
/// dashboard, or a process the dashboard started for a person (it has the folder already). A run
/// started from a terminal asks nobody.
pub(crate) fn person_env_here() -> Option<(&'static str, String)> {
    let here = std::env::var(fastpilot_core::codes::ENV).ok().filter(|d| !d.is_empty());
    match (here, APP_KEY.get()) {
        (Some(d), _) => Some((fastpilot_core::codes::ENV, d)),
        (None, Some(_)) => Some(person_env()),
        (None, None) => None,
    }
}

/// E1: the one-time codes runs wait for now (names and tests, never a value).
async fn codes_list() -> Response {
    axum::Json(json!({ "codes": fastpilot_core::codes::pending(&code_dir()) })).into_response()
}

/// E1 `{id, code}`: the person typed the code a run waits for; it goes to that run once, and is
/// never kept, logged or shown.
async fn codes_answer(axum::Json(body): axum::Json<Value>) -> Response {
    let (Some(id), Some(code)) = (body["id"].as_str(), body["code"].as_str()) else { return refuse(StatusCode::BAD_REQUEST, "id and code are required") };
    match fastpilot_core::codes::answer(&code_dir(), id, code) {
        Ok(()) => axum::Json(json!({ "message": "Code sent to the test." })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// `{id}`: Run now on a saved test's card.
async fn chat_run(axum::Json(body): axum::Json<Value>) -> Response {
    let Some(id) = body["id"].as_str() else { return refuse(StatusCode::BAD_REQUEST, "id is required") };
    match crate::chat::run_saved(id) {
        Ok(msg) => axum::Json(json!({ "message": msg, "chat": crate::chat::card_state(id) })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// `{id}`: Undo / Block again on an applied settings card (D9), Undo on a result line (FC6).
async fn chat_undo(axum::Json(body): axum::Json<Value>) -> Response {
    let Some(id) = body["id"].as_str() else { return refuse(StatusCode::BAD_REQUEST, "id is required") };
    match crate::chat::undo(id) {
        Ok(msg) => axum::Json(json!({ "message": msg, "chat": crate::chat::card_state(id) })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

// ---- Agents (D10a) ------------------------------------------------------------------------

/// The agents, with what the page needs to show them: devices, suggestions, who is busy, and each
/// one's schedules in short.
async fn agents_api() -> Response {
    use crate::{agents, schedule};
    let busy = crate::chat::busy_agents();
    // D10d: an agent with a session waiting in the queue shows as queued.
    let claims = fastpilot_core::claim::entries();
    // E7: each agent's tests running now (the Live tab's count).
    let live: Vec<(String, usize)> = fastpilot_core::live::read_all().into_iter().map(|p| (p.agent.unwrap_or_else(|| agents::DEFAULT.to_owned()), p.sessions.len())).collect();
    let store = schedule::load();
    let list: Vec<Value> = agents::list()
        .into_iter()
        .map(|a| {
            let scheds: Vec<String> = store
                .schedules
                .iter()
                .filter(|s| s.agent.as_deref().unwrap_or(agents::DEFAULT) == a.id)
                .map(|s| schedule::describe(&s.when))
                .collect();
            let (label, tested) = agents::model_label(&a);
            let queued = claims.iter().any(|e| e.waiting && e.agent.as_deref().unwrap_or(agents::DEFAULT) == a.id);
            let running = claims.iter().any(|e| !e.waiting && e.agent.as_deref().unwrap_or(agents::DEFAULT) == a.id);
            json!({ "agent": a, "initials": agents::initials(&a.name), "busy": busy.contains(&a.id) || running, "queued": queued, "schedules": scheds, "model_label": label, "tested": tested, "models": crate::models::short_label(&a), "app_line": app_line(&a), "app_id": crate::agents::app_of(&a).map(|x| x.id), "running": crate::chat::running(&a.id), "live": live.iter().filter(|(id, _)| *id == a.id).map(|(_, n)| n).sum::<usize>(), "skills_line": crate::control::skills_header(&a).split_once(" · ").map(|(_, r)| r.to_owned()).unwrap_or_default() , "demo": demo_welcome(&a) })
        })
        .collect();
    let devices: Vec<Value> = agents::DEVICES.iter().map(|(k, n)| json!({ "id": k, "name": n })).collect();
    // D10b: each provider with whether its API key is saved (Settings › AI model); never the key.
    let providers: Vec<Value> = agents::PROVIDERS
        .iter()
        .map(|(k, n)| {
            let key = match *k {
                "claude" => "Your Claude Code login",
                "ollama" => "No key needed (runs on this computer)",
                p if crate::keystore::has(p) => "API key saved",
                _ => "No API key yet: add it in Settings › AI model",
            };
            json!({ "id": k, "name": n, "key": key })
        })
        .collect();
    let claude: Vec<Value> = agents::CLAUDE_MODELS.iter().map(|(id, n, d)| json!({ "id": id, "name": n, "about": d })).collect();
    // S4: New agent in one click (a focus), or the form filled in from the current app.
    let focuses: Vec<Value> = agents::FOCUSES.iter().map(|(k, label, ..)| json!({ "id": k, "label": label })).collect();
    // FC4: the tabs under an agent show once a test is saved (before: Chat only).
    let saved_tests = std::env::current_dir().ok().map(|d| d.join("tests")).filter(|d| d.is_dir()).map_or(0, |d| test_files(&d).len());
    axum::Json(json!({ "agents": list, "saved_tests": saved_tests, "current_app": crate::apps::current().map(|a| a.id), "devices": devices, "suggestions": agents::SUGGESTED_INSTRUCTIONS, "providers": providers, "claude_models": claude, "default_model": crate::run::model_explore(),
        "focuses": focuses, "new_defaults": agents::new_defaults() })).into_response()
}

/// E2 (v0.7.2): for the agent of the demo app, the titles of the tests in its `tests/` folder (the
/// Chat welcome lists them), or why the demo folder cannot be read. `null` for any other agent.
fn demo_welcome(a: &crate::agents::Agent) -> Value {
    let Some(app) = crate::agents::app_of(a).filter(|x| x.demo) else { return Value::Null };
    let tests = app.repo.as_ref().map(|r| test_files(&r.join("tests"))).unwrap_or_default();
    if tests.is_empty() {
        return json!({ "error": "I couldn’t open the demo. Close fastpilot and start `fastpilot demo` again." });
    }
    json!({ "tests": tests.into_iter().map(|(_, title)| title).collect::<Vec<_>>() })
}

/// E2 (v0.7.2): where the dashboard opens after its link: the Chat of the agent that tests the app
/// in use (the folder `fastpilot` or `fastpilot demo` started in), else the page itself.
fn start_page() -> String {
    let Some(app) = crate::apps::current() else { return "/".into() };
    crate::agents::list()
        .into_iter()
        .find(|a| crate::agents::app_of(a).is_some_and(|x| x.id == app.id))
        .filter(|a| a.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .map_or_else(|| "/".into(), |a| format!("/#/agents/{}/chat", a.id))
}

/// FC4: "Shop staging · Website" under an agent's name: the app it tests (the current app for the
/// default agent until it has its own), or "No app yet".
fn app_line(a: &crate::agents::Agent) -> String {
    match crate::agents::app_of(a) {
        Some(x) => {
            let kind = match x.kinds().first().copied() {
                Some("android") => "Android app",
                Some("ios") => "iPhone app",
                _ => "Website",
            };
            format!("{} · {kind}", x.name)
        }
        None => "No app yet".into(),
    }
}

/// v0.7.1 FC8: `?agent=ID`: that agent's Skills tab.
async fn agent_skills_api(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    match crate::control::resolve_agent(q.get("agent").map(String::as_str).unwrap_or(crate::agents::DEFAULT)) {
        Ok(a) => axum::Json(crate::control::skills_page(&a)).into_response(),
        Err(f) => refuse(StatusCode::NOT_FOUND, &f.msg),
    }
}

/// v0.7.1 FC8: `{agent, add: id}`, `{agent, remove: id}` or `{agent, reset: true}` ("Back to General
/// QA"): done at once, with Undo. Only skills change; limits, words and secrets are untouched.
async fn agent_skills_change(axum::Json(body): axum::Json<Value>) -> Response {
    use crate::control::SkillChange;
    let agent = body["agent"].as_str().unwrap_or(crate::agents::DEFAULT);
    let change = if body["reset"] == true {
        SkillChange::Reset
    } else if let Some(id) = body["add"].as_str() {
        SkillChange::Add(id.to_owned())
    } else if let Some(id) = body["remove"].as_str() {
        SkillChange::Remove(id.to_owned())
    } else {
        return refuse(StatusCode::BAD_REQUEST, "Say add, remove or reset.");
    };
    match crate::control::change_skills(agent, &[change], crate::control::Surface::Cli) {
        Ok(d) => {
            let page = crate::control::resolve_agent(agent).map(|a| crate::control::skills_page(&a)).unwrap_or_default();
            axum::Json(json!({ "message": d.line, "undo": d.undo, "page": page })).into_response()
        }
        Err(f) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &f.msg),
    }
}

/// D10c: the skill library (packs, skills, community); `?id=NAME`: one skill's full text.
async fn skills_api(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    match q.get("id") {
        Some(id) if crate::skills_catalog::known(id) => match fastpilot_mcp::skills::get(id) {
            Some(text) => axum::Json(json!({ "id": id, "text": text })).into_response(),
            None => refuse(StatusCode::NOT_FOUND, "No such skill"),
        },
        Some(_) => refuse(StatusCode::NOT_FOUND, "No such skill"),
        None => axum::Json(crate::skills_catalog::library()).into_response(),
    }
}

/// `{action: create|update, agent}`, `{action: delete, id}`, `{action: suggest, agent}`.
async fn agents_change(axum::Json(body): axum::Json<Value>) -> Response {
    use crate::agents;
    let parse = || serde_json::from_value::<agents::Agent>(body["agent"].clone()).map_err(|e| format!("The agent is incomplete ({e})"));
    let r: Result<Value, String> = match body["action"].as_str().unwrap_or("") {
        "create" => parse().and_then(agents::create).map(|a| json!({ "agent": a })),
        "create_focus" => agents::create_focus(body["focus"].as_str().unwrap_or("")).map(|a| json!({ "agent": a })),
        "update" => parse().and_then(agents::update).map(|a| json!({ "agent": a })),
        "delete" => agents::delete(body["id"].as_str().unwrap_or("")).map(|()| json!({})),
        // v0.7.1 FC-STOP: Stop all (About this agent): every chat of this agent ends (its claude, its
        // tests, their browsers and devices) and so do its other fastpilot processes (a scheduled run);
        // nothing they were about to make is made. No Undo: a stopped test is run again.
        "stop_all" => {
            let id = body["id"].as_str().unwrap_or("");
            match crate::control::resolve_agent(id) {
                Err(f) => Err(f.msg),
                Ok(a) => {
                    let chats = crate::chat::stop_agent(&a.id);
                    crate::chat::settled(&a.id, 15).await;
                    // Its other processes (not this dashboard): the same safe stop as `fastpilot agent stop`.
                    let others = tokio::task::spawn_blocking({
                        let id = a.id.clone();
                        move || crate::control::stop_agent(&id, crate::control::Surface::Cli)
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|f| f.msg));
                    match others {
                        Err(e) => Err(e),
                        // v0.7.1 M6: no chat, but a run its Chat started was stopped: say so.
                        Ok(line) if chats == 0 && !line.starts_with("Nothing to stop") => Ok(json!({ "stopped": 1, "message": line })),
                        Ok(_) if chats == 0 => Ok(json!({ "stopped": 0, "message": format!("Nothing to stop. {} has no running chats.", a.name) })),
                        Ok(_) => Ok(json!({ "stopped": chats, "message": format!("Stopped {} in {}", if chats == 1 { "1 chat".to_owned() } else { format!("{chats} chats") }, a.name), "next": "Say “run it again” to start them again." })),
                    }
                }
            }
        }
        // FC-STOP: About › Remove agent: its chats stop first; kept 7 days, with Undo.
        "remove" => {
            let id = body["id"].as_str().unwrap_or("");
            match crate::control::resolve_agent(id) {
                Err(f) => Err(f.msg),
                Ok(a) if a.id == agents::DEFAULT => Err("The first agent cannot be removed; rename it instead.".into()),
                Ok(a) => {
                    crate::chat::stop_agent(&a.id);
                    crate::chat::settled(&a.id, 15).await;
                    crate::undo::remove_agent(&a).map(|(line, undo)| json!({ "message": line, "undo": undo })).map_err(|f| f.msg)
                }
            }
        }
        // D10c: the skills to tick for a new agent, each with its reason.
        "suggest" => {
            let a = &body["agent"];
            let devices: Vec<String> = a["devices"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
            let s = crate::skills_catalog::suggest(a["job"].as_str().unwrap_or(""), a["app"].as_str().unwrap_or(""), &devices);
            Ok(json!({ "suggested": s.iter().map(|(id, why)| json!({ "id": id, "why": why })).collect::<Vec<_>>() }))
        }
        _ => Err("Unknown action".into()),
    };
    match r {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

// ---- Schedules (C3) --------------------------------------------------------------------------

/// Schedules with their last run; a webhook is shown only as its host.
/// v0.6 Integrations page: what is connected. Jira shows the site, project and email, never the token;
/// Slack/webhook is the schedules' own notification (how many schedules use one).
/// PF1: the map being made or the latest one, with which screens have a test.
async fn map_api() -> Response {
    axum::Json(crate::map::state()).into_response()
}

/// S8: `?test=<id>`: the platforms "Run on all platforms" would use, and an add button per missing one.
async fn run_all_info(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    match crate::run_all::info(q.get("test").map(String::as_str).unwrap_or("")) {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::NOT_FOUND, &e),
    }
}

/// S8: `{test}`: run the saved test on every platform of the current app (a person's click).
async fn run_all_start(axum::Json(body): axum::Json<Value>) -> Response {
    match crate::run_all::start(body["test"].as_str().unwrap_or("")) {
        Ok(message) => axum::Json(json!({ "message": message })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// PF1: `{action: start, target, platform, screens, minutes}` or `{action: stop}`.
async fn map_change(axum::Json(body): axum::Json<Value>) -> Response {
    match body["action"].as_str().unwrap_or("") {
        "start" => {
            let web = fastpilot_web::LaunchOptions { headless: std::env::var("FASTPILOT_HEADFUL").as_deref() != Ok("1"), executable: None };
            let opts = crate::map::options(body["target"].as_str().unwrap_or(""), body["platform"].as_str().unwrap_or("web"), body["screens"].as_u64(), body["minutes"].as_u64(), web);
            match opts.and_then(crate::map::start) {
                Ok(()) => axum::Json(crate::map::state()).into_response(),
                Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
            }
        }
        "stop" => {
            crate::map::stop();
            axum::Json(crate::map::state()).into_response()
        }
        "skip-wall" => match crate::map::skip_wall() {
            Ok(()) => axum::Json(crate::map::state()).into_response(),
            Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
        },
        _ => refuse(StatusCode::BAD_REQUEST, "Unknown map action."),
    }
}

/// PF1: a screen's thumbnail (`?target=…&id=<8 hex>`), as a JPEG.
async fn map_thumb(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    match crate::map::thumb(q.get("target").map(String::as_str).unwrap_or(""), q.get("id").map(String::as_str).unwrap_or("")) {
        Some(bytes) => ([(axum::http::header::CONTENT_TYPE, "image/jpeg"), (axum::http::header::CACHE_CONTROL, "no-store")], bytes).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- apps being tested (E6) -------------------------------------------------------------------

fn app_json(a: &crate::apps::App) -> Value {
    json!({ "id": a.id, "name": a.name, "targets": a.targets, "kinds": a.kinds(), "repo": a.repo.as_ref().map(|r| r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), "created_ms": a.created_ms })
}

/// What the last "Look for older fastpilot folders" found; `add_found` takes only these.
static FOUND: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// `{ current, apps }`. A repo app shows only its folder's name, never the full path.
async fn apps_list() -> Response {
    let apps: Vec<Value> = crate::apps::list().iter().map(app_json).collect();
    // E4: a developer's fixed folder (FASTPILOT_DIR) is not a first run.
    axum::Json(json!({ "current": crate::apps::current().map(|a| a.id), "apps": apps, "fixed_dir": std::env::var_os("FASTPILOT_DIR").is_some() })).into_response()
}

/// `{action: add, name, targets}`, `{action: update, id, name?, targets?}`, `{action: remove, id}`
/// (off the list, its folder stays), `{action: use, id}`.
async fn apps_change(axum::Json(body): axum::Json<Value>) -> Response {
    use crate::apps;
    let id = body["id"].as_str().unwrap_or("");
    let targets = || serde_json::from_value::<apps::Targets>(body["targets"].clone()).map_err(|_| "targets: give web, android or ios as text".to_owned());
    // Moving to another app while Chat answers or a map runs would mix two apps' data (they read
    // "here" as they go): wait for them (Security, #183 L2).
    let action = body["action"].as_str().unwrap_or("");
    if matches!(action, "use" | "remove") {
        let busy = if !crate::chat::busy_agents().is_empty() { Some("Chat is answering") } else if crate::map::is_mapping() { Some("a map is being made") } else { None };
        if let Some(what) = busy {
            return refuse(StatusCode::CONFLICT, &format!("{what} for this app. Wait for it to finish (or stop it), then switch apps."));
        }
    }
    let result: Result<Value, String> = match action {
        "add" => targets().and_then(|t| apps::add(body["name"].as_str().unwrap_or(""), t)).map(|a| json!({ "app": app_json(&a) })),
        "update" => (|| {
            let t = if body["targets"].is_null() { None } else { Some(targets()?) };
            apps::update(id, body["name"].as_str(), t).map(|a| json!({ "app": app_json(&a) }))
        })(),
        // FC6: kept 7 days (History › Recently removed), with Undo.
        "remove" => crate::control::remove_app(id, crate::control::Surface::Cli).map_err(|f| f.msg).map(|(_, d)| json!({ "removed": id, "message": d.line, "undo": d.undo })),
        // Checked and switched with no answer running (#221 L6).
        "use" => crate::chat::while_idle(|| {
            apps::set_current(id).inspect(|a| {
                if std::env::var_os("FASTPILOT_DIR").is_none() {
                    apps::go(a);
                }
            })
        })
        .unwrap_or_else(|| Err("Chat is answering for this app. Wait for it to finish (or stop it), then switch apps.".into()))
        .map(|a| json!({ "app": app_json(&a) })),
        // Older fastpilot folders: searched only on this click; only what the search found can be
        // added (a page never names a folder itself).
        "find_older" => {
            let found = apps::find_older();
            *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = found.clone();
            let shown: Vec<Value> = found.iter().map(|p| json!({ "path": p.to_string_lossy(), "name": p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() })).collect();
            Ok(json!({ "found": shown }))
        }
        "add_found" => (|| {
            let found = FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let wanted: Vec<String> = body["paths"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            let mut added = Vec::new();
            for p in found.iter().filter(|p| wanted.iter().any(|w| *w == p.to_string_lossy())) {
                added.push(app_json(&apps::add_repo(p)?));
            }
            Ok(json!({ "added": added }))
        })(),
        _ => Err("unknown action".into()),
    };
    // The dashboard now works in the current app's folder (unless FASTPILOT_DIR pins one).
    if result.is_ok()
        && std::env::var_os("FASTPILOT_DIR").is_none()
        && let Some(app) = apps::current()
    {
        apps::go(&app);
    }
    match result {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::BAD_REQUEST, &e),
    }
}

// ---- FC6: Undo and Recently removed -------------------------------------------------------

/// What was removed in the last 7 days (History › Recently removed).
async fn removed_list() -> Response {
    let items: Vec<Value> = crate::undo::removed().iter().map(|r| json!({ "kind": r.kind, "id": r.id, "name": r.name, "label": crate::undo::removed_label(r), "removed_ms": r.removed_ms, "days_left": crate::undo::days_left(r) })).collect();
    axum::Json(json!({ "items": items })).into_response()
}

/// `{action: restore, kind: app|schedule, id}`: bring it back, as it was.
async fn removed_restore(axum::Json(body): axum::Json<Value>) -> Response {
    let id = body["id"].as_str().unwrap_or("");
    let r = match (body["action"].as_str(), body["kind"].as_str()) {
        (Some("restore"), Some("app")) => crate::undo::restore_app(id),
        (Some("restore"), Some("schedule")) => crate::undo::restore_schedule(id),
        (Some("restore"), Some("chat")) => crate::undo::restore_chat(id),
        (Some("restore"), Some("agent")) => crate::undo::restore_agent(id),
        _ => return refuse(StatusCode::BAD_REQUEST, "unknown action"),
    };
    if r.is_ok()
        && std::env::var_os("FASTPILOT_DIR").is_none()
        && let Some(app) = crate::apps::current()
    {
        crate::apps::go(&app);
    }
    match r {
        Ok(line) => axum::Json(json!({ "message": line })).into_response(),
        Err(f) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &f.msg),
    }
}

/// `{id}`: the Undo on a result line (the newest change of one thing only).
async fn undo_api(axum::Json(body): axum::Json<Value>) -> Response {
    match crate::undo::undo(body["id"].as_str(), crate::control::Surface::Cli) {
        Ok(line) => axum::Json(json!({ "message": line })).into_response(),
        Err(f) => (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(json!({ "error": f.msg, "code": f.code }))).into_response(),
    }
}

// ---- secrets, per app (E2) ---------------------------------------------------------------------

/// The secret names (Settings › Secrets) and, for the current app, which have a value: never a
/// value itself.
async fn secrets_list() -> Response {
    let app = crate::apps::current();
    let rows: Vec<Value> = crate::control::secret_rows(app.as_ref()).into_iter().map(|(name, set, env)| json!({ "name": name, "set": set, "env": env })).collect();
    axum::Json(json!({ "app": app.map(|a| json!({ "id": a.id, "name": a.name })), "names": rows, "kept_in": fastpilot_core::jira::token::kept_in() })).into_response()
}

/// `{action: set, app, name, value}` (only from this page: the person types it; the name is kept
/// with the app, never on the environment list) and `{action: remove, app, name}`, for app `app`:
/// the one the page shows or the chat's own (Security #221 M1: never just the app in use, which can
/// be another agent's while its chat answers). The activity log says only "set" or "removed", never
/// the value.
async fn secrets_change(axum::Json(body): axum::Json<Value>) -> Response {
    use fastpilot_core::secrets;
    let Some(app) = body["app"].as_str().and_then(crate::apps::get) else {
        return refuse(StatusCode::CONFLICT, "Add or choose an app first: a password belongs to an app.");
    };
    let name = body["name"].as_str().unwrap_or("").trim().to_owned();
    if let Err(e) = secrets::check_name(&name) {
        return refuse(StatusCode::BAD_REQUEST, &e);
    }
    let result = match body["action"].as_str().unwrap_or("") {
        "set" => crate::control::set_secret(&app, &name, body["value"].as_str().unwrap_or(""), "dashboard").map(|()| json!({ "name": name, "set": true })),
        "remove" => crate::control::remove_secret(&app, &name, "dashboard").map(|()| json!({ "name": name, "set": false })),
        _ => Err("unknown action".to_owned()),
    };
    match result {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::BAD_REQUEST, &e),
    }
}

/// Integrations (Jira, schedule webhooks): what is connected and waiting.
async fn integrations_api() -> Response {
    let jira = fastpilot_core::jira::connected_settings().map(|s| {
        json!({ "site": s.site, "email": s.email, "project_key": s.project_key, "project_name": s.project_name,
                "checked_ms": s.checked_ms, "needs_attention": s.needs_attention })
    });
    let store = crate::schedule::load();
    let webhooks = store.schedules.iter().filter(|s| s.notify.webhook && crate::schedule::secret_path(&s.id).exists()).count();
    let where_kept = fastpilot_core::jira::token::kept_in();
    // v0.6 (Security, Medium 1): Jira writes Claude Code asked for, waiting for a click here.
    let requests = if jira.is_some() { crate::jira_api::requests_shown() } else { Vec::new() };
    axum::Json(json!({ "jira": jira, "webhook_schedules": webhooks, "token_kept": where_kept, "jira_requests": requests })).into_response()
}

async fn schedules_api() -> Response {
    use crate::schedule;
    let store = schedule::load();
    let list: Vec<Value> = store
        .schedules
        .iter()
        .map(|s| {
            let hook = std::fs::read_to_string(schedule::secret_path(&s.id)).ok().map(|u| schedule::mask_webhook(u.trim()));
            let slots: Vec<String> = schedule::slots(&s.when).iter().map(|(h, m)| format!("{h:02}:{m:02}")).collect();
            let last = store.last.get(&s.id);
            json!({
                "schedule": s, "when_text": schedule::describe(&s.when), "watch_text": schedule::watch_text(s), "webhook": hook, "last": last,
                "running": schedule::is_running(last), "slots": slots, "days": schedule::run_days(&s.when),
                "tests_text": tests_text(&s.tests),
                "agent_name": crate::agents::get_or_default(s.agent.as_deref().unwrap_or(crate::agents::DEFAULT)).name,
            })
        })
        .collect();
    let cwd = std::env::current_dir().ok().map(|d| d.to_string_lossy().into_owned());
    let tests = std::env::current_dir().ok().map(|d| d.join("tests")).filter(|d| d.is_dir()).map(|d| d.to_string_lossy().into_owned());
    let found: Vec<Value> = tests.as_deref().map(|d| test_files(Path::new(d))).unwrap_or_default().into_iter().map(|(path, title)| json!({ "path": path, "title": title })).collect();
    // S5: the three one-click schedules for all of this app's tests, and whether each is on.
    let presets: Vec<Value> = schedule::presets()
        .into_iter()
        .map(|(key, title, sub, when)| {
            let s = tests.as_deref().and_then(|t| store.schedules.iter().find(|s| s.tests == t && s.when == when && s.watch.is_none() && s.agent.is_none()));
            json!({ "key": key, "title": title, "sub": sub, "id": s.map(|s| s.id.clone()), "on": s.is_some_and(|s| s.enabled) })
        })
        .collect();
    // S7: the release watch that is on now (one toggle), and the app's address for the ship check.
    let watching = tests.as_deref().and_then(|t| store.schedules.iter().find(|s| s.tests == t && s.enabled && s.watch.as_ref().is_some_and(|w| !w.ended && w.until_ms > schedule::now_ms()))).map(|s| json!({ "id": s.id, "until_ms": s.watch.as_ref().map(|w| w.until_ms) }));
    let app = crate::apps::current().map(|a| json!({ "name": a.name, "web": a.targets.web }));
    axum::Json(json!({ "schedules": list, "backend": schedule::backend().name(), "cwd": cwd, "tests_hint": tests, "tests": found, "presets": presets, "github_repo": github_repo(), "watching": watching, "app": app })).into_response()
}

/// A1: the GitHub repo of the current project (`origin`), offered for GitHub issues, so nobody types it.
fn github_repo() -> Option<String> {
    let out = std::process::Command::new("git").args(["remote", "get-url", "origin"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    let url = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let rest = url.strip_prefix("git@github.com:").or_else(|| url.split_once("github.com/").map(|(_, r)| r))?;
    let repo = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = repo.split('/');
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    match (parts.next(), parts.next(), parts.next()) {
        (Some(o), Some(r), None) if ok(o) && ok(r) => Some(format!("{o}/{r}")),
        _ => None,
    }
}

/// The `.md` test cases in `dir`, with their titles (`# Title`, else the file name), by title.
pub fn test_files(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md")).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let title = test_title(&p);
            (p.to_string_lossy().into_owned(), title)
        })
        .collect();
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

/// A test case's title: its first `# ` line, else the file name.
pub fn test_title(p: &Path) -> String {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("# ").map(|x| x.trim().to_owned())).filter(|x| !x.is_empty()))
        .unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
}

/// What a schedule runs, in the user's words: `Login` or `all 4 tests in tests`.
fn tests_text(tests: &str) -> String {
    let p = Path::new(tests);
    if p.is_file() {
        return test_title(p);
    }
    let n = test_files(p).len();
    let folder = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| tests.to_owned());
    // The project's own `tests` folder needs no name.
    let in_folder = if folder == "tests" { String::new() } else { format!(" in {folder}") };
    match n {
        0 => format!("no tests yet{in_folder}"),
        1 => format!("the 1 test{in_folder}"),
        n => format!("all {n} tests{in_folder}"),
    }
}

/// The HTML report of a schedule's last run, from the schedules' own report folder only. Sandboxed:
/// the report shows tested pages' text, and must not reach this page's API.
async fn schedule_report(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    use crate::schedule;
    let id = q.get("id").cloned().unwrap_or_default();
    let store = schedule::load();
    let file = store.last.get(&id).and_then(|l| l.report.clone()).map(PathBuf::from);
    let dir = std::fs::canonicalize(schedule::reports_dir()).ok();
    let real = file.and_then(|f| std::fs::canonicalize(f).ok()).filter(|f| dir.as_ref().is_some_and(|d| f.starts_with(d)) && f.is_file());
    match real.and_then(|f| std::fs::read(f).ok()) {
        Some(body) => Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header("Content-Security-Policy", "sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
            .header("X-Content-Type-Options", "nosniff")
            .body(Body::from(body))
            .unwrap_or_default(),
        None => refuse(StatusCode::NOT_FOUND, "This run has no report (it may have been removed)."),
    }
}

/// `{action: save, schedule, webhook?}`, `{action: enable|disable|delete|run|test, id}`.
async fn schedules_change(axum::Json(body): axum::Json<Value>) -> Response {
    use crate::schedule;
    let id = body["id"].as_str().unwrap_or("").to_owned();
    let result: Result<Value, String> = match body["action"].as_str().unwrap_or("") {
        // S7: "Watch for 2 hours after a release": one toggle.
        "watch" => (|| {
            let tests = std::env::current_dir().map(|d| d.join("tests")).ok().filter(|d| d.is_dir()).ok_or("This app has no saved tests yet. Save a test first, then watch a release.")?;
            let on = body["on"].as_bool().unwrap_or(false);
            let s = schedule::release_watch(&tests.to_string_lossy(), on)?;
            Ok(json!({ "on": s.is_some(), "id": s.map(|s| s.id) }))
        })(),
        // S5: one click on a preset: on again if it exists, else created (with a Mac notification).
        "preset" => (|| {
            let tests = std::env::current_dir().map(|d| d.join("tests")).ok().filter(|d| d.is_dir()).ok_or("This app has no saved tests yet. Save a test first, then schedule it.")?;
            let tests = tests.to_string_lossy().into_owned();
            let (s, new) = schedule::preset_on(body["preset"].as_str().unwrap_or(""), &tests, "All tests", None)?;
            let when = match s.when.every {
                schedule::Every::Release => "before each release".to_owned(),
                schedule::Every::Day => format!("every night at {}", s.when.time.trim_start_matches('0')),
                _ => schedule::describe(&s.when),
            };
            Ok(json!({ "id": s.id, "new": new, "text": format!("{}: {when}.", if new { "Created" } else { "Turned on" }) }))
        })(),
        "save" => match serde_json::from_value::<schedule::Schedule>(body["schedule"].clone()) {
            Ok(mut s) => (|| {
                // A1: no name field; the name comes from what runs and when.
                if s.name.trim().is_empty() {
                    s.name = schedule::auto_name(&schedule::tests_label(&s.tests), &s.when);
                }
                let fresh = s.id.is_empty();
                let s = schedule::with_watch(s, body["watch_hours"].as_u64())?;
                let watch = s.watch.is_some();
                let s = schedule::save(s, body["webhook"].as_str())?;
                // R1: a new release watch takes its "before" run right away.
                if watch && fresh {
                    schedule::start_now(&s.id)?;
                }
                Ok(json!({ "id": s.id, "watch": watch && fresh }))
            })(),
            Err(e) => Err(format!("The schedule is incomplete ({e})")),
        },
        "enable" => schedule::set_enabled(&id, true).map(|()| json!({})),
        "disable" => schedule::set_enabled(&id, false).map(|()| json!({})),
        // FC6: kept 7 days (History › Recently removed), with Undo.
        "delete" => crate::control::remove_schedule(&id, crate::control::Surface::Cli).map(|(_, d)| json!({ "message": d.line, "undo": d.undo })).map_err(|f| f.msg),
        "run" => schedule::start_now(&id).map(|()| json!({})),
        "test" => match schedule::load().schedules.into_iter().find(|s| s.id == id) {
            Some(s) => {
                let sent = schedule::notify(&s, &format!("Test notification: {}", s.name), &format!("fastpilot: this is a test notification for the schedule \"{}\".", s.name)).await;
                if sent.is_empty() { Err("This schedule has no notification yet".into()) } else { Ok(json!({ "sent": sent })) }
            }
            None => Err("Schedule not found".into()),
        },
        _ => Err("Unknown command".into()),
    };
    match result {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

// ---- Ambil alih (C7b) ---------------------------------------------------------------------

/// The control socket of a fastpilot process (see `fastpilot_core::live`).
fn control_socket(pid: u32) -> std::path::PathBuf {
    fastpilot_core::live::dir().join(format!("{pid}.sock"))
}

fn can_control(pid: u32) -> bool {
    cfg!(unix) && control_socket(pid).exists()
}

/// One request to a fastpilot process' control socket, and its answer.
#[cfg(unix)]
async fn control(pid: u32, req: &Value) -> Result<Value, String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let gone = "that fastpilot process does not take control (it has stopped, or it is an older version)";
    let mut s = tokio::net::UnixStream::connect(control_socket(pid)).await.map_err(|_| gone.to_owned())?;
    s.write_all(format!("{req}\n").as_bytes()).await.map_err(|_| gone.to_owned())?;
    let mut line = String::new();
    let mut r = tokio::io::BufReader::new(s);
    match tokio::time::timeout(std::time::Duration::from_secs(20), r.read_line(&mut line)).await {
        Ok(Ok(n)) if n > 0 => {}
        Ok(_) => return Err(gone.to_owned()),
        Err(_) => return Err("the device did not answer within 20 seconds".to_owned()),
    }
    let v: Value = serde_json::from_str(&line).map_err(|_| gone.to_owned())?;
    if v["ok"].as_bool() == Some(true) { Ok(v) } else { Err(v["error"].as_str().unwrap_or("failed").to_owned()) }
}

#[cfg(not(unix))]
async fn control(_pid: u32, _req: &Value) -> Result<Value, String> {
    Err("Take over is not available on this system yet".to_owned())
}

/// The text the page shows for a session that has ended (its process stopped or closed it).
const RUN_FINISHED: &str = "This run has finished.";

/// Why a device frame did not come, for the page.
#[derive(Debug, PartialEq)]
enum NoFrame {
    /// The session has ended: not an error.
    Finished,
    /// A reason that may pass (a busy device): the next frame is tried.
    Busy(String),
    /// A reason that stays: the stream ends with it.
    Stuck(String),
}

/// The run process' answer (or the socket's failure) in plain words that follow "The screen cannot
/// be shown: " on the page. `alive`: the session is still in the run process' live state.
fn no_frame(err: &str, alive: bool) -> NoFrame {
    if !alive || err.contains("is gone") {
        return NoFrame::Finished;
    }
    if err.starts_with("only fastpilot ui may use this socket") {
        return NoFrame::Stuck("this dashboard and the test use different copies of fastpilot. Open the dashboard with the copy that runs the test".into());
    }
    if err.starts_with("that fastpilot process does not take control") {
        return NoFrame::Stuck("the running test does not answer. Run the test again. If that does not help, update fastpilot".into());
    }
    if err.contains("within 20 seconds") {
        return NoFrame::Busy("the device sent no picture within 20 seconds. It may be busy, so try again in a moment".into());
    }
    // Masked like every other run-process text, one line, at most 200 characters (Security L29).
    let err: String = fastpilot_core::redact(err).chars().filter(|c| !c.is_control()).take(200).collect();
    let err = err.trim();
    if err.is_empty() {
        return NoFrame::Busy("the device could not take a screenshot. Try again in a moment".into());
    }
    NoFrame::Busy(format!("the device could not take a screenshot ({err}). Try again in a moment"))
}

/// Whether `session` of process `pid` is still in the live state (a closed session or a stopped
/// process is not).
fn session_alive(pid: u32, session: &str) -> bool {
    fastpilot_core::live::read_all().into_iter().filter(|p| p.pid == pid).flat_map(|p| p.sessions).any(|s| s.id == session)
}

/// The last part of a frame stream that ends without a picture: plain text the page shows,
/// `X-Fastpilot-End: finished` for a session that has ended, `error` otherwise.
fn end_part(why: &NoFrame) -> Vec<u8> {
    let (kind, text) = match why {
        NoFrame::Finished => ("finished", RUN_FINISHED),
        NoFrame::Busy(t) | NoFrame::Stuck(t) => ("error", t.as_str()),
    };
    let mut part = format!("Content-Type: text/plain; charset=utf-8\r\nX-Fastpilot-End: {kind}\r\nContent-Length: {}\r\n\r\n", text.len()).into_bytes();
    part.extend_from_slice(text.as_bytes());
    part.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    part
}

/// Android / iOS screens: the device's own screenshot, asked from the fastpilot process that holds
/// the session, at most `fps` per second, only while the page reads this stream. When no picture
/// can come, the stream ends with the reason (`end_part`) instead of ending silently (E14).
fn device_frames(pid: u32, session: String, fps: u64) -> Response {
    let period = std::time::Duration::from_millis(1000 / fps.max(1));
    // State: when the last request started, failures in a row, and whether the stream has ended.
    let frames = futures_util::stream::unfold((None::<tokio::time::Instant>, 0u32, false), move |(last, failures, ended)| {
        let session = session.clone();
        async move {
            if ended {
                return None;
            }
            if let Some(last) = last {
                tokio::time::sleep_until(last + period).await;
            }
            let started = tokio::time::Instant::now();
            let why = match control(pid, &json!({ "op": "frame", "session": session })).await {
                Ok(v) => {
                    use base64::Engine;
                    match base64::engine::general_purpose::STANDARD.decode(v["jpeg"].as_str().unwrap_or("")) {
                        Ok(jpeg) if !jpeg.is_empty() => {
                            let mut part = format!("Content-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpeg.len()).into_bytes();
                            part.extend_from_slice(&jpeg);
                            part.extend_from_slice(format!("\r\n--{BOUNDARY}\r\n").as_bytes());
                            return Some((Ok::<_, std::io::Error>(part), (Some(started), 0, false)));
                        }
                        _ => NoFrame::Busy("the device sent an empty or broken picture. Try again in a moment".into()),
                    }
                }
                Err(e) => no_frame(&e, session_alive(pid, &session)),
            };
            match why {
                // A busy device may miss a frame; three in a row end the stream.
                NoFrame::Busy(_) if failures < 2 => Some((Ok(Vec::new()), (Some(started), failures + 1, false))),
                why => Some((Ok(end_part(&why)), (Some(started), failures + 1, true))),
            }
        }
    });
    let first = futures_util::stream::once(async { Ok::<_, std::io::Error>(format!("--{BOUNDARY}\r\n").into_bytes()) });
    let stream = futures_util::StreamExt::chain(first, frames);
    let mut r = Response::new(Body::from_stream(stream));
    if let Ok(v) = HeaderValue::from_str(&format!("multipart/x-mixed-replace; boundary={BOUNDARY}")) {
        r.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    r
}

/// `{pid, session, op, ...}`: Ambil alih / Kembalikan, and the user's taps, swipes, text and keys
/// while the session is taken over. Only from this page (cookie, Origin, JSON: see `guard`).
/// Takeovers started from this page: `(pid, session)` -> token. Only in this process' memory: the
/// token is never written to a file or sent to the browser.
static TAKEOVERS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<(u32, String), String>>> = std::sync::LazyLock::new(Default::default);
/// When the page last asked for the Live state (it does every second on Live, every few on others).
static PAGE_SEEN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn takeovers() -> std::sync::MutexGuard<'static, std::collections::HashMap<(u32, String), String>> {
    TAKEOVERS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Keep this page's takeovers alive while the page is open; when it closes, the fastpilot process
/// ends them by itself (`live::IDLE`).
async fn keep_takeovers() {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        let open = PAGE_SEEN.lock().unwrap_or_else(|p| p.into_inner()).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(20));
        if !open {
            continue;
        }
        let list: Vec<((u32, String), String)> = takeovers().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for ((pid, session), token) in list {
            if control(pid, &json!({ "op": "keep", "session": session, "token": token })).await.is_err() {
                takeovers().remove(&(pid, session));
            }
        }
    }
}

async fn control_api(axum::Json(req): axum::Json<Value>) -> Response {
    let Some(pid) = req["pid"].as_u64().and_then(|p| u32::try_from(p).ok()) else {
        return refuse(StatusCode::BAD_REQUEST, "pid is required");
    };
    let Some(session) = req["session"].as_str().map(str::to_owned) else {
        return refuse(StatusCode::BAD_REQUEST, "session is required");
    };
    let op = req["op"].as_str().unwrap_or("");
    if !matches!(op, "takeover" | "release" | "tap" | "swipe" | "type" | "key" | "back") {
        return refuse(StatusCode::BAD_REQUEST, "unknown command");
    }
    if !fastpilot_core::live::read_all().iter().any(|p| p.pid == pid) {
        return refuse(StatusCode::NOT_FOUND, "that fastpilot process has stopped");
    }
    let key = (pid, session.clone());
    let mut fwd = json!({ "op": op, "session": session });
    if op != "takeover" {
        let Some(token) = takeovers().get(&key).cloned() else {
            return refuse(StatusCode::CONFLICT, "take over this session first (from this page)");
        };
        fwd["token"] = json!(token);
    }
    for k in ["x", "y", "x2", "y2", "text", "key"] {
        if !req[k].is_null() {
            fwd[k] = req[k].clone();
        }
    }
    match control(pid, &fwd).await {
        Ok(v) => {
            if op == "takeover" {
                if let Some(t) = v["token"].as_str() {
                    takeovers().insert(key, t.to_owned());
                }
            } else if op == "release" {
                takeovers().remove(&key);
            }
            axum::Json(json!({ "ok": true })).into_response()
        }
        Err(e) => {
            // Ended meanwhile (time limit, or the session closed): forget the token.
            if op != "takeover" && (e.contains("take over this session first") || e.contains("is gone") || e.contains("did not take over")) {
                takeovers().remove(&key);
            }
            refuse(StatusCode::CONFLICT, &e)
        }
    }
}

// ---- static files -------------------------------------------------------------------------

const ICONS: &[(&str, &str)] = &[
    ("alert", include_str!("../ui/icons/alert.svg")),
    ("check", include_str!("../ui/icons/check.svg")),
    ("chev", include_str!("../ui/icons/chev.svg")),
    ("clock", include_str!("../ui/icons/clock.svg")),
    ("chat", include_str!("../ui/icons/chat.svg")),
    ("close", include_str!("../ui/icons/close.svg")),
    ("cursor", include_str!("../ui/icons/cursor.svg")),
    ("device", include_str!("../ui/icons/device.svg")),
    ("expand", include_str!("../ui/icons/expand.svg")),
    ("gauge", include_str!("../ui/icons/gauge.svg")),
    ("globe", include_str!("../ui/icons/globe.svg")),
    ("history", include_str!("../ui/icons/history.svg")),
    ("info", include_str!("../ui/icons/info.svg")),
    ("key", include_str!("../ui/icons/key.svg")),
    ("live", include_str!("../ui/icons/live.svg")),
    ("lock", include_str!("../ui/icons/lock.svg")),
    ("mark", include_str!("../ui/icons/mark.svg")),
    ("memory", include_str!("../ui/icons/memory.svg")),
    ("menu", include_str!("../ui/icons/menu.svg")),
    ("model", include_str!("../ui/icons/model.svg")),
    ("play", include_str!("../ui/icons/play.svg")),
    ("plug", include_str!("../ui/icons/plug.svg")),
    ("map", include_str!("../ui/icons/map.svg")),
    ("plus", include_str!("../ui/icons/plus.svg")),
    ("refresh", include_str!("../ui/icons/refresh.svg")),
    ("risk", include_str!("../ui/icons/risk.svg")),
    ("send", include_str!("../ui/icons/send.svg")),
    ("settings", include_str!("../ui/icons/settings.svg")),
    ("shield", include_str!("../ui/icons/shield.svg")),
    ("stop", include_str!("../ui/icons/stop.svg")),
    ("tests", include_str!("../ui/icons/tests.svg")),
    ("up", include_str!("../ui/icons/up.svg")),
];

/// The icons as one inline SVG sprite (`<use href="#i-live"/>`), so they take `currentColor`.
fn sprite() -> String {
    let mut out = String::from(r#"<svg class="sprite" width="0" height="0" aria-hidden="true">"#);
    for (name, svg) in ICONS {
        let Some(start) = svg.find("<svg") else { continue };
        let open_end = svg[start..].find('>').map(|i| start + i).unwrap_or(start);
        let attrs: String = svg[start + 4..open_end]
            .split_whitespace()
            .filter(|a| !a.starts_with("xmlns") && !a.starts_with("width") && !a.starts_with("height"))
            .collect::<Vec<_>>()
            .join(" ");
        let inner = svg[open_end + 1..].trim_end().trim_end_matches("</svg>");
        out.push_str(&format!(r#"<symbol id="i-{name}" {attrs}>{inner}</symbol>"#));
    }
    out.push_str("</svg>");
    out
}

async fn index() -> Response {
    let html = include_str!("../ui/index.html").replace("<!--SPRITE-->", &sprite());
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

fn static_file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "app.css" => ("text/css; charset=utf-8", include_bytes!("../ui/app.css")),
        "app.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/app.js")),
        "unlock.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/unlock.js")),
        "components.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/components.js")),
        "shell.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/shell.js")),
        "appswitch.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/appswitch.js")),
        "history.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/history.js")),
        "memory.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/memory.js")),
        "fix.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/fix.js")),
        "iphone.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/iphone.js")),
        "apps.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/apps.js")),
        "map.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/map.js")),
        "models.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/models.js")),
        "agents.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/agents.js")),
        "logo.svg" => ("image/svg+xml", include_bytes!("../ui/logo.svg")),
        "fonts/bricolage-grotesque-600.woff2" => ("font/woff2", include_bytes!("../ui/fonts/bricolage-grotesque-600.woff2")),
        "fonts/bricolage-grotesque-700.woff2" => ("font/woff2", include_bytes!("../ui/fonts/bricolage-grotesque-700.woff2")),
        "fonts/ibm-plex-sans-400.woff2" => ("font/woff2", include_bytes!("../ui/fonts/ibm-plex-sans-400.woff2")),
        "fonts/ibm-plex-sans-500.woff2" => ("font/woff2", include_bytes!("../ui/fonts/ibm-plex-sans-500.woff2")),
        "fonts/ibm-plex-sans-600.woff2" => ("font/woff2", include_bytes!("../ui/fonts/ibm-plex-sans-600.woff2")),
        "fonts/jetbrains-mono-400.woff2" => ("font/woff2", include_bytes!("../ui/fonts/jetbrains-mono-400.woff2")),
        "fonts/jetbrains-mono-500.woff2" => ("font/woff2", include_bytes!("../ui/fonts/jetbrains-mono-500.woff2")),
        "fonts/LICENSE-bricolage-grotesque.txt" => ("text/plain; charset=utf-8", include_bytes!("../ui/fonts/bricolage-grotesque-OFL.txt")),
        "fonts/LICENSE-ibm-plex-sans.txt" => ("text/plain; charset=utf-8", include_bytes!("../ui/fonts/ibm-plex-sans-OFL.txt")),
        "fonts/LICENSE-jetbrains-mono.txt" => ("text/plain; charset=utf-8", include_bytes!("../ui/fonts/jetbrains-mono-OFL.txt")),
        _ => return None,
    })
}

/// Only the files listed above: a path is a key, never a file system lookup.
async fn asset(axum::extract::Path(path): axum::extract::Path<String>) -> Response {
    match static_file(&path) {
        Some((ty, body)) => ([(header::CONTENT_TYPE, ty)], body).into_response(),
        None => refuse(StatusCode::NOT_FOUND, "no such file"),
    }
}

// ---- settings -----------------------------------------------------------------------------

fn kind(key: &str) -> &'static str {
    if config::LISTS.contains(&key) {
        "list"
    } else if config::FLAGS.contains(&key) {
        "flag"
    } else if matches!(key, "state_expire_days" | "max_steps" | "test_timeout") {
        "number"
    } else {
        "text"
    }
}

fn shown(key: &str, v: &str) -> Value {
    match kind(key) {
        "list" => json!(v.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>()),
        "flag" => json!(!matches!(v.trim().to_lowercase().as_str(), "0" | "false" | "no" | "off")),
        "number" => v.trim().parse::<u64>().map(|n| json!(n)).unwrap_or(json!(v)),
        _ => json!(v),
    }
}

async fn settings() -> Response {
    // A file that does not parse: say so, and show nothing as if it were the settings in force.
    if let Err(e) = config::check() {
        return axum::Json(json!({ "path": config::path().display().to_string(), "error": e, "settings": [] })).into_response();
    }
    let list: Vec<Value> = KEYS
        .iter()
        .filter_map(|k| config::setting(k))
        .map(|s| {
            let (value, source) = match config::current(s.key) {
                Source::Env(v) => (shown(s.key, &v), "env"),
                Source::File(v) => (shown(s.key, &v), "file"),
                Source::Default => (Value::Null, "default"),
            };
            json!({ "key": s.key, "help": s.help, "kind": kind(s.key), "value": value, "source": source, "env": format!("FASTPILOT_{}", s.key.to_uppercase()) })
        })
        .collect();
    let defaults = json!({
        "model_replay": crate::run::DEFAULT_REPLAY,
        "model_explore": crate::run::DEFAULT_EXPLORE,
        "max_steps": 30,
        "test_timeout": 30,
        "state_expire_days": 30,
        // v0.3.2: the lists in force while the key is not set (`default` in block_actions too).
        "block_actions": fastpilot_core::policy::DEFAULT_BLOCKED,
        "confirm_actions": fastpilot_core::policy::DEFAULT_CONFIRM,
    });
    axum::Json(json!({ "path": config::path().display().to_string(), "settings": list, "defaults": defaults })).into_response()
}

/// Why an item of a list setting is not valid there (the page's own checks; `config set` and
/// the file are checked by fastpilot itself).
fn bad_item(key: &str, item: &str) -> Option<String> {
    match key {
        "allowed_domains" => {
            let host = item.strip_prefix("*.").unwrap_or(item);
            let ok = !host.is_empty()
                && host.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
                && !item.contains("://");
            (!ok).then(|| format!("\"{item}\" is not a domain name: write the host only, for example shop.com or *.shop.com (no https:// and no path)"))
        }
        "vars" => {
            let ok = item.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && item.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ok {
                Some(format!("\"{item}\" is not a variable name: letters, digits and _ only, for example DEMO_PASS"))
            } else if item.to_ascii_uppercase().starts_with("FASTPILOT_") {
                Some(format!("\"{item}\" is one of fastpilot's own settings, not a secret a flow may read"))
            } else {
                None
            }
        }
        "upload_dirs" => (!(item.starts_with('/') || item.starts_with("~/"))).then(|| format!("\"{item}\": write the full folder, for example ~/fastpilot/fixtures or /Users/name/fixtures")),
        "confirm_actions" | "block_actions" => (item.chars().count() > 60).then(|| "the word is too long (60 characters at most)".to_owned()),
        _ => None,
    }
}

async fn change(axum::Json(body): axum::Json<Value>) -> Response {
    if let Err(e) = config::check() {
        return refuse(StatusCode::CONFLICT, &format!("the settings file is damaged; fix it before saving: {e}"));
    }
    let Some(key) = body["key"].as_str().filter(|k| KEYS.contains(k)) else {
        return refuse(StatusCode::BAD_REQUEST, "this setting cannot be changed here");
    };
    if std::env::var(format!("FASTPILOT_{}", key.to_uppercase())).is_ok() {
        return refuse(
            StatusCode::CONFLICT,
            &format!("`{key}` is set in the environment (FASTPILOT_{}), which wins over the settings file: change it there", key.to_uppercase()),
        );
    }
    let value = match &body["value"] {
        Value::Null => None,
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) => Some(s.trim().to_owned()),
        // Emptied on purpose ("Kosongkan"): the built-in lists are off. `null` ("Kembalikan ke
        // bawaan") removes the key, which brings them back.
        Value::Array(items) if items.is_empty() && matches!(key, "block_actions" | "confirm_actions") => Some(String::new()),
        Value::Array(items) if items.is_empty() => None,
        Value::Array(items) => {
            let items: Vec<&str> = items.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).collect();
            if items.iter().any(|s| s.contains(',')) {
                return refuse(StatusCode::BAD_REQUEST, "an item cannot contain a comma");
            }
            if let Some(why) = items.iter().find_map(|i| bad_item(key, i)) {
                return refuse(StatusCode::BAD_REQUEST, &why);
            }
            (!items.is_empty()).then(|| items.join(","))
        }
        Value::Object(_) => return refuse(StatusCode::BAD_REQUEST, "unknown value"),
    };
    match config::write(key, value.as_deref()) {
        Ok(_) => settings().await,
        Err(e) => refuse(StatusCode::BAD_REQUEST, &e),
    }
}

// ---- device (doctor) ----------------------------------------------------------------------

async fn doctor_api(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let areas: Vec<&str> = match q.get("area").map(String::as_str) {
        Some("web") => vec!["web"],
        Some("android") => vec!["android"],
        Some("ios") => vec!["ios"],
        Some("run") => vec!["run"],
        _ => vec!["web", "android", "ios", "run"],
    };
    let checks: Vec<Value> = doctor::checks(&areas)
        .await
        .into_iter()
        .map(|c| {
            json!({
                "area": c.area,
                "name": c.name,
                "status": match c.status { doctor::Status::Ok => "ok", doctor::Status::Warn => "warn", doctor::Status::Fail => "fail" },
                // The page shows no file paths or device ids (FastTest M3); the terminal does.
                "detail": c.screen.clone().unwrap_or_else(|| c.detail.clone()),
                "hint": c.screen_hint.clone().or_else(|| c.hint.clone()),
                "setup": (!c.fixes.is_empty()).then(|| format!("fastpilot setup {}", c.area)),
                "action": c.action,
            })
        })
        .collect();
    axum::Json(json!({ "checks": checks })).into_response()
}

// ---- live (C7a) ---------------------------------------------------------------------------

/// Running sessions of every fastpilot process, with the steps of their flows. The DevTools
/// address of the browser is not part of it: frames come from `/api/live/frames`.
async fn live_api() -> Response {
    *PAGE_SEEN.lock().unwrap_or_else(|p| p.into_inner()) = Some(std::time::Instant::now());
    let mine: Vec<(u32, String)> = takeovers().keys().cloned().collect();
    let sessions: Vec<Value> = fastpilot_core::live::read_all()
        .into_iter()
        .flat_map(|p| {
            let flows = p.flows.clone();
            let mine = mine.clone();
            p.sessions.into_iter().map(move |s| {
                let flow = s.flow.and_then(|id| flows.iter().find(|f| f.id == id)).map(|f| {
                    json!({ "started_ms": f.started_ms, "finished": f.finished, "steps": f.steps })
                });
                let controllable = can_control(p.pid);
                let by_me = mine.contains(&(p.pid, s.id.clone())) && s.taken_over_ms.is_some();
                let device = matches!(s.platform.as_str(), "android" | "ios");
                json!({
                    "pid": p.pid, "kind": p.kind, "agent": p.agent, "scheduled": p.scheduled, "id": s.id, "platform": s.platform, "started_ms": s.started_ms,
                    "watchable": s.screen.is_some() || (device && controllable),
                    "controllable": controllable && (s.screen.is_some() || device),
                    "taken_over_ms": s.taken_over_ms,
                    "taken_over_here": by_me,
                    "takeover_allowed": p.takeover,
                    "flow": flow,
                })
            })
        })
        .collect();
    // D10d: which agent each session works for, the queue, the limit and today's usage per agent.
    let agents = crate::agents::list();
    let named = |id: Option<&str>| {
        let a = agents.iter().find(|a| Some(a.id.as_str()) == id.or(Some(crate::agents::DEFAULT)))?;
        let (label, tested) = crate::agents::model_label(a);
        Some((a.name.clone(), label, tested))
    };
    let sessions: Vec<Value> = sessions
        .into_iter()
        .map(|mut s| {
            // V042: a session no agent started is not "My agent": say where it came from.
            if s["agent"].is_null() {
                s["agent_name"] = json!(match s["scheduled"].as_str() {
                    Some(name) => format!("Scheduled · {name}"),
                    None => "Started from the terminal".to_owned(),
                });
                return s;
            }
            if let Some((name, model, tested)) = named(s["agent"].as_str()) {
                s["agent_name"] = json!(name);
                s["model_label"] = json!(model);
                s["model_tested"] = json!(tested);
            }
            s
        })
        .collect();
    let claims = fastpilot_core::claim::entries();
    let queue: Vec<Value> = claims
        .iter()
        .filter(|e| e.waiting)
        .map(|e| json!({ "agent": named(e.agent.as_deref()).map(|n| n.0), "session": e.session, "platform": e.platform, "device": e.device.as_deref().and_then(|d| d.split_once(':')).map(|(_, d)| d), "since_ms": e.since_ms, "reason": e.reason }))
        .collect();
    let usage: Vec<Value> = crate::agents::usage_today()
        .into_iter()
        .map(|(id, u)| json!({ "agent": named(Some(&id)).map(|n| n.0).unwrap_or(id), "turns": u.turns, "tokens": u.input + u.output }))
        .collect();
    let running = claims.iter().filter(|e| !e.waiting).count();
    // PF5: tests running once per platform, a summary row each with one tile per platform.
    let side: Vec<Value> = fastpilot_core::live::read_all()
        .into_iter()
        .flat_map(|p| {
            let (pid, kind, scheduled) = (p.pid, p.kind, p.scheduled);
            p.side_by_side.into_iter().map(move |r| json!({ "pid": pid, "kind": kind, "scheduled": scheduled, "id": r.id, "title": r.title, "started_ms": r.started_ms, "tiles": r.tiles }))
        })
        .collect();
    axum::Json(json!({ "sessions": sessions, "queue": queue, "running": running, "limit": fastpilot_core::claim::max_parallel(), "limit_max": fastpilot_core::claim::MAX_PARALLEL, "limit_default": fastpilot_core::claim::DEFAULT_PARALLEL, "usage": usage, "side_by_side": side })).into_response()
}

/// `{limit}`: how many tests may run at once (D10d, `max_parallel`), set on the Live page.
async fn live_limit(axum::Json(body): axum::Json<Value>) -> Response {
    let n = body["limit"].as_u64().unwrap_or(0);
    match fastpilot_core::config::write("max_parallel", Some(&n.to_string())) {
        Ok(_) => axum::Json(json!({ "limit": n })).into_response(),
        Err(e) => refuse(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

const BOUNDARY: &str = "fpframe";

/// `?pid=&session=&fps=&w=`: the session's screen as `multipart/x-mixed-replace` JPEG frames,
/// at most `fps` (1–15) per second and `w` (160–1920) pixels wide. Read-only: a separate DevTools
/// connection that only screencasts; it ends when the page stops showing the stream.
async fn frames(Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let (Some(pid), Some(session)) = (q.get("pid").and_then(|p| p.parse::<u32>().ok()), q.get("session")) else {
        return refuse(StatusCode::BAD_REQUEST, "pid and session are required");
    };
    let fps = q.get("fps").and_then(|f| f.parse::<u64>().ok()).unwrap_or(2).clamp(1, 15);
    let width = q.get("w").and_then(|w| w.parse::<u32>().ok()).unwrap_or(480).clamp(160, 1920);
    let found = fastpilot_core::live::read_all().into_iter().filter(|p| p.pid == pid).flat_map(|p| p.sessions).find(|s| &s.id == session);
    let Some(found) = found else {
        // The page polls the list once a second: a session it still shows has just ended (E14).
        return refuse(StatusCode::GONE, RUN_FINISHED);
    };
    let Some(screen) = found.screen else {
        if matches!(found.platform.as_str(), "android" | "ios") && can_control(pid) {
            return device_frames(pid, session.clone(), fps.min(3));
        }
        return refuse(StatusCode::NOT_FOUND, "this session cannot be watched (your own Chrome that fastpilot attached to, or an older fastpilot process)");
    };
    let cast = match fastpilot_web::Screencast::start(&screen.ws, &screen.target, width, if width > 800 { 70 } else { 55 }).await {
        Ok(c) => c,
        Err(e) => return refuse(StatusCode::BAD_GATEWAY, &format!("the screen cannot be shown: {e}")),
    };
    let rx = cast.frames();
    let period = std::time::Duration::from_millis(1000 / fps);
    let frames = futures_util::stream::unfold((cast, rx, None::<tokio::time::Instant>), move |(cast, mut rx, last)| async move {
        // A new frame (waiting as long as the page is static), no more often than `fps`.
        rx.changed().await.ok()?;
        if let Some(last) = last {
            tokio::time::sleep_until(last + period).await;
        }
        let frame = rx.borrow_and_update().clone()?;
        // The boundary right after the frame: a browser shows a part once the next one starts,
        // and a static page sends no next frame.
        let mut part = format!("Content-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", frame.len()).into_bytes();
        part.extend_from_slice(&frame);
        part.extend_from_slice(format!("\r\n--{BOUNDARY}\r\n").as_bytes());
        Some((Ok::<_, std::io::Error>(part), (cast, rx, Some(tokio::time::Instant::now()))))
    });
    let first = futures_util::stream::once(async { Ok::<_, std::io::Error>(format!("--{BOUNDARY}\r\n").into_bytes()) });
    let stream = futures_util::StreamExt::chain(first, frames);
    let mut r = Response::new(Body::from_stream(stream));
    if let Ok(v) = HeaderValue::from_str(&format!("multipart/x-mixed-replace; boundary={BOUNDARY}")) {
        r.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    r
}

#[cfg(test)]
mod session_tests {
    use super::*;

    /// E3: a session cookie stops working after 12 hours, even with the browser left open; a
    /// forgotten browser's sessions end at once, others stay.
    #[test]
    fn sessions_end_after_12_hours_and_when_their_browser_is_forgotten() {
        let ui = Ui::new(1234).expect("ui");
        let fresh = ui.new_session(Some("b1".into())).expect("session");
        let other = ui.new_session(None).expect("session");
        let old = ui.new_session(None).expect("session");
        ui.sessions.lock().expect("lock").get_mut(&old).expect("old").at = std::time::Instant::now() - SESSION_TTL - std::time::Duration::from_secs(1);
        // Asleep: the monotonic clock stood still, the wall clock moved 13 hours.
        let slept = ui.new_session(None).expect("session");
        ui.sessions.lock().expect("lock").get_mut(&slept).expect("slept").wall = std::time::SystemTime::now() - SESSION_TTL - std::time::Duration::from_secs(3600);
        assert!(ui.session(&slept).is_none(), "12 hours on the wall clock, sleep included");
        assert!(ui.session(&fresh).is_some() && ui.session(&other).is_some());
        assert!(ui.session(&old).is_none(), "older than 12 hours");
        assert!(ui.session("0".repeat(64).as_str()).is_none());
        ui.drop_browsers(&["b1".to_owned()]);
        assert!(ui.session(&fresh).is_none() && ui.session(&other).is_some(), "only the forgotten browser's session ends");
        // Forget all: every session but the one that asked ends, remembered or not (#178 L4).
        let me = ui.new_session(None).expect("session");
        ui.drop_all_but(&me);
        assert!(ui.session(&me).is_some() && ui.session(&other).is_none());
    }
}

#[cfg(all(test, unix))]
mod device_frame_tests {
    use super::*;

    /// A fake run process: its live record (with `session` when `alive`) and a control socket
    /// that answers every request with `answer`. Returns how many requests came.
    fn fake_run(dir: &std::path::Path, pid: u32, alive: bool, answer: Value) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
        let sessions = if alive { json!([{ "id": "android1", "platform": "android", "started_ms": 1 }]) } else { json!([]) };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let rec = json!({ "pid": pid, "kind": "mcp", "updated_ms": now, "sessions": sessions, "flows": [] });
        std::fs::write(dir.join(format!("{pid}.json")), rec.to_string()).expect("live record");
        let path = dir.join(format!("{pid}.sock"));
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path).expect("bind");
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            while let Ok((s, _)) = listener.accept().await {
                let (r, mut w) = s.into_split();
                let mut line = String::new();
                let _ = tokio::io::BufReader::new(r).read_line(&mut line).await;
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = w.write_all(format!("{answer}\n").as_bytes()).await;
            }
        });
        asked
    }

    async fn body_of(pid: u32) -> String {
        let r = device_frames(pid, "android1".into(), 3);
        let bytes = axum::body::to_bytes(r.into_body(), usize::MAX).await.expect("body");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Security L29: a quoted device error is masked, kept on one line and capped; an empty one
    /// drops the parentheses.
    #[test]
    fn a_quoted_device_error_is_one_plain_line() {
        let NoFrame::Busy(t) = no_frame("adb:\r\n--fpframe\x07 failed", true) else { panic!() };
        assert_eq!(t, "the device could not take a screenshot (adb:--fpframe failed). Try again in a moment");
        let NoFrame::Busy(t) = no_frame(&"x".repeat(500), true) else { panic!() };
        assert!(t.contains(&format!("({})", "x".repeat(200))) && !t.contains(&"x".repeat(201)), "{t}");
        assert_eq!(no_frame(" \n", true), NoFrame::Busy("the device could not take a screenshot. Try again in a moment".into()));
        assert_eq!(no_frame("session `a` is gone", true), NoFrame::Finished);
        assert_eq!(no_frame("adb: device offline", false), NoFrame::Finished);
    }

    /// E14 (v0.7.4): when no device picture could come, the stream ended silently and Live showed
    /// only "no picture from this session". The stream now ends with the reason in plain words, a
    /// lasting reason without retries, and an ended session as "This run has finished." (not an
    /// error).
    #[test]
    fn a_frame_stream_without_pictures_ends_with_its_reason() {
        let dir = std::env::temp_dir().join(format!("fdd-e14-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        // SAFETY: test-only; no other test in this binary reads FASTPILOT_LIVE_DIR.
        unsafe { std::env::set_var("FASTPILOT_LIVE_DIR", &dir) };
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime");
        rt.block_on(async {
            // The run process refuses this dashboard: the reason, at once, asked only once.
            let asked = fake_run(&dir, 4_000_001, true, json!({ "ok": false, "error": "only fastpilot ui may use this socket: start `fastpilot ui` from the same installation" }));
            let body = body_of(4_000_001).await;
            assert!(body.contains("X-Fastpilot-End: error") && body.contains("different copies of fastpilot"), "{body}");
            assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "a lasting reason is not retried");

            // The device fails to take a screenshot: tried three times, then its error.
            let asked = fake_run(&dir, 4_000_002, true, json!({ "ok": false, "error": "adb: device offline" }));
            let body = body_of(4_000_002).await;
            assert!(body.contains("X-Fastpilot-End: error") && body.contains("the device could not take a screenshot (adb: device offline). Try again in a moment"), "{body}");
            assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);

            // The session has ended in the run process: finished, not an error.
            fake_run(&dir, 4_000_003, true, json!({ "ok": false, "error": "session `android1` is gone" }));
            let body = body_of(4_000_003).await;
            assert!(body.contains("X-Fastpilot-End: finished") && body.contains(RUN_FINISHED), "{body}");

            // The run process has stopped (no socket, session no longer listed): finished too.
            fake_run(&dir, 4_000_004, false, json!({ "ok": false }));
            let _ = std::fs::remove_file(dir.join("4000004.sock"));
            let body = body_of(4_000_004).await;
            assert!(body.contains("X-Fastpilot-End: finished") && body.contains(RUN_FINISHED), "{body}");

            // Pictures still pass through.
            use base64::Engine;
            fake_run(&dir, 4_000_005, true, json!({ "ok": true, "jpeg": base64::engine::general_purpose::STANDARD.encode(b"\xff\xd8jpeg") }));
            let r = device_frames(4_000_005, "android1".into(), 3);
            let mut s = r.into_body().into_data_stream();
            let mut seen = Vec::new();
            while let Some(Ok(b)) = futures_util::StreamExt::next(&mut s).await {
                seen.extend_from_slice(&b);
                if seen.windows(10).any(|w| w == b"image/jpeg") {
                    break;
                }
            }
            assert!(String::from_utf8_lossy(&seen).contains("Content-Type: image/jpeg"));
        });
        // A session the page still shows but the run no longer lists: 410 with the same words.
        let r = rt.block_on(frames(Query([("pid".to_owned(), "4000004".to_owned()), ("session".to_owned(), "android1".to_owned())].into_iter().collect())));
        assert_eq!(r.status(), StatusCode::GONE);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
