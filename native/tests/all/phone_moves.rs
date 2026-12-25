//! Roster moves on the phone, on demo data: every state on every phone and text size, and the lock.
//! What's really sent is counted at the stand-in for ESPN (docs/design/iphone.md, "Roster moves").

use super::*;
use sportsline::api::actions::{ActionError, AvailablePlayer, FantasyMove, MoveOptions, Scope};
use sportsline::phone::league::{self, Tab};
use sportsline::phone::moves::net::Answer;
use sportsline::phone::moves::record::{Book, Kind, MINUTE, Move, now};
use sportsline::phone::moves::{self, Face, Held, Stage};

const ID: &str = "fl_mock_1";

fn options() -> MoveOptions {
    let player = |i: i64, name: &str| {
        serde_json::json!({ "espnId": i, "name": name, "slot": if i % 2 == 0 { "FLEX" } else { "Bench" }, "starter": i % 2 == 0,
                            "injury": if i == 3 { Some("QUESTIONABLE") } else { None }, "teamAbbrev": "PHI" })
    };
    let roster: Vec<_> = (1..=16).map(|i| player(i, if i == 2 { LONG } else { "Jordan Clarkson" })).collect();
    serde_json::from_value(serde_json::json!({
        "enabled": true, "roster": roster, "budget": { "left": 87, "total": 100, "minimum": 1 },
        "moves": [record("m1", "claim", "pending", None), record("m2", "add", "refused", Some("Your roster is full. Drop a player to add another.")),
                  record("m3", "drop", "done", None)]
    }))
    .unwrap()
}

fn record(id: &str, kind: &str, status: &str, reason: Option<&str>) -> FantasyMove {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": kind, "status": status, "reason": reason, "bid": if kind == "claim" { Some(7) } else { None },
        "add": if kind == "drop" { None } else { Some(serde_json::json!({ "espnId": 901, "name": LONG })) },
        "drop": { "espnId": 2, "name": LONG }, "createdAt": chrono::Utc::now().to_rfc3339()
    }))
    .unwrap()
}

fn available(waivers: bool) -> Face {
    let p: AvailablePlayer = serde_json::from_value(serde_json::json!({
        "espnId": if waivers { 901 } else { 902 }, "name": LONG, "teamAbbrev": "LAR", "injury": "QUESTIONABLE", "owned": 40, "waivers": waivers
    }))
    .unwrap();
    (&p).into()
}

fn held(id: &str, minutes: i64) -> Move {
    serde_json::from_value(serde_json::json!({
        "viewer": "demo", "leagueId": ID, "league": LONG, "id": id, "key": "key-1234", "kind": "claim",
        "add": { "espnId": 901, "name": LONG }, "drop": { "espnId": 2, "name": LONG }, "bid": 7, "sentAt": now() - minutes * MINUTE
    }))
    .unwrap()
}

fn tick(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        moves::poll(s, tx);
    });
    settle(rt);
}

/// The league's PLAYERS, where moves can be made.
fn players(rt: &mut Runtime<State>) {
    open(rt, Page::League(ID.into()));
    tick(rt);
    rt.update(|s, _| {
        league::change(s, ID, |l| l.tab = Tab::Players);
    });
    tick(rt);
    tap_state(rt, |s| {
        s.moves.insert(ID.into(), Load::Ready(options()));
    });
}

fn start(rt: &mut Runtime<State>, kind: Kind, who: Option<Face>) {
    tap_state(rt, |s| {
        moves::close(s);
        s.phone.moves.sheet = None;
        moves::start(s, ID, kind, who);
    });
    slide(rt);
}

/// The sheet is inside the screen, what's in it is inside the sheet, and its keys can be reached.
fn sheet_fits(rt: &Runtime<State>, what: &str) {
    let [_, _, width, height] = rect(rt, "root").expect("the app");
    let mut seen = 0;
    for e in rt.elements() {
        if e.exiting || e.rect[2] <= 0.0 || !e.path.split('/').any(|p| p == "move-sheet") {
            continue;
        }
        assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        if e.path.split('/').all(|p| p != "move-scroll") {
            assert!(e.rect[1] >= 0.0 && e.rect[1] + e.rect[3] <= height + 0.5, "{what}: {} is {:?} of {height}", e.path, e.rect);
        }
        let pressed = matches!(e.role, "button" | "link" | "radio") && e.key.is_some();
        assert!(!pressed || e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
        seen += 1;
    }
    assert!(seen > 5, "{what}: {seen} elements");
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, _, what| {
        players(rt);
        fits(rt, &format!("{what}: players"));
        assert!(rect(rt, "drop-a-player").is_some(), "{what}");
        tap_state(rt, |s| s.phone.moves.all = true);
        fits(rt, &format!("{what}: every move"));
        for (kind, who) in [(Kind::Add, Some(available(false))), (Kind::Claim, Some(available(true))), (Kind::Drop, None)] {
            start(rt, kind, who);
            sheet_fits(rt, &format!("{what}: {kind:?}"));
            tap_state(rt, |s| {
                let long = (&options().roster[1]).into();
                let x = s.phone.moves.sheet.as_mut().unwrap();
                (x.picking, x.drop) = (false, Some(long));
                x.problem = Some("This iPhone couldn’t save the move, so it wasn’t sent.".into());
                s.phone.moves.bid = rune::TextEdit::new("870");
            });
            sheet_fits(rt, &format!("{what}: {kind:?}, with a drop"));
        }
        let over = |r: FantasyMove| moves::record::Over::Record(r);
        let refused = "This player’s game has started, so they’re locked until Tuesday.";
        for stage in [
            Stage::Sending,
            Stage::Checking,
            Stage::Over(over(record("mv", "add", "done", None))),
            Stage::Over(over(record("mv", "claim", "pending", None))),
            Stage::Over(over(record("mv", "claim", "lost", None))),
            Stage::Over(over(record("mv", "add", "refused", Some(refused)))),
            Stage::Over(moves::record::Over::Nothing("It never reached ESPN. Nothing changed.".into())),
            Stage::Over(moves::record::Over::NoSwitch),
        ] {
            tap_state(rt, |s| {
                s.phone.moves.sheet = None;
                s.phone.moves.list = vec![Held::new(held("mv", 1), stage.clone())];
                s.phone.moves.open = Some("mv".into());
            });
            slide(rt);
            sheet_fits(rt, &format!("{what}: {stage:?}"));
            tap_state(rt, |s| s.phone.moves.open = None);
            fits(rt, &format!("{what}: {stage:?} under it"));
        }
        for off in
            [Load::Locked(Scope::Roster), Load::Ready(MoveOptions { enabled: false, ..options() }), Load::Failed("No answer.".into())]
        {
            tap_state(rt, |s| {
                s.phone.moves.list.clear();
                s.moves.insert(ID.into(), off);
            });
            fits(rt, &format!("{what}: off"));
            assert!(rect(rt, "drop-a-player").is_none(), "{what}");
        }
    });
}

fn phone() -> Runtime<State> {
    demo(PHONE.0, PHONE.1, 1.0, false)
}

#[test]
fn a_move_is_confirmed_once_and_named_in_full() {
    let mut rt = phone();
    players(&mut rt);
    start(&mut rt, Kind::Claim, Some(available(true)));
    for word in ["Waiver claim", LONG, "In, if the claim wins", "Out, if the claim wins", "No one", "Confirm claim · $1"] {
        assert!(said(&rt).to_lowercase().contains(&word.to_lowercase()), "{word}: {}", said(&rt));
    }
    assert!(!said(&rt).contains("goes to waivers"), "no one is dropped");
    go(&mut rt, "move-out");
    go(&mut rt, "drop-4");
    assert!(said(&rt).contains("If the claim wins, Jordan Clarkson goes to waivers, where any team can claim them."), "{}", said(&rt));
    go(&mut rt, "bid-up");
    assert!(said(&rt).contains("Confirm claim · $2"));
    go(&mut rt, "move-confirm");
    let s = &rt.state;
    assert!(s.phone.moves.sheet.is_none(), "there's nothing left to confirm");
    let h = &s.phone.moves.list[0];
    assert_eq!(h.mv.words(), format!("Claim {LONG} ($2), drop Jordan Clarkson"));
    assert!(matches!(&h.stage, Stage::Over(_)) && s.phone.moves.lock(ID).is_none());
    assert!(said(&rt).contains("Claim sent"), "{}", said(&rt));
    go(&mut rt, "move-done");
    assert!(rt.state.phone.moves.list.is_empty() && rect(&rt, "move-sheet").is_none());
}

#[test]
fn only_a_bid_that_can_be_made_is_confirmed() {
    let mut rt = phone();
    players(&mut rt);
    start(&mut rt, Kind::Claim, Some(available(true)));
    for (typed, ok) in [("", false), ("0", false), ("88", false), ("1.5", false), ("-4", false), ("1", true), ("87", true)] {
        tap_state(&mut rt, |s| s.phone.moves.bid = rune::TextEdit::new(typed));
        assert_eq!(moves::ready(&rt.state), ok, "{typed}");
        assert_eq!(rect(&rt, "bid-wrong").is_none(), ok, "{typed}");
    }
    // Without a budget there's nothing to bid.
    tap_state(&mut rt, |s| {
        s.moves.insert(ID.into(), Load::Ready(MoveOptions { budget: None, ..options() }));
        s.phone.moves.bid = rune::TextEdit::new("");
    });
    assert!(moves::ready(&rt.state) && rect(&rt, "move-bid").is_none() && said(&rt).contains("Confirm claim"));
}

#[test]
fn a_move_that_cant_be_kept_isnt_sent() {
    let mut rt = phone();
    players(&mut rt);
    start(&mut rt, Kind::Add, Some(available(false)));
    tap_state(&mut rt, |s| (s.phone.moves.viewer, s.phone.moves.book) = (Some("v1".into()), Book::Closed));
    go(&mut rt, "move-confirm");
    assert!(rt.state.phone.moves.list.is_empty());
    assert!(said(&rt).contains("couldn’t save the move, so it wasn’t sent"), "{}", said(&rt));
}

#[test]
fn an_unanswered_move_locks_its_league_until_the_rosters_say() {
    let mut rt = phone();
    players(&mut rt);
    tap_state(&mut rt, |s| s.phone.moves.list = vec![Held::new(held("mv", 0), Stage::Sending)]);
    rt.update(|s, _| {
        moves::apply(s, Answer::Sent { id: "mv".into(), result: Err(ActionError::Uncertain("cut".into())), lost: true });
    });
    settle(&mut rt);
    let looked = |rt: &mut Runtime<State>, rosters: bool, m: MoveOptions| {
        rt.update(|s, _| {
            moves::apply(s, Answer::Looked { league_id: ID.into(), rosters, asked_at: now(), result: Ok(m) });
        });
        settle(rt);
    };
    // Every way in shows the one it's waiting on.
    for kind in [Kind::Add, Kind::Drop, Kind::Claim] {
        tap_state(&mut rt, |s| moves::start(s, ID, kind, None));
        assert!(rt.state.phone.moves.sheet.is_none(), "{kind:?}");
        assert_eq!(rt.state.phone.moves.open.as_deref(), Some("mv"));
    }
    slide(&mut rt);
    assert!(said(&rt).contains("No answer from ESPN"), "{}", said(&rt));
    // Another league isn't held up.
    assert!(rt.state.phone.moves.lock("another").is_none());
    let with = |status: &str| {
        let mut m = options();
        m.moves.insert(0, record("mv", "claim", status, None));
        m
    };
    looked(&mut rt, true, with("unknown"));
    looked(&mut rt, true, options()); // no record of it, but it was only just sent
    assert!(rt.state.phone.moves.lock(ID).is_some());
    looked(&mut rt, false, with("done"));
    assert!(rt.state.phone.moves.lock(ID).is_none());
    assert!(said(&rt).contains("Claim won"), "{}", said(&rt));
}

#[test]
fn a_kept_move_with_no_record_is_let_go_only_after_the_rosters_are_read() {
    let mut rt = phone();
    players(&mut rt);
    tap_state(&mut rt, |s| s.phone.moves.list = vec![Held::new(held("mv", 3), Stage::Checking)]);
    let looked = |rt: &mut Runtime<State>, rosters: bool| {
        rt.update(|s, _| {
            let mut m = options();
            m.moves.clear();
            moves::apply(s, Answer::Looked { league_id: ID.into(), rosters, asked_at: now(), result: Ok(m) });
        });
        settle(rt);
    };
    looked(&mut rt, false);
    assert!(rt.state.phone.moves.lock(ID).is_some());
    looked(&mut rt, true);
    assert!(rt.state.phone.moves.lock(ID).is_none());
    assert!(rt.state.notice.as_ref().is_some_and(|n| n.text.contains("never reached ESPN")), "said over whatever is up");
}

#[test]
fn a_move_made_elsewhere_locks_too_and_signing_out_keeps_the_lock() {
    let mut rt = phone();
    players(&mut rt);
    let mut m = options();
    m.moves.insert(0, record("web", "add", "unknown", None));
    rt.update(|s, _| {
        s.phone.moves.viewer = Some("v1".into());
        moves::apply(s, Answer::Read { league_id: ID.into(), result: Ok(m) });
    });
    settle(&mut rt);
    assert!(rt.state.phone.moves.lock(ID).is_some() && rect(&rt, "move-locked").is_some());
    tap_state(&mut rt, |s| s.phone.moves.signed_out());
    tap_state(&mut rt, |s| s.phone.moves.viewer = Some("someone else".into()));
    assert!(rt.state.phone.moves.lock(ID).is_none(), "nor for another Viewer");
    tap_state(&mut rt, |s| s.phone.moves.viewer = Some("v1".into()));
    assert!(rt.state.phone.moves.lock(ID).is_some());
}

#[test]
fn the_switch_being_off_hides_every_key() {
    let mut rt = phone();
    players(&mut rt);
    start(&mut rt, Kind::Add, Some(available(false)));
    tap_state(&mut rt, |s| {
        s.phone.moves.sheet = None;
        s.phone.moves.list = vec![Held::new(held("mv", 0), Stage::Sending)];
    });
    rt.update(|s, _| {
        let off = ActionError::MissingScope { scope: Scope::Roster, message: String::new() };
        moves::apply(s, Answer::Sent { id: "mv".into(), result: Err(off), lost: false });
    });
    settle(&mut rt);
    assert!(rt.state.phone.moves.lock(ID).is_none());
    assert!(rect(&rt, "moves-turn-on").is_some() && rect(&rt, "drop-a-player").is_none());
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("move-") && k != "move-locked")));
    assert!(said(&rt).contains("Roster moves are off for this iPhone"), "{}", said(&rt));
}
