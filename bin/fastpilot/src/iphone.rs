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

async fn read() -> Value {
    let off = !fastpilot_core::config::flag("allow_physical_devices");
    if !cfg!(target_os = "macos") {
        return json!({ "phones": [], "off": off });
    }
    // No Xcode (or no devicectl): no phone is listed; the simulator line says what to install.
    let devices = fastpilot_ios::device::list_quiet().await.unwrap_or_default();
    if devices.is_empty() {
        return json!({ "phones": [], "off": off });
    }
    let host = fastpilot_ios::device::host().await;
    let chosen = setup::chosen_team();
    let now = SystemTime::now();
    let phones: Vec<setup::Checklist> = devices.iter().map(|d| setup::checklist(d, &host, chosen.as_deref(), now)).collect();
    json!({ "phones": phones, "off": off })
}

/// `GET /api/ios/setup[?udid=]`: `{phones: [checklist], off}` (`off`: real phones are turned off,
/// `allow_physical_devices = false`).
pub async fn api_state(axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>) -> Response {
    let mut v = state().await;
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
    // Only a button the card shows now.
    let shown = phone["steps"].as_array().into_iter().flatten().any(|s| s["button"]["action"].as_str() == Some(action) && s["state"] != "waiting");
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
        // E17 PR 2 builds and installs the helper from here.
        "install_helper" => Err("Installing the helper from this card comes with the next fastpilot update.".to_owned()),
        _ => Err("Unknown step.".to_owned()),
    };
    forget();
    match r {
        Ok(ok) => axum::Json(json!({ "ok": ok })).into_response(),
        Err(e) => refuse(StatusCode::CONFLICT, &e),
    }
}

/// macOS `open` with fixed arguments (an App Store page, Xcode by its bundle id).
fn open(args: &[&str]) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("This needs a Mac.".into());
    }
    let st = std::process::Command::new("open").args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map_err(|e| e.to_string())?;
    if st.success() { Ok(()) } else { Err("macOS could not open it.".into()) }
}
