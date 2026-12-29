//! Actions against a real server (local dev: docs/api-v1.md "Try it locally"), with a device
//! token holding `read` and `account` only. Skipped unless SPORTSLINE_IT_URL and
//! SPORTSLINE_IT_TOKEN are set:
//!
//!   SPORTSLINE_IT_URL=http://localhost:3000 SPORTSLINE_IT_TOKEN=sl_… cargo test --test all live_actions::
//!
//! It changes the token's Viewer's Follows, Reactions, Read Marker and League order, and puts
//! each back. Never point it at production.

use serde_json::json;
use sportsline::api::Client;
use sportsline::api::actions::{self, ActionError, Scope, Transport, new_key};

fn client() -> Option<Client> {
    let url = std::env::var("SPORTSLINE_IT_URL").ok()?;
    let token = std::env::var("SPORTSLINE_IT_TOKEN").ok()?;
    assert!(!url.contains("sportsline.dev"), "integration tests never run against production");
    Some(Client::new(&url, &token))
}

#[test]
fn account_actions_round_trip_and_replay() {
    let Some(c) = client() else { return };
    let me = c.viewer().expect("/viewer");
    let team = c
        .timeline(&sportsline::api::TimelineQuery::Scope("all".into()), None)
        .expect("timeline")
        .items
        .first()
        .map(|i| (i.home_team.id.clone(), i.id.clone()))
        .expect("an item to act on");

    // Follow a Team, then unfollow it.
    let after = c.follow(&new_key(), "team", &team.0, true).expect("follow");
    assert!(after.iter().any(|f| matches!(&f.follow, sportsline::api::ViewerFollow::Team { team_id } if *team_id == team.0)));
    let after = c.follow(&new_key(), "team", &team.0, false).expect("unfollow");
    assert!(!after.iter().any(|f| matches!(&f.follow, sportsline::api::ViewerFollow::Team { team_id } if *team_id == team.0)));

    // The same key twice: the second is the first's answer, replayed; nothing runs again.
    let key = new_key();
    let body = json!({ "itemId": team.1, "emoji": "🔥" });
    let first = c.post("/api/v1/reactions", &key, &body).expect("answer");
    let second = c.post("/api/v1/reactions", &key, &body).expect("answer");
    assert_eq!(first.status, 204);
    assert_eq!(second.status, 204);
    // The same key with another body is refused.
    let mismatch = actions::post(&c, "/api/v1/reactions", &key, &json!({ "itemId": team.1, "emoji": "👏" }));
    assert!(matches!(mismatch, Err(ActionError::Refused { status: 422, .. })), "{mismatch:?}");
    c.react(&new_key(), &team.1, None).expect("clear the reaction");

    // The Read Marker only moves forward.
    c.read_marker(&new_key(), &chrono::Utc::now().to_rfc3339()).expect("read marker");

    // League order: save it reversed, then put it back.
    let (order, hidden) = (me.leagues.order.clone(), me.leagues.hidden.clone());
    let reversed: Vec<_> = order.iter().rev().copied().collect();
    let saved = c.league_order(&new_key(), &reversed, &hidden).expect("league order");
    assert_eq!(saved.order, reversed);
    c.league_order(&new_key(), &order, &hidden).expect("restore league order");
}

#[test]
fn money_and_roster_need_their_switch() {
    let Some(c) = client() else { return };
    let quote = c.cash_out_quote(&new_key(), "pr_none", None);
    assert!(matches!(quote, Err(ActionError::MissingScope { scope: Scope::Trade, .. })), "{quote:?}");
    assert!(c.trades().is_err_and(|e| e.is_missing_scope()));
    let decide = c.decide_trade(&new_key(), "tp_none", true);
    assert!(matches!(decide, Err(ActionError::MissingScope { scope: Scope::Trade, .. })), "{decide:?}");
    let drop = actions::MoveDraft::Drop { player: actions::MovePlayer { espn_id: 1, name: "Nobody".into() } };
    let moved = c.roster_move(&new_key(), "fl_none", &new_key(), &drop, None);
    assert!(matches!(moved, Err(ActionError::MissingScope { scope: Scope::Roster, .. })), "{moved:?}");
}
