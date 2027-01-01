//! Setting up Kalshi, ESPN and Sleeper: the tabs before there's anything in them, and every state of an account's
//! screen, on every phone and text size.

use super::*;
use sportsline::phone::accounts::{self, Account, Known, Step, scenes};

fn said(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

/// A finger's size for all that's pressed, nothing past an edge, and nothing cut short.
fn good(rt: &mut Runtime<State>, what: &str) {
    slide(rt);
    let width = rect(rt, "root").expect("the app")[2];
    for e in rt.elements() {
        let ours = ["page-account", "scope-setup", "not-linked"].iter().any(|p| e.path.contains(p));
        if e.exiting || !ours || e.rect[2] <= 0.0 {
            continue;
        }
        assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        if matches!(e.role, "button" | "link" | "switch") && e.key.is_some() {
            assert!(e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
            assert!(e.label.as_ref().is_some_and(|l| !l.is_empty()), "{what}: {:?} has no name", e.key);
        }
    }
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, _, what| {
        for scene in scenes::ALL {
            rt.update(|s, tx| {
                nav::home(s, tx);
                scenes::account(s, scene, tx);
            });
            good(rt, &format!("{what}: {scene}"));
        }
    });
}

#[test]
fn an_empty_tab_has_its_key_in_reach() {
    every(|rt, size, what| {
        for (tab, name) in [("predictions", "Connect Kalshi"), ("fantasy", "Connect ESPN")] {
            rt.update(|s, tx| {
                nav::home(s, tx);
                scenes::tab(s, tab);
            });
            good(rt, &format!("{what}: {tab}"));
            let key = rect(rt, "connect-main").expect("its key");
            let dock = rect(rt, "dock").expect("the dock");
            assert!(key[1] + key[3] <= dock[1], "{what}: {tab}'s key is at {key:?} on {size:?}, under the dock at {dock:?}");
            let all = said(rt);
            assert!(all.contains("EXAMPLE") && all.contains(name), "{what}: {all}");
        }
    });
}

#[test]
fn the_three_tabs_are_there_whatever_is_known() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    for known in [true, false] {
        rt.update(|s, _| {
            if !known {
                s.scopes = None;
            }
        });
        slide(&mut rt);
        for tab in ["tab-all", "tab-predictions", "tab-fantasy"] {
            assert!(rect(&rt, tab).is_some_and(|r| r[2] > 44.0), "{tab}, known {known}");
        }
    }
}

#[test]
fn a_tabs_key_goes_straight_to_the_sign_in() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| scenes::tab(s, "fantasy"));
    slide(&mut rt);
    rt.click("connect-main");
    slide(&mut rt);
    assert_eq!(rt.state.phone.accounts.step, Step::Sheet);
    assert!(matches!(rt.state.phone.nav.top(), Page::Account(Account::Espn)));
    rt.click("account-stop");
    slide(&mut rt);
    assert_eq!(rt.state.phone.accounts.step, Step::Start);
    // And back, with everything as it was.
    rt.click("back");
    slide(&mut rt);
    assert!(rect(&rt, "connect-main").is_some());
}

#[test]
fn a_server_that_cant_offers_no_dead_key() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    for tab in ["predictions/web", "fantasy/web"] {
        rt.update(|s, _| scenes::tab(s, tab));
        slide(&mut rt);
        assert!(rect(&rt, "connect-main").is_none() && rect(&rt, "connect-web").is_some(), "{tab}");
    }
}

#[test]
fn leaving_is_asked_twice() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, tx| scenes::account(s, "kalshi/on", tx));
    slide(&mut rt);
    rt.click("account-leave");
    slide(&mut rt);
    assert_eq!(rt.state.phone.accounts.step, Step::Leaving);
    rt.click("account-leave-no");
    slide(&mut rt);
    assert_eq!(rt.state.phone.accounts.step, Step::Start);
    assert!(matches!(&rt.state.phone.accounts.known, Known::Yes(c) if c.kalshi.is_some()));
}

#[test]
fn a_working_espn_offers_to_sign_in_again_and_leaving_says_what_goes() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, tx| scenes::account(s, "espn/on", tx));
    slide(&mut rt);
    assert!(rect(&rt, "account-again").is_some());
    rt.update(|s, _| s.phone.accounts.step = Step::Leaving);
    slide(&mut rt);
    assert!(rect(&rt, "account-again").is_none() && rect(&rt, "account-leaving").is_some());
    assert!(said(&rt).contains("Who Has? answers"));
}

#[test]
fn an_expired_sign_in_is_put_right_from_its_tab() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    for (tab, key, a) in [("predictions/lapsed", "lapsed-kalshi", Account::Kalshi), ("fantasy/lapsed", "lapsed-espn", Account::Espn)] {
        rt.update(|s, tx| {
            nav::home(s, tx);
            scenes::tab(s, tab);
        });
        slide(&mut rt);
        assert_eq!(accounts::lapsed(&rt.state, a.scope()), [a]);
        rt.click(key);
        slide(&mut rt);
        assert!(matches!(rt.state.phone.nav.top(), Page::Account(x) if *x == a));
    }
}

#[test]
fn no_leagues_says_which_kind_and_offers_a_link() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    for (scene, words) in [
        ("espn/none", "lists no leagues this season"),
        ("espn/no-profile", "sign in again with the account"),
        ("espn/unread", "didn’t answer"),
        ("espn/on-none", "sign in again with the account"),
    ] {
        rt.update(|s, tx| {
            nav::home(s, tx);
            scenes::account(s, scene, tx);
        });
        slide(&mut rt);
        let all = said(&rt);
        assert!(all.contains(words), "{scene}: {all}");
        assert!(!all.contains("You’re signed in"), "{scene}: nothing proves that");
        assert!(rect(&rt, "account-another").is_some() && rect(&rt, "league-link").is_some(), "{scene}");
    }
}

#[test]
fn fantasy_takes_a_leagues_link_where_the_server_does() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, tx| nav::open(s, Page::Fantasy, tx));
    slide(&mut rt);
    assert!(rect(&rt, "link-open").is_none(), "an older server can't");
    rt.update(|s, _| {
        if let Known::Yes(c) = &mut s.phone.accounts.known {
            c.adds_leagues = true;
        }
    });
    slide(&mut rt);
    assert!(rect(&rt, "league-link").is_none());
    rt.click("link-open");
    slide(&mut rt);
    assert!(rect(&rt, "league-link").is_some() && rect(&rt, "link-add").is_some());
}
