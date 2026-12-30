//! The ways in besides Google's page, and the way out for good (docs/design/iphone.md, "Friends"): Sign in with Apple,
//! the demo account Apple's reviewers use, someone who isn't on the list, and deleting an account. What the server
//! offers is asked of it, so nothing here is a dead key on one that can't.

pub mod view;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

use super::nav::{self, Page};
use super::sign_in;
use crate::api::Client;
use crate::api::actions::{Raw, Transport, new_key};
use crate::app::{Auth, State};
use crate::backend::on_ui;
use crate::{api, auth, log};

/// What `GET /native/connect/options` says. A server that doesn't say offers none of it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub apple: bool,
    pub demo: bool,
    pub delete_account: bool,
    pub privacy_url: Option<String>,
    pub terms_url: Option<String>,
    pub support_url: Option<String>,
}

impl Options {
    /// Only web pages are ever opened.
    fn checked(mut self) -> Options {
        for u in [&mut self.privacy_url, &mut self.terms_url, &mut self.support_url] {
            u.take_if(|u| !u.starts_with("https://"));
        }
        self
    }

    /// The pages there are, by name.
    pub fn pages(&self) -> impl Iterator<Item = (&'static str, &'static str, &String)> {
        [("privacy", "Privacy", &self.privacy_url), ("terms", "Terms", &self.terms_url), ("support", "Support", &self.support_url)]
            .into_iter()
            .filter_map(|(key, name, url)| Some((key, name, url.as_ref()?)))
    }
}

/// Someone who isn't on the list, with the address to add when we were told it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotInvited {
    pub email: Option<String>,
    /// They came by Apple.
    pub apple: bool,
    pub copied: bool,
}

impl NotInvited {
    /// Apple's stand-in for an address they chose to hide.
    pub fn hidden(&self) -> bool {
        self.email.as_deref().is_some_and(|e| e.ends_with("@privaterelay.appleid.com"))
    }
}

/// How far deleting the account has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaving {
    #[default]
    Asked,
    Going,
}

#[derive(Default)]
pub struct Look {
    pub options: Options,
    asked: Option<Instant>,
    asking: bool,
    known: bool,
    pub refused: Option<NotInvited>,
    /// The demo account's two fields are up.
    pub demo_open: bool,
    pub username: TextEdit,
    pub password: TextEdit,
    pub why: Option<String>,
    /// Which try with Apple is waiting.
    apple: Option<u64>,
    turn: u64,
    /// Signed in to the server's made-up account.
    pub is_demo: bool,
    pub leaving: Leaving,
    pub leave_why: Option<String>,
    /// One key for every try at one deletion, and whether a try's answer was lost.
    leave_key: Option<String>,
    lost: bool,
}

impl Look {
    /// The sheet or the server is being waited on for Apple.
    pub fn waits_for_apple(&self) -> bool {
        self.apple.is_some()
    }
}

// ---------------------------------------------------------------- Asking without a sign-in

/// A refusal to a sign-in, in the server's own terms.
#[derive(Clone, PartialEq)]
pub struct Refusal {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub email: Option<String>,
}

impl fmt::Debug for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.status, self.code)
    }
}

fn agent() -> ureq::Agent {
    // A redirect would send what signs them in somewhere else.
    ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).user_agent(api::user_agent()).build()
}

/// The token a sign-in gives, or why not. Never sent twice by itself, and never logged. Blocks.
fn sign_in_with(base: &str, way: &str, body: &Value) -> Result<String, Refusal> {
    let sent = agent()
        .post(&format!("{}/native/connect/{way}", base.trim_end_matches('/')))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string());
    let (status, text) = match sent {
        Ok(r) | Err(ureq::Error::Status(_, r)) => (r.status(), r.into_string().unwrap_or_default()),
        Err(ureq::Error::Transport(e)) => {
            log::warn("auth", format!("no answer to {way}: {:?}", e.kind()));
            return Err(Refusal { status: 0, code: String::new(), message: String::new(), email: None });
        }
    };
    read_answer(status, &text).inspect_err(|r| log::warn("auth", format!("{way} refused: {r:?}")))
}

fn read_answer(status: u16, text: &str) -> Result<String, Refusal> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    if status == 200
        && let Some(t) = v["token"].as_str().filter(|t| t.starts_with("sl_"))
    {
        return Ok(t.into());
    }
    let of = |k: &str| v["error"][k].as_str().map(String::from);
    Err(Refusal { status, code: of("code").unwrap_or_default(), message: of("message").unwrap_or_default(), email: of("email") })
}

/// Read what this server offers, where a screen shows it.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let signed_out = matches!(s.auth, Auth::SignedOut(_));
    // In: nothing of how is kept.
    if matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        start_over(s);
    }
    if matches!(s.auth, Auth::SignedOut(_) | Auth::Demo) {
        s.phone.door.is_demo = false;
    }
    let shown = signed_out || matches!(s.phone.nav.top(), Page::Settings | Page::DeleteAccount);
    if !shown || s.phone.door.asking || rune::is_headless() || cfg!(test) {
        return false;
    }
    // Once it's known, an hour; until then, a while.
    let every = Duration::from_secs(if s.phone.door.known { 3600 } else { 20 });
    if !nav::due(&mut s.phone.door.asked, every, tx) {
        return false;
    }
    s.phone.door.asking = true;
    let base = s.config.base.clone();
    std::thread::spawn(move || {
        let got = agent().get(&format!("{}/native/connect/options", base.trim_end_matches('/'))).call();
        let got = match got {
            Ok(r) => r.into_string().ok().and_then(|t| serde_json::from_str::<Options>(&t).ok()),
            // A server from before all this.
            Err(ureq::Error::Status(404, _)) => Some(Options::default()),
            Err(_) => None,
        };
        on_ui(move |s, tx| {
            s.phone.door.asking = false;
            if let Some(o) = got {
                s.phone.door.known = true;
                s.phone.door.options = o.checked();
                tx.animated();
            }
        });
    });
    false
}

// ---------------------------------------------------------------- Not on the list

/// They signed in, and nobody has added them: no account was made.
pub fn not_invited(s: &mut State, email: Option<String>, apple: bool) {
    s.signed_out(None);
    s.phone.door.refused = Some(NotInvited { email, apple, copied: false });
}

/// Back to the ways in.
pub fn start_over(s: &mut State) {
    s.phone.door.refused = None;
    s.phone.door.demo_open = false;
    s.phone.door.why = None;
    (s.phone.door.username, s.phone.door.password) = Default::default();
}

// ---------------------------------------------------------------- Apple

/// Apple's sheet, with the hash of a number only this phone knows.
pub fn with_apple(s: &mut State) {
    let Ok(nonce) = super::connect::secret() else {
        return s.signed_out(Some("Couldn't start signing in. Try again.".into()));
    };
    let l = &mut s.phone.door;
    l.refused = None;
    l.turn += 1;
    let turn = l.turn;
    l.apple = Some(turn);
    s.auth = Auth::Waiting;
    apple::open(turn, nonce);
}

/// How Apple's sheet closed.
pub enum Apple {
    /// What it gave, for the server: JSON.
    Said(String),
    Cancelled,
    Failed,
}

pub fn apple_closed(s: &mut State, turn: u64, nonce: String, how: Apple) {
    if s.phone.door.apple != Some(turn) || s.auth != Auth::Waiting {
        return;
    }
    let said = match how {
        Apple::Said(json) => serde_json::from_str::<Value>(&json).ok().filter(|v| v["identityToken"].is_string()),
        Apple::Cancelled => {
            s.phone.door.apple = None;
            return s.signed_out(None);
        }
        Apple::Failed => None,
    };
    let Some(mut body) = said else {
        s.phone.door.apple = None;
        return s.signed_out(Some("Signing in with Apple didn't finish. Try again.".into()));
    };
    body["nonce"] = json!(nonce);
    body["name"] = json!("iPhone");
    s.phone.door.apple = None;
    send(s, "apple", body);
}

/// Send a sign-in to the server, and go in with what it gives.
fn send(s: &mut State, way: &'static str, body: Value) {
    let left = Arc::new(AtomicBool::new(false));
    s.signin_cancel = Some(left.clone());
    s.auth = Auth::Waiting;
    let base = s.config.base.clone();
    std::thread::spawn(move || {
        let got = sign_in_with(&base, way, &body);
        drop(body);
        if left.load(Ordering::Relaxed) {
            // Nobody is waiting for it: don't leave a device signed in.
            if let Ok(t) = got {
                sign_in::revoke(&Client::new(&base, &t));
            }
            return;
        }
        match got {
            Ok(token) => sign_in::keep(base, token),
            Err(r) => on_ui(move |s, tx| {
                refused(s, way, r);
                tx.animated();
            }),
        }
    });
}

fn refused(s: &mut State, way: &str, r: Refusal) {
    if s.auth != Auth::Waiting {
        return;
    }
    if r.code == "not_invited" {
        return not_invited(s, r.email, way == "apple");
    }
    let demo = way == "demo";
    let why = match r.status {
        0 => "Couldn’t reach Sportsline. Check your connection and try again.",
        400 | 401 if demo => "That user name or password isn’t right.",
        404 if demo => "The demo sign-in is switched off right now.",
        404 => "Signing in with Apple isn’t ready yet. Use Google for now.",
        429 => "Too many tries. Wait a minute, then try again.",
        _ => "That sign-in didn’t finish. Try again.",
    };
    if demo {
        // The form stays, with what they typed but the password.
        let (open, name) = (s.phone.door.demo_open, std::mem::take(&mut s.phone.door.username));
        s.signed_out(None);
        let l = &mut s.phone.door;
        (l.demo_open, l.username, l.password, l.why) = (open, name, TextEdit::default(), Some(why.into()));
    } else {
        s.signed_out(Some(why.into()));
    }
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod apple {
    use std::cell::RefCell;
    use std::ffi::{CStr, CString, c_char};

    use super::{Apple, apple_closed};
    use crate::backend::on_ui;

    unsafe extern "C" {
        fn sportsline_apple_open(nonce: *const c_char, done: extern "C" fn(i32, *const c_char));
    }

    thread_local! {
        static NOW: RefCell<Option<(u64, String)>> = const { RefCell::new(None) };
    }

    extern "C" fn done(how: i32, json: *const c_char) {
        // SAFETY: null, or a C string that lives until this returns.
        let said = (!json.is_null()).then(|| unsafe { CStr::from_ptr(json) }.to_string_lossy().into_owned());
        let Some((turn, nonce)) = NOW.with(|n| n.borrow_mut().take()) else { return };
        let how = match (how, said) {
            (0, Some(j)) => Apple::Said(j),
            (1, _) => Apple::Cancelled,
            _ => Apple::Failed,
        };
        on_ui(move |s, tx| {
            apple_closed(s, turn, nonce, how);
            tx.animated();
        });
    }

    pub fn open(turn: u64, nonce: String) {
        let hash = ring::digest::digest(&ring::digest::SHA256, nonce.as_bytes());
        let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        NOW.with(|n| *n.borrow_mut() = Some((turn, nonce)));
        let hex = CString::new(hex).unwrap_or_default();
        // SAFETY: on the main thread; it copies the string and answers once, there.
        unsafe { sportsline_apple_open(hex.as_ptr(), done) }
    }
}

/// On a Mac (screenshots, tests) no sheet opens: it waits.
#[cfg(not(target_os = "ios"))]
mod apple {
    pub fn open(_: u64, _: String) {}
}

// ---------------------------------------------------------------- The demo account

pub fn open_demo(s: &mut State) {
    start_over(s);
    s.phone.door.demo_open = true;
    if let Auth::SignedOut(why) = &mut s.auth {
        *why = None;
    }
}

pub fn demo_sign_in(s: &mut State) {
    let l = &mut s.phone.door;
    let (name, password) = (l.username.text.trim().to_string(), l.password.text.to_string());
    if name.is_empty() || password.is_empty() {
        l.why = Some("Type the user name and the password.".into());
        return;
    }
    l.why = None;
    send(s, "demo", json!({ "username": name, "password": password, "name": "iPhone" }));
}

// ---------------------------------------------------------------- Deleting the account

/// How one try at deleting came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gone {
    Yes,
    /// It certainly didn't happen.
    No,
    /// The sign-in had already ended, and not by a try of ours.
    SignedOut,
    Unsure,
}

/// Ask, and ask again with the same key while the answer is lost. `lost` is whether an earlier try's was: a 401 is
/// then its doing, since it ends every sign-in. Blocks.
fn delete<T: Transport + ?Sized>(t: &T, key: &str, mut lost: bool) -> Gone {
    for wait in [1, 3, 0] {
        match t.post("/api/v1/account/delete", key, &json!({ "confirm": "delete" })) {
            Ok(Raw { status: 200..=299, .. }) => return Gone::Yes,
            Ok(Raw { status: 401, .. }) => return if lost { Gone::Yes } else { Gone::SignedOut },
            // Still going, from an earlier try.
            Ok(Raw { status: 409, .. }) => {}
            Ok(Raw { status, .. }) if status < 500 => return if lost { Gone::Unsure } else { Gone::No },
            _ => lost = true,
        }
        if wait > 0 {
            t.sleep(Duration::from_secs(wait));
        }
    }
    Gone::Unsure
}

/// The screen that asks, as it opens.
pub fn ask_to_leave(s: &mut State, tx: &mut Tx) {
    let l = &mut s.phone.door;
    if l.leaving == Leaving::Asked {
        l.leave_why = None;
    }
    nav::open(s, Page::DeleteAccount, tx);
}

pub fn leave(s: &mut State) {
    if s.phone.door.leaving == Leaving::Going {
        return;
    }
    let Some(client) = s.backend.session_client() else { return };
    let viewer = s.phone.moves.viewer.clone();
    let l = &mut s.phone.door;
    let key = l.leave_key.get_or_insert_with(new_key).clone();
    let lost = l.lost;
    (l.leaving, l.leave_why) = (Leaving::Going, None);
    std::thread::spawn(move || {
        let got = delete(&client, &key, lost);
        log::info("auth", format!("delete the account: {got:?}"));
        on_ui(move |s, tx| {
            left(s, got, viewer.as_deref());
            tx.animated();
        });
    });
}

fn left(s: &mut State, got: Gone, viewer: Option<&str>) {
    s.phone.door.leaving = Leaving::Asked;
    // Another read may have found the sign-in gone first.
    let here = s.backend.session_client().is_some();
    match got {
        Gone::Yes => {
            forget_everything(s, viewer);
            s.signed_out(Some("Your account is deleted.".into()));
        }
        Gone::SignedOut if here => sign_in::ended(s),
        Gone::No => {
            (s.phone.door.leave_key, s.phone.door.lost) = (None, false);
            s.phone.door.leave_why = Some("That didn’t go through. Your account is still here. Try again.".into());
        }
        Gone::Unsure => {
            s.phone.door.lost = true;
            s.phone.door.leave_why = Some("We couldn’t tell if that went through. Try again.".into());
        }
        Gone::SignedOut => {}
    }
}

/// All this phone has of someone whose account is gone.
fn forget_everything(s: &mut State, viewer: Option<&str>) {
    let base = s.config.base.clone();
    sign_in::clear_here(s);
    (s.phone.door.leave_key, s.phone.door.lost, s.phone.door.leave_why) = (None, false, None);
    if let Some(v) = viewer {
        super::moves::forget(s, v);
        #[cfg(feature = "lineup")]
        super::lineup::forget(s, v);
        #[cfg(feature = "cash-out")]
        super::cash_out::forget(s, v);
    }
    // How the app looks is the phone's; the rest was theirs.
    crate::prefs::update(|p| *p = crate::prefs::Prefs { dark: p.dark, ..Default::default() });
    std::thread::spawn(move || {
        auth::forget(&base);
        crate::media::forget_all();
    });
}

/// These screens stopped at each of their states, for screenshots and the tests.
#[cfg(debug_assertions)]
pub fn scene(s: &mut State, what: &str) {
    let page = |p: &str| Some(format!("https://example.com/{p}"));
    let all =
        Options { apple: true, demo: true, delete_account: true, privacy_url: page("p"), terms_url: page("t"), support_url: page("s") };
    let who = |e: Option<&str>| Some(NotInvited { email: e.map(String::from), apple: e.is_some(), copied: false });
    let l = &mut s.phone.door;
    match what {
        "all" => l.options = all,
        "not-invited" => l.refused = who(None),
        "not-invited-named" => l.refused = who(Some("someone.with.a.long.name@example.com")),
        "not-invited-hidden" => l.refused = who(Some("abc123def4@privaterelay.appleid.com")),
        "demo" => l.demo_open = true,
        "demo-wrong" => {
            (l.demo_open, l.username) = (true, TextEdit::new("reviewer"));
            l.why = Some("That user name or password isn’t right.".into());
        }
        "going" => l.leaving = Leaving::Going,
        "failed" => l.leave_why = Some("That didn’t go through. Your account is still here. Try again.".into()),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
