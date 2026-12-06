//! Putting a new bundle in place of the old one, Rune's install protocol (scripts/vendor,
//! Rune's mac-app.md "Shared install protocol"), in Rust so the installed app needs nothing
//! else to update itself:
//!
//! 1. An exclusive `flock` on the persistent sibling `.<name>.app.install.lock` (never
//!    unlinked; the same file `bundle.sh --install` and Rune's installer lock), held from
//!    staging to cleanup.
//! 2. The new bundle staged in a unique sibling `.<name>.app.install-*` directory (the same
//!    volume, so the swap is a rename).
//! 3. One `renamex_np(RENAME_SWAP)`: the new bundle is live and the old one sits where the new
//!    one was staged. No remove-then-rename. A first install is a single rename.
//! 4. The old bundle is deleted only once the new one has started; if it doesn't, the same
//!    exchange puts the old one back.
//!
//! An interruption at any point leaves one complete bundle at the live path and the other at
//! the staging path.

use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

/// The install lock for `live`, held until dropped (the kernel releases it if the holder dies).
pub struct Lock(#[allow(dead_code)] File);

/// `.<Sportsline.app>.install.lock` beside `live`.
pub fn lock_path(live: &Path) -> PathBuf {
    let name = live.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    live.with_file_name(format!(".{name}.install.lock"))
}

/// Take `live`'s install lock, waiting for another installer to finish.
pub fn lock(live: &Path) -> io::Result<Lock> {
    let f = std::fs::OpenOptions::new().create(true).append(true).read(true).open(lock_path(live))?;
    // SAFETY: a valid open descriptor.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Lock(f))
}

/// A fresh, unique `.<Sportsline.app>.install-XXXXXX` directory beside `live` (mode 0700).
pub fn work_dir(live: &Path) -> io::Result<PathBuf> {
    let name = live.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let template = live.with_file_name(format!(".{name}.install-XXXXXX"));
    let mut bytes = template.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    // SAFETY: `bytes` is a writable, NUL-terminated template mkdtemp fills in place.
    let p = unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) };
    if p.is_null() {
        return Err(io::Error::last_os_error());
    }
    bytes.pop();
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)))
}

fn cpath(p: &Path) -> io::Result<std::ffi::CString> {
    std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path has a NUL"))
}

/// Atomically exchange `a` and `b` (both must exist, on one volume).
pub fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    let (ca, cb) = (cpath(a)?, cpath(b)?);
    // SAFETY: both are valid NUL-terminated paths.
    if unsafe { libc::renamex_np(ca.as_ptr(), cb.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// One bundle replacing another (or arriving where there was none).
#[derive(Debug)]
pub struct Swap {
    /// Where the new bundle is staged; after [`Swap::publish`], where the old one is.
    pub staged: PathBuf,
    pub live: PathBuf,
    pub had_live: bool,
    pub published: bool,
}

impl Swap {
    pub fn new(staged: PathBuf, live: PathBuf) -> Swap {
        let had_live = live.symlink_metadata().is_ok();
        Swap { staged, live, had_live, published: false }
    }

    /// The new bundle goes live (the old one to the staging path).
    pub fn publish(&mut self) -> io::Result<()> {
        if self.had_live {
            exchange(&self.staged, &self.live)?;
        } else {
            std::fs::rename(&self.staged, &self.live)?;
        }
        self.published = true;
        Ok(())
    }

    /// The old bundle back at the live path (the new one to the staging path).
    pub fn restore(&mut self) -> io::Result<()> {
        if !self.published {
            return Ok(());
        }
        if self.had_live {
            exchange(&self.staged, &self.live)?;
        } else {
            std::fs::rename(&self.live, &self.staged)?;
        }
        self.published = false;
        Ok(())
    }
}

/// How an install ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The new bundle is live and started.
    Installed,
    /// It didn't start (`why`); the old bundle is back.
    RolledBack(String),
    /// Something failed before anything changed.
    NotInstalled(String),
    /// It didn't start and the old bundle couldn't be put back: it's kept at `kept`.
    Broken { why: String, kept: PathBuf },
}

/// Publish `swap`, start the new bundle with `launch`, and on failure stop it (`stop_new`) and
/// put the old one back. `launch` returns once the new app is ready, or why it isn't.
pub fn install(swap: &mut Swap, launch: impl FnOnce(&Path) -> Result<(), String>, stop_new: impl FnOnce(&Path)) -> Outcome {
    if let Err(e) = swap.publish() {
        return Outcome::NotInstalled(format!("couldn't put the new version in place: {e}"));
    }
    let why = match launch(&swap.live) {
        Ok(()) => return Outcome::Installed,
        Err(why) => why,
    };
    stop_new(&swap.live);
    match swap.restore() {
        Ok(()) => Outcome::RolledBack(why),
        Err(e) => Outcome::Broken { why: format!("{why}; then couldn't restore the previous version: {e}"), kept: swap.staged.clone() },
    }
}
