//! The fake phone, the fake signing server and a small image folder.

mod tunnel;

use plist::{Dictionary, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, UnixListener, UnixStream},
};
use tokio_rustls::TlsAcceptor;

pub const UDID: &str = "00008150-00FA4E00000A001E";
pub const ECID: u64 = 0xFA4E00000A001E;
pub const SERIAL: &str = "FAKESERIAL01";
pub const NAME: &str = "Dana's Phone";
const TICKET: &[u8] = b"ticket";

pub trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

/// A short path: a Unix socket name has a 104 byte limit.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Self {
        let dir = PathBuf::from(format!("/tmp/e18b1-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("image")).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn dict<const N: usize>(items: [(&str, Value); N]) -> Dictionary {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn xml(d: &Dictionary) -> Vec<u8> {
    let mut out = Vec::new();
    plist::to_writer_xml(&mut out, d).unwrap();
    out
}

fn text(d: &Dictionary, key: &str) -> String {
    let text = d.get(key).and_then(Value::as_string);
    text.unwrap_or_default().to_string()
}

fn data(bytes: &[u8]) -> Value {
    Value::Data(bytes.to_vec())
}

async fn read_plist(s: &mut impl Io) -> Option<Dictionary> {
    let len = s.read_u32().await.ok()?;
    let mut body = vec![0; len as usize];
    s.read_exact(&mut body).await.ok()?;
    plist::from_bytes(&body).ok()
}

async fn write_plist(s: &mut impl Io, d: Dictionary) -> Option<()> {
    let body = xml(&d);
    s.write_u32(body.len() as u32).await.ok()?;
    s.write_all(&body).await.ok()
}

/// An image folder with the names of Apple's manifest and tiny files.
pub fn image_folder(dir: &Path, cryptex: bool) {
    let part = |path: &str| {
        let info = dict([("Path", path.into()), ("Personalize", true.into())]);
        let part = [
            ("Digest", data(b"digest")),
            ("Trusted", true.into()),
            ("Info", info.into()),
        ];
        Value::from(dict(part))
    };
    let personalized = dict([
        ("ApBoardID", "0x0A".into()),
        ("ApChipID", "0x8150".into()),
        (
            "Info",
            dict([("Variant", "Customer iOS Developer PDI".into())]).into(),
        ),
        (
            "Manifest",
            dict([
                ("PersonalizedDMG", part("dmg")),
                ("LoadableTrustCache", part("trustcache")),
            ])
            .into(),
        ),
    ]);
    let manifest = dict([
        ("Cryptex1,GenericDmg", part("dmg")),
        ("Cryptex1,GenericTrustCache", part("trustcache")),
        ("Cryptex1,CryptexInfoPlist", part("info")),
        ("Cryptex1,GenericVolume", part("volume")),
    ]);
    let crypt = dict([
        ("Cryptex1,ChipID", "0xFF10".into()),
        ("Cryptex1,NonceDomain", 4.into()),
        ("Cryptex1,PreauthorizationVersion", "39.0".into()),
        ("Cryptex1,ProductClass", "0xF2".into()),
        ("Cryptex1,SubType", 2.into()),
        ("Cryptex1,Type", 3.into()),
        ("Cryptex1,UseProductClass", true.into()),
        ("Cryptex1,Version", "39.0".into()),
        (
            "Info",
            dict([("Variant", "iOS Developer Disk Image Cryptex".into())]).into(),
        ),
        ("Manifest", manifest.into()),
    ]);
    let all = Value::Array(vec![personalized.into(), crypt.into()]);
    std::fs::write(
        dir.join("BuildManifest.plist"),
        xml(&dict([("BuildIdentities", all)])),
    )
    .unwrap();
    let files = ["dmg", "trustcache", "info", "volume"];
    for name in &files[..if cryptex { 4 } else { 2 }] {
        std::fs::write(dir.join(name), name).unwrap();
    }
}

/// A TLS server for one name, and its certificate.
#[allow(deprecated)] // ring only: aws-lc would need cmake
fn tls(name: &str) -> (TlsAcceptor, String, String) {
    let cert = rcgen::generate_simple_self_signed(vec![name.into()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let server = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(server));
    (acceptor, cert.cert.pem(), cert.signing_key.serialize_pem())
}

#[derive(Default)]
pub struct Seen {
    /// Lockdown services the Mac opened.
    pub services: Vec<String>,
    /// Everything that changes the phone, in order.
    pub changes: Vec<String>,
    pub mounted: bool,
}

pub struct Phone {
    pub cryptex: bool,
    pub count: i64,
    pub developer_mode: bool,
    pub refuse_upload: bool,
    pub seen: Mutex<Seen>,
    tls: TlsAcceptor,
    pair_record: Vec<u8>,
}

impl Phone {
    pub fn new() -> Self {
        let (tls, pem, key) = tls("fake-phone");
        let (pem, key) = (data(pem.as_bytes()), data(key.as_bytes()));
        let pair_record = xml(&dict([
            ("DeviceCertificate", pem.clone()),
            ("HostCertificate", pem.clone()),
            ("RootCertificate", pem),
            ("HostPrivateKey", key.clone()),
            ("RootPrivateKey", key),
            ("SystemBUID", "FAKE-BUID".into()),
            ("HostID", "FAKE-HOST".into()),
        ]));
        Self {
            cryptex: false,
            count: 1,
            developer_mode: true,
            refuse_upload: false,
            seen: Mutex::default(),
            tls,
            pair_record,
        }
    }

    fn change(&self, what: String, mounted: Option<bool>) {
        let mut seen = self.seen.lock().unwrap();
        seen.changes.push(what);
        seen.mounted = mounted.unwrap_or(seen.mounted);
    }

    pub fn listen(self: Arc<Self>, socket: &Path) {
        let listener = UnixListener::bind(socket).unwrap();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                tokio::spawn(self.clone().usbmux(s));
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
                    let phone = |n: i64| {
                        let udid = if n == 0 {
                            UDID
                        } else {
                            "00008150-00FA4E00000B001E"
                        };
                        let usb = [
                            ("ConnectionType", "USB".into()),
                            ("SerialNumber", udid.into()),
                        ];
                        let props = dict(usb).into();
                        Value::from(dict([("DeviceID", (7 + n).into()), ("Properties", props)]))
                    };
                    dict([(
                        "DeviceList",
                        Value::Array((0..self.count).map(phone).collect()),
                    )])
                }
                "ReadPairRecord" => dict([("PairRecordData", data(&self.pair_record))]),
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
                Some(62078) => return self.lockdown(Box::new(s)).await,
                Some(port) => {
                    let s = self.tls.accept(s).await.ok()?;
                    return match port {
                        1001 => self.mounter(s).await,
                        1002 => self.amfi(s).await,
                        _ => tunnel::serve(self, s).await,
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
                "GetValue" => {
                    let value: Value = match text(&req, "Key").as_str() {
                        "UniqueDeviceID" => UDID.into(),
                        "SerialNumber" => SERIAL.into(),
                        "DeviceName" => NAME.into(),
                        "UniqueChipID" => ECID.into(),
                        "ProductType" => "iPhone18,1".into(),
                        "ProductVersion" => "27.2.1".into(),
                        other => panic!("fake lockdown: unexpected key {other}"),
                    };
                    dict([("Value", value)])
                }
                "StartSession" => {
                    secure = true;
                    dict([("EnableSessionSSL", true.into()), ("SessionID", "1".into())])
                }
                "StartService" => {
                    let name = text(&req, "Service");
                    let port = match name.as_str() {
                        "com.apple.mobile.mobile_image_mounter" => 1001,
                        "com.apple.amfi.lockdown" => 1002,
                        "com.apple.internal.devicecompute.CoreDeviceProxy" => 1003,
                        other => panic!("fake lockdown: unexpected service {other}"),
                    };
                    self.seen.lock().unwrap().services.push(name);
                    dict([("Port", port.into()), ("EnableServiceSSL", true.into())])
                }
                other => panic!("fake lockdown: unexpected {other}"),
            };
            write_plist(&mut s, reply).await?;
            if secure {
                s = Box::new(self.tls.accept(s).await.ok()?);
            }
        }
    }

    async fn amfi(&self, mut s: impl Io) -> Option<()> {
        let req = read_plist(&mut s).await?;
        assert_eq!(
            req.get("action"),
            Some(&0.into()),
            "0 shows the switch, 1 and 2 turn it on"
        );
        self.change("show developer mode".into(), None);
        write_plist(&mut s, dict([("success", true.into())])).await
    }

    async fn mounter(&self, mut s: impl Io) -> Option<()> {
        loop {
            let req = read_plist(&mut s).await?;
            let done = || dict([("Status", "Complete".into())]);
            let reply = match text(&req, "Command").as_str() {
                "QueryDeveloperModeStatus" => {
                    dict([("DeveloperModeStatus", self.developer_mode.into())])
                }
                "CopyDevices" => {
                    let entry = dict([
                        ("MountPath", "/System/Developer".into()),
                        ("DiskImageType", "Personalized".into()),
                        ("IsMounted", true.into()),
                    ]);
                    let other = dict([("MountPath", "/System/Cryptexes/OS".into())]);
                    let mut list = vec![other.into()];
                    if self.seen.lock().unwrap().mounted && !self.cryptex {
                        list.push(entry.into());
                    }
                    dict([("EntryList", Value::Array(list))])
                }
                "QueryPersonalizationIdentifiers" => {
                    let ids = dict([
                        ("BoardId", 0x0A.into()),
                        ("ChipID", 0x8150.into()),
                        ("Ap,ProductType", "iPhone18,1".into()),
                    ]);
                    dict([("PersonalizationIdentifiers", ids.into())])
                }
                "QueryPersonalizationManifest" => dict([]),
                "QueryNonce" => dict([("PersonalizationNonce", data(&[7; 32]))]),
                "ReceiveBytes" if self.refuse_upload => {
                    let error = format!("NoSpace for {UDID} {SERIAL} {NAME} 0x{ECID:X}");
                    dict([("Error", error.into())])
                }
                "ReceiveBytes" => {
                    write_plist(&mut s, dict([("Status", "ReceiveBytesAck".into())])).await?;
                    let size = req.get("ImageSize")?.as_unsigned_integer()?;
                    let mut file = vec![0; size as usize];
                    s.read_exact(&mut file).await.ok()?;
                    self.change(format!("upload {}", String::from_utf8_lossy(&file)), None);
                    done()
                }
                "MountImage" => {
                    let part = |key: &str| {
                        let bytes = req.get(key).and_then(Value::as_data).unwrap_or_default();
                        String::from_utf8_lossy(bytes).into_owned()
                    };
                    let (ticket, cache) = (part("ImageSignature"), part("ImageTrustCache"));
                    self.change(format!("mount {ticket} {cache}"), Some(true));
                    done()
                }
                "UnmountImage" => {
                    self.change(format!("unmount {}", text(&req, "MountPath")), Some(false));
                    done()
                }
                other => panic!("fake mounter: unexpected {other}"),
            };
            write_plist(&mut s, reply).await?;
        }
    }
}

/// Stands in for gs.apple.com. Speaks only TLS.
pub struct Apple {
    pub port: u16,
    pub pem: String,
    pub redirect: Mutex<Option<String>>,
    /// (host name in the TLS greeting, whole request).
    pub seen: Mutex<Vec<(String, String)>>,
}

impl Apple {
    pub async fn start() -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (tls, pem, _) = tls("gs.apple.com");
        let port = listener.local_addr().unwrap().port();
        let me = Arc::new(Self {
            port,
            pem,
            redirect: Mutex::default(),
            seen: Mutex::default(),
        });
        let apple = me.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                if let Ok(s) = tls.accept(s).await {
                    apple.answer(s).await;
                }
            }
        });
        me
    }

    async fn answer(
        &self,
        mut s: tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    ) -> Option<()> {
        let sni = s.get_ref().1.server_name().unwrap_or_default().to_string();
        let mut raw = Vec::new();
        while !raw.ends_with(b"</plist>") && !raw.ends_with(b"</plist>\n") {
            if s.read_buf(&mut raw).await.ok()? == 0 {
                return None;
            }
        }
        self.seen
            .lock()
            .unwrap()
            .push((sni, String::from_utf8(raw).ok()?));
        let to = self.redirect.lock().unwrap().clone();
        let answer = match to {
            Some(to) => format!("HTTP/1.1 307 X\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"),
            None => {
                let tickets = [
                    ("ApImg4Ticket", data(TICKET)),
                    ("Cryptex1,Ticket", data(TICKET)),
                ];
                let body = String::from_utf8(xml(&dict(tickets))).unwrap();
                let body = format!("STATUS=0&MESSAGE=SUCCESS&REQUEST_STRING={body}");
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
            }
        };
        s.write_all(answer.as_bytes()).await.ok()?;
        s.shutdown().await.ok()
    }
}
