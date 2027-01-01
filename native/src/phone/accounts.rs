//! Kalshi, ESPN and Sleeper, connected from the phone (docs/adr/0022; docs/design/iphone.md, "Setting up"): how each
//! stands, each way in and what comes back from it. The screens are in `view`. Kalshi and ESPN are signed in to on
//! their own pages, in a sheet; what comes back goes to the server once and isn't kept or logged here.

use std::fmt;
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

use super::ask::{self, PhoneAsk};
use super::connect::Closed;
use super::nav::{self, Page};
use crate::api::Error;
use crate::api::actions::{ActionError, Transport, new_key, post};
use crate::app::act::Notice;
use crate::app::{Auth, State};
use crate::auth::query_params;
use crate::backend::Request;
use crate::log;

#[cfg(debug_assertions)]
pub mod scenes;
pub mod view;

/// Where Kalshi's sheet comes back to.
const BACK: &str = "sportsline://native/kalshi";
/// A read that had no answer is tried again after this.
const AGAIN: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Kalshi,
    Espn,
    Sleeper,
}

impl Account {
    pub const ALL: [Account; 3] = [Account::Kalshi, Account::Espn, Account::Sleeper];

    pub fn name(self) -> &'static str {
        match self {
            Account::Kalshi => "Kalshi",
            Account::Espn => "ESPN",
            Account::Sleeper => "Sleeper",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Account::Kalshi => "kalshi",
            Account::Espn => "espn",
            Account::Sleeper => "sleeper",
        }
    }

    /// The tab it fills.
    pub fn scope(self) -> &'static str {
        if self == Account::Kalshi { "predictions" } else { "fantasy" }
    }
}

/// `ok`; `reconnect`, which only the Viewer can put right; `trouble`, which passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    #[default]
    Ok,
    Reconnect,
    /// (And anything a later server says.)
    #[serde(other)]
    Trouble,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub state: Standing,
    #[serde(default)]
    pub username: Option<String>,
    /// A key that can sell is kept too, for cash out.
    #[serde(default)]
    pub trade_key: bool,
    #[serde(default)]
    pub moves_enabled: bool,
    /// ESPN's: how the last look for leagues went. Not said by an older server.
    #[serde(default)]
    pub profile: Option<Profile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Read,
    /// ESPN has no Fantasy profile for that sign-in.
    None,
    /// ESPN didn't answer. (And anything a later server says.)
    #[serde(other)]
    Unread,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundLeague {
    pub id: String,
    pub provider: String,
    pub sport: String,
    pub name: String,
    pub team_name: Option<String>,
    pub enabled: bool,
}

/// `GET /connections`, and what every change answers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub kalshi: Option<Connection>,
    pub espn: Option<Connection>,
    pub sleeper: Option<Connection>,
    #[serde(default)]
    pub leagues: Vec<FoundLeague>,
    #[serde(default)]
    pub kalshi_ways: Vec<String>,
    /// A league can be added by its link.
    #[serde(default)]
    pub adds_leagues: bool,
    /// Signing in to ESPN again keeps its leagues, and can't lose them.
    #[serde(default)]
    pub reconnects: bool,
}

impl Connections {
    pub fn of(&self, a: Account) -> Option<&Connection> {
        match a {
            Account::Kalshi => self.kalshi.as_ref(),
            Account::Espn => self.espn.as_ref(),
            Account::Sleeper => self.sleeper.as_ref(),
        }
    }

    pub fn leagues_of(&self, a: Account) -> impl Iterator<Item = &FoundLeague> {
        self.leagues.iter().filter(move |l| l.provider == a.slug())
    }

    fn signs_in(&self) -> bool {
        self.kalshi_ways.iter().any(|w| w == "sign-in")
    }
}

/// Something that signs someone in: never printed.
#[derive(Clone, PartialEq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// One thing asked of the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    KalshiSignIn,
    KalshiFinish {
        code: Secret,
        state: Secret,
        iss: Option<String>,
    },
    KalshiKey,
    KalshiKeyFinish(String),
    Espn {
        swid: Secret,
        s2: Secret,
    },
    Sleeper(String),
    /// A league, by its link.
    AddLeague(Secret),
    Disconnect(Account),
}

impl Call {
    fn account(&self) -> Account {
        match self {
            Call::Espn { .. } => Account::Espn,
            Call::Sleeper(_) => Account::Sleeper,
            Call::AddLeague(link) if link.0.contains("sleeper.") => Account::Sleeper,
            Call::AddLeague(_) => Account::Espn,
            Call::Disconnect(a) => *a,
            _ => Account::Kalshi,
        }
    }

    pub fn send<T: Transport + ?Sized>(&self, t: &T, key: &str) -> Result<Value, ActionError> {
        let (path, body) = match self {
            Call::KalshiSignIn => ("kalshi/sign-in".to_string(), json!({})),
            Call::KalshiFinish { code, state, iss } => {
                let mut b = json!({ "code": code.0, "state": state.0 });
                if let Some(iss) = iss {
                    b["iss"] = json!(iss);
                }
                ("kalshi/sign-in/finish".into(), b)
            }
            Call::KalshiKey => ("kalshi/key".into(), json!({})),
            Call::KalshiKeyFinish(id) => ("kalshi/key/finish".into(), json!({ "keyId": id })),
            Call::Espn { swid, s2 } => ("espn".into(), json!({ "swid": swid.0, "espnS2": s2.0 })),
            Call::Sleeper(name) => ("sleeper".into(), json!({ "username": name })),
            Call::AddLeague(link) => ("leagues".into(), json!({ "url": link.0 })),
            Call::Disconnect(a) => (format!("{}/disconnect", a.slug()), json!({})),
        };
        post(t, &format!("/api/v1/connections/{path}"), key, &body).map(Option::unwrap_or_default)
    }

    /// The demo has everything connected, and nothing to connect it to.
    pub fn demo(&self) -> Result<Value, ActionError> {
        let message = "This is the demo. Sign in to connect your own.".to_string();
        Err(ActionError::Refused { status: 400, code: "demo".into(), message })
    }
}

/// The demo's own: Kalshi and ESPN, and the leagues its Fantasy has.
pub fn demo() -> Connections {
    let leagues = crate::demo::fantasy().map(|f| f.leagues).unwrap_or_default();
    Connections {
        kalshi: Some(Connection::default()),
        espn: Some(Connection::default()),
        sleeper: None,
        leagues: leagues
            .into_iter()
            .map(|l| FoundLeague {
                id: l.id,
                provider: l.provider,
                sport: l.sport,
                name: l.name,
                team_name: l.team_name,
                enabled: l.enabled,
            })
            .collect(),
        kalshi_ways: vec!["sign-in".into(), "key".into()],
        adds_leagues: false,
        reconnects: false,
    }
}

/// What's known of the Viewer's accounts.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Known {
    #[default]
    Not,
    /// This server is from before connecting here: it's done on the web.
    Web,
    Failed(String),
    Yes(Connections),
}

/// How far connecting the account on screen has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Start,
    /// Fetching the address of Kalshi's page.
    Opening,
    /// Their own page is up.
    Sheet,
    /// The server is trying it, and reading the account for the first time.
    Trying,
    /// Kalshi's other way: a key made on its site.
    Key,
    /// Just connected.
    Done,
    /// Asked whether they mean to disconnect.
    Leaving,
    Disconnecting,
}

#[derive(Default)]
pub struct Look {
    pub known: Known,
    asking: bool,
    asked: Option<Instant>,
    /// The account on screen, how far it's got, and what went wrong last.
    pub on: Option<Account>,
    pub step: Step,
    pub why: Option<String>,
    /// Another account goes in this one's place: its way in shows though it's connected.
    pub replacing: bool,
    /// Kalshi's sheet was closed or refused: its other way is offered.
    pub other_way: bool,
    /// Begin as soon as it's known how this server connects.
    begin: bool,
    /// Which try this is: an answer to an earlier one changes nothing on screen.
    turn: u64,
    pub username: TextEdit,
    pub key_id: TextEdit,
    /// Our public key, to paste into Kalshi, and whether it has been copied.
    pub public_key: Option<String>,
    pub copied: bool,
    pub link: Link,
}

/// A league being added by its link: on ESPN's and Sleeper's screens, and under Fantasy.
#[derive(Default)]
pub struct Link {
    pub url: TextEdit,
    /// Under Fantasy it's asked for first.
    pub open: bool,
    pub adding: bool,
    pub why: Option<String>,
}

impl Look {
    pub fn yes(&self) -> Option<&Connections> {
        if let Known::Yes(c) = &self.known { Some(c) } else { None }
    }

    pub fn look_again(&mut self) {
        if !self.asking {
            self.asked = None;
        }
    }

    /// Kalshi's sheet is up, or may be: its sign-in, or its page of keys.
    pub fn uses_sheet(&self) -> bool {
        matches!(self.step, Step::Sheet | Step::Key)
    }

    fn fresh(&mut self, on: Account) {
        self.turn += 1;
        (self.on, self.step, self.why) = (Some(on), Step::Start, None);
        (self.other_way, self.begin, self.copied, self.replacing) = (false, false, false, false);
        (self.username, self.key_id) = Default::default();
        // One on its way is still waited for.
        (self.link.url, self.link.why) = Default::default();
    }

    fn back_to(&mut self, step: Step, why: impl Into<Option<String>>) {
        (self.step, self.why) = (step, why.into());
    }
}

// ---------------------------------------------------------------- What the Viewer does

/// The account's own screen.
pub fn open(s: &mut State, a: Account, tx: &mut Tx) {
    s.phone.accounts.fresh(a);
    s.phone.accounts.look_again();
    nav::open(s, Page::Account(a), tx);
}

/// Its screen, and straight on to their sign-in.
pub fn connect(s: &mut State, a: Account, tx: &mut Tx) {
    open(s, a, tx);
    match s.phone.accounts.known {
        Known::Not | Known::Failed(_) => s.phone.accounts.begin = true,
        Known::Web => {}
        Known::Yes(_) => begin(s),
    }
}

/// The best way in to the account on screen.
pub fn begin(s: &mut State) {
    let l = &mut s.phone.accounts;
    (l.begin, l.why, l.turn) = (false, None, l.turn + 1);
    match l.on {
        Some(Account::Kalshi) if l.yes().is_some_and(|c| !c.signs_in()) => use_key(s),
        Some(Account::Kalshi) => {
            l.step = Step::Opening;
            call(s, Call::KalshiSignIn);
        }
        Some(Account::Espn) => {
            l.step = Step::Sheet;
            let turn = l.turn;
            sheet::espn(turn);
        }
        Some(Account::Sleeper) | None => l.step = Step::Start,
    }
}

pub fn use_key(s: &mut State) {
    let l = &mut s.phone.accounts;
    (l.turn, l.copied) = (l.turn + 1, false);
    l.back_to(Step::Key, None);
    call(s, Call::KalshiKey);
}

pub fn finish_key(s: &mut State) {
    let id = s.phone.accounts.key_id.text.trim().to_string();
    // What Kalshi shows beside it is easily taken for it.
    if id.contains("BEGIN") || id.len() > 60 {
        s.phone.accounts.why = Some("That’s the key itself. Copy the short Key ID Kalshi shows beside it.".into());
        return;
    }
    if id.is_empty() {
        s.phone.accounts.why = Some("Paste the Key ID Kalshi gave you.".into());
        return;
    }
    attempt(s, Call::KalshiKeyFinish(id));
}

pub fn finish_sleeper(s: &mut State) {
    let name = s.phone.accounts.username.text.trim().trim_start_matches('@').to_string();
    if name.is_empty() {
        s.phone.accounts.why = Some("Type your Sleeper username.".into());
        return;
    }
    attempt(s, Call::Sleeper(name));
}

pub fn add_league(s: &mut State) {
    let link = &mut s.phone.accounts.link;
    let url = link.url.text.trim().to_string();
    if link.adding {
        return;
    }
    if url.is_empty() {
        link.why = Some("Paste the league’s link first.".into());
        return;
    }
    (link.adding, link.why) = (true, None);
    call(s, Call::AddLeague(Secret(url)));
}

/// It's there, or why it isn't. Neither changes the account's own screen.
fn league_added(s: &mut State, c: &Call, r: Result<Value, ActionError>) {
    s.phone.accounts.link.adding = false;
    let now = r.map(|v| serde_json::from_value::<Connections>(v).ok());
    match now {
        Ok(Some(now)) => {
            let had = s.phone.accounts.yes().map(|c| c.leagues.clone()).unwrap_or_default();
            let new = now.leagues.iter().find(|l| had.iter().all(|h| h.id != l.id));
            let text = new.map_or("That league was here already. It’s on.".to_string(), |l| format!("{} is added.", l.name));
            s.notice = Some(Notice { text, scope: None });
            s.phone.accounts.link = Link::default();
            s.phone.accounts.known = Known::Yes(now);
            reload(s, c.account());
        }
        Ok(None) => read(s),
        Err(ActionError::Unauthorized) => s.fail(&ActionError::Unauthorized),
        Err(e) => {
            log::info("accounts", format!("league link refused: {}", kind(&e)));
            let lost = matches!(e, ActionError::Uncertain(_));
            s.phone.accounts.link.why =
                Some(if lost { "Couldn’t reach Sportsline. Check your connection and try again.".into() } else { e.user_message() });
            if lost {
                read(s);
            }
        }
    }
}

pub fn disconnect(s: &mut State) {
    let Some(a) = s.phone.accounts.on else { return };
    let l = &mut s.phone.accounts;
    l.turn += 1;
    l.back_to(Step::Disconnecting, None);
    call(s, Call::Disconnect(a));
}

/// Give up on what's under way, on this screen.
pub fn stop(s: &mut State) {
    sheet::close();
    let l = &mut s.phone.accounts;
    l.turn += 1;
    l.back_to(Step::Start, None);
}

/// ESPN's or Sleeper's screen in place of the other's, and on to its sign-in.
pub fn switch_to(s: &mut State, a: Account, tx: &mut Tx) {
    nav::back(s, tx);
    connect(s, a, tx);
}

/// The account signed in to has nothing in it: another in its place.
pub fn another(s: &mut State) {
    let Some(a) = s.phone.accounts.on else { return };
    s.phone.accounts.fresh(a);
    s.phone.accounts.replacing = true;
    if a != Account::Sleeper {
        begin(s);
    }
}

/// Sign in again to an account that's connected. It stands as it is unless the new sign-in is taken.
pub fn again(s: &mut State) {
    if let Some(a) = s.phone.accounts.on {
        s.phone.accounts.fresh(a);
        begin(s);
    }
}

fn attempt(s: &mut State, c: Call) {
    let l = &mut s.phone.accounts;
    l.turn += 1;
    l.back_to(Step::Trying, None);
    call(s, c);
}

fn call(s: &mut State, call: Call) {
    let turn = s.phone.accounts.turn;
    ask::ask(s, PhoneAsk::Account { key: new_key(), turn, call });
}

/// Read how they stand again.
pub fn read(s: &mut State) {
    let l = &mut s.phone.accounts;
    if l.asking {
        return;
    }
    (l.asking, l.asked) = (true, Some(Instant::now()));
    if matches!(l.known, Known::Failed(_)) {
        l.known = Known::Not;
    }
    ask::ask(s, PhoneAsk::Accounts);
}

// ---------------------------------------------------------------- Their own pages

/// Kalshi's sheet closed.
pub fn kalshi_closed(s: &mut State, turn: u64, how: Closed) {
    let l = &mut s.phone.accounts;
    if l.turn != turn || l.step != Step::Sheet {
        return;
    }
    l.other_way = true;
    match how {
        Closed::Url(url) => match came_back(&url) {
            Ok(c) => attempt(s, c),
            Err(why) => l.back_to(Step::Start, why.map(String::from)),
        },
        Closed::Cancelled => l.back_to(Step::Start, None),
        Closed::NoLink | Closed::Failed(_) => {
            log::warn("accounts", "Kalshi's sheet didn't open");
            l.back_to(Step::Start, "Kalshi’s page didn’t open. Try again.".to_string());
        }
    }
}

/// What Kalshi's page came back with. Its state is the server's to check: only the Viewer who began can finish.
fn came_back(url: &str) -> Result<Call, Option<&'static str>> {
    const ODD: Option<&str> = Some("Kalshi’s sign-in didn’t finish. Try again.");
    let url = url.split_once('#').map_or(url, |(before, _)| before);
    let query = url.strip_prefix(BACK).and_then(|r| r.strip_prefix('?')).ok_or(ODD)?;
    let one = |key: &str| {
        let mut all = query_params(query, key);
        match (all.next(), all.next()) {
            (Some(v), None) if !v.is_empty() => Some(v),
            _ => None,
        }
    };
    if let Some(e) = one("error") {
        return Err(if e == "access_denied" { Some("Kalshi needs your OK to let Sportsline see your positions.") } else { ODD });
    }
    let (code, state) = one("code").zip(one("state")).ok_or(ODD)?;
    Ok(Call::KalshiFinish { code: Secret(code), state: Secret(state), iss: one("iss") })
}

/// ESPN's page closed: with its sign-in, or without.
pub fn espn_closed(s: &mut State, turn: u64, got: Option<(Secret, Secret)>) {
    let l = &mut s.phone.accounts;
    if l.turn != turn || l.step != Step::Sheet {
        return;
    }
    match got {
        Some((swid, s2)) => attempt(s, Call::Espn { swid, s2 }),
        None => l.back_to(Step::Start, None),
    }
}

/// Kalshi's page for making a key, in the same kind of sheet: closing it is how they come back.
pub fn open_key_page(s: &mut State) {
    sheet::key_page(s.phone.accounts.turn);
}

#[cfg(target_os = "ios")]
mod sheet {
    use std::cell::Cell;
    use std::ffi::{CStr, c_char};

    use super::super::auth_sheet;
    use super::super::connect::Way;
    use super::{Secret, espn_closed, kalshi_closed};
    use crate::backend::on_ui;

    unsafe extern "C" {
        fn sportsline_espn_open(done: extern "C" fn(*const c_char, *const c_char));
        fn sportsline_espn_close();
    }

    thread_local! {
        static TURN: Cell<u64> = const { Cell::new(0) };
    }

    extern "C" fn done(swid: *const c_char, s2: *const c_char) {
        // SAFETY: null, or C strings that live until this returns.
        let read = |p: *const c_char| (!p.is_null()).then(|| Secret(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()));
        let (got, turn) = (read(swid).zip(read(s2)), TURN.get());
        on_ui(move |s, tx| {
            espn_closed(s, turn, got);
            tx.animated();
        });
    }

    pub fn espn(turn: u64) {
        TURN.set(turn);
        // SAFETY: on the main thread; it answers once, there.
        unsafe { sportsline_espn_open(done) }
    }

    pub fn kalshi(turn: u64, url: &str) -> Result<(), String> {
        auth_sheet::open(url, Way::Scheme, move |how| on_ui(move |s, _| kalshi_closed(s, turn, how)))
    }

    pub fn key_page(_turn: u64) {
        if let Err(e) = auth_sheet::open(super::KEY_PAGE, Way::Scheme, |_| on_ui(|_, tx| tx.animated())) {
            crate::log::warn("accounts", format!("Kalshi's key page: {e}"));
        }
    }

    pub fn close() {
        // SAFETY: on the main thread; nothing happens when it isn't up.
        unsafe { sportsline_espn_close() }
    }
}

/// On a Mac (screenshots, tests) nothing opens: it waits.
#[cfg(not(target_os = "ios"))]
mod sheet {
    pub fn espn(_: u64) {}
    pub fn kalshi(_: u64, _: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn key_page(_: u64) {}
    pub fn close() {}
}

/// Kalshi's settings, which has its keys.
pub const KEY_PAGE: &str = "https://kalshi.com/account/profile";

/// Kalshi's own sign-in, and nowhere else's; a development build also takes a stand-in on this Mac.
fn kalshis(url: &str) -> bool {
    ask::on_kalshi(url) || (cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:"))
}

// ---------------------------------------------------------------- Answers

pub fn were_read(s: &mut State, r: Result<Connections, Error>) {
    s.phone.accounts.asking = false;
    match r {
        Ok(c) => know(s, c),
        Err(Error::Api { status: 404 | 405, .. }) => s.phone.accounts.known = Known::Web,
        Err(e) if e.is_unauthorized() => s.signed_out(Some(e.user_message())),
        Err(e) => {
            // What was known holds until there's an answer.
            if s.phone.accounts.yes().is_none() {
                s.phone.accounts.known = Known::Failed(e.user_message());
            }
        }
    }
    if s.phone.accounts.begin && s.phone.accounts.step == Step::Start && s.phone.accounts.yes().is_some() {
        begin(s);
    }
}

pub fn answered(s: &mut State, turn: u64, c: Call, r: Result<Value, ActionError>) {
    if matches!(c, Call::AddLeague(_)) {
        return league_added(s, &c, r);
    }
    let a = c.account();
    let here = s.phone.accounts.turn == turn;
    let value = match r {
        Ok(v) => v,
        Err(ActionError::Unauthorized) => return s.fail(&ActionError::Unauthorized),
        Err(e) => return refused(s, here, &c, &e),
    };
    match &c {
        Call::KalshiSignIn => {
            if !here || s.phone.accounts.step != Step::Opening {
                return;
            }
            let url = value["url"].as_str().filter(|u| kalshis(u)).ok_or("not Kalshi's address".to_string());
            let l = &mut s.phone.accounts;
            match url.and_then(|u| sheet::kalshi(turn, u)) {
                Ok(()) => l.step = Step::Sheet,
                Err(e) => {
                    log::warn("accounts", format!("Kalshi's sheet: {e}"));
                    l.other_way = true;
                    l.back_to(Step::Start, "Kalshi’s page didn’t open. Try again.".to_string());
                }
            }
        }
        Call::KalshiKey => {
            if here {
                s.phone.accounts.public_key = value["publicKey"].as_str().map(String::from);
            }
        }
        _ => {
            let Ok(now) = serde_json::from_value::<Connections>(value) else {
                read(s);
                return;
            };
            let gone = matches!(c, Call::Disconnect(_));
            if here {
                s.phone.accounts.fresh(a);
                s.phone.accounts.step = if gone { Step::Start } else { Step::Done };
            } else {
                let text = if gone { format!("{} is disconnected.", a.name()) } else { format!("{} is connected.", a.name()) };
                s.notice = Some(Notice { text, scope: None });
            }
            s.phone.accounts.known = Known::Yes(now);
            reload(s, a);
        }
    }
}

fn refused(s: &mut State, here: bool, c: &Call, e: &ActionError) {
    log::info("accounts", format!("{} refused: {}", c.account().name(), kind(e)));
    // A lost answer may still have gone through: how they stand says so.
    let lost = matches!(e, ActionError::Uncertain(_));
    if lost {
        read(s);
    }
    if !here {
        return;
    }
    let l = &mut s.phone.accounts;
    let why = if lost { "Couldn’t reach Sportsline. Check your connection and try again.".to_string() } else { e.user_message() };
    match (c, e) {
        // Kalshi let them in and wouldn't show anything: only a key will do.
        (Call::KalshiFinish { .. }, ActionError::Refused { status: 410, .. }) => {
            use_key(s);
            s.phone.accounts.why = Some(why);
        }
        (Call::KalshiSignIn, ActionError::Refused { status: 404, .. }) => use_key(s),
        (Call::KalshiSignIn | Call::KalshiFinish { .. }, _) => {
            l.other_way = true;
            l.back_to(Step::Start, why);
        }
        // The key they made against can't be used any more: a new one, from the top.
        (Call::KalshiKeyFinish(_), ActionError::Refused { status: 410, .. }) => {
            l.key_id = TextEdit::default();
            l.public_key = None;
            use_key(s);
            s.phone.accounts.why = Some(why);
        }
        (Call::KalshiKey | Call::KalshiKeyFinish(_), _) => l.back_to(Step::Key, why),
        _ => l.back_to(Step::Start, why),
    }
}

/// What to log of it: a service's words can have the account's in them.
fn kind(e: &ActionError) -> String {
    match e {
        ActionError::Refused { status, code, .. } => format!("{status} {code}"),
        ActionError::Uncertain(_) => "no answer".into(),
        ActionError::RateLimited { .. } => "too many".into(),
        _ => "refused".into(),
    }
}

/// How they stand, just read. What was connected or let go somewhere else shows here too.
fn know(s: &mut State, now: Connections) {
    let was = s.phone.accounts.yes().cloned();
    let (kalshi, fantasy) = (now.kalshi.is_some(), now.espn.is_some() || now.sleeper.is_some());
    s.phone.accounts.known = Known::Yes(now);
    let waiting = |what: &str| s.setup.as_deref() == Some(what);
    let changed = |is: bool, before: Option<bool>, tab: &str, linked: Option<bool>| {
        before.is_some_and(|b| b != is) || (is && waiting(tab)) || linked.is_some_and(|l| l != is)
    };
    let before = was.as_ref();
    let k = changed(kalshi, before.map(|c| c.kalshi.is_some()), "predictions", s.preds.ready().map(|(p, _)| p.linked));
    let f = changed(fantasy, before.map(|c| c.espn.is_some() || c.sleeper.is_some()), "fantasy", s.fantasy.ready().map(|f| f.linked));
    if k {
        reload(s, Account::Kalshi);
    }
    if f {
        reload(s, Account::Espn);
    }
}

/// Its tab, and what rides on every other, are read again.
fn reload(s: &mut State, a: Account) {
    if s.is_demo() {
        return;
    }
    if a == Account::Kalshi {
        s.load_predictions();
        s.load_sharp();
    } else {
        s.load_fantasy();
    }
    s.request(Request::Scopes);
    s.refresh_timeline();
}

// ---------------------------------------------------------------- The clock's part

/// Something is on screen that says how the accounts stand.
fn wanted(s: &State) -> bool {
    match s.phone.nav.top() {
        Page::Account(_) | Page::Settings => true,
        Page::Predictions => s.preds.ready().is_some_and(|(p, _)| !p.linked || ailing(s, Account::Kalshi)),
        Page::Fantasy => s.fantasy.ready().is_some(),
        Page::Home => {
            matches!(s.setup.as_deref(), Some("predictions" | "fantasy"))
                || (s.scope == "predictions" && ailing(s, Account::Kalshi))
                || (s.scope == "fantasy" && (ailing(s, Account::Espn) || ailing(s, Account::Sleeper)))
        }
        _ => false,
    }
}

/// Its last read failed, by what its tab was told: whether it's the Viewer's to put right isn't said there.
fn ailing(s: &State, a: Account) -> bool {
    match a {
        Account::Kalshi => s.preds.ready().and_then(|(p, _)| p.connection.as_ref()).is_some_and(|c| c.status == "error"),
        Account::Espn => s.fantasy.ready().and_then(|f| f.espn.as_ref()).is_some_and(|c| c.status == "error"),
        Account::Sleeper => s.fantasy.ready().and_then(|f| f.sleeper.as_ref()).is_some_and(|c| c.status == "error"),
    }
}

/// The accounts of `scope`'s tab that only the Viewer can put right.
pub fn lapsed(s: &State, scope: &str) -> Vec<Account> {
    let Some(c) = s.phone.accounts.yes() else { return vec![] };
    let over = |a: &Account| a.scope() == scope && ailing(s, *a) && c.of(*a).is_some_and(|c| c.state == Standing::Reconnect);
    Account::ALL.into_iter().filter(over).collect()
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        // A sheet isn't left over someone else's sign-in, nor anything they typed.
        if s.phone.accounts.on.is_some() || s.phone.accounts.known != Known::Not {
            sheet::close();
            s.phone.accounts = Look { turn: s.phone.accounts.turn + 1, ..Look::default() };
        }
        return false;
    }
    if s.query.is_none() || !wanted(s) || s.phone.accounts.asking {
        return false;
    }
    let l = &s.phone.accounts;
    if let Some(at) = l.asked {
        let failed = matches!(l.known, Known::Failed(_) | Known::Not);
        let since = at.elapsed();
        if !failed || since < AGAIN {
            if failed {
                tx.wake_after(AGAIN - since);
            }
            return false;
        }
    }
    read(s);
    true
}

/// "See your Predictions": the tab it fills.
pub fn finish(s: &mut State, a: Account, tx: &mut Tx) {
    super::pick_tab(s, a.scope(), tx);
}

/// A league found, on or off: kept with the rest of the Viewer's leagues.
pub fn switch_league(s: &mut State, id: &str, on: bool) {
    if let Known::Yes(c) = &mut s.phone.accounts.known
        && let Some(l) = c.leagues.iter_mut().find(|l| l.id == id)
    {
        l.enabled = on;
    }
    ask::set_league(s, id, Some(on), None);
}

#[cfg(test)]
mod tests;
