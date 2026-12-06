//! The Matchup pane against the web's MatchupDetail, headless on the demo's fixture leagues
//! (the web's own ESPN NFL and NBA fixtures, read by the web's `readMatchup`): what it shows
//! and in what order, how wide it sits beside the list or alone, and every control from the
//! keyboard and the pointer (a cell's breakdown, the categories' toggle, the box score's side,
//! the day picker, the Summary).

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::fantasy_extras::demo;
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};

fn demo_rt(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

fn click(rt: &mut Runtime<State>, k: &str) {
    rt.click(k);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn focus(rt: &mut Runtime<State>, k: &'static str) {
    rt.update(|_, tx| tx.focus(k, true));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn open(rt: &mut Runtime<State>, id: &'static str) {
    act(rt, |s| {
        for g in demo::fixture_games(sportsline::demo::SPORTS_DAY) {
            s.tl.games.insert(g.id.clone(), g);
        }
        s.go(Tab::Fantasy);
        s.select_matchup(id.into());
    });
}

/// An element by key, the pane's first (the list's league cards share some keys).
fn el(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key)).collect();
    all.iter().find(|e| e.path.contains("matchup-pane")).or(all.first()).cloned()
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    el(rt, key).and_then(|e| e.label).unwrap_or_default()
}

/// The top of each of the pane's sections, by key.
fn top(rt: &Runtime<State>, key: &str) -> f32 {
    el(rt, key).map(|e| e.rect[1]).unwrap_or_else(|| panic!("{key} isn't in the pane"))
}

#[test]
fn a_points_matchup_reads_as_the_webs_sheet() {
    let mut rt = demo_rt((1440.0, 2600.0));
    open(&mut rt, demo::NFL);
    // The league's name, then the scoreboard pinned, the race, Starters, Bench, the source.
    assert_eq!(el(&rt, "pane-title").and_then(|e| e.text).as_deref(), Some("Gridiron Gurus"));
    let order = ["matchup-score", "race", "lineup-starters", "lineup-bench", "roster", "others", "matchup-source"];
    for w in order.windows(2) {
        assert!(top(&rt, w[0]) < top(&rt, w[1]), "{} before {}", w[0], w[1]);
    }
    assert_eq!(label(&rt, "scoreboard"), "Stafford Infection 83.3, Maye Day 114.2");
    // The Viewer's Starters in play (LAR, KC, ARI and PHI are live) light the header.
    assert!(el(&rt, "in-play-led").is_some());
    assert_eq!(el(&rt, "in-play-count").and_then(|e| e.text).as_deref(), Some("5 IN PLAY · 1 TO GO"), "the meter's middle says so");
    // A cell names the Player, their slot, team, points and projection, and the injury.
    let walker = label(&rt, "cell-1-RB-l");
    assert!(walker.starts_with("Kenneth Walker III, RB, KC, 6.3 points, projected 13.3, Questionable."), "{walker}");
    // KC has the ball: their offense is on the field; LAR's QB too.
    assert!(walker.ends_with("on the field"), "{walker}");
    assert!(label(&rt, "cell-0-QB-l").ends_with("on the field"));
    // ARI is in the red zone at LV 12.
    let wilson =
        rt.elements().into_iter().find(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Michael Wilson"))).and_then(|e| e.label);
    assert!(wilson.is_some_and(|l| l.ends_with("in the red zone")));
    // The bench lists IR at the end of the opponent's side.
    assert!(el(&rt, "bench-cell-8-IR-r").is_some() || el(&rt, "bench-cell-7-IR-r").is_some());
}

#[test]
fn a_cell_opens_its_breakdown_and_closes_it() {
    let mut rt = demo_rt((1440.0, 900.0));
    open(&mut rt, demo::NFL);
    assert!(el(&rt, "breakdown").is_none());
    click(&mut rt, "cell-0-QB-l");
    assert!(el(&rt, "breakdown").is_some_and(|e| e.label.as_deref() == Some("Matthew Stafford's breakdown")));
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::NFL].open_cell.clone()).as_deref(), Some("starters-m0"));
    // The other side's cell takes its place; Return on it closes it.
    click(&mut rt, "cell-0-QB-r");
    assert!(el(&rt, "breakdown").is_some_and(|e| e.label.as_deref() == Some("Drake Maye's breakdown")));
    press(&mut rt, Key::Enter);
    assert!(el(&rt, "breakdown").is_none(), "Return closes it again");
}

#[test]
fn a_category_matchup_reads_as_the_webs_sheet() {
    let mut rt = demo_rt((1440.0, 2600.0));
    open(&mut rt, demo::NBA);
    let order = ["matchup-score", "days", "category-bars", "box-score", "others", "matchup-source"];
    for w in order.windows(2) {
        assert!(top(&rt, w[0]) < top(&rt, w[1]), "{} before {}", w[0], w[1]);
    }
    assert!(el(&rt, "race").is_none(), "no race in a category league");
    assert!(el(&rt, "lineup-starters").is_none(), "a box score, not mirrored cells");
    assert_eq!(label(&rt, "scoreboard"), "Splash Bros Inc 6, Luka at Me Now 3");
    assert_eq!(el(&rt, "day-name").and_then(|e| e.text).as_deref(), Some("Today"));
    // The categories: the Matchup's, the toggle offering today's record.
    assert_eq!(label(&rt, "category-view-matchup"), "Matchup 6–3");
    assert_eq!(label(&rt, "category-view-day"), "Today 4–4–1");
    assert!(label(&rt, "category-REB").starts_with("REB: 121 to 134, they lead"));
    assert!(label(&rt, "category-TO").starts_with("TO (lower is better): 45 to 57, you lead"));
    click(&mut rt, "category-view-day");
    assert!(label(&rt, "category-REB").starts_with("REB: 43 to 62"), "today's figures");
    // The box score: shooting as makes/attempts; the Starters' totals; the bench dimmed.
    assert!(label(&rt, "box-row-3975").starts_with("Stephen Curry: 11/22 FG, 6/6 FT, 4 3PM"), "{}", label(&rt, "box-row-3975"));
    assert!(el(&rt, "box-totals").is_some());
    assert!(el(&rt, "box-row-4066261").is_some_and(|e| e.opacity < 0.6), "Adebayo is on the bench");
}

#[test]
fn the_box_score_shows_either_side() {
    let mut rt = demo_rt((1440.0, 2600.0));
    open(&mut rt, demo::NBA);
    assert!(el(&rt, "box-row-6583").is_none(), "the Viewer's side first");
    click(&mut rt, "box-side-opponent");
    assert!(el(&rt, "box-row-6583").is_some(), "Dončić's line");
    assert!(read(&mut rt, |s| s.fx.leagues[demo::NBA].box_opponent));
    // Arrows move along the tabs, and the choice follows.
    focus(&mut rt, "box-side-opponent");
    press(&mut rt, Key::Left);
    assert!(!read(&mut rt, |s| s.fx.leagues[demo::NBA].box_opponent));
}

#[test]
fn the_day_picker_offers_every_day_and_the_summary() {
    let mut rt = demo_rt((1440.0, 1600.0));
    open(&mut rt, demo::NBA);
    assert!(el(&rt, "day-pills").is_none());
    click(&mut rt, "day-label");
    assert!(el(&rt, "day-pills").is_some());
    for d in 80..=86 {
        assert!(el(&rt, &format!("day-pill-{d}")).is_some(), "day {d}");
    }
    click(&mut rt, "day-pill-83");
    assert_eq!(read(&mut rt, |s| s.fx.leagues[demo::NBA].day), Some(83));
    assert!(el(&rt, "day-pills").is_none(), "picking closes it");
    assert!(el(&rt, "day-83").is_some(), "that day's Lineups");
    let today = read(&mut rt, sportsline::ui::matchup::sports_today);
    let name = sportsline::ui::matchup::day_label(&nba(&mut rt), 83, today);
    assert!(label(&rt, "category-view-day").starts_with(&name), "the toggle names the day: {name}");
    assert_eq!(el(&rt, "day-name").and_then(|e| e.text), Some(name));
    // The Summary: the whole matchup's lines, no day toggle, neither arrow.
    click(&mut rt, "day-label");
    click(&mut rt, "day-pill-summary");
    assert!(read(&mut rt, |s| s.fx.leagues[demo::NBA].summary));
    assert_eq!(el(&rt, "day-name").and_then(|e| e.text).as_deref(), Some("Summary"));
    assert!(el(&rt, "category-view").is_none());
    assert!(el(&rt, "day-prev").is_some_and(|e| !e.focusable) && el(&rt, "day-next").is_some_and(|e| !e.focusable));
    assert!(
        el(&rt, "box-totals")
            .and_then(|e| rt.elements().into_iter().find(|x| x.path.starts_with(&e.path) && x.text.is_some()))
            .and_then(|e| e.text)
            .as_deref()
            == Some("MATCHUP")
    );
}

fn nba(rt: &mut Runtime<State>) -> sportsline::api::accounts::Matchup {
    read(rt, |s| {
        s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == demo::NBA)).and_then(|l| l.matchup.clone()).expect("NBA league")
    })
}

#[test]
fn the_pane_sits_wider_beside_the_list_when_theres_room_and_takes_a_narrow_window() {
    for (w, expect) in [(1440.0, Some(500.0)), (1000.0, Some(500.0)), (900.0, Some(400.0)), (760.0, None)] {
        let mut rt = demo_rt((w, 900.0));
        open(&mut rt, demo::NFL);
        let pane = el(&rt, "matchup-pane").expect("the pane");
        match expect {
            Some(width) => assert!((pane.rect[2] - width).abs() < 1.0, "{w}: {}", pane.rect[2]),
            None => {
                assert!((pane.rect[2] - w).abs() < 1.0, "{w}: alone, the window's width");
                // Alone, the sheet's measure: the content no wider than 600, centred.
                let board = el(&rt, "scoreboard").expect("scoreboard");
                assert!(board.rect[2] <= 600.5, "{}", board.rect[2]);
            }
        }
        for e in rt.elements() {
            if e.exiting
                || e.rect[2] <= 0.0
                || ["box-stats", "day-pills", "tiles", "league-row"].iter().any(|k| e.path.split('/').any(|p| p == *k))
            {
                continue;
            }
            assert!(e.rect[0] + e.rect[2] <= w + 0.5, "{w}: {} ends at {}", e.path, e.rect[0] + e.rect[2]);
        }
    }
}

#[test]
fn every_matchup_screen_fits_every_window() {
    type Setup = fn(&mut State);
    let screens: [(&str, Setup); 5] = [
        ("nfl-breakdown", |s| s.toggle_cell(demo::NFL, "starters-m4")),
        ("nba-today", |s| {
            s.set_day_view(demo::NBA, true);
            s.set_box_side(demo::NBA, true);
        }),
        ("nba-day", |s| {
            s.set_day(demo::NBA, Some(81));
            s.toggle_days(demo::NBA);
        }),
        ("nba-summary", |s| s.show_summary(demo::NBA)),
        ("nba-points", |_| {}),
    ];
    for (w, h) in [(760.0, 700.0), (1000.0, 700.0), (1280.0, 800.0), (1920.0, 1200.0)] {
        for (name, setup) in screens {
            let mut rt = demo_rt((w, h));
            let id = if name.starts_with("nfl") {
                demo::NFL
            } else if name == "nba-points" {
                demo::NBA_POINTS
            } else {
                demo::NBA
            };
            open(&mut rt, id);
            act(&mut rt, setup);
            assert!(el(&rt, "matchup-pane").is_some(), "{name}");
            for e in rt.elements() {
                if e.exiting
                    || e.rect[2] <= 0.0
                    || ["box-stats", "day-pills", "tiles", "league-row"].iter().any(|k| e.path.split('/').any(|p| p == *k))
                {
                    continue;
                }
                assert!(e.rect[0] + e.rect[2] <= w + 0.5, "{name} at {w}: {} ends at {}", e.path, e.rect[0] + e.rect[2]);
                assert!(e.rect[0] >= -0.5, "{name} at {w}: {} starts at {}", e.path, e.rect[0]);
            }
        }
    }
}
