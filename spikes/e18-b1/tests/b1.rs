//! The whole tool against a fake phone and a fake of Apple's signing server. Nothing here touches
//! a real device, a real certificate or the internet: the fake usbmuxd is a socket in a temp
//! folder, curl is told to send every host to the fake server, and the certificate is made here, in
//! a keychain that only the temp HOME knows.
//!
//! It proves what this Mac signs and sends and when it stops. It cannot prove that a real phone or
//! Apple accepts it.

mod fake;

use e18_b1::{Ctx, run};
use fake::{Apple, Dir, ECID, NAME, Phone, SERIAL, Trouble, UDID, in_days, profile, tool};
use plist::{Dictionary, Value};
use std::{path::PathBuf, sync::Arc, time::Duration};

const RUNNER_ID: &str = "com.fastpilot.spike.uitests.xctrunner";

struct World {
    dir: Dir,
    phone: Arc<Phone>,
    apple: Arc<Apple>,
    ctx: Ctx,
}

impl World {
    /// A Mac with a certificate, a profile that fits and a developer image, and one phone.
    async fn new(name: &str, change: impl FnOnce(&mut Phone)) -> Self {
        let (dir, mut phone) = (Dir::new(name), Phone::new());
        change(&mut phone);
        let phone = Arc::new(phone);
        let home = dir.0.clone();
        phone.clone().listen(&home.join("mux"));
        tool(&home, "/bin/sh", &["-c", include_str!("fake/signer.sh")]);
        profile(&home, "fits", |_| {});
        fake::mac_image(&home);
        let apple = Apple::start().await;
        std::fs::write(home.join("ca.pem"), &apple.pem).unwrap();
        let ctx = Ctx {
            socket: home.join("mux"),
            mac_image: home.join("ddi.dmg"),
            runner_sha256: fake::ipa(&home),
            start_limit: Duration::from_secs(3),
            curl_test_args: vec![
                "--cacert".into(),
                home.join("ca.pem").to_str().unwrap().into(),
                "--connect-to".into(),
                format!("::127.0.0.1:{}", apple.port), // every host and port
            ],
            self_made_certificate: true,
            home,
        };
        World {
            dir,
            phone,
            apple,
            ctx,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.0.join(name)
    }

    async fn go_run(&self) -> (bool, String) {
        self.go(&["run", "HOME/runner.ipa", "HOME/work"]).await
    }

    async fn undo(&self) -> (bool, String) {
        self.go(&["undo", "HOME/work"]).await
    }

    /// Runs the tool and checks for every run that no id or name is in the output.
    async fn go(&self, args: &[&str]) -> (bool, String) {
        let home = self.dir.0.to_str().unwrap();
        let args: Vec<String> = args.iter().map(|a| a.replace("HOME", home)).collect();
        let mut out = Vec::new();
        let ok = run(&args, &self.ctx, &mut out).await;
        let out = String::from_utf8(out).unwrap();
        let low = out.to_lowercase();
        let token = fake::text(&self.phone.seen.lock().unwrap().env, "FASTPILOT_TOKEN");
        let ids = [
            UDID,
            &UDID.replace('-', ""),
            SERIAL,
            NAME,
            &ECID.to_string(),
            &format!("{ECID:x}"),
            "Test Person",
            "Test Company",
            "Test Profile",
            "TESTTEAM",
            home,
            if token.is_empty() {
                "no token yet"
            } else {
                &token
            },
        ];
        for id in ids {
            assert!(
                !low.contains(&id.to_lowercase()),
                "{id} is in the output:\n{out}"
            );
        }
        // The last PASS or FAIL agrees with the exit code, and nothing runs after a FAIL.
        let fails = out.lines().filter(|l| l.starts_with("FAIL")).count();
        assert_eq!(fails, usize::from(!ok), "{out}");
        let last = out.lines().rfind(|l| !l.starts_with("NOTE")).unwrap();
        assert_eq!(last.starts_with("PASS"), ok, "{out}");
        // Nothing of the signing or the image is left on the Mac.
        let left = ["work/signing", "work/image"].map(|p| self.path(p).exists());
        assert_eq!(left, [false; 2], "{out}");
        (ok, out)
    }

    fn did(&self) -> Vec<String> {
        self.phone.seen.lock().unwrap().changes.clone()
    }

    fn asked_apple(&self) -> Vec<(String, String)> {
        self.apple.seen.lock().unwrap().clone()
    }

    /// The tool stopped before it changed anything on the phone or asked Apple.
    fn untouched(&self) -> bool {
        self.did().is_empty() && self.asked_apple().is_empty()
    }
}

fn install() -> String {
    format!("install {RUNNER_ID}")
}

fn remove() -> String {
    format!("remove {RUNNER_ID}")
}

const MOUNT: [&str; 2] = ["upload dmg", "mount ticket trustcache"];
const USE: [&str; 3] = ["screenshot", "tap 201.0 437.0", "quit"];

#[tokio::test]
async fn read_only_commands_change_nothing() {
    let w = World::new("read", |_| {}).await;
    let (ok, out) = w.go(&["check"]).await;
    assert!(ok && out.contains("iPhone18,1, iOS 27.2.1"), "{out}");
    assert!(
        out.contains("yes: the profile contains this phone"),
        "{out}"
    );
    let (ok, out) = w.go(&["check-mac"]).await;
    assert!(
        ok && out.contains("not checked: the profile contains this phone"),
        "{out}"
    );
    let (ok, out) = w.go(&["image"]).await;
    assert!(ok && out.contains("no developer image is mounted"), "{out}");
    assert!(out.contains("wants a Personalized image"), "{out}");
    let (ok, out) = w.go(&["services"]).await;
    assert!(!ok && out.contains("does not offer testmanagerd"), "{out}");
    let (ok, out) = w.undo().await;
    assert!(ok && out.contains("nothing to undo"), "{out}");
    assert!(w.untouched());
}

#[tokio::test]
async fn whole_way_and_undo() {
    // Only this folder's own settings know the throwaway keychain.
    let list = || {
        tool(
            &PathBuf::from(std::env::var("HOME").unwrap()),
            "/usr/bin/security",
            &["list-keychains"],
        )
    };
    let before = list();
    let w = World::new("whole", |_| {}).await;
    let (ok, out) = w.go_run().await;
    assert!(ok, "{out}");
    assert_eq!(list(), before, "the user's keychain list changed");

    let install = install();
    let mut all = MOUNT.to_vec();
    all.extend(["send one file", &install]);
    all.extend(USE);
    assert_eq!(w.did(), all);
    assert!(
        std::fs::read(w.path("work/screen.jpg"))
            .unwrap()
            .starts_with(&[0xFF, 0xD8])
    );

    // One signing request, https (the fake speaks only TLS), to the one allowed host.
    let asked = w.asked_apple();
    let [(sni, request)] = &asked[..] else {
        panic!("{} requests", asked.len())
    };
    assert_eq!(sni, "gs.apple.com");
    assert!(
        request.starts_with("POST /TSS/controller?action=2 HTTP/1.1\r\n"),
        "{request}"
    );
    for key in [
        "\r\nHost: gs.apple.com\r\n",
        "<key>@ApImg4Ticket</key>",
        "<key>ApECID</key>",
    ] {
        assert!(request.contains(key), "{key} not in {request}");
    }

    // The runner listens on USB only, with a token of this run.
    let (upload, env) = {
        let seen = w.phone.seen.lock().unwrap();
        assert!(!seen.running && seen.starts == 1);
        (seen.upload.clone(), seen.env.clone())
    };
    assert_eq!(fake::text(&env, "FASTPILOT_BIND"), "loopback");
    assert_eq!(fake::text(&env, "FASTPILOT_TOKEN").len(), 64);

    signed_right(&w, &upload);

    // A second run mounts nothing, and undo still knows that the first one did.
    let (ok, out) = w.go_run().await;
    assert!(ok, "{out}");
    assert_eq!(w.asked_apple().len(), 1, "a second signing request");
    let (ok, out) = w.undo().await;
    assert!(ok, "{out}");
    let did = w.did();
    assert_eq!(
        did[did.len() - 2..],
        [remove(), "unmount /System/Developer".into()]
    );
    let (ok, out) = w.undo().await;
    assert!(ok && out.contains("nothing to undo"), "{out}");
    assert_eq!(w.did(), did);
}

/// What was installed is our runner under our id, with the profile, signed and nothing extra.
fn signed_right(w: &World, ipa: &[u8]) {
    std::fs::write(w.path("got.ipa"), ipa).unwrap();
    tool(&w.dir.0, "/usr/bin/unzip", &["-q", "got.ipa", "-d", "got"]);
    let app = w.path("got/Payload/FastpilotRunner-Runner.app");
    let path = app.to_str().unwrap();
    tool(
        &w.dir.0,
        "/usr/bin/codesign",
        &["--verify", "--strict", "--deep", path],
    );
    // The parts inside too: they may carry another signature, and `--verify` takes that.
    for part in [path, &format!("{path}/PlugIns/FastpilotRunner.xctest")] {
        let signer = tool(&w.dir.0, "/usr/bin/codesign", &["-dvv", part]);
        assert!(
            signer.contains("Authority=Apple Development: Test Person"),
            "{signer}"
        );
    }
    let id = |bundle: PathBuf| {
        let info: Dictionary = plist::from_file(bundle.join("Info.plist")).unwrap();
        fake::text(&info, "CFBundleIdentifier")
    };
    assert_eq!(id(app.clone()), RUNNER_ID);
    assert_eq!(
        id(app.join("PlugIns/FastpilotRunner.xctest")),
        "com.fastpilot.spike.uitests"
    );
    assert!(!app.join("PlugIns/FastpilotRunner.xctest.dSYM").exists());
    let profiles = w.path("Library/Developer/Xcode/UserData/Provisioning Profiles");
    let same = std::fs::read(profiles.join("fits.mobileprovision")).unwrap();
    assert_eq!(
        std::fs::read(app.join("embedded.mobileprovision")).unwrap(),
        same
    );

    let rights = |path: &str| {
        let args = ["-d", "--entitlements", "-", "--xml", path];
        let out = std::process::Command::new("/usr/bin/codesign")
            .args(args)
            .output()
            .unwrap();
        out.stdout
    };
    let own: Dictionary = plist::from_bytes(&rights(path)).unwrap();
    let mut keys: Vec<(&str, &Value)> = own.iter().map(|(k, v)| (k.as_str(), v)).collect();
    keys.sort_by_key(|(k, _)| *k);
    let app_id = Value::from(format!("TESTTEAM02.{RUNNER_ID}"));
    let wanted = [
        ("application-identifier", &app_id),
        ("com.apple.developer.team-identifier", &"TESTTEAM02".into()),
        ("get-task-allow", &true.into()),
    ];
    assert_eq!(keys, wanted);
    assert!(rights(&format!("{path}/PlugIns/FastpilotRunner.xctest")).is_empty());
}

#[tokio::test]
async fn an_image_from_someone_else_stays() {
    let w = World::new("theirs", |p| p.seen.get_mut().unwrap().mounted = true).await;
    let (ok, out) = w.go_run().await;
    assert!(ok, "{out}");
    let (ok, out) = w.undo().await;
    assert!(ok, "{out}");
    assert_eq!(w.did().last(), Some(&remove()));
    assert!(w.phone.seen.lock().unwrap().mounted && w.asked_apple().is_empty());
}

const TIMED_OUT: Trouble = Trouble::Says("Timed out while enabling automation mode.");

#[tokio::test]
async fn a_failed_start_gets_one_more_try() {
    for first in [TIMED_OUT, Trouble::Object, Trouble::Lost, Trouble::Silent] {
        let w = World::new("retry", |p| p.trouble = vec![first]).await;
        let (ok, out) = w.go_run().await;
        assert!(ok && out.contains("One more try"), "{first:?}: {out}");
        assert_eq!(w.phone.seen.lock().unwrap().starts, 2);
        assert_eq!(w.did()[4..], USE);
    }
}

#[tokio::test]
async fn a_start_that_keeps_failing_says_what_to_do() {
    let trust = "The profile has not been explicitly trusted by the user";
    for (trouble, starts, what) in [
        (TIMED_OUT, 2, "Enable UI Automation"),
        (Trouble::Object, 2, "an error this tool cannot read"),
        (Trouble::Silent, 2, "no answer after 3 seconds"),
        (Trouble::Says(trust), 1, "VPN & Device Management"),
    ] {
        let w = World::new("never", |p| p.trouble = vec![trouble; 2]).await;
        let (ok, out) = w.go_run().await;
        assert!(!ok && out.contains(what), "{trouble:?}: {out}");
        assert_eq!(w.phone.seen.lock().unwrap().starts, starts, "{trouble:?}");
        assert!(w.undo().await.0);
        let did = w.did();
        assert_eq!(
            did[did.len() - 2..],
            [remove(), "unmount /System/Developer".into()]
        );
    }
}

#[tokio::test]
async fn a_pulled_cable_stops_the_run() {
    for at in ["screenshot", "tap"] {
        let w = World::new("cable", |p| p.cable = at).await;
        let (ok, out) = w.go_run().await;
        assert!(
            !ok && out.contains("cable") | out.contains("connection"),
            "{out}"
        );
        assert_eq!(w.phone.seen.lock().unwrap().starts, 1);
        assert!(w.undo().await.0);
    }
}

#[tokio::test]
async fn a_run_stops_before_it_changes_anything() {
    // A runner of another tool is still there.
    let w = World::new("busy", |p| p.seen.get_mut().unwrap().running = true).await;
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("another runner is still running"),
        "{out}"
    );
    assert!(w.untouched());

    let w = World::new("devmode", |p| p.developer_mode = false).await;
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("Developer Mode") && w.untouched(),
        "{out}"
    );
    // The switch is its own command, and the only one that asks for it.
    assert!(w.go(&["show-developer-mode"]).await.0);
    assert_eq!(w.did(), ["show developer mode"]);

    // Taking a Cryptex image off again is not proven, so it is never put on.
    let w = World::new("cryptex", |p| p.cryptex = true).await;
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("wants a Cryptex image") && w.untouched(),
        "{out}"
    );

    let mut w = World::new("inputs", |_| {}).await;
    std::fs::rename(w.path("ddi.dmg"), w.path("away.dmg")).unwrap();
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("this Mac has none") && w.untouched(),
        "{out}"
    );
    w.ctx.runner_sha256 = "0".repeat(64);
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("other SHA-256") && w.untouched(),
        "{out}"
    );
    w.ctx.self_made_certificate = false;
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("no: the \"Apple Development\" certificate"),
        "{out}"
    );
    assert!(w.untouched());
}

#[tokio::test]
async fn the_profile_must_fit() {
    fn right(p: &mut Dictionary, key: &str, value: Value) {
        let rights = p
            .get_mut("Entitlements")
            .unwrap()
            .as_dictionary_mut()
            .unwrap();
        rights.insert(key.into(), value);
    }
    let w = World::new("profile", |_| {}).await;
    let file = |name: &str| {
        let dir = "Library/Developer/Xcode/UserData/Provisioning Profiles";
        w.path(dir).join(format!("{name}.mobileprovision"))
    };
    std::fs::remove_file(file("fits")).unwrap();
    let (ok, out) = w.go(&["check"]).await;
    assert!(
        !ok && out.contains("no: a development profile is on this Mac"),
        "{out}"
    );

    type Change = fn(&mut Dictionary);
    let wrong: [(&str, Change); 6] = [
        ("is not expired", |p| {
            drop(p.insert("ExpirationDate".into(), in_days(-1)))
        }),
        ("contains this phone", |p| {
            let other = Value::Array(vec!["00008150-000000000000AAAA".into()]);
            p.insert("ProvisionedDevices".into(), other);
        }),
        ("contains the certificate", |p| {
            let other = Value::Array(vec![Value::Data(b"other".to_vec())]);
            p.insert("DeveloperCertificates".into(), other);
        }),
        ("app id fits", |p| {
            right(
                p,
                "application-identifier",
                "TESTTEAM02.com.acme.shop".into(),
            )
        }),
        ("app id fits", |p| {
            right(p, "application-identifier", "TESTTEAM02.com.acme*".into())
        }),
        ("allows testing", |p| {
            right(p, "get-task-allow", false.into())
        }),
    ];
    for (what, change) in wrong {
        profile(&w.dir.0, "wrong", change);
        let (ok, out) = w.go(&["check"]).await;
        assert!(
            !ok && out.contains("none of the 1 profiles"),
            "{what}: {out}"
        );
        let no: Vec<&str> = out
            .lines()
            .filter(|l| l.trim().starts_with("no: "))
            .collect();
        assert!(no.len() == 1 && no[0].contains(what), "{what}: {out}");
        // The same profiles stop a run, before anything is signed.
        let (ok, out) = w.go_run().await;
        assert!(!ok && !out.contains("password"), "{what}: {out}");
    }

    // One that fits wins over one that does not, and the longest one wins over the others.
    for n in 1..6 {
        profile(&w.dir.0, &format!("short{n}"), |p| {
            p.insert("ExpirationDate".into(), in_days(3));
        });
    }
    profile(&w.dir.0, "long", |p| {
        p.insert("ExpirationDate".into(), in_days(90));
        right(p, "application-identifier", "TESTTEAM02.com.acme.*".into());
    });
    std::fs::write(file("damaged"), "not a profile").unwrap();
    let (ok, out) = w.go(&["check"]).await;
    assert!(ok && out.contains("6 of 7 profiles fit"), "{out}");
    assert!(out.contains("89 more days") && w.untouched(), "{out}");
    // The app id follows the profile, so a run in a folder with another id must be undone first.
    let (ok, out) = w.go_run().await;
    assert!(ok, "{out}");
    let id = w.phone.seen.lock().unwrap().installed.clone();
    assert_eq!(id.unwrap(), "com.acme.fastpilot.spike.uitests.xctrunner");
    std::fs::remove_file(file("long")).unwrap();
    let (ok, out) = w.go_run().await;
    assert!(!ok && out.contains("Undo it first"), "{out}");
}

#[tokio::test]
async fn signing_request_goes_nowhere_else() {
    let mut w = World::new("redirect", |_| {}).await;
    for (n, to) in ["https://example.com/x", "http://gs.apple.com/x"]
        .iter()
        .enumerate()
    {
        *w.apple.redirect.lock().unwrap() = Some(to.to_string());
        let (ok, out) = w.go_run().await;
        assert!(!ok && out.contains("HTTP 307"), "{out}");
        assert_eq!(w.asked_apple().len(), n + 1, "followed the redirect");
        assert!(w.did().is_empty());
    }
    // A server without a trusted certificate for gs.apple.com gets nothing.
    w.apple.seen.lock().unwrap().clear();
    w.ctx.curl_test_args.drain(..2);
    let (ok, out) = w.go_run().await;
    assert!(!ok && out.to_lowercase().contains("certificate"), "{out}");
    assert!(w.untouched());
}

#[tokio::test]
async fn an_error_text_of_the_phone_hides_its_ids() {
    let w = World::new("refuse", |p| p.refuse_upload = true).await;
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("NoSpace for [hidden] [hidden] [hidden] 0x[hidden]"),
        "{out}"
    );
    assert!(w.did().is_empty());
}

#[tokio::test]
async fn two_phones_need_a_choice() {
    let w = World::new("two", |p| p.count = 2).await;
    let (ok, out) = w.go_run().await;
    assert!(!ok && out.contains("more than one iPhone"), "{out}");
    assert!(
        out.contains("--phone 7  iPhone18,1") && out.contains("--phone 8"),
        "{out}"
    );
    assert!(w.phone.seen.lock().unwrap().services.is_empty());
    assert!(w.go(&["--phone", "8", "image"]).await.0);
    assert!(!w.go(&["--phone", "9", "image"]).await.0);
}

#[tokio::test]
async fn an_image_cannot_point_outside() {
    let w = World::new("escape", |_| {}).await;
    let restore = w.path("image/Restore");
    std::fs::write(w.path("secret"), "x").unwrap();
    std::fs::remove_file(restore.join("dmg")).unwrap();
    std::os::unix::fs::symlink(w.path("secret"), restore.join("dmg")).unwrap();
    fake::mac_image(&w.dir.0);
    let (ok, out) = w.go_run().await;
    assert!(
        !ok && out.contains("dmg is not a file inside the image folder"),
        "{out}"
    );
    assert!(w.untouched());
}
