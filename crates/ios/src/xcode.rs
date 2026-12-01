//! E17 (F3): which Xcode fastpilot's own commands use. With several Xcodes on the Mac and the one
//! in use too old for the phone, the person picks a newer one with one click; fastpilot then runs
//! its own `xcodebuild`, `xcrun`, `devicectl` and `simctl` with `DEVELOPER_DIR` set to it. Nothing
//! outside fastpilot changes: no `sudo xcode-select`, no admin password, other tools keep theirs.
//! A `DEVELOPER_DIR` the person set themselves always wins.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// An Xcode on this Mac (`/Applications` or `~/Applications`, named `Xcode*.app`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Installed {
    pub path: PathBuf,
    /// `Contents/version.plist` `CFBundleShortVersionString`: "27.1".
    pub version: String,
    /// The iPhone SDK it has: "27.1".
    pub sdk: Option<String>,
}

fn plist_string(path: &Path, key: &str) -> Option<String> {
    let v: plist::Value = plist::from_file(path).ok()?;
    v.as_dictionary()?.get(key)?.as_string().map(str::trim).filter(|s| !s.is_empty() && s.len() < 20 && s.chars().all(|c| c.is_ascii_digit() || c == '.')).map(str::to_owned)
}

/// One Xcode bundle: its version and iPhone SDK, read from its own files (nothing is run).
pub fn read(app: &Path) -> Option<Installed> {
    let version = plist_string(&app.join("Contents/version.plist"), "CFBundleShortVersionString")?;
    let sdk = plist_string(&app.join("Contents/Developer/Platforms/iPhoneOS.platform/Developer/SDKs/iPhoneOS.sdk/SDKSettings.plist"), "Version");
    Some(Installed { path: app.to_path_buf(), version, sdk })
}

/// The Xcodes in these folders, newest first.
pub fn installed_in(dirs: &[PathBuf]) -> Vec<Installed> {
    let mut out: Vec<Installed> = dirs
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().filter_map(|e| e.ok().map(|e| e.path())))
        .filter(|p| p.extension().is_some_and(|x| x == "app") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Xcode")))
        .filter_map(|p| read(&p))
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(key(&x.version)));
    out
}

fn key(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The Xcodes on this Mac.
pub fn installed() -> Vec<Installed> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    installed_in(&dirs)
}

/// The newest Xcode here whose iPhone SDK can test `os` ("27.2.1"), other than the one in use.
pub fn newer_for<'a>(all: &'a [Installed], os: &str, in_use: Option<&str>) -> Option<&'a Installed> {
    let major = |v: &str| v.split('.').next().and_then(|m| m.trim().parse::<u32>().ok());
    let want = major(os)?;
    all.iter().find(|x| x.sdk.as_deref().and_then(major).is_some_and(|s| s >= want) && Some(x.version.as_str()) != in_use)
}

/// The Xcode the person picked for fastpilot (`ios/setup.json` `xcode`), while it is still there.
pub fn chosen() -> Option<Installed> {
    let path = crate::setup::saved()["xcode"].as_str().map(PathBuf::from)?;
    installed().into_iter().find(|x| x.path == path)
}

/// Use `x` for fastpilot's own commands from now on (remembered).
pub fn choose(x: &Installed) -> Result<String, String> {
    crate::setup::save("xcode", serde_json::Value::String(x.path.to_string_lossy().into_owned()))?;
    Ok(format!("fastpilot uses Xcode {} now. Nothing else on this Mac changed.", x.version))
}

/// `DEVELOPER_DIR` for fastpilot's commands: the picked Xcode, unless the person set their own.
pub fn developer_dir() -> Option<PathBuf> {
    if std::env::var_os("DEVELOPER_DIR").is_some() {
        return None;
    }
    chosen().map(|x| x.path.join("Contents/Developer"))
}

/// A command of fastpilot's own (xcodebuild, xcrun) with the picked Xcode.
pub fn command(program: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(program);
    if let Some(d) = developer_dir() {
        c.env("DEVELOPER_DIR", d);
    }
    c
}

/// `command`, blocking.
pub fn std_command(program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    if let Some(d) = developer_dir() {
        c.env("DEVELOPER_DIR", d);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_xcode(dir: &Path, name: &str, version: &str, sdk: Option<&str>) -> PathBuf {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents")).expect("dir");
        std::fs::write(app.join("Contents/version.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#)).expect("plist");
        if let Some(sdk) = sdk {
            let p = app.join("Contents/Developer/Platforms/iPhoneOS.platform/Developer/SDKs/iPhoneOS.sdk");
            std::fs::create_dir_all(&p).expect("sdk");
            std::fs::write(p.join("SDKSettings.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Version</key><string>{sdk}</string></dict></plist>"#)).expect("plist");
        }
        app
    }

    #[test]
    fn finds_the_newer_xcode_for_the_phone() {
        let dir = std::env::temp_dir().join(format!("fdd-device-e17-xcodes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        fake_xcode(&dir, "Xcode.app", "16.1", Some("18.1"));
        fake_xcode(&dir, "Xcode-27.1.app", "27.1", Some("27.1"));
        fake_xcode(&dir, "Xcode-beta.app", "28.0", None);
        fake_xcode(&dir, "NotXcode.app", "99.0", Some("99.0"));
        std::fs::create_dir_all(dir.join("Xcode-broken.app")).expect("dir");
        let all = installed_in(std::slice::from_ref(&dir));
        assert_eq!(all.iter().map(|x| x.version.as_str()).collect::<Vec<_>>(), ["28.0", "27.1", "16.1"]);
        assert_eq!(newer_for(&all, "27.2.1", Some("16.1")).map(|x| x.version.as_str()), Some("27.1"), "the one with an iPhone SDK for iOS 27");
        assert_eq!(newer_for(&all, "27.2.1", Some("27.1")), None, "already in use");
        assert_eq!(newer_for(&all, "29.0", Some("16.1")), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
