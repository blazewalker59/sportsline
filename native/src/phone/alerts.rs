//! Alerts on this iPhone: sent by the server through Apple, so they come with the app closed
//! (docs/design/iphone.md, "Alerts"). Nothing is asked of the system until the Viewer turns them on. Once they are, the
//! phone registers at every launch, as Apple advises, and the server's record is kept to what iOS allows (`agree`).

use std::time::{Duration, Instant};

use rune::{El, Tx, col, el, row, text};
use rune_notify::Permission;
use serde::Deserialize;

use super::ask::{PhoneAsk, ask};
use super::kalshi::choice;
use super::nav::{self, Page};
use super::{Frame, TOUCH};
use crate::api::Error;
use crate::api::actions::{ActionError, new_key};
use crate::api::alerts::{AlertLevels, Choice, FANTASY, FOLLOWING, PREDICTIONS};
use crate::app::act::Notice;
use crate::app::{Load, State};
use crate::log;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// Apple's service this build's push token is for (its `aps-environment`).
pub const ENVIRONMENT: &str = if cfg!(debug_assertions) { "sandbox" } else { "production" };
/// iOS says nothing when it can't reach Apple for a token.
const TOKEN_WITHIN: Duration = Duration::from_secs(20);

/// Apple's address for this phone, in hex. Never logged.
#[derive(Clone, PartialEq)]
pub struct Token(pub String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// `GET /alerts/phone`: whether the server can send here, and has this phone's token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PhoneAlerts {
    pub available: bool,
    pub on: bool,
}

#[derive(Default)]
pub struct Look {
    /// Whose this was read for.
    viewer: Option<String>,
    /// They turned Alerts on, on this phone.
    pub wanted: bool,
    pub system: Option<Permission>,
    pub server: Option<PhoneAlerts>,
    /// Being turned on (true) or off, and since when.
    turning: Option<(bool, Instant)>,
    /// Asked iOS for a token, since launch or since it was last no use.
    registered: bool,
    /// The token, or its removal, is on its way.
    sending: bool,
    /// How many of those there have been, and how many when `server` was last asked for: an answer from
    /// before one says nothing of after it.
    sends: u32,
    asked_at: u32,
    /// A tapped Alert's address, until there's something to open it on.
    tapped: Option<String>,
}

impl Look {
    pub fn on(&self) -> bool {
        match self.turning {
            Some((to, _)) => to,
            None => self.wanted && self.system.is_some_and(Permission::is_allowed) && self.server.is_some_and(|s| s.on),
        }
    }

    /// Whether they're wanted, and what iOS says, once it's known who's asking.
    /// Last, whether the server has this phone for them.
    pub fn chosen(&self) -> Option<(bool, Option<Permission>, bool)> {
        self.viewer.as_ref().map(|_| (self.wanted, self.system, self.server.is_some_and(|s| s.on)))
    }

    /// Nothing is shown of Alerts a server can't send; offline, what this phone last knew.
    fn shown(&self) -> bool {
        self.server.map_or(self.wanted, |s| s.available)
    }
}

// ---------------------------------------------------------------- The system

/// Before the app runs: a tap that opened it is kept until `install`.
pub fn prepare() {
    rune_notify::prepare();
}

/// Alerts tapped, from now and since launch.
pub fn install() {
    rune_notify::on_click(|click| {
        let Some(url) = click.get("url").map(String::from) else { return };
        crate::backend::on_ui(move |s, tx| tapped(s, &url, tx));
    });
}

/// It's opened once there's something to open it on.
pub fn tapped(s: &mut State, url: &str, tx: &mut Tx) {
    s.phone.alerts.tapped = Some(url.into());
    tx.animated();
}

fn read_permission(s: &State) {
    if s.is_demo() {
        return;
    }
    rune_notify::permission(|p| crate::backend::on_ui(move |s, _| s.phone.alerts.system = Some(p)));
}

/// Stop them here at once, whether or not the server hears of it.
fn unregister() {
    #[cfg(target_os = "ios")]
    if objc2::MainThreadMarker::new().is_some() {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        // SAFETY: on the main thread; both are UIKit's own, and take and return what's written here.
        unsafe {
            let app: Option<Retained<AnyObject>> = msg_send![class!(UIApplication), sharedApplication];
            if let Some(app) = app {
                let _: () = msg_send![&*app, unregisterForRemoteNotifications];
            }
        }
    }
}

/// iOS answered `register_remote_notifications`.
pub fn on_token(s: &mut State, r: Result<Vec<u8>, String>, _: &mut Tx) {
    if !s.phone.alerts.wanted {
        return;
    }
    match r {
        Ok(t) => {
            let token = Token(t.iter().map(|b| format!("{b:02x}")).collect());
            sending(s);
            ask(s, PhoneAsk::AlertsOn { key: new_key(), token });
        }
        Err(e) => {
            log::warn("alerts", format!("no push token: {e}"));
            gave_up(s);
        }
    }
}

// ---------------------------------------------------------------- On and off

fn turn(s: &mut State, tx: &mut Tx) {
    if s.phone.alerts.turning.is_some() {
        return;
    }
    tx.haptic(rune::Haptic::Selection);
    if s.phone.alerts.on() {
        return turn_off(s);
    }
    s.phone.alerts.turning = Some((true, Instant::now()));
    if s.is_demo() {
        return answered(s, Permission::Allowed, tx);
    }
    // iOS asks the first time, and after that only says what was chosen.
    let options = rune_notify::PermissionOptions::new().sound(true);
    rune_notify::request_permission_with_options(options, |p| crate::backend::on_ui(move |s, tx| answered(s, p, tx)));
}

/// What the Viewer told iOS.
pub fn answered(s: &mut State, p: Permission, tx: &mut Tx) {
    s.phone.alerts.system = Some(p);
    if !p.is_allowed() {
        s.phone.alerts.turning = None;
        return;
    }
    // The question may have been up for longer than a token is given.
    s.phone.alerts.turning = Some((true, Instant::now()));
    want(s, true);
    register(s, tx);
}

fn register(s: &mut State, tx: &mut Tx) {
    s.phone.alerts.registered = true;
    if s.is_demo() {
        return on_token(s, Ok(vec![0xab; 32]), tx);
    }
    tx.register_remote_notifications();
    tx.wake_after(TOKEN_WITHIN);
}

fn want(s: &mut State, on: bool) {
    s.phone.alerts.wanted = on;
    let who = s.phone.alerts.viewer.clone().filter(|_| on);
    crate::prefs::update(|p| p.alerts_on = who);
}

fn turn_off(s: &mut State) {
    s.phone.alerts.turning = Some((false, Instant::now()));
    want(s, false);
    // One on its way is taken back when it's answered.
    if !s.phone.alerts.sending {
        remove(s);
    }
}

fn sending(s: &mut State) {
    s.phone.alerts.sending = true;
    s.phone.alerts.sends += 1;
}

fn ask_server(s: &mut State) {
    s.phone.alerts.asked_at = s.phone.alerts.sends;
    ask(s, PhoneAsk::Alerts);
}

/// The server's record of this phone follows what iOS allows and the Viewer wants, whichever changed: one that
/// can't show Alerts mustn't stand in for a browser that can.
fn agree(s: &mut State, tx: &mut Tx) {
    let a = &s.phone.alerts;
    if a.sending {
        return;
    }
    let (Some(system), Some(server)) = (a.system, a.server) else { return };
    let refused = matches!(system, Permission::Denied | Permission::NotDetermined);
    if server.on && (!a.wanted || refused) {
        remove(s);
    } else if a.wanted && !a.registered && system.is_allowed() && server.available {
        register(s, tx);
    }
}

fn remove(s: &mut State) {
    sending(s);
    ask(s, PhoneAsk::AlertsOff { key: new_key() });
}

/// Turning them on came to nothing. Still wanted: the next launch, or a tap, tries again.
fn gave_up(s: &mut State) {
    if matches!(s.phone.alerts.turning.take(), Some((true, _))) {
        s.notice = Some(Notice { text: "Couldn’t turn on Alerts. Try again.".into(), scope: None });
    }
}

pub fn read(s: &mut State, r: Result<PhoneAlerts, Error>) -> bool {
    let a = &s.phone.alerts;
    if a.sending {
        return false; // its own answer says
    }
    if a.sends != a.asked_at {
        ask_server(s);
        return false;
    }
    let was = a.server;
    match r {
        Ok(p) => s.phone.alerts.server = Some(p),
        // A server from before them.
        Err(Error::Api { status: 404, .. }) => s.phone.alerts.server = Some(PhoneAlerts::default()),
        Err(e) => log::info("alerts", format!("couldn't read: {e}")),
    }
    let a = &mut s.phone.alerts;
    if a.server.is_some_and(|p| !p.on) {
        a.registered = false; // it dropped this phone, or never heard: `agree` registers again
    }
    was != a.server
}

pub fn turned_on(s: &mut State, r: Result<PhoneAlerts, ActionError>) {
    s.phone.alerts.sending = false;
    if !s.phone.alerts.wanted {
        // Turned off meanwhile.
        return remove(s);
    }
    match r {
        Ok(p) => {
            s.phone.alerts.server = Some(p);
            if p.on { s.phone.alerts.turning = None } else { gave_up(s) }
        }
        Err(e @ ActionError::Unauthorized) => {
            s.phone.alerts.turning = None;
            s.fail(&e);
        }
        Err(e) => {
            log::info("alerts", format!("not on: {e:?}"));
            if let Some(p) = &mut s.phone.alerts.server {
                p.on = false;
            }
            gave_up(s);
        }
    }
}

pub fn turned_off(s: &mut State, r: Result<(), ActionError>) {
    let a = &mut s.phone.alerts;
    (a.sending, a.turning) = (false, None);
    a.registered = false;
    match r {
        Ok(()) => {
            if let Some(p) = &mut a.server {
                p.on = false;
            }
        }
        Err(e) => {
            // The server may still send: iOS drops them, and it's told when the app is next opened (`agree`).
            log::info("alerts", format!("not off: {e:?}"));
            unregister();
            if let Some(p) = &mut a.server {
                p.on = false;
            }
            if e == ActionError::Unauthorized {
                s.fail(&e);
            }
        }
    }
}

/// The server forgets this phone as its token ends; this is for when it can't be reached.
pub fn signed_out(s: &mut State) {
    if s.phone.alerts.wanted && !s.is_demo() {
        unregister();
    }
    // A tap that signed-out Viewer's Alert made opens nothing of the next one's.
    s.phone.alerts = Look::default();
}

pub fn on_visibility(s: &mut State, visible: bool) {
    // It may have been changed in Settings, and the server may not have heard the last of it.
    if visible && s.phone.alerts.viewer.is_some() {
        read_permission(s);
        ask_server(s);
    }
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if s.query.is_none() {
        return false;
    }
    let mut changed = false;
    if s.phone.moves.viewer.is_some() && s.phone.alerts.viewer != s.phone.moves.viewer {
        let viewer = s.phone.moves.viewer.clone();
        let tapped = s.phone.alerts.tapped.take();
        let wanted = viewer.is_some() && crate::prefs::load().alerts_on == viewer;
        s.phone.alerts = Look { viewer, wanted, tapped, ..Look::default() };
        read_permission(s);
        ask_server(s);
        changed = true;
    }
    agree(s, tx);
    if let Some((true, since)) = s.phone.alerts.turning
        && s.phone.alerts.registered
        && !s.phone.alerts.sending
    {
        match TOKEN_WITHIN.checked_sub(since.elapsed()) {
            Some(left) if !left.is_zero() => tx.wake_after(left),
            _ => {
                gave_up(s);
                changed = true;
            }
        }
    }
    if *s.phone.nav.top() == Page::Settings && s.phone.alerts.shown() {
        changed |= matches!(s.more.alerts, Load::Idle);
        if matches!(s.more.alerts, Load::Idle) {
            s.load_alerts();
        }
        // Their levels show once they're linked.
        if matches!(s.preds, Load::Idle) {
            s.load_predictions();
        }
        if matches!(s.fantasy, Load::Idle) {
            s.load_fantasy();
        }
    }
    if let Some(url) = s.phone.alerts.tapped.take() {
        go(s, &url, tx);
        changed = true;
    }
    changed
}

// ---------------------------------------------------------------- What a tap opens

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub path: String,
    pub game: Option<String>,
    pub play: Option<String>,
    pub prediction: Option<String>,
    pub matchup: Option<String>,
    /// A Starter is out: the day or week Quick lineup is wanted for.
    pub lineup: Option<String>,
}

fn decode(v: &str) -> Option<String> {
    let mut out = vec![];
    let mut b = v.bytes();
    while let Some(c) = b.next() {
        out.push(match c {
            b'%' => (b.next()? as char).to_digit(16)? as u8 * 16 + (b.next()? as char).to_digit(16)? as u8,
            b'+' => b' ',
            c => c,
        });
    }
    // An id goes into an address of ours: nothing that could make it another one.
    String::from_utf8(out)
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= 300 && !v.contains(['/', '?', '#', '\\']) && !v.chars().any(char::is_control))
}

/// A path on sportsline.dev, by name; what it doesn't know is left out.
pub fn target(url: &str) -> Target {
    if !url.starts_with('/') || url.starts_with("//") {
        return Target::default();
    }
    let url = url.split('#').next().unwrap_or(url);
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut t = Target { path: path.into(), ..Target::default() };
    for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
        let at = match k {
            "game" => &mut t.game,
            "play" => &mut t.play,
            "prediction" => &mut t.prediction,
            "matchup" => &mut t.matchup,
            "lineup" => &mut t.lineup,
            _ => continue,
        };
        *at = decode(v);
    }
    t
}

fn go(s: &mut State, url: &str, tx: &mut Tx) {
    let t = target(url);
    // Whatever was up was for what they were doing before.
    s.phone.account = false;
    s.phone.following.picker = None;
    #[cfg(feature = "cash-out")]
    super::cash_out::close(s);
    if t.path == "/agents" {
        // Only the web approves an Agent's trade.
        let url = format!("{}/agents", s.config.base);
        if let Err(e) = tx.open_url(&url) {
            log::warn("alerts", format!("couldn't open {url}: {e:?}"));
        }
        return;
    }
    nav::home(s, tx);
    if let Some(id) = t.matchup {
        nav::open(s, Page::Fantasy, tx);
        if s.fantasy.ready().is_none_or(|f| f.leagues.iter().any(|l| l.id == id)) {
            nav::open(s, Page::League(id.clone()), tx);
            #[cfg(feature = "lineup")]
            if let Some(period) = t.lineup {
                super::lineup::guard::go(s, &id, period.parse().ok(), tx);
            }
        }
    } else if let Some(id) = t.prediction {
        nav::open(s, Page::Prediction(id), tx);
    } else if t.path == "/predictions" {
        nav::open(s, Page::Predictions, tx);
    } else if let Some(id) = t.game {
        nav::open(s, Page::Game(id), tx);
    }
    if let Some(id) = t.play {
        nav::open(s, Page::Play(id), tx);
    }
}

// ---------------------------------------------------------------- Settings

pub fn settings(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let a = &s.phone.alerts;
    if !a.shown() {
        return None;
    }
    let mut c = col()
        .key("alerts")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(device(s, k))
        .children(super::card::setting(s, k))
        .children(super::card::show(s, None, k));
    c = match &s.more.alerts {
        Load::Ready(l) => c.child(levels(s, *l, k).opacity(if a.on() { 1.0 } else { 0.6 })),
        Load::Failed(why) => c.child(nav::trouble("alerts-error", "Couldn’t load your Alert levels.", why, State::load_alerts, k)),
        _ => c.child(nav::waiting("your Alert levels", &[240.0], k)),
    };
    Some(c)
}

fn device(s: &State, k: Sig) -> El {
    let a = &s.phone.alerts;
    if a.system == Some(Permission::Denied) {
        // Allowed there, they're on when the app is back.
        let open = open_settings("alerts-open-settings", k, |s| want(s, true));
        return line("alerts-device", "Notifications are off for Sportsline", open, k);
    }
    let name = "Alerts on this iPhone";
    line("alerts-device", name, toggle("alerts-switch", name, a.on(), a.turning.is_some(), k).on_press(turn), k)
}

/// A setting of this iPhone's: its name and one control.
pub fn line(key: &'static str, name: &str, control: El, k: Sig) -> El {
    let name = wrapping(name).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0);
    let body = row().w_full().min_w(0.0).min_h(60.0).pl(16.0).pr(12.0).gap(12.0).center_y().child(name).child(control);
    panel(k).key(key).w_full().min_w(0.0).child(body)
}

pub fn open_settings(key: &'static str, k: Sig, first: fn(&mut State)) -> El {
    nav::small_key(key, "Open Settings", k).on_press(move |s: &mut State| {
        first(s);
        if let Err(e) = rune_notify::open_settings() {
            log::warn("alerts", format!("couldn't open Settings: {e:?}"));
        }
    })
}

/// Every switch's: ink with the knob over when it's on; off, a track and a knob that still show on the panel.
pub fn switch_cap(on: bool, k: Sig) -> El {
    let (track, edge) = if on { (k.fg, k.fg) } else { (k.glass.map_or(k.well, |g| g.cell), k.muted.alpha(0.6)) };
    let knob = el().size(26.0, 26.0).radius(13.0).fill(if on { k.bg } else { k.muted });
    let body = row().w(52.0).h(32.0).px(2.0).center_y().radius(16.0).border(1.0, edge).fill(track);
    if on { body.child(el().grow(1.0)).child(knob) } else { body.child(knob) }
}

pub fn toggle(key: &'static str, name: &'static str, on: bool, busy: bool, k: Sig) -> El {
    let body = switch_cap(on, k);
    el().key(key)
        .role("switch")
        .label(name)
        .checked(on)
        .focusable(true)
        .size(60.0, TOUCH)
        .center()
        .opacity(if busy { 0.6 } else { 1.0 })
        .child(body)
}

fn levels(s: &State, l: AlertLevels, k: Sig) -> El {
    // Predictions and Fantasy only once they're linked, as the web.
    let kalshi = s.preds.ready().is_some_and(|(p, _)| p.linked);
    let fantasy = s.fantasy.ready().is_some_and(|f| f.linked);
    let mut c = panel(k).key("alert-levels").w_full().min_w(0.0).px(12.0).py(14.0).gap(14.0);
    c = c.child(level("alerts-following", "Following", &FOLLOWING, l.following, |s, v| set(s, |l| l.following = v), k));
    if kalshi {
        c = c.child(level("alerts-predictions", "Predictions", &PREDICTIONS, l.predictions, |s, v| set(s, |l| l.predictions = v), k));
    }
    if fantasy {
        c = c.child(level("alerts-fantasy", "Fantasy", &FANTASY, l.fantasy, |s, v| set(s, |l| l.fantasy = v), k));
    }
    c
}

fn level<T: Copy + PartialEq + 'static>(
    key: &'static str,
    name: &'static str,
    of: &'static [Choice<T>; 3],
    value: T,
    pick: fn(&mut State, T),
    k: Sig,
) -> El {
    let opts: Vec<(T, &str)> = of.iter().map(|c| (c.value, c.short)).collect();
    let title = text(name).font(TEXT_SM_SEMI).color(k.fg);
    col().w_full().min_w(0.0).gap(6.0).child(row().px(4.0).child(title)).child(choice(key, name, &opts, value, pick, k))
}

fn set(s: &mut State, f: impl FnOnce(&mut AlertLevels)) {
    if let Some(mut l) = s.more.alerts.ready().copied() {
        f(&mut l);
        s.set_alerts(l);
    }
}
