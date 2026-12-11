//! The updater's pieces on their own: the manifest and its signature, version order, the
//! download's checks (against a local HTTP server), the new bundle's checks (fake bundles,
//! really signed ad hoc), unzip, and the swap with its rollback, all in temp directories.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use super::install::{self, Expect};
use super::manifest::{self, Invalid, Manifest};
use super::sig::{self, PublicKey, SecretKey};
use super::{helper, swap};

fn key(n: u8) -> SecretKey {
    SecretKey::from_seed(&[n; 32]).expect("key")
}

/// A signed manifest for `zip` bytes.
fn signed(k: &SecretKey, zip: &[u8], build: u64) -> Manifest {
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        channel: "beta".into(),
        version: "0.1.0".into(),
        build,
        url: "https://github.com/blazewalker59/sportsline/releases/download/mac-beta-7/Sportsline-0.1.0-7.zip".into(),
        size: zip.len() as u64,
        sha256: sig::sha256_hex(zip),
        signature: String::new(),
        notes: "- Faster Timeline\n- Fix a crash".into(),
        minimum_system_version: "13.0".into(),
        published_at: "2026-12-05T12:00:00Z".into(),
    };
    m.signature = sig::encode_b64(&k.sign(m.signed_message().as_bytes()));
    m
}

// ------------------------------------------------------------------ Manifest

#[test]
fn a_manifest_round_trips_and_parses() {
    let k = key(1);
    let m = signed(&k, b"zip bytes", 7);
    let json = serde_json::to_vec(&m).unwrap();
    let back = Manifest::parse_verified(&json, "beta", &[k.public()]).expect("parses and verifies");
    assert_eq!(back, m);
    assert_eq!(back.size_label(), "1 KB");
}

#[test]
fn a_manifest_from_ci_reads_with_unknown_fields_and_camel_case() {
    let json = r#"{"schema":1,"channel":"stable","version":"1.2.0","build":42,
        "url":"https://example.com/a.zip","size":25000000,"sha256":"0000000000000000000000000000000000000000000000000000000000000000",
        "signature":"AA==","notes":"","minimumSystemVersion":"13.0","publishedAt":"2026-12-05T00:00:00Z","extra":true}"#;
    let m = Manifest::parse(json.as_bytes()).expect("parses");
    assert_eq!((m.channel.as_str(), m.build, m.size_label().as_str()), ("stable", 42, "25 MB"));
    assert_eq!(m.minimum_system_version, "13.0");
}

#[test]
fn bad_manifests_say_what_is_wrong() {
    let k = key(1);
    let good = signed(&k, b"zip", 7);
    let with = |f: &dyn Fn(&mut Manifest)| {
        let mut m = good.clone();
        f(&mut m);
        Manifest::parse(&serde_json::to_vec(&m).unwrap())
    };
    assert_eq!(with(&|m| m.schema = 2), Err(Invalid::Schema(2)));
    assert_eq!(with(&|m| m.url = "http://example.com/a.zip".into()), Err(Invalid::Field("url")));
    assert_eq!(with(&|m| m.sha256 = "ABC".into()), Err(Invalid::Field("sha256")));
    assert_eq!(with(&|m| m.build = 0), Err(Invalid::Field("build")));
    assert_eq!(with(&|m| m.size = manifest::MAX_SIZE + 1), Err(Invalid::Field("size")));
    assert_eq!(with(&|m| m.version = "1.0\nchannel=stable".into()), Err(Invalid::Field("version")));
    assert_eq!(with(&|m| m.channel = "Beta".into()), Err(Invalid::Field("channel")));
    assert_eq!(with(&|m| m.minimum_system_version = "thirteen".into()), Err(Invalid::Field("minimumSystemVersion")));
    assert!(matches!(Manifest::parse(b"not json"), Err(Invalid::Json(_))));
    assert!(matches!(Manifest::parse(br#"{"schema":1}"#), Err(Invalid::Json(_))));
    // A newer schema says so even when the rest doesn't fit.
    assert_eq!(Manifest::parse(br#"{"schema":9,"whatever":1}"#), Err(Invalid::Schema(9)));
}

#[test]
fn versions_and_builds_compare() {
    assert!(manifest::is_newer(8, 7));
    assert!(!manifest::is_newer(7, 7));
    assert!(!manifest::is_newer(6, 7));
    assert!(manifest::is_newer(1, 0), "a local build (0) takes any release");
    assert!(manifest::version_at_least("14.2.1", "13.0"));
    assert!(manifest::version_at_least("13", "13.0.0"));
    assert!(manifest::version_at_least("13.0.1", "13.0"));
    assert!(!manifest::version_at_least("12.7.6", "13.0"));
    assert!(manifest::version_at_least("26.0", "13.0"));
    assert!(!manifest::version_at_least("13.10", "13.11"));
    assert!(manifest::version_at_least("13.10", "13.9"), "numeric, not lexical");
    assert!(!manifest::version_at_least("abc", "13.0"));
    assert_eq!(manifest::parse_version("1.2.3"), Some(vec![1, 2, 3]));
    assert_eq!(manifest::parse_version("1..3"), None);
}

/// Manifests as CI writes them, from small pools: every field the signature covers varies.
fn manifests() -> tear_pbt::Gen<Manifest> {
    use tear_pbt::prelude::*;
    r#gen::tuple((
        r#gen::constant_from(["beta", "stable"]),
        r#gen::constant_from(["0.1.0", "1.2.3", "10.0"]),
        r#gen::u64_range(1..=1_000),
        r#gen::u64_range(1..=manifest::MAX_SIZE),
        r#gen::bytes_len(0..=8),
        r#gen::string_of(r#gen::constant_from(['a', ' ', '-', '\n', 'é']), 0..=12),
        r#gen::constant_from(["13.0", "14.2.1", "26"]),
    ))
    .map(|(channel, version, build, size, zip, notes, min)| {
        let mut m = Manifest {
            schema: manifest::SCHEMA,
            channel: channel.into(),
            version: version.into(),
            build,
            url: format!("https://github.com/blazewalker59/sportsline/releases/download/mac-{channel}-{build}/Sportsline.zip"),
            size,
            sha256: sig::sha256_hex(&zip),
            signature: String::new(),
            notes,
            minimum_system_version: min.into(),
            published_at: "2026-12-05T12:00:00Z".into(),
        };
        m.signature = sig::encode_b64(&key(1).sign(m.signed_message().as_bytes()));
        m
    })
}

#[tear_pbt::test]
fn any_signed_manifest_round_trips_and_verifies() {
    use tear_pbt::prelude::*;
    property(manifests(), |cx, m| {
        cx.collect(if m.notes.is_empty() { "no notes" } else { "notes" });
        let json = serde_json::to_vec(&m).unwrap();
        prop_assert_eq!(Manifest::parse(&json), Ok(m.clone()), "parse(serialize(m)) == m");
        prop_assert_eq!(Manifest::parse_verified(&json, &m.channel, &[key(1).public()]), Ok(m.clone()), "verifies");
    })
    .check();
}

#[tear_pbt::test]
fn changing_any_signed_byte_breaks_the_signature() {
    use tear_pbt::prelude::*;
    property((manifests(), r#gen::usize_range(0..=400), r#gen::u8_range(1..=255)), |cx, (m, at, mask)| {
        let signature = sig::decode_b64(&m.signature).unwrap();
        let mut message = m.signed_message().into_bytes();
        let i = at % message.len();
        cx.collect(if i < 21 { "tag" } else { "fields" });
        message[i] ^= mask;
        prop_assert!(!sig::verify_any(&[key(1).public()], &message, &signature), "flipped byte {i} still verifies");
        // The zip's hash, changed by one hex digit, as a tampered manifest would carry it.
        let mut tampered = m.clone();
        let j = at % 64;
        let digit = tampered.sha256.as_bytes()[j];
        let other = if digit == b'0' { "1" } else { "0" };
        tampered.sha256.replace_range(j..=j, other);
        prop_assert_eq!(tampered.verify_signature(&[key(1).public()]), Err(Invalid::Signature), "zip hash digit {j}");
        // Any one signed field, changed to another valid value.
        let mut changed = m.clone();
        let field = match at % 7 {
            0 => {
                changed.channel = if m.channel == "beta" { "stable" } else { "beta" }.into();
                "channel"
            }
            1 => {
                changed.version.push_str(".1");
                "version"
            }
            2 => {
                changed.build += 1;
                "build"
            }
            3 => {
                changed.size = if m.size > 1 { m.size - 1 } else { 2 };
                "size"
            }
            4 => {
                changed.notes.push('!');
                "notes"
            }
            5 => {
                changed.minimum_system_version = if m.minimum_system_version == "26" { "13.0" } else { "26" }.into();
                "minimumSystemVersion"
            }
            _ => {
                changed.sha256 = sig::sha256_hex(changed.sha256.as_bytes());
                "sha256"
            }
        };
        cx.collect(field);
        prop_assert_eq!(changed.verify_signature(&[key(1).public()]), Err(Invalid::Signature), "changed {field} still verifies");
    })
    .check();
}

#[tear_pbt::test]
fn versions_order_totally_and_builds_by_number() {
    use tear_pbt::prelude::*;
    let version = r#gen::vec(r#gen::u8_range(0..=3), 1..=4).map(|parts| parts.iter().map(u8::to_string).collect::<Vec<_>>().join("."));
    property((version.clone(), version.clone(), version, r#gen::u64_range(0..=5), r#gen::u64_range(0..=5)), |cx, (a, b, c, x, y)| {
        let ge = manifest::version_at_least;
        cx.collect(if ge(&a, &b) && ge(&b, &a) { "equal" } else { "ordered" });
        prop_assert!(ge(&a, &a), "reflexive: {a}");
        prop_assert!(ge(&a, &b) || ge(&b, &a), "total: {a} vs {b}");
        if ge(&a, &b) && ge(&b, &c) {
            prop_assert!(ge(&a, &c), "transitive: {a} >= {b} >= {c}");
        }
        prop_assert_eq!(manifest::is_newer(x, y), x > y, "is_newer({x}, {y})");
    })
    .check();
}

// ------------------------------------------------------------------ Signatures

#[test]
fn a_good_signature_verifies() {
    let k = key(3);
    let m = signed(&k, b"the zip", 9);
    assert_eq!(m.verify_signature(&[k.public()]), Ok(()));
}

#[test]
fn another_key_is_rejected() {
    let m = signed(&key(3), b"the zip", 9);
    assert_eq!(m.verify_signature(&[key(4).public()]), Err(Invalid::Signature));
    let json = serde_json::to_vec(&m).unwrap();
    assert_eq!(Manifest::parse_verified(&json, "beta", &[key(4).public()]), Err(Invalid::Signature));
}

#[test]
fn every_signed_field_is_covered() {
    let k = key(3);
    let good = signed(&k, b"the zip", 9);
    type Tamper = Box<dyn Fn(&mut Manifest)>;
    let tampered: Vec<(&str, Tamper)> = vec![
        ("build", Box::new(|m| m.build = 10)),
        ("version", Box::new(|m| m.version = "9.9.9".into())),
        ("channel", Box::new(|m| m.channel = "stable".into())),
        ("size", Box::new(|m| m.size += 1)),
        ("sha256", Box::new(|m| m.sha256 = sig::sha256_hex(b"another zip"))),
        ("notes", Box::new(|m| m.notes.push_str("\n- Enter your password at evil.example"))),
        ("minimum macOS", Box::new(|m| m.minimum_system_version = "99.0".into())),
        ("signature", Box::new(|m| m.signature = sig::encode_b64(&[0u8; 64]))),
        ("signature encoding", Box::new(|m| m.signature = "%%%".into())),
    ];
    for (what, f) in tampered {
        let mut m = good.clone();
        f(&mut m);
        assert_eq!(m.verify_signature(&[k.public()]), Err(Invalid::Signature), "changing {what} breaks the signature");
    }
    // The URL isn't signed: a wrong one fails the zip's hash instead.
    let mut m = good.clone();
    m.url = "https://elsewhere.example/x.zip".into();
    assert_eq!(m.verify_signature(&[k.public()]), Ok(()));
}

#[test]
fn during_a_rotation_either_listed_key_verifies() {
    let (old, new) = (key(3), key(8));
    let keys = [old.public(), new.public()];
    assert_eq!(signed(&old, b"zip", 9).verify_signature(&keys), Ok(()));
    assert_eq!(signed(&new, b"zip", 9).verify_signature(&keys), Ok(()));
    assert_eq!(signed(&key(9), b"zip", 9).verify_signature(&keys), Err(Invalid::Signature));
    assert_eq!(signed(&old, b"zip", 9).verify_signature(&[]), Err(Invalid::Signature), "no keys, no update");
    let file = format!("# old\n{}\n# new\n{}\n", old.public().to_b64(), new.public().to_b64());
    assert_eq!(PublicKey::parse_all(&file), Ok(keys.to_vec()));
    assert!(PublicKey::parse_all("# x\nnot-a-key\n").is_err());
}

#[test]
fn a_manifest_for_another_channel_is_rejected() {
    let k = key(3);
    let m = signed(&k, b"zip", 9);
    let json = serde_json::to_vec(&m).unwrap();
    assert_eq!(
        Manifest::parse_verified(&json, "stable", &[k.public()]),
        Err(Invalid::Channel { want: "stable".into(), got: "beta".into() })
    );
}

#[test]
fn keys_parse_from_pub_files_and_round_trip() {
    let k = key(5);
    let text = format!("# comment\n\n{}\n", k.public().to_b64());
    assert_eq!(PublicKey::parse(&text), Some(k.public()));
    assert_eq!(PublicKey::parse("# nothing here\n"), None);
    assert_eq!(PublicKey::parse("c2hvcnQ="), None, "not 32 bytes");
    let seed = sig::encode_b64(&[5u8; 32]);
    assert_eq!(SecretKey::parse(&seed).map(|s| s.public()), Some(k.public()));
    let (g, seed) = SecretKey::generate().unwrap();
    assert_eq!(SecretKey::from_seed(&seed).unwrap().public(), g.public());
}

#[test]
fn the_committed_key_file_parses_or_is_the_placeholder() {
    let text = include_str!("../../update-key.pub");
    let has_key = text.lines().any(|l| !l.trim().is_empty() && !l.starts_with('#'));
    assert!(PublicKey::parse_all(text).is_ok(), "every key line in update-key.pub parses");
    assert_eq!(!sig::release_keys().is_empty(), has_key, "update-key.pub holds keys or only comments");
}

// ------------------------------------------------------------------ Zips

#[test]
fn a_zip_on_disk_is_checked_against_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    std::fs::write(&zip, b"genuine zip bytes").unwrap();
    let k = key(6);
    let m = signed(&k, b"genuine zip bytes", 3);
    assert_eq!(install::verify_file(&m, &zip), Ok(()));
    std::fs::write(&zip, b"genuine zip bytez").unwrap();
    assert!(install::verify_file(&m, &zip).unwrap_err().contains("SHA-256"), "same size, other bytes");
    std::fs::write(&zip, b"genuine zip bytes!").unwrap();
    assert!(install::verify_file(&m, &zip).unwrap_err().contains("bytes"), "other size");
}

/// Serve `body` once over HTTP on 127.0.0.1, with `length` as Content-Length.
fn serve(body: Vec<u8>, length: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut c, _)) = l.accept() {
            let mut req = [0u8; 4096];
            let _ = c.read(&mut req);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
            let _ = c.write_all(head.as_bytes());
            let _ = c.write_all(&body);
        }
    });
    format!("http://127.0.0.1:{port}/Sportsline.zip")
}

fn download(m: &Manifest) -> Result<Vec<u8>, String> {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("Sportsline.zip");
    let mut last = (0, 0);
    install::download(m, &dest, &AtomicBool::new(false), |got, total| last = (got, total))?;
    assert_eq!(last, (m.size, m.size), "progress reaches the end");
    Ok(std::fs::read(dest).unwrap())
}

#[test]
fn a_download_that_matches_is_kept() {
    let body = vec![7u8; 300_000];
    let mut m = signed(&key(1), &body, 5);
    m.url = serve(body.clone(), body.len());
    assert_eq!(download(&m).expect("downloads"), body);
}

#[test]
fn a_tampered_download_is_refused() {
    let body = vec![7u8; 50_000];
    let mut m = signed(&key(1), &body, 5);
    let mut evil = body.clone();
    evil[100] ^= 1;
    m.url = serve(evil.clone(), evil.len());
    assert!(download(&m).unwrap_err().contains("SHA-256"));
}

#[test]
fn a_download_of_the_wrong_size_is_refused() {
    let body = vec![7u8; 5_000];
    let mut m = signed(&key(1), &body, 5);
    let longer = vec![7u8; 6_000];
    m.url = serve(longer.clone(), longer.len());
    assert!(download(&m).unwrap_err().contains("bytes"), "Content-Length disagrees");
}

#[test]
fn a_cancelled_download_stops() {
    let body = vec![1u8; 10_000];
    let mut m = signed(&key(1), &body, 5);
    m.url = serve(body.clone(), body.len());
    let dir = tempfile::tempdir().unwrap();
    let r = install::download(&m, &dir.path().join("z"), &AtomicBool::new(true), |_, _| {});
    assert_eq!(r, Err(install::CANCELLED.to_string()));
}

#[test]
fn an_unreachable_server_says_offline() {
    // A port nothing listens on.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut m = signed(&key(1), b"x", 5);
    m.url = format!("http://127.0.0.1:{port}/x.zip");
    let dir = tempfile::tempdir().unwrap();
    let e = install::download(&m, &dir.path().join("z"), &AtomicBool::new(false), |_, _| {}).unwrap_err();
    assert!(e.contains("offline"), "{e}");
}

// ------------------------------------------------------------------ Bundles

const ID: &str = "dev.sportsline.mac";

/// A bundle that passes for Sportsline: Info.plist, a real (copied) executable, ad-hoc signed.
fn fake_app(dir: &Path, id: &str, build: u64) -> PathBuf {
    let app = dir.join("Sportsline.app");
    let macos = app.join("Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::copy("/usr/bin/true", macos.join("sportsline")).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleExecutable</key><string>sportsline</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>{build}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>SportslineUpdateChannel</key><string>beta</string>
</dict></plist>"#
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    let ok = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--identifier", id]).arg(&app).output().unwrap();
    assert!(ok.status.success(), "codesign: {}", String::from_utf8_lossy(&ok.stderr));
    app
}

fn expect(build: u64, installed: u64) -> Expect {
    Expect { id: ID.into(), executable: "sportsline".into(), installed_build: installed, build, requirement: None }
}

#[test]
fn info_plists_and_bundle_paths_read() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), ID, 12);
    let info = super::bundle::read_info(&app).unwrap();
    assert_eq!((info.id.as_str(), info.build, info.channel.as_deref(), info.version.as_str()), (ID, 12, Some("beta"), "0.1.0"));
    assert_eq!(super::bundle::bundle_of(&app.join("Contents/MacOS/sportsline")).as_deref(), Some(app.as_path()));
    assert_eq!(super::bundle::bundle_of(Path::new("/Users/x/native/target/debug/sportsline")), None, "cargo run has no bundle");
    assert!(super::bundle::read_info(dir.path()).is_err());
}

#[test]
fn the_expected_bundle_passes_its_checks() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), ID, 12);
    assert_eq!(install::check_bundle(&app, &expect(12, 11)).map(|i| i.build), Ok(12));
}

#[test]
fn a_bundle_that_is_not_the_one_signed_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), ID, 12);
    assert!(install::check_bundle(&app, &expect(13, 11)).unwrap_err().contains("build 13 was signed"));
    assert!(install::check_bundle(&app, &expect(12, 12)).unwrap_err().contains("isn't newer"));
    assert!(install::check_bundle(&app, &expect(12, 20)).unwrap_err().contains("isn't newer"), "no downgrades");
    let other = tempfile::tempdir().unwrap();
    let evil = fake_app(other.path(), "com.example.other", 12);
    assert!(install::check_bundle(&evil, &expect(12, 11)).unwrap_err().contains("different app"));
}

#[test]
fn a_bundle_changed_after_signing_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), ID, 12);
    std::fs::OpenOptions::new().append(true).open(app.join("Contents/MacOS/sportsline")).unwrap().write_all(b"x").unwrap();
    assert!(install::check_bundle(&app, &expect(12, 11)).unwrap_err().contains("code signature"));
}

#[test]
fn a_bundle_signed_by_another_identity_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), ID, 12);
    let other = tempfile::tempdir().unwrap();
    let running = fake_app(other.path(), ID, 11);
    // Ad hoc, the running app's requirement is its own cdhash: no other build meets it.
    let req = super::bundle::designated_requirement(&running).unwrap();
    assert!(req.contains("cdhash") && !super::bundle::pins_identity(&req), "{req}");
    let mut want = expect(12, 11);
    want.requirement = Some(req);
    assert!(install::check_bundle(&app, &want).unwrap_err().contains("same developer"));
    // A requirement naming a certificate pins the identity.
    assert!(super::bundle::pins_identity(r#"identifier "dev.sportsline.mac" and certificate root = H"0123""#));
}

#[test]
fn a_release_zip_unzips_to_one_checked_bundle() {
    let src = tempfile::tempdir().unwrap();
    let app = fake_app(src.path(), ID, 30);
    let zip = src.path().join("Sportsline.zip");
    let st = Command::new("/usr/bin/ditto").args(["-c", "-k", "--keepParent"]).arg(&app).arg(&zip).status().unwrap();
    assert!(st.success());
    let into = tempfile::tempdir().unwrap();
    let out = install::unzip(&zip, into.path(), "Sportsline.app").expect("unzips");
    assert_eq!(install::check_bundle(&out, &expect(30, 29)).map(|i| i.build), Ok(30), "the signature survives the zip");
    // An archive holding something else is refused.
    let into2 = tempfile::tempdir().unwrap();
    assert!(install::unzip(&zip, into2.path(), "Other.app").unwrap_err().contains("only Other.app"));
}

#[test]
fn rune_ready_receipts_are_matched_by_pid_and_bundle_id() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(format!("{ID}.42")), r#"{"pid":42,"bundle_id":"dev.sportsline.mac","ready_ms":300}"#).unwrap();
    assert!(helper::receipt_ready(dir.path(), ID, 42));
    assert!(!helper::receipt_ready(dir.path(), ID, 43));
    assert!(!helper::receipt_ready(dir.path(), "com.example.other", 42));
    std::fs::write(dir.path().join(format!("{ID}.44")), r#"{"pid":45,"bundle_id":"dev.sportsline.mac"}"#).unwrap();
    assert!(!helper::receipt_ready(dir.path(), ID, 44), "the receipt must name its own pid");
}

// ------------------------------------------------------------------ Swap and rollback

/// A stand-in bundle: a directory with a marker file.
fn marker_app(path: &Path, marker: &str) {
    std::fs::create_dir_all(path.join("Contents")).unwrap();
    std::fs::write(path.join("Contents/marker"), marker).unwrap();
}

fn marker(path: &Path) -> String {
    std::fs::read_to_string(path.join("Contents/marker")).unwrap_or_default()
}

#[test]
fn work_dirs_are_unique_siblings_and_the_lock_file_stays() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("Sportsline.app");
    let a = swap::work_dir(&live).unwrap();
    let b = swap::work_dir(&live).unwrap();
    assert_ne!(a, b);
    assert_eq!(a.parent(), Some(dir.path()));
    assert!(a.file_name().unwrap().to_string_lossy().starts_with(".Sportsline.app.install-"));
    {
        let _l = swap::lock(&live).unwrap();
        assert!(swap::lock_path(&live).exists());
    }
    assert!(swap::lock_path(&live).exists(), "the lock file is never unlinked");
    let _again = swap::lock(&live).expect("released when dropped");
}

#[test]
fn a_new_bundle_that_starts_replaces_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("Sportsline.app");
    marker_app(&live, "old");
    let work = swap::work_dir(&live).unwrap();
    let staged = work.join("Sportsline.app");
    marker_app(&staged, "new");
    let mut s = swap::Swap::new(staged.clone(), live.clone());
    let mut launched = None;
    let out = swap::install(
        &mut s,
        |p| {
            launched = Some(marker(p));
            Ok(())
        },
        |_| panic!("not stopped"),
    );
    assert_eq!(out, swap::Outcome::Installed);
    assert_eq!(launched.as_deref(), Some("new"), "the new bundle was live when launched");
    assert_eq!(marker(&live), "new");
    assert_eq!(marker(&staged), "old", "the old bundle waits at the staging path until cleanup");
}

#[test]
fn a_new_bundle_that_fails_to_start_is_rolled_back() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("Sportsline.app");
    marker_app(&live, "old");
    let work = swap::work_dir(&live).unwrap();
    let staged = work.join("Sportsline.app");
    marker_app(&staged, "new");
    let mut s = swap::Swap::new(staged.clone(), live.clone());
    let mut stopped = false;
    let out = swap::install(&mut s, |_| Err("it wasn't ready within 30 seconds".into()), |p| stopped = marker(p) == "new");
    assert_eq!(out, swap::Outcome::RolledBack("it wasn't ready within 30 seconds".into()));
    assert!(stopped, "the new app was stopped while it was live");
    assert_eq!(marker(&live), "old", "the old bundle is back");
    assert_eq!(marker(&staged), "new");
}

#[test]
fn a_first_install_that_fails_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("Applications/Sportsline.app");
    std::fs::create_dir_all(live.parent().unwrap()).unwrap();
    let work = swap::work_dir(&live).unwrap();
    let staged = work.join("Sportsline.app");
    marker_app(&staged, "new");
    let mut s = swap::Swap::new(staged.clone(), live.clone());
    assert!(!s.had_live);
    let out = swap::install(&mut s, |_| Err("no".into()), |_| {});
    assert!(matches!(out, swap::Outcome::RolledBack(_)));
    assert!(!live.exists());
    assert_eq!(marker(&staged), "new");
    // And one that starts stays.
    let mut s = swap::Swap::new(staged.clone(), live.clone());
    assert_eq!(swap::install(&mut s, |_| Ok(()), |_| {}), swap::Outcome::Installed);
    assert_eq!(marker(&live), "new");
}

#[test]
fn a_swap_that_cannot_happen_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("Sportsline.app");
    marker_app(&live, "old");
    let mut s = swap::Swap::new(dir.path().join("missing/Sportsline.app"), live.clone());
    let out = swap::install(&mut s, |_| panic!("not launched"), |_| {});
    assert!(matches!(out, swap::Outcome::NotInstalled(_)));
    assert_eq!(marker(&live), "old");
}

// ------------------------------------------------------------------ The flow on State

fn state() -> crate::app::State {
    crate::app::State::demo(crate::config::Config { base: "https://sportsline.dev".into(), token: None, dev: Default::default() })
}

#[test]
fn checks_offer_newer_builds_and_respect_skip() {
    use super::{Availability, Sheet};
    let mut s = state();
    let info =
        super::Info { id: ID.into(), executable: "sportsline".into(), version: "0.1.0".into(), build: 10, channel: Some("beta".into()) };
    s.update.avail =
        Availability::Ready { bundle: "/Applications/Sportsline.app".into(), info, channel: "beta".into(), keys: vec![key(1).public()] };
    // Manual, up to date.
    s.update.sheet = Some(Sheet::Checking);
    s.update_checked(true, Ok(signed(&key(1), b"z", 10)));
    assert!(matches!(s.update.sheet, Some(Sheet::UpToDate)));
    // Manual, newer.
    s.update.sheet = Some(Sheet::Checking);
    s.update_checked(true, Ok(signed(&key(1), b"z", 11)));
    assert!(matches!(&s.update.sheet, Some(Sheet::Available(m)) if m.build == 11));
    s.skip_update();
    assert_eq!((s.update.skipped, s.update.sheet.is_none()), (Some(11), true));
    // Automatic: the skipped build stays quiet, a newer one shows.
    s.update_checked(false, Ok(signed(&key(1), b"z", 11)));
    assert!(s.update.sheet.is_none());
    assert_eq!(s.update.found.as_ref().map(|m| m.build), Some(11), "Settings still lists it");
    s.update_checked(false, Ok(signed(&key(1), b"z", 12)));
    assert!(matches!(&s.update.sheet, Some(Sheet::Available(m)) if m.build == 12));
    // Automatic failures are quiet; manual ones show.
    s.update.sheet = None;
    s.update_checked(false, Err("you're offline".into()));
    assert!(s.update.sheet.is_none());
    assert_eq!(s.update.last_error.as_deref(), Some("you're offline"));
    s.update.sheet = Some(Sheet::Checking);
    s.update_checked(true, Err("you're offline".into()));
    assert!(matches!(&s.update.sheet, Some(Sheet::Failed { message, retry: None }) if message.contains("offline")));
    // Cancelled while checking: nothing pops up.
    s.update.sheet = None;
    s.update_checked(true, Ok(signed(&key(1), b"z", 13)));
    assert!(s.update.sheet.is_none());
}

#[test]
fn an_automatic_find_waits_for_the_open_sheet() {
    use super::{Availability, Sheet};
    let mut s = state();
    let info =
        super::Info { id: ID.into(), executable: "sportsline".into(), version: "0.1.0".into(), build: 10, channel: Some("beta".into()) };
    s.update.avail =
        Availability::Ready { bundle: "/Applications/Sportsline.app".into(), info, channel: "beta".into(), keys: vec![key(1).public()] };
    s.keys.palette = true;
    s.update_checked(false, Ok(signed(&key(1), b"z", 11)));
    assert!(s.update.sheet.is_none(), "not over Quick Jump");
    s.keys.palette = false;
    let mut rt = crate::app::build().headless_runtime((800.0, 600.0), rune::Env::new(true, 1.0));
    rt.update(move |st, tx| {
        *st = s;
        super::poll(st, tx);
        assert!(matches!(&st.update.sheet, Some(Sheet::Available(m)) if m.build == 11), "shown once it closed");
    });
}

#[test]
fn a_copy_that_cannot_update_says_why() {
    use super::Sheet;
    let mut s = state();
    // Tests run unbundled: like `cargo run`.
    s.update.avail = super::Availability::detect();
    s.check_for_updates(true);
    assert!(matches!(&s.update.sheet, Some(Sheet::Unavailable(_))));
}
