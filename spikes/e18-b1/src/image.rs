//! Reads a developer image from a folder.

use crate::Res;
use idevice::tss::select_build_identity;
use plist::{Dictionary, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Names of the files in `Manifest`, in the order the phone gets them.
const PARTS: [&str; 2] = ["PersonalizedDMG", "LoadableTrustCache"];

pub struct Image {
    /// The part of BuildManifest.plist for this phone.
    pub identity: Dictionary,
    pub files: Vec<Vec<u8>>,
    /// (name in the folder, SHA-256) of everything that was read.
    pub hashes: Vec<(String, String)>,
}

pub fn load(dir: &Path, ids: &Dictionary) -> Res<Image> {
    const MANIFEST: &str = "BuildManifest.plist";
    let dir = &dir.canonicalize()?;
    let raw = read_inside(dir, MANIFEST)?;
    let manifest: Dictionary = plist::from_bytes(&raw)?;
    let (board, chip) = (id(ids, "BoardId")?, id(ids, "ChipID")?);
    let identity = select_build_identity(&manifest, board, chip, None)
        .map_err(|_| "this Mac's developer image has no part for this phone's chip")?;
    let mut image = Image {
        identity: identity.clone(),
        files: Vec::new(),
        hashes: vec![(MANIFEST.into(), sha256(&raw))],
    };
    for part in PARTS {
        let path = path_of(identity, part).ok_or(format!("{part} has no path"))?;
        let bytes = read_inside(dir, path)?;
        image.hashes.push((path.into(), sha256(&bytes)));
        image.files.push(bytes);
    }
    Ok(image)
}

pub fn id(ids: &Dictionary, key: &str) -> Res<u64> {
    let value = ids.get(key).and_then(Value::as_unsigned_integer);
    Ok(value.ok_or(format!("the phone did not say its {key}"))?)
}

fn path_of<'a>(identity: &'a Dictionary, part: &str) -> Option<&'a str> {
    let part = identity.get("Manifest")?.as_dictionary()?.get(part)?;
    let info = part.as_dictionary()?.get("Info")?.as_dictionary()?;
    info.get("Path")?.as_string()
}

/// An error when the path leads out of the folder.
fn read_inside(dir: &Path, name: &str) -> Res<Vec<u8>> {
    let path = dir.join(name).canonicalize();
    let path = path.map_err(|e| format!("{name}: {e}"))?;
    if !path.starts_with(dir) || !path.is_file() {
        return Err(format!("{name} is not a file inside the image folder").into());
    }
    Ok(std::fs::read(path)?)
}

pub fn sha256(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
