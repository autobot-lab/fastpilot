//! Reads a developer image from a local folder.

use crate::Res;
use idevice::tss::{select_build_identity, select_cryptex_build_identity};
use plist::{Dictionary, Value};
use sha2::{Digest, Sha256};
use std::{io::ErrorKind, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Personalized,
    Cryptex,
}

impl Kind {
    /// Names of the files in `Manifest`, in the order the phone gets them.
    fn parts(self) -> &'static [&'static str] {
        match self {
            Self::Personalized => &["PersonalizedDMG", "LoadableTrustCache"],
            Self::Cryptex => &[
                "Cryptex1,GenericDmg",
                "Cryptex1,GenericTrustCache",
                "Cryptex1,CryptexInfoPlist",
                "Cryptex1,GenericVolume",
            ],
        }
    }
}

pub struct Image {
    pub kind: Kind,
    /// The part of BuildManifest.plist for this phone.
    pub identity: Dictionary,
    pub files: Vec<Vec<u8>>,
    /// (name in the folder, SHA-256) of everything that was read.
    pub hashes: Vec<(String, String)>,
}

/// The kind the phone wants if the folder has it, else the other kind if the phone can take it.
pub fn load(dir: &Path, wants: Kind, takes_cryptex: bool, ids: &Dictionary) -> Res<Image> {
    const MANIFEST: &str = "BuildManifest.plist";
    let dir = &dir.canonicalize()?;
    let raw = read_inside(dir, MANIFEST)?.ok_or("no BuildManifest.plist in this folder")?;
    let manifest: Dictionary = plist::from_bytes(&raw)?;
    let other = match wants {
        Kind::Personalized => Kind::Cryptex,
        Kind::Cryptex => Kind::Personalized,
    };
    for kind in [wants, other] {
        if kind == Kind::Cryptex && !takes_cryptex {
            continue;
        }
        let identity = match kind {
            Kind::Personalized => {
                let (board, chip) = (id(ids, "BoardId")?, id(ids, "ChipID")?);
                select_build_identity(&manifest, board, chip, None)
            }
            Kind::Cryptex => select_cryptex_build_identity(&manifest),
        };
        let Ok(identity) = identity else { continue };
        let mut image = Image {
            kind,
            identity: identity.clone(),
            files: Vec::new(),
            hashes: vec![(MANIFEST.into(), sha256(&raw))],
        };
        for part in kind.parts() {
            let path = path_of(identity, part).ok_or(format!("{part} has no path"))?;
            // Republished folders name both kinds in the manifest but carry one of them.
            let Some(bytes) = read_inside(dir, path)? else {
                break;
            };
            image.hashes.push((path.into(), sha256(&bytes)));
            image.files.push(bytes);
        }
        if image.files.len() == kind.parts().len() {
            return Ok(image);
        }
    }
    Err("the folder has no complete image for this phone".into())
}

pub fn id(ids: &Dictionary, key: &str) -> Res<u64> {
    let value = ids.get(key).and_then(Value::as_unsigned_integer);
    Ok(value.ok_or(format!("the phone did not say its {key}"))?)
}

/// Apple writes numbers in BuildManifest.plist as "0x01" or as integers.
pub fn number(v: &Value) -> Option<u64> {
    v.as_unsigned_integer().or_else(|| {
        let text = v.as_string()?;
        u64::from_str_radix(text.strip_prefix("0x")?, 16).ok()
    })
}

fn path_of<'a>(identity: &'a Dictionary, part: &str) -> Option<&'a str> {
    let part = identity.get("Manifest")?.as_dictionary()?.get(part)?;
    let info = part.as_dictionary()?.get("Info")?.as_dictionary()?;
    info.get("Path")?.as_string()
}

/// None when the file is not there. An error when the path leads out of the folder.
fn read_inside(dir: &Path, name: &str) -> Res<Option<Vec<u8>>> {
    let path = match dir.join(name).canonicalize() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        path => path?,
    };
    if !path.starts_with(dir) || !path.is_file() {
        return Err(format!("{name} is not a file inside the image folder").into());
    }
    Ok(Some(std::fs::read(path)?))
}

fn sha256(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
