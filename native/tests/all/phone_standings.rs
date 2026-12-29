//! A League's Standings, on demo data.

use super::*;
use sportsline::api::League;

fn labels(rt: &Runtime<State>, starts: &str) -> Vec<String> {
    let ours = |e: &rune::ElementInfo| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(starts));
    rt.elements().into_iter().filter(ours).filter_map(|e| e.label).collect()
}

/// Two taps from Games: a League, then its Standings; a Team there opens, and says where it stands.
#[test]
fn a_leagues_standings_are_two_taps_from_games() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    assert!(rect(&rt, "open-standings").is_none(), "every League at once has none");
    tap(&mut rt, "league-league-nba");
    tap(&mut rt, "open-standings");
    slide(&mut rt);
    assert_eq!(*rt.state.phone.nav.top(), Page::Standings(League::Nba, None));
    assert_eq!(labels(&rt, "table-"), ["East", "West"]);
    let all = labels(&rt, "standing-");
    assert_eq!(all.len(), 30);
    assert_eq!(all[21], "7. Denver Nuggets, 17–12");
    tap(&mut rt, "standings-view-2");
    assert_eq!(labels(&rt, "table-"), ["Overall"]);
    // Boston is second overall; the demo knows the Celtics.
    tap(&mut rt, "standing-2");
    slide(&mut rt);
    assert_eq!(*rt.state.phone.nav.top(), Page::Team("tm_bos_nba".into()));
    assert_eq!(labels(&rt, "team-standing"), ["Standings: 1st in East · 1st in Atlantic · 2nd overall"]);
}

/// From a Team, its own conference is first, and the way back to it is Back.
#[test]
fn a_teams_place_leads_to_the_rest() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Team("tm_den".into()));
    assert_eq!(labels(&rt, "team-standing"), ["Standings: 7th in West · 2nd in Northwest · 11th overall"]);
    tap(&mut rt, "team-standing");
    slide(&mut rt);
    assert_eq!(labels(&rt, "table-"), ["West", "East"]);
    tap(&mut rt, "standings-view-1");
    assert_eq!(labels(&rt, "table-")[0], "Northwest");
    tap(&mut rt, "back");
    slide(&mut rt);
    assert_eq!(*rt.state.phone.nav.top(), Page::Team("tm_den".into()));
}

/// College: one conference at a time, and the Top 25.
#[test]
fn a_college_league_shows_one_conference_at_a_time() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Standings(League::Cfb, None));
    assert_eq!(labels(&rt, "table-"), ["ACC"]);
    tap(&mut rt, "conference-sec");
    assert_eq!(labels(&rt, "table-"), ["SEC"]);
    tap(&mut rt, "standings-view-1");
    assert_eq!(labels(&rt, "table-"), ["AP Top 25"]);
}

/// Without an answer the page says so, and a Team's says nothing.
#[test]
fn standings_that_cant_be_read_say_so() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Standings(League::Cbb, None));
    assert!(rect(&rt, "standings-error").is_some() && rect(&rt, "again").is_some());
}

#[test]
fn standings_fit_every_phone() {
    every(|rt, _, what| {
        for league in [League::Nba, League::Nfl, League::Nhl, League::Mlb, League::Cfb] {
            open(rt, Page::Standings(league, None));
            for i in 0..if league == League::Cfb { 2 } else { 3 } {
                tap(rt, &format!("standings-view-{i}"));
                fits(rt, &format!("{what}, {league:?} standings {i}"));
            }
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
    });
}
