//! A fake phone behind a fake usbmuxd socket. It never touches a real device.
//!
//! It proves what this Mac sends. It cannot prove that iOS 27 accepts it: no
//! signature check, no developer disk image, no CoreDevice tunnel, no testmanagerd.

use e18_launch::{RunnerEnv, install, phone, run};
use idevice::dvt::message::{Aux, AuxValue, Message, MessageHeader, PayloadHeader};
use idevice::dvt::xctest::listener::XCUITestListener;
use plist::{Dictionary, Value};
use std::{
    io::Cursor,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};
use tokio_rustls::TlsAcceptor;

const UDID: &str = "00008150-FAKE00000000001E";
const BUNDLE: &str = "com.fastpilot.runner.uitests.xctrunner";
const PID: u64 = 4242;

const LOCKDOWN: u16 = 62078;
const SERVICES: [(&str, u16); 4] = [
    ("com.apple.afc", 1001),
    ("com.apple.mobile.installation_proxy", 1002),
    ("com.apple.testmanagerd.lockdown.secure", 1003),
    (
        "com.apple.instruments.remoteserver.DVTSecureSocketProxy",
        1004,
    ),
];

trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

/// Everything the Mac asked for.
#[derive(Default)]
struct Seen {
    services: Vec<String>,
    /// AFC file opens and their bytes, in order.
    files: Vec<(String, Vec<u8>)>,
    dirs: Vec<String>,
    install: Option<Dictionary>,
    launch_bundle: Option<String>,
    launch_env: Option<Dictionary>,
    authorized_pid: Option<u64>,
}

struct Phone {
    ios: &'static str,
    pair_record: Vec<u8>,
    tls: TlsAcceptor,
    seen: Mutex<Seen>,
}

fn dict<const N: usize>(items: [(&str, Value); N]) -> Dictionary {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn xml(d: &Dictionary) -> Vec<u8> {
    let mut out = Vec::new();
    plist::to_writer_xml(&mut out, d).unwrap();
    out
}

fn text(d: &Dictionary, key: &str) -> String {
    d.get(key)
        .and_then(Value::as_string)
        .unwrap_or_default()
        .to_string()
}

impl Phone {
    #[allow(deprecated)] // ring only: aws-lc would need cmake
    fn new(ios: &'static str) -> Arc<Self> {
        let cert = rcgen::generate_simple_self_signed(vec!["fake-phone".into()]).unwrap();
        let (pem, key) = (cert.cert.pem(), cert.signing_key.serialize_pem());
        let data = |s: &str| Value::Data(s.as_bytes().to_vec());
        let pair_record = xml(&dict([
            ("DeviceCertificate", data(&pem)),
            ("HostCertificate", data(&pem)),
            ("RootCertificate", data(&pem)),
            ("HostPrivateKey", data(&key)),
            ("RootPrivateKey", data(&key)),
            ("SystemBUID", "FAKE-BUID".into()),
            ("HostID", "FAKE-HOST".into()),
        ]));
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.cert.der().clone()],
                rustls::pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der())
                    .unwrap(),
            )
            .unwrap();
        Arc::new(Self {
            ios,
            pair_record,
            tls: TlsAcceptor::from(Arc::new(server)),
            seen: Mutex::default(),
        })
    }

    fn listen(self: &Arc<Self>, socket: &Path) {
        let listener = UnixListener::bind(socket).unwrap();
        let phone = self.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let phone = phone.clone();
                tokio::spawn(async move { phone.usbmux(s).await });
            }
        });
    }

    async fn usbmux(self: Arc<Self>, mut s: UnixStream) -> Option<()> {
        loop {
            let mut head = [0u8; 16];
            s.read_exact(&mut head).await.ok()?;
            let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
            let mut body = vec![0; word(0) as usize - 16];
            s.read_exact(&mut body).await.ok()?;
            let req: Dictionary = plist::from_bytes(&body).ok()?;
            let mut port = None;
            let reply = match text(&req, "MessageType").as_str() {
                "ListDevices" => {
                    let props = dict([
                        ("ConnectionType", "USB".into()),
                        ("SerialNumber", UDID.into()),
                    ]);
                    let dev = dict([("DeviceID", 7.into()), ("Properties", props.into())]);
                    dict([("DeviceList", Value::Array(vec![dev.into()]))])
                }
                "ReadPairRecord" => {
                    dict([("PairRecordData", Value::Data(self.pair_record.clone()))])
                }
                "Connect" => {
                    let wire = req.get("PortNumber")?.as_unsigned_integer()? as u16;
                    port = Some(u16::from_be(wire));
                    dict([("MessageType", "Result".into()), ("Number", 0.into())])
                }
                other => panic!("fake usbmuxd: unexpected {other}"),
            };
            let reply = xml(&reply);
            for v in [reply.len() as u32 + 16, 1, 8, word(12)] {
                s.write_all(&v.to_le_bytes()).await.ok()?;
            }
            s.write_all(&reply).await.ok()?;
            match port {
                Some(LOCKDOWN) => return self.lockdown(Box::new(s)).await,
                Some(port) => {
                    let s = self.tls.accept(s).await.ok()?;
                    return match port {
                        1001 => self.afc(s).await,
                        1002 => self.apps(s).await,
                        1003 => self.dtx(s, true).await,
                        _ => self.dtx(s, false).await,
                    };
                }
                None => {}
            }
        }
    }

    async fn lockdown(self: Arc<Self>, mut s: Box<dyn Io>) -> Option<()> {
        loop {
            let req = read_plist(&mut s).await?;
            let mut secure = false;
            let reply = match text(&req, "Request").as_str() {
                "GetValue" if text(&req, "Key") == "ProductVersion" => {
                    dict([("Value", self.ios.into())])
                }
                "GetValue" => dict([("Value", UDID.into())]),
                "StartSession" => {
                    secure = true;
                    dict([("EnableSessionSSL", true.into()), ("SessionID", "1".into())])
                }
                "StartService" => {
                    let name = text(&req, "Service");
                    self.seen.lock().unwrap().services.push(name.clone());
                    match SERVICES.iter().find(|(n, _)| *n == name) {
                        Some((_, port)) => {
                            dict([("Port", (*port).into()), ("EnableServiceSSL", true.into())])
                        }
                        None => dict([("Error", "InvalidService".into())]),
                    }
                }
                _ => dict([]),
            };
            write_plist(&mut s, reply).await?;
            if secure {
                s = Box::new(self.tls.accept(s).await.ok()?);
            }
        }
    }

    async fn afc(&self, mut s: impl Io) -> Option<()> {
        loop {
            let mut head = [0u8; 40];
            s.read_exact(&mut head).await.ok()?;
            let word = |i: usize| u64::from_le_bytes(head[i * 8..i * 8 + 8].try_into().unwrap());
            let (entire, with_args, packet, op) = (word(1), word(2), word(3), word(4));
            let mut args = vec![0; with_args as usize - 40];
            s.read_exact(&mut args).await.ok()?;
            let mut payload = vec![0; (entire - with_args) as usize];
            s.read_exact(&mut payload).await.ok()?;
            let path = |b: &[u8]| {
                String::from_utf8_lossy(b)
                    .trim_end_matches('\0')
                    .to_string()
            };
            // (operation, value): a status, or the number of the opened file.
            let (op, value) = {
                let mut seen = self.seen.lock().unwrap();
                match op {
                    0x0A => (1, 8), // stat: not found
                    0x09 => {
                        seen.dirs.push(path(&args));
                        (1, 0)
                    }
                    0x0D => {
                        seen.files.push((path(&args[8..]), Vec::new()));
                        (0x0E, seen.files.len() as u64)
                    }
                    0x10 => {
                        let fd = u64::from_le_bytes(args[..8].try_into().unwrap());
                        seen.files[fd as usize - 1].1.extend(payload);
                        (1, 0)
                    }
                    0x14 => (1, 0),
                    other => panic!("fake AFC: unexpected operation {other:#x}"),
                }
            };
            let mut out = b"CFA6LPAA".to_vec();
            for v in [48, 48, packet, op, value] {
                out.extend(u64::to_le_bytes(v));
            }
            s.write_all(&out).await.ok()?;
        }
    }

    async fn apps(&self, mut s: impl Io) -> Option<()> {
        loop {
            let req = read_plist(&mut s).await?;
            let reply = if text(&req, "Command") == "Install" {
                self.seen.lock().unwrap().install = Some(req);
                dict([("Status", "Complete".into())])
            } else {
                let app = dict([
                    (
                        "Path",
                        "/private/var/containers/Bundle/Application/X/FastpilotRunner-Runner.app"
                            .into(),
                    ),
                    (
                        "Container",
                        "/private/var/mobile/Containers/Data/Application/X".into(),
                    ),
                    ("CFBundleExecutable", "FastpilotRunner-Runner".into()),
                ]);
                dict([("LookupResult", dict([(BUNDLE, app.into())]).into())])
            };
            write_plist(&mut s, reply).await?;
        }
    }

    /// testmanagerd (`hello`) or the process launcher.
    async fn dtx(&self, mut s: impl Io, hello: bool) -> Option<()> {
        if hello {
            let caps = AuxValue::archived_value(Value::Dictionary(Dictionary::new()));
            let hello = Message::new(
                MessageHeader::new(0, 1, 1, 0, 0, false),
                PayloadHeader::method_invocation(),
                Some(Aux::from_values(vec![caps])),
                Some("_notifyOfPublishedCapabilities:".into()),
            );
            s.write_all(&hello.serialize()).await.ok()?;
        }
        loop {
            let mut raw = vec![0u8; 32];
            s.read_exact(&mut raw).await.ok()?;
            let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
            assert_eq!(raw[10], 1, "the fake reads one-fragment messages only");
            let (len, id, channel, wants_reply) = (word(12), word(16), word(24), word(28) == 1);
            let mut body = vec![0; len as usize];
            s.read_exact(&mut body).await.ok()?;
            raw.extend(body);
            let msg = Message::from_reader(&mut Cursor::new(raw)).await.unwrap();
            let args: Vec<Value> = msg
                .aux
                .iter()
                .flat_map(|a| &a.values)
                .filter_map(|v| match v {
                    AuxValue::Array(b) => ns_keyed_archive::decode::from_bytes(b).ok(),
                    _ => None,
                })
                .collect();
            let selector = msg
                .data
                .as_ref()
                .and_then(Value::as_string)
                .unwrap_or_default();
            let mut data = Vec::new();
            if selector.starts_with("launchSuspendedProcessWithDevicePath:") {
                let mut seen = self.seen.lock().unwrap();
                seen.launch_bundle = args[1].as_string().map(Into::into);
                seen.launch_env = args[2].as_dictionary().cloned();
                if let AuxValue::Array(pid) = AuxValue::archived_value(PID) {
                    data = pid;
                }
            } else if selector.starts_with("_IDE_") && !selector.starts_with("_IDE_initiateSession")
            {
                // iOS 12-16 name the runner's process id in this call.
                let pid = args.iter().find_map(Value::as_unsigned_integer);
                if pid == Some(PID) {
                    self.seen.lock().unwrap().authorized_pid = pid;
                }
            }
            if wants_reply {
                let kind = if data.is_empty() { 0u8 } else { 3 };
                let mut out = Vec::new();
                out.extend(0x1F3D_5B79u32.to_le_bytes());
                out.extend(32u32.to_le_bytes());
                out.extend([0, 0, 1, 0]); // fragment 0 of 1
                for v in [16 + data.len() as u32, id, 1, channel, 0] {
                    out.extend(v.to_le_bytes());
                }
                for v in [kind as u32, 0, data.len() as u32, 0] {
                    out.extend(v.to_le_bytes());
                }
                out.extend(data);
                s.write_all(&out).await.ok()?;
            }
        }
    }
}

async fn read_plist(s: &mut (impl AsyncRead + Unpin)) -> Option<Dictionary> {
    let len = s.read_u32().await.ok()?;
    let mut body = vec![0; len as usize];
    s.read_exact(&mut body).await.ok()?;
    plist::from_bytes(&body).ok()
}

async fn write_plist(s: &mut (impl AsyncWrite + Unpin), d: Dictionary) -> Option<()> {
    let body = xml(&d);
    s.write_u32(body.len() as u32).await.ok()?;
    s.write_all(&body).await.ok()?;
    s.flush().await.ok()
}

struct Quiet;
impl XCUITestListener for Quiet {}

fn env() -> RunnerEnv {
    RunnerEnv {
        port: 22087,
        token: "t0ken".into(),
        idle_exit: 300,
    }
}

/// A short path: a Unix socket path may have at most 104 bytes on macOS.
struct Dir(std::path::PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("e18-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The real IPA from CI when `E18_IPA` names it, else a small one with its layout.
fn ipa(dir: &Path) -> Vec<u8> {
    if let Some(real) = std::env::var_os("E18_IPA") {
        return std::fs::read(real).unwrap();
    }
    let app = dir.join("Payload/FastpilotRunner-Runner.app");
    std::fs::create_dir_all(&app).unwrap();
    let info = dict([("CFBundleIdentifier", BUNDLE.into())]);
    std::fs::write(app.join("Info.plist"), xml(&info)).unwrap();
    std::fs::write(app.join("FastpilotRunner-Runner"), vec![7u8; 300_000]).unwrap();
    let zip = std::process::Command::new("/usr/bin/zip")
        .args(["-q", "-r", "-0", "runner.ipa", "Payload"])
        .current_dir(dir)
        .status();
    assert!(zip.unwrap().success());
    std::fs::read(dir.join("runner.ipa")).unwrap()
}

#[tokio::test]
async fn the_ipa_goes_up_as_one_file_and_is_installed() {
    let dir = Dir::new("install");
    let fake = Phone::new("27.2.1");
    let socket = dir.0.join("mux");
    fake.listen(&socket);
    let sent = ipa(&dir.0);

    let phone = phone(socket.to_str().unwrap(), UDID).await.unwrap();
    install(&*phone, sent.clone()).await.unwrap();

    let seen = fake.seen.lock().unwrap();
    assert_eq!(seen.dirs, ["PublicStaging"]);
    assert_eq!(
        seen.files.len(),
        1,
        "one IPA, never the app folder file by file"
    );
    assert!(
        seen.files[0].0.starts_with("PublicStaging/"),
        "{}",
        seen.files[0].0
    );
    assert!(seen.files[0].1 == sent, "the phone must get the same bytes");
    let req = seen.install.as_ref().unwrap();
    assert_eq!(text(req, "PackagePath"), seen.files[0].0);
    let options = req["ClientOptions"].as_dictionary().unwrap();
    assert_eq!(text(options, "CFBundleIdentifier"), BUNDLE);
    assert!(!options.contains_key("PackageType"), "{options:?}");
}

/// The launch call itself is the same code for iOS 16 and 27; only iOS 16 can be
/// faked without a CoreDevice tunnel.
#[tokio::test]
async fn the_runner_gets_the_four_fastpilot_values() {
    let dir = Dir::new("launch");
    let fake = Phone::new("16.7");
    let socket = dir.0.join("mux");
    fake.listen(&socket);
    let phone = phone(socket.to_str().unwrap(), UDID).await.unwrap();

    let session = tokio::spawn(async move { run(phone, BUNDLE, &env(), &mut Quiet).await });
    for _ in 0..100 {
        if fake.seen.lock().unwrap().authorized_pid.is_some() || session.is_finished() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if session.is_finished() {
        panic!("ended early: {:?}", session.await);
    }
    session.abort();

    let seen = fake.seen.lock().unwrap();
    assert_eq!(seen.launch_bundle.as_deref(), Some(BUNDLE));
    let env = seen.launch_env.as_ref().unwrap();
    assert_eq!(text(env, "FASTPILOT_PORT"), "22087");
    assert_eq!(text(env, "FASTPILOT_BIND"), "loopback");
    assert_eq!(text(env, "FASTPILOT_TOKEN"), "t0ken");
    assert_eq!(text(env, "FASTPILOT_IDLE_EXIT"), "300");
    assert_eq!(seen.authorized_pid, Some(PID));
}

/// iOS 27 must go through the in-process CoreDevice tunnel, which needs no sudo.
/// The fake has no tunnel, so this stops there with an error.
#[tokio::test]
async fn ios_27_asks_for_the_core_device_tunnel() {
    let dir = Dir::new("tunnel");
    let fake = Phone::new("27.2.1");
    let socket = dir.0.join("mux");
    fake.listen(&socket);
    let phone = phone(socket.to_str().unwrap(), UDID).await.unwrap();

    run(phone, BUNDLE, &env(), &mut Quiet).await.unwrap_err();

    let seen = fake.seen.lock().unwrap();
    let asked = |name: &str| seen.services.iter().any(|s| s == name);
    assert!(
        asked("com.apple.internal.devicecompute.CoreDeviceProxy"),
        "{:?}",
        seen.services
    );
    assert!(
        !asked("com.apple.testmanagerd.lockdown.secure"),
        "{:?}",
        seen.services
    );
    assert!(seen.launch_env.is_none());
}
