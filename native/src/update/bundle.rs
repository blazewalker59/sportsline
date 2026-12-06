//! App bundles: which one is running, what its Info.plist says, whether its code signature
//! holds, and whether its folder can take a new one. System tools by absolute path
//! (`/usr/bin/plutil`, `/usr/bin/codesign`), never through `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// What the updater needs from a bundle's Info.plist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub executable: String,
    /// `CFBundleShortVersionString`.
    pub version: String,
    /// `CFBundleVersion`, as a number (0 if missing or not a number: older than any release).
    pub build: u64,
    /// `SportslineUpdateChannel` (`beta`, `stable`); absent or `none`: no updates.
    pub channel: Option<String>,
}

/// The bundle `exe` runs from (`…/Sportsline.app` for `…/Sportsline.app/Contents/MacOS/x`), if any.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let is_app = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"));
    is_app.then(|| app.to_path_buf())
}

/// The running app's bundle, if it runs from one (not `cargo run`).
pub fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Through symlinks to where the bundle really is.
    let exe = exe.canonicalize().unwrap_or(exe);
    bundle_of(&exe)
}

/// Read `app`'s Info.plist (XML or binary) through `plutil`.
pub fn read_info(app: &Path) -> Result<Info, String> {
    let plist = app.join("Contents/Info.plist");
    let out = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"])
        .arg(&plist)
        .output()
        .map_err(|e| format!("couldn't run plutil: {e}"))?;
    if !out.status.success() {
        return Err(format!("{} isn't a readable Info.plist", plist.display()));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("Info.plist: {e}"))?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(Info {
        id: s("CFBundleIdentifier").ok_or("Info.plist has no CFBundleIdentifier")?,
        executable: s("CFBundleExecutable").ok_or("Info.plist has no CFBundleExecutable")?,
        version: s("CFBundleShortVersionString").unwrap_or_default(),
        build: s("CFBundleVersion").and_then(|b| b.trim().parse().ok()).unwrap_or(0),
        channel: s("SportslineUpdateChannel").filter(|c| !c.is_empty() && c != "none"),
    })
}

/// The designated requirement `app` is signed with (`codesign -d -r-`).
pub fn designated_requirement(app: &Path) -> Result<String, String> {
    let out =
        Command::new("/usr/bin/codesign").args(["-d", "-r-", "--"]).arg(app).output().map_err(|e| format!("couldn't run codesign: {e}"))?;
    // Printed on stdout ("designated => …"), older systems on stderr.
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // An ad-hoc signature's requirement is implicit, printed as a comment ("# designated => cdhash …").
    text.lines()
        .find_map(|l| l.trim().trim_start_matches("# ").strip_prefix("designated => "))
        .map(|r| r.trim().to_string())
        .ok_or_else(|| format!("{} has no designated requirement (not signed?)", app.display()))
}

/// A requirement that names a certificate, so another build signed by the same identity meets
/// it. An ad-hoc signature's requirement is its own `cdhash`, which no other build meets.
pub fn pins_identity(requirement: &str) -> bool {
    requirement.contains("certificate") && !requirement.contains("cdhash")
}

/// `app`'s signature is intact (`codesign --verify --strict`), and when `requirement` is given,
/// it meets it (the running app's: the same signing identity).
pub fn verify_signature(app: &Path, requirement: Option<&str>) -> Result<(), String> {
    let mut cmd = Command::new("/usr/bin/codesign");
    cmd.args(["--verify", "--strict", "--deep"]);
    if let Some(r) = requirement {
        cmd.arg(format!("-R={r}"));
    }
    let out = cmd.arg("--").arg(app).output().map_err(|e| format!("couldn't run codesign: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if requirement.is_some() {
        format!("the new version isn't signed by the same developer as this one ({why})")
    } else {
        format!("the new version's code signature is broken ({why})")
    })
}

/// Why `app` can't be replaced where it is, if it can't.
pub fn not_writable(app: &Path) -> Option<String> {
    let s = app.to_string_lossy();
    if s.contains("/AppTranslocation/") {
        return Some("macOS is running Sportsline from a temporary, read-only copy (it was opened from Downloads or a disk image)".into());
    }
    if s.starts_with("/Volumes/") && !writable(app.parent()?) {
        return Some("Sportsline is running from a disk image".into());
    }
    let parent = app.parent()?;
    if !writable(parent) || !writable(app) {
        return Some(format!("you can't change {}", parent.display()));
    }
    None
}

pub fn writable(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return false };
    // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// This Mac's macOS version ("14.5").
pub fn macos_version() -> Option<String> {
    let mut buf = [0u8; 64];
    let mut len = buf.len();
    let name = c"kern.osproductversion";
    // SAFETY: `buf`/`len` describe a writable buffer; the name is NUL-terminated.
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if r != 0 || len == 0 {
        return None;
    }
    let s = std::str::from_utf8(&buf[..len]).ok()?;
    Some(s.trim_end_matches('\0').trim().to_string())
}
