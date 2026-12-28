//! Apple's signing request for a developer image. `idevice` 0.1.69 can write the request, but its
//! own `send` uses plain http and follows redirects to any host. So the request is taken out of it
//! and sent here: https only, one fixed host, no redirects.

use crate::{
    Res,
    image::{Image, id},
};
use idevice::tss::{TSSRequest, extract_img4_ticket};
use plist::{Dictionary, Value};
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command};

pub const URL: &str = "https://gs.apple.com/TSS/controller?action=2";

/// Same content as `ImageMounter::get_manifest_from_tss`, which cannot be used because it sends.
pub fn personalized(image: &Image, ids: &Dictionary, ecid: u64, nonce: Vec<u8>) -> Res<Dictionary> {
    let mut req = TSSRequest::new();
    req.add_ap_personalization_identifiers(ids);
    req.set_ap_img4_ticket(true);
    req.set_bb_ticket(true);
    let (board, chip) = (id(ids, "BoardId")?, id(ids, "ChipID")?);
    req.add_common_tags(board, chip, ecid, Some(nonce), Some(vec![0; 20]));
    let on = ["ApProductionMode", "ApSecurityMode", "ApSupportsImg4"];
    let parameters = on.map(|k| (k.to_string(), Value::Boolean(true)));
    let rules = || {
        let manifest = image.identity.get("Manifest")?.as_dictionary()?;
        let cache = manifest.get("LoadableTrustCache")?.as_dictionary()?;
        let info = cache.get("Info")?.as_dictionary()?;
        info.get("RestoreRequestRules")?.as_array()
    };
    let rules = rules().map(Vec::as_slice).unwrap_or_default();
    req.populate_from_manifest(
        &image.identity,
        &parameters.into_iter().collect(),
        Some(rules),
    )?;
    take_out(req, image, ids)
}

/// Same content as `cryptexd::install_ddi`.
pub fn cryptex(image: &Image, chip: &Dictionary, nonce: &[u8]) -> Res<Dictionary> {
    let mut req = TSSRequest::new();
    req.add_cryptex1_tags(&image.identity, chip, nonce)?;
    take_out(req, image, chip)
}

/// `TSSRequest` has no way to read it whole, only `remove` by name. So remove every name that can
/// be in it, then make sure nothing is left: a half request must not go out.
fn take_out(mut req: TSSRequest, image: &Image, ids: &Dictionary) -> Res<Dictionary> {
    const CLIENT: [&str; 3] = ["@HostPlatformInfo", "@VersionInfo", "@UUID"];
    const OTHER: [&str; 17] = [
        "@ApImg4Ticket",
        "@BBTicket",
        "@Cryptex1,Ticket",
        "ApBoardID",
        "ApChipID",
        "ApECID",
        "ApNonce",
        "ApProductionMode",
        "ApSecurityDomain",
        "ApSecurityMode",
        "SepNonce",
        "UID_MODE",
        "Cryptex1,Nonce",
        "Cryptex1,ProductionMode",
        "Cryptex1,UDID",
        "Cryptex1,UniqueTagList",
        "Cryptex1,ChipID",
    ];
    let manifest = image
        .identity
        .get("Manifest")
        .and_then(Value::as_dictionary);
    let names = CLIENT.into_iter().chain(OTHER);
    let names = names.chain(ids.keys().map(String::as_str));
    let names = names.chain(image.identity.keys().map(String::as_str));
    let names = names.chain(
        manifest
            .into_iter()
            .flat_map(|m| m.keys().map(String::as_str)),
    );
    let mut out = Dictionary::new();
    for name in names {
        if let Some(value) = req.remove(name) {
            out.insert(name.into(), value);
        }
    }
    let mut empty = TSSRequest::new();
    for name in CLIENT {
        empty.remove(name);
    }
    if format!("{req:?}") != format!("{empty:?}") {
        return Err("the signing request has a field this tool does not know. Nothing sent".into());
    }
    Ok(out)
}

/// macOS's own curl. `test_args` is empty outside the tests.
pub async fn send(request: &Dictionary, test_args: &[String]) -> Res<Vec<u8>> {
    let mut body = Vec::new();
    plist::to_writer_xml(&mut body, request)?;
    let mut curl = Command::new("/usr/bin/curl")
        // -q first: no .curlrc. Empty environment: no proxy, no other certificates.
        .args(["-q", "--proto", "=https", "--silent", "--show-error"])
        .args(["--max-time", "60", "--max-filesize", "4194304"])
        .args(["--header", "Cache-Control: no-cache"])
        .args(["--header", "Content-Type: text/xml; charset=\"utf-8\""])
        .args(["--header", "Expect:", "--user-agent", "InetURL/1.0"])
        .args(["--write-out", "%{http_code}", "--data-binary", "@-"])
        .args(test_args)
        .arg(URL)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = curl.stdin.take().ok_or("curl has no input")?;
    stdin.write_all(&body).await?;
    drop(stdin);
    let done = curl.wait_with_output().await?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).trim().into());
    }
    let at = done.stdout.len().saturating_sub(3);
    let (answer, http) = done.stdout.split_at(at);
    if http != b"200" {
        return Err(format!("HTTP {}", String::from_utf8_lossy(http)).into());
    }
    ticket(answer)
}

/// `STATUS=0&MESSAGE=SUCCESS&REQUEST_STRING=<plist>`, or a status and a reason.
fn ticket(answer: &[u8]) -> Res<Vec<u8>> {
    let answer = std::str::from_utf8(answer)?;
    let plist = answer
        .strip_prefix("STATUS=0&MESSAGE=SUCCESS&REQUEST_STRING=")
        .ok_or_else(|| {
            let start: String = answer.chars().take(300).collect();
            format!("Apple said no: {start}")
        })?;
    let answer: Dictionary = plist::from_bytes(plist.as_bytes())?;
    if let Some(ticket) = answer.get("Cryptex1,Ticket").and_then(Value::as_data) {
        return Ok(ticket.to_vec());
    }
    Ok(extract_img4_ticket(&answer)?)
}
