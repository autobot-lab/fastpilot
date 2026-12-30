//! The phone's end of the tunnel: IPv6 packets, a TCP server just good enough for a line that
//! loses nothing, the RemoteXPC services the tool talks to, and the test session (DTX).

use super::{Io, Phone, Trouble, dict};
use idevice::{
    dvt::message::{Aux, AuxValue, Message, MessageHeader, PayloadHeader},
    xpc::{XPCMessage, XPCObject},
};
use jktcp::packets::{Ipv6Packet, ProtocolNumber, TcpFlags, TcpPacket};
use plist::{Dictionary, Value};
use std::{collections::HashMap, io::Cursor, net::Ipv6Addr, sync::Arc, time::Duration};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

const RSD: u16 = 58783;
const CRYPTEXD: u16 = 58784;
const TESTMANAGERD: u16 = 58785;
const LAUNCHER: u16 = 58786;
const PID: u64 = 4242;
const MAC: &str = "fd00::1";
const PHONE: &str = "fd00::2";

/// One TCP connection and what the phone knows about it.
#[derive(Default)]
struct Conn {
    seq: u32,
    ack: u32,
    input: Vec<u8>,
    greeted: bool,
    /// The bytes of the first HTTP/2 stream.
    root: Vec<u8>,
    /// The connection that carries the test session, and what was sent on it so far.
    main: bool,
    asked_channel: bool,
    planned: bool,
    finished: bool,
}

pub async fn serve(phone: Arc<Phone>, s: impl Io + 'static) -> Option<()> {
    let mut conns = HashMap::new();
    let ended = talk(&phone, s, &mut conns).await;
    // The runner lives as long as the session that started it.
    if conns.values().any(|c: &Conn| c.main) {
        let mut seen = phone.seen.lock().unwrap();
        (seen.running, seen.authorized, seen.quit, seen.lost) = (false, false, false, false);
    }
    ended
}

async fn talk(
    phone: &Phone,
    mut s: impl Io + 'static,
    conns: &mut HashMap<(u16, u16), Conn>,
) -> Option<()> {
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

    let (mut from_mac, mut to_mac) = tokio::io::split(s);
    let (send, mut packets) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok(packet) = Ipv6Packet::from_reader(&mut from_mac, &None).await {
            if send.send(packet).is_err() {
                break;
            }
        }
    });
    loop {
        let mut out: Vec<Vec<u8>> = Vec::new();
        tokio::select! {
            packet = packets.recv() => {
                let tcp = TcpPacket::parse(&packet?.payload).ok()?;
                let ports = (tcp.source_port, tcp.destination_port);
                let conn = conns.entry(ports).or_default();
                if tcp.flags.syn {
                    conn.ack = tcp.sequence_number.wrapping_add(1);
                    out.push(conn.packet(ports, (true, false), &[]));
                } else if tcp.sequence_number == conn.ack
                    && (tcp.flags.fin || !tcp.payload.is_empty())
                {
                    let used = tcp.payload.len() as u32 + u32::from(tcp.flags.fin);
                    conn.ack = conn.ack.wrapping_add(used);
                    conn.input.extend(&tcp.payload);
                    out.push(conn.packet(ports, (false, tcp.flags.fin), &[]));
                    let answer = match ports.1 {
                        TESTMANAGERD | LAUNCHER => conn.dtx(phone).await,
                        port => conn.xpc(phone, port),
                    };
                    out.extend(answer.chunks(1000).map(|c| conn.packet(ports, (false, false), c)));
                }
            }
            // What the phone says without being asked.
            () = tokio::time::sleep(Duration::from_millis(20)) => {
                if phone.seen.lock().unwrap().lost {
                    return None;
                }
                for (ports, conn) in conns.iter_mut().filter(|(_, c)| c.main) {
                    let said = conn.push(phone);
                    out.extend(said.chunks(1000).map(|c| conn.packet(*ports, (false, false), c)));
                }
            }
        }
        for packet in out {
            to_mac.write_all(&packet).await.ok()?;
        }
        to_mac.flush().await.ok()?;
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

/// A message that the phone sends by itself.
fn message(id: u32, channel: i32, selector: &str, args: Vec<AuxValue>, reply: bool) -> Vec<u8> {
    Message::new(
        MessageHeader::new(0, 1, id, 0, channel, reply),
        PayloadHeader::method_invocation(),
        Some(Aux::from_values(args)),
        Some(selector.into()),
    )
    .serialize()
}

/// An error the way a real phone sends it: an archived NSError.
fn error_object() -> AuxValue {
    let uid = |n| Value::Uid(plist::Uid::new(n));
    let error = dict([
        ("NSCode", 1.into()),
        ("NSDomain", uid(2)),
        ("NSUserInfo", uid(0)),
        ("$class", uid(3)),
    ]);
    let class = dict([
        ("$classname", "NSError".into()),
        (
            "$classes",
            Value::Array(vec!["NSError".into(), "NSObject".into()]),
        ),
    ]);
    let objects = vec![
        "$null".into(),
        error.into(),
        "XCTestDomain".into(),
        class.into(),
    ];
    let archive = dict([
        ("$version", 100_000.into()),
        ("$archiver", "NSKeyedArchiver".into()),
        ("$top", dict([("root", uid(1))]).into()),
        ("$objects", Value::Array(objects)),
    ]);
    let mut bytes = Vec::new();
    plist::to_writer_binary(&mut bytes, &archive).unwrap();
    AuxValue::Array(bytes)
}

impl Conn {
    /// `flags` is (syn, fin).
    fn packet(&mut self, ports: (u16, u16), (syn, fin): (bool, bool), payload: &[u8]) -> Vec<u8> {
        let (mac, me): (Ipv6Addr, Ipv6Addr) = (MAC.parse().unwrap(), PHONE.parse().unwrap());
        let flags = TcpFlags {
            ack: true,
            psh: !payload.is_empty(),
            syn,
            fin,
            rst: false,
            urg: false,
        };
        let tcp = TcpPacket::create(
            me.into(),
            mac.into(),
            ports.1,
            ports.0,
            self.seq,
            self.ack,
            flags,
            u16::MAX,
            &[],
            payload,
        );
        let used = payload.len() as u32 + u32::from(syn) + u32::from(fin);
        self.seq = self.seq.wrapping_add(used);
        Ipv6Packet::create(me, mac, ProtocolNumber::Tcp, 64, &tcp)
    }

    /// testmanagerd and the process launcher.
    async fn dtx(&mut self, phone: &Phone) -> Vec<u8> {
        let mut out = Vec::new();
        while self.input.len() >= 32 {
            let word = |i: usize| u32::from_le_bytes(self.input[i..i + 4].try_into().unwrap());
            assert_eq!(
                self.input[10], 1,
                "the fake reads one-fragment messages only"
            );
            let (len, id, conversation) = (32 + word(12) as usize, word(16), word(20));
            let (channel, wants_reply) = (word(24), word(28) == 1);
            if self.input.len() < len {
                break;
            }
            let raw: Vec<u8> = self.input.drain(..len).collect();
            if conversation != 0 {
                continue; // the Mac's answer to something the phone asked
            }
            let msg = Message::from_reader(&mut Cursor::new(raw)).await.unwrap();
            let args = msg.aux.iter().flat_map(|a| &a.values);
            let args = args.filter_map(|v| match v {
                AuxValue::Array(b) => ns_keyed_archive::decode::from_bytes(b).ok(),
                _ => None,
            });
            let args: Vec<Value> = args.collect();
            let selector = msg
                .data
                .as_ref()
                .and_then(Value::as_string)
                .unwrap_or_default();
            let mut data = Vec::new();
            let mut seen = phone.seen.lock().unwrap();
            if selector == "_notifyOfPublishedCapabilities:" {
                let none = AuxValue::archived_value(dict([]));
                out.extend(message(1, 0, selector, vec![none], false));
            } else if selector.starts_with("_IDE_initiateSessionWithIdentifier:") {
                self.main = true;
            } else if selector.starts_with("launchSuspendedProcessWithDevicePath:") {
                assert_eq!(args[1].as_string(), seen.installed.as_deref());
                seen.env = args[2].as_dictionary().unwrap().clone();
                seen.starts += 1;
                if let AuxValue::Array(pid) = AuxValue::archived_value(PID) {
                    data = pid;
                }
            } else if selector.starts_with("_IDE_authorizeTestSessionWithProcessID:") {
                assert_eq!(args[0].as_unsigned_integer(), Some(PID));
                seen.authorized = true;
            } else if selector.starts_with("_IDE_startExecutingTestPlan") {
                assert!(seen.authorized && self.main && self.asked_channel);
                self.planned = true;
            }
            if wants_reply {
                let kind = if data.is_empty() { 0u32 } else { 3 };
                out.extend(0x1F3D_5B79u32.to_le_bytes());
                out.extend(32u32.to_le_bytes());
                out.extend([0, 0, 1, 0]); // fragment 0 of 1
                let len = data.len() as u32;
                for v in [16 + len, id, 1, channel, 0, kind, 0, len, 0] {
                    out.extend(v.to_le_bytes());
                }
                out.extend(data);
            }
        }
        out
    }

    /// The next thing the test session says by itself, if it is time for one.
    fn push(&mut self, phone: &Phone) -> Vec<u8> {
        const DRIVER: &str = "dtxproxy:XCTestDriverInterface:XCTestManager_IDEInterface";
        let mut seen = phone.seen.lock().unwrap();
        if seen.authorized && !self.asked_channel {
            self.asked_channel = true;
            let args = vec![AuxValue::U32(1), AuxValue::archived_value(DRIVER)];
            return message(2, 0, "_requestChannelWithCode:identifier:", args, true);
        }
        if std::mem::take(&mut self.planned) {
            let failed = "_XCT_initializationForUITestingDidFailWithError:";
            match phone.trouble.get(seen.starts - 1) {
                None => seen.running = true,
                Some(Trouble::Silent) => {}
                Some(Trouble::Lost) => seen.lost = true,
                Some(Trouble::Object) => return message(3, 1, failed, vec![error_object()], false),
                Some(Trouble::Says(text)) => {
                    let text = AuxValue::archived_value(*text);
                    return message(3, 1, failed, vec![text], false);
                }
            }
        }
        if seen.quit && !self.finished {
            self.finished = true;
            return message(4, 1, "_XCT_didFinishExecutingTestPlan", Vec::new(), false);
        }
        Vec::new()
    }

    /// The list of services, and cryptexd: what a phone answers before an image is sent.
    fn xpc(&mut self, phone: &Phone, port: u16) -> Vec<u8> {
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
            let kind = self.input[3];
            if self.input.len() < 9 + len {
                break;
            }
            let frame = self.input.drain(..9 + len).skip(9);
            if (kind, stream) == (0, 1) {
                self.root.extend(frame);
            }
        }
        while self.root.len() >= 24 {
            let len = 24 + u64::from_le_bytes(self.root[8..16].try_into().unwrap()) as usize;
            if self.root.len() < len {
                break;
            }
            let message: Vec<u8> = self.root.drain(..len).collect();
            let Some(message) = XPCMessage::decode(&message).unwrap().message else {
                continue;
            };
            let message = message.to_plist().into_dictionary().unwrap();
            let Some(routine) = message.get("routine").and_then(Value::as_string) else {
                continue;
            };
            assert_eq!(
                routine, "copy-installed",
                "nothing else may be asked of cryptexd"
            );
            let ddi = dict([
                (
                    "remote-cryptex-identifier",
                    "com.apple.MobileAsset.DDI".into(),
                ),
                ("remote-cryptex-version", "27.2".into()),
            ]);
            let on = phone.cryptex && phone.seen.lock().unwrap().mounted;
            let list = if on { vec![ddi.into()] } else { Vec::new() };
            let reply = dict([("remote-cryptex-array", Value::Array(list))]);
            return frame(3, dict([("error", 0.into()), ("argv", reply.into())]));
        }
        Vec::new()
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
        for (name, port) in [
            ("com.apple.dt.testmanagerd.remote", TESTMANAGERD),
            ("com.apple.instruments.dtservicehub", LAUNCHER),
        ] {
            all.insert(name.into(), service(port, Vec::new()));
        }
    }
    dict([
        ("Services", all.into()),
        ("MessagingProtocolVersion", 3.into()),
        ("UUID", "00000000-0000-0000-0000-000000000000".into()),
        ("Properties", dict([]).into()),
    ])
}
