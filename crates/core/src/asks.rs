//! PW1: a test password a person types while the run waits at the step that needs it.
//!
//! Like E1's one-time codes ([`crate::codes`]), and in the same owner-only folder, only a run that
//! a person started from the dashboard can ask ([`asking`]: the dashboard gives
//! [`crate::codes::ENV`] to those runs only, never to a schedule). The run writes `<id>.ask`: the
//! password's name, the test, the app and its site, the chat. It never holds a value. The dashboard
//! writes `<id>.answer` once (`create_new`); the run reads it verbatim, deletes both files, masks
//! the value and keeps it to the app's own site (S-1), then checks the place it types into again
//! right before typing (Security PW1 M1).
//!
//! After typing, the first check of the run says whether the page took it ([`checked`]):
//! `<id>.result` is `accepted` only when the check passed and no password field is on screen any
//! more (L3), `rejected` when it failed with one still there. The dashboard saves a password only
//! on `accepted` (PR 2). A saved password the page rejected is marked "not working" and never typed
//! again without the person entering it anew.

use std::path::Path;
use std::time::{Duration, Instant};

/// How long a run waits since the person last typed in the card (the dashboard moves `until_ms`).
pub const WAIT: Duration = Duration::from_secs(600);

/// The longest wait from the ask, whatever the card says (Security PW1 L5).
pub const CAP: Duration = Duration::from_secs(14 * 60);

/// The longest password taken from an answer (Security PW1 L6).
pub const MAX_VALUE: usize = 1024;

/// How a step's error starts when the person ended the wait (Cancel, 3 tries, 10 minutes): the
/// test stops there, with no other attempt (see [`ended`]).
pub const STOPPED: &str = "Stopped: ";

/// The lines a stopped ask ends with (HANDOFF-PW1 §4).
pub const NO_PASSWORD: &str = "Stopped: no password given.";
pub const THREE_TRIES: &str = "Stopped: the password didn't work 3 times. Check the account, then ask again.";

/// How many asks ended without a password in this process. The run trusts [`STOPPED`] in a step's
/// error only when this went up during that step, so a page's own text cannot end a test.
static ENDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// See [`ENDED`].
pub fn ended() -> u64 {
    ENDED.load(std::sync::atomic::Ordering::SeqCst)
}

/// Does this run have a person to ask? Only runs the dashboard started for a person (a Chat turn,
/// Run now, run on all platforms) get the ask folder; schedules and terminal runs never do (L2).
pub fn asking() -> bool {
    crate::codes::dir().is_some()
}

/// The password the person entered for an ask.
pub struct Answer {
    pub id: String,
    pub value: String,
}

/// How an ask ended, for the dashboard (never with a value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The first check after typing passed and no password field is on screen.
    Accepted,
    /// The first check after typing failed with a password field still on screen.
    Rejected,
    /// The page or the app in front changed during the wait: nothing was typed.
    Moved,
    /// Anything else: the run cannot tell, so nothing is saved.
    Unknown,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Outcome::Accepted => "accepted",
            Outcome::Rejected => "rejected",
            Outcome::Moved => "moved",
            Outcome::Unknown => "unknown",
        }
    }
}

/// Wait for the person to enter the password `name` in the dashboard. `at`: the address of the
/// page it will be typed on (shown under the card's preview, PW1 F6).
pub fn ask(name: &str, at: Option<&str>) -> Result<Answer, String> {
    let Some(dir) = crate::codes::dir().filter(|_| asking()) else { return Err(no_one(name)) };
    let Some(scope) = crate::secrets::scope() else {
        return Err(format!("setup needed: the test needs the password {name}; no app is in use, so fastpilot does not ask for it; nothing was typed"));
    };
    let site = [scope.web.as_deref().and_then(|w| url::Url::parse(w).ok()).and_then(|u| u.host_str().map(str::to_owned)), scope.android.clone(), scope.ios.clone()].into_iter().flatten().next().unwrap_or_default();
    let what = serde_json::json!({
        "kind": "password",
        "name": name,
        "test": crate::codes::test_title(),
        "app": scope.app,
        "site": site,
        "chat": std::env::var("FASTPILOT_CHAT").unwrap_or_default(),
        // The card shows this run's session screen as the preview (Live frames of this process).
        "pid": std::process::id(),
        "url": at.unwrap_or(""),
    });
    // Tests shorten the wait; nothing lengthens it.
    let wait = std::env::var("FASTPILOT_CODE_WAIT_MS").ok().and_then(|v| v.parse().ok()).map(Duration::from_millis).map_or(WAIT, |w| w.min(WAIT));
    let run = || ask_in(&dir, name, what.clone(), wait);
    match tokio::runtime::Handle::try_current() {
        Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(run),
        _ => run(),
    }
}

fn no_one(name: &str) -> String {
    format!(
        "setup needed: the test needs the password {name} and it is not saved for this app. The user sets it once in the dashboard (ask for it in Chat, or Settings › Secrets); nothing was typed"
    )
}

fn ask_in(dir: &Path, name: &str, mut what: serde_json::Value, wait: Duration) -> Result<Answer, String> {
    let failed = |why: String| format!("setup needed: the test needs the password {name}: {why}; nothing was typed");
    crate::codes::ensure_dir(dir).map_err(|e| failed(format!("the dashboard cannot ask for it ({e})")))?;
    let id = crate::change::random_id(16);
    let (ask, answer) = (dir.join(format!("{id}.ask")), dir.join(format!("{id}.answer")));
    let now = crate::change::now_ms();
    what["created_ms"] = now.into();
    what["until_ms"] = (now + wait.as_millis() as u64).into();
    crate::codes::create_private(&ask, &what.to_string()).map_err(|e| failed(format!("the dashboard cannot ask for it ({e})")))?;
    let cap = Instant::now() + CAP;
    let cancel = dir.join(format!("{id}.cancel"));
    let got = loop {
        if let Some(v) = read_answer(&answer) {
            break Some(v);
        }
        // The person pressed Cancel (or Stop), or the dashboard stopped asking after 3 tries.
        if let Ok(why) = std::fs::read_to_string(&cancel) {
            for f in [&ask, &answer, &cancel] {
                let _ = std::fs::remove_file(f);
            }
            ENDED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Err(if why.trim() == "tries" { THREE_TRIES } else { NO_PASSWORD }.to_owned());
        }
        // The card moves `until_ms` while the person types (from the last key, PR 2); never past CAP.
        let until = std::fs::read_to_string(&ask).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["until_ms"].as_u64()).unwrap_or(0);
        if crate::change::now_ms() >= until || Instant::now() >= cap {
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let _ = std::fs::remove_file(&ask);
    let _ = std::fs::remove_file(&answer);
    match got {
        Some(value) => {
            // Masked everywhere from now on, and typed only on the app's own site (S-1).
            crate::dsl::keep_on_site(&value);
            Ok(Answer { id, value })
        }
        None => {
            let _ = std::fs::remove_file(&cancel);
            ENDED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let m = wait.as_secs().div_ceil(60).max(1);
            Err(format!("{STOPPED}waited {m} minute{} for the password.", if m == 1 { "" } else { "s" }))
        }
    }
}

/// An answer as the dashboard wrote it: a plain owner file, at most [`MAX_VALUE`] bytes, one line,
/// read verbatim (spaces kept). Anything else is removed and the run goes on waiting.
fn read_answer(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let ok = meta.file_type().is_file() && meta.len() as usize <= MAX_VALUE;
    let value = ok.then(|| std::fs::read_to_string(path).ok()).flatten().filter(|v| crate::secrets::check_value(v).is_ok());
    if value.is_none() {
        let _ = std::fs::remove_file(path);
    }
    value
}

/// A password a run is waiting for: its id, name, test, app, site and chat. Never a value.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Asked {
    pub id: String,
    pub name: String,
    pub test: String,
    pub app: String,
    pub site: String,
    pub chat: String,
    pub until_ms: u64,
    /// The asking run's process, for the preview (Live frames).
    pub pid: u32,
    /// The page's address when it asked (not trusted for anything but display).
    pub url: String,
}

/// The passwords runs wait for now in `dir`, oldest first. An answer whose ask is gone is removed.
pub fn pending(dir: &Path) -> Vec<Asked> {
    let now = crate::change::now_ms();
    let mut out: Vec<Asked> = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let file = path.file_name().and_then(|f| f.to_str()).unwrap_or("").to_owned();
        if let Some(id) = file.strip_suffix(".answer") {
            if !dir.join(format!("{id}.ask")).exists() {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let Some(id) = file.strip_suffix(".ask").filter(|id| crate::codes::valid_id(id)) else { continue };
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Some(v) = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|v| v["kind"] == "password") else { continue };
        let until = v["until_ms"].as_u64().unwrap_or(0);
        if until <= now || dir.join(format!("{id}.answer")).exists() {
            continue;
        }
        let name = v["name"].as_str().unwrap_or("");
        if crate::secrets::check_name(name).is_err() {
            continue;
        }
        let clean = |k: &str| v[k].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(120).collect::<String>();
        let url: String = v["url"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(300).collect();
        out.push(Asked { id: id.to_owned(), name: name.to_owned(), test: clean("test"), app: clean("app"), site: clean("site"), chat: clean("chat"), until_ms: until, pid: v["pid"].as_u64().unwrap_or(0) as u32, url });
    }
    out.sort_by_key(|a| a.until_ms);
    out
}

/// The person entered `value` for the ask `id`: hand it to the waiting run, once.
pub fn answer(dir: &Path, id: &str, value: &str) -> Result<(), String> {
    crate::secrets::check_value(value)?;
    if value.len() > MAX_VALUE {
        return Err("This password is too long.".into());
    }
    if !crate::codes::valid_id(id) {
        return Err("Too late. The run already stopped.".into());
    }
    if std::fs::symlink_metadata(dir.join(format!("{id}.answer"))).is_ok() {
        return Err("Already answered in another window.".into());
    }
    if !pending(dir).iter().any(|a| a.id == id) {
        return Err("Too late. The run already stopped.".into());
    }
    crate::codes::create_private(&dir.join(format!("{id}.answer")), value).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists { "Already answered in another window.".to_owned() } else { "The password could not be handed to the test.".to_owned() }
    })
}

/// The person is typing in the card for the ask `id`: the run waits [`WAIT`] from now, never past
/// [`CAP`] from the ask (Security PW1 L5).
pub fn keep(dir: &Path, id: &str) -> Result<(), String> {
    let gone = || "Too late. The run already stopped.".to_owned();
    if !crate::codes::valid_id(id) || !pending(dir).iter().any(|a| a.id == id) {
        return Err(gone());
    }
    let path = dir.join(format!("{id}.ask"));
    let mut v: serde_json::Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or_else(gone)?;
    let created = v["created_ms"].as_u64().unwrap_or(0);
    let until = (crate::change::now_ms() + WAIT.as_millis() as u64).min(created + CAP.as_millis() as u64);
    v["until_ms"] = until.into();
    let tmp = dir.join(format!("{id}.keep"));
    let _ = std::fs::remove_file(&tmp);
    crate::codes::create_private(&tmp, &v.to_string()).map_err(|_| gone())?;
    std::fs::rename(&tmp, &path).map_err(|_| gone())
}

/// End the wait of the ask `id`: `tries` (the dashboard after 3 rejected tries) or the person's
/// Cancel. The run stops the test with [`THREE_TRIES`] or [`NO_PASSWORD`]; nothing is typed.
pub fn cancel(dir: &Path, id: &str, tries: bool) -> Result<(), String> {
    if !crate::codes::valid_id(id) || !pending(dir).iter().any(|a| a.id == id) {
        return Err("Too late. The run already stopped.".into());
    }
    crate::codes::create_private(&dir.join(format!("{id}.cancel")), if tries { "tries" } else { "cancel" }).map_err(|_| "Already answered in another window.".to_owned())
}

/// How asks ended since the last call: `(id, result, said)` from each `<id>.result`, which is
/// removed once read (the dashboard saves or forgets the password on it).
pub fn take_results(dir: &Path) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let Some(id) = path.file_name().and_then(|f| f.to_str()).and_then(|f| f.strip_suffix(".result")).filter(|id| crate::codes::valid_id(id)).map(str::to_owned) else { continue };
        let v: serde_json::Value = std::fs::symlink_metadata(&path).ok().filter(|m| m.file_type().is_file() && m.len() < 4096).and_then(|_| std::fs::read_to_string(&path).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        out.push((id, v["result"].as_str().unwrap_or("unknown").to_owned(), v["said"].as_str().unwrap_or("").to_owned()));
    }
    out
}

/// How the ask `id` ended, for the dashboard: `<id>.result` with the outcome and, for a rejected
/// one, what the page said (masked, at most 120 characters). Never a value.
pub fn result(id: &str, outcome: Outcome, said: Option<&str>) {
    let Some(dir) = crate::codes::dir() else { return };
    if !crate::codes::valid_id(id) {
        return;
    }
    let said: String = said.map(crate::dsl::redact).unwrap_or_default().chars().filter(|c| !c.is_control()).take(120).collect();
    let _ = crate::codes::create_private(&dir.join(format!("{id}.result")), &serde_json::json!({ "result": outcome.word(), "said": said }).to_string());
}

/// What was typed and waits for the run's next check: the asks answered, and the saved passwords.
struct Typed {
    asked: Vec<String>,
    saved: Vec<String>,
}

/// Per session (Security PW1 L7): only a check of the session that typed the password judges it.
static TYPED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<usize, Typed>>> = std::sync::LazyLock::new(Default::default);

/// A step of `session` typed the answers `asked` (ask ids) and the saved passwords `saved` (names).
pub(crate) fn typed(session: usize, asked: Vec<String>, saved: Vec<String>) {
    if asked.is_empty() && saved.is_empty() {
        return;
    }
    // Several steps (a user name, then the password) wait for the same next check.
    let mut all = TYPED.lock().unwrap_or_else(|p| p.into_inner());
    let t = all.entry(session).or_insert(Typed { asked: Vec::new(), saved: Vec::new() });
    t.asked.extend(asked);
    t.saved.extend(saved);
}

/// Is a password typed in `session` waiting for that session's next check?
pub(crate) fn waiting_check(session: usize) -> bool {
    TYPED.lock().unwrap_or_else(|p| p.into_inner()).contains_key(&session)
}

/// The run's first check after typing: `passed`, and whether a password field is still on screen
/// (`None`: unknown). Accepted only when it passed and none is (L3); rejected only when it failed
/// with one there. A rejected saved password is not typed again until the person enters it anew.
pub(crate) fn checked(session: usize, passed: bool, password_field: Option<bool>, said: Option<&str>) -> Outcome {
    let Some(t) = TYPED.lock().unwrap_or_else(|p| p.into_inner()).remove(&session) else { return Outcome::Unknown };
    let outcome = match (passed, password_field) {
        (true, Some(false)) => Outcome::Accepted,
        (false, Some(true)) => Outcome::Rejected,
        _ => Outcome::Unknown,
    };
    for id in &t.asked {
        result(id, outcome, said.filter(|_| outcome == Outcome::Rejected));
    }
    if outcome == Outcome::Rejected
        && let Some(scope) = crate::secrets::scope()
    {
        for name in &t.saved {
            crate::secrets::mark_not_working(&scope.app, name);
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{Node, RefRegistry, Snapshot};
    use crate::{Direction, Driver, Platform, Point, Result, Selector};
    use async_trait::async_trait;
    use serde_json::Value;
    use std::sync::Mutex;

    /// A sign-in page on `url`: a password field until the right password is typed, then the
    /// dashboard.
    struct SignIn {
        url: Mutex<String>,
        typed: Mutex<Vec<String>>,
        right: &'static str,
    }

    fn field(role: &str, name: &str, secure: bool) -> Node {
        Node { role: role.into(), name: name.into(), secure, ..Node::default() }
    }

    #[async_trait]
    impl Driver for SignIn {
        fn platform(&self) -> Platform {
            Platform::Web
        }
        async fn current_url(&self) -> Option<String> {
            Some(self.url.lock().unwrap_or_else(|p| p.into_inner()).clone())
        }
        async fn url_of(&self, _: &Selector) -> Option<String> {
            self.current_url().await
        }
        async fn open(&self, u: &str) -> Result<()> {
            *self.url.lock().unwrap_or_else(|p| p.into_inner()) = u.to_owned();
            Ok(())
        }
        async fn snapshot(&self) -> Result<Snapshot> {
            let signed_in = self.typed.lock().unwrap_or_else(|p| p.into_inner()).iter().any(|t| t == self.right);
            let nodes = if signed_in { vec![field("heading", "Dashboard", false)] } else { vec![field("textfield", "Password", true), field("alert", "Wrong password, try again", false)] };
            Ok(Snapshot::build("Shop", "", nodes, &mut RefRegistry::default()))
        }
        async fn tap(&self, _: &Selector) -> Result<()> {
            Ok(())
        }
        async fn type_text(&self, _: &Selector, text: &str) -> Result<()> {
            self.typed.lock().unwrap_or_else(|p| p.into_inner()).push(text.to_owned());
            Ok(())
        }
        async fn scroll(&self, _: Direction, _: Option<&Selector>) -> Result<()> {
            Ok(())
        }
        async fn swipe(&self, _: Point, _: Point) -> Result<()> {
            Ok(())
        }
        async fn back(&self) -> Result<()> {
            Ok(())
        }
        async fn screenshot(&self) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
        async fn wait_idle(&self, _: Duration) -> Result<()> {
            Ok(())
        }
        async fn eval_script(&self, _: &str) -> Result<Value> {
            Ok(Value::Null)
        }
    }

    /// The person answers the first password ask in `dir` with `value` (as the dashboard does),
    /// after the page went to `moves_to` when one is given.
    fn person(dir: std::path::PathBuf, value: &'static str, page: Option<(std::sync::Arc<SignIn>, &'static str)>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            for _ in 0..200 {
                if let Some(a) = pending(&dir).first() {
                    let ask = std::fs::read_to_string(dir.join(format!("{}.ask", a.id))).expect("ask");
                    assert!(!ask.contains(value), "the ask never holds the value");
                    if let Some((p, to)) = &page {
                        *p.url.lock().unwrap_or_else(|e| e.into_inner()) = (*to).to_owned();
                    }
                    answer(&dir, &a.id, value).expect("answer");
                    assert!(answer(&dir, &a.id, value).is_err(), "once");
                    return format!("{}|{}|{}|{}", a.name, a.app, a.site, a.chat);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("never asked");
        })
    }

    struct Env {
        home: std::path::PathBuf,
        dir: std::path::PathBuf,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    fn env(tag: &str) -> Env {
        let lock = crate::ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let home = std::env::temp_dir().join(format!("fp-pw1-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("home");
        let dir = home.join(".fastpilot/ui/codes");
        // SAFETY: test-only env mutation, serialized by ENV_LOCK.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("FASTPILOT_KEYSTORE", "file");
            std::env::set_var(crate::codes::ENV, &dir);
            std::env::set_var("FASTPILOT_CHAT", "chat-7");
            std::env::remove_var("FASTPILOT_VARS");
            std::env::remove_var("FASTPILOT_CODE_WAIT_MS");
        }
        crate::secrets::set_scope(Some(crate::secrets::Scope { app: "shop".into(), web: Some("https://shop.example/login".into()), android: None, ios: None }));
        Env { home, dir, _lock: lock }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            crate::secrets::set_scope(None);
            // SAFETY: as above.
            unsafe {
                for k in [crate::codes::ENV, "FASTPILOT_CHAT", "FASTPILOT_KEYSTORE", "FASTPILOT_CODE_WAIT_MS"] {
                    std::env::remove_var(k);
                }
            }
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut f: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        f.sort();
        f
    }

    const FLOW: &str = "- inputText: { into: Password, text: \"${TEST_PASSWORD}\" }\n- assertVisible: Dashboard\n";

    /// PW1 (v0.7.7, user request 9629): a test that needs a password nobody saved, run from the
    /// dashboard, waits at the step that types it, takes what the person enters in the card, types
    /// it once (masked in everything the run says), and the next check says the page took it.
    /// Before, the step failed with "setup needed: the test needs the password" and the run
    /// started again from step 1 after the person saved it in a dialog.
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn a_password_is_asked_at_its_step_and_typed_once() {
        let e = env("asked");
        let page = std::sync::Arc::new(SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "pa ss wörd 1" });
        let person = person(e.dir.clone(), "pa ss wörd 1", None);
        let report = crate::engine::run_steps(&*page, FLOW).await;
        assert_eq!(person.join().expect("person"), "TEST_PASSWORD|shop|shop.example|chat-7");
        assert!(report.iter().all(|(ok, _)| *ok), "{report:?}");
        assert_eq!(*page.typed.lock().unwrap_or_else(|p| p.into_inner()), ["pa ss wörd 1"], "typed once, verbatim");
        // The value is masked in what the run tells the bot.
        assert!(!crate::dsl::redact("typed pa ss wörd 1 into Password").contains("pa ss wörd 1"));
        // Nothing of the ask is left but the result for the dashboard; it holds no value.
        let left = files(&e.dir);
        assert!(left.len() == 1 && left[0].ends_with(".result"), "{left:?}");
        let result = std::fs::read_to_string(e.dir.join(&left[0])).expect("result");
        assert_eq!(serde_json::from_str::<Value>(&result).expect("json")["result"], "accepted", "{result}");
        assert!(!result.contains("pa ss"));
        // Nothing was saved by the run: saving is the dashboard's, after `accepted` (PR 2).
        assert_eq!(crate::secrets::get("shop", "TEST_PASSWORD"), None);
    }

    /// Security PW1 M1 (web): the page moved to another host while the run waited. Nothing is
    /// typed, the value is dropped, and the dashboard hears `moved`.
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn nothing_is_typed_when_the_page_moved_during_the_wait() {
        let e = env("moved");
        let page = std::sync::Arc::new(SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "s3cret" });
        let person = person(e.dir.clone(), "s3cret", Some((page.clone(), "https://sso.evil.example/login")));
        let report = crate::engine::run_steps(&*page, FLOW).await;
        person.join().expect("person");
        assert!(report[0].1.contains("not on sso.evil.example") && report[0].1.contains("nothing was typed"), "{report:?}");
        assert!(page.typed.lock().unwrap_or_else(|p| p.into_inner()).is_empty(), "nothing typed");
        let left = files(&e.dir);
        let result = std::fs::read_to_string(e.dir.join(&left[0])).expect("result");
        assert_eq!(serde_json::from_str::<Value>(&result).expect("json")["result"], "moved", "{left:?}");
    }

    /// Security PW1 L3 and F3: a wrong password leaves the password field there: `rejected`, with
    /// the page's words (masked). A check that passes while the sign-in page is still shown is not
    /// `accepted` (nothing would be saved). A rejected saved password is never typed again silently.
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn a_rejected_password_is_never_accepted_or_reused() {
        let e = env("rejected");
        let page = std::sync::Arc::new(SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "right-one" });
        let person = person(e.dir.clone(), "wrong-one", None);
        let report = crate::engine::run_steps(&*page, FLOW).await;
        person.join().expect("person");
        assert!(report[0].0 && !report[1].0, "{report:?}");
        let left = files(&e.dir);
        let result: Value = serde_json::from_str(&std::fs::read_to_string(e.dir.join(&left[0])).expect("result")).expect("json");
        assert_eq!((result["result"].as_str(), result["said"].as_str()), (Some("rejected"), Some("Wrong password, try again")), "{result}");
        // L3: a check that passes on the sign-in page itself (the field is still there) is unknown.
        typed(1, vec!["0123456789abcdef0123456789abcdef".into()], Vec::new());
        assert_eq!(checked(1, true, Some(true), None), Outcome::Unknown);
        // A saved password the page rejects is marked and not typed again.
        crate::secrets::set("shop", "SAVED_PASS", "old-one").expect("save");
        let flow = "- inputText: { into: Password, text: \"${SAVED_PASS}\" }\n- assertVisible: Dashboard\n";
        // SAFETY: as in `env`.
        unsafe { std::env::remove_var(crate::codes::ENV) };
        let report = crate::engine::run_steps(&*page, flow).await;
        assert!(report[0].0 && !report[1].0, "{report:?}");
        assert!(crate::secrets::not_working("shop", "SAVED_PASS"));
        let report = crate::engine::run_steps(&*page, flow).await;
        assert!(report[0].1.contains("did not work last time"), "not typed again: {report:?}");
        assert_eq!(page.typed.lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|t| *t == "old-one").count(), 1);
        // Saving it again clears the mark.
        crate::secrets::set("shop", "SAVED_PASS", "new-one").expect("save");
        assert!(!crate::secrets::not_working("shop", "SAVED_PASS"));
    }

    /// Security PW1 L7: two sessions run at once. A check that passes in the other session (signed
    /// in, no password field) never judges the password this session typed; only this session's
    /// own check does, and it says `rejected`.
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn a_check_of_another_session_never_judges_the_password() {
        let e = env("sessions");
        let a = std::sync::Arc::new(SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "right-one" });
        let b = std::sync::Arc::new(SignIn { url: Mutex::new("https://shop.example/home".into()), typed: Mutex::new(vec!["b-pass".into()]), right: "b-pass" });
        let person = person(e.dir.clone(), "wrong-one", None);
        let typed_in_a = crate::engine::run_steps(&*a, "- inputText: { into: Password, text: \"${TEST_PASSWORD}\" }\n").await;
        person.join().expect("person");
        assert!(typed_in_a[0].0, "{typed_in_a:?}");
        // Session B checks at the same time and passes on its own signed-in page.
        let (b_checks, _) = tokio::join!(crate::engine::run_steps(&*b, "- assertVisible: Dashboard\n"), tokio::time::sleep(Duration::from_millis(10)));
        assert!(b_checks[0].0, "{b_checks:?}");
        assert!(files(&e.dir).iter().all(|f| !f.ends_with(".result")), "B's check judged nothing: {:?}", files(&e.dir));
        // A's own check fails with the field still there: rejected.
        let a_checks = crate::engine::run_steps(&*a, "- assertVisible: Dashboard\n").await;
        assert!(!a_checks[0].0);
        let results = take_results(&e.dir);
        assert_eq!(results.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["rejected"], "{results:?}");
        assert!(files(&e.dir).is_empty(), "the result is taken once");
    }

    /// PW1: the person's Cancel and the dashboard's stop after 3 tries end the wait with their
    /// line; nothing is typed, and the run knows the wait ended (not a page's words).
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn cancel_and_three_tries_stop_with_their_line() {
        let e = env("cancel");
        for (tries, line) in [(false, NO_PASSWORD), (true, THREE_TRIES)] {
            let page = SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "x" };
            let d = e.dir.clone();
            let person = std::thread::spawn(move || {
                for _ in 0..200 {
                    if let Some(a) = pending(&d).first() {
                        cancel(&d, &a.id, tries).expect("cancel");
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                panic!("never asked");
            });
            let before = ended();
            let report = crate::engine::run_steps(&page, "- inputText: { into: Password, text: \"${TEST_PASSWORD}\" }\n").await;
            person.join().expect("person");
            assert_eq!(report[0].1, line, "{report:?}");
            assert!(ended() > before);
            assert!(page.typed.lock().unwrap_or_else(|p| p.into_inner()).is_empty());
            assert!(files(&e.dir).is_empty(), "{:?}", files(&e.dir));
        }
    }

    /// Security PW1 L5: typing in the card moves the end of the wait to 10 minutes from now, but
    /// never past 14 minutes from the ask.
    #[test]
    fn keep_moves_the_wait_but_never_past_the_cap() {
        let e = env("keep");
        crate::codes::ensure_dir(&e.dir).expect("dir");
        let id = "0123456789abcdef0123456789abcdef";
        let now = crate::change::now_ms();
        let created = now - 13 * 60_000;
        std::fs::write(e.dir.join(format!("{id}.ask")), serde_json::json!({ "kind": "password", "name": "TEST_PASSWORD", "created_ms": created, "until_ms": now + 5_000 }).to_string()).expect("ask");
        keep(&e.dir, id).expect("keep");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(e.dir.join(format!("{id}.ask"))).expect("ask")).expect("json");
        assert_eq!(v["until_ms"].as_u64(), Some(created + CAP.as_millis() as u64), "capped at 14 minutes from the ask");
        assert!(keep(&e.dir, "ffffffffffffffffffffffffffffffff").is_err());
    }

    /// Security PW1 L2: without the dashboard's ask folder (a schedule, a terminal run) nobody is
    /// asked: the step fails at once with the setup line and no file is written.
    #[tokio::test(flavor = "multi_thread")]
    #[allow(clippy::await_holding_lock)]
    async fn scheduled_runs_never_ask() {
        let e = env("unattended");
        // SAFETY: as in `env`.
        unsafe { std::env::remove_var(crate::codes::ENV) };
        let page = SignIn { url: Mutex::new("https://shop.example/login".into()), typed: Mutex::new(Vec::new()), right: "x" };
        let t0 = Instant::now();
        let report = crate::engine::run_steps(&page, "- inputText: { into: Password, text: \"${TEST_PASSWORD}\" }\n").await;
        assert!(report[0].1.starts_with("setup needed: the test needs the password TEST_PASSWORD"), "{report:?}");
        assert!(t0.elapsed() < Duration::from_secs(5), "no wait");
        assert!(!e.dir.exists() || files(&e.dir).is_empty(), "no ask");
    }

    /// Security PW1 gate: an answer is taken once, verbatim and only as a plain short file; a
    /// symlink, an oversize or a multi-line answer is never typed, and nothing is left on disk.
    #[test]
    fn only_a_plain_short_answer_is_taken() {
        let e = env("files");
        crate::codes::ensure_dir(&e.dir).expect("dir");
        let id = "0123456789abcdef0123456789abcdef";
        let ask = |until: u64| std::fs::write(e.dir.join(format!("{id}.ask")), serde_json::json!({ "kind": "password", "name": "TEST_PASSWORD", "until_ms": until }).to_string()).expect("ask");
        ask(crate::change::now_ms() + 60_000);
        answer(&e.dir, id, "first").expect("answer");
        assert_eq!(answer(&e.dir, id, "second"), Err("Already answered in another window.".into()), "once");
        std::fs::remove_file(e.dir.join(format!("{id}.answer"))).expect("rm");
        assert_eq!(answer(&e.dir, id, &"x".repeat(MAX_VALUE + 1)), Err("This password is too long.".into()));
        assert!(answer(&e.dir, id, "two\nlines").is_err());
        assert_eq!(answer(&e.dir, "ffffffffffffffffffffffffffffffff", "ok"), Err("Too late. The run already stopped.".into()));
        let target = e.home.join("elsewhere");
        std::fs::write(&target, "linked").expect("target");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, e.dir.join(format!("{id}.answer"))).expect("link");
        assert_eq!(read_answer(&e.dir.join(format!("{id}.answer"))), None, "a symlink is not an answer");
        std::fs::write(e.dir.join(format!("{id}.answer")), "x".repeat(MAX_VALUE + 1)).expect("big");
        assert_eq!(read_answer(&e.dir.join(format!("{id}.answer"))), None, "too long");
        std::fs::write(e.dir.join(format!("{id}.answer")), "  spaced out  ").expect("plain");
        assert_eq!(read_answer(&e.dir.join(format!("{id}.answer"))).as_deref(), Some("  spaced out  "), "verbatim");
        // An ask whose wait ended is not pending; its late answer goes.
        std::fs::remove_file(e.dir.join(format!("{id}.answer"))).expect("rm");
        ask(1);
        assert!(pending(&e.dir).is_empty());
        assert!(crate::codes::pending(&e.dir).is_empty(), "a password ask is never shown as a one-time code");
    }
}
