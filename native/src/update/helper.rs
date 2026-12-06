//! The installer's second half: this binary started as `sportsline --apply-update PLAN` by the
//! app it belongs to, detached. The old (known-good) code runs it, from the old bundle, so a
//! broken new build can't break its own rollback.
//!
//! It waits for the app to quit, takes the install lock, checks the staged bundle again,
//! swaps it in (`swap.rs`), opens it and waits for its Rune ready receipt. If the new app
//! doesn't become ready, it's stopped and the old bundle is swapped back and reopened. Either
//! way a result file tells the next launch what happened (`Result`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::install::{Expect, check_bundle};
use super::{paths, swap};

/// The command-line flag `main` hands to [`run`].
pub const FLAG: &str = "--apply-update";
/// The plan, in the staging directory beside the bundle it describes.
pub const PLAN_FILE: &str = "plan.json";
/// How long the app may take to quit.
const QUIT_WAIT: Duration = Duration::from_secs(60);
/// How long the new app may take to become ready.
const READY_WAIT: Duration = Duration::from_secs(30);

/// What the app staged, for the helper.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// The app to wait for.
    pub pid: u32,
    /// The bundle to replace or create.
    pub live: PathBuf,
    /// The bundle the app ran from (reopened if nothing changes).
    pub running: PathBuf,
    /// The new bundle, checked, in `work`.
    pub staged: PathBuf,
    /// The staging directory, removed at the end.
    pub work: PathBuf,
    pub want: ExpectPlan,
    pub version: String,
    pub from_version: String,
    pub from_build: u64,
    /// The release notes, for the "Updated" sheet.
    #[serde(default)]
    pub notes: String,
}

/// [`Expect`], as the plan stores it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExpectPlan {
    pub id: String,
    pub executable: String,
    pub installed_build: u64,
    pub build: u64,
    pub requirement: Option<String>,
}

impl From<Expect> for ExpectPlan {
    fn from(e: Expect) -> Self {
        ExpectPlan { id: e.id, executable: e.executable, installed_build: e.installed_build, build: e.build, requirement: e.requirement }
    }
}

impl From<ExpectPlan> for Expect {
    fn from(e: ExpectPlan) -> Self {
        Expect { id: e.id, executable: e.executable, installed_build: e.installed_build, build: e.build, requirement: e.requirement }
    }
}

impl Plan {
    pub fn write(&self) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(self.work.join(PLAN_FILE), json).map_err(|e| format!("couldn't write the install plan: {e}"))
    }
}

/// What the last update did, for the next launch to tell the Viewer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub ok: bool,
    pub message: String,
    pub from_build: u64,
    pub to_build: u64,
    pub to_version: String,
    #[serde(default)]
    pub notes: String,
}

/// Run as the helper; the process's exit code.
pub fn run(plan_path: &Path) -> i32 {
    // Detached from the app: a hangup or a stray Ctrl-C must not stop it mid-swap.
    // SAFETY: setting signal dispositions to SIG_IGN.
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        libc::signal(libc::SIGINT, libc::SIG_IGN);
        libc::signal(libc::SIGTERM, libc::SIG_IGN);
    }
    let plan: Plan =
        match std::fs::read(plan_path).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())) {
            Ok(p) => p,
            Err(e) => {
                say(&format!("no plan at {}: {e}", plan_path.display()));
                return 2;
            }
        };
    // The plan must describe its own directory (nothing elsewhere gets removed).
    if plan_path.parent() != Some(plan.work.as_path()) || plan.staged.parent() != Some(plan.work.as_path()) {
        say("the plan doesn't match where it is");
        return 2;
    }
    let outcome = apply(&plan);
    say(&format!("{}: {}", if outcome.ok { "installed" } else { "not installed" }, outcome.message));
    write_outcome(&outcome);
    if outcome.ok { 0 } else { 1 }
}

fn say(msg: &str) {
    eprintln!("[{}] sportsline update: {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
}

fn apply(plan: &Plan) -> Outcome {
    let fail = |message: String| Outcome {
        ok: false,
        message,
        from_build: plan.from_build,
        to_build: plan.want.build,
        to_version: plan.version.clone(),
        notes: String::new(),
    };
    let deadline = Instant::now() + QUIT_WAIT;
    while alive(plan.pid) {
        if Instant::now() >= deadline {
            let _ = std::fs::remove_dir_all(&plan.work);
            return fail("Sportsline didn't quit, so the update wasn't installed".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let lock = match swap::lock(&plan.live) {
        Ok(l) => l,
        Err(e) => {
            reopen(&plan.running);
            return fail(format!("couldn't lock {}: {e}", plan.live.display()));
        }
    };
    let exe = plan.live.join("Contents/MacOS").join(&plan.want.executable);
    // Checked again under the lock: another install may have landed since it was staged.
    let mut want: Expect = plan.want.clone().into();
    if let Ok(now) = super::bundle::read_info(&plan.live) {
        want.installed_build = now.build;
    }
    // The signing identity comes from this binary's own bundle (the running, old app), not
    // from the plan: whoever could write a plan can't lower the bar.
    if let Some(own) = super::bundle::running_bundle()
        && let Ok(r) = super::bundle::designated_requirement(&own)
        && super::bundle::pins_identity(&r)
    {
        want.requirement = Some(r);
    }
    if let Err(e) = check_bundle(&plan.staged, &want) {
        let _ = std::fs::remove_dir_all(&plan.work);
        drop(lock);
        reopen(&plan.running);
        return fail(e);
    }
    if !running(&exe).is_empty()
        || (plan.running != plan.live && !running(&plan.running.join("Contents/MacOS").join(&plan.want.executable)).is_empty())
    {
        let _ = std::fs::remove_dir_all(&plan.work);
        return fail("Sportsline was opened again before the update could be installed; it will be offered again".into());
    }
    let mut s = swap::Swap::new(plan.staged.clone(), plan.live.clone());
    let result = swap::install(&mut s, |live| launch_ready(live, &plan.want.id, &exe), |_| stop(&exe));
    let out = match result {
        swap::Outcome::Installed => {
            let _ = std::fs::remove_dir_all(&plan.work);
            Outcome {
                ok: true,
                message: format!("Updated to Sportsline {} (build {}).", plan.version, plan.want.build),
                from_build: plan.from_build,
                to_build: plan.want.build,
                to_version: plan.version.clone(),
                notes: plan.notes.clone(),
            }
        }
        swap::Outcome::RolledBack(why) => {
            let _ = std::fs::remove_dir_all(&plan.work);
            reopen(if plan.live.exists() { &plan.live } else { &plan.running });
            fail(format!(
                "Sportsline {} (build {}) didn't start ({why}), so {} (build {}) was put back.",
                plan.version, plan.want.build, plan.from_version, plan.from_build
            ))
        }
        swap::Outcome::NotInstalled(why) => {
            let _ = std::fs::remove_dir_all(&plan.work);
            reopen(&plan.running);
            fail(why)
        }
        swap::Outcome::Broken { why, kept } => fail(format!("{why}. The previous version is kept at {}.", kept.display())),
    };
    drop(lock);
    out
}

fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

/// The PIDs running `exe` (by its path, as `ps` shows the command).
fn running(exe: &Path) -> Vec<u32> {
    let Ok(out) = Command::new("/bin/ps").args(["-axo", "pid=,command="]).output() else { return vec![] };
    let exe = exe.to_string_lossy();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (pid, cmd) = l.trim().split_once(' ')?;
            let cmd = cmd.trim_start();
            (cmd == exe || cmd.starts_with(&format!("{exe} "))).then(|| pid.parse().ok())?
        })
        .filter(|p| *p != std::process::id())
        .collect()
}

/// Open `app` and wait for a Rune ready receipt from a process running `exe`.
fn launch_ready(app: &Path, id: &str, exe: &Path) -> Result<(), String> {
    let root = paths::ready_root().ok_or("no home folder")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let dir = swap::work_dir(&root.join("launch")).map_err(|e| e.to_string())?;
    let result = (|| {
        let ok = Command::new("/usr/bin/open")
            .arg("-n")
            .arg("--env")
            .arg(format!("RUNE_READY_DIR={}", dir.display()))
            .arg(app)
            .status()
            .map_err(|e| format!("couldn't open it: {e}"))?;
        if !ok.success() {
            return Err("macOS wouldn't open it".to_string());
        }
        let started = Instant::now();
        let deadline = started + READY_WAIT;
        loop {
            let pids = running(exe);
            for &pid in &pids {
                if receipt_ready(&dir, id, pid) {
                    return Ok(());
                }
            }
            // Nothing running it a few seconds on: it quit (or crashed) as it started.
            if pids.is_empty() && started.elapsed() >= Duration::from_secs(4) {
                return Err("it quit as soon as it started".to_string());
            }
            if Instant::now() >= deadline {
                return Err(format!("it wasn't ready within {} seconds", READY_WAIT.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Rune's receipt `<dir>/<id>.<pid>` names that PID and bundle id.
pub fn receipt_ready(dir: &Path, id: &str, pid: u32) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join(format!("{id}.{pid}"))) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
    v.get("pid").and_then(|p| p.as_u64()) == Some(pid as u64) && v.get("bundle_id").and_then(|b| b.as_str()) == Some(id)
}

/// Stop a replacement that never became ready: asked, then made to.
fn stop(exe: &Path) {
    let pids = running(exe);
    for &p in &pids {
        // SAFETY: signalling a process we found running our own executable.
        unsafe { libc::kill(p as libc::pid_t, libc::SIGTERM) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while pids.iter().any(|&p| alive(p)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    for &p in &pids {
        if alive(p) {
            // SAFETY: as above.
            unsafe { libc::kill(p as libc::pid_t, libc::SIGKILL) };
        }
    }
    std::thread::sleep(Duration::from_millis(200));
}

fn reopen(app: &Path) {
    let _ = Command::new("/usr/bin/open").arg(app).status();
}

fn write_outcome(o: &Outcome) {
    let Some(path) = paths::outcome_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec(o) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// The last update's outcome, once: the file is removed as it's read.
pub fn take_outcome() -> Option<Outcome> {
    let path = paths::outcome_file()?;
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_slice(&bytes).ok()
}
