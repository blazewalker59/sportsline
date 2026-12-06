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

fn hoops(s: &mut State) {
    s.go(Tab::Fantasy);
    if let Load::Ready(f) = &mut s.fantasy
        && !f.leagues.iter().any(|l| l.id == demo::HOOPS)
    {
        f.leagues.insert(0, demo::hoops_league());
    }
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

/// Settings with the Alert levels.
pub fn alerts(s: &mut State) {
    s.open_settings();
}
