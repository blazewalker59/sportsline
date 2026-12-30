//! The sign-in screen's keys and its other faces (not on the list, the demo account), and the screen that deletes an account.

use rune::tok::TextStyle;
use rune::{El, TextEdit, Tx, col, el, icon, row, text};

use super::super::accounts::view::field;
use super::super::kalshi::go_to;
use super::super::player::ruled;
use super::super::{Frame, TOUCH, icons, nav, wide_key, wide_key_with};
use super::{Leaving, NotInvited};
use crate::app::State;
use crate::ui::signal::*;
use crate::ui::theme::*;

const HEAD: TextStyle = TextStyle::new(24.0, 800.0);
const LINE: TextStyle = TextStyle::new(16.0, 400.0);

fn head(title: &str, line: &str, k: Sig) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(wrapping(title.to_string()).font(HEAD).color(k.fg).role("heading"))
        .child(wrapping(line.to_string()).font(LINE.lh(22.0)).color(k.muted))
}

fn said(key: &'static str, why: &str, k: Sig) -> El {
    well(row(), k)
        .key(key)
        .role("alert")
        .label(why.to_string())
        .w_full()
        .min_w(0.0)
        .px(14.0)
        .py(12.0)
        .radius(14.0)
        .child(wrapping(why.to_string()).font(TEXT_SM).color(k.fg).w(0.0).grow(1.0))
}

/// Apple's mark, to go before its key's name.
fn apple(k: Sig) -> El {
    el().size(26.0, 26.0).center().child(icon(&icons::APPLE, 20.0).color(k.bg))
}

/// "Continue with Apple", as plain to see as Google's.
pub fn apple_key(k: Sig) -> El {
    wide_key_with("sign-in-apple", "Continue with Apple", true, Some(apple(k)), k).on_press(super::with_apple)
}

/// A few words at the foot that go somewhere.
fn word(key: &'static str, name: &'static str, role: &'static str, k: Sig) -> El {
    row().key(key).role(role).label(name).focusable(true).h(TOUCH).px(10.0).center().child(text(name).font(TEXT_XS).color(k.muted))
}

/// Privacy, Terms and the demo account, where the server has them.
pub fn foot(s: &State, k: Sig) -> Option<El> {
    let o = &s.phone.door.options;
    let mut all: Vec<El> =
        o.pages().filter(|p| p.0 != "support").map(|(key, name, url)| word(key, name, "link", k).on_press(go_to(url.clone()))).collect();
    if o.demo {
        all.push(word("demo-sign-in", "Demo sign-in", "button", k).on_press(super::open_demo));
    }
    (!all.is_empty()).then(|| row().w_full().center().children(all))
}

/// Who to ask, with the address to send them when it's one they'd never guess.
pub fn not_invited(r: &NotInvited, k: Sig) -> El {
    let line = match &r.email {
        Some(_) if r.hidden() => {
            "Sportsline is just for friends right now. Send this address to whoever invited you, and try again once they’ve added it.".into()
        }
        Some(e) => format!("Sportsline is just for friends right now. Ask whoever invited you to add {e}, then try again."),
        None => "Sportsline is just for friends right now. Ask whoever sent you the app to add the Google email you signed in with, then try again."
            .to_string(),
    };
    let mut c = col().key("not-invited").role("status").w_full().gap(20.0).child(head("You’re not on the list yet", &line, k));
    if let Some(e) = r.email.as_ref().filter(|_| r.hidden()) {
        let copy = nav::small_key("copy-email", if r.copied { "Copied" } else { "Copy" }, k).on_press(|s: &mut State, tx: &mut Tx| {
            let Some(r) = &mut s.phone.door.refused else { return };
            tx.copy(r.email.clone().unwrap_or_default());
            tx.haptic(rune::Haptic::Selection);
            r.copied = true;
        });
        // Under each other: it's one long word, and has to be read whole.
        let address = wrapping(e.clone()).font(TEXT_SM_SEMI).color(k.fg).w_full();
        c = c.child(
            well(col(), k)
                .key("not-invited-email")
                .w_full()
                .min_w(0.0)
                .gap(4.0)
                .px(14.0)
                .pt(14.0)
                .pb(6.0)
                .radius(14.0)
                .child(address)
                .child(row().child(copy)),
        );
    }
    c
}

/// The demo account's user name and password.
pub fn demo_form(s: &State, k: Sig) -> El {
    let l = &s.phone.door;
    let field = |of: &TextEdit, key, name, at| field(of, key, name, at, super::demo_sign_in, k);
    let name = field(&l.username, "demo-name", "User name", |s| &mut s.phone.door.username);
    let password = field(&l.password, "demo-password", "Password", |s| &mut s.phone.door.password).secure();
    let go = wide_key("demo-go", "Sign in", true, k).on_press(|s: &mut State, tx: &mut Tx| {
        tx.blur();
        super::demo_sign_in(s);
    });
    let back = wide_key("demo-back", "Back", false, k).on_press(|s: &mut State, tx: &mut Tx| {
        tx.blur();
        super::start_over(s);
    });
    col()
        .key("demo-form")
        .w_full()
        .gap(20.0)
        .child(head("Demo sign-in", "For Apple’s reviewers. Everything in it is made up.", k))
        .children(l.why.as_ref().map(|w| said("demo-why", w, k)))
        .child(col().w_full().gap(10.0).child(name).child(password))
        .child(col().w_full().gap(10.0).child(go).child(back))
}

// ---------------------------------------------------------------- In Settings

/// Privacy, Terms and Support, where the server has them.
pub fn pages(s: &State, k: Sig) -> Option<El> {
    let all: Vec<_> = s.phone.door.options.pages().collect();
    if all.is_empty() {
        return None;
    }
    let n = all.len();
    let mut list = panel(k).key("about");
    for (i, (key, name, url)) in all.into_iter().enumerate() {
        list = list.child(ruled(line(key, name, "link", k).on_press(go_to(url.clone())), i + 1 == n, k));
    }
    Some(list)
}

/// The way to deleting an account: for one that's real, on a server that can.
pub fn way_out(s: &State, k: Sig) -> Option<El> {
    if s.is_demo() || !s.phone.door.options.delete_account {
        return None;
    }
    Some(panel(k).child(line("delete-account", "Delete my account", "button", k).on_press(super::ask_to_leave)))
}

/// Said in the server's made-up account, so nobody takes it for theirs.
pub fn demo_note(s: &State, k: Sig) -> Option<El> {
    let tag = row().h(22.0).px(9.0).center().radius(11.0).fill(k.fg).child(text("DEMO").font(LABEL_3XS_BOLD).color(k.bg));
    s.phone.door.is_demo.then(|| {
        well(row(), k)
            .key("demo-note")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .center_y()
            .px(14.0)
            .py(12.0)
            .radius(14.0)
            .child(tag)
            .child(wrapping("Made-up teams, scores and positions").font(TEXT_SM).color(k.fg).w(0.0).grow(1.0))
    })
}

fn line(key: &'static str, name: &str, role: &'static str, k: Sig) -> El {
    row()
        .key(key)
        .role(role)
        .label(name.to_string())
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH + 8.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .child(text(name.to_string()).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
        .child(icon(&icons::CHEVRON_RIGHT, 16.0).color(k.muted))
}

// ---------------------------------------------------------------- Deleting the account

pub fn page(s: &State, f: Frame) -> El {
    let k = f.k;
    let l = &s.phone.door;
    let title = text("Your account").font(TITLE).color(k.fg);
    let body = if l.leaving == Leaving::Going {
        col().key("leaving").role("status").w_full().gap(20.0).child(head("Deleting your account…", "This can take a few seconds.", k))
    } else {
        let point = |t: &str| wrapping(t.to_string()).font(TEXT_SM).color(k.fg);
        col()
            .w_full()
            .gap(20.0)
            .child(head("Delete your account?", "It can’t be undone.", k))
            .child(
                panel(k)
                    .padding(16.0)
                    .gap(14.0)
                    .child(point("This removes everything Sportsline has about you: your sign-ins, your Kalshi, ESPN and Sleeper connections, your predictions, fantasy leagues, follows, reactions and alerts."))
                    .child(point("Nothing changes at Kalshi, ESPN or Sleeper. Your positions, teams and accounts there stay exactly as they are."))
                    .child(point("To come back, you’d need to be added to the list again.")),
            )
            .children(l.leave_why.as_ref().map(|w| said("leave-why", w, k)))
            .child(
                col()
                    .w_full()
                    .gap(10.0)
                    .child(danger("leave-yes", "Delete my account", k).on_press(super::leave))
                    .child(wide_key("leave-no", "Keep it", false, k).on_press(nav::back)),
            )
    };
    nav::screen("delete-account", title, None, body, f, |e| e)
}

/// A key for what can't be undone: red words, on glass.
fn danger(key: &'static str, name: &'static str, k: Sig) -> El {
    key_cap(row().key(key).role("button").label(name).focusable(true).w_full().h(50.0).center().radius(25.0).press_scale(0.98), false, k)
        .child(text(name).font(TextStyle::new(16.0, 700.0)).color(k.negative))
}
