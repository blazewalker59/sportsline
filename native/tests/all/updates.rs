//! The update sheet and Settings › Updates, headless: Return installs (Install and Relaunch is
//! the default button, wherever focus is), Space presses the focused button, Esc is Later, Tab stays in the sheet, Skip This Version is
//! remembered; Check for Updates… is in the app menu everywhere, the sign-in screen too, and a
//! copy that can't update (tests run unbundled, as `cargo run` does) says why.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::app::extras::SettingsTab;
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};
use sportsline::keys::{self, Menu};
use sportsline::update::{Sheet, scenes};

fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

fn runtime(setup: fn(&mut State)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.update(move |s, _| {
        *s = State::demo(config());
        setup(s);
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

/// A key pressed and let go (buttons activate on release, as AppKit's do).
fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key: key.clone(), mods });
    settle(rt);
    rt.key_up(KeyEvent { key, mods });
    settle(rt);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.presented_focus_key().map(str::to_string)
}

fn sheet(rt: &mut Runtime<State>) -> Option<String> {
    read(rt, |s| s.update.sheet.as_ref().map(|sh| format!("{sh:?}").split([' ', '(', '{']).next().unwrap_or("").to_string()))
}

#[test]
fn return_installs_from_the_sheet() {
    let mut rt = runtime(scenes::available);
    assert!(rt.find("update-sheet").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("update-install"), "Install and Relaunch has focus");
    // Return presses it even with focus elsewhere in the sheet.
    press(&mut rt, Key::Tab, Mods { shift: true, ..Mods::default() });
    assert_eq!(focused(&rt).as_deref(), Some("update-later"));
    // Installing needs a bundled copy; the test binary isn't one, so Install says why.
    rt.update(|s, _| s.update.avail = sportsline::update::Availability::detect());
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(sheet(&mut rt).as_deref(), Some("Unavailable"), "Return ran Install");
    let why = read(&mut rt, |s| match &s.update.sheet {
        Some(Sheet::Unavailable(w)) => w.clone(),
        _ => String::new(),
    });
    assert!(why.contains("cargo run"), "{why}");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(sheet(&mut rt), None, "Return on OK closes it");
}

#[test]
fn esc_is_later_and_skip_is_remembered() {
    let mut rt = runtime(scenes::available);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(sheet(&mut rt), None, "Esc closes it");
    assert_eq!(read(&mut rt, |s| s.update.skipped), None, "Later doesn't skip");
    assert!(rt.find("update-sheet").is_none());

    rt.update(|s, _| scenes::available(s));
    settle(&mut rt);
    // Shift-Tab from Install and Relaunch: Later, then Skip This Version.
    let back = Mods { shift: true, ..Mods::default() };
    press(&mut rt, Key::Tab, back);
    assert_eq!(focused(&rt).as_deref(), Some("update-later"));
    press(&mut rt, Key::Tab, back);
    assert_eq!(focused(&rt).as_deref(), Some("update-skip"));
    // Space presses the focused button (Return would press Install and Relaunch, the default).
    press(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(sheet(&mut rt), None);
    assert_eq!(read(&mut rt, |s| s.update.skipped), Some(scenes::offered().build), "Skip This Version remembers the build");
}

#[test]
fn tab_stays_in_the_sheet_and_the_app_keys_wait() {
    let mut rt = runtime(scenes::available);
    for _ in 0..8 {
        press(&mut rt, Key::Tab, Mods::default());
        let f = focused(&rt).unwrap_or_default();
        assert!(f.starts_with("update-") || f == "sheet-close", "focus left the sheet: {f}");
    }
    // ⌘2 doesn't switch screens behind the sheet.
    press(&mut rt, Key::Text("2".into()), Mods { cmd: true, ..Mods::default() });
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline);
    // ⌘W closes the sheet first.
    press(&mut rt, Key::Text("w".into()), Mods { cmd: true, ..Mods::default() });
    assert_eq!(sheet(&mut rt), None);
}

#[test]
fn a_download_in_progress_shows_and_esc_cancels_it() {
    let mut rt = runtime(scenes::downloading);
    assert!(rt.find("update-progress").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("update-cancel"));
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(sheet(&mut rt), None);
}

#[test]
fn installing_cannot_be_dismissed_halfway() {
    let mut rt = runtime(scenes::installing);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(sheet(&mut rt).as_deref(), Some("Installing"), "a swap in progress isn't abandoned");
}

#[test]
fn check_for_updates_is_in_the_app_menu_everywhere() {
    let mut rt = runtime(|_| {});
    let item = |rt: &mut Runtime<State>| {
        read(rt, |s| keys::menu::model(Some(s)).into_iter().find(|m| m.id == "app.check-for-updates")).expect("in the menu bar")
    };
    let it = item(&mut rt);
    assert_eq!((it.menu, it.title, it.enabled, it.shortcut.is_none()), (Menu::App, "Check for Updates…", true, true));
    // Signed out, and over a sheet, it still works.
    rt.update(|s, _| s.signed_out(None));
    settle(&mut rt);
    assert!(item(&mut rt).enabled, "on the sign-in screen");
    rt.update(|s, tx| {
        keys::run(s, "app.check-for-updates", tx);
    });
    settle(&mut rt);
    assert_eq!(sheet(&mut rt).as_deref(), Some("Unavailable"), "an unbundled copy says why");
    assert!(rt.find("update-sheet").is_some(), "the sheet shows over the sign-in screen");
}

#[test]
fn quick_jump_and_the_help_list_it() {
    let mut rt = runtime(|_| {});
    let rows = read(&mut rt, |s| keys::palette::items(s, "update").into_iter().map(|i| i.title).collect::<Vec<_>>());
    assert!(rows.iter().any(|t| t == "Check for Updates…"), "{rows:?}");
    assert!(rows.iter().any(|t| t == "Update Settings"), "{rows:?}");
}

#[test]
fn settings_updates_shows_this_copy_and_the_toggle() {
    let mut rt = runtime(scenes::settings);
    assert_eq!(read(&mut rt, |s| (s.tab, s.more.settings_tab)), (Tab::Settings, SettingsTab::Updates));
    for key in ["update-version", "update-channel", "update-last-checked", "update-found", "update-auto-toggle"] {
        assert!(rt.find(key).is_some(), "{key} shows");
    }
    assert!(read(&mut rt, |s| s.update.auto), "on by default");
    rt.click("update-auto-toggle-0");
    settle(&mut rt);
    assert!(!read(&mut rt, |s| s.update.auto), "OFF turns automatic checks off");
    rt.click("update-found-open");
    settle(&mut rt);
    assert_eq!(sheet(&mut rt).as_deref(), Some("Available"));
}
