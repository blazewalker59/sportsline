//! The Timeline's reads against a real server (local dev), read-only: a past Sports Day's page
//! and Games (`sportsDay=`), every recorded detail typed, the one-Game socket (`/live?game=`),
//! and catch-up from a page's cursor (`/timeline/changes`). Skipped unless SPORTSLINE_IT_URL and
//! SPORTSLINE_IT_TOKEN are set:
//!
//!   SPORTSLINE_IT_URL=http://localhost:3000 SPORTSLINE_IT_TOKEN=sl_… cargo test --test all live_timeline::

use sportsline::api::{Client, TimelineQuery};

fn client() -> Option<Client> {
    let url = std::env::var("SPORTSLINE_IT_URL").ok()?;
    let token = std::env::var("SPORTSLINE_IT_TOKEN").ok()?;
    assert!(!url.contains("sportsline.dev"), "integration tests never run against production");
    Some(Client::new(&url, &token))
}

#[test]
fn a_past_sports_day_reads_its_own_page_and_games() {
    let Some(c) = client() else { return };
    let all = TimelineQuery::Scope("all".into());
    let today = c.timeline(&all, None).expect("today").sports_day;
    let day = sportsline::timeline::shift_day(&today, -1).expect("a date");
    let page = c.timeline_on(&all, None, Some(&day)).expect("a past day's page");
    assert_eq!(page.sports_day, day);
    assert!(page.items.iter().all(|i| i.sports_day == day));
    let games = c.games_on(Some(&day)).expect("a past day's Games");
    assert!(games.iter().all(|g| g.sports_day == day));
    // An older page of the past day stays on it.
    if let Some(before) = &page.next_before {
        let older = c.timeline_on(&all, Some(before), Some(&day)).expect("older");
        assert!(older.items.iter().all(|i| i.sports_day == day));
    }
}

#[test]
fn every_detail_the_server_sends_is_typed() {
    let Some(c) = client() else { return };
    let page = c.timeline(&TimelineQuery::Scope("all".into()), None).expect("today");
    let raw: serde_json::Value = {
        let url = format!("{}/api/v1/timeline?scope=all&includeRoutine=true", c.base);
        let res = ureq::get(&url).set("Authorization", &format!("Bearer {}", c.token())).call().expect("raw");
        res.into_json().expect("json")
    };
    let sent = raw["items"].as_array().map(|a| a.iter().filter(|i| i["detail"].is_object()).count()).unwrap_or(0);
    let typed = page.items.iter().filter(|i| i.detail.is_some()).count();
    assert_eq!(typed, sent, "a detail shape this build doesn't read");
}

#[test]
fn the_one_game_socket_upgrades() {
    let Some(c) = client() else { return };
    let Some(game) = c.games().expect("games").into_iter().next() else { return };
    let mut ws = sportsline::live::connect_game(&c, &game.id).expect("/live?game= upgrades");
    let _ = ws.close(None);
}

#[test]
fn the_gap_after_a_page_fills_from_its_cursor() {
    let Some(c) = client() else { return };
    let all = TimelineQuery::Scope("all".into());
    let page = c.timeline(&all, None).expect("today");
    let Some(cursor) = page.cursor else {
        // A server from before catch-up: the app reads the page again instead.
        assert!(c.timeline_changes(0, &all).is_err_and(|e| e.is_unsupported()));
        return;
    };
    match sportsline::live::catch_up(Some(cursor), |since| c.timeline_changes(since, &all)).expect("catch-up") {
        sportsline::live::CatchUp::Changes { cursor: next, .. } => assert!(next >= cursor, "cursors only grow"),
        sportsline::live::CatchUp::Reset => panic!("a page's own cursor is never too old"),
    }
    // From the start of time the answer is a reset or every change kept, never an error.
    assert!(sportsline::live::catch_up(Some(0), |since| c.timeline_changes(since, &all)).is_ok());
}
