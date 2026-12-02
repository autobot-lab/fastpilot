//! E17 (v0.7.6): the "Set up this iPhone" card behind the Device page and Chat. `GET
//! /api/ios/setup` answers the checklist of every paired iPhone (`fastpilot_ios::setup`), read
//! again every few seconds while a card shows; `POST` runs the button of a line. Only a person's
//! click on the page reaches it (the page guard: cookie, Origin, JSON); Chat's AI has no tool for
//! it. What a button may do is fixed here: open the App Store's Xcode page, open Xcode, remember a
//! team Xcode knows. Nothing about the phone leaves the Mac, and nothing is sent to the phone:
//! the list comes from `devicectl list devices`, which does not open a connection to it.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use fastpilot_ios::setup;

/// Xcode on the Mac App Store (a fixed address; never one a page or the bot wrote).
const APP_STORE_XCODE: &str = "macappstore://apps.apple.com/app/xcode/id497799835";

fn refuse(status: StatusCode, why: &str) -> Response {
    (status, axum::Json(json!({ "error": why }))).into_response()
}

/// The last answer, for a page and a Chat card asking at the same time (each asks every 4 s).
static LAST: Mutex<Option<(Instant, Value)>> = Mutex::new(None);

async fn state() -> Value {
    if let Some((at, v)) = LAST.lock().unwrap_or_else(|p| p.into_inner()).as_ref()
        && at.elapsed() < Duration::from_millis(2500)
    {
        return v.clone();
    }
    let v = read().await;
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some((Instant::now(), v.clone()));
    v
}

fn forget() {
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Real phones are turned off (`allow_physical_devices = false`), as it is now: not `config::flag`,
/// which this process pins once read; the person may have just turned it on with the red card.
fn phones_off() -> bool {
    match fastpilot_core::config::current("allow_physical_devices") {
        fastpilot_core::config::Source::Env(v) | fastpilot_core::config::Source::File(v) => matches!(v.trim().to_lowercase().as_str(), "0" | "false" | "no" | "off"),
        fastpilot_core::config::Source::Default => false,
    }
}

/// Phones whose last call from fastpilot failed on the connection ("The iPhone stopped
/// answering."); a later call that works, or the phone being unplugged, clears it.
static STOPPED: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());

fn answered(udid: &str, error: Option<&str>) {
    let changed = {
        let mut s = STOPPED.lock().unwrap_or_else(|p| p.into_inner());
        match error {
            Some(e) if setup::lost_connection(e) => s.insert(udid.to_owned()),
            Some(_) => false,
            None => s.remove(udid),
        }
    };
    // The rows follow at once, not after the page's next cached read.
    if changed {
        forget();
    }
}

/// The page's rows from the phones (also on a Mac without Xcode: "No iPhone found").
fn with_rows(mut v: Value, phones: &[setup::Checklist], off: bool) -> Value {
    let stopped: Vec<String> = STOPPED.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect();
    v["rows"] = if cfg!(target_os = "macos") || off { serde_json::to_value(setup::rows(phones, off, &stopped)).unwrap_or_default() } else { json!([]) };
    v
}

async fn read() -> Value {
    let off = phones_off();
    if !cfg!(target_os = "macos") {
        return with_rows(json!({ "phones": [], "off": off }), &[], off);
    }
    // No Xcode (or no devicectl): no phone is listed; the simulator line says what to install.
    let devices = fastpilot_ios::device::list_quiet().await.unwrap_or_default();
    // An unplugged phone is "not plugged in", not "stopped answering".
    STOPPED.lock().unwrap_or_else(|p| p.into_inner()).retain(|u| devices.iter().any(|d| &d.udid == u && d.reachable()));
    if devices.is_empty() {
        return with_rows(json!({ "phones": [], "off": off }), &[], off);
    }
    let host = fastpilot_ios::device::host().await;
    let chosen = setup::chosen_team();
    let now = SystemTime::now();
    let jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let phones: Vec<setup::Checklist> = devices
        .iter()
        .map(|d| {
            let mut c = setup::checklist(d, &host, chosen.as_deref(), now);
            if let Some(j) = jobs.get(&d.udid) {
                setup::with_job(&mut c, j);
            }
            if let Some(a) = setup::picked_app(&d.udid) {
                setup::with_app(&mut c, &a.name, &a.bundle);
            }
            c
        })
        .collect();
    with_rows(json!({ "phones": phones, "off": off }), &phones, off)
}

/// `GET /api/ios/setup[?udid=]`: `{phones: [checklist], off}` (`off`: real phones are turned off,
/// `allow_physical_devices = false`).
pub async fn api_state(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let mut v = state().await;
    // Real phones turned on or off a moment ago (the red card): the rows follow at once.
    if v["off"].as_bool() != Some(phones_off()) {
        forget();
        v = state().await;
    }
    if let Some(udid) = q.get("udid")
        && let Some(list) = v["phones"].as_array_mut()
    {
        list.retain(|p| p["udid"].as_str() == Some(udid.as_str()));
    }
    axum::Json(v).into_response()
}

/// `POST /api/ios/setup` `{udid, action, team?}`: the button of one line, for a phone that is listed.
pub async fn api_change(axum::Json(body): axum::Json<Value>) -> Response {
    let udid = body["udid"].as_str().unwrap_or("");
    forget();
    let v = state().await;
    let Some(phone) = v["phones"].as_array().into_iter().flatten().find(|p| p["udid"].as_str() == Some(udid)) else {
        return refuse(StatusCode::NOT_FOUND, "That iPhone is not plugged in or not paired with this Mac.");
    };
    let action = body["action"].as_str().unwrap_or("");
    // Only a button the card shows now (an app is picked again with Change once line 6 is done).
    let shown = phone["steps"].as_array().into_iter().flatten().any(|s| (s["button"]["action"].as_str() == Some(action) && s["state"] != "waiting") || (action == "pick_app" && s["n"] == 6 && s["state"] == "done"));
    if !shown {
        return refuse(StatusCode::CONFLICT, "That step is not ready yet, or already done.");
    }
    let r = match action {
        "open_app_store" => open(&[APP_STORE_XCODE]).map(|_| "The App Store shows Xcode. This card checks again by itself when it is installed.".to_owned()),
        "open_xcode" => open(&["-b", "com.apple.dt.Xcode"]).map(|_| "Xcode is open. Choose Xcode › Settings › Accounts and add your Apple ID.".to_owned()),
        "pick_team" => {
            let teams = fastpilot_ios::device::host().await.teams;
            setup::choose_team(&teams, body["team"].as_str().unwrap_or(""))
        }
        "install_helper" => start_install(udid).await,
        "use_xcode" => {
            let host = fastpilot_ios::device::host().await;
            let os = phone["os"].as_str().unwrap_or("");
            match fastpilot_ios::xcode::newer_for(&host.xcodes, os, host.xcode.as_deref()) {
                Some(x) => fastpilot_ios::xcode::choose(x),
                None => Err("There is no newer Xcode on this Mac for this iPhone.".into()),
            }
        }
        "pick_app" => {
            let name = phone["name"].as_str().unwrap_or("The iPhone").to_owned();
            match pick_app(udid, &name, body["bundle"].as_str().unwrap_or(""), body["agent"].as_str().unwrap_or(""), body["card"].as_str()).await {
                Ok((line, continued)) => {
                    forget();
                    return axum::Json(json!({ "ok": line, "continued": continued })).into_response();
                }
                Err(e) => Err(e),
            }
        }
        _ => Err("Unknown step.".to_owned()),
    };
    forget();
    match r {
        Ok(ok) => axum::Json(json!({ "ok": ok })).into_response(),
        Err(e) => refuse(StatusCode::CONFLICT, &e),
    }
}

/// The apps on each phone, read when line 6 asks (it opens a connection to the phone), kept 30 s.
static APPS: Mutex<std::collections::BTreeMap<String, (Instant, Vec<setup::PhoneApp>)>> = Mutex::new(std::collections::BTreeMap::new());

async fn phone_apps(udid: &str, fresh: bool) -> Result<Vec<setup::PhoneApp>, String> {
    if !fresh
        && let Some((at, list)) = APPS.lock().unwrap_or_else(|p| p.into_inner()).get(udid)
        && at.elapsed() < Duration::from_secs(30)
    {
        return Ok(list.clone());
    }
    const WHY: &str = "Could not read the apps on the iPhone. Unlock it and keep it plugged in.";
    let read = fastpilot_ios::device::devicectl_json_within(&["device", "info", "apps", "--device", udid], 30).await;
    let error = match &read {
        Ok(v) => devicectl_error(v),
        Err(e) => Some(e.clone()),
    };
    answered(udid, error.as_deref());
    if error.is_some() {
        forget();
        return Err(WHY.into());
    }
    let list = read.map(|v| setup::parse_apps(&v)).unwrap_or_default();
    APPS.lock().unwrap_or_else(|p| p.into_inner()).insert(udid.to_owned(), (Instant::now(), list.clone()));
    Ok(list)
}

/// What the agent's app goes by: the text `Best match` looks for (its app's name, else the agent's
/// own name), the name the card may show when the app is not on the phone (a name the person
/// gave the app; never the agent's name or a default like "Your website"), and whether it has
/// an app at all.
fn wanted(agent: &str) -> (String, Option<String>, bool) {
    let a = crate::agents::get_or_default(agent);
    match crate::agents::app_of(&a) {
        Some(x) => {
            let shown = (!setup::is_default_app_name(&x.name)).then(|| x.name.clone());
            (x.name, shown, true)
        }
        None => (a.name, None, false),
    }
}

/// `GET /api/ios/apps?udid=&agent=`: the apps on a listed phone whose line 6 is open, by name, with
/// the one matching the agent's app (`best`), else the app's own name (`missing`) or, for a name
/// fastpilot made up, `install_hint`. Shown only:
/// nothing about the phone's other apps is stored.
pub async fn api_apps(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let udid = q.get("udid").map(String::as_str).unwrap_or("");
    let v = state().await;
    let open = v["phones"].as_array().into_iter().flatten().filter(|p| p["udid"].as_str() == Some(udid)).flat_map(|p| p["steps"].as_array().cloned().unwrap_or_default()).any(|s| s["n"] == 6 && (s["state"] == "todo" || s["state"] == "done"));
    if !open {
        return refuse(StatusCode::CONFLICT, "Finish the steps above first.");
    }
    match phone_apps(udid, false).await {
        Ok(apps) => {
            let (look, shown, has_app) = wanted(q.get("agent").map(String::as_str).unwrap_or(""));
            let (best, not_found) = setup::best_match(&apps, &look);
            // E17-T1: "Motmaina web-stg isn't on this iPhone…" with the whole name, or "Install your
            // app…" when its name is one fastpilot made up; nothing when there is nothing to match.
            let missing = if not_found { shown.clone() } else { None };
            let install_hint = best.is_none() && missing.is_none() && (not_found || (has_app && shown.is_none()));
            axum::Json(json!({ "apps": apps, "best": best.map(|b| b.bundle.clone()), "missing": missing, "install_hint": install_hint })).into_response()
        }
        Err(e) => refuse(StatusCode::CONFLICT, &e),
    }
}

/// Use `bundle` (on the phone's list) for phone `udid`: remembered for the phone, added as an iPhone
/// app under `agent` (next to a website it has, F7). From a Chat card, Chat then goes on with the
/// request that asked for the phone. `(line, continued)`.
async fn pick_app(udid: &str, phone: &str, bundle: &str, agent: &str, card: Option<&str>) -> Result<(String, bool), String> {
    if !setup::valid_bundle(bundle) {
        return Err("That app isn't on this iPhone.".into());
    }
    let mut apps = phone_apps(udid, false).await?;
    if !apps.iter().any(|a| a.bundle == bundle) {
        apps = phone_apps(udid, true).await?;
    }
    let app = apps.into_iter().find(|a| a.bundle == bundle).ok_or("That app isn't on this iPhone.")?;
    // The agent the card is for: a Chat card's own chat, else the one the page names.
    let agent = match card.and_then(crate::chat::card_agent) {
        Some(a) => a,
        None => crate::agents::get_or_default(agent).id,
    };
    let record = match crate::apps::list().into_iter().find(|a| a.targets.ios.as_deref() == Some(bundle)) {
        Some(a) => a,
        None => crate::apps::add(&app.name, crate::apps::Targets { ios: Some(bundle.to_owned()), ..Default::default() })?,
    };
    let beside = crate::agents::add_phone_app(&agent, &record.id)?;
    setup::pick_app(udid, &app)?;
    let mut line = format!("{phone} is ready for tests. I will use {} ({bundle}).", app.name);
    if beside {
        line.push_str(&format!(" Added {} as an iPhone app. Your website app is unchanged.", app.name));
    }
    let continued = match card {
        Some(id) => crate::chat::iphone_ready(id, &line).unwrap_or(false),
        None => false,
    };
    Ok((line, continued))
}

/// The helper installs, by phone: the one running and the last one that ended (failed or done).
static JOBS: Mutex<std::collections::BTreeMap<String, setup::Job>> = Mutex::new(std::collections::BTreeMap::new());

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn set_stage(udid: &str, stage: setup::Stage) {
    let mut jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner());
    let j = jobs.entry(udid.to_owned()).or_insert_with(|| setup::Job { udid: udid.to_owned(), stage, since_ms: now_ms(), reason: None, details: None });
    if j.stage != stage {
        *j = setup::Job { udid: udid.to_owned(), stage, since_ms: now_ms(), reason: None, details: None };
    }
    drop(jobs);
    forget();
}

fn failed(udid: &str, reason: String, details: String) {
    JOBS.lock().unwrap_or_else(|p| p.into_inner()).insert(udid.to_owned(), setup::Job { udid: udid.to_owned(), stage: setup::Stage::Failed, since_ms: now_ms(), reason: Some(reason), details: Some(setup::home_as_tilde(&details)) });
    forget();
}

/// Install helper: the person's click on line 5, for a listed phone whose lines 1–4 are done. One
/// install at a time on this Mac (a build takes minutes and the phone must stay plugged in).
async fn start_install(udid: &str) -> Result<String, String> {
    let host = fastpilot_ios::device::host().await;
    let team = setup::team(&host.teams, setup::chosen_team().as_deref()).cloned().ok_or("Sign in with your Apple ID in Xcode first.")?;
    let prefix = setup::prefix()?;
    {
        let mut jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner());
        if jobs.values().any(|j| !matches!(j.stage, setup::Stage::Failed | setup::Stage::Done)) {
            return Err("The helper is already being installed. Wait until it ends.".into());
        }
        jobs.insert(udid.to_owned(), setup::Job { udid: udid.to_owned(), stage: setup::Stage::Building, since_ms: now_ms(), reason: None, details: None });
    }
    let u = udid.to_owned();
    tokio::spawn(async move {
        if let Err((reason, details)) = install(&u, &team.id, &prefix).await {
            failed(&u, reason, details);
        }
    });
    Ok("Building the helper. Keep the iPhone plugged in and unlocked.".into())
}

const BUILD_LIMIT: Duration = Duration::from_secs(30 * 60);
const INSTALL_LIMIT_SECS: u64 = 300;
const TRUST_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Build the helper from the sources in this binary into `~/.fastpilot/ios/build-device`, signed
/// automatically for `team` with bundle ids under `prefix`, install it on the phone and start it
/// once (which is where a free Apple ID's developer must be trusted on the phone). Every step is
/// bounded; Err is Xcode's reason in one line and the full message.
async fn install(udid: &str, team: &str, prefix: &str) -> Result<(), (String, String)> {
    let fail = |what: &str| (what.to_owned(), what.to_owned());
    // Only ids fastpilot read itself reach Xcode, and never through a shell.
    if !team.chars().all(|c| c.is_ascii_alphanumeric()) || !setup::valid_prefix(prefix) || !udid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(fail("The team, the phone or the bundle prefix is not valid."));
    }
    let home = setup::dir();
    let (src, build) = (home.join("src"), setup::build_dir());
    crate::ios_setup::write_sources(&src).map_err(|e| fail(&format!("The helper's files could not be written ({e}).")))?;
    let _ = std::fs::remove_dir_all(build.join("Build/Products"));
    let log_path = home.join("helper-build.log");
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let _ = std::fs::remove_file(&log_path);
    let log = open.open(&log_path).map_err(|e| fail(&format!("The build log could not be written ({e}).")))?;
    let err = log.try_clone().map_err(|e| fail(&e.to_string()))?;
    let mut cmd = fastpilot_ios::xcode::command("xcodebuild");
    cmd.arg("build-for-testing")
        .arg("-project")
        .arg(src.join("ios-runner/FastpilotRunner.xcodeproj"))
        .args(["-scheme", "FastpilotRunnerDevice", "-destination", &format!("id={udid}"), "-derivedDataPath"])
        .arg(&build)
        .args(["-allowProvisioningUpdates", "-allowProvisioningDeviceRegistration", "CODE_SIGN_STYLE=Automatic", "CODE_SIGN_IDENTITY=Apple Development"])
        .arg(format!("DEVELOPMENT_TEAM={team}"))
        .arg(format!("FASTPILOT_BUNDLE_PREFIX={prefix}"))
        .arg("-quiet")
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(err)
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| fail(&format!("Xcode could not start ({e}).")))?;
    let status = match tokio::time::timeout(BUILD_LIMIT, child.wait()).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(fail(&format!("Xcode stopped ({e})."))),
        Err(_) => {
            let _ = child.kill().await;
            return Err(fail("The build took longer than 30 minutes."));
        }
    };
    let text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let tail = |t: &str| t.lines().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    if !status.success() {
        return Err((setup::reason(&text), tail(&text)));
    }
    let products = build.join("Build/Products/Debug-iphoneos");
    let apps: Vec<std::path::PathBuf> = std::fs::read_dir(&products)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "app") && !p.to_string_lossy().contains("Demo"))
        .collect();
    if apps.is_empty() {
        return Err(("the build made no helper app.".into(), tail(&text)));
    }

    set_stage(udid, setup::Stage::Installing);
    for app in &apps {
        let path = app.to_string_lossy().into_owned();
        let v = fastpilot_ios::device::devicectl_json_within(&["device", "install", "app", "--device", udid, &path], INSTALL_LIMIT_SECS).await.inspect_err(|e| answered(udid, Some(e))).map_err(|e| (setup::reason(&e), e.clone()))?;
        if let Some(why) = devicectl_error(&v) {
            answered(udid, Some(&why));
            return Err((setup::reason(&why), v.to_string()));
        }
        answered(udid, None);
    }

    // Start the helper once: a free Apple ID's apps start only after the person trusts the
    // developer on the phone; it is tried again every 3 s until then (10 minutes at most).
    set_stage(udid, setup::Stage::Starting);
    let bundle = format!("{prefix}.runner");
    let started = Instant::now();
    loop {
        let v = fastpilot_ios::device::devicectl_json_within(&["device", "process", "launch", "--device", udid, &bundle], 60).await;
        let why = match &v {
            Ok(v) => devicectl_error(v),
            Err(e) => Some(e.clone()),
        };
        let Some(why) = why else { break };
        if !fastpilot_ios::runner::classify(&why).is_some_and(|h| h.contains("VPN & Device Management")) {
            return Err((setup::reason(&why), why));
        }
        if started.elapsed() > TRUST_LIMIT {
            return Err(("the developer was not trusted on the iPhone within 10 minutes.".into(), why));
        }
        set_stage(udid, setup::Stage::Trust);
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    set_stage(udid, setup::Stage::Done);
    Ok(())
}

/// devicectl's own error in its JSON (`error`, or an outcome that is not success), in words.
fn devicectl_error(v: &Value) -> Option<String> {
    if v["error"].is_null() && v["info"]["outcome"].as_str().is_none_or(|o| o == "success") {
        return None;
    }
    fn find(v: &Value) -> Option<String> {
        match v {
            Value::Object(m) => {
                for k in ["NSLocalizedDescription", "localizedDescription", "NSLocalizedFailureReason"] {
                    if let Some(s) = m.get(k).and_then(|x| x.as_str().map(str::to_owned).or_else(|| x["string"].as_str().map(str::to_owned))) {
                        return Some(s);
                    }
                }
                m.values().find_map(find)
            }
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    Some(find(&v["error"]).unwrap_or_else(|| format!("devicectl: {}", v["info"]["outcome"].as_str().unwrap_or("failed"))))
}

/// macOS `open` with fixed arguments (an App Store page, Xcode by its bundle id).
fn open(args: &[&str]) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("This needs a Mac.".into());
    }
    let st = std::process::Command::new("open").args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map_err(|e| e.to_string())?;
    if st.success() { Ok(()) } else { Err("macOS could not open it.".into()) }
}
