//! This Mac's small preferences, the ones the web keeps in the browser: the Timeline board's
//! layout, the Catch-up dismissed for a Read Marker, the filter the Games tab returns to, the
//! appearance, the Record's range, keycap hints. ONE JSON file,
//! ~/Library/Application Support/Sportsline/prefs.json, for every screen: change it only with
//! [`update`], which reads, changes and writes under one lock, so a screen saving its keys never
//! drops another's (or a newer build's, kept in `other`).
//!
//! Only the app itself reads and writes the file ([`enable`], from `app::run`); tests, headless
//! runtimes and tooling get the defaults and write nothing, so they never touch the Viewer's file.
//!
//! An earlier build kept the Predictions screen's keys in `settings.json` beside it: the first
//! read folds them in (prefs.json wins where both have a key) and removes that file.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::api::record::RangeKey;
use crate::log;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    // Timeline
    /// The home board as one row of tiles rather than a grid.
    pub board_row: bool,
    /// The Read Marker whose Catch-up was dismissed.
    pub catchup_dismissed: Option<String>,
    /// The filter the Games tab opens on and returns to (`all`, `following`, `league:nfl`).
    pub last_league: Option<String>,

    /// Games was left on Need (the phone's).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub games_need: bool,
    /// Games' feed was left on Mine.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub games_mine: bool,

    // Appearance, Predictions, Settings
    /// Light (false) or Graphite (true); absent: the Mac's appearance.
    pub dark: Option<bool>,
    /// The Record's range.
    pub range: RangeKey,
    /// The slate whose "Sharp picks available" was put away (the phone's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharp_dismissed: Option<String>,
    /// Who finished or skipped the first-run Follow picker (the phone's): their Viewer id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picker_done: Option<String>,
    /// The race is open on a Matchup (the phone's, where it's one line until it's asked for).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub race_open: bool,
    /// Who turned Alerts on, on this phone: their Viewer id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alerts_on: Option<String>,
    /// The live card is switched off, on this phone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub card_off: bool,
    /// The image of a win is shared without its amounts (the phone's).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub share_hidden: bool,
    /// Keycap hints on buttons.
    pub shortcut_hints: bool,

    // Updates (update/)
    /// Check for updates at launch and every 6 hours; absent: on.
    pub updates_auto: Option<bool>,
    /// When updates were last checked (Unix seconds).
    pub updates_last_checked: Option<i64>,
    /// The build "Skip This Version" skipped: automatic checks don't offer it (or older).
    pub updates_skipped_build: Option<u64>,

    /// Keys this build doesn't know (a newer one's): written back as they were.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The app is running for real: read and write the file from now on.
pub fn enable() {
    ENABLED.store(true, Ordering::SeqCst);
}

/// Where the app keeps its files; None unless it's running for real.
pub(crate) fn dir() -> Option<PathBuf> {
    if !ENABLED.load(Ordering::SeqCst) || cfg!(test) || rune::is_headless() {
        return None;
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/Sportsline"))
}

/// Held for every read-change-write, so two saves can't interleave.
static LOCK: Mutex<()> = Mutex::new(());

/// The saved preferences, or the defaults (no file yet, one this build can't read, or not the app).
pub fn load() -> Prefs {
    let Some(dir) = dir() else { return Prefs::default() };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read_in(&dir)
}

/// Change some preferences and save them; every other key stays as it was on disk.
pub fn update(change: impl FnOnce(&mut Prefs)) {
    let Some(dir) = dir() else { return };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut prefs = read_in(&dir);
    change(&mut prefs);
    if let Err(e) = write_in(&dir, &prefs) {
        log::warn("prefs", format!("couldn't save: {e}"));
    }
}

const FILE: &str = "prefs.json";
/// The Predictions screen's file before the two were one.
const LEGACY: &str = "settings.json";

fn read_in(dir: &Path) -> Prefs {
    let mut keys = read_map(&dir.join(FILE));
    let legacy = dir.join(LEGACY);
    let migrating = legacy.exists();
    if migrating {
        for (k, v) in read_map(&legacy) {
            let k = if k == "shortcut_hints" { "shortcutHints".to_owned() } else { k };
            keys.entry(k).or_insert(v);
        }
    }
    // The phone kept its Games filter apart until it and the Mac shared one.
    if let Some(v) = keys.remove("gamesFilter") {
        keys.insert("lastLeague".to_owned(), v);
    }
    let prefs = serde_json::from_value(Value::Object(keys)).unwrap_or_else(|e| {
        log::info("prefs", format!("unreadable, using defaults: {e}"));
        Prefs::default()
    });
    if migrating {
        match write_in(dir, &prefs).and_then(|()| std::fs::remove_file(&legacy)) {
            Ok(()) => log::info("prefs", format!("folded {LEGACY} into {FILE}")),
            Err(e) => log::warn("prefs", format!("couldn't fold in {LEGACY}: {e}")),
        }
    }
    prefs
}

fn read_map(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Whole-file replace: a crash mid-write leaves the old file.
fn write_in(dir: &Path, prefs: &Prefs) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(prefs).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sportsline-prefs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn tests_never_touch_the_viewers_file() {
        assert_eq!(dir(), None);
        assert_eq!(load(), Prefs::default());
        update(|p| p.board_row = true); // a no-op outside the app
    }

    #[test]
    fn older_and_newer_files_still_read_and_unknown_keys_survive() {
        let p: Prefs = serde_json::from_str(r#"{"boardRow":true,"range":"30d","somethingNewer":1}"#).expect("reads");
        assert!(p.board_row);
        assert_eq!(p.range, RangeKey::Month);
        assert_eq!(p.catchup_dismissed, None);
        let back = serde_json::to_value(&p).expect("writes");
        assert_eq!(back["somethingNewer"], 1);
        assert_eq!(serde_json::from_str::<Prefs>("{}").ok(), Some(Prefs::default()));
    }

    #[test]
    fn one_screens_save_keeps_the_others_keys() {
        let d = scratch("keep");
        write_in(&d, &Prefs { board_row: true, games_mine: true, last_league: Some("league:nfl".into()), ..Prefs::default() })
            .expect("write");
        let mut p = read_in(&d);
        p.dark = Some(true);
        write_in(&d, &p).expect("write");
        let p = read_in(&d);
        assert!(p.board_row && p.games_mine);
        assert_eq!(p.last_league.as_deref(), Some("league:nfl"));
        assert_eq!(p.dark, Some(true));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_old_settings_file_is_folded_in_once() {
        let d = scratch("migrate");
        std::fs::create_dir_all(&d).expect("dir");
        std::fs::write(d.join(FILE), r#"{"boardRow":true,"dark":false}"#).expect("prefs");
        std::fs::write(d.join(LEGACY), r#"{"dark":true,"range":"all","shortcut_hints":true}"#).expect("settings");
        let p = read_in(&d);
        assert!(p.board_row);
        assert_eq!(p.dark, Some(false), "prefs.json wins where both have a key");
        assert_eq!(p.range, RangeKey::All);
        assert!(p.shortcut_hints);
        assert!(!d.join(LEGACY).exists());
        assert_eq!(read_in(&d), p, "and it's all in prefs.json now");
        let _ = std::fs::remove_dir_all(&d);
    }
}
