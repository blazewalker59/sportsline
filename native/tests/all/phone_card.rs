//! The live card's switch, when the app wants a card, and what a tap on it opens. The card itself is SwiftUI
//! (ios/Card), tested by ios/test-card.sh.

use super::*;
use rune_notify::Permission;
use sportsline::phone::alerts::{self, PhoneAlerts};
use sportsline::phone::card::{self, Want, want};

fn settings(set: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Settings);
    rt.update(|s, _| {
        let a = &mut s.phone.alerts;
        (a.wanted, a.system, a.server) = (true, Some(Permission::Allowed), Some(PhoneAlerts { available: true, on: true }));
        (s.phone.card.available, s.phone.card.allowed) = (Some(true), true);
        set(s);
    });
    for _ in 0..3 {
        rt.update(|s, tx| {
            alerts::poll(s, tx);
            card::poll(s);
        });
        settle(&mut rt);
    }
    rt
}

/// Whether it's on, when there's a switch.
fn checked(rt: &Runtime<State>) -> Option<bool> {
    rect(rt, "card-switch").map(|_| !rt.state.phone.card.off)
}

#[test]
fn it_needs_alerts_and_is_on_with_them() {
    let ok = Some(Permission::Allowed);
    assert_eq!(want(false, ok, false), Want::Nothing);
    assert_eq!(want(true, Some(Permission::Denied), false), Want::Nothing);
    assert_eq!(want(true, ok, false), Want::On);
    assert_eq!(want(true, ok, true), Want::Off);
    // At launch, before iOS has said: as it was.
    assert_eq!(want(true, None, false), Want::On);
}

#[test]
fn the_switch_shows_only_where_there_can_be_a_card() {
    assert_eq!(checked(&settings(|_| {})), Some(true));
    assert_eq!(checked(&settings(|s| s.phone.card.available = None)), None, "not known");
    assert_eq!(checked(&settings(|s| s.phone.card.available = Some(false))), None, "a server without them");
    assert_eq!(checked(&settings(|s| s.phone.alerts.wanted = false)), None, "Alerts off");
}

#[test]
fn one_tap_turns_it_off_and_on() {
    let mut rt = settings(|_| {});
    tap(&mut rt, "card-switch");
    assert_eq!(checked(&rt), Some(false));
    assert!(rt.state.phone.card.off);
    tap(&mut rt, "card-switch");
    assert_eq!(checked(&rt), Some(true));
}

#[test]
fn off_in_ios_offers_its_settings() {
    let rt = settings(|s| s.phone.card.allowed = false);
    assert_eq!(checked(&rt), None);
    assert!(rect(&rt, "card-open-settings").is_some());
}

#[test]
fn it_fits_every_phone() {
    every(|rt, _, what| {
        open(rt, Page::Settings);
        for allowed in [true, false] {
            rt.update(|s, _| {
                let a = &mut s.phone.alerts;
                (a.wanted, a.system, a.server) = (true, Some(Permission::Allowed), Some(PhoneAlerts { available: true, on: true }));
                (s.phone.card.available, s.phone.card.allowed) = (Some(true), allowed);
            });
            settle(rt);
            fits(rt, &format!("{what}: the card, allowed {allowed}"));
            for e in rt.elements().iter().filter(|e| !e.exiting && e.path.contains("card-") && matches!(e.role, "button" | "switch")) {
                assert!(e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
            }
        }
    });
}

#[test]
fn a_tap_opens_what_an_alert_would() {
    let mut rt = settings(|_| {});
    let mut open = |url: &str| {
        rt.update(|s, tx| {
            card::on_open_url(s, url, tx);
            alerts::poll(s, tx);
        });
        settle(&mut rt);
        rt.state.phone.nav.top().clone()
    };
    assert_eq!(open("sportsline://card/?game=gm_1&day=2026-12-26"), Page::Game("gm_1".into()));
    assert_eq!(open("sportsline://card/?scope=predictions&prediction=pr_1"), Page::Prediction("pr_1".into()));
    // Not the card's: nothing happens.
    assert_eq!(open("sportsline://other/?game=gm_2"), Page::Prediction("pr_1".into()));
    assert_eq!(open("https://sportsline.dev/?game=gm_2"), Page::Prediction("pr_1".into()));
}

/// Something live to put on a card, and none up.
fn missing(s: &mut State, ids: &[&str]) {
    let c = &mut s.phone.card;
    (c.up, c.can_show) = (false, Some(ids.iter().map(|i| i.to_string()).collect()));
}

#[test]
fn it_can_be_brought_back_only_when_none_is_up() {
    let there = |set: fn(&mut State)| rect(&settings(set), "card-show").is_some();
    assert!(there(|s| missing(s, &["gm_1"])));
    assert!(!there(|_| {}), "a server that can't be asked");
    assert!(!there(|s| missing(s, &[])), "nothing live");
    assert!(!there(|s| missing(s, &["*"])), "any game, but none of theirs");
    assert!(!there(|s| {
        missing(s, &["gm_1"]);
        s.phone.card.up = true;
    }));
    assert!(!there(|s| {
        missing(s, &["gm_1"]);
        s.phone.card.off = true;
    }));
    assert!(!there(|s| {
        missing(s, &["gm_1"]);
        s.phone.card.allowed = false;
    }));
}

#[test]
fn it_asks_once_and_says_how_it_went() {
    let mut rt = settings(|s| missing(s, &["gm_1"]));
    tap(&mut rt, "card-show");
    assert!(rt.state.phone.card.showing);
    tap(&mut rt, "card-show");
    for (how, says) in [(2, Some("Couldn't show it. Try again.")), (3, Some("Try again later.")), (0, None)] {
        rt.update(|s, tx| card::shown(s, how, tx));
        settle(&mut rt);
        assert!(!rt.state.phone.card.showing);
        assert_eq!(rt.state.phone.card.failed, says);
        assert_eq!(rect(&rt, "card-show-failed").is_some(), says.is_some());
    }
}

#[test]
fn a_live_game_has_it_on_every_phone() {
    every(|rt, _, what| {
        let id = "gm_nyy_bos";
        open(rt, Page::Game(id.into()));
        rt.update(|s, _| {
            let a = &mut s.phone.alerts;
            (a.wanted, a.system, a.server) = (true, Some(Permission::Allowed), Some(PhoneAlerts { available: true, on: true }));
            (s.phone.card.available, s.phone.card.allowed) = (Some(true), true);
            missing(s, &[id]);
            s.phone.card.failed = Some("Couldn't show it. Try again.");
        });
        settle(rt);
        fits(rt, &format!("{what}: show"));
        assert!(rect(rt, "card-show").is_some_and(|r| r[3] >= 43.5), "{what}");
        rt.update(|s, _| missing(s, &["another"]));
        settle(rt);
        assert!(rect(rt, "card-show").is_none(), "{what}: not this game's");
    });
}
