//! B1 against a fake phone and a fake of Apple's signing server. Nothing here touches a real
//! device or the internet: the fake usbmuxd is a socket in a temp folder, and curl is told to send
//! every host to the fake server.
//!
//! It proves what this Mac sends and when it stops. It cannot prove that a real phone or Apple
//! accepts it.

mod fake;

use e18_b1::{Ctx, run};
use fake::{Apple, Dir, ECID, NAME, Phone, SERIAL, UDID, image_folder};
use std::sync::Arc;

struct World {
    dir: Dir,
    phone: Arc<Phone>,
    apple: Arc<Apple>,
}

impl World {
    async fn new(name: &str, change: impl FnOnce(&mut Phone)) -> Self {
        let (dir, mut phone) = (Dir::new(name), Phone::new());
        change(&mut phone);
        let phone = Arc::new(phone);
        phone.clone().listen(&dir.0.join("mux"));
        image_folder(&dir.0.join("image"), phone.cryptex);
        World {
            dir,
            phone,
            apple: Apple::start().await,
        }
    }

    /// Runs the tool and checks for every run that no id of the phone is in the output.
    async fn go(&self, args: &[&str]) -> (bool, String) {
        let port = self.apple.port;
        let ca = self.dir.0.join("ca.pem");
        std::fs::write(&ca, &self.apple.pem).unwrap();
        let test_args = ["--cacert", ca.to_str().unwrap(), "--connect-to"];
        let mut curl_test_args: Vec<String> = test_args.map(Into::into).into();
        curl_test_args.push(format!("::127.0.0.1:{port}")); // every host and port
        self.go_with(args, curl_test_args).await
    }

    async fn go_with(&self, args: &[&str], curl_test_args: Vec<String>) -> (bool, String) {
        let ctx = Ctx {
            socket: self.dir.0.join("mux"),
            curl_test_args,
        };
        let image = self.dir.0.join("image");
        let args = args
            .iter()
            .map(|a| a.replace("IMAGE", image.to_str().unwrap()));
        let args: Vec<String> = args.collect();
        let mut out = Vec::new();
        let ok = run(&args, &ctx, &mut out).await;
        let out = String::from_utf8(out).unwrap();
        let low = out.to_lowercase();
        let ids = [
            UDID,
            &UDID.replace('-', ""),
            SERIAL,
            NAME,
            &ECID.to_string(),
        ];
        for id in ids.into_iter().chain([&*format!("{ECID:x}")]) {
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
        (ok, out)
    }

    fn did(&self) -> Vec<String> {
        self.phone.seen.lock().unwrap().changes.clone()
    }

    fn asked_apple(&self) -> Vec<(String, String)> {
        self.apple.seen.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn info_and_image_change_nothing() {
    let w = World::new("read", |_| {}).await;
    let (ok, out) = w.go(&["info"]).await;
    assert!(ok && out.contains("iPhone18,1, iOS 27.2.1") && out.contains("Developer Mode is on"));
    let (ok, out) = w.go(&["image"]).await;
    assert!(ok && out.contains("no developer image is mounted"), "{out}");
    assert!(out.contains("wants a Personalized image"), "{out}");
    let (ok, out) = w.go(&["services"]).await;
    assert!(
        !ok && out.contains("testmanagerd.remote is not there"),
        "{out}"
    );
    let (ok, out) = w.go(&["unmount"]).await;
    assert!(ok && out.contains("nothing to undo"), "{out}");
    assert!(w.did().is_empty() && w.asked_apple().is_empty());
}

/// The whole of B1 for one image kind, twice: the second mount must do nothing.
async fn whole_way(w: World, kind: &str, upload: &[&str], undo: &str) {
    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(ok, "{out}");
    assert_eq!(out.matches("SHA-256 ").count(), upload.len() + 1, "{out}");
    let hash = out.find("SHA-256").unwrap();
    assert!(
        hash < out.find("Apple gets").unwrap(),
        "hashes come first:\n{out}"
    );
    assert!(out.contains(&format!(
        "asked the phone again: a developer image is mounted, kind {kind}"
    )));
    assert_eq!(w.did(), upload);

    // One request, https (the fake speaks only TLS), to the one allowed host.
    let asked = w.asked_apple();
    let [(sni, request)] = &asked[..] else {
        panic!("{} requests", asked.len())
    };
    assert_eq!(sni, "gs.apple.com");
    assert!(
        request.starts_with("POST /TSS/controller?action=2 HTTP/1.1\r\n"),
        "{request}"
    );
    assert!(request.contains("\r\nHost: gs.apple.com\r\n"), "{request}");
    let ticket = match kind {
        "Personalized" => ["<key>@ApImg4Ticket</key>", "<key>ApECID</key>"],
        _ => ["<key>@Cryptex1,Ticket</key>", "<key>Cryptex1,UDID</key>"],
    };
    ticket
        .iter()
        .for_each(|k| assert!(request.contains(k), "{k} not in {request}"));

    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(ok && out.contains("Nothing sent, nothing changed"), "{out}");
    assert_eq!(w.did(), upload, "a second mount");
    assert_eq!(w.asked_apple().len(), 1, "a second signing request");

    let (ok, out) = w.go(&["services"]).await;
    assert!(
        ok && out.contains("PASS  com.apple.dt.testmanagerd.remote is there"),
        "{out}"
    );

    let (ok, out) = w.go(&["unmount"]).await;
    assert!(ok && out.contains("no developer image is mounted"), "{out}");
    assert_eq!(w.did().last().unwrap(), undo);
}

#[tokio::test]
async fn personalized_image_whole_way() {
    let w = World::new("pers", |_| {}).await;
    let sent = ["upload dmg", "mount ticket trustcache"];
    // Two files, two steps on the phone.
    whole_way(w, "Personalized", &sent, "unmount /System/Developer").await;
}

#[tokio::test]
async fn cryptex_image_whole_way() {
    let w = World::new("cryptex", |p| p.cryptex = true).await;
    // The ticket is not a file of the folder, so it is not in this list.
    let sent = [
        "install dmg",
        "install trustcache",
        "install info",
        "install volume",
    ];
    whole_way(w, "Cryptex", &sent, "uninstall com.apple.MobileAsset.DDI").await;
}

#[tokio::test]
async fn signing_request_goes_nowhere_else() {
    for to in ["https://example.com/x", "http://gs.apple.com/x"] {
        let w = World::new("redirect", |_| {}).await;
        *w.apple.redirect.lock().unwrap() = Some(to.into());
        let (ok, out) = w.go(&["mount", "IMAGE"]).await;
        assert!(!ok && out.contains("HTTP 307"), "{out}");
        assert_eq!(w.asked_apple().len(), 1, "followed the redirect");
        assert!(w.did().is_empty());
    }
    // A server without a trusted certificate for gs.apple.com gets nothing.
    let w = World::new("cert", |_| {}).await;
    let port = w.apple.port;
    let to = ["--connect-to".into(), format!("::127.0.0.1:{port}")];
    let (ok, out) = w.go_with(&["mount", "IMAGE"], to.into()).await;
    assert!(!ok && out.to_lowercase().contains("certificate"), "{out}");
    assert!(w.asked_apple().is_empty() && w.did().is_empty());
}

#[tokio::test]
async fn a_failed_step_stops_the_run() {
    let w = World::new("devmode", |p| p.developer_mode = false).await;
    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(!ok && out.ends_with("makes it appear.\n"), "{out}");
    assert!(w.did().is_empty() && w.asked_apple().is_empty());
    let services = w.phone.seen.lock().unwrap().services.clone();
    assert_eq!(
        services,
        ["com.apple.mobile.mobile_image_mounter"],
        "went on to the tunnel"
    );
    // The switch is its own command, and the only one that asks for it.
    assert!(w.go(&["show-developer-mode"]).await.0);
    assert_eq!(w.did(), ["show developer mode"]);

    // The phone's own error text is printed, but the ids in it are not.
    let w = World::new("refuse", |p| p.refuse_upload = true).await;
    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(
        !ok && out.contains("FAIL  send the image and mount it: "),
        "{out}"
    );
    assert!(
        out.contains("NoSpace for [hidden] [hidden] [hidden] 0x[hidden]"),
        "{out}"
    );
    assert!(w.did().is_empty());
}

#[tokio::test]
async fn two_phones_need_a_choice() {
    let w = World::new("two", |p| p.count = 2).await;
    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(!ok && out.contains("more than one iPhone"), "{out}");
    assert!(
        out.contains("--phone 7  iPhone18,1") && out.contains("--phone 8"),
        "{out}"
    );
    assert!(w.phone.seen.lock().unwrap().services.is_empty());
    assert!(w.go(&["--phone", "8", "info"]).await.0);
    assert!(!w.go(&["--phone", "9", "info"]).await.0);
}

#[tokio::test]
async fn image_folder_cannot_point_outside() {
    let w = World::new("escape", |_| {}).await;
    let image = w.dir.0.join("image");
    std::fs::write(w.dir.0.join("secret"), "x").unwrap();
    std::fs::remove_file(image.join("dmg")).unwrap();
    std::os::unix::fs::symlink("../secret", image.join("dmg")).unwrap();
    let (ok, out) = w.go(&["mount", "IMAGE"]).await;
    assert!(
        !ok && out.contains("dmg is not a file inside the image folder"),
        "{out}"
    );
    assert!(w.did().is_empty() && w.asked_apple().is_empty());
}
