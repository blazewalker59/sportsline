//! The reducer: every answer from the server through `State::apply`, on demo data.

use super::*;
use crate::api::{Error, ItemKind, ItemStatus, TimelineItem, TimelinePage};
use crate::config::Dev;

fn config() -> Config {
    Config { base: "http://localhost:3000".into(), token: None, dev: Dev::default() }
}

fn demo() -> State {
    State::demo(config())
}

fn upsert(item: TimelineItem) -> TimelineEvent {
    TimelineEvent::Upsert { item: Box::new(item) }
}

fn ids(s: &State) -> Vec<String> {
    s.tl.ordered().iter().map(|i| i.id.clone()).collect()
}

fn api_error(status: u16) -> Error {
    Error::Api { status, code: "x".into(), message: "server text".into() }
}

#[test]
fn the_demo_boots_through_the_reducer() {
    let s = demo();
    assert_eq!(s.auth, Auth::Demo);
    assert_eq!(s.conn, Conn::Demo);
    assert_eq!(s.viewer.as_deref(), Some("Demo"));
    assert_eq!(s.tl.items.len(), demo::items().len());
    assert_eq!(s.tl.games.len(), demo::games().len());
    assert_eq!(s.scope, "all", "the server's default Scope");
    assert_eq!(s.follows, "league:mlb,league:nba,league:nfl,league:nhl", "as the server resolved it");
    assert_eq!(s.scopes.as_ref().map(|sc| sc.tabs.len()), Some(4));
}

#[test]
fn a_revision_replaces_the_item_in_place() {
    let mut s = demo();
    let before = ids(&s);
    let mut it = s.tl.ordered()[5].clone();
    it.description = "Rescored".into();
    it.revised_at = Some("2026-12-05T23:59:00Z".into());
    assert!(s.apply(Response::Live(vec![upsert(it.clone())])));
    assert_eq!(ids(&s), before, "same place");
    assert_eq!(s.tl.items[&it.id].description, "Rescored");
    assert_eq!(s.frames, 1);
}

#[test]
fn an_overturn_adds_its_item_and_strikes_the_original() {
    let mut s = demo();
    let original = s.tl.ordered()[3].clone();
    let mut struck = original.clone();
    struck.status = ItemStatus::Overturned;
    let mut news = original.clone();
    news.id = format!("{}~overturn", original.id);
    news.kind = ItemKind::Overturn;
    news.overturn_of = Some(original.id.clone());
    news.occurred_at = "2099-01-01T00:00:00Z".into();
    news.sports_day = s.tl.sports_day.clone();
    s.apply(Response::Live(vec![upsert(struck), upsert(news.clone())]));
    assert_eq!(ids(&s)[0], news.id, "the Overturn is news, at the top");
    assert_eq!(s.tl.items[&original.id].status, ItemStatus::Overturned, "the original stays, struck");
    assert!(s.tl.live_ids.contains(&news.id));
}

#[test]
fn a_removal_drops_the_item_and_unknown_ones_change_nothing() {
    let mut s = demo();
    let gone = s.tl.ordered()[0].clone();
    assert!(s.apply(Response::Live(vec![TimelineEvent::Remove { id: gone.id.clone(), game_id: gone.game_id.clone() }])));
    assert!(!s.tl.items.contains_key(&gone.id));
    assert!(!s.apply(Response::Live(vec![TimelineEvent::Remove { id: "nope".into(), game_id: "g".into() }])));
}

#[test]
fn another_sports_days_items_are_ignored() {
    let mut s = demo();
    let mut other = s.tl.ordered()[0].clone();
    other.id = "tomorrow".into();
    other.sports_day = "2099-01-01".into();
    s.apply(Response::Live(vec![upsert(other)]));
    assert!(!s.tl.items.contains_key("tomorrow"));
}

#[test]
fn an_older_page_merges_and_moves_the_cursor() {
    let mut s = demo();
    s.tl.next_before = Some("2026-12-05T20:00:00Z".into());
    s.loading_older = true;
    let mut old = s.tl.ordered()[0].clone();
    old.id = "older-1".into();
    old.occurred_at = "2026-12-05T19:00:00Z".into();
    let page = TimelinePage {
        sports_day: s.tl.sports_day.clone(),
        items: vec![old],
        next_before: None,
        follows: String::new(),
        scope: None,
        setup: None,
    };
    let q = s.query.clone().expect("a Scope");
    s.apply(Response::Older(q, Ok(page)));
    assert!(!s.loading_older);
    assert_eq!(s.tl.next_before, None);
    assert_eq!(ids(&s).last().map(String::as_str), Some("older-1"));
}

#[test]
fn a_failed_page_says_why_in_words() {
    let mut s = demo();
    s.loading_older = true;
    let q = s.query.clone().expect("a Scope");
    s.apply(Response::Older(q, Err(api_error(429))));
    assert!(s.view.older_failed, "the end of the feed offers to try again");
    assert!(!s.loading_older);
    assert_eq!(s.error.as_deref(), Some("Too many requests just now. Try again in a minute."));
}

#[test]
fn the_gap_after_a_reconnect_is_merged_by_id() {
    let mut s = demo();
    let n = s.tl.items.len();
    let mut again = s.tl.ordered()[0].clone();
    again.description = "Same id, fresher".into();
    let page = TimelinePage {
        sports_day: s.tl.sports_day.clone(),
        items: vec![again.clone()],
        next_before: None,
        follows: String::new(),
        scope: None,
        setup: None,
    };
    s.apply(Response::GapFilled(page, vec![]));
    assert_eq!(s.tl.items.len(), n);
    assert_eq!(s.tl.items[&again.id].description, "Same id, fresher");
    assert_eq!(s.refetches, 1);
}

#[test]
fn a_late_game_answer_for_another_selection_is_dropped() {
    let mut s = demo();
    let games: Vec<String> = s.tl.ordered_games().iter().map(|g| g.id.clone()).collect();
    s.select(Some(games[0].clone()));
    assert!(matches!(s.detail.as_ref().map(|d| &d.load), Some(Load::Ready(_))));
    let other = demo::detail(&games[1]).expect("demo detail");
    assert!(!s.apply(Response::Game(games[1].clone(), Ok(other))));
    assert_eq!(s.detail.as_ref().map(|d| d.id.as_str()), Some(games[0].as_str()));
}

#[test]
fn live_events_reach_the_open_game() {
    let mut s = demo();
    let gid = s.tl.ordered()[0].game_id.clone();
    s.select(Some(gid.clone()));
    let mut play = s.tl.ordered()[0].clone();
    play.id = "fresh-play".into();
    play.sequence = 9999.0;
    s.apply(Response::Live(vec![upsert(play)]));
    let Some(Detail { load: Load::Ready(d), .. }) = &s.detail else { panic!("detail loaded") };
    assert_eq!(d.items.last().map(|i| i.id.as_str()), Some("fresh-play"));
}

#[test]
fn a_refused_token_signs_out_with_a_reason() {
    let mut s = State::new(Config { token: Some("sl_x".into()), ..config() });
    assert_eq!(s.auth, Auth::SignedIn { from_env: true });
    s.apply(Response::Booted(Err(api_error(401))));
    assert_eq!(s.auth, Auth::SignedOut(Some("Your sign-in has expired or was revoked.".into())));
}

#[test]
fn other_boot_failures_keep_the_session_and_show_offline() {
    let mut s = State::new(Config { token: Some("sl_x".into()), ..config() });
    s.apply(Response::Booted(Err(Error::Transport("dns".into()))));
    assert_eq!(s.auth, Auth::SignedIn { from_env: true });
    assert!(matches!(s.conn, Conn::Offline(_)));
    assert_eq!(s.error.as_deref(), Some("Couldn't reach Sportsline. Check your connection."));
}

#[test]
fn an_unchanged_connection_is_not_a_change() {
    let mut s = demo();
    assert!(s.apply(Response::Conn(Conn::Live)));
    assert!(!s.apply(Response::Conn(Conn::Live)));
}

#[test]
fn screens_load_on_first_visit_and_panes_close() {
    let mut s = demo();
    s.go(Tab::Predictions);
    assert!(s.preds.ready().is_some());
    s.select_prediction("pr_1".into());
    assert_eq!(s.pred_sel.as_deref(), Some("pr_1"));
    s.select_prediction("pr_1".into());
    assert_eq!(s.pred_sel, None, "the same one again closes it");
    s.select_prediction("pr_1".into());
    assert!(s.close_pane());
    assert!(!s.close_pane(), "nothing left to close");

    s.go(Tab::Fantasy);
    let id = s.fantasy.ready().and_then(|f| f.leagues.first()).map(|l| l.id.clone()).expect("a demo league");
    s.open_league(id.clone());
    assert!(matches!(s.league, Some((_, Load::Ready(_)))));
    assert!(!s.apply(Response::League("another".into(), Err(api_error(404)))), "a stale league answer is dropped");
}

#[test]
fn failures_show_on_their_screen() {
    let mut s = demo();
    s.apply(Response::Predictions(Err(api_error(500))));
    assert!(matches!(&s.preds, Load::Failed(m) if m == "Sportsline had a problem. Try again shortly."));
}

#[test]
fn signing_out_clears_everything() {
    let mut s = demo();
    s.go(Tab::Predictions);
    s.signed_out(None);
    assert_eq!(s.auth, Auth::SignedOut(None));
    assert!(s.tl.items.is_empty());
    assert!(matches!(s.preds, Load::Idle));
    assert!(matches!(s.backend, Backend::None));
}

// ---------------------------------------------------------------- Actions

use crate::api::actions::{ActionError as AE, FantasyMove, MoveDraft, MovePlayer, Scope};
use crate::cashout::Phase;

fn missing(scope: Scope) -> AE {
    AE::MissingScope { scope, message: "m".into() }
}

#[test]
fn a_cash_out_runs_quote_to_sale_and_reads_predictions_again() {
    let mut s = demo();
    s.go(Tab::Predictions);
    s.preds = Load::Idle;
    s.open_cash_out("pr_1", false);
    let Some(sheet) = &s.cash else { panic!("sheet open") };
    assert!(matches!(sheet.flow.phase, Phase::Single { .. }), "{:?}", sheet.flow.phase);
    s.confirm_cash_out();
    let Some(sheet) = &s.cash else { panic!("sheet open") };
    assert!(matches!(&sheet.flow.phase, Phase::Done(c) if c.status == "filled"));
    assert!(s.preds.ready().is_some(), "sold: Predictions read again");
}

#[test]
fn a_combo_cash_out_waits_for_makers_then_sells() {
    let mut s = demo();
    s.go(Tab::Predictions);
    s.open_cash_out("pr_3", true);
    let Some(sheet) = &s.cash else { panic!("sheet open") };
    assert!(matches!(&sheet.flow.phase, Phase::Asking { quote: Some(q), .. } if q.price == 0.19), "{:?}", sheet.flow.phase);
    s.confirm_cash_out();
    assert!(matches!(s.cash.as_ref().map(|c| &c.flow.phase), Some(Phase::Done(_))));
    s.close_cash_out();
    assert!(s.cash.is_none());
}

#[test]
fn a_refused_follow_says_why_and_reads_the_follows_again() {
    let mut s = demo();
    s.toggle_follow("team", "tm_nyk".into(), "NYK".into(), crate::api::League::Nba);
    assert!(s.is_following("team", "tm_nyk"), "shown at once, and the demo agrees");
    s.account.follows.clear();
    s.apply(Response::Followed(Err(missing(Scope::Account))));
    let notice = s.notice.clone().expect("a notice");
    assert_eq!(notice.scope, Some(Scope::Account));
    assert!(s.is_following("team", "tm_nyk"), "the Follows as the server has them");
}

#[test]
fn trades_without_the_switch_are_locked() {
    let mut s = demo();
    s.apply(Response::Trades(Err(Error::Api { status: 403, code: "missing_scope".into(), message: "m".into() })));
    assert!(matches!(s.trades, Load::Locked(Scope::Trade)));
    s.apply(Response::Decided { id: "tp".into(), result: Err(missing(Scope::Trade)) });
    assert!(s.desk.outcome.as_ref().is_some_and(|(_, o)| o.contains("Can cash out")));
}

#[test]
fn an_approved_trade_reports_and_reads_the_trades_again() {
    let mut s = demo();
    s.go(Tab::Predictions);
    s.desk.confirm = Some("tp_demo".into());
    s.decide_trade("tp_demo".into(), true);
    assert_eq!(s.desk.confirm, None);
    assert_eq!(s.desk.busy, None);
    assert!(s.desk.outcome.as_ref().is_some_and(|(_, o)| o.ends_with("Filled")), "{:?}", s.desk.outcome);
    assert!(s.trades.ready().is_some());
}

#[test]
fn a_lost_move_answer_settles_from_the_moves_list() {
    let mut s = demo();
    s.go(Tab::Fantasy);
    s.select_matchup("fl_mock_1".into());
    let player = MovePlayer { espn_id: 1000, name: "Jalen Hurts".into() };
    s.open_move("fl_mock_1".into(), MoveDraft::Drop { player: player.clone() });
    let move_id = s.move_sheet.as_ref().map(|m| m.move_id.clone()).expect("sheet");
    s.apply(Response::MoveMade { league_id: "fl_mock_1".into(), move_id: move_id.clone(), result: Err(AE::Uncertain("reset".into())) });
    // The demo's list doesn't have it yet: "didn't go through".
    assert!(matches!(s.move_sheet.as_ref().map(|m| &m.state), Some(act::MoveState::Failed(_))));
    // When the list has it, the sheet shows what happened.
    if let Some(m) = s.move_sheet.as_mut() {
        m.state = act::MoveState::Checking;
    }
    let done = FantasyMove {
        id: move_id,
        kind: "drop".into(),
        add: None,
        drop: Some(player),
        bid: None,
        status: "done".into(),
        reason: None,
        created_at: "t".into(),
    };
    let options = crate::api::actions::MoveOptions { enabled: true, roster: vec![], budget: None, moves: vec![done] };
    s.apply(Response::Moves { league_id: "fl_mock_1".into(), result: Ok(options) });
    assert!(matches!(s.move_sheet.as_ref().map(|m| &m.state), Some(act::MoveState::Done(m)) if m.status == "done"));
}

#[test]
fn a_move_is_sent_once_per_sheet() {
    let mut s = demo();
    s.open_move("fl_mock_1".into(), MoveDraft::Drop { player: MovePlayer { espn_id: 1000, name: "Jalen Hurts".into() } });
    s.send_move();
    let state = s.move_sheet.as_ref().map(|m| m.state.clone());
    assert!(matches!(state, Some(act::MoveState::Done(_))), "{state:?}");
    s.send_move();
    assert!(matches!(s.move_sheet.as_ref().map(|m| &m.state), Some(act::MoveState::Done(_))), "done stays done");
}

#[test]
fn players_answers_for_an_old_query_are_dropped() {
    let mut s = demo();
    s.browse_players("fl_mock_1");
    assert!(s.players.as_ref().is_some_and(|p| p.load.ready().is_some()));
    s.query_players(|q| q.q = "bo".into());
    let found = s.players.as_ref().and_then(|p| p.load.ready()).map(|d| d.found);
    assert_eq!(found, Some(1.0), "Bo Nix");
    let stale = crate::demo::players("fl_mock_1", &Default::default());
    assert!(!s.apply(Response::Players { league_id: "fl_mock_1".into(), query: Default::default(), result: stale }));
}

#[test]
fn the_read_marker_saves_the_newest_seen_after_a_pause() {
    let mut s = demo();
    s.account.read_at = Some("2026-12-05T00:00:00Z".into());
    s.saw("2026-12-05T01:00:00Z", None);
    s.saw("2026-12-05T03:00:00Z", None);
    s.saw("2026-12-05T02:00:00Z", None);
    assert_eq!(s.account.seen.as_deref(), Some("2026-12-05T03:00:00Z"));
    let now = std::time::Instant::now();
    assert!(!s.flush_read_marker(now), "not before the pause");
    assert!(s.flush_read_marker(now + act::READ_DEBOUNCE));
    assert_eq!(s.account.save_read_at, None);
    s.saw("2026-11-01T00:00:00Z", None);
    assert_eq!(s.account.save_read_at, None, "older than what was read: nothing to save");
}

#[test]
fn league_settings_reorder_and_save() {
    let mut s = demo();
    s.open_settings();
    assert_eq!(s.tab, Tab::Settings);
    s.move_league(crate::api::League::Nhl, true);
    s.toggle_hidden(crate::api::League::Mlb);
    s.save_settings();
    let saved = s.account.leagues.clone().expect("saved");
    assert_eq!(saved.order, vec![crate::api::League::Mlb, crate::api::League::Nba, crate::api::League::Nhl, crate::api::League::Nfl]);
    assert!(s.scopes.is_some(), "the League row is read from the server again");
}

#[test]
fn esc_closes_the_newest_thing_first() {
    let mut s = demo();
    s.go(Tab::Predictions);
    s.select_prediction("pr_1".into());
    s.open_cash_out("pr_1", false);
    assert!(s.dismiss());
    assert!(s.cash.is_none() && s.pred_sel.is_some(), "the sheet, then the pane");
    assert!(s.dismiss());
    assert!(s.pred_sel.is_none());
}

// ---------------------------------------------------------------- Scopes

#[test]
fn switching_scope_reads_its_page_from_the_server() {
    let mut s = demo();
    s.select_scope("league:nhl");
    assert_eq!(s.scope, "league:nhl");
    assert_eq!(s.scope_league(), Some(crate::api::League::Nhl));
    assert!(!s.tl.items.is_empty() && s.tl.items.values().all(|i| i.league == crate::api::League::Nhl));
    assert_eq!(s.follows, "league:nhl");
    assert_eq!(s.tl.games.len(), demo::games().len(), "the day's Games stay across Scopes");
    s.select_scope("predictions");
    assert!(
        s.tl.items.values().all(|i| ["gm_bos_nyk", "gm_tor_mtl", "gm_kc_buf", "gm_phi_dal", "gm_lad_sf"].contains(&i.game_id.as_str()))
    );
    assert!(s.follows.starts_with("game:"), "/live follows what the server resolved");
}

#[test]
fn a_scope_that_needs_setting_up_says_so() {
    let mut s = demo();
    s.select_scope("fantasy");
    assert_eq!(s.setup.as_deref(), Some("fantasy-matchups"));
    assert!(s.tl.items.is_empty());
    s.select_scope("all");
    assert_eq!(s.setup, None);
}

#[test]
fn a_page_for_an_earlier_scope_is_dropped() {
    let mut s = demo();
    s.select_scope("league:nba");
    let stale = crate::api::TimelinePage {
        sports_day: s.tl.sports_day.clone(),
        items: demo::items(),
        next_before: None,
        follows: "league:mlb".into(),
        scope: Some("league:mlb".into()),
        setup: None,
    };
    assert!(!s.apply(Response::Page(crate::api::TimelineQuery::Scope("league:mlb".into()), Ok(stale))));
    assert!(s.tl.items.values().all(|i| i.league == crate::api::League::Nba));
}

#[test]
fn an_older_server_offers_all_and_leagues_by_follows() {
    let mut s = demo();
    let me = crate::demo::boot().expect("demo").me;
    s.scopes = Some(crate::api::legacy::scopes(&me));
    s.legacy = true;
    s.select_scope("following");
    assert_eq!(s.scope, "all", "Following needs the newer server");
    assert!(s.notice.is_some());
    s.select_scope("league:nfl");
    assert_eq!(s.query, Some(crate::api::TimelineQuery::Follows("league:nfl".into())));
}

// ---------------------------------------------------------------- The Timeline's view (WS3)

fn page_for(s: &State, day: &str, items: Vec<TimelineItem>) -> TimelinePage {
    let _ = s;
    TimelinePage { sports_day: day.into(), items, next_before: None, follows: String::new(), scope: Some("all".into()), setup: None }
}

#[test]
fn a_past_day_shows_its_own_page_and_games_and_today_comes_back() {
    let mut s = demo();
    let today = s.view.today.clone();
    assert_eq!(today, demo::SPORTS_DAY);
    let day = crate::timeline::shift_day(&today, -2).expect("a day");
    s.select_day(Some(day.clone()));
    assert_eq!(s.view.day.as_deref(), Some(day.as_str()));
    assert_eq!(s.tl.sports_day, day);
    assert!(s.tl.games.values().all(|g| g.status == "final"), "the demo's past day is over");
    assert!(!s.tl.items.is_empty() && s.tl.items.values().all(|i| i.sports_day == day));
    // Live events for today don't land in a past day.
    let mut live = demo::items()[0].clone();
    live.id = "today-live".into();
    s.apply_events(vec![upsert(live)]);
    assert!(!s.tl.items.contains_key("today-live"));
    // A Scope switch keeps the day.
    s.select_scope("league:nhl");
    assert_eq!(s.tl.sports_day, day);
    s.select_day(None);
    assert!(s.view.is_today());
    assert_eq!(s.tl.sports_day, today);
    assert!(s.tl.games.values().any(|g| g.status == "live"), "today's Games again");
}

#[test]
fn a_page_for_another_day_or_scope_is_dropped() {
    let mut s = demo();
    let q = s.query.clone().expect("a Scope");
    let other_day = crate::timeline::shift_day(&s.view.today, -5).expect("a day");
    let n = s.tl.items.len();
    let stale = Response::Day { query: q.clone(), day: other_day.clone(), result: Ok((page_for(&s, &other_day, vec![]), vec![])) };
    assert!(!s.apply(stale), "not the day shown");
    let other = crate::api::TimelineQuery::Scope("league:mlb".into());
    assert!(!s.apply(Response::Older(other, Ok(page_for(&s, demo::SPORTS_DAY, vec![])))), "another Scope's older page");
    assert_eq!(s.tl.items.len(), n);
    // Today's first page while a past day shows is another day's too.
    s.select_day(Some(other_day));
    assert!(!s.apply(Response::Page(q, Ok(page_for(&s, demo::SPORTS_DAY, demo::items())))));
}

#[test]
fn the_open_games_socket_feeds_its_pane_not_the_feed() {
    let mut s = demo();
    s.view.highlights = false;
    let game = s.tl.ordered_games()[0].id.clone();
    s.select(Some(game.clone()));
    let mut it = demo::items().into_iter().find(|i| i.game_id == game).expect("a Play in it");
    it.id = "only-on-the-game-socket".into();
    let mut g = s.tl.games[&game].clone();
    g.score.home += 3.0;
    assert!(s.apply(Response::GameLive(game.clone(), vec![upsert(it), TimelineEvent::Game { game: Box::new(g.clone()) }])));
    let Some(Detail { load: Load::Ready(d), .. }) = &s.detail else { panic!("detail loaded") };
    assert!(d.items.iter().any(|i| i.id == "only-on-the-game-socket"), "the pane has every event of its Game");
    assert!(!s.tl.items.contains_key("only-on-the-game-socket"), "the Scope's feed keeps to its Scope");
    assert_eq!(s.tl.games[&game].score.home, g.score.home, "the board's score moves");
    assert!(!s.apply(Response::GameLive("gm_closed".into(), vec![])), "a Game no longer open");
}

#[test]
fn after_a_night_asleep_today_moves_on() {
    let mut s = demo();
    let tomorrow = crate::timeline::shift_day(&s.view.today, 1).expect("a day");
    let mut it = demo::items()[0].clone();
    it.sports_day = tomorrow.clone();
    s.apply(Response::GapFilled(page_for(&s, &tomorrow, vec![it]), vec![]));
    assert_eq!(s.view.today, tomorrow);
    assert_eq!(s.tl.sports_day, tomorrow);
    assert_eq!(s.tl.items.len(), 1);
}

#[test]
fn highlights_affects_me_and_narrowing_filter_what_shows() {
    let mut s = demo();
    s.view.highlights = false;
    let all = s.shown().len();
    s.view.highlights = true;
    assert!(s.shown().len() < all);
    assert!(s.shown().iter().all(|i| crate::timeline::is_highlight(i)));
    s.view.highlights = false;
    s.view.mine = true;
    let ix = s.stakes();
    assert!(ix.any(), "the demo's Matchup and Predictions load at boot");
    assert!(!s.shown().is_empty() && s.shown().iter().all(|i| crate::stakes::affects_viewer(i, &ix)));
    s.view.mine = false;
    s.select_scope("predictions");
    s.narrow(Some(crate::timeline::Narrow::Prediction("pr_2".into())));
    assert!(s.shown().iter().all(|i| i.players.iter().any(|p| p.id == "pl_matthews")), "only the Leg's Player");
    // Esc widens it again; a Scope switch drops it.
    assert!(s.dismiss());
    assert_eq!(s.view.narrow, None);
    s.narrow(Some(crate::timeline::Narrow::Prediction("pr_2".into())));
    s.select_scope("all");
    assert_eq!(s.view.narrow, None);
}

#[test]
fn a_swipe_steps_through_the_scopes_but_not_with_a_game_open() {
    let mut s = demo();
    assert!(s.swipe(rune::PointerButton::Forward));
    assert_eq!(s.scope, "predictions");
    assert!(s.swipe(rune::PointerButton::Back));
    assert_eq!(s.scope, "all");
    s.select(Some(s.tl.ordered_games()[0].id.clone()));
    assert!(!s.swipe(rune::PointerButton::Back), "a Game open is a drill-in, not a view");
    assert_eq!(s.scope, "all");
}

#[test]
fn catch_up_shows_until_dismissed_for_its_read_marker() {
    let mut s = demo();
    assert!(s.catch_up().is_none(), "no Read Marker yet: nothing to catch up on");
    s.view.catchup_since = Some("2000-01-01T00:00:00.000Z".into());
    let c = s.catch_up().expect("a Catch-up");
    assert!(c.key_plays.len() > 1);
    s.open_catch_up();
    assert!(s.view.catchup_open);
    assert!(s.dismiss(), "Esc closes it");
    assert!(!s.view.catchup_open);
    s.dismiss_catch_up();
    assert!(s.catch_up().is_none());
    s.view.catchup_since = Some("2000-01-02T00:00:00.000Z".into());
    assert!(s.catch_up().is_some(), "a newer Read Marker: a new Catch-up");
}

#[test]
fn stakes_data_loads_at_boot_and_the_tabs_still_load_what_they_need() {
    let mut s = demo();
    assert!(matches!(s.preds, Load::Ready(_)) && matches!(s.fantasy, Load::Ready(_)), "Stakes read them");
    assert!(matches!(s.trades, Load::Idle));
    s.go(Tab::Predictions);
    assert!(!matches!(s.trades, Load::Idle), "the trades still load on the tab");
}
