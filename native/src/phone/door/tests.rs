use std::cell::RefCell;

use super::*;
use crate::config::{Config, Dev};

fn state() -> State {
    State::demo(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() })
}

/// A server that answers each try in turn (0: no answer), and remembers the keys it was sent.
struct Fake(RefCell<Vec<u16>>, RefCell<Vec<String>>);

impl Transport for Fake {
    fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
        assert_eq!((path, body), ("/api/v1/account/delete", &json!({ "confirm": "delete" })));
        self.1.borrow_mut().push(key.into());
        match self.0.borrow_mut().remove(0) {
            0 => Err("gone".into()),
            status => Ok(Raw { status, retry_after: None, body: String::new() }),
        }
    }
    fn sleep(&self, _: Duration) {}
}

fn tried(answers: &[u16], lost: bool) -> Gone {
    let f = Fake(RefCell::new(answers.to_vec()), RefCell::default());
    let got = delete(&f, "k", lost);
    assert!(f.0.borrow().is_empty() && f.1.borrow().iter().all(|k| k == "k"), "{answers:?}");
    got
}

#[test]
fn deleting_says_only_what_is_certain() {
    assert_eq!(tried(&[204], false), Gone::Yes);
    // A sign-in that had ended already proves nothing; one that ended on a lost try does.
    assert_eq!(tried(&[401], false), Gone::SignedOut);
    assert_eq!(tried(&[401], true), Gone::Yes);
    assert_eq!(tried(&[0, 401], false), Gone::Yes);
    assert_eq!(tried(&[500, 204], false), Gone::Yes);
    assert_eq!(tried(&[400], false), Gone::No);
    assert_eq!(tried(&[404], false), Gone::No);
    assert_eq!(tried(&[0, 429], false), Gone::Unsure);
    assert_eq!(tried(&[0, 500, 0], false), Gone::Unsure);
    assert_eq!(tried(&[409, 204], false), Gone::Yes);
}

#[test]
fn a_deleted_account_leaves_nothing_and_a_failed_one_leaves_all() {
    let mut s = state();
    s.phone.moves.viewer = Some("v1".into());
    left(&mut s, Gone::No, Some("v1"));
    assert!(s.is_demo() && s.phone.door.leave_why.as_deref().is_some_and(|w| w.contains("still here")));
    left(&mut s, Gone::Unsure, Some("v1"));
    assert!(s.is_demo() && s.phone.door.lost);
    left(&mut s, Gone::Yes, Some("v1"));
    assert_eq!(s.auth, Auth::SignedOut(Some("Your account is deleted.".into())));
    assert!(s.viewer.is_none() && s.phone.door.leave_key.is_none() && !s.phone.door.lost);
}

#[test]
fn someone_not_on_the_list_is_told_who_to_ask() {
    let body = r#"{"error":{"code":"not_invited","message":"no","email":"abc123@privaterelay.appleid.com"}}"#;
    let r = read_answer(403, body).unwrap_err();
    let mut s = state();
    s.auth = Auth::Waiting;
    refused(&mut s, "apple", r);
    assert_eq!(s.auth, Auth::SignedOut(None));
    let who = s.phone.door.refused.clone().unwrap();
    assert!(who.hidden() && who.apple);
    start_over(&mut s);
    assert!(s.phone.door.refused.is_none());
}

#[test]
fn a_wrong_demo_password_keeps_the_form_and_drops_the_password() {
    let mut s = state();
    s.auth = Auth::Waiting;
    s.phone.door.demo_open = true;
    s.phone.door.username = TextEdit::new("reviewer");
    s.phone.door.password = TextEdit::new("made up");
    refused(&mut s, "demo", read_answer(400, r#"{"error":{"code":"invalid_sign_in","message":""}}"#).unwrap_err());
    let l = &s.phone.door;
    assert!(l.demo_open && l.username.text.as_str() == "reviewer" && l.password.text.is_empty());
    assert_eq!(l.why.as_deref(), Some("That user name or password isn’t right."));
}

#[test]
fn an_answer_nobody_waits_for_changes_nothing() {
    let mut s = state();
    with_apple(&mut s);
    let turn = s.phone.door.turn;
    apple_closed(&mut s, turn + 1, "n".into(), Apple::Failed);
    assert_eq!(s.auth, Auth::Waiting);
    apple_closed(&mut s, turn, "n".into(), Apple::Cancelled);
    assert_eq!(s.auth, Auth::SignedOut(None));
    apple_closed(&mut s, turn, "n".into(), Apple::Said("{}".into()));
    assert_eq!(s.auth, Auth::SignedOut(None));
}

#[test]
fn a_token_is_only_what_a_token_looks_like() {
    assert_eq!(read_answer(200, r#"{"token":"sl_demo_x"}"#).as_deref(), Ok("sl_demo_x"));
    assert!(read_answer(200, r#"{"token":"other"}"#).is_err());
    assert!(read_answer(302, "").is_err());
    let r = read_answer(403, r#"{"error":{"code":"not_invited","message":"m","email":"a@b.c"}}"#).unwrap_err();
    assert!(!format!("{r:?}").contains("a@b.c"), "an address isn't logged");
}

#[test]
fn only_web_pages_are_linked_and_nothing_unsaid_is_offered() {
    let o: Options = serde_json::from_str(r#"{"demo":true,"privacyUrl":"javascript:x","termsUrl":"https://a.b/terms","new":1}"#).unwrap();
    let o = o.checked();
    assert_eq!(o.pages().map(|p| p.0).collect::<Vec<_>>(), ["terms"]);
    assert!(o.demo && !o.apple && !o.delete_account);
}
