//! Ed25519 and SHA-256 for updates (ring, already in the tree through rustls).
//!
//! The release key is a 32-byte Ed25519 seed, base64, kept in `native/.secrets/update-key`
//! (gitignored) and in the `NATIVE_UPDATE_KEY` secret. Its public half is
//! `native/update-key.pub`, committed and compiled into the app ([`release_keys`]): an update
//! verifies only against a key listed there, so whoever can publish a GitHub Release still
//! can't ship code without the private key. The file may list two keys while one replaces
//! the other (README "Updates", rotating).

use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};

/// `native/update-key.pub`, as committed: one base64 line (lines starting with `#` are comments).
const RELEASE_KEY_FILE: &str = include_str!("../../update-key.pub");

pub fn decode_b64(s: &str) -> Option<Vec<u8>> {
    STANDARD.decode(s.trim()).ok()
}

pub fn encode_b64(b: &[u8]) -> String {
    STANDARD.encode(b)
}

/// Lowercase hex SHA-256.
pub fn sha256_hex(data: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, data).as_ref())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of everything `r` yields, and how many bytes that was.
pub fn sha256_reader(mut r: impl Read) -> std::io::Result<(String, u64)> {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let got = r.read(&mut buf)?;
        if got == 0 {
            break;
        }
        ctx.update(&buf[..got]);
        n += got as u64;
    }
    Ok((hex(ctx.finish().as_ref()), n))
}

/// An Ed25519 public key.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey([u8; 32]);

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PublicKey({})", self.to_b64())
    }
}

impl PublicKey {
    /// From base64 (or a `.pub` file's text: its first key; `#` comments and blank lines skipped).
    pub fn parse(text: &str) -> Option<PublicKey> {
        Self::parse_all(text).ok()?.into_iter().next()
    }

    /// Every key in a `.pub` file's text, one per line; an unreadable line is an error.
    pub fn parse_all(text: &str) -> Result<Vec<PublicKey>, String> {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let bytes: [u8; 32] =
                    decode_b64(l).and_then(|b| b.try_into().ok()).ok_or_else(|| format!("not an Ed25519 public key: {l}"))?;
                Ok(PublicKey(bytes))
            })
            .collect()
    }

    pub fn to_b64(&self) -> String {
        encode_b64(&self.0)
    }

    pub fn verify(&self, message: &[u8], signature: &[u8]) -> bool {
        signature.len() == 64 && UnparsedPublicKey::new(&ED25519, &self.0).verify(message, signature).is_ok()
    }
}

/// The keys an update may be signed with, compiled in; empty until `update-key.pub` holds one
/// (then the updater says updates aren't set up for this build). A malformed file compiles to
/// no keys (and fails the test `the_committed_key_file_parses_or_is_the_placeholder`).
pub fn release_keys() -> Vec<PublicKey> {
    PublicKey::parse_all(RELEASE_KEY_FILE).unwrap_or_default()
}

/// Whether `signature` over `message` is good for any of `keys`.
pub fn verify_any(keys: &[PublicKey], message: &[u8], signature: &[u8]) -> bool {
    keys.iter().any(|k| k.verify(message, signature))
}

/// An Ed25519 private key (the release tool's and tests'; the app never holds one).
pub struct SecretKey(Ed25519KeyPair);

impl SecretKey {
    /// From the 32-byte seed, base64 (the secret's and `.secrets/update-key`'s format).
    pub fn parse(text: &str) -> Option<SecretKey> {
        let seed: [u8; 32] = decode_b64(text)?.try_into().ok()?;
        Self::from_seed(&seed)
    }

    pub fn from_seed(seed: &[u8; 32]) -> Option<SecretKey> {
        Ed25519KeyPair::from_seed_unchecked(seed).ok().map(SecretKey)
    }

    /// A new key from the system's randomness, and its seed (to store).
    pub fn generate() -> Result<(SecretKey, [u8; 32]), String> {
        let mut seed = [0u8; 32];
        getrandom::getrandom(&mut seed).map_err(|e| e.to_string())?;
        let key = Self::from_seed(&seed).ok_or("couldn't make a key")?;
        Ok((key, seed))
    }

    pub fn public(&self) -> PublicKey {
        let mut b = [0u8; 32];
        b.copy_from_slice(self.0.public_key().as_ref());
        PublicKey(b)
    }

    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.0.sign(message).as_ref().to_vec()
    }
}
