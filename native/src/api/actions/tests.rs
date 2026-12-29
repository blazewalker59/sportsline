//! The action client against a scripted transport: what it sends and how it reads answers.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;

/// Answers in order; records every request's key and each sleep.
struct Fake {
    answers: RefCell<VecDeque<Result<Raw, String>>>,
    keys: RefCell<Vec<String>>,
    bodies: RefCell<Vec<Value>>,
    slept: RefCell<Vec<Duration>>,
}

impl Fake {
    fn new(answers: Vec<Result<Raw, String>>) -> Fake {
        Fake { answers: RefCell::new(answers.into()), keys: RefCell::default(), bodies: RefCell::default(), slept: RefCell::default() }
    }
}

impl Transport for Fake {
    fn post(&self, _path: &str, key: &str, body: &Value) -> Result<Raw, String> {
        self.keys.borrow_mut().push(key.to_string());
        self.bodies.borrow_mut().push(body.clone());
        self.answers.borrow_mut().pop_front().unwrap_or_else(|| Err("no more answers".into()))
    }
    fn sleep(&self, d: Duration) {
        self.slept.borrow_mut().push(d);
    }
}

fn ok(status: u16, body: Value) -> Result<Raw, String> {
    Ok(Raw { status, retry_after: None, body: body.to_string() })
}

fn err(status: u16, code: &str, extra: Value) -> Result<Raw, String> {
    let mut e = json!({ "code": code, "message": format!("{code} message") });
    if let (Some(o), Some(x)) = (e.as_object_mut(), extra.as_object()) {
        o.extend(x.clone());
    }
    Ok(Raw { status, retry_after: if code == "idempotency_in_progress" { Some(1) } else { None }, body: json!({ "error": e }).to_string() })
}

#[test]
fn keys_are_fresh_uuids() {
    let (a, b) = (new_key(), new_key());
    assert_ne!(a, b);
    assert_eq!(a.len(), 36);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
    assert_eq!(&a[14..15], "4", "version 4");
}

#[test]
fn a_lost_connection_is_retried_with_the_same_key() {
    let t = Fake::new(vec![Err("reset".into()), Err("timeout".into()), ok(200, json!({ "ok": true }))]);
    let out = post(&t, "/api/v1/follows", "key-1", &json!({ "a": 1 })).expect("third try answers");
    assert_eq!(out, Some(json!({ "ok": true })));
    assert_eq!(*t.keys.borrow(), vec!["key-1"; 3], "one action, one key");
    assert!(t.bodies.borrow().iter().all(|b| b == &json!({ "a": 1 })), "and the same body");
}

#[test]
fn still_running_waits_retry_after_and_asks_again_with_the_same_key() {
    let t = Fake::new(vec![
        err(409, "idempotency_in_progress", json!({})),
        err(409, "idempotency_in_progress", json!({})),
        ok(204, json!(null)),
    ]);
    assert_eq!(post(&t, "/api/v1/reactions", "k", &json!({})), Ok(None));
    assert_eq!(*t.keys.borrow(), vec!["k", "k", "k"]);
    assert_eq!(*t.slept.borrow(), vec![Duration::from_secs(1); 2]);
}

#[test]
fn never_answered_is_uncertain_not_failed() {
    let t = Fake::new(vec![Err("a".into()), Err("b".into()), Err("c".into())]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Uncertain(_))));
    let t = Fake::new((0..IN_PROGRESS_TRIES).map(|_| err(409, "idempotency_in_progress", json!({}))).collect());
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Uncertain(_))));
    let t = Fake::new(vec![err(500, "internal", json!({})), err(502, "internal", json!({})), err(500, "internal", json!({}))]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Uncertain(_))));
    assert_eq!(*t.keys.borrow(), vec!["k"; 3], "500s are retried with the key too");
}

#[test]
fn a_missing_scope_names_the_switch() {
    let t = Fake::new(vec![err(403, "missing_scope", json!({ "scope": "trade" }))]);
    let e = post(&t, "/x", "k", &json!({})).unwrap_err();
    assert!(matches!(e, ActionError::MissingScope { scope: Scope::Trade, .. }));
    assert_eq!(e.user_message(), "Turn on “Can cash out” for this Mac on the web’s Agents page.");
    let t = Fake::new(vec![err(403, "missing_scope", json!({ "scope": "roster" }))]);
    assert_eq!(
        post(&t, "/x", "k", &json!({})).unwrap_err().user_message(),
        "Turn on “Can make roster moves” for this Mac on the web’s Agents page."
    );
    assert_eq!(t.keys.borrow().len(), 1, "not retried");
}

#[test]
fn conflicts_and_refusals_are_final() {
    let t = Fake::new(vec![err(409, "price_moved", json!({}))]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Conflict { ref code, .. }) if code == "price_moved"));
    let t = Fake::new(vec![err(422, "idempotency_mismatch", json!({}))]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Refused { status: 422, .. })));
    let t = Fake::new(vec![err(400, "bad_request", json!({}))]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Refused { status: 400, .. })));
    let t = Fake::new(vec![err(401, "unauthorized", json!({}))]);
    assert_eq!(post(&t, "/x", "k", &json!({})), Err(ActionError::Unauthorized));
    assert_eq!(t.keys.borrow().len(), 1);
}

#[test]
fn move_drafts_build_the_servers_body() {
    let p = MovePlayer { espn_id: 42, name: "Josh Allen".into() };
    assert_eq!(
        MoveDraft::Drop { player: p.clone() }.body("m1", None),
        json!({ "moveId": "m1", "kind": "drop", "add": null, "dropId": 42, "bid": null })
    );
    assert_eq!(
        MoveDraft::Claim { add: p.clone(), drop: None, bid: Some(7) }.body("m2", None),
        json!({ "moveId": "m2", "kind": "claim", "add": { "espnId": 42, "name": "Josh Allen" }, "dropId": null, "bid": 7 })
    );
}

/// The fields we read are the schema's, under the same names.
#[test]
fn types_match_the_action_schemas() {
    let read = |n: &str| -> Value {
        let p = format!("{}/../api/schema/{n}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).expect("schema file")).expect("schema json")
    };
    let props = |s: &Value, def: &str| -> Vec<String> {
        s["$defs"][def]["properties"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default()
    };
    let check = |s: &Value, def: &str, ours: Value| {
        for k in ours.as_object().expect("object").keys() {
            assert!(props(s, def).contains(k), "{def}.{k} isn't in the schema");
        }
    };
    let q = CashOutQuote {
        kind: "single".into(),
        cash_out_id: "c".into(),
        prediction_id: "p".into(),
        side: "yes".into(),
        count: 1.0,
        quote: Some(SingleQuote {
            quote_id: "q".into(),
            price: 0.5,
            limit_price: 0.48,
            gross: 0.5,
            fees: 0.01,
            net: 0.49,
            min_proceeds: 0.48,
        }),
        expires_at: "t".into(),
        error: None,
    };
    let s = read("cash-out-quote.response");
    check(&s, "CashOutQuote", serde_json::to_value(&q).expect("json"));
    let c = CashOut {
        id: "c".into(),
        status: "filled".into(),
        kind: "single".into(),
        side: "yes".into(),
        count: 1.0,
        filled_count: Some(1.0),
        avg_price_dollars: Some(0.5),
        fees_dollars: Some(0.01),
        quote: Some(MakerQuote { id: "m".into(), price: 0.5, gross: 0.5, fees: 0.01, net: 0.49 }),
        error: None,
    };
    check(&read("cash-out.response"), "CashOut", serde_json::to_value(&c).expect("json"));
    // A recorded-shape trades answer decodes.
    let trading: Trading = serde_json::from_value(json!({
        "key": { "keyId": "k", "maxOrderDollars": 50, "maxDailyDollars": 200, "connectedAt": "2026-12-05T00:00:00Z" },
        "spentToday": 12.5,
        "trades": [{ "id": "t1", "viewerId": "v", "tokenId": "tok", "agentName": "Claude", "marketTicker": "KXNBA-X", "marketTitle": "Knicks win",
            "side": "yes", "action": "buy", "count": 10, "limitCents": 55, "maxCostDollars": 5.7, "note": "Momentum", "status": "pending",
            "createdAt": "2026-12-05T00:00:00Z", "expiresAt": "2026-12-05T00:10:00Z", "decidedAt": null, "approvedDay": null, "orderId": null,
            "filledCount": null, "avgPriceDollars": null, "feesDollars": null, "error": null, "deviceTokenId": null, "deviceName": null }]
    }))
    .expect("trades decode");
    assert_eq!(trading.trades[0].describe(), "Buy 10 YES at up to 55¢");
    check(&read("trades.response"), "TradeProposal", serde_json::to_value(&trading.trades[0]).expect("json"));
    let moves: MoveOptions = serde_json::from_value(json!({
        "enabled": true, "budget": null, "moves": [],
        "roster": [{ "espnId": 1, "name": "Josh Allen", "positionId": 1, "proTeamId": 2, "slot": "QB", "starter": true, "injury": null, "teamAbbrev": "BUF" }]
    }))
    .expect("moves decode");
    check(&read("roster-moves.response"), "RosterPlayer", serde_json::to_value(&moves.roster[0]).expect("json"));
}

#[test]
fn a_move_says_the_day_it_was_shown_and_hears_of_another() {
    let p = MovePlayer { espn_id: 42, name: "Josh Allen".into() };
    let add = MoveDraft::Add { add: p.clone(), drop: None };
    assert_eq!(add.body("m", Some(68))["landsOn"], json!(68));
    // Today's server isn't told, and a claim has no day.
    assert_eq!(add.body("m", None).get("landsOn"), None);
    assert_eq!(MoveDraft::Claim { add: p, drop: None, bid: None }.body("m", Some(68)).get("landsOn"), None);

    let lands_on = LandsOn { period: 68, date: "2026-12-26".parse().ok(), is_now: false };
    let t = Fake::new(vec![err(409, "landing_changed", json!({ "landsOn": { "period": 68, "date": "2026-12-26", "isNow": false } }))]);
    assert!(matches!(post(&t, "/x", "k", &json!({})), Err(ActionError::Landing { lands_on: l, .. }) if l == lands_on));
    assert_eq!(t.keys.borrow().len(), 1, "never sent again by itself");
}

#[test]
fn a_landing_day_in_words() {
    let l = |date: Option<&str>, is_now| LandsOn { period: 17, date: date.and_then(|d| d.parse().ok()), is_now };
    let days = |now| Counts { weeks: false, now };
    let weeks = Counts { weeks: true, now: Some(16) };
    assert_eq!(l(Some("2026-12-26"), false).effect(days(Some(16))), "Takes effect Saturday, December 26");
    assert_eq!(l(None, false).effect(weeks), "Takes effect Week 17");
    assert_eq!(l(Some("2026-12-25"), true).effect(days(None)), "Takes effect today");
    assert_eq!(l(Some("2026-12-25"), true).later(days(None)), None);
    // The schedule's down: never a period's number.
    assert_eq!(l(None, true).effect(days(Some(17))), "Takes effect today");
    assert_eq!(l(None, false).effect(days(Some(16))), "Takes effect tomorrow");
    for now in [None, Some(15), Some(17)] {
        assert_eq!(l(None, false).effect(days(now)), "Takes effect later");
    }
    assert_eq!(l(None, false).now_effect(days(None)), "This now takes effect later");
}
