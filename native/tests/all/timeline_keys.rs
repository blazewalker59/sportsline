//! The Timeline from the keyboard, headless (native-keyboard-spec.md): scripted key sequences
//! on demo data, asserting on the element tree's focus. J/K and arrows through the Plays, Return
//! opens the Game with focus staying in the list, Esc closes it and focus comes back, [ ] and
//! ⌃Tab step through the Scopes, H, D (with ← → through the days), T, N, Tab order across the
//! regions, and live updates that never take focus.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::TimelineEvent;
use sportsline::app::State;
use sportsline::config::{Config, Dev};

fn demo() -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn tap(rt: &mut Runtime<State>, ch: &str) {
    press(rt, Key::Text(ch.into()), Mods::default());
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

/// The focused element's key, and whether its ring shows.
fn focused(rt: &Runtime<State>) -> Option<(String, bool)> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.key.map(|k| (k, e.focus_visible)))
}

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    focused(rt).map(|(k, _)| k)
}

fn shown_ids(rt: &mut Runtime<State>) -> Vec<String> {
    read(rt, |s| s.shown().iter().map(|i| i.id.clone()).collect())
}

#[test]
fn j_and_k_move_through_the_plays_with_a_ring() {
    let mut rt = demo();
    let ids = shown_ids(&mut rt);
    assert!(ids.len() > 3);
    tap(&mut rt, "j");
    assert_eq!(focused(&rt), Some((format!("item-{}", ids[0]), true)), "J from nowhere: the first Play, ringed");
    tap(&mut rt, "j");
    tap(&mut rt, "j");
    assert_eq!(focused_key(&rt), Some(format!("item-{}", ids[2])));
    tap(&mut rt, "k");
    assert_eq!(focused_key(&rt), Some(format!("item-{}", ids[1])));
    // The list's own arrows move too (a roving list).
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused_key(&rt), Some(format!("item-{}", ids[2])));
    assert_eq!(read(&mut rt, |s| s.view.cursor.clone()), Some(ids[2].clone()), "the cursor follows focus");
}

#[test]
fn return_opens_the_game_and_esc_brings_focus_back() {
    let mut rt = demo();
    let ids = shown_ids(&mut rt);
    tap(&mut rt, "j");
    tap(&mut rt, "j");
    let item = format!("item-{}", ids[1]);
    press(&mut rt, Key::Enter, Mods::default());
    let game = read(&mut rt, |s| s.tl.items.get(&ids[1]).map(|i| i.game_id.clone()));
    assert!(rt.find("game-pane").is_some(), "Return opens the Play's Game");
    assert_eq!(read(&mut rt, |s| s.selected.clone()), game);
    assert_eq!(focused_key(&rt), Some(item.clone()), "focus stays in the list");
    // The feed is narrowed to the Game: J moves through its Plays.
    let in_game = shown_ids(&mut rt);
    assert!(in_game.contains(&ids[1]));
    tap(&mut rt, "j");
    let pos = in_game.iter().position(|i| *i == ids[1]).unwrap_or(0);
    let now = in_game.get(pos + 1).unwrap_or(&ids[1]).clone();
    assert_eq!(focused_key(&rt), Some(format!("item-{now}")));
    assert_eq!(read(&mut rt, |s| s.selected.clone()), game, "the Game stays open");
    // Esc: the pane closes; focus is (still, or back) on the Play.
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("game-pane").is_none(), "Esc closes the pane");
    assert_eq!(focused_key(&rt), Some(format!("item-{now}")), "focus comes back to the list");
    // Opened from a tile, closing hands focus back to the tile.
    let tile =
        read(&mut rt, |s| s.tl.ordered_games().iter().find(|g| g.league != sportsline::api::League::Mlb).map(|g| format!("tile-{}", g.id)))
            .expect("a tile");
    rt.update(|_, tx| tx.focus(tile.clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Text(" ".into()), Mods::default());
    assert!(rt.find("game-pane").is_some(), "Space presses the tile");
    rt.update(|_, tx| tx.focus("close-pane", true));
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("game-pane").is_none());
    assert_eq!(focused_key(&rt), Some(tile), "focus returns to the tile that opened it");
}

#[test]
fn left_closes_the_pane_and_right_opens_it() {
    let mut rt = demo();
    tap(&mut rt, "j");
    press(&mut rt, Key::Right, Mods::default());
    assert!(rt.find("game-pane").is_some());
    press(&mut rt, Key::Left, Mods::default());
    assert!(rt.find("game-pane").is_none());
}

#[test]
fn brackets_and_ctrl_tab_step_through_the_scopes() {
    let mut rt = demo();
    let stops = read(&mut rt, |s| s.scope_stops());
    assert_eq!(stops, ["all", "predictions", "fantasy"], "Following is a filter, not a stop");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "all");
    tap(&mut rt, "]");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "predictions");
    press(&mut rt, Key::Tab, Mods { ctrl: true, ..Mods::default() });
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "fantasy");
    tap(&mut rt, "]");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "fantasy", "the last stop stays");
    press(&mut rt, Key::Tab, Mods { ctrl: true, shift: true, ..Mods::default() });
    tap(&mut rt, "[");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "all");
    // A filter chosen under Games is where Games returns.
    rt.update(|s, _| s.select_scope("league:nhl"));
    settle(&mut rt);
    tap(&mut rt, "]");
    tap(&mut rt, "[");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "league:nhl");
}

#[test]
fn the_scope_tabs_are_one_tab_stop_with_arrows_inside() {
    let mut rt = demo();
    rt.update(|_, tx| tx.focus("chip-games", true));
    settle(&mut rt);
    press(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused_key(&rt).as_deref(), Some("chip-predictions"));
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "predictions", "a tab bar's arrows switch, as a segmented control's do");
}

#[test]
fn following_is_a_filter_on_games() {
    let mut rt = demo();
    let shown = |rt: &Runtime<State>, k: &str| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(k));
    rt.update(|_, tx| tx.focus("chip-all", true));
    settle(&mut rt);
    press(&mut rt, Key::Right, Mods::default());
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "following");
    tap(&mut rt, "]");
    assert!(!shown(&rt, "chip-following"), "only under Games");
    tap(&mut rt, "[");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "following", "Games returns to it");
    // Nobody followed any more: Games is every Game again, and the chip leads to following.
    tap(&mut rt, "]");
    rt.update(|s, _| s.account.follows.clear());
    settle(&mut rt);
    tap(&mut rt, "[");
    assert_eq!(read(&mut rt, |s| s.scope.clone()), "all");
    rt.update(|_, tx| tx.focus("chip-following", true));
    settle(&mut rt);
    press(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(read(&mut rt, |s| s.tab), sportsline::app::Tab::Settings);
}

#[test]
fn h_toggles_highlights_and_t_comes_back_to_today() {
    let mut rt = demo();
    let before = read(&mut rt, |s| (s.view.highlights, s.shown().len()));
    tap(&mut rt, "h");
    let after = read(&mut rt, |s| (s.view.highlights, s.shown().len()));
    assert_eq!(after.0, !before.0);
    assert!(after.1 != before.1, "Routine Plays come and go");
    rt.update(|s, _| {
        let day = sportsline::timeline::shift_day(&s.view.today, -1);
        s.select_day(day)
    });
    settle(&mut rt);
    assert!(!read(&mut rt, |s| s.view.is_today()));
    tap(&mut rt, "t");
    assert!(read(&mut rt, |s| s.view.is_today()));
}

/// The demo's Fantasy asks to be set up: as it is with a Matchup, and Plays.
fn with_a_matchup(s: &mut State) {
    let page = sportsline::api::TimelinePage {
        scope: None,
        cursor: None,
        follows: String::new(),
        sports_day: s.view.today.clone(),
        items: sportsline::demo::items(),
        next_before: None,
        setup: None,
        has_stakes: true,
        has_outlook: true,
    };
    s.apply(sportsline::backend::Response::Page(sportsline::api::TimelineQuery::Scope("fantasy".into()), Ok(page)));
}

/// M is Games' alone: Predictions and Fantasy have no Mine, and what was chosen comes back.
#[test]
fn m_shows_mine_on_games_only() {
    let mut rt = demo();
    let pill = |rt: &Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("MINE"));
    rt.update(|s, _| s.view.highlights = false);
    let all = read(&mut rt, |s| s.tl.items.len());
    settle(&mut rt);
    tap(&mut rt, "m");
    assert!(pill(&rt) && shown_ids(&mut rt).len() < all);
    for scope in ["predictions", "fantasy"] {
        tap(&mut rt, "]");
        assert_eq!(read(&mut rt, |s| s.scope.clone()), scope);
        if scope == "fantasy" {
            rt.update(|s, _| with_a_matchup(s));
            settle(&mut rt);
        }
        assert!(!pill(&rt), "{scope}");
        // Nothing to press here, and pressing it changes nothing on Games.
        tap(&mut rt, "m");
        assert!(read(&mut rt, |s| s.view.mine && s.shown().len() == s.tl.items.len()), "{scope}");
    }
    tap(&mut rt, "[");
    tap(&mut rt, "[");
    assert!(pill(&rt) && read(&mut rt, |s| s.only_mine()) && shown_ids(&mut rt).len() < all);
    tap(&mut rt, "m");
    assert_eq!(shown_ids(&mut rt).len(), all);
}

#[test]
fn d_opens_the_day_picker_and_arrows_change_the_day() {
    let mut rt = demo();
    let today = read(&mut rt, |s| s.view.today.clone());
    tap(&mut rt, "d");
    assert!(rt.find("day-strip").is_some());
    assert_eq!(focused(&rt), Some((format!("day-{today}"), true)), "D puts the keyboard on the day shown");
    press(&mut rt, Key::Left, Mods::default());
    let yesterday = sportsline::timeline::shift_day(&today, -1);
    assert_eq!(read(&mut rt, |s| s.view.day.clone()), yesterday, "← is the day before");
    assert!(rt.find("day-strip").is_some(), "the picker stays open while the keyboard is in it");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("day-strip").is_none(), "Esc closes the picker");
}

#[test]
fn n_jumps_to_new_since_you_looked() {
    let mut rt = demo();
    let ids = shown_ids(&mut rt);
    let marker = read(&mut rt, |s| s.tl.items.get(&ids[3]).map(|i| i.occurred_at.clone()));
    rt.update(|s, _| s.account.read_at = marker);
    settle(&mut rt);
    assert!(rt.find("read-marker").is_some());
    tap(&mut rt, "n");
    assert_eq!(focused_key(&rt), Some(format!("item-{}", ids[3])), "the first Play the Read Marker had covered");
}

#[test]
fn tab_visits_the_regions_in_order() {
    let mut rt = demo();
    // One trip round the window.
    let mut order: Vec<String> = vec![];
    for _ in 0..40 {
        press(&mut rt, Key::Tab, Mods::default());
        if let Some(k) = focused_key(&rt) {
            if order.first() == Some(&k) {
                break;
            }
            order.push(k);
        }
    }
    let at = |want: &dyn Fn(&str) -> bool| order.iter().position(|k| want(k));
    let scope = at(&|k| k == "chip-games").expect("the tabs");
    let league = at(&|k| k == "chip-all").expect("the filters");
    let controls = at(&|k| k.starts_with("timeline-")).expect("the controls");
    let board = at(&|k| k.starts_with("tile-")).expect("the board");
    let plays = at(&|k| k.starts_with("item-")).expect("the Plays");
    assert!(scope < league && league < controls && controls < board && board < plays, "{order:?}");
    // Each row is one stop: Tab doesn't walk every chip, tile or Play.
    assert_eq!(order.iter().filter(|k| k.starts_with("chip-")).count(), 2, "{order:?}");
    assert_eq!(order.iter().filter(|k| k.starts_with("tile-")).count(), 1, "{order:?}");
    assert_eq!(order.iter().filter(|k| k.starts_with("item-")).count(), 1, "{order:?}");
}

#[test]
fn a_live_play_never_takes_focus_and_a_removal_hands_it_on() {
    let mut rt = demo();
    let ids = shown_ids(&mut rt);
    tap(&mut rt, "j");
    tap(&mut rt, "j");
    let on = format!("item-{}", ids[1]);
    assert_eq!(focused_key(&rt), Some(on.clone()));
    // A new Play arrives at the top.
    rt.update(|s, _| {
        let mut fresh = s.tl.ordered()[0].clone();
        fresh.id = "live-new".into();
        fresh.occurred_at = "2999-01-01T00:00:00.000Z".into();
        s.apply_events(vec![TimelineEvent::Upsert { item: Box::new(fresh) }]);
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(on.clone()), "the keyboard stays where it was");
    // The focused Play is removed: focus moves to its neighbour.
    let (id, game) = read(&mut rt, |s| (ids[1].clone(), s.tl.items.get(&ids[1]).map(|i| i.game_id.clone()).unwrap_or_default()));
    rt.update(|s, _| {
        s.apply_events(vec![TimelineEvent::Remove { id, game_id: game }]);
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("item-{}", ids[2])), "the next Play takes focus");
}

#[test]
fn every_timeline_control_has_a_role_and_a_label() {
    let mut rt = demo();
    rt.update(|s, _| s.view.day_picker = true);
    settle(&mut rt);
    let bare: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.focusable && !e.exiting && e.path.split('/').any(|p| p == "timeline-col"))
        .filter(|e| e.role.is_empty() || e.label.as_deref().is_none_or(str::is_empty))
        .map(|e| e.key.unwrap_or(e.path))
        .collect();
    assert!(bare.is_empty(), "focusable without a role or label: {bare:?}");
}
