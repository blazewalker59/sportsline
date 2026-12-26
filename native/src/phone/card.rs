//! The live card's place in the app: whether the Viewer wants it, and what a tap on it opens. Everything else is
//! ios/Bridge's, which iOS also runs with no window (docs/design/iphone.md, "The live card").

use rune::{El, Tx, col};
use rune_notify::Permission;

use super::alerts;
use super::nav::{self, Page};
use crate::api::GameSummary;
use crate::app::{Auth, State};
use crate::timeline::is_live;
use crate::ui::signal::*;
use crate::ui::theme::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Want {
    #[default]
    Nothing,
    Off,
    On,
}

#[derive(Default)]
pub struct Look {
    /// The server has cards, once it has said.
    pub available: Option<bool>,
    /// iOS's own switch for them.
    pub allowed: bool,
    /// Switched off here. On is what everyone with Alerts starts with.
    pub off: bool,
    /// What the bridge was last told, and whether the server had this phone for Alerts then: it takes no card without.
    told: Option<(Want, bool)>,
    /// One is on the Lock Screen now.
    pub up: bool,
    /// Live Games the server would put on one if asked, with "*" for any. None: it can't be asked.
    pub can_show: Option<Vec<String>>,
    pub showing: bool,
    /// Why the last ask came to nothing.
    pub failed: Option<&'static str>,
    /// The screen the server was last asked for: a Game's, live or not, or Settings.
    looked: Option<(Page, bool)>,
}

/// Alerts come first: without them there's no card.
pub fn want(alerts: bool, system: Option<Permission>, off: bool) -> Want {
    match (alerts && system != Some(Permission::Denied), off) {
        (false, _) => Want::Nothing,
        (true, true) => Want::Off,
        (true, false) => Want::On,
    }
}

// ---------------------------------------------------------------- The bridge

#[cfg(target_os = "ios")]
mod bridge {
    use std::ffi::{CStr, CString};

    unsafe extern "C" {
        fn sportsline_card_start(base: *const i8, service: *const i8, want: i32, say: extern "C" fn(i32, i32, i32, *const i8));
        fn sportsline_card_show(game: *const i8, done: extern "C" fn(i32));
        fn sportsline_card_set(want: i32);
        fn sportsline_card_look();
        fn sportsline_card_signed_out();
    }

    extern "C" fn say(available: i32, allowed: i32, up: i32, can_show: *const i8) {
        // SAFETY: null, or a C string that lives until this returns.
        let ids = (!can_show.is_null()).then(|| unsafe { CStr::from_ptr(can_show) }.to_string_lossy().into_owned());
        let ids = ids.map(|t| t.split(',').filter(|i| !i.is_empty()).map(String::from).collect());
        crate::backend::on_ui(move |s, tx| {
            let c = &mut s.phone.card;
            (c.allowed, c.up, c.can_show) = (allowed == 1, up == 1, ids);
            c.available = (available >= 0).then_some(available == 1).or(c.available);
            tx.animated();
        });
    }

    extern "C" fn done(how: i32) {
        crate::backend::on_ui(move |s, tx| super::shown(s, how, tx));
    }
    pub fn show(game: Option<&str>) {
        let game = game.and_then(|g| CString::new(g).ok());
        // SAFETY: copied before it returns, and `done` lives as long as the app.
        unsafe { sportsline_card_show(game.as_ref().map_or(std::ptr::null(), |g| g.as_ptr()), done) }
    }

    pub fn start(base: &str, service: &str, want: super::Want) {
        let (Ok(base), Ok(service)) = (CString::new(base), CString::new(service)) else { return };
        // SAFETY: both are copied before it returns, and `say` lives as long as the app.
        unsafe { sportsline_card_start(base.as_ptr(), service.as_ptr(), want as i32, say) }
    }
    // SAFETY (all three): they take a number or nothing, from any thread, and only start a task.
    pub fn set(want: super::Want) {
        unsafe { sportsline_card_set(want as i32) }
    }
    pub fn look() {
        unsafe { sportsline_card_look() }
    }
    pub fn signed_out() {
        unsafe { sportsline_card_signed_out() }
    }
}

#[cfg(not(target_os = "ios"))]
mod bridge {
    pub fn start(_: &str, _: &str, _: super::Want) {}
    pub fn set(_: super::Want) {}
    pub fn look() {}
    pub fn show(_: Option<&str>) {}
    pub fn signed_out() {}
}

/// First thing at launch, window or not: iOS may have woken the app only to hand over a token.
pub fn prepare(base: &str) {
    let p = crate::prefs::load();
    bridge::start(base.trim_end_matches('/'), &crate::auth::service(base), want(p.alerts_on.is_some(), None, p.card_off));
}

pub fn setup(s: &mut State) {
    s.phone.card.off = crate::prefs::load().card_off;
}

pub fn on_visibility(s: &State, visible: bool) {
    if visible && s.phone.card.told.is_some() {
        bridge::look();
    }
}

/// `want` as it is now, told to the bridge when it changes. Alerts know who's signed in and what they chose.
pub fn poll(s: &mut State) {
    if s.is_demo() {
        return;
    }
    // By the Viewer or by the server: either way the card goes at once.
    if matches!(s.auth, Auth::SignedOut(_)) {
        if s.phone.card.told.is_none_or(|(w, _)| w != Want::Nothing) {
            bridge::signed_out();
            s.phone.card =
                Look { off: s.phone.card.off, allowed: s.phone.card.allowed, told: Some((Want::Nothing, false)), ..Look::default() };
        }
        return;
    }
    let Some((wanted, system, on)) = s.phone.alerts.chosen() else { return };
    let now = (want(wanted, system, s.phone.card.off), on);
    if s.phone.card.told != Some(now) {
        s.phone.card.told = Some(now);
        bridge::set(now.0);
    }
    // What could be shown changes as Games start: asked again where there's a control for it.
    let at = match s.phone.nav.top() {
        p @ Page::Settings => Some((p.clone(), false)),
        p @ Page::Game(id) => Some((p.clone(), live(s, id))),
        _ => None,
    };
    if s.phone.card.looked != at {
        let ask = at.as_ref().is_some_and(|(p, live)| *live || *p == Page::Settings) && now.0 == Want::On;
        s.phone.card.looked = at;
        s.phone.card.failed = None;
        if ask {
            bridge::look();
        }
    }
}

fn live(s: &State, id: &str) -> bool {
    let read = nav::game(s, id).and_then(|l| l.ready()).map(|d| &d.game);
    nav::fresh(s, id, read).is_some_and(is_live)
}

// ---------------------------------------------------------------- Bringing it back

/// "Show on Lock Screen", for a card swiped away or that never came: only while there's something live to put on one
/// and none is up. On that Game's screen, or in Settings for whatever is on.
pub fn show(s: &State, game: Option<&GameSummary>, k: Sig) -> Option<El> {
    let c = &s.phone.card;
    let ids = c.can_show.as_ref()?;
    if c.available != Some(true) || !c.allowed || c.off || c.up || !s.phone.alerts.on() {
        return None;
    }
    let could = match game {
        Some(g) => is_live(g) && ids.iter().any(|i| *i == g.id || i == "*"),
        None => ids.iter().any(|i| i != "*"),
    };
    if !could {
        return None;
    }
    let id = game.map(|g| g.id.clone());
    let key = nav::small_key("card-show", "Show on Lock Screen", k).opacity(if c.showing { 0.6 } else { 1.0 });
    let key = key.on_press(move |s: &mut State, tx: &mut Tx| {
        let c = &mut s.phone.card;
        if c.showing {
            return;
        }
        (c.showing, c.failed) = (true, None);
        tx.haptic(rune::Haptic::Selection);
        bridge::show(id.as_deref());
    });
    let why = c.failed.map(|w| wrapping(w).key("card-show-failed").role("alert").font(TEXT_XS).color(k.muted).px(4.0));
    Some(col().key("card-show-row").w_full().min_w(0.0).items_start().child(key).children(why))
}

/// `Shown` in ios/Bridge. Nothing left to show needs no words: the control goes.
pub fn shown(s: &mut State, how: i32, tx: &mut Tx) {
    let c = &mut s.phone.card;
    c.showing = false;
    c.failed = match how {
        0 | 1 => None,
        3 => Some("Try again later."),
        _ => Some("Couldn't show it. Try again."),
    };
    tx.haptic(rune::Haptic::Selection);
    tx.animated();
}

// ---------------------------------------------------------------- A tap

/// ios/Card's links: `sportsline://card` and then the path an Alert would have.
pub fn on_open_url(s: &mut State, url: &str, tx: &mut Tx) {
    if let Some(path) = url.strip_prefix("sportsline://card").filter(|p| p.starts_with('/')) {
        alerts::tapped(s, path, tx);
    }
}

// ---------------------------------------------------------------- Settings

fn turn(s: &mut State, tx: &mut Tx) {
    tx.haptic(rune::Haptic::Selection);
    let off = !s.phone.card.off;
    s.phone.card.off = off;
    crate::prefs::update(|p| p.card_off = off);
}

/// Under Alerts, and only where there can be one.
pub fn setting(s: &State, k: Sig) -> Option<El> {
    let c = &s.phone.card;
    if c.available != Some(true) || !s.phone.alerts.on() {
        return None;
    }
    Some(if c.allowed {
        alerts::line("card", "Live Activities", alerts::toggle("card-switch", "Live Activities", !c.off, false, k).on_press(turn), k)
    } else {
        alerts::line("card", "Live Activities are off for Sportsline", alerts::open_settings("card-open-settings", k, |_| {}), k)
    })
}
