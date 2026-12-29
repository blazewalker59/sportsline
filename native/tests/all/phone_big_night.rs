//! Big night on the phone, on demo data: it fits, hides, and its + opens the roster move sheet,
//! which can't confirm once the Player has gone.

use super::*;
use sportsline::phone::moves::record::Kind;

const NIGHT: &str = "fl_mock_1:gm_phi_dal:5001";

fn key(name: &str) -> String {
    format!("{name}-{NIGHT}")
}

/// The Fantasy tab, with its leagues' moves read.
fn show(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.select_scope("fantasy"));
    slide(rt);
    // The demo's own feed says there's no Matchup.
    tap_state(rt, |s| s.setup = None);
    for _ in 0..3 {
        rt.update(|s, tx| {
            sportsline::phone::moves::poll(s, tx);
        });
        slide(rt);
    }
}

fn phone() -> Runtime<State> {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    show(&mut rt);
    rt
}

fn nights(s: &mut State) -> &mut Vec<sportsline::api::accounts::BigNight> {
    let Load::Ready(f) = &mut s.fantasy else { panic!("Fantasy") };
    &mut f.big_nights
}

#[test]
fn a_card_fits_every_phone() {
    every(|rt, _, what| {
        show(rt);
        for long in [false, true] {
            if long {
                tap_state(rt, |s| {
                    let n = &mut nights(s)[0];
                    (n.player.name, n.league_name) = (LONG.into(), LONG.into());
                    (n.game.score.away, n.game.score.home) = (128.0, 131.0);
                });
            }
            let width = rect(rt, "root").expect("the app")[2];
            let card = rect(rt, &key("big-night")).unwrap_or_else(|| panic!("{what}: no card"));
            assert!(card[0] >= 0.0 && card[0] + card[2] <= width + 0.5, "{what}: {card:?} of {width}");
            for e in rt.elements().iter().filter(|e| !e.exiting && e.rect[2] > 0.0 && e.path.contains("big-night-")) {
                assert!(
                    e.rect[0] >= card[0] - 0.5 && e.rect[0] + e.rect[2] <= card[0] + card[2] + 0.5,
                    "{what}: {} {:?} in {card:?}",
                    e.path,
                    e.rect
                );
                assert!(e.role != "button" || e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
            }
            assert!(rect(rt, &key("night-add")).is_some(), "{what}: no +");
        }
    });
}

#[test]
fn it_says_what_they_did_over_their_normal() {
    let rt = phone();
    for word in ["Big night, available", "Rico Dowdle", "Waivers", "118", "41.2 avg", "27.4", "10.9 proj"] {
        assert!(said(&rt).to_lowercase().contains(&word.to_lowercase()), "{word}: {}", said(&rt));
    }
}

#[test]
fn nothing_is_there_without_one_or_on_another_tab() {
    let mut rt = phone();
    tap_state(&mut rt, |s| nights(s).clear());
    assert!(!said(&rt).to_lowercase().contains("big night"));
    let mut rt = phone();
    tap_state(&mut rt, |s| s.select_scope("all"));
    assert!(rect(&rt, &key("big-night")).is_none());
}

#[test]
fn hiding_one_takes_it_away_at_once() {
    let mut rt = phone();
    go(&mut rt, &key("night-hide"));
    assert!(rect(&rt, &key("big-night")).is_none());
}

#[test]
fn plus_opens_a_claim_that_sends_nothing_until_it_is_confirmed() {
    let mut rt = phone();
    go(&mut rt, &key("night-add"));
    let x = rt.state.phone.moves.sheet.as_ref().expect("the sheet");
    assert_eq!(x.kind, Kind::Claim);
    assert_eq!(x.night.as_deref(), Some(NIGHT));
    assert!(said(&rt).contains("Rico Dowdle"));
    assert!(rt.state.phone.moves.list.is_empty(), "nothing sent");
}

#[test]
fn one_that_has_gone_cannot_be_confirmed() {
    let mut rt = phone();
    go(&mut rt, &key("night-add"));
    assert!(rect(&rt, "move-taken").is_none());
    tap_state(&mut rt, |s| nights(s).clear());
    slide(&mut rt);
    assert!(rect(&rt, "move-taken").is_some());
    assert!(said(&rt).contains("Rico Dowdle isn’t available any more."));
    let at = rect(&rt, "move-confirm").expect("Confirm");
    rt.touch(1, rune::TouchPhase::Started, at[0] + 60.0, at[1] + 20.0, 1.0);
    rt.touch(1, rune::TouchPhase::Ended, at[0] + 60.0, at[1] + 20.0, 1.05);
    slide(&mut rt);
    assert!(rt.state.phone.moves.list.is_empty(), "nothing sent");
}

#[test]
fn without_moves_the_card_has_no_plus() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        s.moves.insert("fl_mock_1".into(), Load::Failed("No answer.".into()));
    });
    assert!(rect(&rt, &key("big-night")).is_some());
    assert!(rect(&rt, &key("night-add")).is_none());
}
