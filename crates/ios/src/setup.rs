//! E17 (v0.7.6): "Set up this iPhone", the checklist that gets a plugged-in iPhone ready for tests
//! with buttons. It replaces the terminal fixes `preflight` gives (`sudo xcode-select`, a team id,
//! `FASTPILOT_IOS_TEAM=… build.sh`, a typed bundle id): every line is done, a button, or one plain
//! instruction for what only Apple's own apps can do. Built from the same facts as `preflight`
//! (`devicectl`, `xcodebuild`, the runner's profiles) plus the teams Xcode knows; pure, so the
//! Device page, Chat's card and a session start all show the same lines.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::device::{DeviceFacts, HostFacts};

/// A signing team Xcode knows (Xcode › Settings › Accounts), read from Xcode's own settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Team {
    pub id: String,
    /// As people see it: "Yogi A. (Personal Team)", "Motmaina Studio".
    pub name: String,
    /// A free Apple ID (Personal Team): its helper lasts 7 days.
    pub free: bool,
}

/// The teams in `defaults export com.apple.dt.Xcode -` (XML): `IDEProvisioningTeamByIdentifier`
/// (Xcode 15 and later) or `IDEProvisioningTeams` (older), each `{account: [{teamID, teamName,
/// teamType, isFreeProvisioningTeam}]}`. Only the team id, its name and whether it is free are kept;
/// the account (an email address) is never read out.
pub fn parse_teams(xml: &[u8]) -> Vec<Team> {
    let Ok(v) = plist::from_bytes::<plist::Value>(xml) else { return vec![] };
    let Some(d) = v.as_dictionary() else { return vec![] };
    let mut out: Vec<Team> = Vec::new();
    for key in ["IDEProvisioningTeamByIdentifier", "IDEProvisioningTeams"] {
        for teams in d.get(key).and_then(plist::Value::as_dictionary).into_iter().flat_map(|a| a.values()) {
            for t in teams.as_array().into_iter().flatten().filter_map(plist::Value::as_dictionary) {
                let s = |k: &str| t.get(k).and_then(plist::Value::as_string).unwrap_or("").trim().to_owned();
                let id = s("teamID");
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) || out.iter().any(|x| x.id == id) {
                    continue;
                }
                let free = match t.get("isFreeProvisioningTeam") {
                    Some(plist::Value::Boolean(b)) => *b,
                    Some(plist::Value::Integer(i)) => i.as_signed() == Some(1),
                    _ => s("teamType") == "Personal Team",
                };
                let name = match (s("teamName"), free) {
                    (n, _) if n.is_empty() => id.clone(),
                    (n, true) if !n.contains("Personal Team") => format!("{n} (Personal Team)"),
                    (n, _) => n,
                };
                out.push(Team { id, name, free });
            }
        }
    }
    out
}

/// Where fastpilot keeps what it set up for real iPhones (`~/.fastpilot/ios`), next to its settings.
pub fn dir() -> PathBuf {
    fastpilot_core::config::path().parent().map(std::path::Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("ios")
}

/// `ios/setup.json`: what the person chose once (team, …) and the helper's bundle prefix.
pub fn saved() -> serde_json::Value {
    std::fs::read_to_string(dir().join("setup.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}))
}

/// Write one key of `ios/setup.json` (the folder is the person's own, 0700).
pub fn save(key: &str, value: serde_json::Value) -> Result<(), String> {
    let mut v = saved();
    v[key] = value;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir(), std::fs::Permissions::from_mode(0o700));
    }
    let tmp = dir().join(format!("setup.json.{}", std::process::id()));
    std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir().join("setup.json")).map_err(|e| e.to_string())
}

/// The team the person picked when Xcode knows several (`ios/setup.json`, remembered).
pub fn chosen_team() -> Option<String> {
    saved()["team"].as_str().map(str::to_owned).filter(|t| !t.is_empty())
}

/// Remember the team the person picked; only one Xcode knows.
pub fn choose_team(teams: &[Team], id: &str) -> Result<String, String> {
    let team = teams.iter().find(|t| t.id == id).ok_or("Xcode does not know this team. Pick one from the list.")?;
    save("team", serde_json::Value::String(team.id.clone()))?;
    Ok(format!("Using {}.", team.name))
}

/// A bundle prefix as fastpilot makes it: `dev.fastpilot.m` and 8 lowercase hex digits.
pub fn valid_prefix(p: &str) -> bool {
    p.strip_prefix("dev.fastpilot.m").is_some_and(|h| h.len() == 8 && h.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)))
}

/// The helper's bundle prefix on this Mac (`dev.fastpilot.m<8 hex>`): made once, saved, never
/// asked. A free Apple ID may register only a few app ids a week, so it must stay the same.
pub fn prefix() -> Result<String, String> {
    if let Some(p) = saved()["prefix"].as_str().filter(|p| valid_prefix(p)) {
        return Ok(p.to_owned());
    }
    let mut b = [0u8; 4];
    std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).map_err(|e| e.to_string())?;
    let p = format!("dev.fastpilot.m{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>());
    save("prefix", serde_json::Value::String(p.clone()))?;
    Ok(p)
}

/// Where the helper is built (`~/.fastpilot/ios/build-device`) and its sources written
/// (`~/.fastpilot/ios/src`): no source tree needed, so an npm install can build it.
pub fn build_dir() -> PathBuf {
    dir().join("build-device")
}

/// The helper's install, after the person's click (E17 PR 2). Shown on line 5 while it runs and
/// when it failed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Job {
    pub udid: String,
    pub stage: Stage,
    /// When this stage started (ms since 1970): the page counts the time from it.
    pub since_ms: u64,
    /// Failed: Xcode's reason in one line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Failed: the full message for Copy details (home folder and user name as `~`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Building,
    Installing,
    Trust,
    Starting,
    Failed,
    Done,
}

/// Line 5 while the helper installs or after it failed (a finished install shows from the helper
/// itself, its profile).
pub fn with_job(c: &mut Checklist, job: &Job) {
    let Some(s) = c.steps.iter_mut().find(|s| s.n == 5) else { return };
    let working = |text: &str, hint: Option<&str>| Step { state: State::Working, since_ms: Some(job.since_ms), hint: hint.map(str::to_owned), ..step(5, HELPER, State::Working, text) };
    *s = match job.stage {
        Stage::Building => working("Building the helper…", Some("Keep the iPhone plugged in and unlocked. If your Mac asks for its password to sign, enter it and choose Always Allow.")),
        Stage::Installing => working("Installing on the iPhone…", None),
        Stage::Trust => working("On the iPhone: Settings › General › VPN & Device Management › your Apple ID › Trust. I continue when you have done it.", None),
        Stage::Starting => working("Starting the helper…", None),
        Stage::Failed => Step {
            why: Some("Couldn't install the helper.".into()),
            details: job.details.clone(),
            button: button("Try again", "install_helper", false),
            ..step(5, HELPER, State::Problem, format!("Xcode says: {}", job.reason.as_deref().unwrap_or("it stopped without a reason.")))
        },
        Stage::Done => return,
    };
}

/// An app installed on the phone, as `devicectl device info apps` lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhoneApp {
    pub name: String,
    pub bundle: String,
}

/// A bundle id as Apple allows it (letters, digits, `.` and `-`), 3 to 155 characters.
pub fn valid_bundle(b: &str) -> bool {
    (3..=155).contains(&b.len()) && b.contains('.') && b.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && !b.starts_with('.') && !b.ends_with('.')
}

/// The apps people installed (`result.apps`), by name: not hidden ones, App Clips, Apple's own or
/// fastpilot's helper. Only names and bundle ids are kept, and only to show them.
pub fn parse_apps(v: &serde_json::Value) -> Vec<PhoneApp> {
    let mut out: Vec<PhoneApp> = v["result"]["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["hidden"] != true && a["appClip"] != true)
        .filter_map(|a| {
            let bundle = a["bundleIdentifier"].as_str()?.trim().to_owned();
            if !valid_bundle(&bundle) || bundle.starts_with("com.apple.") || bundle.starts_with("dev.fastpilot.") {
                return None;
            }
            let name: String = a["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&bundle).chars().filter(|c| !c.is_control() && !matches!(*c as u32, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfeff)).take(60).collect();
            Some(PhoneApp { name, bundle })
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out.dedup_by(|a, b| a.bundle == b.bundle);
    out
}

/// Words in an app's name that say which app it is ("Motmaina web-stg" → "motmaina").
fn key_words(name: &str) -> Vec<String> {
    const COMMON: &[&str] = &["staging", "stage", "test", "tests", "testing", "app", "apps", "web", "site", "website", "mobile", "demo", "prod", "production", "beta", "dev", "the", "and", "for", "ios", "iphone", "android", "customer", "admin", "tester", "testers", "agent", "check", "checks", "regression", "your", "local", "page"];
    name.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).filter(|w| w.chars().count() >= 4 && !COMMON.contains(&w.as_str())).collect()
}

/// The phone app whose name matches the agent's app (`Best match`), and whether there was a
/// name to look for and nothing matched. E17-T1: the card never builds a name from one guessed
/// word ("Your website" became "Your isn't on this iPhone"); the caller says which name it shows.
pub fn best_match<'a>(apps: &'a [PhoneApp], wanted: &str) -> (Option<&'a PhoneApp>, bool) {
    let words = key_words(wanted);
    if words.is_empty() {
        return (None, false);
    }
    let names = |a: &PhoneApp| a.name.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).collect::<Vec<_>>();
    let exact = apps.iter().find(|a| names(a).iter().any(|n| words.contains(n)));
    let within = || apps.iter().find(|a| words.iter().any(|w| a.name.to_lowercase().contains(w.as_str())));
    match exact.or_else(within) {
        Some(a) => (Some(a), false),
        None => (None, true),
    }
}

/// Names fastpilot gives an app by itself (`apps::name_from`), which say nothing about the app on
/// the phone: the card writes "your app" for them, never the name.
pub fn is_default_app_name(name: &str) -> bool {
    let base = name.trim();
    // "Your website (2)": the same default made unique.
    let base = match base.rsplit_once(" (") {
        Some((b, n)) if n.ends_with(')') && n[..n.len() - 1].chars().all(|c| c.is_ascii_digit()) => b,
        _ => base,
    };
    ["your website", "website", "local page", "app", "demo", "fastpilot demo"].contains(&base.to_lowercase().as_str())
}

/// Line 6 once an app is picked for this phone: done, and the phone is ready when 1–5 are.
pub fn with_app(c: &mut Checklist, name: &str, bundle: &str) {
    if !c.can_test {
        return;
    }
    if let Some(s) = c.steps.iter_mut().find(|s| s.n == 6) {
        *s = step(6, APP, State::Done, format!("{name} · {bundle}"));
    }
    c.done = c.steps.iter().filter(|s| matches!(s.state, State::Done | State::Soon)).count();
    c.ready = c.done == c.steps.len();
}

/// The app picked for each phone (`ios/setup.json` `apps`: `{udid: {name, bundle}}`).
pub fn picked_app(udid: &str) -> Option<PhoneApp> {
    let v = &saved()["apps"][udid];
    Some(PhoneApp { name: v["name"].as_str()?.to_owned(), bundle: v["bundle"].as_str().filter(|b| valid_bundle(b))?.to_owned() })
}

pub fn pick_app(udid: &str, app: &PhoneApp) -> Result<(), String> {
    let mut apps = saved()["apps"].clone();
    if !apps.is_object() {
        apps = serde_json::json!({});
    }
    apps[udid] = serde_json::json!({ "name": app.name, "bundle": app.bundle });
    save("apps", apps)
}

/// The one line of a failed build or install worth showing: Xcode's first `error:`, else the last
/// line that says something.
pub fn reason(log: &str) -> String {
    let line = log
        .lines()
        .map(str::trim)
        .find_map(|l| l.split_once("error: ").map(|(_, r)| r.trim()).filter(|r| !r.is_empty()))
        .or_else(|| log.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("**")))
        .unwrap_or("it stopped without a reason");
    let mut out: String = home_as_tilde(line).chars().take(240).collect();
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// The Mac user's home folder and name as `~` (Copy details goes to tickets and chats).
pub fn home_as_tilde(text: &str) -> String {
    let mut t = fastpilot_core::redact(text);
    if let Some(home) = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned()).filter(|h| h.len() > 1) {
        t = t.replace(&home, "~");
    }
    if let Some(user) = std::env::var_os("USER").map(|u| u.to_string_lossy().into_owned()).filter(|u| u.len() > 2) {
        t = t.replace(&format!("/Users/{user}"), "~").replace(&user, "~");
    }
    without_emails(&without_identity_names(&t))
}

/// Security L32: Xcode names the signing identity with the person's real name ("Apple Development:
/// Yogi A. (ABCDE12345)"); Copy details says `<you>` instead.
fn without_identity_names(text: &str) -> String {
    let mut t = text.to_owned();
    for mark in ["Apple Development: ", "Apple Distribution: ", "iPhone Developer: ", "iPhone Distribution: "] {
        let mut out = String::new();
        let mut rest = t.as_str();
        while let Some(i) = rest.find(mark) {
            out.push_str(&rest[..i + mark.len()]);
            out.push_str("<you>");
            let after = &rest[i + mark.len()..];
            rest = match after.find(')') {
                Some(j) if !after[..j].contains('\n') => &after[j + 1..],
                _ => after.find(['"', '\n']).map(|j| &after[j..]).unwrap_or(""),
            };
        }
        out.push_str(rest);
        t = out;
    }
    t
}

/// Security L32: e-mail addresses (an Apple ID) as `<email>`.
fn without_emails(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let mut a = out.chars().rev().take_while(|c| local(*c)).count();
            let mut b = i + 1;
            while b < chars.len() && domain(chars[b]) {
                b += 1;
            }
            let dom: String = chars[i + 1..b].iter().collect();
            let dom = dom.trim_end_matches('.');
            if a > 0 && dom.contains('.') && !dom.starts_with('.') {
                while a > 0 {
                    out.pop();
                    a -= 1;
                }
                out.push_str("<email>");
                i += 1 + dom.chars().count();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The team the helper is signed with: the picked one, else the only one; `None` until there is one.
pub fn team<'a>(teams: &'a [Team], chosen: Option<&str>) -> Option<&'a Team> {
    chosen.and_then(|c| teams.iter().find(|t| t.id == c)).or_else(|| if teams.len() == 1 { teams.first() } else { None })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Done,
    /// The person does this step now: a button, or one instruction.
    Todo,
    Working,
    Problem,
    /// Done, but needs attention soon (the helper stops working tomorrow).
    Soon,
    /// Greyed: the steps above come first.
    Waiting,
}

/// A button of a line. `action` is what the page posts (`/api/ios/setup`); `opens`: it opens
/// another app (App Store, Xcode), shown with ↗.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Button {
    pub label: String,
    pub action: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub opens: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    /// 1 to 6.
    pub n: u8,
    pub title: &'static str,
    pub state: State,
    /// In red and bold before `text` (a problem): "The helper expired."
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub text: String,
    /// One more line in small text (a hint for a step people get stuck on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<Button>,
    /// Step 4 with several teams: the list to pick from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<Team>,
    /// Working: when it started (ms since 1970); the page shows the time since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<u64>,
    /// A problem: the full message behind Copy details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checklist {
    pub udid: String,
    /// The phone's own name ("Yogi's iPhone").
    pub name: String,
    pub os: String,
    /// Plugged in (or reachable on the network after pairing).
    pub plugged_in: bool,
    pub steps: Vec<Step>,
    /// Lines done (a "soon" line counts as done).
    pub done: usize,
    /// Steps 1 to 5 are done: a session can start on this phone.
    pub can_test: bool,
    /// All six lines are done.
    pub ready: bool,
}

/// Major and minor ("27.2.1" → "27.2").
fn short(v: &str) -> String {
    v.split('.').take(2).collect::<Vec<_>>().join(".")
}

fn major(v: &str) -> Option<u32> {
    v.split('.').next()?.trim().parse().ok()
}

fn step(n: u8, title: &'static str, state: State, text: impl Into<String>) -> Step {
    Step { n, title, state, why: None, text: text.into(), hint: None, button: None, teams: vec![], since_ms: None, details: None }
}

fn button(label: &str, action: &'static str, opens: bool) -> Option<Button> {
    Some(Button { label: label.into(), action, opens })
}

const WAIT: &str = "Finish the steps above first.";
pub const XCODE: &str = "Xcode can test this iPhone";
pub const TRUST: &str = "iPhone trusted and unlocked";
pub const DEV_MODE: &str = "Developer Mode is on";
pub const APPLE_ID: &str = "Signed in with an Apple ID";
pub const HELPER: &str = "fastpilot helper on the iPhone";
pub const APP: &str = "App to test";

/// The six lines for phone `d` on this Mac, in fix order. Lines 1–4 are live in any order; 5 and
/// 6 wait for them. An idle connection is not a problem: `devicectl` and `xcodebuild` open it when
/// a session starts (only "unavailable", not plugged in, is).
pub fn checklist(d: &DeviceFacts, h: &HostFacts, chosen: Option<&str>, now: SystemTime) -> Checklist {
    let os = short(&d.os_version);
    let xcode_name = h.xcode.as_deref().map(|v| format!("Xcode {v}")).unwrap_or_else(|| "This Xcode".into());
    let mut steps = Vec::new();

    // 1. Xcode new enough for the phone's iOS.
    let sdk_ok = matches!((h.sdk.as_deref().and_then(major), major(&d.os_version)), (Some(s), Some(o)) if s >= o);
    let xcode_step = if !h.devicectl || !h.xcodebuild {
        Step { button: button("Open App Store", "open_app_store", true), ..step(1, XCODE, State::Todo, "Install Xcode from the App Store. It is a big download. If the App Store says it needs a newer macOS, update macOS first.") }
    } else if h.sdk.is_none() {
        step(1, XCODE, State::Todo, format!("{xcode_name} has no iPhone support installed yet. Open Xcode once and let it finish installing."))
    } else if let Some(x) = (!sdk_ok).then(|| crate::xcode::newer_for(&h.xcodes, &d.os_version, h.xcode.as_deref())).flatten() {
        // F3: a newer Xcode is here; fastpilot uses it for its own commands (DEVELOPER_DIR).
        let label = format!("Use Xcode {}", x.version);
        Step { button: Some(Button { label, action: "use_xcode", opens: false }), ..step(1, XCODE, State::Todo, format!("Xcode {} is installed on this Mac, but {xcode_name} is in use.", x.version)) }
    } else if !sdk_ok && major(&d.os_version).is_some() {
        Step {
            button: button("Open App Store", "open_app_store", true),
            ..step(1, XCODE, State::Todo, format!("{xcode_name} can't test iOS {os}. Update Xcode in the App Store. It is a big download. If the App Store says it needs a newer macOS, update macOS first."))
        }
    } else {
        step(1, XCODE, State::Done, format!("{xcode_name} can test iOS {os}."))
    };
    let xcode_done = xcode_step.state == State::Done;
    steps.push(xcode_step);

    // 2. Trusted and unlocked (the lock is known only where it was asked, at a session start).
    steps.push(if !d.reachable() {
        step(2, TRUST, State::Todo, "Plug in your iPhone with a cable, unlock it and tap Trust.")
    } else if d.pairing != "paired" || d.locked == Some(true) {
        step(2, TRUST, State::Todo, "Unlock your iPhone and tap Trust.")
    } else {
        step(2, TRUST, State::Done, format!("{} trusts this Mac.", d.name))
    });

    // 3. Developer Mode (the switch may only show once a working Xcode has seen the phone).
    steps.push(if d.developer_mode.as_deref() == Some("enabled") {
        step(3, DEV_MODE, State::Done, "Developer Mode is on.")
    } else {
        Step {
            hint: (!xcode_done).then(|| "No Developer Mode switch? Finish step 1 first. It appears after Xcode has connected to the iPhone.".to_owned()),
            ..step(3, DEV_MODE, State::Todo, "On the iPhone: Settings › Privacy & Security › Developer Mode. Turn it on, then restart the iPhone.")
        }
    });

    // 4. An Apple ID in Xcode: one team is used, several are a list to pick from once.
    let signer = team(&h.teams, chosen);
    steps.push(match signer {
        Some(t) => step(4, APPLE_ID, State::Done, format!("Using {}.", t.name)),
        None if h.teams.is_empty() => Step { button: button("Open Xcode", "open_xcode", true), ..step(4, APPLE_ID, State::Todo, "Sign in with your Apple ID in Xcode. A free account is fine.") },
        None => Step { button: button("Use this team", "pick_team", false), teams: h.teams.clone(), ..step(4, APPLE_ID, State::Todo, "Which team should fastpilot use? It is remembered.") },
    });

    // 5. The helper (the runner's host app), signed with that team, for this phone.
    let before = steps.iter().all(|s| s.state == State::Done);
    let mine: Vec<Duration> = h.profiles.iter().filter(|p| p.devices.is_empty() || p.devices.contains(&d.udid)).map(|p| p.left(now)).collect();
    let install = || button("Install helper on iPhone", "install_helper", false);
    steps.push(if !before {
        Step { button: install(), ..step(5, HELPER, State::Waiting, WAIT) }
    } else if mine.is_empty() {
        Step { button: install(), ..step(5, HELPER, State::Todo, "A small helper app lets fastpilot tap and read this iPhone. It is signed with your Apple ID and installed on this iPhone only.") }
    } else if mine.iter().any(Duration::is_zero) {
        Step { why: Some("The helper expired.".into()), button: button("Reinstall helper", "install_helper", false), ..step(5, HELPER, State::Problem, "Reinstall it to test on this iPhone.") }
    } else if mine.iter().any(|l| *l < Duration::from_secs(24 * 3600)) {
        Step { button: button("Reinstall helper", "install_helper", false), ..step(5, HELPER, State::Soon, "The helper stops working tomorrow.") }
    } else {
        let free = signer.is_some_and(|t| t.free);
        step(5, HELPER, State::Done, if free { "The helper is on the iPhone. Free Apple ID: it stops working after 7 days, and fastpilot tells you before that." } else { "The helper is on the iPhone." })
    });

    // 6. Which app to test: picked from the phone's own list (E17 PR 3).
    let can_test = steps.iter().all(|s| matches!(s.state, State::Done | State::Soon));
    steps.push(if can_test {
        Step { button: button("Use this app", "pick_app", false), ..step(6, APP, State::Todo, "Pick the app on this iPhone that fastpilot should test.") }
    } else {
        step(6, APP, State::Waiting, WAIT)
    });

    let done = steps.iter().filter(|s| matches!(s.state, State::Done | State::Soon)).count();
    Checklist { udid: d.udid.clone(), name: d.name.clone(), os: d.os_version.clone(), plugged_in: d.reachable(), ready: done == steps.len(), done, can_test, steps }
}

/// One row of the Device page for real iPhones (design E17a, E17g, E17h, E17i). The words are
/// fastpilot's; the page only draws them. `button.action`: `open_card` (show the steps under the
/// row), `install_helper` (Reinstall), `allow_phones` (the red card).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub udid: Option<String>,
    pub name: String,
    /// Red and bold before `detail` (a real failure).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bad: Option<String>,
    pub detail: String,
    /// Right side: "Ready", "Not set up", "Not found", "Not answering", "Off".
    pub tag: &'static str,
    /// `ok`, `warn`, `fail` or `off`.
    pub dot: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<Button>,
}

pub const NO_IPHONE: &str = "No iPhone found. Plug it in with a cable, unlock it and tap Trust.";
pub const NOT_ANSWERING: &str = "The iPhone stopped answering.";
pub const REPLUG: &str = "Unplug and plug in the cable, then unlock the iPhone.";

/// The Device page's iPhone rows: one per paired phone; with none, one row that says how to plug
/// one in; with real phones off, one row and the red card's button. `stopped`: phones whose last
/// call from fastpilot failed on the connection (never an idle one).
pub fn rows(phones: &[Checklist], off: bool, stopped: &[String]) -> Vec<Row> {
    let row = |name: &str, detail: &str, tag, dot| Row { udid: None, name: name.into(), bad: None, detail: detail.into(), tag, dot, button: None };
    if off {
        return vec![Row { button: Some(Button { label: "Turn on…".into(), action: "allow_phones", opens: false }), ..row("Phones plugged in", "Off. Turn it on to test on an iPhone or Android phone that is plugged in.", "Off", "off") }];
    }
    if phones.is_empty() {
        return vec![row("Plugged-in iPhone", NO_IPHONE, "Not found", "off")];
    }
    phones
        .iter()
        .map(|c| {
            let os = &c.os;
            let base = Row { udid: Some(c.udid.clone()), ..row(&c.name, "", "Not set up", "warn") };
            if stopped.contains(&c.udid) && c.plugged_in {
                return Row { bad: Some(NOT_ANSWERING.into()), detail: REPLUG.into(), tag: "Not answering", dot: "fail", ..base };
            }
            if c.ready {
                let soon = c.steps.iter().any(|s| s.n == 5 && s.state == State::Soon);
                if soon {
                    return Row { detail: format!("iOS {os} · ready for tests · helper stops working tomorrow"), tag: "Ready", dot: "ok", button: button("Reinstall helper", "install_helper", false), ..base };
                }
                let app = c.steps.iter().find(|s| s.n == 6).map(|s| s.text.split(" · ").next().unwrap_or("").to_owned()).unwrap_or_default();
                return Row { detail: format!("iOS {os} · ready for tests · {app}"), tag: "Ready", dot: "ok", ..base };
            }
            let place = if c.plugged_in { "plugged in" } else { "not plugged in" };
            Row { detail: format!("iOS {os} · {place} · set up iPhone testing first"), button: button("Set up this iPhone", "open_card", false), ..base }
        })
        .collect()
}

/// An error that says the connection to the phone failed (not a build or signing problem).
pub fn lost_connection(error: &str) -> bool {
    let e = error.to_lowercase();
    ["took longer than", "connection", "disconnected", "not connected", "timed out", "lost contact"].iter().any(|w| e.contains(w))
}

/// What a session start says when the phone is not ready, for the person through Chat: the lines
/// still to do, and that fastpilot shows the card. It starts with the marker Chat turns into the
/// card; never a terminal command, a variable or a bundle id to type.
pub fn not_ready(c: &Checklist) -> String {
    let todo: Vec<&str> = c.steps.iter().filter(|s| (s.n <= 5 || s.state == State::Todo) && !matches!(s.state, State::Done | State::Soon)).map(|s| s.title).collect();
    format!(
        "{MARK}{} is not ready for tests (to do: {}). fastpilot shows the person a \"Set up this iPhone\" card below your answer and on the Device page, with a button or one instruction for each step, and checks it again by itself. Say so in one sentence: do not give terminal commands, environment variables or build steps, and do not ask for a bundle id.",
        c.udid,
        todo.join("; ")
    )
}

/// The start of `not_ready` (and of the `devices` line of a phone that is not set up).
pub const MARK: &str = "setup needed: the iPhone ";

/// The phone ids in a fastpilot tool's answer that say `MARK`, at most two.
pub fn marked(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split(MARK).skip(1) {
        let id: String = part.chars().take_while(|c| c.is_ascii_hexdigit() || *c == '-').collect();
        if (8..=40).contains(&id.len()) && !out.contains(&id) && out.len() < 2 {
            out.push(id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Profile, at, parse_devices};

    const TEAMS_ONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>IDEProvisioningTeamByIdentifier</key><dict><key>4A1B-ACCOUNT</key><array><dict>
<key>isFreeProvisioningTeam</key><true/><key>teamID</key><string>ABCDE12345</string>
<key>teamName</key><string>Yogi A.</string><key>teamType</key><string>Personal Team</string></dict></array></dict>
<key>SomethingElse</key><string>x</string></dict></plist>"#;

    const TEAMS_TWO: &str = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>IDEProvisioningTeams</key><dict><key>someone@example.com</key><array>
<dict><key>isFreeProvisioningTeam</key><integer>1</integer><key>teamID</key><string>ABCDE12345</string><key>teamName</key><string>Yogi A. (Personal Team)</string></dict>
<dict><key>isFreeProvisioningTeam</key><integer>0</integer><key>teamID</key><string>ZZZZZ99999</string><key>teamName</key><string>Motmaina Studio</string><key>teamType</key><string>Company</string></dict>
<dict><key>teamID</key><string>bad id; rm</string><key>teamName</key><string>Not an id</string></dict>
</array></dict></dict></plist>"#;

    /// The phone of E17: iOS 27.2.1, paired, plugged in with an idle connection, Developer Mode on.
    fn phone() -> DeviceFacts {
        DeviceFacts {
            udid: "00008140-000A1C2E3F45001E".into(),
            name: "Yogi's iPhone".into(),
            os_version: "27.2.1".into(),
            pairing: "paired".into(),
            tunnel: "disconnected".into(),
            developer_mode: Some("enabled".into()),
            ddi: Some(false),
            locked: None,
        }
    }

    /// The Mac of E17: Xcode 16.1 (iOS SDK 18.1), no Apple ID, no helper.
    fn mac() -> HostFacts {
        HostFacts { devicectl: true, xcodebuild: true, xcode: Some("16.1".into()), sdk: Some("18.1".into()), ..HostFacts::default() }
    }

    fn states(c: &Checklist) -> Vec<State> {
        c.steps.iter().map(|s| s.state).collect()
    }

    #[test]
    fn teams_come_from_xcode_without_the_account() {
        let one = parse_teams(TEAMS_ONE.as_bytes());
        assert_eq!(one, vec![Team { id: "ABCDE12345".into(), name: "Yogi A. (Personal Team)".into(), free: true }]);
        let two = parse_teams(TEAMS_TWO.as_bytes());
        assert_eq!(two.iter().map(|t| (t.id.as_str(), t.name.as_str(), t.free)).collect::<Vec<_>>(), vec![("ABCDE12345", "Yogi A. (Personal Team)", true), ("ZZZZZ99999", "Motmaina Studio", false)]);
        assert!(!format!("{two:?}").contains("example.com"), "the account is never kept");
        assert!(parse_teams(b"not a plist").is_empty());
        assert_eq!(team(&one, None).map(|t| t.id.as_str()), Some("ABCDE12345"), "one team: used without a question");
        assert_eq!(team(&two, None), None, "two teams: the person picks");
        assert_eq!(team(&two, Some("ZZZZZ99999")).map(|t| t.name.as_str()), Some("Motmaina Studio"));
        assert_eq!(team(&two, Some("GONE")), None, "a team Xcode no longer knows is not used");
    }

    /// E17: what the user's Mac and phone show today. Xcode too old and no Apple ID are buttons, the
    /// idle connection and Developer Mode are done, the helper and the app wait; no terminal text.
    #[test]
    fn the_e17_phone_gets_buttons_not_commands() {
        let c = checklist(&phone(), &mac(), None, at(0));
        assert_eq!(states(&c), vec![State::Todo, State::Done, State::Done, State::Todo, State::Waiting, State::Waiting]);
        assert_eq!((c.done, c.can_test, c.ready), (2, false, false));
        assert_eq!(c.steps[0].text, "Xcode 16.1 can't test iOS 27.2. Update Xcode in the App Store. It is a big download. If the App Store says it needs a newer macOS, update macOS first.");
        assert_eq!(c.steps[0].button.as_ref().map(|b| (b.label.as_str(), b.action, b.opens)), Some(("Open App Store", "open_app_store", true)));
        assert_eq!(c.steps[1].text, "Yogi's iPhone trusts this Mac.", "an idle connection is not a problem");
        assert_eq!(c.steps[3].button.as_ref().map(|b| b.action), Some("open_xcode"));
        assert_eq!(c.steps[4].button.as_ref().map(|b| b.label.as_str()), Some("Install helper on iPhone"), "shown greyed while it waits");
        let all = serde_json::to_string(&c).expect("json") + &not_ready(&c);
        for word in ["sudo", "xcode-select", "build.sh", "FASTPILOT_", "DEVELOPMENT_TEAM", "bundle id of", "ios doctor"] {
            assert!(!all.contains(word), "{word} in {all}");
        }
        assert!(not_ready(&c).starts_with("setup needed: the iPhone 00008140-000A1C2E3F45001E is not ready for tests (to do: Xcode can test this iPhone; Signed in with an Apple ID; fastpilot helper on the iPhone)."), "{}", not_ready(&c));
        assert_eq!(marked(&format!("run failed: {}", not_ready(&c))), vec!["00008140-000A1C2E3F45001E".to_owned()]);
    }

    #[test]
    fn each_line_moves_on_by_itself() {
        let d = phone();
        // Not plugged in, Developer Mode off, Xcode missing.
        let away = DeviceFacts { tunnel: "unavailable".into(), developer_mode: Some("disabled".into()), ..d.clone() };
        let none = HostFacts::default();
        let c = checklist(&away, &none, None, at(0));
        assert_eq!(states(&c)[..4], [State::Todo, State::Todo, State::Todo, State::Todo]);
        assert!(c.steps[0].text.starts_with("Install Xcode from the App Store."));
        assert_eq!(c.steps[1].text, "Plug in your iPhone with a cable, unlock it and tap Trust.");
        assert!(c.steps[2].hint.as_deref().is_some_and(|h| h.contains("Finish step 1 first")));
        assert!(!c.plugged_in);
        // A locked phone (known at a session start).
        let locked = DeviceFacts { locked: Some(true), ..d.clone() };
        assert_eq!(checklist(&locked, &mac(), None, at(0)).steps[1].text, "Unlock your iPhone and tap Trust.");

        // Xcode 27 and one free team: the helper is the next click.
        let one = parse_teams(TEAMS_ONE.as_bytes());
        let newer = HostFacts { xcode: Some("27.1".into()), sdk: Some("27.1".into()), teams: one.clone(), ..mac() };
        let c = checklist(&d, &newer, None, at(0));
        assert_eq!(states(&c), vec![State::Done, State::Done, State::Done, State::Done, State::Todo, State::Waiting]);
        assert_eq!(c.steps[0].text, "Xcode 27.1 can test iOS 27.2.");
        assert_eq!(c.steps[3].text, "Using Yogi A. (Personal Team).");
        assert_eq!(c.steps[4].button.as_ref().map(|b| b.action), Some("install_helper"));

        // Two teams: a list, until one is picked.
        let two = HostFacts { teams: parse_teams(TEAMS_TWO.as_bytes()), ..newer.clone() };
        let c = checklist(&d, &two, None, at(0));
        assert_eq!((c.steps[3].state, c.steps[3].teams.len(), c.steps[4].state), (State::Todo, 2, State::Waiting));
        assert_eq!(checklist(&d, &two, Some("ZZZZZ99999"), at(0)).steps[3].text, "Using Motmaina Studio.");

        // The helper built for this phone: 7 days, the day before, expired; built for another phone.
        let profile = Profile { expires: at(7 * 86_400), devices: vec![d.udid.clone()], team: "ABCDE12345".into(), app: "FastpilotHost.app".into() };
        let built = HostFacts { profiles: vec![profile.clone()], ..newer.clone() };
        let c = checklist(&d, &built, None, at(0));
        assert_eq!((c.steps[4].state, c.can_test, c.steps[5].state, c.ready), (State::Done, true, State::Todo, false));
        assert!(c.steps[4].text.contains("Free Apple ID: it stops working after 7 days"));
        let c = checklist(&d, &built, None, at(7 * 86_400 - 3600));
        assert_eq!((c.steps[4].state, c.steps[4].text.as_str(), c.can_test), (State::Soon, "The helper stops working tomorrow.", true));
        assert_eq!(c.steps[4].button.as_ref().map(|b| b.label.as_str()), Some("Reinstall helper"));
        let c = checklist(&d, &built, None, at(8 * 86_400));
        assert_eq!((c.steps[4].state, c.steps[4].why.as_deref(), c.can_test), (State::Problem, Some("The helper expired."), false));
        let other = HostFacts { profiles: vec![Profile { devices: vec!["OTHER".into()], ..profile }], ..newer };
        assert_eq!(checklist(&d, &other, None, at(0)).steps[4].state, State::Todo);
    }

    #[test]
    fn the_helper_install_shows_on_line_5() {
        let newer = HostFacts { xcode: Some("27.1".into()), sdk: Some("27.1".into()), teams: parse_teams(TEAMS_ONE.as_bytes()), ..mac() };
        let base = checklist(&phone(), &newer, None, at(0));
        let job = |stage| Job { udid: phone().udid, stage, since_ms: 1_000, reason: Some("No Accounts.".into()), details: Some("full".into()) };
        for (stage, text) in [(Stage::Building, "Building the helper…"), (Stage::Installing, "Installing on the iPhone…"), (Stage::Starting, "Starting the helper…")] {
            let mut c = base.clone();
            with_job(&mut c, &job(stage));
            assert_eq!((c.steps[4].state, c.steps[4].text.as_str(), c.steps[4].since_ms, c.steps[4].button.is_none()), (State::Working, text, Some(1_000), true));
        }
        let mut c = base.clone();
        with_job(&mut c, &job(Stage::Failed));
        assert_eq!((c.steps[4].state, c.steps[4].why.as_deref(), c.steps[4].text.as_str(), c.steps[4].details.as_deref()), (State::Problem, Some("Couldn't install the helper."), "Xcode says: No Accounts.", Some("full")));
        let mut c = base.clone();
        with_job(&mut c, &job(Stage::Done));
        assert_eq!(c, base, "done shows from the helper's profile");
        assert_eq!(reason("note: x\n/Users/u/p.xcodeproj: error: No Accounts: Add a new account in Accounts settings\n** BUILD FAILED **"), "No Accounts: Add a new account in Accounts settings.");
        assert_eq!(reason("devicectl took longer than 300 s"), "devicectl took longer than 300 s.");
        let shared = home_as_tilde("Signing Identity: \"Apple Development: Yogi Ariyanto (ABCDE12345)\"\nerror: No profile for team someone.name+ios@example.co.id. Contact a@b.");
        assert_eq!(shared, "Signing Identity: \"Apple Development: <you>\"\nerror: No profile for team <email>. Contact a@b.", "no real name or Apple ID in Copy details");
        assert!(valid_prefix("dev.fastpilot.m0a1b2c3d") && !valid_prefix("dev.fastpilot.m0A1B2C3D") && !valid_prefix("com.evil;rm") && !valid_prefix("dev.fastpilot.m0a1b2c3"));
    }

    #[test]
    fn the_app_list_and_its_best_match() {
        let v = serde_json::json!({ "result": { "apps": [
            { "bundleIdentifier": "com.motmaina.customer", "name": "Motmaina", "hidden": false },
            { "bundleIdentifier": "com.apple.mobilesafari", "name": "Safari" },
            { "bundleIdentifier": "dev.fastpilot.m0a1b2c3d.runner", "name": "FastpilotHost" },
            { "bundleIdentifier": "com.tokopedia.tkpd", "name": "Tokopedia" },
            { "bundleIdentifier": "com.x.clip", "name": "Clip", "appClip": true },
            { "bundleIdentifier": "bad id;rm", "name": "Bad" },
            { "bundleIdentifier": "com.gojek.app", "name": "Gojek\u{202e}" }
        ] } });
        let apps = parse_apps(&v);
        assert_eq!(apps.iter().map(|a| (a.name.as_str(), a.bundle.as_str())).collect::<Vec<_>>(), vec![("Gojek", "com.gojek.app"), ("Motmaina", "com.motmaina.customer"), ("Tokopedia", "com.tokopedia.tkpd")]);
        assert_eq!(best_match(&apps, "Motmaina web-stg").0.map(|a| a.bundle.as_str()), Some("com.motmaina.customer"));
        assert_eq!(best_match(&apps, "Shopee staging"), (None, true));
        assert_eq!(best_match(&apps, "My app"), (None, false));
        assert_eq!(best_match(&apps, "Your website"), (None, false), "no word to look for");
        assert!(is_default_app_name("Your website") && is_default_app_name("your website (2)") && is_default_app_name("Demo") && is_default_app_name("Local page"));
        assert!(!is_default_app_name("Motmaina web-stg") && !is_default_app_name("Your Shop") && !is_default_app_name("Demo shop"));
        let newer = HostFacts { xcode: Some("27.1".into()), sdk: Some("27.1".into()), teams: parse_teams(TEAMS_ONE.as_bytes()), profiles: vec![Profile { expires: at(7 * 86_400), devices: vec![], team: "T".into(), app: "FastpilotHost.app".into() }], ..mac() };
        let mut c = checklist(&phone(), &newer, None, at(0));
        assert_eq!((c.steps[5].state, c.steps[5].button.as_ref().map(|b| b.action)), (State::Todo, Some("pick_app")));
        with_app(&mut c, "Motmaina", "com.motmaina.customer");
        assert_eq!((c.steps[5].state, c.steps[5].text.as_str(), c.ready, c.done), (State::Done, "Motmaina · com.motmaina.customer", true, 6));
        let mut waiting = checklist(&phone(), &mac(), None, at(0));
        with_app(&mut waiting, "Motmaina", "com.motmaina.customer");
        assert_eq!(waiting.steps[5].state, State::Waiting, "an app is used only once the helper is there");
    }

    #[test]
    fn a_newer_xcode_on_the_mac_is_one_click() {
        let x27 = crate::xcode::Installed { path: "/Applications/Xcode-27.1.app".into(), version: "27.1".into(), sdk: Some("27.1".into()) };
        let x16 = crate::xcode::Installed { path: "/Applications/Xcode.app".into(), version: "16.1".into(), sdk: Some("18.1".into()) };
        let both = HostFacts { xcodes: vec![x27.clone(), x16.clone()], ..mac() };
        let c = checklist(&phone(), &both, None, at(0));
        assert_eq!((c.steps[0].state, c.steps[0].text.as_str()), (State::Todo, "Xcode 27.1 is installed on this Mac, but Xcode 16.1 is in use."));
        assert_eq!(c.steps[0].button.as_ref().map(|b| (b.label.as_str(), b.action, b.opens)), Some(("Use Xcode 27.1", "use_xcode", false)));
        let only_old = HostFacts { xcodes: vec![x16], ..mac() };
        assert_eq!(checklist(&phone(), &only_old, None, at(0)).steps[0].button.as_ref().map(|b| b.action), Some("open_app_store"));
    }

    /// Design Critic #1/#5 (v0.7.6 parity): the rows of E17a/g/h/i.
    #[test]
    fn device_rows_say_found_ready_soon_and_stopped() {
        assert_eq!(rows(&[], false, &[]), vec![Row { udid: None, name: "Plugged-in iPhone".into(), bad: None, detail: NO_IPHONE.into(), tag: "Not found", dot: "off", button: None }]);
        let off = rows(&[], true, &[]);
        assert_eq!((off[0].name.as_str(), off[0].tag, off[0].button.as_ref().map(|b| b.action)), ("Phones plugged in", "Off", Some("allow_phones")));
        let c = checklist(&phone(), &mac(), None, at(0));
        let r = &rows(std::slice::from_ref(&c), false, &[])[0];
        assert_eq!((r.detail.as_str(), r.tag, r.button.as_ref().map(|b| b.label.as_str())), ("iOS 27.2.1 · plugged in · set up iPhone testing first", "Not set up", Some("Set up this iPhone")));
        let r = &rows(std::slice::from_ref(&c), false, std::slice::from_ref(&c.udid))[0];
        assert_eq!((r.bad.as_deref(), r.detail.as_str(), r.tag, r.button.is_none()), (Some(NOT_ANSWERING), REPLUG, "Not answering", true));
        let newer = HostFacts { xcode: Some("27.1".into()), sdk: Some("27.1".into()), teams: parse_teams(TEAMS_ONE.as_bytes()), profiles: vec![Profile { expires: at(7 * 86_400), devices: vec![], team: "T".into(), app: "FastpilotHost.app".into() }], ..mac() };
        let mut ready = checklist(&phone(), &newer, None, at(0));
        with_app(&mut ready, "Motmaina", "com.motmaina.customer");
        let r = &rows(std::slice::from_ref(&ready), false, &[])[0];
        assert_eq!((r.detail.as_str(), r.tag, r.button.is_none()), ("iOS 27.2.1 · ready for tests · Motmaina", "Ready", true), "only Ready on the right");
        let mut soon = checklist(&phone(), &newer, None, at(7 * 86_400 - 3600));
        with_app(&mut soon, "Motmaina", "com.motmaina.customer");
        let r = &rows(std::slice::from_ref(&soon), false, &[])[0];
        assert_eq!((r.detail.as_str(), r.tag, r.button.as_ref().map(|b| (b.label.as_str(), b.action))), ("iOS 27.2.1 · ready for tests · helper stops working tomorrow", "Ready", Some(("Reinstall helper", "install_helper"))));
        assert!(lost_connection("Connection with the remote side was unexpectedly closed.") && lost_connection("devicectl device info apps took longer than 30 s") && !lost_connection("No Accounts: Add a new account"));
    }

    #[test]
    fn the_offline_fixture_lists_the_phone() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/devicectl-offline.json")).expect("json");
        let d = &parse_devices(&v)[0];
        let c = checklist(d, &mac(), None, at(0));
        assert_eq!((c.plugged_in, c.steps[1].state), (false, State::Todo));
        assert!(marked("setup needed: the iPhone ; rm -rf / is not ready").is_empty(), "only an id");
    }
}
