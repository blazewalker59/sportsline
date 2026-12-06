//! A channel's manifest (`beta.json`, `stable.json`): what the newest build is, where its zip
//! is, and the Ed25519 signature that vouches for both. CI writes it (`sportsline-update sign`);
//! the app reads it from the channel's fixed URL and trusts nothing in it until
//! [`Manifest::verify_signature`] passes against a key compiled into the app.
//!
//! The signature covers [`Manifest::signed_message`]: the channel, version, build, size,
//! minimum macOS, the zip's SHA-256 and the notes' SHA-256, as fixed lines. The zip itself is
//! then checked against `sha256` as it downloads, so one signature binds the archive and
//! everything the sheet shows about it. The URL and publish date aren't signed: a wrong URL
//! only fails the hash check.

use serde::{Deserialize, Serialize};

use super::sig;

/// The manifest format this build reads; a newer one is ignored (the app asks to be updated by
/// hand, never misreads it).
pub const SCHEMA: u32 = 1;
/// The domain-separation tag at the head of every signed message.
const TAG: &str = "sportsline-update-v1";
/// The largest zip an update may be (the app is a few tens of MB).
pub const MAX_SIZE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    pub channel: String,
    /// `CFBundleShortVersionString` (Cargo.toml's version), for people.
    pub version: String,
    /// `CFBundleVersion`: what "newer" means. Only grows (CI's run number).
    pub build: u64,
    pub url: String,
    /// The zip's size in bytes.
    pub size: u64,
    /// The zip's SHA-256, lowercase hex.
    pub sha256: String,
    /// Ed25519 over [`Manifest::signed_message`], base64.
    pub signature: String,
    /// What changed (commit subjects since the channel's last release), plain text.
    #[serde(default)]
    pub notes: String,
    pub minimum_system_version: String,
    /// RFC 3339.
    #[serde(default)]
    pub published_at: String,
}

/// Why a manifest can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invalid {
    Json(String),
    Schema(u32),
    Field(&'static str),
    Channel { want: String, got: String },
    Signature,
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Invalid::Json(e) => write!(f, "the update information couldn't be read ({e})"),
            Invalid::Schema(n) => write!(f, "the update information is in a newer format ({n}); download the latest Sportsline by hand"),
            Invalid::Field(name) => write!(f, "the update information has a bad {name}"),
            Invalid::Channel { want, got } => write!(f, "the update is for the {got} channel, not {want}"),
            Invalid::Signature => write!(f, "the update's signature doesn't match Sportsline's key"),
        }
    }
}

/// One line of the signed message: no newlines or control characters, not empty.
fn line_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control)
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Manifest {
    /// Parse and check the shape (not the signature: see [`Manifest::verify_signature`]).
    pub fn parse(json: &[u8]) -> Result<Manifest, Invalid> {
        // The schema first, so a newer format says so rather than failing on a field.
        #[derive(Deserialize)]
        struct Head {
            schema: u32,
        }
        let head: Head = serde_json::from_slice(json).map_err(|e| Invalid::Json(e.to_string()))?;
        if head.schema != SCHEMA {
            return Err(Invalid::Schema(head.schema));
        }
        let m: Manifest = serde_json::from_slice(json).map_err(|e| Invalid::Json(e.to_string()))?;
        m.check()?;
        Ok(m)
    }

    /// Every field the app relies on is well-formed.
    pub fn check(&self) -> Result<(), Invalid> {
        if !line_ok(&self.channel) || !self.channel.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err(Invalid::Field("channel"));
        }
        if !line_ok(&self.version) {
            return Err(Invalid::Field("version"));
        }
        if self.build == 0 {
            return Err(Invalid::Field("build"));
        }
        if !(self.url.starts_with("https://") || super::dev_http_ok(&self.url)) || !line_ok(&self.url) {
            return Err(Invalid::Field("url"));
        }
        if self.size == 0 || self.size > MAX_SIZE {
            return Err(Invalid::Field("size"));
        }
        if !is_hex64(&self.sha256) {
            return Err(Invalid::Field("sha256"));
        }
        if !line_ok(&self.minimum_system_version) || parse_version(&self.minimum_system_version).is_none() {
            return Err(Invalid::Field("minimumSystemVersion"));
        }
        if self.notes.len() > 64 * 1024 {
            return Err(Invalid::Field("notes"));
        }
        Ok(())
    }

    /// The exact bytes the signature covers.
    pub fn signed_message(&self) -> String {
        format!(
            "{TAG}\nchannel={}\nversion={}\nbuild={}\nsize={}\nsha256={}\nminimumSystemVersion={}\nnotes-sha256={}\n",
            self.channel,
            self.version,
            self.build,
            self.size,
            self.sha256,
            self.minimum_system_version,
            sig::sha256_hex(self.notes.as_bytes()),
        )
    }

    /// The signature is good for one of `keys` (the release keys).
    pub fn verify_signature(&self, keys: &[sig::PublicKey]) -> Result<(), Invalid> {
        self.check()?;
        let ok = sig::decode_b64(&self.signature).is_some_and(|s| sig::verify_any(keys, self.signed_message().as_bytes(), &s));
        if ok { Ok(()) } else { Err(Invalid::Signature) }
    }

    /// Parse, check it's for `channel`, and verify its signature: the one call the app makes.
    pub fn parse_verified(json: &[u8], channel: &str, keys: &[sig::PublicKey]) -> Result<Manifest, Invalid> {
        let m = Manifest::parse(json)?;
        m.verify_signature(keys)?;
        if m.channel != channel {
            return Err(Invalid::Channel { want: channel.into(), got: m.channel });
        }
        Ok(m)
    }

    /// The zip's size as the sheet shows it ("24.3 MB").
    pub fn size_label(&self) -> String {
        size_label(self.size)
    }
}

pub fn size_label(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else if mb >= 0.1 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

/// A dotted version ("13.0", "14.2.1") as numbers; `None` if it isn't one.
pub fn parse_version(v: &str) -> Option<Vec<u64>> {
    let parts: Option<Vec<u64>> = v.trim().split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

/// `have` is at least `need` ("14.2" ≥ "13.0"; "13" = "13.0.0"). Unreadable: false.
pub fn version_at_least(have: &str, need: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(have), parse_version(need)) else { return false };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a >= b
}

/// Whether `candidate` is newer than `current`: builds only grow, so the build decides.
pub fn is_newer(candidate: u64, current: u64) -> bool {
    candidate > current
}
