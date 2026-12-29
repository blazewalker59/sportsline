//! ROSTER on the phone, on demo data: every state on every phone and text size, and that a tap sends at
//! most one change, of what's on screen. What's really sent is counted at the stand-in for ESPN.

use super::*;
use sportsline::api::actions::{ActionError, LandsOn};
use sportsline::phone::league::{self, Tab};
use sportsline::phone::lineup::net::Answer;
use sportsline::phone::lineup::quick::{self, Went};
use sportsline::phone::lineup::record::{Kept, LineupChange, MINUTE, now};
use sportsline::phone::lineup::{self, Board, Period, SCENES, Stage, Step, Way};
use sportsline::phone::moves::record::Book;
use sportsline::phone::voice;

const NBA: &str = "fl_espn_nba_points";
const NFL: &str = "fl_espn_nfl";
const GILGEOUS: &str = "man-4278073";
const MAXEY: &str = "man-4431678";
const BRUNSON: &str = "man-3934672";
const BANCHERO: &str = "man-4433218";
const TOMORROW: &str = "Takes effect Saturday, December 26";

/// What VoiceOver reads for a key, on the top screen.
fn label(rt: &Runtime<State>, key: &str) -> String {
    let e = rt.elements().into_iter().rfind(|e| !e.exiting && e.key.as_deref() == Some(key));
    e.and_then(|e| e.label.clone()).unwrap_or_else(|| panic!("no {key}"))
}

fn tick(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        lineup::poll(s, tx);
    });
    settle(rt);
}

/// The league's ROSTER, in one of the demo's named states.
fn roster(rt: &mut Runtime<State>, id: &str, scene: &str) {
    open(rt, Page::League(id.into()));
    tick(rt);
    let set = SCENES.iter().find(|(name, _)| *name == scene).expect("a scene").1;
    rt.update(|s, _| {
        s.phone.lineups = Default::default();
        s.phone.moves.viewer = Some("demo".into());
        s.moves.clear();
        set(s);
        s.phone.lineups.book = Book::Demo;
        league::change(s, id, |l| l.tab = Tab::Roster);
    });
    slide(rt);
}

/// Tap a row wherever it is.
fn go_any(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view_in("league-roster-scroll", key));
    settle(rt);
    go(rt, key);
}

fn phone() -> Runtime<State> {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, false);
    roster(&mut rt, NBA, "roster");
    voice::said();
    rt
}

fn slot_of(rt: &Runtime<State>, man: i64) -> Option<i64> {
    let b = lineup::shown(&rt.state, NBA)?;
    b.rows.iter().find(|r| r.player.as_ref().is_some_and(|m| m.id() == man)).map(|r| r.slot_id)
}

fn period(rt: &Runtime<State>) -> i64 {
    rt.state.phone.lineups.leagues[NBA].period
}

fn held(rt: &Runtime<State>) -> usize {
    rt.state.phone.lineups.held.len()
}

/// A change on its way, whose answer the test gives.
fn sending(rt: &mut Runtime<State>) -> String {
    roster(rt, NBA, "roster-saving");
    rt.state.phone.lineups.held.iter().find(|h| h.kept.league_id == NBA).unwrap().kept.id.clone()
}

fn answer(rt: &mut Runtime<State>, a: Answer) {
    tap_state(rt, |s| {
        lineup::apply(s, a);
    });
    tick(rt);
}

fn done(id: &str, status: &str, reason: Option<&str>) -> LineupChange {
    LineupChange { id: id.into(), period: Period { id: 66, date: None }, status: status.into(), reason: reason.map(Into::into) }
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, _, what| {
        for (scene, _) in SCENES {
            for id in [NBA, NFL] {
                roster(rt, id, scene);
                fits(rt, &format!("{what}: {scene} {id}"));
                for e in rt.elements() {
                    let ours = e.path.split('/').any(|p| p == "league-Roster") && !e.exiting && e.rect[2] > 0.0;
                    if ours && matches!(e.role, "button" | "tab" | "link") && e.key.is_some() {
                        assert!(e.rect[3] >= 43.5, "{what}: {scene}: {:?} is {:?}", e.key, e.rect);
                    }
                }
            }
        }
    });
}

/// The ink of a Player's words in their row.
fn ink(rt: &Runtime<State>, man: &str, says: &str) -> rune::Color {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.path.split('/').any(|p| p == man) && e.text.as_deref().is_some_and(|t| t.starts_with(says)));
    e.and_then(|e| e.text_color).unwrap_or_else(|| panic!("{man} doesn't say {says}"))
}

const WHITE: &str = "man-4395651";
const WAGNER: &str = "man-4566434";
const BOOKER: &str = "man-3136193";

fn change_man(rt: &mut Runtime<State>, id: i64, f: impl Fn(&mut lineup::Man)) {
    tap_state(rt, |s| {
        let t = s.phone.lineups.leagues.get_mut(NBA).unwrap();
        let Some(Load::Ready(b)) = t.boards.get_mut(&t.period) else { panic!("no Lineup") };
        b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == id).for_each(&f);
    });
}

/// The roster's Games, bench too but not IR, beside the starting places that have someone playing, on
/// whichever day is shown.
#[test]
fn it_counts_who_has_a_game_and_which_starters_play() {
    let mut rt = phone();
    let counts = |rt: &Runtime<State>| {
        let b = rt.state.phone.lineups.leagues[NBA].boards[&period(rt)].ready().unwrap().clone();
        let (games, starters) =
            (format!("With a game, {} players", b.with_a_game().unwrap()), format!("Starters playing, {} of 10", b.playing()));
        let said: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.label.clone()).collect();
        assert!(said.contains(&games) && said.contains(&starters), "{games}; {starters}: {said:?}");
        (b.with_a_game().unwrap(), b.playing())
    };
    // Booker is out with a Game; Gilgeous-Alexander has one, on the bench; Banchero's IR isn't counted.
    assert_eq!(counts(&rt), (9, 7));
    change_man(&mut rt, 4433218, |m| m.games = Some(vec![serde_json::from_str(r#"{"startsAt":1,"home":true}"#).unwrap()]));
    assert_eq!(counts(&rt), (9, 7));
    tap_state(&mut rt, |s| lineup::show(s, NBA, 67));
    slide(&mut rt);
    counts(&rt);
    // One is a player.
    rt.update(|s, _| {
        let Some(Load::Ready(b)) = s.phone.lineups.leagues.get_mut(NBA).unwrap().boards.get_mut(&67) else { panic!("no Lineup") };
        let mut men = b.rows.iter_mut().filter(|r| r.slot_id != 13).filter_map(|r| r.player.as_mut());
        men.next().unwrap().games = Some(vec![serde_json::from_str(r#"{"startsAt":1,"home":true}"#).unwrap()]);
        men.for_each(|m| m.games = Some(vec![]));
    });
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("With a game, 1 player")));
}

/// Green on the bench is a Game they could still start in: not one that's begun, been played, or that
/// they're out of.
#[test]
fn a_benched_player_with_a_game_to_come_is_marked() {
    let mut rt = phone();
    let marked = |rt: &Runtime<State>| label(rt, GILGEOUS).contains(", has a game, ");
    assert!(marked(&rt), "{}", label(&rt, GILGEOUS));
    let green = ink(&rt, GILGEOUS, "OKC vs SA");
    let plain = ink(&rt, MAXEY, "PHI @ CLE");
    assert_ne!(green, plain);
    assert!(green.g > green.r, "{green:?}: never the orange of a live Game");
    assert!(label(&rt, WHITE).starts_with("Bench, Coby White, No game"), "{}", label(&rt, WHITE));
    assert!(!label(&rt, MAXEY).contains("has a game"), "he starts");
    change_man(&mut rt, 4278073, |m| m.lock.locked = true);
    assert!(!marked(&rt) && ink(&rt, GILGEOUS, "OKC vs SA") == plain, "{}", label(&rt, GILGEOUS));
    change_man(&mut rt, 4278073, |m| (m.lock.locked, m.p.injury) = (false, Some("OUT".into())));
    assert!(!marked(&rt));
    change_man(&mut rt, 4278073, |m| m.p.injury = Some("DAY_TO_DAY".into()));
    assert!(marked(&rt));
    // ESPN hasn't locked him yet, and it's on, then over.
    for status in ["live", "final"] {
        change_man(&mut rt, 4278073, |m| (m.p.team_abbrev, m.p.team_id) = (Some("LAL".into()), None));
        rt.update(|s, _| {
            s.tl.games
                .values_mut()
                .filter(|g| g.away_team.abbreviation == "LAL" || g.home_team.abbreviation == "LAL")
                .for_each(|g| g.status = status.into())
        });
        settle(&mut rt);
        assert!(!marked(&rt), "{status}: {}", label(&rt, GILGEOUS));
    }
}

/// No Game is quieter than Out, neither fills its row, and both can be read.
#[test]
fn a_starter_without_a_game_is_quiet() {
    for dark in [true, false] {
        let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, dark);
        roster(&mut rt, NBA, "roster");
        let k = sportsline::ui::theme::sig(dark);
        let (off, out) = (ink(&rt, WAGNER, "No game"), ink(&rt, BOOKER, "Out"));
        assert_eq!(out, k.negative);
        assert_ne!(off, out);
        for c in [off, ink(&rt, GILGEOUS, "OKC vs SA")] {
            assert!(sportsline::ui::signal::contrast(c, k.surface) >= 4.5, "{c:?}");
        }
        for man in [WAGNER, BOOKER] {
            let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(man)).unwrap();
            assert_eq!(row.fill.a, 0.0, "{man}");
        }
        assert!(label(&rt, WAGNER).contains(", No game"));
    }
}

/// Brunson is on the court; Towns, in the same Game, has sat down.
#[test]
fn who_is_on_the_court_is_said() {
    let rt = phone();
    assert!(label(&rt, BRUNSON).contains(", Q4 2:31, on the court, "), "{}", label(&rt, BRUNSON));
    assert!(label(&rt, "man-3136195").contains(", Q4 2:31, 28.0 points"), "{}", label(&rt, "man-3136195"));
}

#[test]
fn a_swap_sends_on_one_tap_and_asks_nothing() {
    let mut rt = phone();
    go(&mut rt, GILGEOUS);
    assert!(label(&rt, MAXEY).starts_with("Swap with Tyrese Maxey, G"), "{}", label(&rt, MAXEY));
    assert_eq!(held(&rt), 0);
    go(&mut rt, MAXEY);
    assert_eq!((slot_of(&rt, 4278073), slot_of(&rt, 4431678)), (Some(5), Some(12)));
    assert!(!said(&rt).contains("Takes effect"), "the day on screen says it");
    assert!(voice::said().iter().any(|t| t == "Shai Gilgeous-Alexander moved"));
}

#[test]
fn someone_locked_cant_be_picked_up_or_swapped_with() {
    let mut rt = phone();
    assert!(label(&rt, BRUNSON).contains("locked, the game has started"), "{}", label(&rt, BRUNSON));
    go(&mut rt, GILGEOUS);
    assert!(!label(&rt, BRUNSON).contains("Swap"));
    go(&mut rt, BRUNSON);
    assert_eq!((held(&rt), slot_of(&rt, 3934672)), (0, Some(0)));
}

#[test]
fn a_move_that_counts_later_goes_to_that_day_and_waits() {
    let mut rt = phone();
    go(&mut rt, BANCHERO);
    slide(&mut rt);
    assert_eq!(period(&rt), 67);
    assert!(said(&rt).contains("Saturday, December 26"));
    go(&mut rt, "starters-empty-5");
    assert!(said(&rt).contains(TOMORROW), "{}", said(&rt));
    assert_eq!((held(&rt), slot_of(&rt, 4433218)), (0, Some(6)), "nothing is sent yet");
    assert_eq!(label(&rt, "roster-move"), format!("Move Paolo Banchero. {TOMORROW}"));
    // Anywhere else puts them back.
    go(&mut rt, MAXEY);
    assert_eq!(slot_of(&rt, 4433218), Some(13));
    assert!(rect(&rt, "roster-move").is_none());
    go(&mut rt, BANCHERO);
    go(&mut rt, "starters-empty-5");
    assert_eq!(slot_of(&rt, 4433218), Some(6), "it's the day on screen now: one tap");
    // Today's is as it was.
    tap_state(&mut rt, |s| lineup::show(s, NBA, 66));
    slide(&mut rt);
    assert_eq!(slot_of(&rt, 4433218), Some(13));
}

#[test]
fn what_waits_is_clear_of_the_dock_on_every_phone() {
    every(|rt, _, what| {
        roster(rt, NBA, "roster");
        go_any(rt, BANCHERO);
        slide(rt);
        slide(rt);
        let dock = rect(rt, "dock").expect("the dock")[1];
        let r = rect(rt, "starters-empty-5").expect("the place");
        assert!(r[1] >= 0.0 && r[1] + r[3] <= dock, "{what}: the lit place is {r:?}, the dock at {dock}");
        go_any(rt, "starters-empty-5");
        slide(rt);
        slide(rt);
        let r = rect(rt, "roster-move").expect("Move");
        assert!(r[1] + r[3] <= dock, "{what}: Move is {r:?}, the dock at {dock}");
    });
}

#[test]
fn move_sends_what_waits_once() {
    let mut rt = phone();
    go(&mut rt, BANCHERO);
    slide(&mut rt);
    go(&mut rt, "starters-empty-5");
    go(&mut rt, "roster-move");
    assert_eq!(slot_of(&rt, 4433218), Some(6));
    assert!(rect(&rt, "roster-move").is_none(), "there's nothing left to send");
    assert_eq!(voice::said().iter().filter(|t| *t == "Paolo Banchero moved").count(), 1);
}

#[test]
fn a_change_that_cant_be_kept_isnt_sent() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        s.phone.moves.viewer = Some("v1".into()); // the demo's own keeps nothing
        s.phone.lineups.book = Book::Closed;
    });
    go(&mut rt, GILGEOUS);
    go(&mut rt, MAXEY);
    assert_eq!((held(&rt), slot_of(&rt, 4278073)), (0, Some(12)));
    assert!(said(&rt).contains("couldn’t save the change"), "{}", said(&rt));
}

#[test]
fn one_change_at_a_time() {
    let mut rt = phone();
    sending(&mut rt);
    let n = held(&rt);
    go(&mut rt, "man-4871144");
    go(&mut rt, "man-4395651");
    assert_eq!(held(&rt), n);
    assert!(rt.state.phone.lineups.leagues[NBA].pick.is_none());
}

#[test]
fn a_refusal_puts_them_back_and_says_why() {
    let mut rt = phone();
    let id = sending(&mut rt);
    assert_eq!(slot_of(&rt, 4278073), Some(5));
    answer(&mut rt, Answer::Sent { id: id.clone(), result: Ok(done(&id, "refused", Some("That slot is full."))), lost: false });
    assert_eq!(slot_of(&rt, 4278073), Some(12));
    assert!(said(&rt).contains("That slot is full."));
    assert!(label(&rt, GILGEOUS).ends_with("not moved, That slot is full."), "{}", label(&rt, GILGEOUS));
    assert!(voice::said().iter().any(|t| t.contains("wasn’t moved. That slot is full.")));
}

#[test]
fn an_unknown_answer_keeps_the_league_until_its_record_says() {
    let mut rt = phone();
    let id = sending(&mut rt);
    answer(&mut rt, Answer::Sent { id: id.clone(), result: Err(ActionError::Uncertain("cut".into())), lost: true });
    assert!(said(&rt).contains("No answer from ESPN"), "{}", said(&rt));
    // No record, too soon to say it never went.
    answer(&mut rt, Answer::Followed { id: id.clone(), result: Ok(None) });
    assert!(lineup::sent(&rt.state, NBA).is_some());
    answer(&mut rt, Answer::Followed { id: id.clone(), result: Ok(Some(done(&id, "done", None))) });
    assert!(lineup::sent(&rt.state, NBA).is_none());
    assert_eq!(slot_of(&rt, 4278073), Some(5));
}

#[test]
fn a_day_that_changed_is_shown_and_not_sent_by_itself() {
    let mut rt = phone();
    let id = sending(&mut rt);
    let lands_on = LandsOn { period: 67, date: "2026-12-26".parse().ok(), is_now: false };
    answer(&mut rt, Answer::Sent { id, result: Err(ActionError::Landing { lands_on, message: String::new() }), lost: false });
    slide(&mut rt);
    assert!(lineup::sent(&rt.state, NBA).is_none());
    assert_eq!(period(&rt), 67);
    assert!(said(&rt).contains("This now takes effect Saturday, December 26"), "{}", said(&rt));
    for _ in 0..5 {
        tick(&mut rt);
    }
    assert!(lineup::sent(&rt.state, NBA).is_none(), "only another tap sends it");
    go(&mut rt, "roster-move");
    assert_eq!(slot_of(&rt, 4278073), Some(5));
}

#[test]
fn a_day_without_a_date_is_tomorrow_only_when_its_next() {
    for (lands, says) in [(67, "This now takes effect tomorrow"), (68, "This now takes effect later")] {
        let mut rt = phone();
        rt.update(|s, _| {
            for b in s.phone.lineups.leagues.get_mut(NBA).unwrap().boards.values_mut() {
                let Load::Ready(b) = b else { continue };
                (b.period.date, b.periods.current.date) = (None, None);
            }
        });
        let id = sending(&mut rt);
        let lands_on = LandsOn { period: lands, date: None, is_now: false };
        answer(&mut rt, Answer::Sent { id, result: Err(ActionError::Landing { lands_on, message: String::new() }), lost: false });
        assert!(voice::said().iter().any(|t| t.contains(says)), "{lands}: {:?}", voice::said());
        assert!(lineup::sent(&rt.state, NBA).is_none(), "asked about, not sent");
    }
}

#[test]
fn someone_picked_up_whose_game_starts_is_put_back() {
    let mut rt = phone();
    go(&mut rt, GILGEOUS);
    let mut b: Board = rt.state.phone.lineups.leagues[NBA].boards[&66].ready().unwrap().clone();
    for m in b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == 4278073) {
        m.lock.locked = true;
        m.moves.clear();
    }
    tap_state(&mut rt, |s| lineup::came_in(s, NBA, b));
    assert!(rt.state.phone.lineups.leagues[NBA].pick.is_none());
    assert!(voice::said().contains(&"Shai Gilgeous-Alexander is locked".to_string()));
    go(&mut rt, MAXEY);
    assert_eq!(held(&rt), 0);
}

#[test]
fn a_lineup_read_after_the_change_isnt_changed_again() {
    let mut rt = phone();
    sending(&mut rt);
    let mut b: Board = rt.state.phone.lineups.leagues[NBA].boards[&66].ready().unwrap().clone();
    b.make(&rt.state.phone.lineups.held.iter().find(|h| h.kept.league_id == NBA).unwrap().kept.change());
    tap_state(&mut rt, |s| lineup::came_in(s, NBA, b));
    assert_eq!((slot_of(&rt, 4278073), slot_of(&rt, 4431678)), (Some(5), Some(12)));
}

#[test]
fn a_kept_change_locks_its_league_after_a_restart_and_is_only_its_viewers() {
    let dir = tempfile::tempdir().unwrap();
    let kept = Kept {
        viewer: "demo".into(),
        league_id: NBA.into(),
        league: "Hoops".into(),
        id: "ch".into(),
        key: "key-1234".into(),
        period: 66,
        revision: "r1".into(),
        lands: LandsOn { period: 66, date: None, is_now: true },
        moves: vec![Step { man: 4278073, to: 5 }, Step { man: 4431678, to: 12 }],
        who: "Shai Gilgeous-Alexander".into(),
        sent_at: now() - 3 * MINUTE,
        quick: false,
    };
    Book::Dir(dir.path().into()).write_as("lineup-changes.json", std::slice::from_ref(&kept)).unwrap();
    let mut rt = phone();
    tap_state(&mut rt, |s| lineup::load(s, Book::Dir(dir.path().into())));
    assert_eq!(lineup::sent(&rt.state, NBA).map(|h| h.stage), Some(Stage::Checking));
    assert!(said(&rt).contains("No answer from ESPN"));
    tap_state(&mut rt, |s| s.phone.moves.viewer = Some("someone else".into()));
    assert!(lineup::sent(&rt.state, NBA).is_none());
    tap_state(&mut rt, |s| s.phone.moves.viewer = Some("demo".into()));
    // Three minutes on, with no record of it: it never went.
    answer(&mut rt, Answer::Followed { id: "ch".into(), result: Ok(None) });
    assert!(lineup::sent(&rt.state, NBA).is_none());
    assert!(said(&rt).contains("It never reached ESPN."));
}

#[test]
fn a_league_that_cant_be_set_is_only_shown() {
    let mut rt = phone();
    for scene in ["roster-look-only", "roster-off"] {
        roster(&mut rt, NBA, scene);
        let before = said(&rt);
        assert_eq!(before.contains("off for this iPhone"), scene == "roster-off", "{before}");
        assert!(!before.to_lowercase().contains("to fix"), "{scene}");
        assert_eq!(before.contains("OF 10") || before.contains("of 10"), scene == "roster-off", "{scene}: no schedule, no counts");
        assert!(rt.state.phone.lineups.leagues[NBA].pick.is_none());
    }
}

#[test]
fn an_empty_bench_place_says_empty_and_isnt_a_starting_one() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        let Some(Load::Ready(b)) = s.phone.lineups.leagues.get_mut(NBA).unwrap().boards.get_mut(&66) else { panic!("no Lineup") };
        let playing = b.playing();
        b.rows.iter_mut().filter(|r| r.slot_id == 12).for_each(|r| r.player = None);
        assert_eq!(b.playing(), playing);
    });
    let empty =
        rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("bench-empty") && e.text.as_deref() == Some("Empty")).count();
    assert_eq!(empty, 2, "{}", said(&rt));
}

#[test]
fn a_schedule_that_couldnt_be_read_says_nothing() {
    let mut rt = phone();
    assert!(said(&rt).contains("No game") && said(&rt).to_uppercase().contains("7 OF 10"), "{}", said(&rt));
    tap_state(&mut rt, |s| {
        let Some(Load::Ready(b)) = s.phone.lineups.leagues.get_mut(NBA).unwrap().boards.get_mut(&66) else { panic!("no Lineup") };
        b.rows.iter_mut().filter_map(|r| r.player.as_mut()).for_each(|m| m.games = None);
        assert_eq!(b.with_a_game(), None);
        (b.period.date, b.periods.current.date, b.periods.last.date) = (None, None, None);
    });
    assert!(!said(&rt).to_uppercase().contains("WEEK"), "{}", said(&rt));
    assert!(rect(&rt, "roster-day-66").is_some() && rect(&rt, "roster-day-67").is_some() && rect(&rt, "roster-day-68").is_none());
    assert!(!said(&rt).contains("No game"), "{}", said(&rt));
    assert!(!said(&rt).to_uppercase().contains("OF 10"), "{}", said(&rt));
}

#[test]
fn the_servers_nulls_are_read() {
    let text = r#"{"period":{"period":63,"date":null},"periods":{"unit":"day","current":{"period":63,"date":null},"last":{"period":164,"date":null}},
        "revision":"r","editable":false,"readOnlyReason":"something new","slots":[{"slotId":0,"slot":"PG","kind":"starter","count":1}],
        "rows":[{"slotId":0,"slot":"PG","kind":"starter","player":{"espnId":1,"name":"A","slot":"PG","slotId":0,"starter":true,"positionId":null,
        "lock":{"locked":true,"reason":"a new one","at":null},"moves":[],"games":[{"startsAt":1,"opponent":null,"home":false,"tbd":true}],"injury":null,
        "projected":null,"average":null,"points":null,"dayLine":null,"teamAbbrev":null,"teamLogo":null,"proTeamId":null}}]}"#;
    let b: Board = serde_json::from_str(text).unwrap();
    assert!(b.rows[0].player.as_ref().unwrap().locked());
}

// ---------------------------------------------------------------- Quick lineup

/// The sheet, as a real Viewer's: what's asked of the server is answered by the test.
fn quick(rt: &mut Runtime<State>, week: bool) {
    go(rt, "roster-quick");
    slide(rt);
    if week {
        go(rt, "quick-week");
        slide(rt);
    }
}

fn went(rt: &Runtime<State>) -> Vec<(i64, Went)> {
    let q = rt.state.phone.lineups.quick.as_ref().expect("the sheet");
    let mut v: Vec<_> = q.went.iter().map(|(d, w)| (*d, w.clone())).collect();
    v.sort_by_key(|(d, _)| *d);
    v
}

#[test]
fn quick_lineup_shows_every_move_and_sends_nothing_until_its_told() {
    let mut rt = phone();
    quick(&mut rt, false);
    let t = said(&rt);
    assert!(t.contains("Shai Gilgeous-Alexander") && t.contains("BN → UTIL") && t.contains("7 → 8 playing"), "{t}");
    assert!(t.contains("Takes effect today"), "{t}");
    assert_eq!(label(&rt, "quick-66-4278073"), "Shai Gilgeous-Alexander, Bench to UTIL");
    assert_eq!(label(&rt, "quick-head-66"), "Friday, December 25, 7 to 8 playing");
    assert_eq!((held(&rt), slot_of(&rt, 4278073)), (0, Some(12)), "nothing moves");
    go(&mut rt, "quick-close");
    slide(&mut rt);
    assert!(rt.state.phone.lineups.quick.is_none());
    assert_eq!(slot_of(&rt, 4278073), Some(12));
    // Then for real.
    quick(&mut rt, false);
    go(&mut rt, "quick-set");
    tick(&mut rt);
    slide(&mut rt);
    assert_eq!(went(&rt), [(66, Went::Set)]);
    assert!(said(&rt).contains("Lineup set"));
    assert!(voice::said().iter().any(|t| t == "Lineup set"));
    go(&mut rt, "quick-done");
    slide(&mut rt);
    assert_eq!(slot_of(&rt, 4278073), Some(11));
    // There's nothing more to do, and it says so.
    quick(&mut rt, false);
    assert!(said(&rt).contains("Already set"), "{}", said(&rt));
    assert!(rect(&rt, "quick-set").is_none());
}

#[test]
fn quick_lineup_sets_the_rest_of_the_matchup_day_by_day() {
    let mut rt = phone();
    quick(&mut rt, true);
    let t = said(&rt);
    for day in ["Friday, December 25", "Saturday, December 26", "Sunday, December 27"] {
        assert!(t.contains(day), "{day}: {t}");
    }
    assert!(!t.contains("Monday, December 28"));
    assert!(t.contains("Takes effect on each day shown"), "{t}");
    go(&mut rt, "quick-set");
    for _ in 0..6 {
        tick(&mut rt);
    }
    let days = went(&rt);
    assert_eq!(days.len(), 3);
    assert!(days.iter().all(|(_, w)| matches!(w, Went::Set | Went::Same)), "{days:?}");
    assert_eq!(held(&rt), 0);
}

/// A Viewer's own, with a server the test plays.
fn as_a_viewer(s: &mut State) {
    s.auth = sportsline::app::Auth::SignedIn { from_env: true };
    s.phone.moves.viewer = Some("v1".into());
}

fn plans(rt: &Runtime<State>) -> Vec<Board> {
    let q = rt.state.phone.lineups.quick.as_ref().unwrap();
    q.days().iter().map(|d| q.plan(*d).unwrap().board.clone()).collect()
}

/// Each day is read, then sent, one at a time; one that's refused doesn't stop the next, and it's told
/// which.
#[test]
fn a_week_that_only_partly_goes_says_which_days() {
    let mut rt = phone();
    quick(&mut rt, true);
    let (boards, id) = (plans(&rt), quick_id(&rt));
    rt.update(|s, tx| {
        as_a_viewer(s);
        quick::confirm(s, tx);
        for (b, status) in boards.iter().zip(["done", "refused", "done"]) {
            lineup::poll(s, tx);
            assert_eq!(s.phone.lineups.held.len(), 0, "it's read again first");
            lineup::apply(s, Answer::Looked { id: id.clone(), period: b.period.id, result: Ok(b.clone()) });
            assert_eq!(s.phone.lineups.held.len(), 1);
            let k = s.phone.lineups.held[0].kept.clone();
            assert_eq!((k.period, k.lands.period, &k.revision), (b.period.id, b.period.id, &b.revision));
            let r = LineupChange { period: b.period.clone(), ..done(&k.id, status, (status == "refused").then_some("That slot is full.")) };
            lineup::apply(s, Answer::Sent { id: k.id.clone(), result: Ok(r), lost: false });
        }
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    assert_eq!(went(&rt), [(66, Went::Set), (67, Went::Not("That slot is full.".into())), (68, Went::Set)]);
    let t = said(&rt);
    assert!(t.contains("2 of 3 days set") && t.contains("That slot is full."), "{t}");
    assert_eq!(label(&rt, "quick-head-67"), "Saturday, December 26, Not set");
}

fn places(b: &Board) -> std::collections::BTreeMap<i64, i64> {
    b.rows.iter().filter_map(|r| Some((r.player.as_ref()?.id(), r.slot_id))).collect()
}

/// ESPN copies a day's Lineup to the days after it that have none of their own, whichever those are: every
/// day still ends as it was shown, and one it can't be is said.
#[test]
fn each_day_ends_as_shown_when_the_one_before_carries_over() {
    for own in 0..4 {
        let mut rt = phone();
        quick(&mut rt, true);
        let id = quick_id(&rt);
        // A day with nothing to change is carried over to as well.
        let mut espn = plans(&rt);
        let shown: Vec<_> = {
            let q = rt.state.phone.lineups.quick.as_ref().unwrap();
            q.days().iter().map(|d| places(&q.plan(*d).unwrap().after())).collect()
        };
        rt.update(|s, tx| {
            as_a_viewer(s);
            quick::confirm(s, tx);
            for _ in 0..10 {
                lineup::poll(s, tx);
                let Some(day) = s.phone.lineups.quick.as_ref().unwrap().at() else { break };
                let at = (day - 66) as usize;
                // Whoever isn't locked can go anywhere here but IR; ESPN's own places are tested in best.rs.
                let mut fresh = espn[at].clone();
                for r in &mut fresh.rows {
                    let from = r.slot_id;
                    let Some(m) = r.player.as_mut().filter(|m| !m.locked() && from != 13) else { continue };
                    let lands_on = LandsOn { period: day, date: None, is_now: day == 66 };
                    m.moves = (0..=12).filter(|x| *x != from).map(|slot_id| Way { slot_id, lands_on: lands_on.clone() }).collect();
                }
                lineup::apply(s, Answer::Looked { id: id.clone(), period: day, result: Ok(fresh) });
                let Some(k) = s.phone.lineups.held.first().map(|h| h.kept.clone()) else { continue };
                assert_eq!(k.period, day, "only its own day");
                espn[at].make(&k.change());
                // `own`: a bit for each later day that has a Lineup of its own.
                let now = places(&espn[at]);
                for (later, b) in espn.iter_mut().enumerate().skip(at + 1) {
                    if own & (1 << (later - 1)) != 0 {
                        break;
                    }
                    let was = places(b);
                    let moves = now.iter().filter(|(m, to)| was[m] != **to).map(|(m, to)| Step { man: *m, to: *to }).collect();
                    b.make(&lineup::Change { moves });
                }
                let r = LineupChange { period: Period { id: day, date: None }, ..done(&k.id, "done", None) };
                lineup::apply(s, Answer::Sent { id: k.id, result: Ok(r), lost: false });
            }
        });
        settle(&mut rt);
        assert!(went(&rt).iter().all(|(_, w)| *w == Went::Set), "{own}: {:?}", went(&rt));
        assert_eq!(espn.iter().map(places).collect::<Vec<_>>(), shown, "{own}");
    }
}

/// The day turned over as it was sent: nothing went, and no other day does.
#[test]
fn a_day_that_turned_over_stops_the_rest() {
    let mut rt = phone();
    quick(&mut rt, true);
    let (boards, id) = (plans(&rt), quick_id(&rt));
    rt.update(|s, tx| {
        as_a_viewer(s);
        quick::confirm(s, tx);
        lineup::poll(s, tx);
        lineup::apply(s, Answer::Looked { id: id.clone(), period: 66, result: Ok(boards[0].clone()) });
        let id = s.phone.lineups.held[0].kept.id.clone();
        let lands_on = LandsOn { period: 67, date: "2026-12-26".parse().ok(), is_now: true };
        lineup::apply(s, Answer::Sent { id, result: Err(ActionError::Landing { lands_on, message: "Changed.".into() }), lost: false });
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    let days = went(&rt);
    assert_eq!((held(&rt), days.len()), (0, 3));
    assert!(days.iter().all(|(_, w)| matches!(w, Went::Not(why) if why.starts_with("Not sent."))), "{days:?}");
}

/// Behind another app nothing's begun, and what's left five minutes on isn't sent.
#[test]
fn a_week_left_half_way_isnt_picked_up_later() {
    let mut rt = phone();
    quick(&mut rt, true);
    rt.update(|s, tx| {
        as_a_viewer(s);
        quick::confirm(s, tx);
        lineup::on_visibility(s, false);
        lineup::poll(s, tx);
    });
    assert!(went(&rt).is_empty() && held(&rt) == 0);
    rt.update(|s, tx| {
        s.phone.lineups.quick.as_mut().unwrap().confirmed_ago(6 * MINUTE);
        lineup::on_visibility(s, true);
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    assert_eq!(held(&rt), 0);
    assert!(went(&rt).iter().all(|(_, w)| *w == Went::Not("Not sent.".into())), "{:?}", went(&rt));
}

fn quick_id(rt: &Runtime<State>) -> String {
    rt.state.phone.lineups.quick.as_ref().unwrap().id.clone()
}

/// Stopped, or with no answer, nothing more is sent.
#[test]
fn stop_lets_the_day_on_its_way_finish_and_sends_no_other() {
    let mut rt = phone();
    quick(&mut rt, true);
    let (first, id) = (plans(&rt)[0].clone(), quick_id(&rt));
    let mut k = String::new();
    rt.update(|s, tx| {
        as_a_viewer(s);
        quick::confirm(s, tx);
        lineup::poll(s, tx);
        lineup::apply(s, Answer::Looked { id: id.clone(), period: 66, result: Ok(first) });
        k = s.phone.lineups.held[0].kept.id.clone();
        // No answer: the next day waits until its record says.
        lineup::apply(s, Answer::Sent { id: k.clone(), result: Err(ActionError::Uncertain("cut".into())), lost: true });
        lineup::poll(s, tx);
        quick::close(s);
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    assert_eq!((held(&rt), went(&rt)), (1, vec![]));
    assert!(rt.state.phone.lineups.quick.is_some(), "it stays to say how it came out");
    rt.update(|s, tx| {
        lineup::apply(s, Answer::Followed { id: k.clone(), result: Ok(Some(done(&k, "done", None))) });
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    let no = || Went::Not("Not sent.".into());
    assert_eq!(went(&rt), [(66, Went::Set), (67, no()), (68, no())]);
    assert_eq!(held(&rt), 0);
}

#[test]
fn a_lineup_changed_elsewhere_isnt_overwritten() {
    let mut rt = phone();
    quick(&mut rt, false);
    let mut b = rt.state.phone.lineups.quick.as_ref().unwrap().plan(66).unwrap().board.clone();
    b.make(&lineup::Change { moves: vec![Step { man: 4431678, to: 12 }] });
    let id = quick_id(&rt);
    rt.update(|s, tx| {
        as_a_viewer(s);
        quick::confirm(s, tx);
        lineup::poll(s, tx);
        lineup::apply(s, Answer::Looked { id: id.clone(), period: 66, result: Ok(b) });
        lineup::poll(s, tx);
    });
    settle(&mut rt);
    assert_eq!((held(&rt), went(&rt)), (0, vec![(66, Went::Not("Your lineup changed on ESPN.".into()))]));
    assert!(said(&rt).contains("Lineup not set"));
}

#[test]
fn quick_lineup_is_only_where_it_can_be_used() {
    let mut rt = phone();
    assert!(rect(&rt, "roster-quick").is_some());
    for scene in ["roster-off", "roster-look-only"] {
        roster(&mut rt, NBA, scene);
        assert!(rect(&rt, "roster-quick").is_none(), "{scene}");
    }
    // Season-long leagues count each place's Games.
    roster(&mut rt, NBA, "roster");
    tap_state(&mut rt, |s| {
        let Load::Ready(f) = &mut s.fantasy else { panic!("no leagues") };
        f.leagues.iter_mut().find(|l| l.id == NBA).unwrap().matchup.as_mut().unwrap().scoring_type = "ROTO".into();
    });
    assert!(rect(&rt, "roster-quick").is_none());
    // Football has its week, and nothing to choose.
    roster(&mut rt, NFL, "roster");
    quick(&mut rt, false);
    assert!(rect(&rt, "quick-week").is_none());
    assert!(said(&rt).contains("Takes effect today"), "{}", said(&rt));
}

#[test]
fn quick_lineup_fits_every_phone() {
    every(|rt, _, what| {
        for (id, week) in [(NBA, false), (NBA, true), (NFL, false)] {
            roster(rt, id, "roster");
            quick(rt, week);
            for step in ["before", "after"] {
                let foot = if step == "before" { "quick-set" } else { "quick-done" };
                let size = rect(rt, "root").expect("the app");
                let r = rect(rt, foot).unwrap_or_else(|| panic!("{what}: {id}: no {foot}"));
                assert!(r[0] >= 0.0 && r[0] + r[2] <= size[2] && r[1] + r[3] <= size[3], "{what}: {id}: {foot} is {r:?}");
                let top = rect(rt, "quick-close").expect("Close");
                assert!(top[1] >= 0.0 && top[2] >= 43.5, "{what}: {id}: Close is {top:?}");
                for e in rt.elements().iter().filter(|e| !e.exiting && e.path.split('/').any(|p| p == "quick-sheet")) {
                    assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= size[2] + 0.5, "{what}: {id}: {:?} is {:?}", e.path, e.rect);
                }
                if step == "before" {
                    rt.update(quick::confirm);
                    for _ in 0..6 {
                        tick(rt);
                    }
                    slide(rt);
                }
            }
            tap_state(rt, quick::close);
            slide(rt);
        }
    });
}

// ---------------------------------------------------------------- Lineup guard

fn tapped(rt: &mut Runtime<State>, url: &str) {
    rt.update(|s, tx| sportsline::phone::alerts::tapped(s, url, tx));
    for _ in 0..3 {
        rt.update(|s, tx| {
            sportsline::phone::alerts::poll(s, tx);
            lineup::poll(s, tx);
        });
        settle(rt);
    }
    slide(rt);
}

/// The league as it is with Booker out, and nothing open.
fn hurt(rt: &mut Runtime<State>) {
    roster(rt, NBA, "guard");
    tap_state(rt, |s| s.phone.lineups.quick = None);
    open(rt, Page::Home);
}

#[test]
fn an_alert_opens_quick_lineup_filled_in_and_sends_nothing() {
    let mut rt = phone();
    hurt(&mut rt);
    tapped(&mut rt, &format!("/?scope=fantasy&matchup={NBA}&lineup=66"));
    assert_eq!(rt.state.phone.nav.top(), &Page::League(NBA.into()));
    let t = said(&rt);
    for words in ["41 min", "Tyrese Maxey", "BN → SG", "SG → BN", "9 → 10 playing", "Takes effect today"] {
        assert!(t.contains(words), "{words}: {t}");
    }
    assert_eq!(held(&rt), 0, "only a tap sends");
    // Tapped twice, it's sent once.
    go(&mut rt, "quick-set");
    rt.update(|s, tx| quick::confirm(s, tx));
    tick(&mut rt);
    tick(&mut rt);
    assert_eq!(slot_of(&rt, 4431678), Some(1));
    assert_eq!(rt.state.phone.lineups.quick.as_ref().unwrap().went.values().collect::<Vec<_>>(), [&Went::Set]);
}

#[test]
fn an_old_alert_opens_the_lineup_as_it_is() {
    // Another day's: only the roster.
    let mut rt = phone();
    hurt(&mut rt);
    tapped(&mut rt, &format!("/?scope=fantasy&matchup={NBA}&lineup=65"));
    assert_eq!(rt.state.phone.nav.top(), &Page::League(NBA.into()));
    assert!(rt.state.phone.lineups.quick.is_none());
    // Moves are off here: the same.
    hurt(&mut rt);
    tap_state(&mut rt, |s| {
        s.moves.insert(NBA.into(), Load::Locked(sportsline::api::actions::Scope::Roster));
    });
    tapped(&mut rt, &format!("/?scope=fantasy&matchup={NBA}&lineup=66"));
    assert!(rt.state.phone.lineups.quick.is_none());
}

#[test]
fn no_one_to_start_offers_a_way_to_find_one() {
    let mut rt = phone();
    roster(&mut rt, NBA, "guard-none");
    let t = said(&rt);
    assert!(t.contains("No one on your bench can start") && t.contains("Not SG") && t.contains("No game"), "{t}");
    assert!(rect(&rt, "quick-set").is_none());
    assert_eq!(label(&rt, "quick-find"), "Find an SG");
    go(&mut rt, "quick-find");
    slide(&mut rt);
    assert!(rt.state.phone.lineups.quick.is_none());
    assert_eq!(league::tab(&rt.state, NBA), Tab::Players);
}

#[test]
fn several_out_are_named_by_who_takes_their_place() {
    let mut rt = phone();
    roster(&mut rt, NBA, "guard-several");
    let t = said(&rt);
    for words in ["for Booker,", "for Towns,", "for Mobley", "PF → C", "7 → 9 playing"] {
        assert!(t.contains(words), "{words}: {t}");
    }
    assert!(!t.contains("SG → BN"));
    assert_eq!(label(&rt, "quick-find-4431680"), "Find an F");
    assert!(rect(&rt, "quick-set").is_some());
}

#[test]
fn the_fantasy_tab_opens_it_without_the_alert() {
    every(|rt, _, what| {
        let set = SCENES.iter().find(|(name, _)| *name == "guard-card").expect("a scene").1;
        open(rt, Page::Home);
        rt.update(|s, _| {
            s.select_scope("fantasy");
            set(s);
        });
        slide(rt);
        let width = rect(rt, "root").expect("the app")[2];
        for key in [format!("guard-{NBA}"), format!("guard-open-{NBA}")] {
            let r = rect(rt, &key).unwrap_or_else(|| panic!("{what}: no {key}"));
            assert!(r[0] >= 0.0 && r[0] + r[2] <= width + 0.5 && r[3] >= 43.5, "{what}: {key} is {r:?} of {width}");
        }
        assert!(said(rt).contains("Devin Booker"), "{what}");
    });
    let mut rt = phone();
    open(&mut rt, Page::Home);
    let set = SCENES.iter().find(|(name, _)| *name == "guard-card").unwrap().1;
    rt.update(|s, tx| {
        s.select_scope("fantasy");
        set(s);
        lineup::guard::go(s, NBA, Some(66), tx);
    });
    tick(&mut rt);
    slide(&mut rt);
    assert!(rt.state.phone.lineups.quick.as_ref().is_some_and(|q| q.guarded));
}
