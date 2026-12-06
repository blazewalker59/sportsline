//! Where the updater keeps its files. Only the bundled app and its helper use these; tests and
//! headless tooling never reach them (the updater is unavailable there).

use std::path::PathBuf;

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// The last update's outcome, for the next launch (beside prefs.json).
pub fn outcome_file() -> Option<PathBuf> {
    Some(home()?.join("Library/Application Support/Sportsline/update-result.json"))
}

/// Downloads, one directory per build, removed once staged.
pub fn download_dir() -> Option<PathBuf> {
    Some(home()?.join("Library/Caches/dev.sportsline.mac/Updates"))
}

/// Per-launch directories for Rune's ready receipts.
pub fn ready_root() -> Option<PathBuf> {
    Some(home()?.join("Library/Caches/dev.sportsline.mac/Ready"))
}

/// The helper's log (it has no window to say anything in).
pub fn log_file() -> Option<PathBuf> {
    let dir = home()?.join("Library/Logs/Sportsline");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("update.log"))
}
