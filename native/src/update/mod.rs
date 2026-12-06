//! In-app updates: Sportsline → Check for Updates…, and a check at launch and every 6 hours
//! (Settings › Updates turns that off). README "Updates" has how releases are made.
//!
//! The flow: read the channel's manifest from its fixed URL ([`manifest_url`]) → verify its
//! Ed25519 signature against the keys compiled into the app ([`sig::release_keys`]) → if its
//! build is newer, the sheet offers it (Install and Relaunch / Later / Skip This Version) →
//! download, checking size and SHA-256 against the signed manifest → unzip beside the app and
//! check the new bundle (identifier, build, code signature from the same identity) → the
//! helper, this binary run from the old bundle, swaps it in once the app quits, and puts the
//! old one back if the new one doesn't start.
//!
//! - `manifest`, `sig`: the manifest and its signature.
//! - `bundle`: Info.plist, code signature, writability.
//! - `install`: download, unzip, check, stage (the app's half, on a worker thread).
//! - `swap`: the lock, the atomic exchange and rollback (Rune's install protocol).
//! - `helper`: `--apply-update` (the other half, after the app quits).

pub mod bundle;
pub mod helper;
pub mod install;
pub mod manifest;
pub mod paths;
pub mod scenes;
pub mod sig;
pub mod swap;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::Tx;

use crate::app::State;
use crate::keys::Command;
pub use bundle::Info;
pub use manifest::Manifest;

/// The GitHub repository releases are published to (public: assets download without auth).
pub const REPO: &str = "blazewalker59/sportsline";
/// How often the automatic check runs.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// The launch check waits this long, so it never competes with signing in.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(5);
/// The largest manifest read.
const MAX_MANIFEST: u64 = 256 * 1024;

/// The keymap's commands (`keys::REGISTRY`, app menu, live everywhere).
pub const COMMANDS: &[Command] = &[Command {
    id: "app.check-for-updates",
    name: "Check for Updates…",
    keys: &[],
    run: |s, _| {
        s.check_for_updates(true);
        true
    },
}];

/// The channel's manifest: a rolling release (`mac-<channel>-latest`) whose `<channel>.json`
/// asset CI replaces with each build. Debug builds (or `--features dev`) take
/// `SPORTSLINE_UPDATE_URL` instead.
pub fn manifest_url(channel: &str) -> String {
    if cfg!(any(debug_assertions, feature = "dev"))
        && let Some(u) = std::env::var("SPORTSLINE_UPDATE_URL").ok().filter(|u| !u.is_empty())
    {
        return u;
    }
    format!("https://github.com/{REPO}/releases/download/mac-{channel}-latest/{channel}.json")
}

/// Plain HTTP only for a local test server, and only in debug/dev builds.
pub fn dev_http_ok(url: &str) -> bool {
    cfg!(any(debug_assertions, feature = "dev")) && (url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:"))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .redirects(5)
        .https_only(!cfg!(any(debug_assertions, feature = "dev")))
        .user_agent(&format!("Sportsline-Mac/{} (updater)", env!("CARGO_PKG_VERSION")))
        .build()
}

fn net_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => "no update has been published for this channel yet".into(),
        ureq::Error::Status(code, _) => format!("the update server answered {code}"),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Io => {
                "you're offline, or GitHub can't be reached. Try again when you're connected".into()
            }
            _ => format!("couldn't reach the update server ({t})"),
        },
    }
}

/// Read and verify the channel's manifest.
pub fn fetch_manifest(channel: &str, keys: &[sig::PublicKey]) -> Result<Manifest, String> {
    use std::io::Read;
    let resp = agent().get(&manifest_url(channel)).call().map_err(net_error)?;
    let mut body = vec![];
    resp.into_reader().take(MAX_MANIFEST).read_to_end(&mut body).map_err(|e| format!("couldn't read the update information: {e}"))?;
    Manifest::parse_verified(&body, channel, keys).map_err(|e| e.to_string())
}

/// Whether this copy can update itself, and what it is.
#[derive(Clone, Debug)]
pub enum Availability {
    Ready {
        bundle: PathBuf,
        info: Info,
        channel: String,
        keys: Vec<sig::PublicKey>,
    },
    /// Why not (shown when the Viewer checks).
    Unavailable(String),
}

impl Availability {
    /// This process's: a bundled app with a channel and a compiled-in key.
    pub fn detect() -> Availability {
        if cfg!(test) || rune::is_headless() {
            return Availability::Unavailable("Updates don't run in tests or headless tooling.".into());
        }
        let Some(bundle) = bundle::running_bundle() else {
            return Availability::Unavailable(
                "This is a development build (cargo run). Updates replace an installed Sportsline.app; build one with native/scripts/bundle.sh."
                    .into(),
            );
        };
        let info = match bundle::read_info(&bundle) {
            Ok(i) => i,
            Err(e) => return Availability::Unavailable(format!("This copy's Info.plist can't be read: {e}.")),
        };
        let Some(channel) = info.channel.clone() else {
            return Availability::Unavailable("This build has no update channel (it was built with UPDATE_CHANNEL=none).".into());
        };
        let keys = sig::release_keys();
        if keys.is_empty() {
            return Availability::Unavailable("This build has no update key, so it can't check that an update is genuine.".into());
        }
        Availability::Ready { bundle, info, channel, keys }
    }
}

/// The update sheet's states.
#[derive(Clone, Debug)]
pub enum Sheet {
    Checking,
    UpToDate,
    Available(Manifest),
    Downloading {
        m: Manifest,
        got: u64,
    },
    Installing(Manifest),
    Relaunching(Manifest),
    Failed {
        message: String,
        retry: Option<Manifest>,
    },
    /// The app's folder can't take the new version (`why`); `applications`: where it could go instead.
    CantInstall {
        m: Manifest,
        why: String,
        path: PathBuf,
        applications: Option<PathBuf>,
    },
    /// The update needs a newer macOS.
    TooOld {
        m: Manifest,
        have: String,
    },
    Unavailable(String),
    /// What the last update did (shown once, at the next launch).
    Done(helper::Outcome),
}

/// The updater's state on `State`.
pub struct Updater {
    pub avail: Availability,
    /// Settings › Updates › Check automatically (on unless turned off).
    pub auto: bool,
    pub last_checked: Option<i64>,
    pub last_error: Option<String>,
    pub skipped: Option<u64>,
    /// The newest build the last check found, if newer than this one.
    pub found: Option<Manifest>,
    pub sheet: Option<Sheet>,
    /// An automatic check found an update while another sheet was up: shown when it closes.
    pending: Option<Manifest>,
    checking: bool,
    /// When the next automatic check is due (wall clock: sleep counts).
    due: Option<SystemTime>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Updater {
    pub fn new() -> Updater {
        let p = crate::prefs::load();
        Updater {
            avail: Availability::Unavailable(String::new()),
            auto: p.updates_auto.unwrap_or(true),
            last_checked: p.updates_last_checked,
            last_error: None,
            skipped: p.updates_skipped_build,
            found: None,
            sheet: None,
            pending: None,
            checking: false,
            due: None,
            cancel: None,
        }
    }

    /// This copy's version and build, as Settings shows them.
    pub fn current(&self) -> (String, Option<u64>, Option<String>) {
        match &self.avail {
            Availability::Ready { info, channel, .. } => (info.version.clone(), Some(info.build), Some(channel.clone())),
            Availability::Unavailable(_) => (env!("CARGO_PKG_VERSION").to_string(), None, None),
        }
    }

    pub fn current_build(&self) -> u64 {
        match &self.avail {
            Availability::Ready { info, .. } => info.build,
            Availability::Unavailable(_) => 0,
        }
    }

    /// A download or install is under way (the sheet can't simply close).
    pub fn busy(&self) -> bool {
        matches!(self.sheet, Some(Sheet::Downloading { .. } | Sheet::Installing(_) | Sheet::Relaunching(_)))
    }
}

impl Default for Updater {
    fn default() -> Self {
        Updater::new()
    }
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "Sportsline 0.1.1 (build 130)".
pub fn describe(m: &Manifest) -> String {
    format!("Sportsline {} (build {})", m.version, m.build)
}

pub fn channel_name(c: &str) -> String {
    let mut s = c.to_string();
    if let Some(f) = s.get_mut(0..1) {
        f.make_ascii_uppercase();
    }
    s
}

impl State {
    /// Check now. `manual` (the menu, Settings): the sheet shows every outcome; automatic: only
    /// an update that isn't skipped, and failures go to Settings quietly.
    pub fn check_for_updates(&mut self, manual: bool) {
        let u = &mut self.update;
        if u.busy() {
            return; // the sheet already shows the install
        }
        let (channel, keys) = match &u.avail {
            Availability::Ready { channel, keys, .. } => (channel.clone(), keys.clone()),
            Availability::Unavailable(why) => {
                if manual {
                    u.sheet = Some(Sheet::Unavailable(why.clone()));
                }
                return;
            }
        };
        if manual {
            u.sheet = Some(Sheet::Checking);
        }
        if u.checking {
            return;
        }
        u.checking = true;
        std::thread::spawn(move || {
            let r = fetch_manifest(&channel, &keys);
            crate::backend::on_ui(move |s, _| s.update_checked(manual, r));
        });
    }

    /// A check's answer.
    pub fn update_checked(&mut self, manual: bool, r: Result<Manifest, String>) {
        let current = self.update.current_build();
        let sheet_free = !self.sheet_open() && !self.keys.overlay_open();
        let u = &mut self.update;
        u.checking = false;
        // A manual check the Viewer cancelled (or an automatic one) shows no Checking sheet.
        let asked = manual && matches!(u.sheet, Some(Sheet::Checking));
        let at = now_secs();
        u.last_checked = Some(at);
        crate::prefs::update(|p| p.updates_last_checked = Some(at));
        let m = match r {
            Ok(m) => m,
            Err(e) => {
                crate::log::warn("update", &e);
                u.last_error = Some(e.clone());
                if asked {
                    u.sheet = Some(Sheet::Failed { message: format!("Couldn't check for updates: {e}."), retry: None });
                }
                return;
            }
        };
        u.last_error = None;
        if !manifest::is_newer(m.build, current) {
            u.found = None;
            if asked {
                u.sheet = Some(Sheet::UpToDate);
            }
            return;
        }
        u.found = Some(m.clone());
        if !manual && u.skipped.is_some_and(|s| m.build <= s) {
            return;
        }
        if !manual && !asked && (!sheet_free || u.sheet.is_some()) {
            u.pending = Some(m);
            return;
        }
        if manual && !asked {
            return; // cancelled while checking
        }
        self.offer_update(m);
    }

    /// The sheet for `m`: Install, or why it can't.
    fn offer_update(&mut self, m: Manifest) {
        let have = bundle::macos_version().unwrap_or_default();
        self.update.sheet = Some(if !have.is_empty() && !manifest::version_at_least(&have, &m.minimum_system_version) {
            Sheet::TooOld { m, have }
        } else {
            Sheet::Available(m)
        });
    }

    /// Install and Relaunch.
    pub fn install_update(&mut self) {
        let Some(Sheet::Available(m) | Sheet::Failed { retry: Some(m), .. }) = self.update.sheet.clone() else { return };
        let (running, info) = match &self.update.avail {
            Availability::Ready { bundle, info, .. } => (bundle.clone(), info.clone()),
            Availability::Unavailable(why) => {
                self.update.sheet = Some(Sheet::Unavailable(why.clone()));
                return;
            }
        };
        if let Some(why) = bundle::not_writable(&running) {
            let apps = PathBuf::from("/Applications");
            let in_apps = running.parent() == Some(apps.as_path());
            let applications = (!in_apps && bundle::writable(&apps)).then(|| apps.join(running.file_name().unwrap_or_default()));
            self.update.sheet = Some(Sheet::CantInstall { m, why, path: running, applications });
            return;
        }
        let target = install::Target { live: running.clone(), running };
        self.start_install(m, target, info);
    }

    /// Install into /Applications instead (the app's own folder can't take it).
    pub fn install_update_in_applications(&mut self) {
        let Some(Sheet::CantInstall { m, applications: Some(live), path, .. }) = self.update.sheet.clone() else { return };
        let Availability::Ready { info, .. } = &self.update.avail else { return };
        let info = info.clone();
        self.start_install(m, install::Target { live, running: path }, info);
    }

    fn start_install(&mut self, m: Manifest, target: install::Target, info: Info) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.update.cancel = Some(cancel.clone());
        self.update.sheet = Some(Sheet::Downloading { m: m.clone(), got: 0 });
        std::thread::spawn(move || {
            let result = download_and_stage(&m, &target, &info, &cancel, |got| {
                let m = m.build;
                crate::backend::on_ui(move |s, _| {
                    if let Some(Sheet::Downloading { m: shown, got: at }) = &mut s.update.sheet
                        && shown.build == m
                    {
                        *at = got;
                    }
                });
            });
            crate::backend::on_ui(move |s, tx| s.update_staged(m, result, tx));
        });
    }

    /// The download and checks are done: hand over and quit, or say what failed.
    fn update_staged(&mut self, m: Manifest, r: Result<helper::Plan, String>, tx: &mut Tx) {
        self.update.cancel = None;
        match r {
            Ok(plan) => match install::hand_over(&plan) {
                Ok(()) => {
                    self.update.sheet = Some(Sheet::Relaunching(m));
                    tx.quit();
                }
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&plan.work);
                    self.update.sheet = Some(Sheet::Failed { message: format!("Couldn't install {}: {e}.", describe(&m)), retry: Some(m) });
                }
            },
            Err(e) if e == install::CANCELLED => {}
            Err(e) => {
                crate::log::warn("update", &e);
                self.update.sheet = Some(Sheet::Failed { message: format!("Couldn't install {}: {e}.", describe(&m)), retry: Some(m) });
            }
        }
    }

    /// Later (or Esc): close the sheet; a download stops.
    pub fn update_later(&mut self) {
        if matches!(self.update.sheet, Some(Sheet::Installing(_) | Sheet::Relaunching(_))) {
            return; // a moment from done; nothing to stop safely
        }
        if let Some(c) = self.update.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.update.sheet = None;
    }

    /// Skip This Version: automatic checks stay quiet about this build (a manual one still offers it).
    pub fn skip_update(&mut self) {
        let Some(Sheet::Available(m)) = &self.update.sheet else { return };
        let b = m.build;
        self.update.skipped = Some(b);
        crate::prefs::update(|p| p.updates_skipped_build = Some(b));
        self.update.sheet = None;
    }

    /// Settings › Updates › Check automatically.
    pub fn set_update_auto(&mut self, on: bool) {
        self.update.auto = on;
        crate::prefs::update(|p| p.updates_auto = Some(on));
        self.update.due = on.then(|| SystemTime::now() + FIRST_CHECK_AFTER);
    }

    /// Esc / ⌘W with the update sheet up. Whether it was.
    pub fn dismiss_update(&mut self) -> bool {
        if self.update.sheet.is_none() {
            return false;
        }
        self.update_later();
        true
    }
}

/// The worker's whole job: download into the cache, then stage beside the target.
fn download_and_stage(
    m: &Manifest,
    target: &install::Target,
    current: &Info,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<helper::Plan, String> {
    let root = paths::download_dir().ok_or("no home folder")?;
    let dir = root.join(m.build.to_string());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let zip = dir.join("Sportsline.zip");
    let result = (|| {
        install::download(m, &zip, cancel, |got, _| progress(got))?;
        if cancel.load(Ordering::Relaxed) {
            return Err(install::CANCELLED.to_string());
        }
        crate::backend::on_ui({
            let m = m.clone();
            move |s, _| {
                if matches!(s.update.sheet, Some(Sheet::Downloading { .. })) {
                    s.update.sheet = Some(Sheet::Installing(m));
                }
            }
        });
        let requirement = bundle::designated_requirement(&target.running).ok().filter(|r| bundle::pins_identity(r));
        install::stage(&zip, m, target, current, requirement)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// At launch, in the app: what this copy is, the last update's outcome, and the first check.
pub fn setup(s: &mut State) {
    s.update.avail = Availability::detect();
    if let Some(o) = helper::take_outcome() {
        let me = s.update.current_build();
        // Only about this copy: the build it went to, or (failed) the one it stayed on.
        if (o.ok && o.to_build == me) || (!o.ok && o.from_build == me) {
            s.update.sheet = Some(Sheet::Done(o));
        }
    }
    if matches!(s.update.avail, Availability::Ready { .. }) && s.update.auto {
        s.update.due = Some(SystemTime::now() + FIRST_CHECK_AFTER);
    }
}

/// The updater's share of the app's poll: the automatic check when due, and an update found
/// behind another sheet once that closes.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    if !s.sheet_open()
        && !s.keys.overlay_open()
        && let Some(m) = s.update.pending.take()
    {
        s.offer_update(m);
        changed = true;
    }
    let Some(due) = s.update.due else { return changed };
    if !s.update.auto {
        s.update.due = None;
        return changed;
    }
    let now = SystemTime::now();
    match due.duration_since(now) {
        Ok(left) if !left.is_zero() => tx.wake_after(left.min(Duration::from_secs(15 * 60))),
        _ => {
            s.update.due = Some(now + CHECK_EVERY);
            s.check_for_updates(false);
            tx.wake_after(Duration::from_secs(15 * 60));
            changed = true;
        }
    }
    changed
}

/// `main`'s `--apply-update PLAN`: run the helper and exit with its code.
pub fn run_helper(plan: &Path) -> i32 {
    helper::run(plan)
}
