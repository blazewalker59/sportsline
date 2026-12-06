//! `sportsline-update`: the update key pair, and signing and checking a release (README
//! "Updates"). The same manifest and signature code the app verifies with.
//!
//! ```text
//! sportsline-update keygen --secret .secrets/update-key --public update-key.pub [--force]
//! sportsline-update public --secret .secrets/update-key
//! NATIVE_UPDATE_KEY=… sportsline-update sign --zip Z --channel beta --version 0.1.0 --build 42 \
//!     --url https://… --notes-file notes.txt --min-system 13.0 --out beta.json
//! sportsline-update verify --manifest beta.json --zip Z [--channel beta] [--public update-key.pub]
//! ```
//!
//! The private key is read from `NATIVE_UPDATE_KEY` (CI) or `--secret FILE`, never from the
//! command line, and never printed.

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

use sportsline::update::manifest::{self, Manifest};
use sportsline::update::sig::{self, PublicKey, SecretKey};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("usage: sportsline-update keygen|public|sign|verify …");
        return ExitCode::from(2);
    };
    let opts = match parse(rest) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("sportsline-update: {e}");
            return ExitCode::from(2);
        }
    };
    let r = match cmd.as_str() {
        "keygen" => keygen(&opts),
        "public" => secret(&opts).map(|k| println!("{}", k.public().to_b64())),
        "sign" => sign(&opts),
        "verify" => verify(&opts),
        other => Err(format!("unknown command {other}")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sportsline-update: {e}");
            ExitCode::FAILURE
        }
    }
}

type Opts = HashMap<String, String>;

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let name = a.strip_prefix("--").ok_or_else(|| format!("unexpected {a}"))?;
        if name == "force" || name == "any-key" {
            o.insert(name.into(), String::new());
            continue;
        }
        let v = it.next().ok_or_else(|| format!("--{name} needs a value"))?;
        o.insert(name.into(), v.clone());
    }
    Ok(o)
}

fn need<'a>(o: &'a Opts, name: &str) -> Result<&'a str, String> {
    o.get(name).map(String::as_str).ok_or_else(|| format!("--{name} is required"))
}

/// The private key: `NATIVE_UPDATE_KEY`, else `--secret FILE`.
fn secret(o: &Opts) -> Result<SecretKey, String> {
    let text = match std::env::var("NATIVE_UPDATE_KEY").ok().filter(|k| !k.trim().is_empty()) {
        Some(k) => k,
        None => {
            let path = need(o, "secret").map_err(|_| "set NATIVE_UPDATE_KEY or pass --secret FILE".to_string())?;
            std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?
        }
    };
    SecretKey::parse(text.trim()).ok_or_else(|| "the private key isn't a base64 32-byte Ed25519 seed".into())
}

/// A new key pair. With `--force` (rotating), the old private key is kept as `<secret>.old` and
/// the new public key is added to the public file beside the old one, so copies already
/// installed keep accepting updates signed with either until the old line is removed.
fn keygen(o: &Opts) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let secret_path = Path::new(need(o, "secret")?);
    let public_path = Path::new(need(o, "public")?);
    if secret_path.exists() {
        if !o.contains_key("force") {
            return Err(format!("{} exists; --force rotates it (README \"Updates\", rotating)", secret_path.display()));
        }
        let old = secret_path.with_extension("old");
        std::fs::rename(secret_path, &old).map_err(|e| format!("{}: {e}", old.display()))?;
        println!("kept the old private key as {}", old.display());
    }
    let (key, seed) = SecretKey::generate()?;
    if let Some(dir) = secret_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(secret_path)
        .map_err(|e| format!("{}: {e}", secret_path.display()))?;
    writeln!(f, "{}", sig::encode_b64(&seed)).map_err(|e| e.to_string())?;
    let public = key.public().to_b64();
    let existing = std::fs::read_to_string(public_path).unwrap_or_default();
    let old_keys = PublicKey::parse_all(&existing).unwrap_or_default();
    let today = chrono::Local::now().format("%Y-%m-%d");
    let text = if old_keys.is_empty() {
        format!(
            "# Sportsline's update signing keys (Ed25519 public keys, base64, one per line), compiled into\n# the app: an update signed with any of them is accepted. The private half is\n# native/.secrets/update-key (scripts/make-update-key.sh).\n# added {today}\n{public}\n"
        )
    } else {
        format!(
            "{}\n# added {today} (rotation: remove the older key once every copy has a build with this one)\n{public}\n",
            existing.trim_end()
        )
    };
    std::fs::write(public_path, text).map_err(|e| format!("{}: {e}", public_path.display()))?;
    println!("private key: {} (keep it secret; never commit it)", secret_path.display());
    println!("public key:  {public} (added to {}; commit it)", public_path.display());
    Ok(())
}

fn sign(o: &Opts) -> Result<(), String> {
    let key = secret(o)?;
    // A signature the app would reject is worse than none: check against the compiled-in keys.
    let keys = sig::release_keys();
    if keys.is_empty() && !o.contains_key("any-key") {
        return Err("update-key.pub has no key; run scripts/make-update-key.sh and commit update-key.pub".into());
    }
    if !keys.is_empty() && !keys.contains(&key.public()) && !o.contains_key("any-key") {
        return Err("the private key isn't one listed in update-key.pub; the app would reject this update".into());
    }
    let zip = need(o, "zip")?;
    let (sha256, size) = sig::sha256_reader(std::fs::File::open(zip).map_err(|e| format!("{zip}: {e}"))?).map_err(|e| e.to_string())?;
    let notes = match o.get("notes-file") {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?.trim().to_string(),
        None => String::new(),
    };
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        channel: need(o, "channel")?.into(),
        version: need(o, "version")?.into(),
        build: need(o, "build")?.parse().map_err(|_| "--build must be a number")?,
        url: need(o, "url")?.into(),
        size,
        sha256,
        signature: String::new(),
        notes,
        minimum_system_version: need(o, "min-system")?.into(),
        published_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    m.check().map_err(|e| e.to_string())?;
    m.signature = sig::encode_b64(&key.sign(m.signed_message().as_bytes()));
    m.verify_signature(&[key.public()]).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
    let out = need(o, "out")?;
    std::fs::write(out, json + "\n").map_err(|e| format!("{out}: {e}"))?;
    println!("signed {zip} ({size} bytes, sha256 {}) as {} build {} → {out}", m.sha256, m.channel, m.build);
    Ok(())
}

fn verify(o: &Opts) -> Result<(), String> {
    let keys = match o.get("public") {
        Some(p) => PublicKey::parse_all(&std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?)?,
        None => sig::release_keys(),
    };
    if keys.is_empty() {
        return Err("no public key (update-key.pub is empty, or --public has none)".into());
    }
    let path = need(o, "manifest")?;
    let json = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let m = match o.get("channel") {
        Some(c) => Manifest::parse_verified(&json, c, &keys),
        None => Manifest::parse(&json).and_then(|m| m.verify_signature(&keys).map(|_| m)),
    }
    .map_err(|e| e.to_string())?;
    if let Some(zip) = o.get("zip") {
        sportsline::update::install::verify_file(&m, Path::new(zip)).map_err(|e| format!("{zip}: {e}"))?;
    }
    println!("ok: {} {} build {} (signature good for update-key.pub)", m.channel, m.version, m.build);
    Ok(())
}
