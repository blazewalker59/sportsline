//! The phone's Fantasy: every screen at every size, and that nothing on it moves a roster.

use serde_json::json;
use sportsline::api::accounts::{Fantasy, FantasyLeaguePage, ScoringLeaders};
use sportsline::api::fantasy_extras::demo;
use sportsline::app::fantasy_extras::WhoHasState;
use sportsline::phone::league::{self, Tab};

use super::*;

const LEAGUE: &str = "fl_mock_1";

fn leagues(s: &mut State) -> &mut Fantasy {
    let Load::Ready(f) = &mut s.fantasy else { panic!("Fantasy") };
    f
}

fn page(s: &mut State) -> &mut FantasyLeaguePage {
    let Some((_, Load::Ready(p))) = &mut s.league else { panic!("a league") };
    p
}

fn show(rt: &mut Runtime<State>, id: &str, to: impl FnOnce(&mut league::Look)) {
    rt.update(|s, _| league::change(s, id, to));
    slide(rt);
}

fn home(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        nav::home(s, tx);
    });
    slide(rt);
}

/// Leaders in every shape the server sends: by position and team, and by Category.
fn leaders(categories: bool) -> ScoringLeaders {
    let p = |name: &str, mine: bool| {
        json!({ "espnId": 1, "name": name, "points": 24.6, "fantasyTeam": LONG, "mine": mine, "teamAbbrev": "PHI",
                "playerId": "pl_tatum", "starter": mine, "value": ".533", "parts": "8-15" })
    };
    let players = json!([p("Jalen Hurts", true), p(LONG, false), p("James Cook", false)]);
    let teams = json!([{ "name": LONG, "score": 101.25, "value": "1,204", "mine": false }, { "name": "Tua Legit", "score": 87.4, "value": "980", "mine": true }]);
    let cats = json!([{ "statId": 19, "label": "FG%", "reverse": false, "minimum": "5+ FGA", "players": players },
                      { "statId": 11, "label": "TO", "reverse": true, "players": players }]);
    let team_cats = json!([{ "statId": 11, "label": "TO", "reverse": true, "teams": teams }]);
    serde_json::from_value(if categories {
        json!({ "scoringPeriod": 1, "players": [], "categories": cats, "matchupCategories": cats, "teamCategories": team_cats, "matchupTeamCategories": team_cats })
    } else {
        json!({ "scoringPeriod": 1, "players": players, "teams": teams,
                "positions": [{ "positionId": 1, "players": players }, { "positionId": 2, "players": players }, { "positionId": 3, "players": players }] })
    })
    .expect("leaders")
}

/// Every list row a finger presses is as tall as one.
fn finger(rt: &Runtime<State>, key: &str) {
    let r = rect(rt, key).unwrap_or_else(|| panic!("no {key}"));
    assert!(r[3] >= 43.9, "{key} is {} tall", r[3]);
}

#[test]
fn fantasy_leagues_fit_every_phone() {
    every(|rt, _, what| {
        for names in ["", ", long names"] {
            if !names.is_empty() {
                rt.update(|s, _| {
                    let f = leagues(s);
                    f.leagues[1].enabled = false;
                    f.leagues[2].last_error = Some("ESPN refused the cookies. Connect it again on the web.".into());
                    for l in &mut f.leagues {
                        l.name = LONG.into();
                        l.team_name = Some(LONG.into());
                        if let Some(m) = &mut l.matchup {
                            (m.mine.name, m.mine.score) = (LONG.into(), 1187.44);
                        }
                    }
                });
            }
            rt.update(|s, _| s.select_scope("fantasy"));
            slide(rt);
            tap_state(rt, |s| s.setup = Some("fantasy-matchups".into()));
            if names.is_empty() {
                assert!(rect(rt, "setup-leagues").is_some(), "{what}: the demo's page has no Matchup");
            }
            tap_state(rt, |s| s.setup = None);
            assert!(rect(rt, "board").is_some(), "{what}{names}");
            assert!(rect(rt, "hero").is_none(), "{what}{names}: its cards say it already");
            open(rt, Page::Fantasy);
            for part in ["matchup-hero", "leagues", "connections"] {
                assert!(rect(rt, part).is_some(), "{what}{names}: no {part}");
            }
            fits(rt, &format!("{what}{names}, Fantasy"));
            go(rt, "leagues-edit");
            for l in ["fl_mock_1", "fl_espn_nba"] {
                finger(rt, &format!("grip-{l}"));
                finger(rt, &format!("show-{l}"));
            }
            fits(rt, &format!("{what}{names}, leagues to order"));
            go(rt, "leagues-edit");
            open(rt, Page::League(LEAGUE.into()));
            if !names.is_empty() {
                rt.update(|s, _| {
                    for r in &mut page(s).standings.as_mut().expect("standings").rows {
                        (r.name, r.ties, r.points_for) = (LONG.into(), 1.0, Some(11488.25));
                    }
                });
            }
            for categories in [false, true] {
                rt.update(|s, _| page(s).leaders = Some(leaders(categories)));
                for (teams, whole) in [(false, false), (true, true), (true, false)] {
                    show(rt, LEAGUE, |l| (l.tab, l.teams, l.whole, l.category) = (Tab::League, teams, whole, Some(11)));
                    assert!(rect(rt, "leader-list").is_some(), "{what}{names}");
                    fits(rt, &format!("{what}{names}, leaders {categories} {teams} {whole}"));
                }
            }
            let tabs = [
                (Tab::Standings, false, "standings-table"),
                (Tab::Standings, true, "what-if-table"),
                (Tab::Players, false, "available"),
                (Tab::Activity, false, "activity"),
                (Tab::History, false, "history"),
            ];
            for (tab, what_if, part) in tabs {
                show(rt, LEAGUE, |l| (l.tab, l.what_if) = (tab, what_if));
                assert!(rect(rt, part).is_some(), "{what}{names}: no {part}");
                fits(rt, &format!("{what}{names}, {part}"));
            }
            show(rt, LEAGUE, |l| l.tab = Tab::League);
            finger(rt, "who-has-switch");
            home(rt);
        }
    });
}

#[test]
fn fantasy_matchups_fit_every_phone() {
    every(|rt, _, what| {
        rt.update(|s, _| {
            for g in demo::fixture_games(sportsline::demo::SPORTS_DAY) {
                s.tl.games.insert(g.id.clone(), g);
            }
            leagues(s).leagues.push(demo::hoops_league());
        });
        for id in [LEAGUE, demo::NFL, demo::NBA, demo::NBA_POINTS, demo::HOOPS] {
            open(rt, Page::League(id.into()));
            fits(rt, &format!("{what}, {id}"));
            rt.update(|s, _| {
                s.toggle_cell(id, "starters-m0");
                s.set_box_side(id, true);
                s.set_day_view(id, true);
            });
            settle(rt);
            fits(rt, &format!("{what}, {id} opened up"));
            if id == demo::NBA {
                rt.update(|s, _| {
                    s.set_day(id, Some(83));
                    s.toggle_days(id);
                });
                slide(rt);
                fits(rt, &format!("{what}, {id} another day"));
                rt.update(|s, _| s.show_summary(id));
                slide(rt);
                fits(rt, &format!("{what}, {id} so far"));
            }
            home(rt);
        }
        rt.update(|s, _| s.offer_who_has(demo::who_has()));
        rt.update(|s, _| s.phone.fantasy.who_has_up = true);
        settle(rt);
        fits(rt, &format!("{what}, Who Has?"));
        rt.update(|s, _| s.pick_who_has(5));
        settle(rt);
        fits(rt, &format!("{what}, Who Has? answered"));
    });
}

/// A card narrows, then opens; a league, its other Matchups, a Player, and back.
#[test]
fn fantasy_opens_from_its_cards_and_the_leagues() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    tap(&mut rt, "tab-fantasy");
    assert_eq!(rt.state.scope, "fantasy");
    tap_state(&mut rt, |s| s.setup = Some("fantasy-matchups".into()));
    tap(&mut rt, "setup-leagues");
    assert_eq!(*rt.state.phone.nav.top(), Page::Fantasy);
    home(&mut rt);
    tap_state(&mut rt, |s| s.setup = None);
    let card = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.contains(LEAGUE) && k.starts_with("narrow")).expect("a card");
    tap(&mut rt, &card);
    assert!(rt.state.view.narrow.is_some() && rt.state.phone.nav.depth() == 1, "the first tap narrows");
    assert!(rect(&rt, "narrowed").is_some());
    tap(&mut rt, &card);
    let matchup = Page::League(LEAGUE.into());
    assert_eq!(*rt.state.phone.nav.top(), matchup);
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (2, 0), "it isn't one of the shared history's");
    // A figure's breakdown.
    finger(&rt, "fig-starters-m0-l");
    go(&mut rt, "fig-starters-m0-l");
    assert_eq!(rt.state.fx.leagues[LEAGUE].open_cell.as_deref(), Some("starters-m0"));
    // The league is a tab away, and another Matchup from there takes this one's place.
    go(&mut rt, "league-tab-league");
    assert_eq!((rt.state.phone.nav.top(), rt.state.phone.nav.depth()), (&matchup, 2));
    go(&mut rt, "other-3");
    assert_eq!((rt.state.phone.nav.top(), rt.state.phone.nav.depth()), (&matchup, 2));
    assert_eq!(league::tab(&rt.state, LEAGUE), Tab::Matchup);
    assert!(rect(&rt, "own-matchup").is_some());
    assert!(said(&rt).to_uppercase().contains("WADDLE WADDLE"), "{}", said(&rt));
    // The way back is there however far down it is.
    rt.update(|s, _| {
        let Some((_, Load::Ready(m))) = &mut s.fx.leagues.get_mut(LEAGUE).unwrap().other else { panic!("another") };
        whole(m);
    });
    rt.update(|_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, 300.0));
    slide(&mut rt);
    finger(&rt, "own-matchup-pinned");
    tap(&mut rt, "own-matchup-pinned");
    assert!(rect(&rt, "own-matchup-pinned").is_none() && rect(&rt, "own-matchup").is_none() && said(&rt).contains("Tua Legit"));
    // Left on another, it opens on the Viewer's own.
    rt.update(|s, _| s.open_other(LEAGUE, 5));
    home(&mut rt);
    open(&mut rt, matchup.clone());
    assert!(rect(&rt, "own-matchup").is_none());
    home(&mut rt);
    // The dock stays on the tab it was opened from.
    rt.update(|s, _| s.select_scope("fantasy"));
    settle(&mut rt);
    open(&mut rt, matchup.clone());
    let lit = |rt: &Runtime<State>| {
        let (cap, key) = (rect(rt, "dock-cap").expect("the cap"), rect(rt, "tab-fantasy").expect("the key"));
        (cap[0] + cap[2] / 2.0 - key[0] - key[2] / 2.0).abs() < 2.0
    };
    assert!(lit(&rt));
    go(&mut rt, "league-tab-players");
    assert!(lit(&rt));
    home(&mut rt);
    // The account's way there opens the same screen.
    tap(&mut rt, "account");
    tap(&mut rt, "menu-fantasy");
    assert_eq!(*rt.state.phone.nav.top(), Page::Fantasy);
    finger(&rt, &format!("league-{LEAGUE}"));
    go(&mut rt, &format!("league-{LEAGUE}"));
    assert_eq!((rt.state.phone.nav.top(), league::tab(&rt.state, LEAGUE)), (&matchup, Tab::Matchup));
    // Its tabs.
    for (key, part) in [("standings", "standings-table"), ("players", "available"), ("activity", "activity"), ("history", "history")] {
        finger(&rt, "league-tabs");
        go(&mut rt, &format!("league-tab-{key}"));
        assert!(rect(&rt, part).is_some(), "no {part}");
    }
    // Another league, whatever was read last.
    home(&mut rt);
    open(&mut rt, Page::League(demo::NBA.into()));
    assert_eq!(rt.state.league.as_ref().map(|l| l.0.as_str()), Some(demo::NBA));
    // A name opens its Player.
    home(&mut rt);
    rt.update(|s, _| leagues(s).leagues[0].matchup.as_mut().expect("one").mine.lineup[0].player_id = Some("pl_tatum".into()));
    open(&mut rt, matchup);
    go(&mut rt, "who-starters-m0");
    assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_tatum".into()));
}

/// A tab is as it was left: how far down, its search and its choices, until the screen is closed.
#[test]
fn a_leagues_tabs_are_kept_while_its_open() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let y = |rt: &Runtime<State>, key: &str| rect(rt, key).unwrap_or_else(|| panic!("no {key}"))[1];
    let to = |rt: &mut Runtime<State>, tab: &str| {
        go(rt, &format!("league-tab-{tab}"));
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    };
    open(&mut rt, Page::League(LEAGUE.into()));
    // Filled before anyone goes there.
    assert!(rt.state.players.as_ref().is_some_and(|p| p.load.ready().is_some()));
    assert!(rt.state.fx.leagues[LEAGUE].activity.ready().is_some());
    let tabs = y(&rt, "league-tabs");
    rt.update(|_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, 240.0));
    slide(&mut rt);
    assert_eq!(y(&rt, "league-tabs"), tabs, "the tabs stay");
    assert!(rect(&rt, "score-line").is_some(), "the score is pinned once its card has gone");
    let row = y(&rt, "lineup-starters");
    to(&mut rt, "league");
    assert!(rect(&rt, "score-line").is_none());
    assert!(y(&rt, "slate") > tabs, "a tab not seen yet is at its top");
    to(&mut rt, "players");
    rt.update(|s, _| s.players_search = rune::TextEdit::new("smith"));
    to(&mut rt, "standings");
    to(&mut rt, "players");
    assert_eq!(rt.state.players_search.text, "smith");
    to(&mut rt, "matchup");
    assert!((y(&rt, "lineup-starters") - row).abs() < 1.0, "{} was {row}", y(&rt, "lineup-starters"));
    assert!(rect(&rt, "score-line").is_some());
    // The tab shown goes to its top.
    to(&mut rt, "matchup");
    slide(&mut rt);
    assert!(rect(&rt, "score-line").is_none());
    // Closed and opened again: the Matchup, from its top.
    to(&mut rt, "history");
    home(&mut rt);
    open(&mut rt, Page::League(LEAGUE.into()));
    assert_eq!(league::tab(&rt.state, LEAGUE), Tab::Matchup);
    assert!(rect(&rt, "score-line").is_none());
}

/// Off-season, or not begun: the league, and no Matchup tab.
#[test]
fn a_league_without_a_matchup_opens_on_the_league() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Fantasy);
    tap_state(&mut rt, |s| {
        leagues(s).leagues.iter_mut().find(|l| l.id == LEAGUE).expect("it").matchup = None;
    });
    go(&mut rt, &format!("league-{LEAGUE}"));
    assert_eq!(league::tab(&rt.state, LEAGUE), Tab::League);
    assert!(rect(&rt, "league-tab-matchup").is_none() && rect(&rt, "league-tab-league").is_some());
}

#[test]
fn fantasy_that_cant_be_shown_says_why() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let failed = || "No connection.".to_string();
    open(&mut rt, Page::Fantasy);
    tap_state(&mut rt, |s| s.fantasy = Load::Loading);
    assert!(rect(&rt, "waiting").is_some());
    tap_state(&mut rt, |s| s.fantasy = Load::Failed(failed()));
    tap(&mut rt, "again");
    assert!(rect(&rt, "fantasy-error").is_none() && rect(&rt, "league-list").is_some());
    tap_state(&mut rt, |s| leagues(s).leagues.clear());
    assert!(rect(&rt, "no-leagues").is_some() && rect(&rt, "matchup-hero").is_none());
    // Not linked, here and under the Scope: a way to the web, and nothing about a Mac.
    tap_state(&mut rt, |s| leagues(s).linked = false);
    assert!(rect(&rt, "not-linked").is_some() && !said(&rt).contains("Mac"), "{}", said(&rt));
    home(&mut rt);
    tap_state(&mut rt, |s| {
        s.select_scope("fantasy");
        s.setup = Some("fantasy".into());
    });
    assert!(rect(&rt, "scope-setup").is_some());
    finger(&rt, "connect-main");
    rt.update(|s, _| {
        s.setup = None;
        s.load_fantasy();
    });
    // A league and its sections.
    open(&mut rt, Page::League(LEAGUE.into()));
    show(&mut rt, LEAGUE, |l| l.tab = Tab::League);
    tap_state(&mut rt, |s| s.league = Some((LEAGUE.into(), Load::Failed(failed()))));
    tap(&mut rt, "again");
    assert!(rect(&rt, "league-error").is_none() && rect(&rt, "slate").is_some());
    tap_state(&mut rt, |s| {
        let p = page(s);
        (p.standings, p.leaders) = (None, None);
    });
    assert!(rect(&rt, "no-leaders").is_none());
    show(&mut rt, LEAGUE, |l| l.tab = Tab::Standings);
    assert!(rect(&rt, "no-standings").is_some());
    show(&mut rt, LEAGUE, |l| l.tab = Tab::Activity);
    tap_state(&mut rt, |s| s.fx.leagues.get_mut(LEAGUE).expect("read").activity = Load::Failed(failed()));
    assert!(rect(&rt, "activity-error").is_some());
    tap(&mut rt, "again");
    assert!(rect(&rt, "activity").is_some());
    // One that's gone.
    home(&mut rt);
    open(&mut rt, Page::League("fl_gone".into()));
    assert!(rect(&rt, "problem").is_some());
    // A Matchup: no such week, and another that couldn't be read.
    home(&mut rt);
    open(&mut rt, Page::League(LEAGUE.into()));
    tap_state(&mut rt, |s| {
        s.open_other(LEAGUE, 3);
        s.fx.leagues.get_mut(LEAGUE).expect("read").other = Some((3, Load::Failed(failed())));
    });
    assert!(rect(&rt, "other-error").is_some());
    tap(&mut rt, "again");
    assert!(rect(&rt, "other-error").is_none() && said(&rt).to_uppercase().contains("WADDLE WADDLE"));
    tap_state(&mut rt, |s| leagues(s).leagues[0].matchup = None);
    assert_eq!(league::tab(&rt.state, LEAGUE), Tab::League);
}

/// A read that fails under what's shown leaves it, and is said only to who asked.
#[test]
fn a_failed_fantasy_reread_keeps_what_is_shown() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let offline = || sportsline::api::Error::Transport("offline".into());
    open(&mut rt, Page::Fantasy);
    tap_state(&mut rt, |s| {
        s.apply(Response::Fantasy(Err(offline())));
    });
    assert!(rect(&rt, "league-list").is_some() && rt.state.notice.is_none());
    open(&mut rt, Page::League(LEAGUE.into()));
    show(&mut rt, LEAGUE, |l| l.tab = Tab::League);
    tap_state(&mut rt, |s| {
        s.apply(Response::League(LEAGUE.into(), Err(offline())));
    });
    assert!(rect(&rt, "slate").is_some());
    // Another day's Games stay too.
    let day = || "2026-01-01".to_string();
    tap_state(&mut rt, |s| {
        s.apply(Response::Games(day(), Ok(demo::fixture_games(&day()))));
    });
    let held = rt.state.phone.fantasy.held().count();
    tap_state(&mut rt, |s| {
        s.apply(Response::Games(day(), Err(offline())));
    });
    assert!(held > 0 && rt.state.phone.fantasy.held().count() == held);
}

#[test]
fn who_has_waits_for_the_timeline_and_takes_one_guess() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Fantasy);
    rt.update(|s, _| s.offer_who_has(demo::who_has()));
    std::thread::sleep(std::time::Duration::from_millis(1300));
    slide(&mut rt);
    std::thread::sleep(std::time::Duration::from_millis(1300));
    slide(&mut rt);
    assert!(rect(&rt, "who-has-sheet").is_none(), "not over a screen");
    home(&mut rt);
    slide(&mut rt);
    finger(&rt, "who-has-5");
    tap(&mut rt, "who-has-5");
    assert!(matches!(rt.state.fx.who_has.state, WhoHasState::Answered { pick: 5, .. }));
    assert!(said(&rt).contains("Not quite. Waddle Waddle has them."), "{}", said(&rt));
    tap(&mut rt, "who-has-close");
    assert!(rect(&rt, "who-has-sheet").is_none());
}

/// ESPN sends a stat's id and no name: the breakdown names it, as the web does.
#[test]
fn a_breakdown_names_each_stat() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    rt.update(|s, _| {
        let l = leagues(s).leagues.iter_mut().find(|l| l.id == demo::NBA_POINTS).expect("the league");
        let m = l.matchup.as_mut().expect("a Matchup");
        // The fixtures name theirs, which ESPN doesn't.
        m.mine.lineup.iter_mut().flat_map(|p| &mut p.breakdown).for_each(|b| b.label = None);
    });
    open(&mut rt, Page::League(demo::NBA_POINTS.into()));
    rt.update(|s, _| s.toggle_cell(demo::NBA_POINTS, "starters-m0"));
    settle(&mut rt);
    let said = said(&rt);
    assert!(said.contains("Rebounds") && said.contains("FG made"), "{said}");
    assert!(!said.lines().any(|l| l == "Stat"), "{said}");
}

// ---------------------------------------------------------------- Wide tables

/// A category league's Available players as ESPN's NBA leagues come: fourteen columns, the longest
/// names, some we don't know.
fn category_players(tables: usize) -> sportsline::api::actions::FantasyPlayers {
    const COLUMNS: [(&str, &str, &str); 14] = [
        ("40", "MIN", "36.0"),
        ("19", "FG%", ".513"),
        ("20", "FT%", "1.000"),
        ("17", "3PM", "2.0"),
        ("6", "REB", "11.4"),
        ("3", "AST", "8.2"),
        ("2", "STL", "0.2"),
        ("1", "BLK", "1.5"),
        ("11", "TO", "0.2"),
        ("0", "PTS", "27.5"),
        ("13/14", "FG", "12.5/24.3"),
        ("15/16", "FT", "10.6/10.9"),
        ("owned", "Rost%", "97.0"),
        ("change", "+/−", "+14.0"),
    ];
    let names = ["Shai Gilgeous-Alexander", "Giannis Antetokounmpo", "Kentavious Caldwell-Pope", "Bam", LONG];
    let players: Vec<_> = (0..30)
        .map(|i| {
            let cells: serde_json::Map<_, _> = COLUMNS.iter().map(|c| (c.0.to_string(), json!(c.2))).collect();
            json!({ "espnId": i, "name": names[i % 5], "teamAbbrev": "OKC", "injury": if i % 4 == 1 { Some("DAY_TO_DAY") } else { None }, "owned": 97.0,
                    "waivers": i % 3 == 0, "playerId": if i == 3 { None } else { Some("pl_tatum") }, "cells": cells })
        })
        .collect();
    let columns: Vec<_> = COLUMNS.iter().map(|c| json!({ "key": c.0, "label": c.1, "reverse": c.0 == "11" })).collect();
    let titles = [None, Some("Pitchers")];
    let tables: Vec<_> = titles[..tables]
        .iter()
        .map(|t| json!({ "title": t, "columns": columns, "sort": "13/14", "total": 300, "players": players }))
        .collect();
    serde_json::from_value(
        json!({ "provider": "espn", "recentLabel": "Last 15", "positions": [{ "label": "PG", "ids": [1] }], "position": null,
        "span": "season", "found": 300, "tables": tables, "offset": 0, "limit": 50, "more": true }),
    )
    .unwrap()
}

fn who_is_available(rt: &mut Runtime<State>, tables: usize) {
    open(rt, Page::League(demo::NBA.into()));
    show(rt, demo::NBA, |l| l.tab = Tab::Players);
    tap_state(rt, |s| {
        let query = Default::default();
        s.players = Some(sportsline::app::act::Players {
            league_id: demo::NBA.into(),
            query,
            load: Load::Ready(category_players(tables)),
            drop: None,
        });
    });
}

/// A finger from one point to another, slowly, then let go.
pub fn drag(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.touch(1, rune::TouchPhase::Started, from.0, from.1, 1.0);
    for i in 1..=12 {
        let t = i as f32 / 12.0;
        rt.touch(1, rune::TouchPhase::Moved, from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, 1.0 + f64::from(t) * 0.4);
        rt.frame(1.0 / 60.0);
    }
    rt.touch(1, rune::TouchPhase::Ended, to.0, to.1, 1.9);
    settle(rt);
}

/// The one under this table, on the top screen.
fn within(rt: &Runtime<State>, table: &str, key: &str) -> [f32; 4] {
    let at = |e: &&rune::ElementInfo| !e.exiting && e.key.as_deref() == Some(key) && e.path.split('/').any(|p| p == table);
    rt.elements().iter().rfind(at).unwrap_or_else(|| panic!("no {key} in {table}")).rect
}

/// Every wide table a phone shows, by touch: the figures go sideways, names and page staying; a
/// finger going down moves the page and not the figures; and some of a column shows it goes on.
fn sideways(rt: &mut Runtime<State>, page: &str, table: &str, view: &str, what: &str) {
    rt.update(|_, tx| tx.scroll_into_view(table.to_string()));
    settle(rt);
    let screen = rect(rt, "root").expect("the app");
    // Under the header, not down by the dock.
    let (v, over) = (within(rt, table, view), rect(rt, page).expect("the page")[1] + 80.0);
    let at = (rt.scroll_offset_f64(page).unwrap().1 as f32 + v[1] - over).clamp(0.0, rt.scroll_max_f64(page).unwrap().1 as f32);
    let page_key = page.to_string();
    rt.update(move |_, tx| tx.scroll_to_instant(page_key, 0.0, at));
    settle(rt);
    let v = within(rt, table, view);
    let path = rt.elements().iter().rfind(|e| !e.exiting && e.key.as_deref() == Some(view) && e.path.contains(table)).unwrap().path.clone();
    let (x, max) = (rt.scroll_offset_f64(&path).expect("it scrolls").0, rt.scroll_max_f64(&path).expect("it scrolls").0);
    assert!(max > 4.0, "{what}: {table} has nothing past its edge");
    assert_eq!(x, 0.0);
    // On its first rows in sight, clear of what's pinned over the page and of the dock.
    let y = v[1].max(rect(rt, page).expect("the page")[1]) + 24.0;
    assert!(y < rect(rt, "dock").map_or(screen[3], |d| d[1]), "{what}: {table} is at {v:?}");
    let down = rt.scroll_offset_f64(page).expect("the page").1;
    drag(rt, (v[0] + v[2] - 12.0, y), ((v[0] + v[2] - 12.0 - 90.0), (y + 3.0)));
    let after = rt.scroll_offset_f64(&path).unwrap().0;
    assert!(after > 3.0, "{what}: {table} went {after} of {max}: {v:?}, y {y}, screen {screen:?}");
    assert_eq!(rt.scroll_offset_f64(page).unwrap().1, down, "{what}: {table} moved the page too");
    // To its end, and no further.
    for _ in 0..12 {
        drag(rt, (v[0] + v[2] - 12.0, y), ((v[0] + 4.0), y));
    }
    let end = rt.scroll_offset_f64(&path).unwrap().0;
    assert!((end - rt.scroll_max_f64(&path).unwrap().0).abs() < 1.0, "{what}: {table} stops at {end} of {max}");
    // Down: the page goes, the figures don't.
    let (lo, hi) = (rt.scroll_offset_f64(page).unwrap().1, rt.scroll_max_f64(page).unwrap().1);
    if hi - lo > 80.0 {
        drag(rt, (v[0] + v[2] / 2.0, y), (v[0] + v[2] / 2.0 + 3.0, y - 70.0));
        assert!(rt.scroll_offset_f64(page).unwrap().1 > lo + 20.0, "{what}: {table} holds the page");
        assert_eq!(rt.scroll_offset_f64(&path).unwrap().0, end, "{what}: {table} went sideways as the page went down");
    }
}

#[test]
fn every_wide_table_scrolls_sideways_by_touch() {
    every(|rt, _, what| {
        for tables in [1, 2] {
            who_is_available(rt, tables);
            fits(rt, &format!("{what}: {tables} tables of Players"));
            // Each row's name beside its own figures, and each heading over them, wherever they are.
            for t in 0..tables {
                let table = format!("available-table-{t}");
                sideways(rt, "league-players-scroll", &table, "figures", what);
            }
            home(rt);
        }
        // A category Matchup's Lineup.
        open(rt, Page::League(demo::NBA.into()));
        if rect(rt, "box-stats-view").is_some() {
            sideways(rt, "league-matchup-scroll", "box-score", "box-stats-view", what);
        }
        home(rt);
        // Box scores.
        let games: Vec<String> = rt.state.tl.games.keys().cloned().collect();
        let mut seen = 0;
        for id in games {
            open(rt, Page::Game(id.clone()));
            tap_state(rt, |s| {
                s.phone.games.entry(id.clone()).or_default().tab = Some(sportsline::phone::outlook::Tab::Box);
                s.game_ui_mut(&id).box_view = Some(BoxView::Away);
            });
            let tables: Vec<String> =
                rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.key.clone()).filter(|k| k.starts_with("table-")).collect();
            for t in tables {
                let path = rt.elements().iter().rfind(|e| e.key.as_deref() == Some("figures") && e.path.contains(&t)).unwrap().path.clone();
                if rt.scroll_max_f64(&path).is_some_and(|m| m.0 > 4.0) {
                    sideways(rt, "game-scroll", &t, "figures", what);
                    seen += 1;
                }
            }
            home(rt);
        }
        assert!(seen > 0 || what.starts_with("440") || what.starts_with("402"), "{what}: no box score is wider than its phone");
    });
}

#[test]
fn an_available_player_opens() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    who_is_available(&mut rt, 1);
    // A heading sorts, and the rows stay while it's asked for.
    go(&mut rt, "sort-19");
    assert_eq!(rt.state.players.as_ref().unwrap().query.sort.as_deref(), Some("19"));
    who_is_available(&mut rt, 1);
    go(&mut rt, "available-1");
    assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_tatum".into()));
}

/// From the screen's left edge, over a table: back, not sideways.
#[test]
fn a_swipe_from_the_edge_over_a_table_goes_back() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    who_is_available(&mut rt, 1);
    drag(&mut rt, (3.0, 520.0), (330.0, 524.0));
    slide(&mut rt);
    assert_ne!(*rt.state.phone.nav.top(), Page::League(demo::NBA.into()));
}

/// The NBA category Matchup, everyone in it one of ours, New York and Boston under the widest abbreviations.
fn wide_names(s: &mut State) {
    let wide = |t: &str| match t {
        "NYK" => "MEM".to_string(),
        "BOS" => "WSH".to_string(),
        t => t.to_string(),
    };
    for g in s.tl.games.values_mut() {
        g.home_team.abbreviation = wide(&g.home_team.abbreviation);
        g.away_team.abbreviation = wide(&g.away_team.abbreviation);
    }
    let l = leagues(s).leagues.iter_mut().find(|l| l.id == demo::NBA).unwrap();
    let m = l.matchup.as_mut().unwrap();
    for p in m.mine.lineup.iter_mut().chain(m.opponent.as_mut().unwrap().lineup.iter_mut()) {
        p.team_abbrev = p.team_abbrev.as_deref().map(wide);
        p.player_id = Some("pl_tatum".into());
    }
}

/// A category Matchup's names have the Roster's photos, in rows no taller, and the widest Teams still fit beside them.
#[test]
fn a_category_lineup_has_faces() {
    every(|rt, _, what| {
        rt.update(|s, _| wide_names(s));
        open(rt, Page::League(demo::NBA.into()));
        let mut playing = 0;
        for opponent in [false, true] {
            rt.update(|s, _| s.set_box_side(demo::NBA, opponent));
            slide(rt);
            let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
            let rows: Vec<_> = all.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("box-row-"))).collect();
            assert!(rows.len() >= 9, "{what}: {} rows", rows.len());
            for r in rows {
                let [x, _, w, h] = r.rect;
                assert!((h - 58.0).abs() < 0.6, "{what}: a row is {h} tall");
                let under = format!("{}/", r.path);
                let inside: Vec<_> = all.iter().filter(|e| e.path.starts_with(&under)).collect();
                let face = inside.iter().find(|e| matches!(e.test_id.as_deref(), Some("image" | "image-fallback")));
                assert!(face.is_some_and(|f| f.rect[2] >= 23.9), "{what}: {:?}'s photo is {:?}", r.key, face.map(|f| f.rect));
                for e in inside.iter().filter(|e| matches!(e.key.as_deref(), Some("box-against" | "box-standing"))) {
                    playing += 1;
                    assert!(e.rect[0] + e.rect[2] <= x + w - 1.0, "{what}: {:?} {:?} is cut at {}", e.key, e.rect, x + w);
                }
            }
        }
        assert!(playing >= 6, "{what}: {playing}");
        home(rt);
    });
}

/// Who's on the court is lit across their whole row, Starter or bench, wherever the figures are scrolled;
/// someone whose Game is only on isn't.
#[test]
fn who_is_on_the_court_is_lit() {
    every(|rt, _, what| {
        rt.update(|s, _| {
            for mut g in demo::fixture_games(sportsline::demo::SPORTS_DAY) {
                if g.id == "gm_fx_cle_mia" {
                    g.status = "live".into();
                    g.situation = serde_json::from_value(
                        json!({ "segmentLabel": "Q4 1:12", "detail": { "league": "nba", "onCourt": ["pl_demo_4066261"] } }),
                    )
                    .unwrap();
                }
                s.tl.games.insert(g.id.clone(), g);
            }
        });
        open(rt, Page::League(demo::NBA.into()));
        let part = |rt: &Runtime<State>, part: &str, id: i64| {
            let key = format!("box-{part}-{id}");
            rt.elements().into_iter().rfind(|e| !e.exiting && e.key.as_deref() == Some(&key)).expect("a row")
        };
        let label = |rt: &Runtime<State>, id: i64| part(rt, "row", id).label.expect("a label");
        for (id, lit) in [(3975, true), (3136193, true), (4066261, true), (3945, false), (4279888, false), (4433134, false)] {
            let (name, figures) = (part(rt, "row", id), part(rt, "line", id));
            assert_eq!(name.fill, figures.fill, "{what}: {id}'s two halves");
            assert_eq!(name.fill.a > 0.0, lit, "{what}: {id}");
            assert!((name.rect[1] - figures.rect[1]).abs() < 0.1 && (name.rect[3] - figures.rect[3]).abs() < 0.1, "{what}: {id}");
        }
        assert!(label(rt, 3975).starts_with("Stephen Curry, on the court: 36 MIN"), "{what}: {}", label(rt, 3975));
        assert!(label(rt, 4066261).starts_with("Bam Adebayo (bench), on the court: "), "{what}: {}", label(rt, 4066261));
        // Durant's Game is on; Morant's is over; Barnes has none.
        for id in [3945, 4279888, 4433134] {
            assert!(!label(rt, id).contains("court"), "{what}: {}", label(rt, id));
        }
        rt.update(|s, _| s.show_summary(demo::NBA));
        slide(rt);
        assert!(!label(rt, 3975).contains("court"), "{what}: the whole matchup is no moment");
        home(rt);
    });
}

/// A tap on a photo, or a name, opens the Player; a finger that moves doesn't.
#[test]
fn a_category_lineups_faces_open_their_players() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let league = Page::League(demo::NBA.into());
    for (along, moves) in [(20.0, false), (90.0, false), (20.0, true)] {
        home(&mut rt);
        rt.update(|s, _| wide_names(s));
        open(&mut rt, league.clone());
        rt.update(|_, tx| tx.scroll_into_view("box-row-3945"));
        slide(&mut rt);
        let r = rect(&rt, "box-row-3945").expect("Durant");
        let at = (r[0] + along, r[1] + r[3] / 2.0);
        if moves {
            drag(&mut rt, at, (at.0 + 120.0, at.1 + 3.0));
            slide(&mut rt);
            assert_eq!(*rt.state.phone.nav.top(), league, "sideways");
            drag(&mut rt, at, (at.0 + 3.0, at.1 - 120.0));
            slide(&mut rt);
            assert_eq!(*rt.state.phone.nav.top(), league, "down the page");
        } else {
            rt.touch(1, rune::TouchPhase::Started, at.0, at.1, 1.0);
            rt.touch(1, rune::TouchPhase::Ended, at.0, at.1, 1.05);
            slide(&mut rt);
            assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_tatum".into()), "{along} along");
        }
    }
}

// ---------------------------------------------------------------- From one Matchup to the next

/// A finger down at `at`, moved in steps to `by` from there, and still down.
fn hold(rt: &mut Runtime<State>, at: (f32, f32), by: (f32, f32)) {
    rt.touch(1, rune::TouchPhase::Started, at.0, at.1, 1.0);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        rt.touch(1, rune::TouchPhase::Moved, at.0 + by.0 * t, at.1 + by.1 * t, 1.0 + 0.03 * i as f64);
        rt.frame(1.0 / 60.0);
    }
}

fn let_go(rt: &mut Runtime<State>, at: (f32, f32), by: (f32, f32)) {
    // Held still a moment: how far it went decides, not how fast.
    rt.touch(1, rune::TouchPhase::Moved, at.0 + by.0, at.1 + by.1, 1.6);
    rt.touch(1, rune::TouchPhase::Ended, at.0 + by.0, at.1 + by.1, 1.65);
    slide(rt);
    slide(rt);
}

/// The demo's other Lineups are four deep: as long as a real one.
fn whole(m: &mut sportsline::api::accounts::Matchup) {
    for side in std::iter::once(&mut m.mine).chain(m.opponent.as_mut()) {
        side.lineup = side.lineup.iter().cycle().take(14).cloned().collect();
    }
}

fn team(rt: &Runtime<State>) -> Option<i64> {
    rt.state.fx.leagues[LEAGUE].other_team()
}

#[test]
fn a_swipe_goes_to_the_leagues_next_matchup() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    let all = rt.state.matchups_of(LEAGUE);
    assert!(all.len() >= 3 && all[0].is_none(), "{all:?}");
    let e = &rt.state.fx.leagues[LEAGUE];
    assert!(e.beside.contains_key(&all[1].unwrap()), "the next is read before it's asked for");
    let tabs = rect(&rt, "league-tabs").unwrap();
    let score = rect(&rt, "matchup-score").unwrap();
    let at = (PHONE.0.0 - 60.0, score[1] + 60.0);

    // It follows the finger, with the next right behind it; the tabs stay.
    hold(&mut rt, at, (-150.0, 6.0));
    let next = format!("matchup-{}", all[1].unwrap());
    let (own, beside) = (rect(&rt, "matchup-own").unwrap(), rect(&rt, &next).expect("the next is there"));
    assert!((own[0] - (16.0 - 150.0)).abs() < 12.0, "{own:?}");
    assert!((beside[0] - own[0] - PHONE.0.0).abs() < 1.0, "{beside:?} after {own:?}");
    assert_eq!(rect(&rt, "league-tabs").unwrap(), tabs);
    // Not far enough: back.
    let_go(&mut rt, at, (-90.0, 6.0));
    assert_eq!(team(&rt), None);
    assert!((rect(&rt, "matchup-own").unwrap()[0] - 16.0).abs() < 0.5 && rect(&rt, &next).is_none(), "and nothing's left beside it");

    // Far enough: there, read, and the one after it is read ahead.
    for want in &all[1..] {
        hold(&mut rt, at, (-240.0, 6.0));
        let_go(&mut rt, at, (-240.0, 6.0));
        assert_eq!(team(&rt), *want);
        let key = format!("matchup-{}", want.unwrap());
        assert!((rect(&rt, &key).unwrap()[0] - 16.0).abs() < 0.5, "{:?}", rect(&rt, &key));
        assert!(rect(&rt, "matchup-score").is_some() && rect(&rt, "waiting").is_none(), "it has its score");
    }
    // And back, then all the way back at once.
    hold(&mut rt, (60.0, at.1), (240.0, 6.0));
    let_go(&mut rt, (60.0, at.1), (240.0, 6.0));
    assert_eq!(team(&rt), all[all.len() - 2]);
    tap(&mut rt, "own-matchup");
    slide(&mut rt);
    assert_eq!(team(&rt), None);
    assert!((rect(&rt, "matchup-own").unwrap()[0] - 16.0).abs() < 0.5);
}

/// Down the page is the page's; from the screen's edge is Back; and a finger that lands on a card moves the Matchup, not the card.
#[test]
fn a_swipe_between_matchups_leaves_the_others_alone() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    rt.update(|s, _| {
        for (load, _) in s.fx.leagues.get_mut(LEAGUE).unwrap().beside.values_mut() {
            let Load::Ready(m) = load else { panic!("read") };
            whole(m);
        }
    });
    let at = (PHONE.0.0 / 2.0, PHONE.0.1 * 0.7);
    for _ in 0..2 {
        drag(&mut rt, at, (at.0 + 12.0, at.1 - 200.0));
        slide(&mut rt);
    }
    let y = rt.scroll_offset_f64("league-matchup-scroll").unwrap().1;
    assert!(y > 100.0 && team(&rt).is_none(), "{y}");
    // Sideways on a Lineup's row, down the page: the next one, as far down.
    hold(&mut rt, (330.0, at.1), (-250.0, 8.0));
    let_go(&mut rt, (330.0, at.1), (-250.0, 8.0));
    assert!(team(&rt).is_some());
    assert!((rt.scroll_offset_f64("league-matchup-scroll").unwrap().1 - y).abs() < 1.0, "as far down as it was");
    assert_eq!(*rt.state.phone.nav.top(), Page::League(LEAGUE.into()), "nothing under the finger was pressed");
    assert!(rect(&rt, "own-matchup-pinned").is_some(), "the score and the way back are pinned");
    // From the edge.
    hold(&mut rt, (4.0, at.1), (300.0, 4.0));
    let_go(&mut rt, (4.0, at.1), (300.0, 4.0));
    assert_eq!(*rt.state.phone.nav.top(), Page::Home);
}

/// A category Matchup's figures are scrolled by a finger on them; one anywhere else changes the Matchup.
#[test]
fn a_finger_on_the_figures_scrolls_them() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    rt.update(|s, _| {
        let others = leagues(s).leagues.iter().find(|l| l.id == LEAGUE).unwrap().matchup.as_ref().unwrap().others.clone();
        leagues(s).leagues.iter_mut().find(|l| l.id == demo::NBA).unwrap().matchup.as_mut().unwrap().others = others;
    });
    open(&mut rt, Page::League(demo::NBA.into()));
    rt.update(|_, tx| tx.scroll_into_view("box-row-3945"));
    slide(&mut rt);
    // Clear of the dock and of the light over it.
    let down = rt.scroll_offset_f64("league-matchup-scroll").unwrap().1 as f32 + 300.0;
    rt.update(move |_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, down));
    slide(&mut rt);
    let (row, view) = (rect(&rt, "box-row-3945").unwrap(), rect(&rt, "box-stats-view").unwrap());
    let y = row[1] + row[3] / 2.0;
    let other = |rt: &Runtime<State>| rt.state.fx.leagues[demo::NBA].other_team();
    let path = rt.elements().iter().rfind(|e| !e.exiting && e.key.as_deref() == Some("box-stats-view")).unwrap().path.clone();
    let along = |rt: &Runtime<State>| rt.scroll_offset_f64(&path).unwrap().0;
    // On a figure, and on a name, which is as much the table; and at its end it's still the table's.
    for x in [view[0] + view[2] - 20.0, row[0] + row[2] - 10.0, view[0] + view[2] - 20.0, view[0] + view[2] - 20.0] {
        let was = along(&rt);
        hold(&mut rt, (x, y), (-120.0, 4.0));
        let_go(&mut rt, (x, y), (-120.0, 4.0));
        let max = rt.scroll_max_f64(&path).unwrap().0;
        let dock = rect(&rt, "dock").unwrap();
        assert!(along(&rt) > was || max - was < 1.0, "{was} to {} of {max}, from {x}, {y}; row {row:?}, dock {dock:?}", along(&rt));
        assert_eq!(other(&rt), None, "at {x}");
    }
    // Over the categories, the Matchup.
    rt.update(|_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, 0.0));
    slide(&mut rt);
    hold(&mut rt, (330.0, 420.0), (-250.0, 4.0));
    let_go(&mut rt, (330.0, 420.0), (-250.0, 4.0));
    assert!(other(&rt).is_some());
}

/// The names close up by as much as the figures move, to a photo and a last name, and open out again.
#[test]
fn names_close_up_as_the_figures_scroll() {
    every(|rt, (w, _), what| {
        rt.update(|s, _| wide_names(s));
        open(rt, Page::League(demo::NBA.into()));
        let path = rt.elements().iter().rfind(|e| !e.exiting && e.key.as_deref() == Some("box-stats-view")).unwrap().path.clone();
        let names = |rt: &Runtime<State>| rect(rt, "box-names").unwrap();
        let first = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("box-col-19")).map(|e| e.rect[0]);
        let (wide, col) = (names(rt), first(rt));
        for x in [15.0, 300.0] {
            let to = path.clone();
            rt.update(move |_, tx| tx.scroll_to_instant(to, x, 0.0));
            settle(rt);
            let now = names(rt);
            let gone = rt.scroll_offset_f64(&path).unwrap().0 as f32;
            assert!((now[0] - wide[0]).abs() < 0.6, "{what}: they stay at the left: {now:?}");
            if x < 20.0 {
                assert!((wide[2] - now[2] - gone).abs() < 1.0, "{what}: {} for {gone}", wide[2] - now[2]);
                if let (Some(a), Some(b)) = (col, first(rt)) {
                    assert!((a - b - gone).abs() < 1.0, "{what}: the figures are under the finger");
                }
            } else {
                assert!(wide[2] - now[2] >= 20.0 && now[2] >= 90.0, "{what}: {} of {}", now[2], wide[2]);
            }
        }
        let to = path.clone();
        rt.update(move |_, tx| tx.scroll_to_instant(to, 0.0, 0.0));
        settle(rt);
        assert_eq!(names(rt), wide, "{what}, {w}");
        home(rt);
    });
}

/// Ten Players on the screen before it's scrolled, on an ordinary phone at the ordinary text size; and
/// further down only the search, the filters and the headings stay.
#[test]
fn available_players_are_close_together() {
    every(|rt, (w, _), what| {
        who_is_available(rt, 1);
        let dock = rect(rt, "dock").unwrap()[1];
        let rows = |rt: &Runtime<State>| -> Vec<[f32; 4]> {
            let all = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("available-") && !k.contains("table")));
            all.map(|e| e.rect).collect()
        };
        let whole = rows(rt).iter().filter(|r| r[1] + r[3] <= dock).count();
        assert!(!(what.starts_with("402") && what.ends_with("text 1")) || whole >= 10, "{what}: {whole}");
        assert!(rows(rt).iter().all(|r| r[3] >= 44.0), "{what}: a name is as tall as a finger");
        let bar = rect(rt, "players-bar").unwrap();
        assert!(bar[0] <= 0.5 && bar[2] >= w / 1.31 - 1.0, "{what}: {bar:?}");
        rt.update(|_, tx| tx.scroll_to_instant("league-players-scroll", 0.0, 400.0));
        settle(rt);
        let (top, bar, head) =
            (rect(rt, "league-players-scroll").unwrap()[1], rect(rt, "players-bar").unwrap(), rect(rt, "sort-40").unwrap());
        assert!((bar[1] - top).abs() < 0.6, "{what}: the filters are at {bar:?}, under {top}");
        assert!((head[1] - bar[1] - bar[3]).abs() < 0.6, "{what}: the headings are at {head:?}, under {bar:?}");
        assert!(rect(rt, "league-tabs").unwrap()[1] < top, "{what}: the tabs have gone up");
        home(rt);
    });
}

/// The search is a key until it's wanted, and then says what was looked for.
#[test]
fn the_player_search_opens_and_closes() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    who_is_available(&mut rt, 1);
    assert!(rect(&rt, "players-search").is_none());
    tap(&mut rt, "players-search-open");
    assert!(rect(&rt, "players-search").is_some() && rect(&rt, "positions").is_none());
    tap(&mut rt, "players-search-close");
    assert!(rect(&rt, "players-search").is_none() && rect(&rt, "positions").is_some());
    tap_state(&mut rt, |s| s.players.as_mut().unwrap().query.q = "mccollum".into());
    assert!(said(&rt).contains("mccollum"));
    tap(&mut rt, "players-search-clear");
    assert!(rt.state.players.as_ref().unwrap().query.q.is_empty() && rect(&rt, "players-searched").is_none());
}

/// A points Matchup's race is one line, from edge to edge; a category one has none.
#[test]
fn the_race_is_one_line_edge_to_edge() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    let line = rect(&rt, "race-line").unwrap();
    assert!(line[0].abs() < 1.0 && (line[2] - PHONE.0.0).abs() < 1.0, "{line:?}");
    assert!(rect(&rt, "race-toggle").is_none() && rect(&rt, "lineup-starters").unwrap()[1] < PHONE.0.1);
    home(&mut rt);
    open(&mut rt, Page::League("fl_espn_nba".into()));
    assert!(rect(&rt, "race-line").is_none());
}

/// The tabs clear of the header over them and the score under them (docs/design/iphone.md, "Headers and tabs"), and the
/// score says each thing once.
#[test]
fn tabs_have_room() {
    every(|rt, _, what| {
        for id in [LEAGUE, demo::NBA] {
            open(rt, Page::League(id.into()));
            let at = |key: &str| rect(rt, key).unwrap_or_else(|| panic!("{what}, {id}: no {key}"));
            let (back, tabs, score) = (at("back"), at("league-tabs"), at("scoreboard"));
            // The Back key's cap is 4 inside what's pressed.
            let (over, under) = (tabs[1] - (back[1] + back[3] - 4.0), score[1] - (tabs[1] + tabs[3]));
            assert!(over >= 15.5 && under >= 15.5, "{what}, {id}: {over} over the tabs, {under} under");
            assert_eq!(rect(rt, "matchup-split").is_some(), id == demo::NBA, "{what}, {id}");
            home(rt);
        }
    });
}

/// How far the row of Matchups stands from where the one in view belongs, a frame at a time.
fn trace(rt: &mut Runtime<State>, path: &[(f32, f32)], t0: f64, after: usize) -> Vec<f32> {
    let mut out = vec![];
    let seen = |rt: &Runtime<State>| {
        let all: Vec<f32> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|k| {
                        k.starts_with("matchup-own")
                            || k.strip_prefix("matchup-").is_some_and(|t| t.starts_with(|c: char| c.is_ascii_digit()))
                    })
            })
            .map(|e| e.rect[0])
            .collect();
        all.into_iter().min_by(|a, b| (a - 16.0).abs().total_cmp(&(b - 16.0).abs())).unwrap() - 16.0
    };
    rt.touch(1, rune::TouchPhase::Started, path[0].0, path[0].1, t0);
    rt.frame(1.0 / 60.0);
    out.push(seen(rt));
    for (i, p) in path.iter().enumerate().skip(1) {
        rt.touch(1, rune::TouchPhase::Moved, p.0, p.1, t0 + i as f64 / 60.0);
        rt.frame(1.0 / 60.0);
        out.push(seen(rt));
    }
    let l = path[path.len() - 1];
    rt.touch(1, rune::TouchPhase::Ended, l.0, l.1, t0 + path.len() as f64 / 60.0);
    for _ in 0..after {
        rt.frame(1.0 / 60.0);
        out.push(seen(rt));
    }
    out
}

fn flick(sign: f32) -> Vec<(f32, f32)> {
    (0..8).map(|i| (200.0 + sign * 22.0 * i as f32, 300.0)).collect()
}

/// Every frame of it: with the finger while it's down, on from there when it's let go, and to rest
/// without ever turning back.
fn smooth(frames: &[f32], sign: f32, what: &str) {
    let w = PHONE.0.0;
    // One page's place is the same as the next one's, a screen on.
    let way = |a: f32, b: f32| (b - a + w * 1.5).rem_euclid(w) - w * 0.5;
    for (i, f) in frames.windows(2).enumerate() {
        let d = way(f[0], f[1]) * sign;
        assert!((-0.6..70.0).contains(&d), "{what}: {d} at frame {i} of {frames:.0?}");
    }
    assert!(frames.last().unwrap().abs() < 0.6, "{what}: at rest {frames:.0?}");
}

#[test]
fn the_matchups_go_round() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    let all = rt.state.matchups_of(LEAGUE);
    let mut t = 1.0;
    for sign in [1.0, -1.0] {
        // More than once round, resting on each.
        for n in 1..=all.len() + 1 {
            smooth(&trace(&mut rt, &flick(sign), t, 45), sign, &format!("{n} on, {sign}"));
            let n = n as i64 * -(sign as i64) + if sign < 0.0 { -(all.len() as i64 + 1) } else { 0 };
            assert_eq!(team(&rt), all[n.rem_euclid(all.len() as i64) as usize]);
            assert!(rect(&rt, "waiting").is_none() && rect(&rt, "matchup-score").is_some());
            t += 2.0;
        }
        assert_eq!(team(&rt), if sign > 0.0 { all[all.len() - 1] } else { None });
    }
    // One after another before the last has come to rest: each is taken from where it is.
    for sign in [-1.0, 1.0] {
        let mut frames = vec![];
        for _ in 0..all.len() * 10 - 1 {
            frames.extend(trace(&mut rt, &flick(sign), t, 5));
            t += 0.3;
        }
        frames.extend(trace(&mut rt, &flick(sign), t, 45));
        smooth(&frames, sign, "fast");
        t += 2.0;
    }
    assert_eq!(team(&rt), None);
    // Let go too soon, at the first: back the way it came, and still the first.
    let frames = trace(&mut rt, &(0..12).map(|i| (100.0 + 60.0 * (i as f32 / 4.0).min(1.0), 300.0)).collect::<Vec<_>>(), t, 45);
    assert!(
        team(&rt).is_none() && frames.last().unwrap().abs() < 0.6 && frames.windows(2).all(|f| (f[1] - f[0]).abs() < 30.0),
        "{frames:.0?}"
    );
    // Touched on its way, and let go: it goes on to where it was going.
    trace(&mut rt, &flick(-1.0), t + 2.0, 4);
    trace(&mut rt, &[(200.0, 300.0), (200.0, 300.0)], t + 2.3, 45);
    assert_eq!(team(&rt), all[1]);
}

/// Of two, the other comes in from the side it's swiped from; of one, nothing moves.
#[test]
fn a_league_of_two_matchups_or_one() {
    for others in [1, 0] {
        let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
        rt.update(|s, _| {
            let l = leagues(s).leagues.iter_mut().find(|l| l.id == LEAGUE).unwrap();
            l.matchup.as_mut().unwrap().others.as_mut().unwrap().truncate(others);
        });
        open(&mut rt, Page::League(LEAGUE.into()));
        let all = rt.state.matchups_of(LEAGUE);
        assert_eq!(all.len(), others + 1);
        let mut t = 1.0;
        for (n, sign) in [1.0, 1.0, -1.0, -1.0, -1.0].into_iter().enumerate() {
            let frames = trace(&mut rt, &flick(sign), t, 45);
            t += 2.0;
            if others == 0 {
                assert!(frames.iter().all(|x| x.abs() < 0.1), "{frames:?}");
                assert!(rect(&rt, "matchup-place").is_none());
            } else {
                smooth(&frames, sign, "of two");
                assert_eq!(team(&rt), all[(n + 1) % 2]);
            }
        }
    }
}

/// Reduce Motion: it's under the finger while it's held, and then there at once. VoiceOver's own way goes round too.
#[test]
fn the_matchups_go_round_without_motion() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    rt.set_system_reduced_motion(true);
    open(&mut rt, Page::League(LEAGUE.into()));
    let all = rt.state.matchups_of(LEAGUE);
    let frames = trace(&mut rt, &flick(1.0), 1.0, 5);
    assert_eq!(team(&rt), all[all.len() - 1]);
    assert!(frames[7].abs() > 100.0 && frames[8..].iter().all(|x| x.abs() < 0.6), "{frames:.0?}");
    for (by, want) in [(1, all[0]), (1, all[1]), (-1, all[0]), (-1, all[all.len() - 1])] {
        rt.update(|s, tx| sportsline::phone::matchup::turn(s, LEAGUE, by, tx));
        settle(&mut rt);
        assert_eq!(team(&rt), want);
        assert!((rect(&rt, "matchup-score").unwrap()[0]) >= 0.0 && rect(&rt, "waiting").is_none());
    }
}

/// When each plays next is whole beside their photo on every phone and text size, with the names opened
/// out and closed up, and doesn't cost a row.
#[test]
fn a_players_next_game_is_never_cut() {
    every(|rt, _, what| {
        who_is_available(rt, 1);
        let day = sportsline::ui::matchup::sports_today(&rt.state);
        let at = |days: i64, minutes: i64| {
            let day = (day + chrono::Duration::days(days)).and_hms_opt(5, 0, 0).unwrap().and_utc();
            (day + chrono::Duration::minutes(minutes)).timestamp_millis()
        };
        tap_state(rt, |s| {
            let lands = json!({ "enabled": true, "roster": [], "budget": null, "landsOn": { "period": 40, "date": null, "isNow": true }, "moves": [] });
            s.moves.insert(demo::NBA.into(), Load::Ready(serde_json::from_value(lands).unwrap()));
            let Load::Ready(p) = &mut s.players.as_mut().unwrap().load else { panic!("Players") };
            for (i, p) in p.tables[0].players.iter_mut().enumerate() {
                let (days, minutes, home) = [(0, 22 * 60 + 30, true), (1, 19 * 60, false), (9, 19 * 60, false), (0, 0, true)][i % 4];
                p.waivers = false;
                p.next_game = (i % 4 < 3).then(|| {
                    let g = json!({ "startsAt": at(days, minutes), "opponent": "WSH", "home": home, "tbd": false });
                    serde_json::from_value(g).unwrap()
                });
            }
        });
        let fits = |rt: &Runtime<State>, when: &str| {
            let all = rt.elements();
            let games: Vec<_> = all.iter().filter(|e| !e.exiting && e.key.as_deref() == Some("next-game")).collect();
            assert!(games.len() > 6, "{what}: {}", games.len());
            for g in games {
                let who = all
                    .iter()
                    .rfind(|e| {
                        g.path.starts_with(&format!("{}/", e.path))
                            && e.key.as_deref().is_some_and(|k| k.starts_with("available-") && !k.contains("table"))
                    })
                    .unwrap();
                assert!(g.rect[0] + g.rect[2] <= who.rect[0] + who.rect[2] + 0.6, "{what}, {when}: {:?} in {:?}", g.rect, who.rect);
            }
        };
        fits(rt, "open");
        let path = rt
            .elements()
            .iter()
            .rfind(|e| !e.exiting && e.key.as_deref() == Some("figures") && e.path.contains("available"))
            .unwrap()
            .path
            .clone();
        rt.update(move |_, tx| tx.scroll_to_instant(path, 300.0, 0.0));
        settle(rt);
        fits(rt, "closed up");
        home(rt);
    });
}

/// Gives the list's first three Players a team: the Viewer's, another's, and one with no known name.
fn roster_three(s: &mut State) {
    let p = s.players.as_mut().unwrap();
    p.query.everyone = true;
    let Load::Ready(d) = &mut p.load else { panic!() };
    d.who = Some("all".into());
    let owners = [(Some("Dunk Dynasty"), true), (Some("Rim Reapers of the Eastern Seaboard"), false), (None, false)];
    for (x, (team, mine)) in d.tables[0].players.iter_mut().zip(owners) {
        let team = team.map(str::to_string);
        (x.waivers, x.rostered_by) = (false, Some(sportsline::api::actions::RosteredBy { team, mine }));
    }
}

/// A rostered Player is in the list with whose they are, in words and to VoiceOver, at every size;
/// the rows of the names and the figures stay in step.
#[test]
fn a_rostered_player_says_whose_they_are() {
    every(|rt, _, what| {
        who_is_available(rt, 1);
        tap_state(rt, roster_three);
        let all = rt.elements();
        let rows: Vec<_> = all
            .iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("available-") && !k.contains("table")))
            .collect();
        let label = |i: usize| rows[i].label.clone().unwrap_or_default();
        assert!(label(0).contains("on your team, Dunk Dynasty"), "{what}: {}", label(0));
        assert!(label(1).contains("rostered by Rim Reapers"), "{what}: {}", label(1));
        assert!(label(2).contains("rostered") && !label(2).contains("by"), "{what}: {}", label(2));
        assert!(label(3).contains("available") || label(3).contains("waivers"), "{what}: {}", label(3));
        let owners: Vec<_> = all.iter().filter(|e| !e.exiting && e.key.as_deref() == Some("rostered-by")).collect();
        assert_eq!(owners.len(), 3, "{what}");
        for (o, r) in owners.iter().zip(&rows) {
            let (o, r) = (o.rect, r.rect);
            assert!(o[1] >= r[1] && o[1] + o[3] <= r[1] + r[3] + 0.6 && o[0] + o[2] <= r[0] + r[2] + 0.6, "{what}: {o:?} in {r:?}");
        }
        home(rt);
    });
}

/// The list starts with everyone, and one tap leaves the available ones; a slot to fill starts there.
/// A server that can't say who's rostered isn't asked to look as if it had.
#[test]
fn everyone_or_only_who_is_available() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    show(&mut rt, LEAGUE, |l| l.tab = Tab::Players);
    who_is_available(&mut rt, 1);
    assert!(rect(&rt, "only-available").is_none(), "an older server");
    tap_state(&mut rt, roster_three);
    tap(&mut rt, "only-available");
    assert!(!rt.state.players.as_ref().unwrap().query.everyone);
    who_is_available(&mut rt, 1);
    tap_state(&mut rt, |s| {
        roster_three(s);
        let Load::Ready(d) = &mut s.players.as_mut().unwrap().load else { panic!() };
        d.rostered_missing = true;
    });
    assert!(rect(&rt, "rostered-missing").is_some());
}

/// The demo's league: rostered Players first, no key to add them, and the search finds one.
#[test]
fn a_search_finds_a_rostered_player() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::League(LEAGUE.into()));
    show(&mut rt, LEAGUE, |l| l.tab = Tab::Players);
    tap_state(&mut rt, |s| s.browse_players(LEAGUE));
    settle(&mut rt);
    assert!(rt.state.players.as_ref().unwrap().query.everyone, "everyone, to begin with");
    tap_state(&mut rt, |s| s.query_players(|q| q.q = "mahomes".into()));
    settle(&mut rt);
    let label = rt.elements().into_iter().rfind(|e| e.key.as_deref() == Some("available-4100")).unwrap().label.unwrap();
    assert!(label.contains("Patrick Mahomes") && label.contains("rostered by Bijan Mustard"), "{label}");
    assert!(rect(&rt, "move-4100").is_none(), "nobody can add him");
}

/// A Player's page names every league a team has them in once, theirs and others', and the ones that
/// couldn't be checked.
#[test]
fn a_player_page_says_who_has_them_everywhere() {
    every(|rt, _, what| {
        let id = "pl_allen";
        open(rt, Page::Player(id.into()));
        tap_state(rt, |s| {
            let Some(sportsline::app::entity::Entity::Player(p)) = s.pane.stack.last_mut().map(|e| &mut e.entity) else {
                panic!("the Player")
            };
            let Load::Ready(p) = &mut p.screen else { panic!("read") };
            let league = |id: &str, name: &str| sportsline::api::players::RosterLeague {
                id: id.into(),
                sport: "football".into(),
                name: name.into(),
            };
            let on = |l, team: &str, mine| sportsline::api::players::PlayerRoster { league: l, team: team.into(), mine };
            let first = p.fantasy.first().map(|e| e.league.id.clone()).unwrap_or_default();
            p.rosters.teams = vec![
                on(league(&first, "Same league"), "Not twice", true),
                on(league("fl_a", "Work League"), "Endzone FC", true),
                on(league("fl_b", "Dynasty of the Unreasonably Long Names"), "The Other Team With A Long Name", false),
            ];
            p.rosters.unread = vec!["Old League".into()];
        });
        let labels: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.label).collect();
        let said = format!("{}\n{}", said(rt), labels.join("\n"));
        assert!(!said.contains("Not twice"), "{what}");
        assert!(said.contains("Yours, Endzone FC, Work League") && said.contains("Rostered, The Other Team"), "{what}: {said}");
        assert!(said.contains("Couldn’t check who has them in Old League"), "{what}");
        let (r, w) = (rect(rt, "rostered-in-fl_b").unwrap(), rect(rt, "root").unwrap()[2]);
        assert!(r[0] >= 0.0 && r[0] + r[2] <= w + 0.6 && r[3] >= 44.0, "{what}: {r:?}");
        home(rt);
    });
}

/// "Rostered" and the team are each whole beside one another, or on lines of their own.
#[test]
fn whose_they_are_is_never_run_together() {
    every(|rt, _, what| {
        who_is_available(rt, 1);
        tap_state(rt, roster_three);
        let all = rt.elements();
        for team in ["Dunk Dynasty", "Rim Reapers of the Eastern Seaboard"] {
            let t = all.iter().rfind(|e| !e.exiting && e.text.as_deref() == Some(team)).unwrap_or_else(|| panic!("{what}: {team}"));
            let owner = t.path.rfind("rostered-by").map(|i| &t.path[..i]).unwrap();
            let word = all
                .iter()
                .rfind(|e| {
                    !e.exiting
                        && e.path.starts_with(owner)
                        && e.text.as_deref().is_some_and(|x| x.starts_with("Rostered") || x.starts_with("Yours"))
                })
                .unwrap();
            let (w, t) = (word.rect, t.rect);
            assert!(w[0] + w[2] <= t[0] + 0.6 || w[1] + w[3] <= t[1] + 0.6, "{what}: {w:?} runs into {t:?}");
        }
        home(rt);
    });
}

// ---------------------------------------------------------------- A day still to come

/// The NBA category Matchup tomorrow: GSW, CLE and the rest as the demo's schedule has them.
fn tomorrow(rt: &mut Runtime<State>) {
    open(rt, Page::League(demo::NBA.into()));
    rt.update(|s, _| s.set_day(demo::NBA, Some(86)));
    slide(rt);
}

fn row_said(rt: &Runtime<State>, p: &sportsline::api::accounts::LineupPlayer) -> String {
    let key = format!("box-row-{}", p.espn_id.unwrap());
    let all = rt.elements();
    let e = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("no {key}"));
    e.label.clone().unwrap_or_default()
}

fn in_lineup(rt: &Runtime<State>) -> Vec<sportsline::api::accounts::LineupPlayer> {
    let day = rt.state.fx.leagues[demo::NBA].day_load(86).and_then(|l| l.ready()).cloned().flatten().expect("its Lineups");
    day.mine
}

/// Who plays says against whom and when, and who doesn't says so.
#[test]
fn a_day_to_come_shows_who_plays() {
    every(|rt, _, what| {
        tomorrow(rt);
        let ahead = sportsline::ui::ahead::of(&rt.state, demo::NBA).expect("the schedule");
        let games = ahead.games(86).to_vec();
        let men = in_lineup(rt);
        let mut counted = [0, 0];
        for p in &men {
            let team = p.team_abbrev.as_deref().unwrap();
            let game = games.iter().find(|g| g.home_team.abbreviation == team || g.away_team.abbreviation == team);
            let said = row_said(rt, p);
            counted[usize::from(game.is_some())] += 1;
            match game {
                Some(g) => {
                    let (at, them) = if g.home_team.abbreviation == team { ("vs", &g.away_team) } else { ("@", &g.home_team) };
                    assert!(said.contains(&format!("{at} {}", them.abbreviation)), "{what}: {said}");
                    assert!(said.contains("Averages") && (said.contains("M. ") || said.contains("TBD")), "{what}: {said}");
                }
                None => assert!(said.ends_with("No game"), "{what}: {said}"),
            }
        }
        assert!(counted[0] > 0 && counted[1] > 0, "{what}: {counted:?}");
        let playing = men.iter().filter(|p| p.starter).filter(|p| !row_said(rt, p).ends_with("No game")).count();
        let all = said(rt).to_uppercase();
        assert!(all.contains(&format!("{playing} V ")) && all.contains(" PLAYING"), "{what}: {all}");
        home(rt);
    });
}

/// An older server has no schedule, and its empty list for a day to come isn't a day off for everyone.
#[test]
fn nobody_is_off_for_want_of_a_schedule() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    tomorrow(&mut rt);
    rt.update(|s, _| s.league_extras(demo::NBA).ahead = sportsline::app::Load::Failed("404".into()));
    slide(&mut rt);
    let all = said(&rt);
    assert!(!all.contains("No game") && !all.to_uppercase().contains(" PLAYING"), "{all}");
}

/// The day stays in sight with the score, and each day to come says how many play in it.
#[test]
fn the_day_in_view_stays_in_sight() {
    every(|rt, _, what| {
        tomorrow(rt);
        rt.update(|_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, 420.0));
        slide(rt);
        let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let day = all.iter().find(|e| e.key.as_deref() == Some("score-day")).unwrap_or_else(|| panic!("{what}: no day"));
        let line = all.iter().find(|e| e.key.as_deref() == Some("score-line")).unwrap();
        assert!(day.rect[1] + day.rect[3] <= line.rect[1] + line.rect[3] + 0.5, "{what}: {:?} in {:?}", day.rect, line.rect);
        let text = said(rt).to_uppercase();
        assert!(text.contains("TOMORROW · ") && text.contains(" V "), "{what}: {text}");
        rt.update(|_, tx| tx.scroll_to_instant("league-matchup-scroll", 0.0, 0.0));
        slide(rt);
        tap(rt, "day-label");
        slide(rt);
        let (pill, strip) = (rect(rt, "day-pill-86").expect("tomorrow"), rect(rt, "day-pills").unwrap());
        assert!(pill[0] >= strip[0] - 1.0 && pill[0] + pill[2] <= strip[0] + strip[2] + 1.0, "{what}: {pill:?} in {strip:?}");
        let label = |d: i64| {
            let key = format!("day-pill-{d}");
            rt.elements().iter().find(|e| e.key.as_deref() == Some(key.as_str())).and_then(|e| e.label.clone()).unwrap_or_default()
        };
        assert!(label(86).ends_with(" playing"), "{what}: {}", label(86));
        assert!(!label(83).contains("playing"), "{what}: a day gone by has its figures: {}", label(83));
        home(rt);
    });
}
