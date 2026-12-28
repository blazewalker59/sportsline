//! ROSTER on the phone, on demo data: every state on every phone and text size, and that a tap sends at
//! most one change, of what's on screen. What's really sent is counted at the stand-in for ESPN.

use super::*;
use sportsline::api::actions::{ActionError, LandsOn};
use sportsline::phone::league::{self, Tab};
use sportsline::phone::lineup::net::Answer;
use sportsline::phone::lineup::record::{Kept, LineupChange, MINUTE, now};
use sportsline::phone::lineup::{self, Board, Period, SCENES, Stage, Step};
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
