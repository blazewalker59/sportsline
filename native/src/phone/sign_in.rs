//! Signing in on the phone: Google's page in the system's sheet over the app
//! (docs/design/iphone.md, "Sign-in"), and the screen it starts from.

use rune::tok::TextStyle;
use rune::{El, Span, Tx, col, el, row, text};

use super::{Frame, wide_key};
use crate::app::{self, Auth, State};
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

/// Open the sheet on the server's connect page; the app's own listener waits for its answer.
/// Development only: a release build has no listener, and waits for the server's one-use codes.
fn start(s: &mut State, tx: &mut Tx) {
    if !cfg!(any(debug_assertions, feature = "loopback")) {
        s.signed_out(Some("Signing in isn't ready in this build.".into()));
        return;
    }
    #[cfg(target_os = "ios")]
    {
        let _ = tx;
        app::sign_in::start_with(s, super::auth_sheet::open);
    }
    #[cfg(not(target_os = "ios"))]
    app::sign_in::start(s, Some(tx));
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
    let pitch = col()
        .w_full()
        .gap(10.0)
        .child(
            wrapping(lead)
                .font(TextStyle::new(34.0, 800.0).lh(38.0).tracking(-1.0))
                .color(k.fg)
                .spans(vec![Span { color: Some(k.live), ..Span::new(lead.len() - 5, lead.len()).weight(800.0) }]),
        )
        .child(
            wrapping("Live play-by-play for your teams, fantasy rosters and Kalshi positions.")
                .font(TextStyle::new(16.0, 400.0).lh(22.0))
                .color(k.muted),
        );
    let page = page.child(brand).child(el().h(0.0).grow(1.0)).child(pitch).child(el().h(28.0));
    let mut foot = col().w_full().gap(12.0);
    match &s.auth {
        Auth::Checking => foot = foot.child(label("Checking for a saved sign-in…", k).key("checking").role("status")),
        Auth::Waiting => {
            foot = foot
                .child(wrapping("Finish signing in with Google on the sheet.").key("waiting").role("status").font(TEXT_SM).color(k.muted))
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
            }
            foot = foot
                .child(wide_key("sign-in-google", "Continue with Google", true, k).on_press_tx(start))
                .child(wide_key("try-demo", "Look around with sample data", false, k).on_press(|s: &mut State| s.start_demo()));
        }
        Auth::Demo | Auth::SignedIn { .. } => {}
    }
    page.child(foot)
}
