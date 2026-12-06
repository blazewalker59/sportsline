//! Headless scenes for the Fantasy extras (`--scene fx-…`), on demo data. Each has a `-dark`
//! twin in `app/scenes.rs`.

use super::super::{Load, State, Tab};
use super::LeagueTab;
use crate::api::actions::{Budget, MoveDraft, MovePlayer};
use crate::api::fantasy_extras::demo;

const LEAGUE: &str = "fl_mock_1";

fn pane(s: &mut State) {
    s.go(Tab::Fantasy);
    s.select_matchup(LEAGUE.into());
}

/// The matchup pane with the race.
pub fn race(s: &mut State) {
    pane(s);
}

/// Another Matchup opened from LEAGUE MATCHUPS.
pub fn other(s: &mut State) {
    pane(s);
    s.open_other(LEAGUE, 3);
}

/// The demo's category league among the leagues.
pub fn with_hoops(s: &mut State) {
    if let Load::Ready(f) = &mut s.fantasy
        && !f.leagues.iter().any(|l| l.id == demo::HOOPS)
    {
        f.leagues.insert(0, demo::hoops_league());
    }
}

fn hoops(s: &mut State) {
    s.go(Tab::Fantasy);
    with_hoops(s);
    s.select_matchup(demo::HOOPS.into());
}

/// A category Matchup, stepped to a day.
pub fn day(s: &mut State) {
    hoops(s);
    s.set_day(demo::HOOPS, Some(41));
}

/// A category Matchup, whole.
pub fn category(s: &mut State) {
    hoops(s);
}

fn league(s: &mut State, tab: LeagueTab) {
    s.go(Tab::Fantasy);
    s.open_league(LEAGUE.into());
    s.select_league_tab(LEAGUE, tab);
}

pub fn activity(s: &mut State) {
    league(s, LeagueTab::Activity);
}

pub fn what_if(s: &mut State) {
    league(s, LeagueTab::WhatIf);
    s.sort_what_if(LEAGUE, 3);
}

pub fn history(s: &mut State) {
    league(s, LeagueTab::History);
}

pub fn who_has(s: &mut State) {
    s.go(Tab::Fantasy);
    s.offer_who_has(demo::who_has());
}

pub fn who_has_answered(s: &mut State) {
    who_has(s);
    s.pick_who_has(5);
}

/// A waiver claim's sheet in a budget league, the bid raised.
pub fn bid(s: &mut State) {
    pane(s);
    if let Some(Load::Ready(m)) = s.moves.get_mut(LEAGUE) {
        m.budget = Some(Budget { left: 64.0, total: 100.0, minimum: 1.0 });
    }
    s.browse_players(LEAGUE);
    s.open_move(
        LEAGUE.into(),
        MoveDraft::Claim {
            add: MovePlayer { espn_id: 5002, name: "Tucker Kraft".into() },
            drop: Some(MovePlayer { espn_id: 1004, name: "Josh Allen".into() }),
            bid: None,
        },
    );
    s.set_bid(17);
}

// ---------------------------------------------------------------- The Matchup pane (web parity)

fn matchup(s: &mut State, id: &str) {
    // The fixture teams' Games, so each Player's Game shows as the web's references show it.
    for g in demo::fixture_games(crate::demo::SPORTS_DAY) {
        s.tl.games.insert(g.id.clone(), g);
    }
    s.go(Tab::Fantasy);
    s.select_matchup(id.into());
}

/// The web fixtures' NFL points Matchup, a Sunday afternoon.
pub fn nfl(s: &mut State) {
    matchup(s, demo::NFL);
}

/// The NFL Matchup with a Starter's breakdown open.
pub fn nfl_breakdown(s: &mut State) {
    nfl(s);
    s.toggle_cell(demo::NFL, "starters-m0");
}

/// The NFL Matchup scrolled to its Bench (IR included).
pub fn nfl_bench(s: &mut State) {
    nfl(s);
    s.toggle_cell(demo::NFL, "bench-t0");
}

/// The web fixtures' NBA category Matchup, today.
pub fn nba(s: &mut State) {
    matchup(s, demo::NBA);
}

/// The NBA category Matchup: the day's categories, the opponent's box score.
pub fn nba_today(s: &mut State) {
    nba(s);
    s.set_day_view(demo::NBA, true);
    s.set_box_side(demo::NBA, true);
}

/// The NBA category Matchup stepped back a day, the day picker open.
pub fn nba_day(s: &mut State) {
    nba(s);
    s.set_day(demo::NBA, Some(83));
    s.toggle_days(demo::NBA);
}

/// The NBA category Matchup's whole matchup so far (Summary).
pub fn nba_summary(s: &mut State) {
    nba(s);
    s.show_summary(demo::NBA);
}

/// The same basketball league scored for points: mirrored Lineups.
pub fn nba_points(s: &mut State) {
    matchup(s, demo::NBA_POINTS);
}
