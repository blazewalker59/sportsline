//! A League's Standings in the pane, on demo data: from a League's Games (the button, S, ⌘K),
//! from a Team and back, by keyboard, and fitting every window.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::League;
use sportsline::app::State;
use sportsline::app::entity::{Entity, Open};
use sportsline::config::{Config, Dev};

fn demo(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    let config = Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() };
    rt.update(|s, _| *s = State::demo(config));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
}

fn press(rt: &mut Runtime<State>, on: &str, key: Key) {
    let on = on.to_string();
    rt.update(move |_, tx| tx.focus(on, true));
    settle(rt);
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn top(rt: &mut Runtime<State>) -> Option<Open> {
    let mut out = None;
    rt.update(|s, _| out = s.entity().map(Entity::open));
    out
}

fn shown(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(k))
}

fn labels(rt: &Runtime<State>, starts: &str) -> Vec<String> {
    let ours = |e: &rune::ElementInfo| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(starts));
    rt.elements().into_iter().filter(ours).filter_map(|e| e.label).collect()
}

#[test]
fn a_leagues_games_lead_to_its_standings_and_a_team_there_opens() {
    let mut rt = demo((1440.0, 900.0));
    assert!(!shown(&rt, "timeline-standings"), "every League at once has none");
    act(&mut rt, |s| s.select_scope("league:nba"));
    press(&mut rt, "timeline-standings", Key::Text(" ".into()));
    assert_eq!(top(&mut rt), Some(Open::Standings(League::Nba, None)));
    assert_eq!(labels(&rt, "table-"), ["East", "West"]);
    let all = labels(&rt, "standing-");
    assert_eq!(all.len(), 30);
    assert_eq!(all[21], "7. Denver Nuggets, 17–12");
    press(&mut rt, "standings-view-2", Key::Text(" ".into()));
    assert_eq!(labels(&rt, "table-"), ["Overall"]);
    press(&mut rt, "standing-2", Key::Enter);
    assert_eq!(top(&mut rt), Some(Open::Team("tm_bos_nba".into())));
    assert_eq!(labels(&rt, "team-standing"), ["Standings: 1st in East · 1st in Atlantic · 2nd overall"]);
}

#[test]
fn a_teams_place_leads_to_the_rest_and_back() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.open_entity(Open::Team("tm_den".into()), None));
    assert_eq!(labels(&rt, "team-standing"), ["Standings: 7th in West · 2nd in Northwest · 11th overall"]);
    press(&mut rt, "team-standing", Key::Enter);
    assert_eq!(top(&mut rt), Some(Open::Standings(League::Nba, Some("tm_den".into()))));
    assert_eq!(labels(&rt, "table-"), ["West", "East"], "its own conference first");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(top(&mut rt), Some(Open::Team("tm_den".into())));
    assert_eq!(rt.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.key).as_deref(), Some("team-standing"));
}

#[test]
fn s_opens_them_for_the_league_shown() {
    let mut rt = demo((1440.0, 900.0));
    let s = |rt: &mut Runtime<State>| {
        rt.key(KeyEvent { key: Key::Text("s".into()), mods: Mods::default() });
        settle(rt);
    };
    s(&mut rt);
    assert_eq!(top(&mut rt), None, "every League at once has none");
    act(&mut rt, |s| s.select_scope("league:nfl"));
    s(&mut rt);
    assert_eq!(top(&mut rt), Some(Open::Standings(League::Nfl, None)));
    let mut found = vec![];
    rt.update(|s, _| found = sportsline::keys::palette::items(s, "nhl standings").into_iter().map(|i| i.title).collect());
    assert_eq!(found.first().map(String::as_str), Some("NHL standings"), "and ⌘K has every League's");
}

#[test]
fn a_college_league_shows_one_conference_at_a_time() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.open_entity(Open::Standings(League::Cfb, None), None));
    assert_eq!(labels(&rt, "table-"), ["ACC"]);
    press(&mut rt, "conference-sec", Key::Enter);
    assert_eq!(labels(&rt, "table-"), ["SEC"]);
    press(&mut rt, "standings-view-1", Key::Text(" ".into()));
    assert_eq!(labels(&rt, "table-"), ["AP Top 25"]);
}

#[test]
fn standings_that_cant_be_read_say_so() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.open_entity(Open::Standings(League::Cbb, None), None));
    assert!(shown(&rt, "load-error") && shown(&rt, "standings-again"));
}

#[test]
fn standings_fit_every_window() {
    for size in [(1440.0, 900.0), (1000.0, 700.0), (800.0, 600.0)] {
        let mut rt = demo(size);
        for league in [League::Nba, League::Nfl, League::Nhl, League::Mlb, League::Cfb] {
            for view in 0..3 {
                act(&mut rt, |s| {
                    s.choose_standings_view(league, view);
                    s.open_entity(Open::Standings(league, None), None);
                });
                for e in rt.elements() {
                    let ours = e.path.split('/').any(|p| p == "standings-pane");
                    let right = e.rect[0] + e.rect[2];
                    assert!(e.exiting || !ours || right <= size.0 + 0.5, "{league:?} {view} at {size:?}: {} ends at {right}", e.path);
                }
            }
            act(&mut rt, |s| {
                s.close_pane();
            });
        }
    }
}
