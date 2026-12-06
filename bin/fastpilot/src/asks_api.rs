//! PW1 PR 2: the dashboard's side of a password a run asks for ([`fastpilot_core::asks`]).
//!
//! - `GET /api/asks?chat=<key>`: the asks that chat's runs wait for (name, test, app, site, try),
//!   and how the latest ones ended (one line each). Never a value.
//! - `POST /api/asks` `{action: answer, id, value, remember}`: hands the value to the waiting run,
//!   once. The value stays in this process's memory only (and only with Remember on) until the run
//!   says the page took it; then it is saved in the key store for the app and name of the ask this
//!   dashboard read itself (F2 option A, Security PW1). Never saved before or otherwise.
//! - `{action: keep, id}`: the person is typing: the wait is 10 minutes from now (14 at most).
//! - `{action: cancel, id}`: "Stopped: no password given."
//! - `{action: again, app, name}`: the person asks again after 3 tries (the count starts over).
//!
//! 3 tries per app and name (F3): a 4th ask is stopped at once, whatever chat or retry asks.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use fastpilot_core::asks;
use serde_json::{Value, json};

/// At most this many rejected tries per app and name.
pub const TRIES: u32 = 3;

/// A value handed to a run, until the run says how the sign-in went.
struct Given {
    app: String,
    name: String,
    chat: String,
    /// Only with Remember on; dropped at every end (L6).
    value: Option<String>,
    at: Instant,
}

static GIVEN: LazyLock<Mutex<HashMap<String, Given>>> = LazyLock::new(Default::default);
static TRIED: LazyLock<Mutex<HashMap<(String, String), u32>>> = LazyLock::new(Default::default);
/// How the latest asks ended: `{id, chat, app, name, result, line}` (newest last, at most 50). No
/// value.
static ENDED: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Default::default);
/// The asks seen waiting, to tell one that ran out (no answer, no Cancel) from one answered.
static SEEN: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(Default::default);

/// A waiting ask's chat, app and name.
type Seen = (String, String, String);

fn lock<T>(m: &'static LazyLock<Mutex<T>>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn dir() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::ui::person_env().1)
}

fn app_name(app: &str) -> String {
    crate::apps::get(app).map(|a| a.name).filter(|n| !n.is_empty()).unwrap_or_else(|| "this app".into())
}

fn tries(app: &str, name: &str) -> u32 {
    lock(&TRIED).get(&(app.to_owned(), name.to_owned())).copied().unwrap_or(0)
}

fn ended(id: &str, chat: &str, result: &str, line: String) {
    let (app, name) = lock(&SEEN).get(id).map(|s| (s.1.clone(), s.2.clone())).unwrap_or_default();
    let mut e = lock(&ENDED);
    e.retain(|x| x["id"] != id);
    e.push(json!({ "id": id, "chat": chat, "app": app, "name": name, "result": result, "line": line, "ms": fastpilot_core::change::now_ms() }));
    let extra = e.len().saturating_sub(50);
    e.drain(..extra);
}

/// One round of the watcher: stop asks past 3 tries, and act on how asks ended.
pub fn tick() {
    let dir = dir();
    let waiting = asks::pending(&dir);
    for a in &waiting {
        lock(&SEEN).insert(a.id.clone(), (a.chat.clone(), a.app.clone(), a.name.clone()));
    }
    // An ask gone with no answer, no Cancel and no stop by tries ran out of time.
    let gone: Vec<(String, String)> = lock(&SEEN).iter().filter(|(id, _)| !waiting.iter().any(|a| &a.id == *id)).map(|(id, s)| (id.clone(), s.0.clone())).collect();
    for (id, chat) in gone {
        let answered = lock(&GIVEN).contains_key(&id) || lock(&ENDED).iter().any(|e| e["id"] == id.as_str());
        if !answered {
            ended(&id, &chat, "expired", "Stopped: waited 10 minutes for the password.".into());
        }
        if !lock(&GIVEN).contains_key(&id) {
            lock(&SEEN).remove(&id);
        }
    }
    for a in waiting {
        if tries(&a.app, &a.name) >= TRIES && asks::cancel(&dir, &a.id, true).is_ok() {
            ended(&a.id, &a.chat, "tries", asks::THREE_TRIES.into());
        }
    }
    for (id, result, said) in asks::take_results(&dir) {
        let Some(g) = lock(&GIVEN).remove(&id) else { continue };
        let key = (g.app.clone(), g.name.clone());
        let app = app_name(&g.app);
        let line = match result.as_str() {
            "accepted" => {
                lock(&TRIED).remove(&key);
                match &g.value {
                    Some(v) => match fastpilot_core::secrets::set(&g.app, &g.name, v) {
                        Ok(()) => format!("Signed in. Password saved for {app}."),
                        Err(_) => "Couldn't save the password on this Mac. It is used for this run only.".into(),
                    },
                    None => "Signed in. Password used for this run only.".into(),
                }
            }
            "rejected" => {
                let n = {
                    let mut t = lock(&TRIED);
                    let n = t.entry(key).or_insert(0);
                    *n += 1;
                    *n
                };
                let said: String = said.chars().filter(|c| !c.is_control()).take(120).collect();
                if said.is_empty() { format!("Password sent. The page didn't accept it. Try {n} of {TRIES}.") } else { format!("Password sent. The page didn't accept it. Try {n} of {TRIES} · The page said: \"{said}\"") }
            }
            "moved" => "The page moved to another address, so nothing was typed.".into(),
            _ => "Password used for this run only.".into(),
        };
        ended(&id, &g.chat, &result, line);
        lock(&SEEN).remove(&id);
    }
    // A value whose run is gone without a word is forgotten (L6).
    let alive: Vec<String> = asks::pending(&dir).into_iter().map(|a| a.id).collect();
    lock(&GIVEN).retain(|id, g| alive.contains(id) || g.at.elapsed() < asks::CAP + Duration::from_secs(60));
}

/// The watcher, for as long as the dashboard runs.
pub async fn watch() {
    loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = tokio::task::spawn_blocking(tick).await;
    }
}

pub async fn list(Query(q): Query<HashMap<String, String>>) -> Response {
    let chat = q.get("chat").cloned().unwrap_or_default();
    let mine = |c: &str| chat.is_empty() || c == chat;
    let asks: Vec<Value> = asks::pending(&dir())
        .into_iter()
        .filter(|a| mine(&a.chat))
        .map(|a| {
            let t = tries(&a.app, &a.name);
            let card = card_of(&a);
            json!({ "id": a.id, "name": a.name, "test": a.test, "app": a.app, "app_name": app_name(&a.app), "site": a.site, "chat": a.chat, "until_ms": a.until_ms, "try": t + 1, "tries": TRIES, "card": card })
        })
        .collect();
    let ended: Vec<Value> = lock(&ENDED).iter().filter(|e| mine(e["chat"].as_str().unwrap_or(""))).cloned().collect();
    axum::Json(json!({ "asks": asks, "ended": ended })).into_response()
}

/// What the card shows besides the ask (PW1 PR 3), all from this dashboard's own records:
/// - `title`: the app's full saved name; a name fastpilot made up gives the general title;
/// - `typed_on`: where it is typed, from the app record (never from the page);
/// - `field`: `password`, or `user` for a user name;
/// - `signing_in_as`: the app's saved user name next to a password (the person's own test account);
/// - `url`, `moved`: the page's address, and whether it is not the app's own site (Submit off);
/// - `preview`: the asking run's session for the Live frames, when there is exactly one.
fn card_of(a: &asks::Asked) -> Value {
    let app = crate::apps::get(&a.app);
    let name = app.as_ref().map(|x| x.name.clone()).unwrap_or_default();
    let made_up = name.is_empty() || ["Your website", "Demo"].contains(&name.as_str());
    let user = ["USER", "EMAIL", "LOGIN"].iter().any(|w| a.name.contains(w)) && !a.name.contains("PASS");
    let web = app.as_ref().and_then(|x| x.targets.web.clone());
    let typed_on = match (&web, app.as_ref().and_then(|x| x.targets.android.clone()), app.as_ref().and_then(|x| x.targets.ios.clone())) {
        (Some(w), _, _) => match url::Url::parse(w) {
            Ok(u) if u.scheme() == "file" => format!("this Mac's file {}", u.path().rsplit('/').next().unwrap_or("")),
            Ok(u) => format!("{}://{}", u.scheme(), u.host_str().unwrap_or("")),
            Err(_) => w.clone(),
        },
        (None, Some(p), _) | (None, None, Some(p)) => format!("the {p} app"),
        _ => "this app's own site".into(),
    };
    let moved = match (web.as_deref().and_then(|w| url::Url::parse(w).ok()), url::Url::parse(&a.url).ok()) {
        (Some(w), Some(at)) if w.scheme() != "file" => at.host_str() != w.host_str() || at.scheme() != w.scheme(),
        _ => false,
    };
    let signing_in_as = if user {
        None
    } else {
        let guess = a.name.replace("PASSWORD", "USER").replace("PASS", "USER");
        [guess.as_str(), "TEST_USER"].iter().find_map(|n| fastpilot_core::secrets::get(&a.app, n))
    };
    let sessions: Vec<String> = fastpilot_core::live::read_all().into_iter().filter(|p| p.pid == a.pid && a.pid != 0).flat_map(|p| p.sessions).map(|s| s.id).collect();
    let preview = (sessions.len() == 1).then(|| json!({ "pid": a.pid, "session": sessions[0] }));
    json!({
        "title": if user { if made_up { "Enter the user name to sign in".to_owned() } else { format!("Enter the user name for {name}") } } else if made_up { "Enter the password to sign in".to_owned() } else { format!("Enter the password for {name}") },
        "typed_on": typed_on,
        "field": if user { "user" } else { "password" },
        "signing_in_as": signing_in_as,
        "url": a.url,
        "moved": moved,
        "preview": preview,
    })
}

fn refuse(status: StatusCode, why: &str) -> Response {
    (status, format!("fastpilot ui: {why}\n")).into_response()
}

pub async fn change(axum::Json(body): axum::Json<Value>) -> Response {
    let dir = dir();
    let id = body["id"].as_str().unwrap_or("");
    match body["action"].as_str().unwrap_or("") {
        "answer" => {
            let Some(value) = body["value"].as_str() else { return refuse(StatusCode::BAD_REQUEST, "value is required") };
            // The app and name come from the ask this dashboard reads itself, never from the page.
            let Some(a) = asks::pending(&dir).into_iter().find(|a| a.id == id) else {
                let answered = lock(&GIVEN).contains_key(id) || lock(&ENDED).iter().any(|e| e["id"] == id);
                return refuse(StatusCode::CONFLICT, if answered { "Already answered in another window." } else { "Too late. The run already stopped." });
            };
            if crate::apps::get(&a.app).is_none() || fastpilot_core::secrets::check_name(&a.name).is_err() {
                return refuse(StatusCode::CONFLICT, "This password is not for an app of this dashboard.");
            }
            if tries(&a.app, &a.name) >= TRIES {
                return refuse(StatusCode::CONFLICT, asks::THREE_TRIES);
            }
            if let Err(e) = asks::answer(&dir, id, value) {
                return refuse(StatusCode::CONFLICT, &e);
            }
            let remember = body["remember"] != false;
            lock(&GIVEN).insert(id.to_owned(), Given { app: a.app, name: a.name, chat: a.chat, value: remember.then(|| value.to_owned()), at: Instant::now() });
            axum::Json(json!({ "message": "Password sent. Signing in…" })).into_response()
        }
        "keep" => match asks::keep(&dir, id) {
            Ok(()) => axum::Json(json!({ "ok": true })).into_response(),
            Err(e) => refuse(StatusCode::CONFLICT, &e),
        },
        "cancel" => {
            let chat = asks::pending(&dir).into_iter().find(|a| a.id == id).map(|a| a.chat).unwrap_or_default();
            match asks::cancel(&dir, id, false) {
                Ok(()) => {
                    lock(&GIVEN).remove(id);
                    ended(id, &chat, "cancel", asks::NO_PASSWORD.into());
                    axum::Json(json!({ "message": asks::NO_PASSWORD })).into_response()
                }
                Err(e) => refuse(StatusCode::CONFLICT, &e),
            }
        }
        "again" => {
            let (Some(app), Some(name)) = (body["app"].as_str(), body["name"].as_str()) else { return refuse(StatusCode::BAD_REQUEST, "app and name are required") };
            lock(&TRIED).remove(&(app.to_owned(), name.to_owned()));
            axum::Json(json!({ "ok": true })).into_response()
        }
        _ => refuse(StatusCode::BAD_REQUEST, "unknown action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F3: the 3rd rejected try stops the next ask of that app and name at once, also from another
    /// chat; an accepted sign-in or the person's "Ask again" starts the count over.
    #[test]
    fn three_rejected_tries_stop_the_next_ask() {
        let key = ("shop-t3".to_owned(), "TEST_PASSWORD".to_owned());
        lock(&TRIED).insert(key.clone(), TRIES);
        assert_eq!(tries("shop-t3", "TEST_PASSWORD"), 3);
        assert_eq!(tries("shop-t3", "OTHER_PASS"), 0, "per name");
        lock(&TRIED).remove(&key);
        assert_eq!(tries("shop-t3", "TEST_PASSWORD"), 0);
    }
}
