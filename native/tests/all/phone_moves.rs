//! Roster moves on the phone, on demo data: every state on every phone and text size, and the lock.
//! What's really sent is counted at the stand-in for ESPN (docs/design/iphone.md, "Roster moves").

use super::*;
use sportsline::api::actions::{ActionError, AvailablePlayer, FantasyMove, LandsOn, MoveOptions, Scope};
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
        "landsOn": { "period": 40, "date": "2026-09-30", "isNow": false },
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
        "drop": { "espnId": 2, "name": LONG }, "landsOn": if kind == "claim" { None } else { Some(serde_json::json!({ "period": 40, "date": "2026-09-30", "isNow": false })) },
        "createdAt": chrono::Utc::now().to_rfc3339()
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
    for word in ["Waiver claim", LONG, "Drop a player", "Confirm claim · $1", WHEN_WAIVERS] {
        assert!(said(&rt).to_lowercase().contains(&word.to_lowercase()), "{word}: {}", said(&rt));
    }
    assert!(!said(&rt).contains("goes to waivers"), "no one is dropped");
    go(&mut rt, "move-out");
    go(&mut rt, "drop-4");
    assert!(!said(&rt).contains("goes to waivers"), "{}", said(&rt));
    go(&mut rt, "bid-up");
    assert!(said(&rt).contains("Confirm claim · $2"));
    go(&mut rt, "move-confirm");
    let s = &rt.state;
    assert!(s.phone.moves.sheet.is_none(), "there's nothing left to confirm");
    let h = &s.phone.moves.list[0];
    assert_eq!(h.mv.words(), format!("Claim {LONG} ($2), drop Jordan Clarkson"));
    assert!(matches!(&h.stage, Stage::Over(_)) && s.phone.moves.lock(ID).is_none());
    assert!(said(&rt).contains("Waiting on waivers"), "{}", said(&rt));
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

fn lands(period: i64, date: &str, is_now: bool) -> LandsOn {
    LandsOn { period, date: date.parse().ok(), is_now }
}

/// The open league's sport, and the period it's in.
fn counts(rt: &mut Runtime<State>, sport: &str, period: i64) {
    rt.update(|s, _| {
        let listed = match &mut s.fantasy {
            Load::Ready(f) => f.leagues.iter_mut().find(|l| l.id == ID),
            _ => None,
        };
        let open = match &mut s.league {
            Some((id, Load::Ready(p))) if id == ID => Some(&mut p.league),
            _ => None,
        };
        for l in listed.into_iter().chain(open) {
            l.sport = sport.into();
            if let Some(m) = &mut l.matchup {
                m.scoring_period = Some(period);
            }
        }
    });
}

/// The one line that says when.
fn effect(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().rfind(|e| !e.exiting && e.key.as_deref() == Some("move-effect")).and_then(|e| e.text)
}

/// No one is put "in" or "out", released, cut or picked up.
fn only_adds_and_drops(rt: &Runtime<State>) {
    let words = said(rt).to_lowercase();
    for no in [" in.", " out.", "in sat", "out sat", "who goes", "pick up", "release", " cut", "no one"] {
        assert!(!words.contains(no), "{no}: {words}");
    }
}

const AGAIN: &str = "This now takes effect Saturday, December 26. Confirm again.";
const WHEN_WAIVERS: &str = "Takes effect when waivers run, if your claim wins";

#[test]
fn the_sheet_says_when_it_takes_effect_once() {
    let mut rt = phone();
    players(&mut rt);
    let undated = |period, is_now| Some(LandsOn { period, date: None, is_now });
    for (sport, now, when, said_) in [
        ("basketball", 67, None, None),
        ("basketball", 67, Some(lands(67, "2026-12-25", true)), Some("Takes effect today")),
        ("basketball", 67, Some(lands(68, "2026-12-26", false)), Some("Takes effect Saturday, December 26")),
        ("football", 16, undated(17, false), Some("Takes effect Week 17")),
        ("football", 16, undated(16, true), Some("Takes effect today")),
        // ESPN's schedule is down.
        ("basketball", 67, undated(67, true), Some("Takes effect today")),
        ("basketball", 67, undated(68, false), Some("Takes effect tomorrow")),
        ("baseball", 66, undated(68, false), Some("Takes effect later")),
    ] {
        counts(&mut rt, sport, now);
        tap_state(&mut rt, |s| {
            s.moves.insert(ID.into(), Load::Ready(MoveOptions { lands_on: when.clone(), moves: vec![], ..options() }));
        });
        for (kind, who) in [(Kind::Add, Some(available(false))), (Kind::Drop, Some((&options().roster[3]).into()))] {
            start(&mut rt, kind, who);
            assert_eq!(effect(&rt).as_deref(), said_, "{when:?}");
            assert_eq!(said(&rt).matches("Takes effect").count(), said_.iter().count(), "{when:?}");
            only_adds_and_drops(&rt);
        }
        start(&mut rt, Kind::Claim, Some(available(true)));
        assert_eq!(effect(&rt).as_deref(), Some(WHEN_WAIVERS));
    }
}

#[test]
fn a_move_that_does_both_is_an_add_drop() {
    let mut rt = phone();
    players(&mut rt);
    start(&mut rt, Kind::Add, Some(available(false)));
    assert!(said(&rt).contains("Confirm add") && !said(&rt).contains("Add/Drop"));
    go(&mut rt, "move-out");
    assert!(said(&rt).contains("Drop a player"));
    go(&mut rt, "drop-4");
    for word in ["Add/Drop", "Confirm add/drop", "+", "−"] {
        assert!(said(&rt).contains(word), "{word}: {}", said(&rt));
    }
    go(&mut rt, "move-confirm");
    assert!(said(&rt).contains("Added & dropped"), "{}", said(&rt));
    only_adds_and_drops(&rt);
}

#[test]
fn the_signs_can_be_read_on_every_ground() {
    let light = |c: rune::Color| {
        let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
    };
    for dark in [true, false] {
        let k = sportsline::ui::theme::sig(dark);
        for ink in [sportsline::ui::signal::plus(k), k.negative] {
            for ground in [k.bg, k.surface, k.well] {
                let (a, b) = (light(ink), light(ground));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "dark {dark}: {ratio}");
            }
        }
    }
}

#[test]
fn a_move_whose_day_changed_is_asked_again_and_not_sent_by_itself() {
    let mut rt = phone();
    players(&mut rt);
    tap_state(&mut rt, |s| {
        s.moves.insert(ID.into(), Load::Ready(MoveOptions { lands_on: Some(lands(67, "2026-12-25", true)), ..options() }));
    });
    start(&mut rt, Kind::Add, Some(available(false)));
    go(&mut rt, "move-out");
    go(&mut rt, "drop-4");
    // Not the demo's answer: the server's, that a Game has started since.
    let changed = |rt: &mut Runtime<State>, up: bool| {
        rt.update(|s, _| {
            let id = s.phone.moves.list[0].mv.id.clone();
            s.phone.moves.list[0].stage = Stage::Sending;
            s.phone.moves.open = up.then(|| id.clone());
            let moved = ActionError::Landing {
                lands_on: lands(68, "2026-12-26", false),
                message: "This now takes effect Week 68. Confirm again.".into(),
            };
            moves::apply(s, Answer::Sent { id, result: Err(moved), lost: false });
        });
        slide(rt);
    };
    go(&mut rt, "move-confirm");
    let sent = rt.state.phone.moves.list[0].mv.clone();
    assert_eq!(sent.lands.as_ref().map(|l| l.period), Some(67), "the day shown is the day sent");
    changed(&mut rt, true);
    assert!(rt.state.phone.moves.list.is_empty() && rt.state.phone.moves.lock(ID).is_none(), "nothing was sent");
    assert_eq!(effect(&rt).as_deref(), Some(AGAIN));
    assert!(said(&rt).contains("Confirm add/drop") && said(&rt).contains("Jordan Clarkson"), "{}", said(&rt));
    go(&mut rt, "move-confirm");
    let again = rt.state.phone.moves.list[0].mv.clone();
    assert_eq!(again.lands.as_ref().map(|l| l.period), Some(68));
    assert_eq!(again.id, sent.id, "the same move, so it can't be made twice");
    assert_ne!(again.key, sent.key);
    assert!(said(&rt).contains("Added & dropped") && said(&rt).contains("Takes effect Saturday, December 26"), "{}", said(&rt));
    // With its sheet gone there's nothing to go back to.
    changed(&mut rt, false);
    assert!(rt.state.phone.moves.sheet.is_none() && rt.state.phone.moves.lock(ID).is_none());
    assert!(
        rt.state.notice.as_ref().is_some_and(|n| n.text.contains("This now takes effect Saturday, December 26. Nothing changed.")),
        "{:?}",
        rt.state.notice
    );
}

#[test]
fn a_day_that_changed_after_a_lost_try_settles_by_its_record() {
    let mut rt = phone();
    players(&mut rt);
    tap_state(&mut rt, |s| {
        s.phone.moves.list = vec![Held::new(held("mv", 0), Stage::Sending)];
        s.phone.moves.open = Some("mv".into());
    });
    rt.update(|s, _| {
        let moved = ActionError::Landing { lands_on: lands(68, "2026-12-26", false), message: String::new() };
        moves::apply(s, Answer::Sent { id: "mv".into(), result: Err(moved), lost: true });
    });
    settle(&mut rt);
    assert!(rt.state.phone.moves.lock(ID).is_some(), "the first try may have gone through");
}

#[test]
fn your_moves_say_when_until_that_day_is_over() {
    let mut rt = phone();
    players(&mut rt);
    let today = sportsline::ui::matchup::sports_today(&rt.state);
    let day = |n: i64| Some(today + chrono::Duration::days(n));
    let long = |n| day(n).unwrap().format("Takes effect %A, %B %-d").to_string();
    counts(&mut rt, "football", 67);
    for (date, is_now, said_) in [
        (day(1), false, Some(long(1))),
        (day(0), true, Some("Takes effect today".into())),
        (day(-1), true, None),
        // Football gives no date: the day it was made.
        (None, true, Some("Takes effect today".into())),
    ] {
        tap_state(&mut rt, |s| {
            let made = FantasyMove {
                lands_on: Some(LandsOn { period: 68, date, is_now }),
                created_at: format!("{today}T18:00:00Z"),
                ..record("m9", "add", "done", None)
            };
            s.moves.insert(ID.into(), Load::Ready(MoveOptions { moves: vec![made], ..options() }));
            s.phone.moves.all = true;
        });
        let all = said(&rt);
        assert_eq!(all.contains("Takes effect"), said_.is_some(), "{date:?}: {all}");
        assert!(said_.is_none_or(|t| all.contains(&t)), "{date:?}: {all}");
        only_adds_and_drops(&rt);
    }
}

#[test]
fn a_day_without_a_date_isnt_still_to_come_the_day_after() {
    let mut rt = phone();
    players(&mut rt);
    counts(&mut rt, "basketball", 67);
    let today = sportsline::ui::matchup::sports_today(&rt.state);
    for (ago, said_) in [(0, true), (1, false)] {
        tap_state(&mut rt, |s| {
            let made = FantasyMove {
                lands_on: Some(LandsOn { period: 68, date: None, is_now: false }),
                created_at: format!("{}T18:00:00Z", today - chrono::Duration::days(ago)),
                ..record("m9", "add", "done", None)
            };
            s.moves.insert(ID.into(), Load::Ready(MoveOptions { moves: vec![made], ..options() }));
            s.phone.moves.all = true;
        });
        assert_eq!(said(&rt).contains("Takes effect tomorrow"), said_, "{ago}: {}", said(&rt));
        assert!(!said(&rt).contains("Week 68"), "{}", said(&rt));
    }
}

/// What waits is over the list; what's over is one line under it, until it's asked for.
#[test]
fn only_moves_that_wait_stand_over_the_players() {
    let mut rt = phone();
    players(&mut rt);
    let (waits, done) = (record("m1", "claim", "pending", None), record("m2", "add", "done", None));
    tap_state(&mut rt, |s| {
        s.moves.insert(ID.into(), Load::Ready(MoveOptions { moves: vec![done.clone(), waits.clone()], ..options() }));
    });
    let y = |rt: &Runtime<State>, key: &str| rect(rt, key).unwrap_or_else(|| panic!("no {key}"))[1];
    assert!(y(&rt, "your-moves") < y(&rt, "players-bar") && y(&rt, "available-table-0") < y(&rt, "finished-moves"));
    assert!(said(&rt).contains("Waiting for waivers") && !said(&rt).contains("Done ·"));
    tap_state(&mut rt, |s| s.phone.moves.all = true);
    assert!(said(&rt).contains("Done ·"));
    tap_state(&mut rt, |s| {
        s.moves.insert(ID.into(), Load::Ready(MoveOptions { moves: vec![], ..options() }));
    });
    assert!(rect(&rt, "your-moves").is_none() && rect(&rt, "finished-moves").is_none());
    // An icon each, a finger wide, said in words.
    let keys: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("move-"))).collect();
    assert!(!keys.is_empty());
    for e in keys {
        assert!(e.rect[2] >= 43.9 && e.rect[3] >= 43.9, "{:?}", e.rect);
        assert!(e.label.as_deref().is_some_and(|l| l.starts_with("Add ") || l.starts_with("Claim ")), "{:?}", e.label);
    }
}

/// The sheet says when the one coming in plays next, and it's read from the day the sheet itself shows.
#[test]
fn the_sheet_says_their_next_game() {
    let mut rt = phone();
    players(&mut rt);
    let day = sportsline::ui::matchup::sports_today(&rt.state) + chrono::Duration::days(1);
    let at = day.and_hms_opt(23, 0, 0).unwrap().and_utc().timestamp_millis();
    let p: AvailablePlayer = serde_json::from_value(serde_json::json!({
        "espnId": 902, "name": "A B", "teamAbbrev": "LAR", "injury": null, "owned": 40, "waivers": false,
        "nextGame": { "startsAt": at, "opponent": "SEA", "home": false, "tbd": false }
    }))
    .unwrap();
    start(&mut rt, Kind::Add, Some((&p).into()));
    let said = said(&rt);
    assert!(said.contains(&day.format("%A").to_string()) && said.contains("@ SEA"), "{said}");
}
