//! Alerts on the phone: the switch and levels in Settings, what's asked of the system and when, and
//! what a tapped Alert opens. The demo stands in for iOS and the server.

use super::*;
use rune_notify::Permission;
use sportsline::api::Error;
use sportsline::api::actions::ActionError;
use sportsline::api::alerts::{FollowingLevel, PredictionLevel};
use sportsline::phone::alerts::{self, PhoneAlerts, Token, target};

const CAN: PhoneAlerts = PhoneAlerts { available: true, on: false };
const ON: PhoneAlerts = PhoneAlerts { available: true, on: true };

fn phone() -> Runtime<State> {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    ticks(&mut rt);
    rt
}

fn ticks(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        rt.update(|s, tx| {
            alerts::poll(s, tx);
        });
        settle(rt);
    }
}

fn settings(rt: &mut Runtime<State>) {
    open(rt, Page::Settings);
    ticks(rt);
}

fn said(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn refused(status: u16) -> ActionError {
    ActionError::Refused { status, code: "bad".into(), message: "No.".into() }
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, _, what| {
        settings(rt);
        let mut look = |name: &str, set: fn(&mut State)| {
            rt.update(|s, _| set(s));
            settle(rt);
            fits(rt, &format!("{what}: Alerts {name}"));
            for e in rt.elements().iter().filter(|e| !e.exiting && e.path.contains("alerts") && matches!(e.role, "button" | "switch")) {
                assert!(e.rect[3] >= 43.5, "{what}, {name}: {:?} is {:?}", e.key, e.rect);
            }
        };
        look("off", |s| s.phone.alerts.server = Some(CAN));
        look("on", |s| {
            (s.phone.alerts.wanted, s.phone.alerts.system, s.phone.alerts.server) = (true, Some(Permission::Allowed), Some(ON));
        });
        look("blocked", |s| s.phone.alerts.system = Some(Permission::Denied));
        look("levels loading", |s| s.more.alerts = Load::Loading);
        look("levels failed", |s| s.more.alerts = Load::Failed("Couldn’t reach Sportsline. Check your connection.".into()));
    });
}

#[test]
fn nothing_is_shown_until_the_server_can_send() {
    let mut rt = phone();
    settings(&mut rt);
    for r in [Ok(PhoneAlerts::default()), Err(Error::Api { status: 404, code: "not_found".into(), message: "No such route".into() })] {
        rt.update(|s, _| {
            s.phone.alerts.server = None;
            alerts::read(s, r);
        });
        settle(&mut rt);
        assert!(rect(&rt, "alerts-switch").is_none() && !said(&rt).to_lowercase().contains("alert"), "{}", said(&rt));
    }
    rt.update(|s, _| {
        alerts::read(s, Ok(CAN));
    });
    settle(&mut rt);
    assert!(rect(&rt, "alerts-switch").is_some());
}

/// Permission and a token are only asked for by the switch.
#[test]
fn the_switch_turns_them_on_and_off() {
    let mut rt = phone();
    settings(&mut rt);
    let a = &rt.state.phone.alerts;
    assert!(!a.on() && !a.wanted && a.system.is_none(), "nothing asked at launch or by opening Settings");
    tap(&mut rt, "alerts-switch");
    let a = &rt.state.phone.alerts;
    assert!(a.on() && a.wanted && a.server == Some(ON));
    tap(&mut rt, "alerts-switch");
    let a = &rt.state.phone.alerts;
    assert!(!a.on() && !a.wanted && a.server == Some(CAN));
}

#[test]
fn a_no_to_ios_offers_its_settings() {
    let mut rt = phone();
    settings(&mut rt);
    rt.update(|s, tx| alerts::answered(s, Permission::Denied, tx));
    settle(&mut rt);
    assert!(!rt.state.phone.alerts.wanted && rect(&rt, "alerts-switch").is_none());
    assert!(rect(&rt, "alerts-open-settings").is_some());
    // Allowed there since: the switch is back, still off.
    rt.update(|s, _| s.phone.alerts.system = Some(Permission::Allowed));
    settle(&mut rt);
    assert!(rect(&rt, "alerts-switch").is_some() && !rt.state.phone.alerts.on());
}

#[test]
fn what_goes_wrong_is_said_only_to_someone_waiting() {
    let mut rt = phone();
    settings(&mut rt);
    // At launch, behind the scenes: quiet, and still wanted.
    rt.update(|s, _| {
        (s.phone.alerts.wanted, s.phone.alerts.system) = (true, Some(Permission::Allowed));
        alerts::turned_on(s, Err(refused(500)));
        assert!(s.notice.is_none() && s.phone.alerts.wanted && !s.phone.alerts.on());
    });
    // This launch's own token gets there.
    ticks(&mut rt);
    assert!(rt.state.phone.alerts.on() && rt.state.notice.is_none());
    // Off, but the server couldn't be told: it stays off here.
    rt.update(|s, _| {
        s.phone.alerts.wanted = false;
        alerts::turned_off(s, Err(refused(500)));
        assert!(!s.phone.alerts.on());
    });
}

/// Turned off while this launch's token was on its way: the answer doesn't leave them on.
#[test]
fn a_late_token_doesnt_turn_them_back_on() {
    let mut rt = phone();
    settings(&mut rt);
    rt.update(|s, tx| {
        s.phone.alerts.server = Some(CAN);
        alerts::on_token(s, Ok(vec![1; 32]), tx);
        assert_eq!(s.phone.alerts.server, Some(CAN), "nobody wants it: not sent");
        alerts::turned_on(s, Ok(ON));
        assert!(!s.phone.alerts.on() && s.phone.alerts.server == Some(CAN), "taken back");
    });
}

#[test]
fn levels_save_as_theyre_chosen() {
    let mut rt = phone();
    settings(&mut rt);
    tap(&mut rt, "alerts-following-1");
    tap(&mut rt, "alerts-predictions-1");
    let l = *rt.state.more.alerts.ready().expect("levels");
    assert_eq!((l.following, l.predictions), (FollowingLevel::Finals, PredictionLevel::Scores));
    tap(&mut rt, "alerts-following-0");
    tap(&mut rt, "alerts-predictions-0");
}

#[test]
fn a_token_is_never_printed() {
    assert_eq!(format!("{:?}", Token("abcdef".into())), "Token(…)");
}

#[test]
fn an_alerts_address_is_read_by_name() {
    let t = target("/?game=gm_1&play=gm_1~play%3A42&day=2026-12-25&new=1");
    assert_eq!((t.game.as_deref(), t.play.as_deref()), (Some("gm_1"), Some("gm_1~play:42")));
    let t = target("/?scope=predictions&prediction=pr_1&play=p&day=2026-12-25");
    assert_eq!((t.prediction.as_deref(), t.play.as_deref()), (Some("pr_1"), Some("p")));
    assert_eq!(target("/?scope=fantasy&matchup=fl_1").matchup.as_deref(), Some("fl_1"));
    // Not a path of ours, or an id that would make another address.
    for bad in
        ["https://example.com/?game=gm_1", "//example.com/?game=gm_1", "", "/?game=..%2Fviewer", "/?game=a%3Fb", "/?game=%zz", "/?game="]
    {
        assert_eq!(target(bad).game, None, "{bad}");
    }
}

fn tapped(rt: &mut Runtime<State>, url: &str) -> Vec<Page> {
    rt.update(|s, tx| alerts::tapped(s, url, tx));
    ticks(rt);
    slide(rt);
    rt.state.phone.nav.entries().to_vec()
}

#[test]
fn a_tap_opens_what_its_about() {
    let mut rt = phone();
    let game = "gm_nyy_bos".to_string();
    let play = rt.state.tl.items.values().find(|i| i.game_id == game).expect("a Play").id.clone();
    open(&mut rt, Page::Settings);
    rt.update(|s, _| s.phone.account = true);
    let at = tapped(&mut rt, &format!("/?game={game}&play={play}&day=2026-12-25"));
    assert!(at.ends_with(&[Page::Game(game.clone()), Page::Play(play)]) && !at.contains(&Page::Settings), "{at:?}");
    assert!(!rt.state.phone.account);
    assert_eq!(tapped(&mut rt, &format!("/?game={game}&day=2026-12-25")).last(), Some(&Page::Game(game)));
    assert_eq!(tapped(&mut rt, "/?scope=predictions&prediction=pr_1").last(), Some(&Page::Prediction("pr_1".into())));
    assert_eq!(tapped(&mut rt, "/predictions").last(), Some(&Page::Predictions));
    assert_eq!(tapped(&mut rt, "/?scope=fantasy&matchup=fl_mock_1").last(), Some(&Page::League("fl_mock_1".into())));
    assert!(tapped(&mut rt, "/something-new").iter().all(|p| *p == Page::Home));
    tapped(&mut rt, "/agents");
    assert!(rt.take_url_requests().iter().any(|u| format!("{u:?}").contains("/agents")));
}

/// Opened by the tap: it waits for the first load.
#[test]
fn a_tap_that_opened_the_app_waits_for_it() {
    let mut rt = phone();
    let mut q = None;
    rt.update(|s, _| q = s.query.take());
    assert!(!tapped(&mut rt, "/?scope=predictions&prediction=pr_1").contains(&Page::Prediction("pr_1".into())));
    rt.update(|s, _| s.query = q);
    ticks(&mut rt);
    slide(&mut rt);
    assert_eq!(rt.state.phone.nav.top(), &Page::Prediction("pr_1".into()));
}

fn is(rt: &mut Runtime<State>, wanted: bool, system: Permission, server: PhoneAlerts) {
    rt.update(|s, _| (s.phone.alerts.wanted, s.phone.alerts.system, s.phone.alerts.server) = (wanted, Some(system), Some(server)));
    ticks(rt);
}

/// Turned off with no connection: the server hears of it at the next launch.
#[test]
fn an_off_the_server_missed_is_sent_again() {
    let mut rt = phone();
    is(&mut rt, false, Permission::Allowed, ON);
    assert_eq!(rt.state.phone.alerts.server, Some(CAN));
    // And one it couldn't be turned back on with says so, and is off.
    rt.update(|s, _| {
        (s.phone.alerts.wanted, s.phone.alerts.server) = (true, Some(ON));
        alerts::turned_on(s, Err(refused(500)));
        assert!(!s.phone.alerts.on());
    });
}

/// Notifications turned off in iOS's Settings, then on again: the server forgets this phone, then has it back.
#[test]
fn the_server_follows_ios_settings() {
    let mut rt = phone();
    settings(&mut rt);
    is(&mut rt, true, Permission::Allowed, ON);
    assert!(rt.state.phone.alerts.on());
    for _ in 0..2 {
        rt.update(|s, _| s.phone.alerts.system = Some(Permission::Denied));
        ticks(&mut rt);
        let a = &rt.state.phone.alerts;
        assert!(a.wanted && !a.on() && a.server == Some(CAN), "forgotten there, still wanted here");
        rt.update(|s, _| s.phone.alerts.system = Some(Permission::Allowed));
        ticks(&mut rt);
        assert!(rt.state.phone.alerts.on() && rt.state.phone.alerts.server == Some(ON) && rt.state.notice.is_none());
    }
    // Never turned on here: allowing them in Settings turns nothing on.
    is(&mut rt, false, Permission::Allowed, CAN);
    assert_eq!(rt.state.phone.alerts.server, Some(CAN));
}

/// "Don't Allow", then allowed from Open Settings: no second trip to the switch.
#[test]
fn allowed_from_open_settings_is_on() {
    let mut rt = phone();
    settings(&mut rt);
    rt.update(|s, tx| alerts::answered(s, Permission::Denied, tx));
    settle(&mut rt);
    tap(&mut rt, "alerts-open-settings");
    ticks(&mut rt);
    assert!(!rt.state.phone.alerts.on());
    rt.update(|s, _| s.phone.alerts.system = Some(Permission::Allowed));
    ticks(&mut rt);
    assert!(rt.state.phone.alerts.on());
}
