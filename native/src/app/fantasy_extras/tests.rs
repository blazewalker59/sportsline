//! The extras' reducer and actions, on demo data.

use super::*;
use crate::api::actions::{Budget, MoveOptions};
use crate::api::fantasy_extras::demo;
use crate::config::{Config, Dev};
use crate::notify::AlertLevels;

const LEAGUE: &str = "fl_mock_1";

fn state() -> State {
    let mut s = State::demo(Config { base: "http://localhost:3000".into(), token: None, dev: Dev::default() });
    s.go(Tab::Fantasy);
    s
}

fn with_hoops(s: &mut State) {
    if let Load::Ready(f) = &mut s.fantasy {
        f.leagues.push(demo::hoops_league());
    }
}

fn budget(s: &mut State) {
    let mut m: MoveOptions = match s.moves.remove(LEAGUE) {
        Some(Load::Ready(m)) => m,
        _ => panic!("moves not loaded"),
    };
    m.budget = Some(Budget { left: 64.0, total: 100.0, minimum: 1.0 });
    s.moves.insert(LEAGUE.into(), Load::Ready(m));
}

#[test]
fn opening_a_points_matchup_reads_its_race() {
    let mut s = state();
    s.select_matchup(LEAGUE.into());
    let race = s.fx.leagues[LEAGUE].race.ready().expect("race read");
    assert!(race.len() > 3);
    assert_eq!(race.last().map(|p| (p.mine, p.opponent)), Some((87.4, 76.0)));
}

#[test]
fn league_tabs_read_once_and_refresh_on_demand() {
    let mut s = state();
    s.open_league(LEAGUE.into());
    s.select_league_tab(LEAGUE, LeagueTab::Activity);
    assert_eq!(s.fx.leagues[LEAGUE].tab, LeagueTab::Activity);
    assert_eq!(s.fx.leagues[LEAGUE].activity.ready().map(|a| a.entries.len()), Some(5));
    s.select_league_tab(LEAGUE, LeagueTab::WhatIf);
    assert!(matches!(s.fx.leagues[LEAGUE].what_if, Load::Ready(Some(_))));
    s.select_league_tab(LEAGUE, LeagueTab::History);
    assert!(matches!(s.fx.leagues[LEAGUE].history, Load::Ready(Some(_))));
    s.refresh_league_tab(LEAGUE);
    assert!(matches!(s.fx.leagues[LEAGUE].history, Load::Ready(Some(_))), "read again");
}

#[test]
fn sorting_toggles_direction_on_the_same_column() {
    assert_eq!(Sort::toggle(None, 3, true), Some(Sort { col: 3, desc: true }));
    assert_eq!(Sort::toggle(Some(Sort { col: 3, desc: true }), 3, true), Some(Sort { col: 3, desc: false }));
    assert_eq!(Sort::toggle(Some(Sort { col: 3, desc: false }), 0, false), Some(Sort { col: 0, desc: false }));
    let mut s = state();
    s.sort_what_if(LEAGUE, 3);
    assert_eq!(s.fx.leagues[LEAGUE].what_if_sort, Some(Sort { col: 3, desc: true }), "numbers sort high first");
    s.sort_managers(LEAGUE, 0);
    assert_eq!(s.fx.leagues[LEAGUE].managers_sort, Some(Sort { col: 0, desc: false }), "names A to Z");
}

#[test]
fn another_matchup_opens_in_the_pane_and_esc_goes_back_first() {
    let mut s = state();
    s.select_matchup(LEAGUE.into());
    s.open_other(LEAGUE, 3);
    let other = s.fx.leagues[LEAGUE].other.as_ref().expect("open");
    assert_eq!(other.1.ready().map(|m| m.mine.name.as_str()), Some("Waddle Waddle"));
    assert!(s.dismiss(), "Esc");
    assert!(s.fx.leagues[LEAGUE].other.is_none(), "back to the Viewer's Matchup");
    assert_eq!(s.matchup_sel.as_deref(), Some(LEAGUE), "the pane stays open");
    assert!(s.dismiss());
    assert!(s.matchup_sel.is_none(), "then the pane closes");
    // A Matchup that isn't this week's says so.
    s.select_matchup(LEAGUE.into());
    s.open_other(LEAGUE, 99);
    assert!(matches!(s.fx.leagues[LEAGUE].other, Some((99, Load::Failed(_)))));
}

#[test]
fn category_days_step_through_and_read_each_day_once() {
    let mut s = state();
    with_hoops(&mut s);
    let id = demo::HOOPS;
    s.select_matchup(id.into());
    let days = vec![39, 40, 41, 42, 43, 44, 45];
    // The web's MatchupDays: today (43, None) to start, a day either side, stopping at the ends.
    assert_eq!(step(&days, None, Some(43), true), Some(44));
    assert_eq!(step(&days, None, Some(43), false), Some(42));
    assert_eq!(step(&days, Some(44), Some(43), false), None, "back onto today");
    assert_eq!(step(&days, Some(45), Some(43), true), Some(45), "the last day stays");
    assert_eq!(step(&days, Some(39), Some(43), false), Some(39), "the first day stays");
    // Before the matchup (ESPN's day 0), today still leads the list.
    assert_eq!(step(&days, None, Some(38), true), Some(39));
    assert_eq!(step(&days, None, Some(38), false), None);
    assert!(s.step_day(id, &days, false));
    assert_eq!(s.fx.leagues[id].day, Some(42));
    assert!(matches!(s.fx.leagues[id].day_load(42), Some(Load::Ready(Some(d))) if d.scoring_period == 42));
    assert!(s.step_day(id, &days, true));
    assert_eq!(s.fx.leagues[id].day, None, "today again");
    // The Summary isn't a day: neither arrow moves from it.
    s.show_summary(id);
    assert!(!s.step_day(id, &days, true));
    assert!(s.fx.leagues[id].summary);
    // Picking today is today, read as the Matchup is (nothing fetched).
    s.set_day(id, Some(43));
    assert_eq!(s.fx.leagues[id].day, None);
    assert!(!s.fx.leagues[id].summary);
    assert!(s.fx.leagues[id].day_load(43).is_none());
    // Opening the Matchup again starts from today.
    s.set_day(id, Some(41));
    s.close_pane();
    s.select_matchup(id.into());
    assert_eq!(s.fx.leagues[id].day, None);
}

#[test]
fn a_claim_bids_inside_the_budget() {
    let mut s = state();
    s.select_matchup(LEAGUE.into());
    budget(&mut s);
    let add = MovePlayer { espn_id: 5000, name: "Jaxon Smith-Njigba".into() };
    s.open_move(LEAGUE.into(), MoveDraft::Claim { add, drop: None, bid: None });
    let bid = |s: &State| match s.move_sheet.as_ref().map(|m| &m.draft) {
        Some(MoveDraft::Claim { bid, .. }) => *bid,
        _ => None,
    };
    assert_eq!(bid(&s), Some(1), "starts at the minimum");
    s.step_bid(10);
    assert_eq!(bid(&s), Some(11));
    s.set_bid(500);
    assert_eq!(bid(&s), Some(64), "no more than what's left");
    s.step_bid(-100);
    assert_eq!(bid(&s), Some(1), "no less than the minimum");
    assert_eq!(s.bid_range(LEAGUE), Some((1, 64)));
}

#[test]
fn backspace_on_a_starter_asks_to_drop_them_from_the_roster() {
    let mut s = state();
    s.select_matchup(LEAGUE.into());
    // The Lineup's id isn't the roster's: the roster's entry (by name) is what's dropped.
    s.fx.focused = Some((LEAGUE.into(), MovePlayer { espn_id: 1, name: "Isiah Pacheco".into() }));
    assert!(s.drop_focused());
    match s.move_sheet.as_ref().map(|m| &m.draft) {
        Some(MoveDraft::Drop { player }) => assert_eq!((player.espn_id, player.name.as_str()), (1001, "Isiah Pacheco")),
        other => panic!("{other:?}"),
    }
    assert!(!s.drop_focused(), "one sheet at a time");
    s.move_sheet = None;
    s.fx.focused = Some((LEAGUE.into(), MovePlayer { espn_id: 0, name: "Patrick Mahomes".into() }));
    assert!(!s.drop_focused(), "not on the Viewer's roster");
}

#[test]
fn command_n_opens_available_players_when_moves_are_on() {
    let mut s = state();
    assert!(!s.add_player_here(), "no pane");
    s.select_matchup(LEAGUE.into());
    assert!(s.add_player_here());
    assert_eq!(s.players.as_ref().map(|p| p.league_id.as_str()), Some(LEAGUE));
}

#[test]
fn who_has_is_answered_once_and_closing_passes() {
    let mut s = state();
    s.offer_who_has(demo::who_has());
    assert!(s.fx.who_has.showing());
    s.pick_who_has(5);
    match &s.fx.who_has.state {
        WhoHasState::Answered { pick, answer } => assert_eq!((*pick, answer.owner_team_id, answer.record.answered), (5, 3, 6)),
        other => panic!("{other:?}"),
    }
    s.pick_who_has(3);
    assert!(matches!(s.fx.who_has.state, WhoHasState::Answered { pick: 5, .. }), "a second pick does nothing");
    assert!(s.dismiss(), "Esc closes it");
    assert_eq!(s.fx.who_has.state, WhoHasState::Closed);

    let mut s = state();
    s.offer_who_has(demo::who_has());
    assert!(s.dismiss(), "Esc before answering passes");
    assert_eq!(s.fx.who_has.state, WhoHasState::Closed);
    let fresh = demo::who_has();
    s.apply_extra(ExtraResponse::WhoHas(Ok(fresh)));
    assert_eq!(s.fx.who_has.state, WhoHasState::Closed, "never offered again this run");
}

#[test]
fn a_failed_answer_can_be_retried_with_the_same_key() {
    let mut s = state();
    s.offer_who_has(demo::who_has());
    let k1 = s.fx.who_has.key_for(Some(3));
    assert_eq!(s.fx.who_has.key_for(Some(3)), k1, "the same answer reuses its key");
    assert_ne!(s.fx.who_has.key_for(None), k1, "a different answer gets its own");
    s.fx.who_has.state = WhoHasState::Sending { pick: 3 };
    s.apply_extra(ExtraResponse::WhoHasAnswered {
        id: "wh_demo".into(),
        team_id: Some(3),
        result: Err(ActionError::Uncertain("timed out".into())),
    });
    assert!(matches!(&s.fx.who_has.state, WhoHasState::Asking { error: Some(_) }));
}

/// Whatever happens and whatever was allowed before, the iPhone doesn't ask, hold or send.
#[cfg(feature = "phone")]
#[test]
fn the_iphone_neither_asks_to_notify_nor_does() {
    let now = chrono::Utc::now();
    let mut item = crate::demo::live_pool(1);
    let ctx = state().notify_context();
    item.occurred_at = now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    (item.game_id, item.league) = (ctx.predictions[0].game_id.clone(), crate::api::League::Nfl);
    let events = [crate::api::TimelineEvent::Upsert { item: Box::new(item) }];
    let all = |s: &State| AlertLevels { predictions: notify::PredictionLevel::Scores, ..s.more.alerts.ready().copied().expect("read") };
    let mut mac = Notify::default();
    (mac.levels, mac.permission) = (Some(all(&state())), Permission::Allowed);
    assert!(!mac.collect(&events, &ctx, now.timestamp_millis()).is_empty(), "the Mac would");
    for permission in [Permission::NotDetermined, Permission::Allowed, Permission::Denied] {
        let mut s = state();
        s.more.alerts = Load::Ready(all(&s));
        s.fx.notify.permission = permission;
        s.alert_on(&events);
        assert!(s.fx.notify.permission == permission && s.fx.notify.pending.is_empty());
    }
}

#[cfg(not(feature = "phone"))]
#[test]
fn notifications_follow_the_alert_levels_the_alerts_screen_shows() {
    let mut s = state();
    // Read at boot, into the one copy (WS4's `more.alerts`; the demo's levels are shared by
    // every test, so whatever they are now).
    let base = s.more.alerts.ready().copied().expect("read at boot");
    let fantasy = if base.fantasy == notify::FantasyLevel::Mine { notify::FantasyLevel::Key } else { notify::FantasyLevel::Mine };
    let l = AlertLevels { fantasy, ..base };
    s.set_alerts(l);
    assert_eq!(s.more.alerts.ready().copied(), Some(l));
    s.alert_on(&[crate::api::TimelineEvent::Upsert { item: Box::new(crate::demo::live_pool(0)) }]);
    assert_eq!(s.fx.notify.levels, Some(l), "the rules read the levels the screen saved");
}

#[test]
fn the_notify_context_has_follows_predictions_and_both_sides_starters() {
    let mut s = state();
    if let Load::Ready(f) = &mut s.fantasy {
        let m = f.leagues[0].matchup.as_mut().unwrap();
        m.mine.lineup[0].player_id = Some("pl_hurts".into());
        m.opponent.as_mut().unwrap().lineup[0].player_id = Some("pl_mahomes".into());
        m.mine.lineup[4].player_id = Some("pl_bench".into());
    }
    let ctx = s.notify_context();
    let starters: Vec<(&str, Side, Option<&str>)> =
        ctx.starters.iter().map(|s| (s.player_id.as_str(), s.side, s.matchup.as_deref())).collect();
    // Every Starter with a Player id (the demo names most of them since WS3's Stakes).
    assert!(starters.contains(&("pl_hurts", Side::Mine, Some("Sunday Scaries 87.4–76"))), "{starters:?}");
    assert!(starters.contains(&("pl_mahomes", Side::Opponent, Some("Sunday Scaries 87.4–76"))), "{starters:?}");
    let f = s.fantasy.ready().unwrap();
    let named = |side: &crate::api::accounts::MatchupSide| side.lineup.iter().filter(|p| p.starter && p.player_id.is_some()).count();
    let all =
        f.leagues.iter().filter_map(|l| l.matchup.as_ref()).map(|m| named(&m.mine) + m.opponent.as_ref().map_or(0, named)).sum::<usize>();
    assert_eq!(starters.len(), all);
    assert!(!ctx.starters.iter().any(|s| s.player_id == "pl_bench"), "bench Players don't alert");
}

#[test]
fn a_clicked_alert_opens_its_item() {
    let mut s = state();
    s.open_alert(&OpenTarget::Matchup { league_id: LEAGUE.into() });
    assert_eq!((s.tab, s.matchup_sel.as_deref()), (Tab::Fantasy, Some(LEAGUE)));
    s.open_alert(&OpenTarget::Matchup { league_id: LEAGUE.into() });
    assert_eq!(s.matchup_sel.as_deref(), Some(LEAGUE), "a second click doesn't close it");
    let game = s.tl.ordered_games().first().map(|g| g.id.clone()).unwrap();
    s.open_alert(&OpenTarget::Game { game_id: game.clone(), play_id: Some("p1".into()) });
    assert_eq!((s.tab, s.selected.as_deref(), s.play_open.as_deref()), (Tab::Timeline, Some(game.as_str()), Some("p1")));
    s.open_alert(&OpenTarget::Prediction { prediction_id: "pr_1".into() });
    assert_eq!((s.tab, s.pred_sel.as_deref()), (Tab::Predictions, Some("pr_1")));
}
