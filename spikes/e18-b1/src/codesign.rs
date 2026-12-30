//! Signs the runner with a certificate and a development profile that are already on this Mac.
//! Apple's own `codesign` uses the key: this program never reads, copies or exports it.

use crate::{Ctx, Res, image::sha256, ui::Stop, ui::Ui};
use plist::{Dictionary, Value};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use std::{
    ffi::OsString,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::SystemTime,
};
use tokio::process::Command;

/// Not the id of fastpilot's own helper, so a run cannot replace or remove that one.
const APP_ID: &str = "com.fastpilot.spike.uitests.xctrunner";
const PROFILES: [&str; 2] = [
    "Library/Developer/Xcode/UserData/Provisioning Profiles",
    "Library/MobileDevice/Provisioning Profiles",
];

/// What `sign` needs: which certificate, which profile, which app id.
pub struct Identity {
    /// SHA-1 of the certificate, the way `codesign --sign` takes it.
    certificate: String,
    profile: Vec<u8>,
    entitlements: Dictionary,
    pub bundle_id: String,
}

/// The answers for one profile, in the order they are printed.
struct Match {
    expires: SystemTime,
    dated: bool,
    phone: Option<bool>,
    certificate: Option<String>,
    bundle_id: Option<String>,
    debug: bool,
}

impl Match {
    fn new(profile: &Dictionary, certificates: &[String], phone: Option<&str>) -> Self {
        let list = |key: &str| profile.get(key).and_then(Value::as_array);
        let rights = profile.get("Entitlements").and_then(Value::as_dictionary);
        let app_id = rights.and_then(|e| e.get("application-identifier")?.as_string());
        let expires = profile.get("ExpirationDate").and_then(Value::as_date);
        let expires = expires.map_or(SystemTime::UNIX_EPOCH, SystemTime::from);
        let mut own = list("DeveloperCertificates").into_iter().flatten();
        Self {
            expires,
            dated: expires > SystemTime::now(),
            phone: phone.map(|udid| {
                let mut phones = list("ProvisionedDevices").into_iter().flatten();
                phones.any(|p| p.as_string().is_some_and(|p| p.eq_ignore_ascii_case(udid)))
            }),
            certificate: own.find_map(|c| {
                let hash = sha1(c.as_data()?);
                certificates.contains(&hash).then_some(hash)
            }),
            bundle_id: app_id.and_then(bundle_id),
            debug: rights.and_then(|e| e.get("get-task-allow")?.as_boolean()) == Some(true),
        }
    }

    fn answers(&self) -> [(&'static str, Option<bool>); 5] {
        [
            ("the profile is not expired", Some(self.dated)),
            ("the profile contains this phone", self.phone),
            (
                "the profile contains the certificate",
                Some(self.certificate.is_some()),
            ),
            (
                "the profile's app id fits our runner",
                Some(self.bundle_id.is_some()),
            ),
            ("the profile allows testing", Some(self.debug)),
        ]
    }

    fn yes(&self) -> usize {
        let answers = self.answers();
        answers.iter().filter(|(_, a)| *a != Some(false)).count()
    }
}

/// The app id to use under the profile's. Only a wildcard: one exact id is another app's.
fn bundle_id(app_id: &str) -> Option<String> {
    let (_team, id) = app_id.split_once('.')?;
    match id.strip_suffix('*')? {
        "" => Some(APP_ID.into()),
        prefix if !prefix.ends_with('.') => None,
        prefix if APP_ID.starts_with(prefix) => Some(APP_ID.into()),
        prefix => Some(format!("{prefix}fastpilot.spike.uitests.xctrunner")),
    }
}

fn sha1(bytes: &[u8]) -> String {
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, bytes);
    hash.as_ref().iter().map(|b| format!("{b:02X}")).collect()
}

/// Looks for a certificate and a profile that fit. Reads only what macOS lists without the key.
/// `phone` is None when no phone was asked.
pub async fn find(ui: &mut Ui<'_>, ctx: &Ctx, phone: Option<&str>) -> Result<Identity, Stop> {
    let home = ctx.home.to_string_lossy().into_owned();
    ui.hide(&home);
    let listed = ui
        .step("list the signing certificates of this Mac", async {
            let find = ["find-identity", "-p", "codesigning"];
            tool(ctx, "/usr/bin/security", find.map(Into::into), &ctx.home).await
        })
        .await?;
    let mut certificates = Vec::new();
    let mut refused = 0;
    for line in listed.lines() {
        // `  1) <SHA-1> "Apple Development: Name (ID)" (CSSMERR_TP_CERT_EXPIRED)`
        let Some((start, rest)) = line.split_once('"') else {
            continue;
        };
        let (Some((name, state)), Some(hash)) =
            (rest.rsplit_once('"'), start.split(' ').nth_back(1))
        else {
            continue;
        };
        ui.hide(name);
        ui.hide(hash);
        if let Some((_, who)) = name.split_once(": ") {
            let (who, id) = who.rsplit_once(" (").unwrap_or((who, ""));
            ui.hide(who);
            ui.hide(id.trim_end_matches(')'));
        }
        if !["Apple Development: ", "iPhone Developer: "]
            .iter()
            .any(|p| name.starts_with(p))
            || certificates.iter().any(|c| c == hash)
        {
            continue;
        }
        let state = state.trim();
        if state.is_empty() || (ctx.self_made_certificate && state.contains("NOT_TRUSTED")) {
            certificates.push(hash.to_string());
        } else {
            refused += 1;
        }
    }
    if certificates.is_empty() {
        ui.fail(match refused {
            0 => {
                "no: an \"Apple Development\" certificate with its key is in the Keychain. Xcode \
                 makes one under Settings > Accounts > Manage Certificates"
            }
            _ => {
                "no: the \"Apple Development\" certificate in the Keychain is valid. macOS says it \
                 is expired, revoked or not trusted"
            }
        });
        return Err(Stop);
    }
    ui.pass("yes: a valid \"Apple Development\" certificate with its key is in the Keychain");

    let profiles = ui
        .step("read the profiles of this Mac", async { profiles(ctx) })
        .await?;
    for (_, profile) in &profiles {
        for key in ["Name", "UUID", "TeamName", "AppIDName"] {
            ui.hide(
                profile
                    .get(key)
                    .and_then(Value::as_string)
                    .unwrap_or_default(),
            );
        }
        let teams = profile.get("TeamIdentifier").and_then(Value::as_array);
        let teams = teams.into_iter().flatten().filter_map(Value::as_string);
        teams.for_each(|t| ui.hide(t));
    }
    // The one with the most yes answers, then the one that lasts longest.
    let matched = profiles.iter().map(|(raw, profile)| {
        let m = Match::new(profile, &certificates, phone);
        (m, raw, profile)
    });
    let matched: Vec<_> = matched.collect();
    let Some((best, raw, profile)) = matched.iter().max_by_key(|(m, ..)| (m.yes(), m.expires))
    else {
        ui.fail("no: a development profile is on this Mac. Xcode makes one when it runs an app on the iPhone");
        return Err(Stop);
    };
    for (what, answer) in best.answers() {
        match answer {
            Some(true) => ui.line(&format!("      yes: {what}")),
            Some(false) => ui.line(&format!("      no: {what}")),
            None => ui.line(&format!("      not checked: {what}")),
        }
    }
    let fits = |m: &Match| m.yes() == m.answers().len();
    let (Some(certificate), Some(bundle_id), true) =
        (&best.certificate, &best.bundle_id, fits(best))
    else {
        ui.fail(&format!(
            "none of the {} profiles on this Mac fits. The answers above are for the closest one",
            profiles.len()
        ));
        return Err(Stop);
    };
    let days = best.expires.duration_since(SystemTime::now());
    ui.pass(&format!(
        "{} of {} profiles fit. The one that lasts longest is used, {} more days",
        matched.iter().filter(|(m, ..)| fits(m)).count(),
        profiles.len(),
        days.unwrap_or_default().as_secs() / 86400
    ));
    let entitlements = ui
        .step("read what the profile allows", async {
            entitlements(profile, bundle_id)
        })
        .await?;
    // The id can start with the person's or the company's name.
    if bundle_id != APP_ID {
        ui.hide(bundle_id);
    }
    Ok(Identity {
        certificate: certificate.clone(),
        profile: raw.to_vec(),
        entitlements,
        bundle_id: bundle_id.clone(),
    })
}

/// Every readable profile. One that is not a profile is skipped, it cannot fit.
fn profiles(ctx: &Ctx) -> Res<Vec<(Vec<u8>, Dictionary)>> {
    let mut found = Vec::new();
    for dir in PROFILES {
        let files = match std::fs::read_dir(ctx.home.join(dir)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            files => files?,
        };
        for file in files {
            let path = file?.path();
            if path.extension().is_none_or(|e| e != "mobileprovision") {
                continue;
            }
            let raw = std::fs::read(path)?;
            if let Some(profile) = inside(&raw) {
                found.push((raw, profile));
            }
        }
    }
    Ok(found)
}

/// The plist inside the signed file. The phone checks Apple's signature on it, not this tool.
fn inside(raw: &[u8]) -> Option<Dictionary> {
    let find = |what: &[u8]| raw.windows(what.len()).position(|w| w == what);
    let (start, end) = (find(b"<?xml")?, find(b"</plist>")?);
    plist::from_bytes(raw.get(start..end + 8)?).ok()
}

/// Only what a test runner needs, with the wildcard filled in.
fn entitlements(profile: &Dictionary, bundle_id: &str) -> Res<Dictionary> {
    const TEAM: &str = "com.apple.developer.team-identifier";
    let own = profile.get("Entitlements").and_then(Value::as_dictionary);
    let own = own.ok_or("the profile has no entitlements")?;
    let app_id = own.get("application-identifier").and_then(Value::as_string);
    let prefix = app_id
        .and_then(|a| a.split_once('.'))
        .ok_or("the profile has no app id")?
        .0;
    let team = own.get(TEAM).ok_or("the profile has no team")?;
    let mut out = Dictionary::new();
    out.insert(
        "application-identifier".into(),
        format!("{prefix}.{bundle_id}").into(),
    );
    out.insert(TEAM.into(), team.clone());
    out.insert("get-task-allow".into(), true.into());
    Ok(out)
}

/// Makes a signed copy of the runner IPA and gives its bytes. `work` keeps nothing of it.
pub async fn sign(
    ui: &mut Ui<'_>,
    ctx: &Ctx,
    identity: &Identity,
    ipa: &Path,
    work: &Path,
) -> Result<Vec<u8>, Stop> {
    ui.line(
        "NOTE  macOS may now ask for your login password, so that codesign can use the key. \
         \"Always Allow\" asks once, \"Allow\" asks for each part, \"Deny\" stops here",
    );
    let dir = work.join("signing");
    let signed = ui
        .step("sign the runner", async {
            let _ = std::fs::remove_dir_all(&dir); // left by a run that was cut off
            std::fs::create_dir(&dir)?;
            sign_in(ctx, identity, ipa, &dir).await
        })
        .await;
    let _ = std::fs::remove_dir_all(&dir);
    let signed = signed?;
    ui.pass("the runner is signed with your certificate, and codesign checked the result");
    Ok(signed)
}

async fn sign_in(ctx: &Ctx, identity: &Identity, ipa: &Path, dir: &Path) -> Res<Vec<u8>> {
    let bytes = std::fs::read(ipa).map_err(|e| format!("the runner IPA: {e}"))?;
    if sha256(&bytes) != ctx.runner_sha256 {
        return Err("this is not the runner IPA this tool was made for (other SHA-256)".into());
    }
    let own = dir.join("runner.ipa");
    std::fs::write(&own, bytes)?;
    let unzip = ["-q".into(), arg(&own), "-d".into(), arg(dir)];
    tool(ctx, "/usr/bin/unzip", unzip, dir).await?;
    std::fs::remove_file(&own)?;
    let apps = entries(&dir.join("Payload"))?;
    let [app] = &apps[..] else {
        return Err("the IPA does not hold exactly one app".into());
    };
    // Debug symbols are of no use on the phone.
    for symbols in entries(&app.join("PlugIns"))? {
        if symbols.extension().is_some_and(|e| e == "dSYM") {
            std::fs::remove_dir_all(symbols)?;
        }
    }
    rename(app, &identity.bundle_id)?;
    let tests = identity.bundle_id.trim_end_matches(".xctrunner");
    let nested = nested(app)?;
    for part in nested
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "xctest"))
    {
        rename(part, tests)?;
    }
    std::fs::write(app.join("embedded.mobileprovision"), &identity.profile)?;
    let rights = dir.join("entitlements.plist");
    plist::to_file_xml(&rights, &identity.entitlements)?;

    let common = [
        "--force",
        "--timestamp=none",
        "--sign",
        &identity.certificate,
    ];
    let common = common.map(OsString::from);
    for part in &nested {
        let args = common.iter().cloned().chain([arg(part)]);
        tool(ctx, "/usr/bin/codesign", args, dir).await?;
    }
    let args = common
        .into_iter()
        .chain(["--entitlements".into(), arg(&rights), arg(app)]);
    tool(ctx, "/usr/bin/codesign", args, dir).await?;
    let check = ["--verify", "--strict", "--deep"].map(OsString::from);
    tool(
        ctx,
        "/usr/bin/codesign",
        check.into_iter().chain([arg(app)]),
        dir,
    )
    .await?;

    let zip = ["-qry", "signed.ipa", "Payload"].map(OsString::from);
    tool(ctx, "/usr/bin/zip", zip, dir).await?;
    Ok(std::fs::read(dir.join("signed.ipa"))?)
}

/// Code inside the app, inner parts first: each signature covers the parts below it.
fn nested(bundle: &Path) -> Res<Vec<PathBuf>> {
    let mut out = Vec::new();
    for dir in ["Frameworks", "PlugIns"] {
        for part in entries(&bundle.join(dir))? {
            if part.is_dir() {
                out.extend(nested(&part)?);
            }
            out.push(part);
        }
    }
    Ok(out)
}

/// The visible files of a folder, sorted. A missing folder is an empty one.
fn entries(dir: &Path) -> Res<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with('.') {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(out)
}

fn rename(bundle: &Path, id: &str) -> Res<()> {
    let path = bundle.join("Info.plist");
    let mut info: Dictionary = plist::from_file(&path)?;
    info.insert("CFBundleIdentifier".into(), id.into());
    Ok(plist::to_file_binary(&path, &info)?)
}

fn arg(path: &Path) -> OsString {
    path.into()
}

/// The folder for one run: only this user can look inside.
pub fn work_folder(dir: &Path) -> Res<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Runs one of macOS's own programs, with nothing but HOME in its environment.
pub async fn tool(
    ctx: &Ctx,
    program: &str,
    args: impl IntoIterator<Item = OsString>,
    dir: &Path,
) -> Res<String> {
    let done = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("HOME", &ctx.home)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !done.status.success() {
        let error = String::from_utf8_lossy(&done.stderr);
        let mut error = format!("{program}: {}", error.trim());
        if error.contains("errSecInternalComponent") || error.contains("User canceled") {
            error += ". macOS did not let codesign use the key: the question was denied or the \
                      Keychain is locked";
        }
        return Err(error.into());
    }
    Ok(String::from_utf8(done.stdout)?)
}
