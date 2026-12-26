//! The live card's place in the app: whether the Viewer wants it, and what a tap on it opens. Everything else is
//! ios/Bridge's, which iOS also runs with no window (docs/design/iphone.md, "The live card").

use rune::{El, Tx};
use rune_notify::Permission;

use super::alerts;
use crate::app::{Auth, State};
use crate::ui::theme::Sig;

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
    use std::ffi::CString;

    unsafe extern "C" {
        fn sportsline_card_start(base: *const i8, service: *const i8, want: i32, say: extern "C" fn(i32, i32));
        fn sportsline_card_set(want: i32);
        fn sportsline_card_look();
        fn sportsline_card_signed_out();
    }

    extern "C" fn say(available: i32, allowed: i32) {
        crate::backend::on_ui(move |s, tx| {
            let c = &mut s.phone.card;
            c.allowed = allowed == 1;
            c.available = (available >= 0).then_some(available == 1).or(c.available);
            tx.animated();
        });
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
                Look { off: s.phone.card.off, allowed: s.phone.card.allowed, told: Some((Want::Nothing, false)), available: None };
        }
        return;
    }
    let Some((wanted, system, on)) = s.phone.alerts.chosen() else { return };
    let now = (want(wanted, system, s.phone.card.off), on);
    if s.phone.card.told != Some(now) {
        s.phone.card.told = Some(now);
        bridge::set(now.0);
    }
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
