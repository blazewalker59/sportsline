//! Signing in's other ways and faces, and deleting an account, on every phone and text size.

use super::*;
use sportsline::app::Auth;
use sportsline::phone::door::{self, Leaving};

const FACES: [&str; 6] = ["all", "not-invited", "not-invited-named", "not-invited-hidden", "demo", "demo-wrong"];

fn sign_in(rt: &mut Runtime<State>, face: &str) {
    rt.update(|s, _| {
        s.signed_out((face == "all").then(|| "That sign-in didn't finish. Start again.".into()));
        s.phone.door = Default::default();
        door::scene(s, face);
    });
    slide(rt);
}

fn good(rt: &Runtime<State>, what: &str) {
    let [_, _, width, _] = rect(rt, "root").expect("the app");
    for e in rt.elements() {
        let ours = e.path.contains("page-delete-account") || e.path.contains("root/sign-in");
        if e.exiting || !ours || e.rect[2] <= 0.0 {
            continue;
        }
        if e.key.is_some() && matches!(e.role, "button" | "link" | "textbox") {
            assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
            assert!(e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
        }
    }
}

#[test]
fn every_way_in_fits_every_phone() {
    every(|rt, _, what| {
        for face in FACES {
            sign_in(rt, face);
            good(rt, &format!("{what}: {face}"));
            if face == "not-invited-hidden" {
                let (box_, copy) = (rect(rt, "not-invited-email").unwrap(), rect(rt, "copy-email").unwrap());
                let words = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("abc123"))).unwrap().rect;
                assert!(
                    words[1] + words[3] <= copy[1] + 0.5 && words[0] + words[2] <= box_[0] + box_[2],
                    "{what}: {words:?} {copy:?} {box_:?}"
                );
            }
        }
        // All there at once, with an error over them, and none on another.
        sign_in(rt, "all");
        let [_, _, _, height] = rect(rt, "root").unwrap();
        let keys = ["sign-in-error", "sign-in-google", "sign-in-apple", "try-demo", "demo-sign-in"];
        let at: Vec<_> = keys.iter().map(|k| rect(rt, k).unwrap_or_else(|| panic!("{what}: no {k}"))).collect();
        for (i, two) in at.windows(2).enumerate() {
            assert!(two[1][1] >= two[0][1] + two[0][3] - 0.5, "{what}: {} is on {}", keys[i + 1], keys[i]);
        }
        // On the smallest with large text, the rest is a scroll away.
        let last = at.last().unwrap();
        let scrolls = rect(rt, "sign-in-scroll").is_some();
        assert!(at[0][1] > 0.0 && (scrolls || last[1] + last[3] <= height + 0.5), "{what}: {at:?} of {height}");
        assert!(at[2][1] + at[2][3] <= height, "{what}: both sign-ins show at once");
    });
}

#[test]
fn a_server_that_offers_nothing_shows_only_google_and_the_demo() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    sign_in(&mut rt, "");
    for key in ["sign-in-apple", "demo-sign-in", "privacy", "terms"] {
        assert!(rect(&rt, key).is_none(), "{key}");
    }
    assert!(rect(&rt, "sign-in-google").is_some() && rect(&rt, "try-demo").is_some());
}

#[test]
fn the_reviewers_way_in_is_a_key_anyone_can_find() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    sign_in(&mut rt, "all");
    rt.click("demo-sign-in");
    slide(&mut rt);
    assert!(rect(&rt, "demo-name").is_some() && rect(&rt, "demo-password").is_some());
    rt.click("demo-go");
    slide(&mut rt);
    assert!(rect(&rt, "demo-why").is_some(), "nothing typed is said, and nothing is sent");
    assert!(matches!(rt.state.auth, Auth::SignedOut(_)));
    rt.click("demo-back");
    slide(&mut rt);
    assert!(rect(&rt, "sign-in-google").is_some());
}

#[test]
fn deleting_is_in_settings_and_asked_first() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    // The built-in demo has no account to delete.
    rt.update(|s, tx| {
        door::scene(s, "all");
        nav::open(s, Page::Settings, tx);
    });
    slide(&mut rt);
    assert!(rect(&rt, "delete-account").is_none() && rect(&rt, "privacy").is_some());
    rt.update(door::ask_to_leave);
    slide(&mut rt);
    assert!(matches!(rt.state.phone.nav.top(), Page::DeleteAccount));
    rt.click("leave-no");
    slide(&mut rt);
    assert!(matches!(rt.state.phone.nav.top(), Page::Settings));
    assert_eq!(rt.state.phone.door.leaving, Leaving::Asked);
}

#[test]
fn deleting_fits_every_phone() {
    every(|rt, _, what| {
        for scene in ["", "failed", "going"] {
            rt.update(|s, tx| {
                nav::home(s, tx);
                s.phone.door = Default::default();
                nav::open(s, Page::DeleteAccount, tx);
                door::scene(s, scene);
            });
            slide(rt);
            good(rt, &format!("{what}: {scene}"));
        }
    });
}
