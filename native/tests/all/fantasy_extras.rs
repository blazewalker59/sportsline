//! Headless tests of the Fantasy extras on demo data, through the real views, key routing and
//! focus: layout at several window sizes, Esc order, the Who Has? focus trap, arrows in the
//! league tabs, Return on a column header, ⌫ and ⌘N in the Matchup pane, [ and ] through a
//! category Matchup's days, and the bid's spin button.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::actions::{Budget, MoveDraft, MovePlayer};
use sportsline::api::fantasy_extras::demo;
use sportsline::app::fantasy_extras::{LeagueTab, Sort, WhoHasState};
use sportsline::app::{Load, State, Tab};
use sportsline::config::{Config, Dev};

const LEAGUE: &str = "fl_mock_1";

fn demo_rt(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<State>, k: Key) {
    key(rt, k, Mods::default());
}

fn click(rt: &mut Runtime<State>, k: &str) {
    rt.click(k);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn focus(rt: &Runtime<State>) -> Option<String> {
    rt.presented_focus_key().map(str::to_string)
}

fn pane(s: &mut State) {
    s.go(Tab::Fantasy);
    s.select_matchup(LEAGUE.into());
}

fn hoops(s: &mut State) {
    s.go(Tab::Fantasy);
    if let Load::Ready(f) = &mut s.fantasy {
        f.leagues.insert(0, demo::hoops_league());
    }
    s.select_matchup(demo::HOOPS.into());
}

fn assert_fits(rt: &Runtime<State>, width: f32, what: &str) {
    // Strips meant to scroll sideways (the Timeline's tiles, as tests/all/ui.rs).
    // The box score's stats and the day picker scroll sideways too, as the web's do.
    const SIDEWAYS: [&str; 5] = ["tiles", "league-row", "linescore", "box-stats", "day-pills"];
    for e in rt.elements() {
        if e.exiting || e.rect[2] <= 0.0 || SIDEWAYS.iter().any(|k| e.path.split('/').any(|p| p == *k)) {
            continue;
        }
        let right = e.rect[0] + e.rect[2];
        assert!(right <= width + 0.5, "{what}: {} ends at {right} past {width} ({:?})", e.path, e.text);
        assert!(e.rect[0] >= -0.5, "{what}: {} starts at {}", e.path, e.rect[0]);
    }
}

#[test]
fn the_extras_fit_every_window() {
    type Setup = fn(&mut State);
    let screens: [(&str, Setup); 9] = [
        ("race", pane),
        ("other", |s| {
            pane(s);
            s.open_other(LEAGUE, 3);
        }),
        ("day", |s| {
            hoops(s);
            s.set_day(demo::HOOPS, Some(41));
        }),
        ("activity", |s| {
            s.go(Tab::Fantasy);
            s.open_league(LEAGUE.into());
            s.select_league_tab(LEAGUE, LeagueTab::Activity);
        }),
        ("what-if", |s| {
            s.go(Tab::Fantasy);
            s.open_league(LEAGUE.into());
            s.select_league_tab(LEAGUE, LeagueTab::WhatIf);
        }),
        ("history", |s| {
            s.go(Tab::Fantasy);
            s.open_league(LEAGUE.into());
            s.select_league_tab(LEAGUE, LeagueTab::History);
        }),
        ("who-has", |s| s.offer_who_has(demo::who_has())),
        ("bid", |s| {
            pane(s);
            if let Some(Load::Ready(m)) = s.moves.get_mut(LEAGUE) {
                m.budget = Some(Budget { left: 64.0, total: 100.0, minimum: 1.0 });
            }
            s.open_move(
                LEAGUE.into(),
                MoveDraft::Claim { add: MovePlayer { espn_id: 5002, name: "Tucker Kraft".into() }, drop: None, bid: None },
            );
        }),
        ("alerts", |s| s.open_settings_tab(sportsline::app::extras::SettingsTab::Alerts)),
    ];
    for size in [(1440.0, 900.0), (1000.0, 700.0), (800.0, 600.0)] {
        for (name, setup) in screens {
            let mut rt = demo_rt(size);
            act(&mut rt, setup);
            assert_fits(&rt, size.0, &format!("{name} at {size:?}"));
        }
    }
}

#[test]
fn esc_closes_who_has_then_the_other_matchup_then_the_pane() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, |s| {
        pane(s);
        s.open_other(LEAGUE, 3);
        s.offer_who_has(demo::who_has());
    });
    assert!(rt.find("who-has-sheet").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("who-has-sheet").is_none(), "the sheet first");
    assert_eq!(read(&mut rt, |s| s.fx.who_has.state.clone()), WhoHasState::Closed, "closing unanswered passes");
    assert!(rt.find("other-back").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("other-back").is_none(), "then back to the Viewer's Matchup");
    assert!(rt.find("matchup-pane").is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.find("matchup-pane").is_none(), "then the pane");
}

#[test]
fn who_has_traps_focus_and_answers_from_the_keyboard() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, |s| s.offer_who_has(demo::who_has()));
    assert_eq!(focus(&rt).as_deref(), Some("who-has-2"), "the first team takes focus");
    let inside = ["who-has-close", "who-has-2", "who-has-3", "who-has-5", "who-has-6"];
    for _ in 0..7 {
        press(&mut rt, Key::Tab);
        let f = focus(&rt);
        assert!(f.as_deref().is_some_and(|f| inside.contains(&f)), "focus left the sheet: {f:?}");
    }
    // Arrows move among the teams; Return picks.
    act(&mut rt, |_| {});
    click(&mut rt, "who-has-3");
    let state = read(&mut rt, |s| s.fx.who_has.state.clone());
    assert!(matches!(state, WhoHasState::Answered { pick: 3, .. }), "{state:?}");
    assert_eq!(focus(&rt).as_deref(), Some("who-has-done"), "Done takes focus once answered");
    press(&mut rt, Key::Enter);
    assert!(rt.find("who-has-sheet").is_none());
}

#[test]
fn arrows_move_along_the_league_tabs_and_select() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, |s| {
        s.go(Tab::Fantasy);
        s.open_league(LEAGUE.into());
    });
    click(&mut rt, "league-tab-overview");
    press(&mut rt, Key::Right);
    assert_eq!(focus(&rt).as_deref(), Some("league-tab-activity"));
    assert_eq!(read(&mut rt, |s| s.fx.leagues[LEAGUE].tab), LeagueTab::Activity, "selection follows focus");
    assert!(rt.find("activity").is_some());
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Right);
    assert_eq!(read(&mut rt, |s| s.fx.leagues[LEAGUE].tab), LeagueTab::History);
}

#[test]
fn return_on_a_column_header_sorts_and_again_flips() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, |s| {
        s.go(Tab::Fantasy);
        s.open_league(LEAGUE.into());
        s.select_league_tab(LEAGUE, LeagueTab::WhatIf);
    });
    click(&mut rt, "what-if-col-3");
    assert_eq!(read(&mut rt, |s| s.fx.leagues[LEAGUE].what_if_sort), Some(Sort { col: 3, desc: true }));
    assert_eq!(focus(&rt).as_deref(), Some("what-if-col-3"));
    press(&mut rt, Key::Enter);
    assert_eq!(read(&mut rt, |s| s.fx.leagues[LEAGUE].what_if_sort), Some(Sort { col: 3, desc: false }));
    press(&mut rt, Key::Right);
    assert_eq!(focus(&rt).as_deref(), Some("what-if-col-4"), "arrows move along the headers");
}

#[test]
fn backspace_asks_to_drop_and_command_n_adds_from_the_pane() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, pane);
    click(&mut rt, "cell-1-RB-l");
    assert_eq!(focus(&rt).as_deref(), Some("cell-1-RB-l"));
    press(&mut rt, Key::Backspace);
    let sheet = read(&mut rt, |s| s.move_sheet.as_ref().map(|m| m.draft.clone()));
    assert!(matches!(&sheet, Some(MoveDraft::Drop { player }) if player.name == "Isiah Pacheco"), "{sheet:?}");
    press(&mut rt, Key::Escape);
    assert!(read(&mut rt, |s| s.move_sheet.is_none()), "nothing dropped without confirming");
    assert_eq!(focus(&rt).as_deref(), Some("cell-1-RB-l"), "focus is where it was");
    // The opponent's Players can't be dropped.
    click(&mut rt, "cell-1-RB-r");
    press(&mut rt, Key::Backspace);
    assert!(read(&mut rt, |s| s.move_sheet.is_none()));
    key(&mut rt, Key::Command('n'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(read(&mut rt, |s| s.players.as_ref().map(|p| p.league_id.clone())).as_deref(), Some(LEAGUE));
}

#[test]
fn brackets_step_a_category_matchup_through_its_days() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, hoops);
    // A Player's row in the box score (the web's CategoryLineup), as the keyboard's place.
    rt.update(|_, tx| tx.focus("box-row-1", true));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert_eq!(focus(&rt).as_deref(), Some("box-row-1"));
    // Today (43) first, as the web's MatchupDays opens; ] and [ a day either way.
    key(&mut rt, Key::Text("]".into()), Mods::default());
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::HOOPS].day), Some(44));
    assert!(rt.find("day-44").is_some());
    key(&mut rt, Key::Text("[".into()), Mods::default());
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::HOOPS].day), None, "back to today");
    key(&mut rt, Key::Text("[".into()), Mods::default());
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::HOOPS].day), Some(42));
    for _ in 0..5 {
        key(&mut rt, Key::Text("[".into()), Mods::default());
    }
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::HOOPS].day), Some(39), "the first day stays");
}

#[test]
fn the_bid_steps_with_arrows_and_pages_inside_the_budget() {
    let mut rt = demo_rt((1440.0, 900.0));
    act(&mut rt, |s| {
        pane(s);
        if let Some(Load::Ready(m)) = s.moves.get_mut(LEAGUE) {
            m.budget = Some(Budget { left: 64.0, total: 100.0, minimum: 1.0 });
        }
        s.open_move(
            LEAGUE.into(),
            MoveDraft::Claim { add: MovePlayer { espn_id: 5002, name: "Tucker Kraft".into() }, drop: None, bid: None },
        );
    });
    let bid = |rt: &mut Runtime<State>| {
        read(rt, |s| match s.move_sheet.as_ref().map(|m| &m.draft) {
            Some(MoveDraft::Claim { bid, .. }) => *bid,
            _ => None,
        })
    };
    assert_eq!(bid(&mut rt), Some(1));
    click(&mut rt, "bid-amount");
    press(&mut rt, Key::Up);
    assert_eq!(bid(&mut rt), Some(2));
    press(&mut rt, Key::PageUp);
    assert_eq!(bid(&mut rt), Some(12));
    press(&mut rt, Key::End);
    assert_eq!(bid(&mut rt), Some(64));
    press(&mut rt, Key::Up);
    assert_eq!(bid(&mut rt), Some(64), "no more than what's left");
    press(&mut rt, Key::Home);
    assert_eq!(bid(&mut rt), Some(1));
}
