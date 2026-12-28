//! The phone's end of the tunnel: IPv6 packets, a TCP server just good enough for a line that
//! loses nothing, and the two RemoteXPC services the tool talks to.

use super::{Io, Phone, data, dict};
use idevice::xpc::{XPCMessage, XPCObject};
use jktcp::packets::{Ipv6Packet, ProtocolNumber, TcpFlags, TcpPacket};
use plist::{Dictionary, Value};
use std::{
    collections::{BTreeMap, HashMap},
    net::Ipv6Addr,
    sync::Arc,
};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

const RSD: u16 = 58783;
const CRYPTEXD: u16 = 58784;
const MAC: &str = "fd00::1";
const PHONE: &str = "fd00::2";

/// One TCP connection and the HTTP/2 frames on it.
#[derive(Default)]
struct Conn {
    seq: u32,
    ack: u32,
    input: Vec<u8>,
    greeted: bool,
    /// Bytes per HTTP/2 stream, and which of them ended.
    streams: BTreeMap<u32, Vec<u8>>,
    ended: usize,
    install: bool,
}

pub async fn serve(phone: Arc<Phone>, mut s: impl Io) -> Option<()> {
    let mut head = [0; 10];
    s.read_exact(&mut head).await.ok()?;
    assert_eq!(&head[..8], b"CDTunnel");
    let mut body = vec![0; u16::from_be_bytes([head[8], head[9]]) as usize];
    s.read_exact(&mut body).await.ok()?;
    let answer = format!(
        r#"{{"clientParameters":{{"address":"{MAC}","mtu":1280,"netmask":"ffff::"}},"serverAddress":"{PHONE}","serverRSDPort":{RSD}}}"#
    );
    s.write_all(b"CDTunnel").await.ok()?;
    s.write_u16(answer.len() as u16).await.ok()?;
    s.write_all(answer.as_bytes()).await.ok()?;

    let (mac, me): (Ipv6Addr, Ipv6Addr) = (MAC.parse().unwrap(), PHONE.parse().unwrap());
    let mut conns: HashMap<(u16, u16), Conn> = HashMap::new();
    loop {
        let packet = Ipv6Packet::from_reader(&mut s, &None).await.ok()?;
        let tcp = TcpPacket::parse(&packet.payload).ok()?;
        let conn = conns
            .entry((tcp.source_port, tcp.destination_port))
            .or_default();
        let mut out: Vec<(TcpFlags, Vec<u8>)> = Vec::new();
        let ack = |psh, syn, fin| TcpFlags {
            ack: true,
            psh,
            syn,
            fin,
            rst: false,
            urg: false,
        };
        if tcp.flags.syn {
            conn.ack = tcp.sequence_number.wrapping_add(1);
            out.push((ack(false, true, false), Vec::new()));
        } else if tcp.sequence_number == conn.ack && (tcp.flags.fin || !tcp.payload.is_empty()) {
            conn.ack = conn
                .ack
                .wrapping_add(tcp.payload.len() as u32 + u32::from(tcp.flags.fin));
            conn.input.extend(&tcp.payload);
            out.push((ack(false, false, tcp.flags.fin), Vec::new()));
            let answer = conn.answer(&phone, tcp.destination_port);
            out.extend(
                answer
                    .chunks(1000)
                    .map(|c| (ack(true, false, false), c.to_vec())),
            );
        }
        for (flags, payload) in out {
            let used = payload.len() as u32 + u32::from(flags.syn) + u32::from(flags.fin);
            let (to, from) = (tcp.source_port, tcp.destination_port);
            let tcp = TcpPacket::create(
                me.into(),
                mac.into(),
                from,
                to,
                conn.seq,
                conn.ack,
                flags,
                u16::MAX,
                &[],
                &payload,
            );
            conn.seq = conn.seq.wrapping_add(used);
            let packet = Ipv6Packet::create(me, mac, ProtocolNumber::Tcp, 64, &tcp);
            s.write_all(&packet).await.ok()?;
        }
        s.flush().await.ok()?;
    }
}

/// One message in one HTTP/2 DATA frame.
fn frame(stream: u32, message: Dictionary) -> Vec<u8> {
    let message = XPCObject::from(Value::from(message));
    let body = XPCMessage::new(None, Some(message), Some(1))
        .encode(1)
        .unwrap();
    let mut out = (body.len() as u32).to_be_bytes()[1..].to_vec();
    out.extend([0, 0]);
    out.extend(stream.to_be_bytes());
    out.extend(body);
    out
}

impl Conn {
    fn answer(&mut self, phone: &Phone, port: u16) -> Vec<u8> {
        const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
        if !self.greeted {
            if self.input.len() < PREFACE.len() {
                return Vec::new();
            }
            self.input.drain(..PREFACE.len());
            self.greeted = true;
            if port == RSD {
                return frame(1, services(phone));
            }
        }
        if port == RSD {
            return Vec::new();
        }
        while self.input.len() >= 9 {
            let word = |i: usize| u32::from_be_bytes(self.input[i..i + 4].try_into().unwrap());
            let (len, stream) = ((word(0) >> 8) as usize, word(5));
            let (kind, flags) = (self.input[3], self.input[4]);
            if self.input.len() < 9 + len {
                break;
            }
            let frame: Vec<u8> = self.input.drain(..9 + len).skip(9).collect();
            if kind == 0 {
                self.streams.entry(stream).or_default().extend(frame);
                self.ended += usize::from(flags & 1 == 1);
            }
        }
        if self.install {
            return self.install(phone);
        }
        let Some(root) = self.streams.get_mut(&1) else {
            return Vec::new();
        };
        while root.len() >= 24 {
            let len = 24 + u64::from_le_bytes(root[8..16].try_into().unwrap()) as usize;
            if root.len() < len {
                break;
            }
            let message: Vec<u8> = root.drain(..len).collect();
            let Some(message) = XPCMessage::decode(&message).unwrap().message else {
                continue;
            };
            let message = message.to_plist().into_dictionary().unwrap();
            let Some(routine) = message.get("routine").and_then(Value::as_string) else {
                continue;
            };
            let argv = message.get("argv").and_then(Value::as_dictionary).unwrap();
            let reply = match routine {
                "copy-installed" => {
                    let ddi = dict([
                        (
                            "remote-cryptex-identifier",
                            "com.apple.MobileAsset.DDI".into(),
                        ),
                        ("remote-cryptex-version", "27.2".into()),
                    ]);
                    let on = phone.cryptex && phone.seen.lock().unwrap().mounted;
                    let list = if on { vec![ddi.into()] } else { Vec::new() };
                    dict([("remote-cryptex-array", Value::Array(list))])
                }
                "read-personalization-id" => dict([
                    ("img4_chip_chip", 0x8150.into()),
                    ("img4_chip_bord", 0x0A.into()),
                    ("img4_chip_ecid", super::ECID.into()),
                    ("img4_chip_cpro", true.into()),
                ]),
                "get-nonce" => {
                    assert_eq!(argv.get("nonce-domain-handle"), Some(&4.into()));
                    let mut blob = vec![0; 2];
                    blob.extend([7; 32]);
                    blob.extend(32u32.to_le_bytes());
                    dict([("nonce", data(&blob))])
                }
                "uninstall" => {
                    let name = super::text(argv, "remote-cryptex-identifier");
                    phone.change(format!("uninstall {name}"), Some(false));
                    dict([])
                }
                "install" => {
                    self.install = true;
                    return self.install(phone);
                }
                other => panic!("fake cryptexd: unexpected {other}"),
            };
            return frame(3, dict([("error", 0.into()), ("argv", reply.into())]));
        }
        Vec::new()
    }

    /// The five files come after the request, each on its own stream.
    fn install(&mut self, phone: &Phone) -> Vec<u8> {
        if self.ended < 5 {
            return Vec::new();
        }
        let files = self
            .streams
            .range(5..)
            .map(|(_, f)| String::from_utf8_lossy(&f[24..]));
        let files: Vec<_> = files.collect();
        assert_eq!(files[2], "ticket");
        for file in files.iter().filter(|f| *f != "ticket") {
            phone.change(format!("install {file}"), Some(true));
        }
        self.install = false;
        frame(3, dict([("error", 0.into())]))
    }
}

fn services(phone: &Phone) -> Dictionary {
    let service = |port: u16, features: Vec<Value>| {
        let properties = dict([
            ("UsesRemoteXPC", true.into()),
            ("Features", Value::Array(features)),
            ("ServiceVersion", 1.into()),
        ]);
        Value::from(dict([
            ("Entitlement", "fake".into()),
            ("Port", port.to_string().into()),
            ("Properties", properties.into()),
        ]))
    };
    let mut all = dict([("com.apple.fake.always.remote", service(1, Vec::new()))]);
    if phone.cryptex {
        let features = vec!["CryptexInstall".into()];
        all.insert(
            "com.apple.security.cryptexd.remote".into(),
            service(CRYPTEXD, features),
        );
    }
    if phone.seen.lock().unwrap().mounted {
        all.insert(
            "com.apple.dt.testmanagerd.remote".into(),
            service(2, Vec::new()),
        );
    }
    dict([
        ("Services", all.into()),
        ("MessagingProtocolVersion", 3.into()),
        ("UUID", "00000000-0000-0000-0000-000000000000".into()),
        ("Properties", dict([]).into()),
    ])
}
