//! This Mac's small preferences, the ones the web keeps in localStorage: the board's layout,
//! the Catch-up dismissed for a Read Marker, the League the All tab returns to. A JSON file in
//! ~/Library/Application Support/Sportsline. Only the app itself reads and writes it
//! (`enable`, from `app::run`); tests, headless runtimes and tooling keep them in memory, so
//! they never touch the Viewer's file.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::log;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// The home board as one row of tiles rather than a grid.
    pub board_row: bool,
    /// The Read Marker whose Catch-up was dismissed.
    pub catchup_dismissed: Option<String>,
    /// The League Scope the All tab returns to (`league:nfl`), if one was last shown.
    pub last_league: Option<String>,
}

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The app is running for real: read and write the file from now on.
pub fn enable() {
    ENABLED.store(true, Ordering::SeqCst);
}

fn path() -> Option<PathBuf> {
    if !ENABLED.load(Ordering::SeqCst) || cfg!(test) || rune::is_headless() {
        return None;
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/Sportsline/prefs.json"))
}

/// The saved preferences, or the defaults (no file yet, or one this build can't read).
pub fn load() -> Prefs {
    let Some(p) = path() else { return Prefs::default() };
    match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            log::info("prefs", format!("unreadable, using defaults: {e}"));
            Prefs::default()
        }),
        Err(_) => Prefs::default(),
    }
}

static WRITING: Mutex<()> = Mutex::new(());

/// Save, off the UI thread (a temporary file renamed over the old one).
pub fn save(prefs: &Prefs) {
    let Some(p) = path() else { return };
    let Ok(body) = serde_json::to_string_pretty(prefs) else { return };
    let spawned = std::thread::Builder::new().name("sportsline-prefs".into()).spawn(move || {
        let _guard = WRITING.lock();
        let tmp = p.with_extension("json.tmp");
        let written = p
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&tmp, body))
            .and_then(|_| std::fs::rename(&tmp, &p));
        if let Err(e) = written {
            log::warn("prefs", format!("couldn't save: {e}"));
        }
    });
    if let Err(e) = spawned {
        log::warn("prefs", format!("couldn't save: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_and_newer_files_still_read() {
        let p: Prefs = serde_json::from_str(r#"{"boardRow":true,"somethingNewer":1}"#).expect("reads");
        assert!(p.board_row);
        assert_eq!(p.catchup_dismissed, None);
        assert_eq!(load(), Prefs::default(), "tests never read the Viewer's file");
    }
}
