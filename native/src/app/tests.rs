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
    assert_eq!(s.follows, "league:mlb,league:nba,league:nfl,league:nhl");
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
    let page = TimelinePage { sports_day: s.tl.sports_day.clone(), items: vec![old], next_before: None };
    s.apply(Response::Older(Ok(page)));
    assert!(!s.loading_older);
    assert_eq!(s.tl.next_before, None);
    assert_eq!(ids(&s).last().map(String::as_str), Some("older-1"));
}

#[test]
fn a_failed_page_says_why_in_words() {
    let mut s = demo();
    s.loading_older = true;
    s.apply(Response::Older(Err(api_error(429))));
    assert!(!s.loading_older);
    assert_eq!(s.error.as_deref(), Some("Too many requests just now. Try again in a minute."));
}

#[test]
fn the_gap_after_a_reconnect_is_merged_by_id() {
    let mut s = demo();
    let n = s.tl.items.len();
    let mut again = s.tl.ordered()[0].clone();
    again.description = "Same id, fresher".into();
    let page = TimelinePage { sports_day: s.tl.sports_day.clone(), items: vec![again.clone()], next_before: None };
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
