//! Need: the board in the feed's place, a Game's own page, and a conflict's two sides.

use super::*;
use sportsline::api::outlook::Outlook;
use sportsline::api::{Error, TimelineEvent};
use sportsline::demo;
use sportsline::phone::outlook::{self, Tab};

const CONFLICT: &str = "hurts-under-275";

fn answer(s: &mut State, scope: &str, o: Outlook) {
    s.apply(Response::Outlook(scope.into(), Ok(o)));
}

/// Games on Need, read.
pub fn need(s: &mut State) {
    s.phone.outlook.need = true;
    answer(s, "all", demo::outlook("all"));
}

pub fn conflict(s: &mut State) {
    need(s);
    s.phone.outlook.conflict = Some(("gm_phi_dal".into(), CONFLICT.into()));
}

fn phone() -> Runtime<State> {
    demo(PHONE.0, PHONE.1, 1.0, false)
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rect(rt, key).is_some()
}

#[test]
fn it_fits_every_phone_with_room_for_a_finger() {
    every(|rt, _, what| {
        let bar = |rt: &Runtime<State>, keys: &[&str]| {
            let width = rect(rt, "root").expect("the app")[2];
            let mut end = 0.0;
            for key in keys {
                let r = rect(rt, key).unwrap_or_else(|| panic!("{what}: no {key}"));
                assert!(r[0] >= end - 0.5 && r[0] + r[2] <= width + 0.5, "{what}: {key} is {r:?}, after {end}");
                assert!(r[3] >= 40.0 - 0.5 && r[2] >= 43.5, "{what}: {key} is {r:?}");
                end = r[0] + r[2];
            }
        };
        bar(rt, &["view-feed", "view-need", "filter-all", "filter-mine"]);
        rt.update(|s, _| need(s));
        settle(rt);
        bar(rt, &["view-feed", "view-need"]);
        assert!(!has(rt, "feed-filter"), "{what}: the filter is the feed's");
        fits(rt, &format!("{what}: Need"));
        for e in rt.elements() {
            let ours = e.path.contains("/outlook/") && !e.exiting && e.role == "button" && e.key.is_some();
            assert!(!ours || e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
            let figure = e.text.as_deref().is_some_and(|t| t.ends_with(" left") || t.ends_with(" more"));
            assert!(!figure || e.rect[2] > 20.0, "{what}: {:?} is {:?}", e.text, e.rect);
        }
        rt.update(|s, _| conflict(s));
        slide(rt);
        fits(rt, &format!("{what}: a conflict"));
        let [_, y, _, h] = rect(rt, "conflict-sheet").expect("the sheet");
        let height = rect(rt, "root").expect("the app")[3];
        assert!(y >= 20.0 && y + h <= height + 0.5, "{what}: {y}, {h} of {height}");
        rt.update(|s, _| s.phone.outlook.conflict = None);
        slide(rt);
        open(rt, Page::Game("gm_phi_dal".into()));
        assert!(has(rt, "leg-hurts-under-275"), "{what}");
        fits(rt, &format!("{what}: a Game's Need"));
    });
}

/// The board stands in for the feed, a Game's lines stop at three, and the choice is kept.
#[test]
fn need_takes_the_feeds_place_and_gives_it_back() {
    let mut rt = phone();
    assert!(has(&rt, "plays") && !has(&rt, "outlook"), "it opens on the feed");
    go(&mut rt, "view-need");
    assert!(rt.state.phone.outlook.need && !has(&rt, "plays"));
    tap_state(&mut rt, |s| {
        let mut o = demo::outlook("all");
        let more = (0..4).map(|i| sportsline::api::outlook::OutlookLine { id: format!("x{i}"), ..o.games[0].lines[1].clone() });
        let more: Vec<_> = more.collect();
        o.games[0].lines.extend(more);
        answer(s, "all", o);
    });
    let lines = |rt: &Runtime<State>| {
        rt.elements().iter().filter(|e| !e.exiting && e.path.contains("need-gm_phi_dal") && e.role == "listitem").count()
    };
    assert_eq!(lines(&rt), 3);
    let words = said(&rt);
    for w in ["33 left", "1 more", "Down 3", "CONFLICT"] {
        assert!(words.contains(w), "{w}: {words}");
    }
    go(&mut rt, "view-feed");
    assert!(has(&rt, "plays") && !has(&rt, "outlook") && !rt.state.phone.outlook.need);
}

#[test]
fn nothing_linked_has_no_need_and_no_filter() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        need(s);
        (s.has_stakes, s.has_outlook) = (false, false);
    });
    assert!(!has(&rt, "feed-bar") && !has(&rt, "outlook") && has(&rt, "plays"));
    // Only team Predictions: something needed, but no Plays of theirs to pick out.
    tap_state(&mut rt, |s| (s.has_outlook, s.phone.outlook.need) = (true, false));
    assert!(has(&rt, "view-need") && !has(&rt, "feed-filter"));
}

/// The demo's Fantasy asks to be set up: as it is with a Matchup, and Plays.
fn with_a_matchup(s: &mut State) {
    let page = sportsline::api::TimelinePage {
        scope: None,
        cursor: None,
        follows: String::new(),
        sports_day: s.view.today.clone(),
        items: sportsline::demo::items(),
        next_before: None,
        setup: None,
        has_stakes: true,
        has_outlook: true,
    };
    s.apply(sportsline::backend::Response::Page(sportsline::api::TimelineQuery::Scope("fantasy".into()), Ok(page)));
}

/// Feed | Need and All | Mine are Games': Predictions and Fantasy have no bar and every Play,
/// whatever Games was left on, and Games has it still.
#[test]
fn only_games_has_the_bar_and_what_it_chooses() {
    let mut rt = phone();
    tap_state(&mut rt, |s| s.view.highlights = false);
    go(&mut rt, "filter-mine");
    assert!(rt.state.only_mine() && rt.state.shown().len() < rt.state.tl.items.len());
    for on_need in [false, true] {
        for scope in ["predictions", "fantasy"] {
            tap(&mut rt, &format!("tab-{scope}"));
            tap_state(&mut rt, |s| {
                s.phone.outlook.need = on_need;
                if scope == "fantasy" {
                    with_a_matchup(s);
                }
            });
            assert_eq!(rt.state.scope, scope);
            for key in ["feed-bar", "games-view", "feed-filter", "filter-all", "filter-mine", "outlook"] {
                assert!(!has(&rt, key), "{scope}: {key}");
            }
            assert!(!rt.state.tl.items.is_empty() && rt.state.shown().len() == rt.state.tl.items.len(), "{scope}");
        }
        tap(&mut rt, "tab-all");
        assert!(rt.state.only_mine() && has(&rt, "games-view") && has(&rt, "filter-mine") != on_need);
    }
}

#[test]
fn both_sides_of_a_conflict_open() {
    for (key, page) in [
        ("conflict-to-prediction", Page::Prediction("pr_7".into())),
        ("conflict-to-matchup", Page::League("fl_mock_1".into())),
        ("conflict-matchup-fl_mock_1", Page::League("fl_mock_1".into())),
    ] {
        let mut rt = phone();
        tap_state(&mut rt, need);
        go(&mut rt, &format!("conflict-{CONFLICT}"));
        assert!(has(&rt, "conflict-sheet") && *rt.state.phone.nav.top() == Page::Home, "the tag isn't the Game's row");
        tap(&mut rt, key);
        slide(&mut rt);
        assert_eq!(*rt.state.phone.nav.top(), page, "{key}");
        assert!(!has(&rt, "conflict-sheet"));
    }
}

/// From Need a Game opens on it; from the feed, on its Plays; a tab stays as it was left.
#[test]
fn a_games_page_starts_where_it_was_opened_from() {
    let id = "gm_phi_dal";
    let on = |rt: &Runtime<State>, key: &str| rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key));
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        need(s);
        s.phone.outlook.need = false;
    });
    open(&mut rt, Page::Game(id.into()));
    assert!(on(&rt, "tab-need") && !on(&rt, "need-prediction-pr_7"));
    tap(&mut rt, "tab-need");
    assert!(on(&rt, "need-prediction-pr_7") && on(&rt, "need-matchup-fl_mock_1"));
    let mut rt = phone();
    tap_state(&mut rt, need);
    go(&mut rt, &format!("need-open-{id}"));
    slide(&mut rt);
    assert!(on(&rt, "need-prediction-pr_7"), "opened from Need");
    // It ended: its Plays, and no Need to go to.
    tap_state(&mut rt, |s| {
        s.phone.games.entry(id.into()).or_default().tab = Some(Tab::Need);
        s.tl.games.get_mut(id).expect("it").status = "final".into();
    });
    assert!(!on(&rt, "tab-need") && !on(&rt, "need-prediction-pr_7") && on(&rt, "tab-plays"));
}

/// It's asked for once, then only when something happened in a Game the Viewer has a stake in.
#[test]
fn only_a_game_with_a_stake_makes_it_old() {
    let mut rt = phone();
    tap_state(&mut rt, |s| s.phone.outlook.need = true);
    let polled = |rt: &mut Runtime<State>| {
        let mut asked = false;
        rt.update(|s, tx| asked = outlook::poll(s, tx));
        asked
    };
    rt.update(|s, _| answer(s, "all", demo::outlook("all")));
    polled(&mut rt);
    assert!(!polled(&mut rt), "nothing has happened since");
    let game = |s: &State, id: &str, stakes: &[GameStake]| {
        let mut g = s.tl.games[id].clone();
        g.stakes = Some(stakes.to_vec());
        g
    };
    let live = |rt: &mut Runtime<State>, id: &str, stakes: &[GameStake]| {
        let g = game(&rt.state, id, stakes);
        rt.update(|s, _| {
            s.phone.outlook = Default::default();
            s.phone.outlook.need = true;
        });
        polled(rt);
        rt.update(|s, _| {
            answer(s, "all", demo::outlook("all"));
            s.tl.games.insert(g.id.clone(), g.clone());
            s.apply(Response::Live(vec![TimelineEvent::Game { game: Box::new(g) }]));
        });
        rt.state.phone.outlook.is_old("all")
    };
    assert!(!live(&mut rt, "gm_lal_den", &[GameStake::Following]));
    assert!(live(&mut rt, "gm_lal_den", &[GameStake::Prediction]));
    assert!(!polled(&mut rt), "a burst of Plays is one ask");
}

/// Old figures say how old, a failure keeps them, and with none there's a way to ask again.
#[test]
fn what_is_old_or_failed_says_so() {
    let mut rt = phone();
    let failed = |s: &mut State| {
        s.apply(Response::Outlook("all".into(), Err(Error::Transport("no network".into()))));
    };
    tap_state(&mut rt, |s| s.phone.outlook.need = true);
    // The demo answers at once: as if it hadn't.
    tap_state(&mut rt, |s| {
        s.phone.outlook.held.clear();
        failed(s);
    });
    assert!(has(&rt, "outlook-retry"));
    let mut o = demo::outlook("all");
    let ago = (chrono::Utc::now() - chrono::Duration::minutes(12)).to_rfc3339();
    o.games[0].stale_since = Some(ago.clone());
    o.as_of = ago;
    tap_state(&mut rt, |s| answer(s, "all", o));
    assert!(said(&rt).contains("12m ago") && !has(&rt, "outlook-age"));
    tap_state(&mut rt, failed);
    assert!(has(&rt, "outlook-age") && said(&rt).contains("33 left"));
    tap_state(&mut rt, |s| {
        s.phone.outlook.held.clear();
        failed(s);
    });
    go(&mut rt, "outlook-retry");
    assert!(!has(&rt, "outlook-retry") && has(&rt, "stakes"), "asked again");
}

#[test]
fn with_nothing_live_it_says_whats_next() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        need(s);
        s.tl.games.values_mut().for_each(|g| g.status = "final".into());
    });
    assert!(said(&rt).contains("Nothing at stake") && has(&rt, "next-0") && !has(&rt, "stakes"));
}
