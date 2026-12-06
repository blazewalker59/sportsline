//! The sign-in screen: Sign in with Google, or the demo; then "finish in your browser".

use rune::{El, Tx, col, row, text};

use super::Ui;
use super::theme::*;
use crate::app::sign_in::start;
use crate::app::{Auth, State};

/// Where the browser was sent, shortly: the connect page and the port it comes back to.
fn connect_summary(url: &str) -> String {
    let page = url.split('?').next().unwrap_or(url);
    let port = url.split("127.0.0.1%3A").nth(1).and_then(|r| r.split('%').next()).unwrap_or("?");
    format!("{page}\n→ back to 127.0.0.1:{port}")
}

pub fn view(s: &State, ui: Ui) -> El {
    let k = ui.k;
    let host = s.config.host().to_string();
    let mut card = col()
        .key("sign-in")
        .role("dialog")
        .label("Sign in")
        .w(420.0)
        .max_w(ui.width - 32.0)
        .min_w(0.0)
        .padding(28.0)
        .gap(16.0)
        .radius(22.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(row().gap(10.0).center_y().child(led(true)).child(text("SPORTSLINE").font(WORDMARK).color(k.fg)));
    match &s.auth {
        Auth::Checking => {
            card = card.child(text("Checking for a saved sign-in…").key("checking").font(BODY).color(k.muted));
        }
        Auth::Waiting => {
            card = card
                .child(wrapping("Finish signing in with Google in your browser.").font(HEADLINE).color(k.fg))
                .child(
                    wrapping("The app is waiting for the browser to send you back. This times out after 5 minutes.")
                        .font(SMALL)
                        .color(k.muted),
                )
                .child(
                    wrapping(s.signin_url.as_deref().map(connect_summary).unwrap_or_default())
                        .key("connect-url")
                        .font(LABEL_LIGHT)
                        .color(k.muted)
                        .px(10.0)
                        .py(8.0)
                        .radius(10.0)
                        .fill(k.well),
                )
                .child(
                    row()
                        .gap(8.0)
                        .child(button("sign-in-reopen", "Open the page again", false, k).on_press_tx(|s: &mut State, tx: &mut Tx| {
                            if let Some(u) = s.signin_url.clone() {
                                let _ = tx.open_url(&u);
                            }
                        }))
                        .child(button("sign-in-cancel", "Cancel", false, k).on_press(|s: &mut State| s.signed_out(None))),
                );
        }
        Auth::SignedOut(why) => {
            card = card.child(wrapping("Your live Timeline, on the Mac.").font(HEADLINE).color(k.fg)).child(
                wrapping(format!(
                    "Sign in with the Google account you use on {host}. Your browser opens; when you're done it sends you back here."
                ))
                .font(SMALL)
                .color(k.muted),
            );
            if let Some(e) = why {
                card = card
                    .child(wrapping(e.clone()).key("sign-in-error").font(SMALL).color(k.live).px(10.0).py(8.0).radius(10.0).fill(k.well));
            }
            card = card
                .child(
                    button("sign-in-google", "Sign in with Google", true, k).on_press_tx(|s: &mut State, tx: &mut Tx| start(s, Some(tx))),
                )
                .child(button("try-demo", "Try the demo (sample data)", false, k).on_press(|s: &mut State| s.start_demo()))
                .child(text(format!("SERVER · {host}")).font(LABEL_LIGHT).color(k.muted));
        }
        Auth::Demo | Auth::SignedIn { .. } => {}
    }
    col().key("sign-in-screen").w_full().grow(1.0).min_h(0.0).center().child(card)
}

#[cfg(test)]
mod tests {
    #[test]
    fn summarizes_the_connect_url() {
        let u = crate::auth::connect_url("https://sportsline.dev", 51234, "abcdefgh", "Mac");
        assert_eq!(super::connect_summary(&u), "https://sportsline.dev/native/connect\n→ back to 127.0.0.1:51234");
    }
}
