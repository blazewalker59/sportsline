//! Signing in on the phone: Google's page in the system's sheet over the app
//! (docs/design/iphone.md, "Sign-in"), and the screen it starts from.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::tok::TextStyle;
use rune::{El, Span, col, el, icon, row, text};

use super::connect::{Attempt, Closed, Way};
use super::door::view as door;
use super::{Frame, icons, wide_key, wide_key_with};
use crate::api::Client;
use crate::api::actions::{ActionError, Transport, new_key, post};
use crate::app::{Auth, State};
use crate::auth::{self, SignInError};
use crate::log;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The mark (signal/Logo.tsx): an S on a 5 by 7 grid of dots, one lit for the Play happening now.
const MARK: [&str; 7] = [".####", "#....", "#....", ".###o", "....#", "....#", "####."];

pub fn mark(height: f32, k: Sig) -> El {
    // Seven dots of 10 and six gaps of 4.
    let u = height / 94.0;
    let mut m = el().size(66.0 * u, height).role("img").label("Sportsline");
    for (y, line) in MARK.iter().enumerate() {
        for (x, c) in line.chars().enumerate().filter(|(_, c)| *c != '.') {
            let dot = el().absolute(x as f32 * 14.0 * u, y as f32 * 14.0 * u).size(10.0 * u, 10.0 * u).radius(5.0 * u);
            m = m.child(if c == 'o' { dot.fill(signal()).shadow(0.0, 8.0, signal().alpha(0.6)) } else { dot.fill(k.fg) });
        }
    }
    m
}

/// "Continue with Google": the system's sheet, on the server's connect page.
fn start(s: &mut State) {
    // Your own iPhone, while the released server has only the Mac's sign-in (ios/device.sh).
    #[cfg(all(feature = "loopback", target_os = "ios"))]
    {
        crate::app::sign_in::start_with(s, |url| super::auth_sheet::open(url, Way::Scheme, |_| crate::backend::on_ui(|s, _| cancelled(s))));
    }
    #[cfg(not(all(feature = "loopback", target_os = "ios")))]
    {
        // A development build can try the link first against a local server, to see it fall back.
        let link = cfg!(debug_assertions) && std::env::var_os("SPORTSLINE_SIGNIN_LINK").is_some();
        let first = if link { Way::Link } else { Way::first(&s.config.base) };
        attempt(s, if s.phone.skip_link { Way::Scheme } else { first });
    }
}

#[cfg(all(feature = "loopback", target_os = "ios"))]
fn cancelled(s: &mut State) {
    if s.auth == Auth::Waiting {
        s.signed_out(None);
    }
}

/// Open the sheet, back by `way`. Until a sign-in finishes, the link is tried once:
/// how iOS says it can't confirm the link isn't documented, and one that never finishes looks like a
/// cancel.
fn attempt(s: &mut State, way: Way) {
    super::door::start_over(s);
    s.phone.skip_link |= way == Way::Link;
    let try_ = Attempt::new(way).and_then(|a| show(&a.url(&s.config.base, "iPhone"), a.way, a.id).map(|()| a));
    match try_ {
        Ok(a) => {
            s.phone.attempt = Some(a);
            s.auth = Auth::Waiting;
        }
        Err(e) if way == Way::Link => {
            log::warn("auth", format!("no sheet for the link ({e}): using the app's scheme"));
            attempt(s, Way::Scheme);
        }
        Err(e) => s.signed_out(Some(format!("Couldn't start signing in: {e}"))),
    }
}

#[cfg(target_os = "ios")]
fn show(url: &str, way: Way, id: u64) -> Result<(), String> {
    super::auth_sheet::open(url, way, move |how| crate::backend::on_ui(move |s, _| closed(s, id, how)))
}

/// On a Mac (screenshots, tests) no sheet opens: the sign-in just waits.
#[cfg(not(target_os = "ios"))]
fn show(_: &str, _: Way, _: u64) -> Result<(), String> {
    Ok(())
}

/// The sheet for attempt `id` closed.
fn closed(s: &mut State, id: u64, how: Closed) {
    let Some((attempt, code)) = answer(s, id, how) else { return };
    // The screen says so until this is over; Cancel, or another sign-in, leaves it behind.
    let left = Arc::new(AtomicBool::new(false));
    s.signin_cancel = Some(left.clone());
    let base = s.config.base.clone();
    std::thread::spawn(move || {
        let got = attempt.redeem(&base, &code);
        if left.load(Ordering::Relaxed) {
            // Nobody is waiting for it: don't leave a device signed in.
            if let Ok(token) = got {
                revoke(&Client::new(&base, &token));
            }
            return;
        }
        match got {
            Ok(token) => keep(base, token),
            Err(why) => crate::backend::on_ui(move |s, _| {
                if s.auth == Auth::Waiting {
                    s.signed_out(Some(why));
                }
            }),
        }
    });
}

/// Keep the new token, then open the app as a launch does: a first load that's slow or fails is
/// tried again there, and doesn't cost the sign-in. Blocks.
pub(super) fn keep(base: String, token: String) {
    if let Err(e) = auth::save(&base, &token) {
        log::warn("auth", format!("couldn't keep the sign-in: {e}"));
    }
    crate::backend::on_ui(move |s, _| {
        if s.auth == Auth::Waiting {
            log::info("auth", "signed in");
            s.phone.skip_link = false;
            s.signed_in(Client::new(&base, &token), false, None);
        } else {
            // Given up on meanwhile.
            std::thread::spawn(move || {
                auth::forget(&base);
                revoke(&Client::new(&base, &token));
            });
        }
    });
}

/// What to do about it: a code to redeem, or None when it's settled here. The attempt's secrets are
/// dropped either way.
fn answer(s: &mut State, id: u64, how: Closed) -> Option<(Attempt, String)> {
    // An earlier sheet's, or one given up on.
    if s.auth != Auth::Waiting || s.phone.attempt.as_ref().map(|a| a.id) != Some(id) {
        return None;
    }
    let tried = s.phone.attempt.take()?;
    match how {
        Closed::Url(url) => match tried.code(&url) {
            Ok(code) => return Some((tried, code)),
            Err(SignInError::Denied) => s.signed_out(Some("Signing in with Google was cancelled.".into())),
            Err(SignInError::Server(e)) if e == "not_invited" => super::door::not_invited(s, None, false),
            Err(e) => {
                if matches!(e, SignInError::Server(_)) {
                    log::warn("auth", "sign-in came back with the server's error");
                }
                s.signed_out(Some("That sign-in didn't finish. Start again.".into()));
            }
        },
        Closed::Cancelled => s.signed_out(None),
        // Once: the scheme has no link to confirm.
        Closed::NoLink if tried.way == Way::Link => {
            log::warn("auth", "iOS couldn't confirm sportsline.dev names this app: using its scheme");
            attempt(s, Way::Scheme);
        }
        Closed::Failed(e) if tried.way == Way::Link => {
            log::warn("auth", format!("the sheet for the link failed ({e}): using the app's scheme"));
            attempt(s, Way::Scheme);
        }
        Closed::NoLink => s.signed_out(Some("The sign-in page didn't open. Try again.".into())),
        Closed::Failed(e) => {
            log::warn("auth", format!("the sign-in sheet failed: {e}"));
            s.signed_out(Some("The sign-in page didn't open. Try again.".into()));
        }
    }
    None
}

/// Sign out here at once, and end this phone's token on the server.
pub fn sign_out(s: &mut State) {
    if s.auth == (Auth::SignedIn { from_env: false }) {
        let base = s.config.base.clone();
        std::thread::spawn(move || {
            let token = auth::saved_token(&base);
            auth::forget(&base);
            if let Some(t) = token {
                revoke(&Client::new(&base, &t));
            }
        });
    }
    clear_here(s);
    s.signed_out(None);
}

/// What signing out takes off the phone besides the sign-in.
pub(super) fn clear_here(s: &mut State) {
    super::alerts::signed_out(s);
    #[cfg(feature = "cash-out")]
    super::cash_out::signed_out(s);
}

/// The server no longer takes this sign-in: forget it, and ask for another.
pub(super) fn ended(s: &mut State) {
    if s.auth == (Auth::SignedIn { from_env: false }) {
        let base = s.config.base.clone();
        std::thread::spawn(move || auth::forget(&base));
    }
    s.signed_out(Some(crate::api::SIGNED_OUT.into()));
}

/// End the token on the server. It isn't kept, so if this can't be sent (offline) it stays on the
/// web's Agents page, to end there.
pub(super) fn revoke(client: &impl Transport) {
    match post(client, "/api/v1/sign-out", &new_key(), &serde_json::json!({})) {
        // 401: an earlier try did it.
        Ok(_) | Err(ActionError::Unauthorized) => log::info("auth", "token ended"),
        Err(e) => log::warn("auth", format!("couldn't end the token: {e:?}")),
    }
}

/// Google's mark on white, as its branding asks for on any key (the web's Landing.tsx).
fn google() -> El {
    el().size(26.0, 26.0).radius(13.0).center().fill(rune::Color::WHITE).child(icon(&icons::GOOGLE, 17.0))
}

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let page = col().key("sign-in").w_full().h_full().px(20.0).pt(f.top + 20.0).pb(f.bottom.max(20.0) + 8.0);
    let brand = row()
        .gap(9.0)
        .center_y()
        .child(mark(24.0, k))
        .child(text("sportsline").font(TextStyle::new(21.0, 800.0).mono().tracking(-0.4)).color(k.fg));
    let lead = "Every play that matters, live.";
    let pitch = col().w_full().gap(10.0).child(
        wrapping(lead)
            .font(TextStyle::new(34.0, 800.0).lh(38.0).tracking(-1.0))
            .color(k.fg)
            .spans(vec![Span { color: Some(k.live), ..Span::new(lead.len() - 5, lead.len()).weight(800.0) }]),
    );
    let door = &s.phone.door;
    // Its other faces are read, or typed in, so they start at the top, clear of the keyboard.
    let signed_out = matches!(s.auth, Auth::SignedOut(_));
    let face = if door.demo_open && signed_out {
        Some(door::demo_form(s, k))
    } else if let Some(r) = door.refused.as_ref().filter(|_| signed_out) {
        let again = match (r.apple, door.options.apple) {
            (true, true) => door::apple_key(k),
            _ => wide_key_with("sign-in-google", "Try again", true, Some(google()), k).on_press(start),
        };
        let other = wide_key("not-invited-back", "Back", false, k).on_press(super::door::start_over);
        Some(door::not_invited(r, k).child(col().w_full().gap(10.0).child(again).child(other)))
    } else {
        None
    };
    if let Some(face) = face {
        return page.child(brand).child(
            col()
                .key("sign-in-scroll")
                .w_full()
                .h(0.0)
                .grow(1.0)
                .scroll(rune::ScrollSpec::default())
                .pt(32.0)
                .pb((f.keyboard - f.bottom).max(0.0) + 20.0)
                .child(face),
        );
    }
    // Made anew once what the server offers is known: keys that only move aren't told to VoiceOver again.
    let mut foot =
        col().key(if door.options == super::door::Options::default() { "sign-in-keys-first" } else { "sign-in-keys" }).w_full().gap(12.0);
    let mut tall = 0.0;
    match &s.auth {
        Auth::Checking => foot = foot.child(label("Signing you in…", k).key("checking").role("status")),
        Auth::Waiting => {
            let doing = if s.phone.attempt.is_some() {
                "Waiting for Google…"
            } else if door.waits_for_apple() {
                "Waiting for Apple…"
            } else {
                "Signing you in…"
            };
            foot = foot
                .child(wrapping(doing).key("waiting").role("status").font(TEXT_SM).color(k.muted))
                .child(wide_key("sign-in-cancel", "Cancel", false, k).on_press(|s: &mut State| s.signed_out(None)));
        }
        Auth::SignedOut(why) => {
            if let Some(e) = why {
                foot = foot.child(
                    well(wrapping(e.clone()).key("sign-in-error").role("alert").font(TEXT_SM).color(k.fg), k)
                        .w_full()
                        .px(14.0)
                        .py(10.0)
                        .radius(12.0),
                );
                tall += 60.0;
            }
            foot = foot.child(wide_key_with("sign-in-google", "Continue with Google", true, Some(google()), k).on_press(start));
            if door.options.apple {
                let which = wrapping("Already have an account? Use the one you signed up with.").font(TEXT_XS).color(k.muted);
                foot = foot.child(door::apple_key(k)).child(row().w_full().center().child(which));
                tall += 100.0;
            }
            foot = foot.child(wide_key("try-demo", "Try the demo", false, k).on_press(|s: &mut State| s.start_demo()));
            if let Some(words) = door::foot(s, k) {
                foot = foot.child(words);
                tall += 56.0;
            }
        }
        Auth::Demo | Auth::SignedIn { .. } => {}
    }
    // The line, in the room there is over the words.
    let room = (f.height - f.top - f.bottom - 440.0 - tall).min(330.0);
    let line = (room > 90.0).then(|| super::line::art::line([f.width, room], k.bg, k.dark)).flatten();
    let Some(line) = line.map(|l| row().mx(-20.0).child(l)) else {
        // No room for it: with large text on a small phone the keys may not fit either, so they scroll.
        return page.child(brand).child(
            col()
                .key("sign-in-scroll")
                .w_full()
                .h(0.0)
                .grow(1.0)
                .scroll(rune::ScrollSpec::default())
                .child(col().w_full().pt(32.0).child(pitch).child(el().h(28.0)).child(foot)),
        );
    };
    page.child(brand).child(col().w_full().h(0.0).grow(1.0).justify_center().child(line)).child(pitch).child(el().h(28.0)).child(foot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Dev};

    const CODE: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde";

    /// Waiting on a sheet, back by `way`; its id, and the address a server would send it back to.
    fn waiting(way: Way) -> (State, u64, String) {
        let mut s = State::demo(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() });
        attempt(&mut s, way);
        let a = s.phone.attempt.as_ref().unwrap();
        let url = a.url("", "x");
        let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap();
        let back = format!("{}?state={state}", way.redirect());
        let id = a.id;
        (s, id, back)
    }

    fn why(s: &State) -> Option<&str> {
        match &s.auth {
            Auth::SignedOut(w) => w.as_deref(),
            a => panic!("{a:?}"),
        }
    }

    #[test]
    fn a_good_answer_gives_the_code_once() {
        let (mut s, id, back) = waiting(Way::Link);
        let url = || Closed::Url(format!("{back}&code={CODE}"));
        assert_eq!(answer(&mut s, id, url()).unwrap().1, CODE);
        assert!(s.auth == Auth::Waiting && s.phone.attempt.is_none());
        assert!(answer(&mut s, id, url()).is_none());
    }

    #[test]
    fn a_wrong_answer_asks_the_server_nothing_and_drops_the_secrets() {
        for bad in ["sportsline://native/callback?code=x&state=y", ""] {
            let (mut s, id, _) = waiting(Way::Scheme);
            assert!(answer(&mut s, id, Closed::Url(bad.into())).is_none());
            assert_eq!(why(&s), Some("That sign-in didn't finish. Start again."));
            assert!(s.phone.attempt.is_none());
        }
        let (mut s, id, back) = waiting(Way::Scheme);
        assert!(answer(&mut s, id, Closed::Url(format!("{back}&error=access_denied"))).is_none());
        assert_eq!(why(&s), Some("Signing in with Google was cancelled."));
    }

    #[test]
    fn closing_the_sheet_cancels_and_never_falls_back() {
        for way in [Way::Link, Way::Scheme] {
            let (mut s, id, _) = waiting(way);
            assert!(answer(&mut s, id, Closed::Cancelled).is_none());
            assert_eq!(why(&s), None);
            assert!(s.phone.attempt.is_none());
            // iOS may call an unconfirmed link a cancel: the next try doesn't depend on it.
            assert_eq!(s.phone.skip_link, way == Way::Link);
        }
    }

    #[test]
    fn the_link_is_tried_once_until_a_sign_in_finishes() {
        let (mut s, id, _) = waiting(Way::Link);
        answer(&mut s, id, Closed::Cancelled);
        attempt(&mut s, Way::Scheme);
        let id = s.phone.attempt.as_ref().unwrap().id;
        answer(&mut s, id, Closed::Cancelled);
        assert!(s.phone.skip_link);
    }

    #[test]
    fn a_sheet_that_fails_on_the_link_tries_the_scheme_once() {
        let (mut s, id, _) = waiting(Way::Link);
        assert!(answer(&mut s, id, Closed::Failed("error 9".into())).is_none());
        let next = s.phone.attempt.as_ref().map(|a| (a.id, a.way)).unwrap();
        assert!(s.auth == Auth::Waiting && next.1 == Way::Scheme);
        assert!(answer(&mut s, next.0, Closed::Failed("error 9".into())).is_none());
        assert!(why(&s).is_some());
    }

    #[test]
    fn an_unconfirmed_link_falls_back_to_the_scheme_once_with_new_secrets() {
        let (mut s, id, old) = waiting(Way::Link);
        assert!(answer(&mut s, id, Closed::NoLink).is_none());
        let a = s.phone.attempt.as_ref().unwrap();
        assert!(s.auth == Auth::Waiting && a.way == Way::Scheme && a.id != id);
        assert!(!a.url("", "x").contains(old.split("state=").nth(1).unwrap()));
        // The first sheet's late word changes nothing.
        let next = a.id;
        assert!(answer(&mut s, id, Closed::Cancelled).is_none());
        assert_eq!(s.phone.attempt.as_ref().map(|a| a.id), Some(next));
        assert!(answer(&mut s, next, Closed::NoLink).is_none());
        assert!(why(&s).is_some() && s.phone.attempt.is_none());
    }

    #[test]
    fn an_answer_after_giving_up_is_ignored() {
        let (mut s, id, back) = waiting(Way::Scheme);
        s.signed_out(None);
        assert!(answer(&mut s, id, Closed::Url(format!("{back}&code={CODE}"))).is_none());
        assert_eq!(why(&s), None);
    }
}
