//! Following, Settings and the first-run picker, on demo data.

use super::*;
use sportsline::api::actions::LeagueSettings;
use sportsline::api::{Error, League, MeFollow, ViewerFollow};
use sportsline::phone::following;

fn home(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        nav::home(s, tx);
    });
    slide(rt);
}

fn phone() -> Runtime<State> {
    demo(PHONE.0, PHONE.1, 1.0, false)
}

fn said(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn labels(rt: &Runtime<State>, starts: &str) -> Vec<String> {
    let ours = |e: &rune::ElementInfo| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(starts));
    rt.elements().into_iter().filter(ours).filter_map(|e| e.label).collect()
}

fn team(id: &str, label: &str, league: League) -> MeFollow {
    let follow = ViewerFollow::Team { team_id: id.into() };
    MeFollow { follow, label: label.into(), detail: Some("ABCD · Western Conference".into()), league, logo_url: None, headshot_url: None }
}

fn three() -> Vec<MeFollow> {
    vec![team("tm_a", "Dallas Cowboys", League::Nfl), team("tm_b", LONG, League::Cbb), team("tm_c", "New York Knicks", League::Nba)]
}

fn all_leagues(s: &mut State) {
    s.account.leagues = Some(LeagueSettings { order: League::ALL.to_vec(), hidden: vec![League::Nhl] });
}

/// Everything a finger lands on is 44 points tall, and nothing is past an edge or cut short.
fn good(rt: &mut Runtime<State>, what: &str) {
    settle(rt);
    fits(rt, what);
    for e in rt.elements() {
        let ours = e.path.contains("page-following") || e.path.contains("page-settings") || e.path.contains("picker");
        if ours && !e.exiting && matches!(e.role, "button" | "link") && e.key.is_some() && e.rect[2] > 0.0 {
            assert!(e.rect[3] >= 43.5, "{what}: {:?} is {:?}", e.key, e.rect);
        }
    }
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, _, what| {
        open(rt, Page::Following);
        rt.update(|s, _| all_leagues(s));
        good(rt, &format!("{what}: nothing followed"));
        rt.update(|s, _| s.account.follows = three());
        good(rt, &format!("{what}: Following"));
        let answers = [
            ("found", Load::Ready(three())),
            ("none", Load::Ready(vec![])),
            ("failed", Load::Failed("Couldn’t reach Sportsline. Check your connection.".into())),
            ("asking", Load::Loading),
        ];
        for (name, a) in answers {
            rt.update(|s, _| {
                s.phone.following.query = rune::TextEdit::new("dal");
                s.phone.following.found = Some(("dal".into(), a));
            });
            // The poll would ask for itself: what's drawn is what matters.
            good(rt, &format!("{what}: search, {name}"));
        }
        home(rt);
        open(rt, Page::Settings);
        rt.update(|s, _| all_leagues(s));
        good(rt, &format!("{what}: Settings"));
        home(rt);
        rt.update(|s, _| following::open_picker(s));
        good(rt, &format!("{what}: Leagues to pick"));
        let many: Vec<MeFollow> =
            (0..60).map(|i| team(&format!("tm_{i}"), if i == 3 { LONG } else { "Long Beach State Beach" }, League::Cfb)).collect();
        let leagues = vec![League::Nfl, League::Cfb];
        rt.update(|s, _| s.phone.following.picker.as_mut().unwrap().teams = Some((leagues, Load::Ready(many))));
        good(rt, &format!("{what}: Teams to pick"));
    });
}

#[test]
fn both_open_from_the_account_and_following_from_its_own_tab() {
    let mut rt = phone();
    tap_state(&mut rt, |s| s.phone.account = true);
    tap(&mut rt, "menu-following");
    assert!(*rt.state.phone.nav.top() == Page::Following && !rt.state.phone.account);
    home(&mut rt);
    tap_state(&mut rt, |s| s.phone.account = true);
    tap(&mut rt, "menu-settings");
    assert_eq!(*rt.state.phone.nav.top(), Page::Settings);
    home(&mut rt);
    tap_state(&mut rt, |s| {
        s.account.follows = three();
        s.select_scope("following");
        s.setup = None;
    });
    tap(&mut rt, "edit-following");
    assert_eq!(*rt.state.phone.nav.top(), Page::Following);
}

/// Following is a filter on Games, not a tab: Games goes back to it, and with nobody followed it's
/// the way to follow someone.
#[test]
fn following_is_a_filter_on_games() {
    let mut rt = phone();
    assert!(rect(&rt, "tab-following").is_none() && rect(&rt, "tab-all").is_some());
    tap_state(&mut rt, |s| {
        s.account.follows = three();
        s.select_scope("all");
    });
    tap(&mut rt, "league-following");
    assert_eq!(rt.state.scope, "following");
    assert!(rect(&rt, "league-row").is_some(), "the way back is where it was");
    tap(&mut rt, "tab-predictions");
    tap(&mut rt, "tab-all");
    assert_eq!(rt.state.scope, "following", "as it was left");
    tap(&mut rt, "league-all");
    assert_eq!(rt.state.scope, "all");
    tap_state(&mut rt, |s| {
        s.account.follows.clear();
        s.view.last_league = Some("following".into());
    });
    assert_eq!(rt.state.games_filter(), "all", "nobody's left to show");
    tap(&mut rt, "league-following");
    assert!(rt.state.scope == "all" && rt.state.phone.following.picker.is_some());
}

/// Someone new sees the Games first, and is asked over them.
#[test]
fn someone_new_is_asked_over_the_games() {
    let mut rt = phone();
    tap_state(&mut rt, |s| {
        s.account.follows.clear();
        s.select_scope("all");
        s.phone.following.asked = true;
    });
    assert!(rect(&rt, "follow-prompt").is_some() && rect(&rt, "hero").is_some() && rt.state.phone.following.picker.is_none());
    tap(&mut rt, "prompt-pick");
    assert!(rt.state.phone.following.picker.is_some());
    tap_state(&mut rt, |s| s.phone.following.picker = None);
    tap(&mut rt, "prompt-skip");
    assert!(rect(&rt, "follow-prompt").is_none());
}

/// Someone let go stays where they were until the screen is left, so a slip can be put right.
#[test]
fn someone_unfollowed_can_be_followed_again() {
    let mut rt = phone();
    open(&mut rt, Page::Following);
    // Ids of this test's own: the demo keeps its Follows for the whole run.
    tap_state(&mut rt, |s| {
        for f in three() {
            s.toggle_entry(&f);
        }
        s.account.follows = three();
    });
    let order = |rt: &Runtime<State>| labels(rt, "open-tm_");
    let before = order(&rt);
    assert_eq!(before.len(), 3);
    tap_state(&mut rt, |s| s.account.follows = three());
    tap(&mut rt, "follow-tm_b");
    assert!(!rt.state.is_following("team", "tm_b"));
    rt.update(|s, _| s.account.follows = vec![three()[0].clone(), three()[2].clone()]);
    settle(&mut rt);
    assert_eq!(order(&rt), before, "in its place, unfollowed");
    assert!(labels(&rt, "follow-tm_b")[0].starts_with("Follow "));
    tap(&mut rt, "follow-tm_b");
    assert!(rt.state.is_following("team", "tm_b"));
    home(&mut rt);
}

#[test]
fn a_search_answers_only_for_whats_typed() {
    let mut rt = phone();
    open(&mut rt, Page::Following);
    tap_state(&mut rt, |s| s.phone.following.query = rune::TextEdit::new("cow"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    for _ in 0..3 {
        rt.update(|s, tx| {
            following::poll(s, tx);
        });
        settle(&mut rt);
    }
    assert!(said(&rt).contains("Dallas Cowboys"), "{}", said(&rt));
    rt.update(|s, _| assert!(!following::found(s, "older", Ok(vec![]))));
    // Emptied: the list is back.
    tap(&mut rt, "follow-search-clear");
    rt.update(|s, tx| {
        following::poll(s, tx);
    });
    settle(&mut rt);
    assert!(rt.state.phone.following.found.is_none() && !said(&rt).contains("Dallas Cowboys"));
}

#[test]
fn leagues_are_ordered_and_hidden_but_never_all() {
    // Tall enough that none is under the dock.
    let mut rt = demo((402.0, 1600.0), [62.0, 0.0, 34.0, 0.0], 1.0, false);
    open(&mut rt, Page::Settings);
    tap_state(&mut rt, |s| s.account.leagues = Some(LeagueSettings { order: vec![League::Mlb, League::Nba, League::Nfl], hidden: vec![] }));
    let order = |rt: &Runtime<State>| rt.state.account.leagues.as_ref().unwrap().order.clone();
    // Carried by its grip, two rows down.
    let g = rect(&rt, "grip-mlb").expect("a grip");
    let (x, y) = (g[0] + 22.0, g[1] + 22.0);
    rt.touch(1, rune::TouchPhase::Started, x, y, 1.0);
    for i in 1..=12 {
        rt.touch(1, rune::TouchPhase::Moved, x, y + 10.0 * i as f32, 1.0 + i as f64 / 60.0);
    }
    rt.touch(1, rune::TouchPhase::Ended, x, y + 120.0, 1.5);
    settle(&mut rt);
    assert_eq!(order(&rt), [League::Nba, League::Nfl, League::Mlb]);
    tap(&mut rt, "show-mlb");
    tap(&mut rt, "show-nba");
    assert_eq!(rt.state.account.leagues.as_ref().unwrap().hidden, [League::Mlb, League::Nba]);
    assert!(rect(&rt, "show-nfl").is_none(), "All needs one to show");
    tap(&mut rt, "show-nba");
    assert!(rect(&rt, "show-nfl").is_some());
}

#[test]
fn prices_change_everywhere() {
    use sportsline::api::sharp::PriceDisplay;
    let mut rt = phone();
    open(&mut rt, Page::Settings);
    go(&mut rt, "price-display-1");
    assert_eq!(rt.state.more.price_display, PriceDisplay::Multiplier);
    go(&mut rt, "price-display-0");
    assert_eq!(rt.state.more.price_display, PriceDisplay::Cents);
}

#[test]
fn the_picker_goes_from_leagues_to_teams_to_following() {
    let mut rt = phone();
    tap_state(&mut rt, following::open_picker);
    // Alone on the second row, and as wide as those above.
    let wide = |rt: &Runtime<State>, key| rect(rt, key).expect(key)[2];
    assert!((wide(&rt, "pick-nhl") - wide(&rt, "pick-nba")).abs() < 0.5);
    tap(&mut rt, "picker-next");
    assert!(rt.state.phone.following.picker.as_ref().unwrap().teams.is_none(), "nothing picked yet");
    tap(&mut rt, "pick-nba");
    tap(&mut rt, "picker-next");
    assert!(said(&rt).contains("New York Knicks") && !said(&rt).contains("Dallas Cowboys"), "{}", said(&rt));
    tap(&mut rt, "pick-tm_nba_por");
    assert!(rt.state.is_following("team", "tm_nba_por"));
    tap(&mut rt, "picker-done");
    assert!(rt.state.phone.following.picker.is_none());
    assert_eq!(rt.state.scope, "following");
    // Its Teams can't be read: it says so, and tries again.
    tap_state(&mut rt, |s| {
        following::open_picker(s);
        s.phone.following.picker.as_mut().unwrap().teams = Some((vec![League::Nba], Load::Loading));
        following::teams(s, &[League::Nba], Err(Error::Transport("offline".into())));
    });
    assert!(said(&rt).contains("Couldn’t load Teams."), "{}", said(&rt));
}

/// Read before a tap, answered after it: the tap stands.
#[test]
fn a_slow_read_doesnt_undo_a_follow() {
    let mut rt = phone();
    open(&mut rt, Page::Following);
    let mut old = None;
    tap_state(&mut rt, |s| {
        old = Some(s.account.follows.clone());
        s.toggle_entry(&team("tm_slow", "Dallas Cowboys", League::Nfl));
    });
    tap_state(&mut rt, |s| {
        let mut me = sportsline::demo::boot().unwrap().me;
        me.follows = old.unwrap();
        s.apply(Response::Viewer(Ok(me)));
    });
    assert!(rt.state.is_following("team", "tm_slow"));
}
