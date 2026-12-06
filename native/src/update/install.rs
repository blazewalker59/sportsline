//! The app's half of installing an update, on a worker thread: download the zip (hashing as it
//! comes), check it against the signed manifest, unzip it beside the app, check the new bundle,
//! then hand over to the helper (`helper.rs`, this same binary started with
//! `--apply-update`), which waits for the app to quit, swaps the bundles and relaunches.
//!
//! Nothing outside the staging directory changes until every check has passed, and a failure
//! at any step removes what was staged.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::bundle::{self, Info};
use super::manifest::{self, Manifest};
use super::{helper, paths, sig, swap};

/// What the new bundle must be to replace `current`.
#[derive(Clone, Debug)]
pub struct Expect {
    pub id: String,
    pub executable: String,
    /// The build at the install target now (the running app's, or the one in /Applications).
    pub installed_build: u64,
    /// The manifest's build: the bundle's Info.plist must say the same.
    pub build: u64,
    /// The running app's designated requirement when it pins a signing identity: the new
    /// bundle must meet it. `None` (an ad-hoc signed app): any intact signature.
    pub requirement: Option<String>,
}

/// The new bundle at `app` is the one expected: same identifier and executable, the signed
/// build (and newer than what's installed), an intact signature from the same identity.
pub fn check_bundle(app: &Path, want: &Expect) -> Result<Info, String> {
    let info = bundle::read_info(app)?;
    if info.id != want.id {
        return Err(format!("the download is a different app ({}, not {})", info.id, want.id));
    }
    if info.executable != want.executable {
        return Err(format!("the download's executable is {}, not {}", info.executable, want.executable));
    }
    if info.build != want.build {
        return Err(format!("the download is build {}, but build {} was signed", info.build, want.build));
    }
    if !manifest::is_newer(info.build, want.installed_build) {
        return Err(format!("the download (build {}) isn't newer than the installed build {}", info.build, want.installed_build));
    }
    let exe = app.join("Contents/MacOS").join(&info.executable);
    let executable = exe.symlink_metadata().is_ok_and(|m| {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    });
    if !executable {
        return Err("the download has no app inside".into());
    }
    bundle::verify_signature(app, want.requirement.as_deref())?;
    Ok(info)
}

/// Download `m.url` to `dest`, checking size and SHA-256 against the (verified) manifest.
/// `progress(received, total)` runs as it goes; `cancel` stops it.
pub fn download(m: &Manifest, dest: &Path, cancel: &AtomicBool, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let agent = super::agent();
    let resp = agent.get(&m.url).call().map_err(super::net_error)?;
    if let Some(len) = resp.header("Content-Length").and_then(|l| l.parse::<u64>().ok())
        && len != m.size
    {
        return Err(format!("the download is {} bytes, but {} were signed", len, m.size));
    }
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).open(dest).map_err(|e| format!("couldn't save the download: {e}"))?;
    let mut reader = resp.into_reader().take(m.size + 1);
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 256 * 1024];
    let mut got = 0u64;
    let mut shown = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > m.size {
            return Err("the download is bigger than what was signed".into());
        }
        ctx.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| format!("couldn't save the download: {e}"))?;
        if shown.elapsed() >= Duration::from_millis(100) {
            progress(got, m.size);
            shown = Instant::now();
        }
    }
    file.sync_all().map_err(|e| format!("couldn't save the download: {e}"))?;
    progress(got, m.size);
    if got != m.size {
        return Err(format!("the download ended early ({got} of {} bytes)", m.size));
    }
    if sig::hex(ctx.finish().as_ref()) != m.sha256 {
        return Err("the download doesn't match what was signed (SHA-256)".into());
    }
    Ok(())
}

pub const CANCELLED: &str = "cancelled";

/// A zip already on disk matches the (verified) manifest: size and SHA-256.
pub fn verify_file(m: &Manifest, zip: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let (sha, size) = sig::sha256_reader(f).map_err(|e| e.to_string())?;
    if size != m.size {
        return Err(format!("the download is {size} bytes, but {} were signed", m.size));
    }
    if sha != m.sha256 {
        return Err("the download doesn't match what was signed (SHA-256)".into());
    }
    Ok(())
}

/// Unzip `zip` (already verified) into `into` with `ditto`, the way it was zipped. The
/// archive must hold exactly one `<name>.app`; that's returned.
pub fn unzip(zip: &Path, into: &Path, name: &str) -> Result<PathBuf, String> {
    let out = Command::new("/usr/bin/ditto")
        .args(["-x", "-k", "--noqtn", "--"])
        .arg(zip)
        .arg(into)
        .output()
        .map_err(|e| format!("couldn't run ditto: {e}"))?;
    if !out.status.success() {
        return Err(format!("couldn't unzip the update: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let entries: Vec<String> = std::fs::read_dir(into)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n != helper::PLAN_FILE)
        .collect();
    if entries != [name.to_string()] {
        return Err(format!("the update should hold only {name}, not {entries:?}"));
    }
    let app = into.join(name);
    if !app.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(format!("{name} in the update isn't a bundle"));
    }
    Ok(app)
}

/// Where an update goes.
#[derive(Clone, Debug)]
pub struct Target {
    /// The bundle to replace (or create).
    pub live: PathBuf,
    /// The running app's bundle.
    pub running: PathBuf,
}

/// Everything after the download, under the install lock: unzip beside the target, check the
/// bundle, write the helper's plan. Returns the plan; on failure the staging directory is gone.
pub fn stage(zip: &Path, m: &Manifest, target: &Target, current: &Info, requirement: Option<String>) -> Result<helper::Plan, String> {
    let name = target.live.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("bad install path")?;
    let parent = target.live.parent().ok_or("bad install path")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("couldn't make {}: {e}", parent.display()))?;
    let _lock = swap::lock(&target.live).map_err(|e| format!("couldn't lock {}: {e}", parent.display()))?;
    let work = swap::work_dir(&target.live).map_err(|e| format!("couldn't stage the update in {}: {e}", parent.display()))?;
    let staged = (|| {
        let app = unzip(zip, &work, &name)?;
        let installed_build =
            if target.live == target.running { current.build } else { bundle::read_info(&target.live).map(|i| i.build).unwrap_or(0) };
        let want = Expect { id: current.id.clone(), executable: current.executable.clone(), installed_build, build: m.build, requirement };
        let info = check_bundle(&app, &want)?;
        let plan = helper::Plan {
            pid: std::process::id(),
            live: target.live.clone(),
            running: target.running.clone(),
            staged: app,
            work: work.clone(),
            want: want.into(),
            version: info.version,
            from_version: current.version.clone(),
            from_build: current.build,
            notes: m.notes.clone(),
        };
        plan.write()?;
        Ok(plan)
    })();
    if staged.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    staged
}

/// Start the helper from the running binary, detached, to finish once this app quits.
pub fn hand_over(plan: &helper::Plan) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let log = paths::log_file();
    let out = log.as_ref().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
    let err = out.as_ref().and_then(|f| f.try_clone().ok());
    let mut cmd = Command::new(exe);
    cmd.arg(helper::FLAG).arg(plan.work.join(helper::PLAN_FILE)).stdin(Stdio::null());
    cmd.stdout(out.map(Stdio::from).unwrap_or_else(Stdio::null));
    cmd.stderr(err.map(Stdio::from).unwrap_or_else(Stdio::null));
    // Its own process group: it outlives the app and takes no signal meant for it.
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    cmd.env_remove("RUNE_READY_DIR");
    cmd.spawn().map(|_| ()).map_err(|e| format!("couldn't start the installer: {e}"))
}
