//! Keyboard on the Predictions screens, the cash-out sheet, Settings and Alerts, headless on demo
//! data: arrows walk the list and the pane follows, Return opens, ← closes, C cashes out, the
//! sheet keeps focus and gives it back, held Return confirms (a tap never does), A asks and R
//! rejects, segmented controls move with the arrows.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::app::extras::SettingsTab;
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};

fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

fn demo() -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(config()));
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

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn letter(rt: &mut Runtime<State>, c: &str) {
    press(rt, Key::Text(c.into()));
}

fn focus(rt: &mut Runtime<State>, key: &str) {
    let k = key.to_string();
    rt.update(move |_, tx| tx.focus(k, true));
    settle(rt);
    assert_eq!(rt.presented_focus_key(), Some(key), "focused {key}");
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.presented_focus_key().map(str::to_string)
}

fn predictions(rt: &mut Runtime<State>) {
    rt.click("nav-predictions");
    settle(rt);
}

#[test]
fn arrows_walk_the_predictions_and_the_pane_follows() {
    let mut rt = demo();
    predictions(&mut rt);
    focus(&mut rt, "pred-pr_1");
    press(&mut rt, Key::Enter);
    assert_eq!(read(&mut rt, |s| s.pred_sel.clone()).as_deref(), Some("pr_1"), "Return opens it");
    assert!(rt.find("prediction-pane").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("pred-pr_1"), "focus stays in the list");
    press(&mut rt, Key::Down);
    assert_eq!(read(&mut rt, |s| s.pred_sel.clone()).as_deref(), Some("pr_2"));
    assert_eq!(focused(&rt).as_deref(), Some("pred-pr_2"));
    letter(&mut rt, "j");
    assert_eq!(read(&mut rt, |s| s.pred_sel.clone()).as_deref(), Some("pr_3"));
    letter(&mut rt, "k");
    press(&mut rt, Key::Up);
    assert_eq!(read(&mut rt, |s| s.pred_sel.clone()).as_deref(), Some("pr_1"));
    press(&mut rt, Key::Left);
    assert!(rt.find("prediction-pane").is_none(), "← closes the pane");
    assert_eq!(focused(&rt).as_deref(), Some("pred-pr_1"), "focus back on its row");
    press(&mut rt, Key::Right);
    assert!(rt.find("prediction-pane").is_some(), "→ opens it again");
}

#[test]
fn c_opens_the_sheet_which_keeps_focus_and_gives_it_back() {
    let mut rt = demo();
    predictions(&mut rt);
    focus(&mut rt, "pred-pr_1");
    press(&mut rt, Key::Enter);
    letter(&mut rt, "c");
    assert!(rt.find("cash-out-sheet").is_some(), "C cashes out");
    // Tab cycles inside the sheet only.
    for _ in 0..8 {
        press(&mut rt, Key::Tab);
        let f = focused(&rt).unwrap_or_default();
        let inside = ["sheet-close", "count-all", "count-half", "count-custom", "hold-confirm", "count-input", "count-quote"];
        assert!(inside.contains(&f.as_str()), "Tab left the sheet for {f:?}");
    }
    press(&mut rt, Key::Escape);
    assert!(rt.find("cash-out-sheet").is_none(), "Esc closes the sheet first");
    assert!(rt.find("prediction-pane").is_some(), "the pane stays");
    assert_eq!(focused(&rt).as_deref(), Some("pred-pr_1"), "focus back where C was pressed");
    press(&mut rt, Key::Escape);
    assert!(rt.find("prediction-pane").is_none(), "then the pane");
}

#[test]
fn held_return_sells_and_a_tap_never_does() {
    let mut rt = demo();
    predictions(&mut rt);
    rt.click("pred-pr_1");
    settle(&mut rt);
    rt.click("cash-out");
    settle(&mut rt);
    focus(&mut rt, "hold-confirm");
    // A tap: down and straight up.
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(read(&mut rt, |s| s.cash.as_ref().map(|c| c.hold.is_some())), Some(true), "Return down starts the hold");
    assert!(rt.key_up(KeyEvent { key: Key::Enter, mods: Mods::default() }), "the key hears its release");
    rt.frame(1.0 / 60.0);
    assert_eq!(read(&mut rt, |s| s.cash.as_ref().map(|c| c.hold.is_some())), Some(false), "letting go stops it");
    std::thread::sleep(std::time::Duration::from_millis(1000));
    settle(&mut rt);
    assert!(rt.find("outcome").is_none(), "a tap sold nothing");
    assert!(rt.find("hold-confirm").is_some());
    // Space held down, letting go early: nothing.
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    std::thread::sleep(std::time::Duration::from_millis(300));
    rt.key_up(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    std::thread::sleep(std::time::Duration::from_millis(900));
    settle(&mut rt);
    assert!(rt.find("outcome").is_none(), "let go early: nothing sold");
    // Held Return past the hold time, repeats and all: it sells.
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    rt.repeat_key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    std::thread::sleep(std::time::Duration::from_millis(1000));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    rt.key_up(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("outcome").is_some(), "held: sold");
}

#[test]
fn a_typed_count_must_be_priced_before_the_key_holds() {
    let mut rt = demo();
    predictions(&mut rt);
    rt.click("pred-pr_1");
    settle(&mut rt);
    rt.click("cash-out");
    settle(&mut rt);
    rt.click("count-custom");
    settle(&mut rt);
    rt.update(|s, _| s.more.cash_count = rune::TextEdit::new("12"));
    settle(&mut rt);
    assert!(rt.find("count-unpriced").is_some(), "no price shown for another count");
    assert!(rt.find("hold-blocked").is_some());
    rt.click("count-quote");
    settle(&mut rt);
    assert!(rt.find("proceeds").is_some(), "priced for 12");
    assert_eq!(read(&mut rt, |s| s.cash.as_ref().and_then(|c| c.flow.offer()).map(|o| o.3)), Some(12.0));
}

#[test]
fn a_asks_before_approving_and_r_rejects() {
    let mut rt = demo();
    predictions(&mut rt);
    focus(&mut rt, "trade-reject");
    letter(&mut rt, "a");
    assert!(rt.find("trade-confirm").is_some(), "A asks first");
    assert_eq!(focused(&rt).as_deref(), Some("trade-cancel"), "the confirm opens on Cancel");
    press(&mut rt, Key::Escape);
    assert!(rt.find("trade-confirm").is_none());
    focus(&mut rt, "trade-reject");
    letter(&mut rt, "r");
    assert!(rt.find("trade-outcome").is_some(), "R rejects");
}

#[test]
fn ranges_and_settings_tabs_move_with_the_arrows() {
    let mut rt = demo();
    predictions(&mut rt);
    focus(&mut rt, "record-range-0");
    press(&mut rt, Key::Right);
    assert_eq!(read(&mut rt, |s| s.more.range), sportsline::api::record::RangeKey::Month);
    assert_eq!(focused(&rt).as_deref(), Some("record-range-1"));
    press(&mut rt, Key::End);
    assert_eq!(read(&mut rt, |s| s.more.range), sportsline::api::record::RangeKey::Custom);
    assert!(rt.find("custom-from").is_some());
    focus(&mut rt, "custom-to");
    let before = read(&mut rt, |s| s.more.custom);
    press(&mut rt, Key::Left);
    assert_eq!(read(&mut rt, |s| s.more.custom.1), before.1 - chrono::Duration::days(1), "← moves the day");

    rt.update(|s, _| s.open_settings_tab(SettingsTab::Leagues));
    settle(&mut rt);
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Settings);
    focus(&mut rt, "settings-tabs-0");
    press(&mut rt, Key::Right);
    assert_eq!(read(&mut rt, |s| s.more.settings_tab), SettingsTab::Alerts);
    assert!(rt.find("alert-levels").is_some());
    focus(&mut rt, "alerts-following-0");
    press(&mut rt, Key::Right);
    assert_eq!(read(&mut rt, |s| s.more.alerts.ready().map(|l| l.following)), Some(sportsline::api::alerts::FollowingLevel::Finals));
}

#[test]
fn escape_in_the_college_filter_clears_it() {
    let mut rt = demo();
    rt.update(|s, _| s.open_settings_tab(SettingsTab::Leagues));
    settle(&mut rt);
    rt.click("college-search");
    rt.paste("duke");
    settle(&mut rt);
    assert!(rt.find("college-tm_cbb_duke").is_some() && rt.find("college-tm_cfb_ind").is_none());
    press(&mut rt, Key::Escape);
    assert!(rt.find("college-tm_cfb_ind").is_some(), "cleared");
}
