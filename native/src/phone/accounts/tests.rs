use std::cell::RefCell;

use super::*;
use crate::api::actions::Raw;
use crate::config::{Config, Dev};

struct Server(RefCell<Vec<(String, Value)>>, u16, Value);

impl Transport for Server {
    fn post(&self, path: &str, _: &str, body: &Value) -> Result<Raw, String> {
        self.0.borrow_mut().push((path.into(), body.clone()));
        Ok(Raw { status: self.1, retry_after: None, body: self.2.to_string() })
    }
    fn sleep(&self, _: Duration) {}
}

fn new_person() -> State {
    let mut s = State::demo(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() });
    s.phone.accounts.known = Known::Yes(ways(&["sign-in", "key"]));
    s
}

fn ways(w: &[&str]) -> Connections {
    Connections { kalshi_ways: w.iter().map(|w| w.to_string()).collect(), ..Connections::default() }
}

fn at(s: &mut State, a: Account, step: Step) -> u64 {
    s.phone.accounts.fresh(a);
    s.phone.accounts.step = step;
    s.phone.accounts.turn
}

fn no(status: u16, message: &str) -> ActionError {
    ActionError::Refused { status, code: "bad_request".into(), message: message.into() }
}

fn connected(what: Value) -> Value {
    let mut v = json!({ "kalshi": null, "espn": null, "sleeper": null, "leagues": [], "kalshiWays": ["sign-in", "key"] });
    v.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
    v
}

fn finish_call() -> Call {
    Call::KalshiFinish { code: Secret("c".into()), state: Secret("s".into()), iss: None }
}

#[test]
fn each_way_asks_the_servers_own_address() {
    let sent = |c: Call| {
        let t = Server(RefCell::default(), 200, json!({}));
        c.send(&t, "k").unwrap();
        t.0.take().remove(0)
    };
    let at = |p: &str| format!("/api/v1/connections/{p}");
    assert_eq!(sent(Call::KalshiSignIn), (at("kalshi/sign-in"), json!({})));
    let c = Call::KalshiFinish { code: Secret("c".into()), state: Secret("s".into()), iss: Some("i".into()) };
    assert_eq!(sent(c), (at("kalshi/sign-in/finish"), json!({ "code": "c", "state": "s", "iss": "i" })));
    assert_eq!(sent(Call::KalshiKey), (at("kalshi/key"), json!({})));
    assert_eq!(sent(Call::KalshiKeyFinish("id".into())), (at("kalshi/key/finish"), json!({ "keyId": "id" })));
    let c = Call::Espn { swid: Secret("{a}".into()), s2: Secret("b%2F".into()) };
    assert_eq!(sent(c), (at("espn"), json!({ "swid": "{a}", "espnS2": "b%2F" })));
    assert_eq!(sent(Call::Sleeper("me".into())), (at("sleeper"), json!({ "username": "me" })));
    let link = "https://fantasy.espn.com/football/league/join?leagueId=1";
    assert_eq!(sent(Call::AddLeague(Secret(link.into()))), (at("leagues"), json!({ "url": link })));
    for a in Account::ALL {
        assert_eq!(sent(Call::Disconnect(a)).0, at(&format!("{}/disconnect", a.slug())));
    }
}

#[test]
fn nothing_secret_is_ever_printed() {
    let c = Call::Espn { swid: Secret("{swid-value}".into()), s2: Secret("s2-value".into()) };
    let ask = PhoneAsk::Account { key: "k".into(), turn: 1, call: c };
    let c = Call::KalshiFinish { code: Secret("code-value".into()), state: Secret("state-value".into()), iss: None };
    let said = format!("{ask:?} {c:?}");
    assert!(!said.contains("-value"), "{said}");
}

#[test]
fn kalshis_answer_is_read_once_and_only_from_its_own_address() {
    let ok = came_back("sportsline://native/kalshi?code=abc&state=xyz&iss=https%3A%2F%2Fk#").unwrap();
    assert_eq!(ok, Call::KalshiFinish { code: Secret("abc".into()), state: Secret("xyz".into()), iss: Some("https://k".into()) });
    for bad in [
        "sportsline://native/callback?code=abc&state=xyz",
        "sportsline://native/kalshi",
        "sportsline://native/kalshi?code=abc",
        "sportsline://native/kalshi?code=abc&code=def&state=xyz",
        "sportsline://native/kalshi?error=server_error",
        "sportsline://native/kalshiX?code=abc&state=xyz",
    ] {
        assert!(came_back(bad).unwrap_err().is_some_and(|w| w.contains("Try again")), "{bad}");
    }
    assert!(came_back("sportsline://native/kalshi?error=access_denied").unwrap_err().unwrap().contains("needs your OK"));
}

#[test]
fn only_kalshis_page_opens() {
    let mut s = new_person();
    for url in ["https://kalshi.com.evil.example/oauth", "https://evil.example/?kalshi.com", "javascript:1"] {
        let turn = at(&mut s, Account::Kalshi, Step::Opening);
        answered(&mut s, turn, Call::KalshiSignIn, Ok(json!({ "url": url })));
        assert_eq!(s.phone.accounts.step, Step::Start, "{url}");
        assert!(s.phone.accounts.why.is_some() && s.phone.accounts.other_way);
    }
    let turn = at(&mut s, Account::Kalshi, Step::Opening);
    answered(&mut s, turn, Call::KalshiSignIn, Ok(json!({ "url": "https://kalshi.com/oauth/authorize?x=1" })));
    assert_eq!(s.phone.accounts.step, Step::Sheet);
}

#[test]
fn closing_a_sheet_is_no_error_and_offers_the_other_way() {
    let mut s = new_person();
    let turn = at(&mut s, Account::Kalshi, Step::Sheet);
    kalshi_closed(&mut s, turn, Closed::Cancelled);
    let l = &s.phone.accounts;
    assert!(l.step == Step::Start && l.why.is_none() && l.other_way);
    let turn = at(&mut s, Account::Espn, Step::Sheet);
    espn_closed(&mut s, turn, None);
    assert!(s.phone.accounts.step == Step::Start && s.phone.accounts.why.is_none());
}

#[test]
fn an_earlier_trys_answer_changes_nothing_on_screen() {
    let mut s = new_person();
    let old = at(&mut s, Account::Kalshi, Step::Sheet);
    let _ = at(&mut s, Account::Kalshi, Step::Sheet);
    kalshi_closed(&mut s, old, Closed::Cancelled);
    assert_eq!(s.phone.accounts.step, Step::Sheet);
    answered(&mut s, old, Call::KalshiKeyFinish("x".into()), Err(no(400, "No.")));
    assert!(s.phone.accounts.step == Step::Sheet && s.phone.accounts.why.is_none());
    // One that went through is still said, wherever they are by then.
    answered(&mut s, old, finish_call(), Ok(connected(json!({ "kalshi": { "state": "ok" } }))));
    assert_eq!(s.phone.accounts.step, Step::Sheet);
    assert_eq!(s.notice.as_ref().map(|n| n.text.as_str()), Some("Kalshi is connected."));
}

#[test]
fn connecting_says_what_came_over() {
    let mut s = new_person();
    let turn = at(&mut s, Account::Espn, Step::Trying);
    let league = json!({ "id": "fl", "provider": "espn", "sport": "football", "name": "A league", "teamName": null, "enabled": true });
    let call = Call::Espn { swid: Secret("a".into()), s2: Secret("b".into()) };
    answered(&mut s, turn, call, Ok(connected(json!({ "espn": { "state": "ok", "movesEnabled": false }, "leagues": [league] }))));
    let l = &s.phone.accounts;
    assert_eq!(l.step, Step::Done);
    let c = l.yes().unwrap();
    assert!(c.espn.is_some() && c.leagues_of(Account::Espn).count() == 1 && c.leagues_of(Account::Sleeper).count() == 0);
}

#[test]
fn every_refusal_leaves_a_way_on() {
    let mut s = new_person();
    // Kalshi let them in and showed nothing: straight to its other way, saying why.
    let turn = at(&mut s, Account::Kalshi, Step::Trying);
    answered(&mut s, turn, finish_call(), Err(no(410, "Connect with a key.")));
    let l = &s.phone.accounts;
    assert!(l.step == Step::Key && l.why.is_some());
    // A wrong Key ID keeps what they typed, to put right.
    let turn = at(&mut s, Account::Kalshi, Step::Trying);
    s.phone.accounts.key_id = TextEdit::new("typo");
    answered(&mut s, turn, Call::KalshiKeyFinish("typo".into()), Err(no(400, "Kalshi doesn’t know it.")));
    let l = &s.phone.accounts;
    assert!(l.step == Step::Key && l.key_id.text == "typo" && l.why.as_deref() == Some("Kalshi doesn’t know it."));
    let turn = at(&mut s, Account::Sleeper, Step::Trying);
    s.phone.accounts.username = TextEdit::new("nobody");
    answered(&mut s, turn, Call::Sleeper("nobody".into()), Err(no(400, "No user by that name.")));
    let l = &s.phone.accounts;
    assert!(l.step == Step::Start && l.username.text == "nobody" && l.why.is_some());
    // No signal says so, and never what the machine said.
    let turn = at(&mut s, Account::Espn, Step::Trying);
    let call = Call::Espn { swid: Secret("a".into()), s2: Secret("b".into()) };
    answered(&mut s, turn, call, Err(ActionError::Uncertain("tcp reset by peer".into())));
    assert_eq!(s.phone.accounts.why.as_deref(), Some("Couldn’t reach Sportsline. Check your connection and try again."));
}

#[test]
fn a_server_that_cant_is_left_to_the_web() {
    let mut s = new_person();
    s.phone.accounts.known = Known::Not;
    were_read(&mut s, Err(Error::Api { status: 404, code: "not_found".into(), message: "x".into() }));
    assert_eq!(s.phone.accounts.known, Known::Web);
    // No answer isn't that, and doesn't forget what was known.
    s.phone.accounts.known = Known::Yes(ways(&["key"]));
    were_read(&mut s, Err(Error::Transport("x".into())));
    assert!(s.phone.accounts.yes().is_some());
}

#[test]
fn without_kalshis_sign_in_its_key_is_the_way() {
    let mut s = new_person();
    s.phone.accounts.known = Known::Yes(ways(&["key"]));
    at(&mut s, Account::Kalshi, Step::Start);
    begin(&mut s);
    assert_eq!(s.phone.accounts.step, Step::Key);
}

#[test]
fn a_key_for_its_id_is_caught_here() {
    let mut s = new_person();
    for (typed, says) in [("", "Paste"), ("-----BEGIN PRIVATE KEY-----", "key itself")] {
        at(&mut s, Account::Kalshi, Step::Key);
        s.phone.accounts.key_id = TextEdit::new(typed);
        finish_key(&mut s);
        assert!(s.phone.accounts.step == Step::Key && s.phone.accounts.why.as_ref().unwrap().contains(says), "{typed}");
    }
}

#[test]
fn a_standing_a_later_server_adds_is_trouble() {
    let c: Connections = serde_json::from_value(connected(json!({ "espn": { "state": "resting" } }))).unwrap();
    assert_eq!(c.espn.unwrap().state, Standing::Trouble);
}

#[test]
fn what_espn_said_of_their_leagues_is_read_and_an_older_server_says_nothing() {
    let espn = |more: Value| {
        let mut v = json!({ "state": "ok", "syncedAt": null, "movesEnabled": false });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value::<Connections>(connected(json!({ "espn": v }))).unwrap()
    };
    let profile = |more| espn(more).espn.unwrap().profile;
    assert_eq!(profile(json!({})), None);
    assert_eq!(profile(json!({ "profile": null })), None);
    assert_eq!(profile(json!({ "profile": "none" })), Some(Profile::None));
    assert_eq!(profile(json!({ "profile": "read" })), Some(Profile::Read));
    assert_eq!(profile(json!({ "profile": "something later" })), Some(Profile::Unread));
    assert!(!espn(json!({})).adds_leagues && !espn(json!({})).reconnects);
}

#[test]
fn signing_in_again_leaves_what_is_there_until_the_new_one_is_taken() {
    let mut s = new_person();
    let espn = json!({ "state": "ok", "syncedAt": null, "movesEnabled": true });
    let league = json!({ "id": "a", "provider": "espn", "sport": "football", "name": "Office League", "teamName": null, "enabled": true });
    let now = connected(json!({ "espn": espn, "reconnects": true, "leagues": [league] }));
    s.phone.accounts.known = Known::Yes(serde_json::from_value(now.clone()).unwrap());
    at(&mut s, Account::Espn, Step::Start);
    let there = |s: &State| s.phone.accounts.yes().is_some_and(|c| c.espn.is_some() && c.leagues.len() == 1);
    again(&mut s);
    assert!(s.phone.accounts.step == Step::Sheet && there(&s));
    // Closed without signing in.
    let turn = s.phone.accounts.turn;
    espn_closed(&mut s, turn, None);
    assert!(s.phone.accounts.step == Step::Start && !s.phone.accounts.replacing && there(&s));
    // Turned down: it says why, over the same account.
    again(&mut s);
    s.phone.accounts.step = Step::Trying;
    let (turn, call) = (s.phone.accounts.turn, || Call::Espn { swid: Secret("{a}".into()), s2: Secret("b".into()) });
    answered(&mut s, turn, call(), Err(no(400, "That’s a different ESPN account.")));
    assert!(s.phone.accounts.why.is_some() && s.phone.accounts.step == Step::Start && there(&s));
    again(&mut s);
    s.phone.accounts.step = Step::Trying;
    let turn = s.phone.accounts.turn;
    answered(&mut s, turn, call(), Ok(now));
    assert!(s.phone.accounts.step == Step::Done && there(&s));
}

#[test]
fn a_league_added_by_its_link_shows_or_says_why_not() {
    let mut s = new_person();
    let espn = json!({ "state": "ok", "syncedAt": null, "movesEnabled": false, "profile": "none" });
    s.phone.accounts.known = Known::Yes(serde_json::from_value(connected(json!({ "espn": espn, "addsLeagues": true }))).unwrap());
    at(&mut s, Account::Espn, Step::Done);
    add_league(&mut s);
    assert!(s.phone.accounts.link.why.is_some() && !s.phone.accounts.link.adding, "nothing was pasted");
    s.phone.accounts.link.url = TextEdit::new("https://fantasy.espn.com/football/league?leagueId=1");
    add_league(&mut s);
    // The demo turns it down at once; a server takes a moment.
    assert!(s.phone.accounts.link.why.as_deref().is_some_and(|w| w.contains("demo")));
    (s.phone.accounts.link.adding, s.phone.accounts.link.why) = (true, None);
    let call = || Call::AddLeague(Secret("https://fantasy.espn.com/football/league?leagueId=1".into()));
    answered(&mut s, 0, call(), Err(no(400, "A different ESPN account.")));
    let l = &s.phone.accounts;
    assert_eq!((l.link.why.as_deref(), l.link.adding, l.step), (Some("A different ESPN account."), false, Step::Done));
    assert!(!l.link.url.text.is_empty(), "it can be tried again");
    let league = json!({ "id": "a", "provider": "espn", "sport": "football", "name": "Office League", "teamName": null, "enabled": true });
    let now = connected(json!({ "espn": espn, "addsLeagues": true, "leagues": [league] }));
    answered(&mut s, 0, call(), Ok(now));
    assert_eq!(s.notice.as_ref().map(|n| n.text.as_str()), Some("Office League is added."));
    let l = &s.phone.accounts;
    assert!(l.link.url.text.is_empty() && l.yes().unwrap().leagues.len() == 1);
}
