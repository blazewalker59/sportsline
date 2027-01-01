//! What a tab shows before it has anything (an example of itself, and one key), and each account's own screen.

use std::cell::OnceCell;

use rune::tok::TextStyle;
use rune::{El, TextEdit, Tx, col, el, icon, row, text};

use super::super::kalshi::{link_key, switch};
use super::super::player::ruled;
use super::super::{Frame, TOUCH, fantasy, icons, nav, wide_key, wide_key_with};
use super::{Account, Connection, Connections, Known, Look, Profile, Standing, Step};
use crate::app::{Load, State};
use crate::config::{Config, Dev};
use crate::timeline::Narrow;
use crate::ui::narrowing;
use crate::ui::signal::*;
use crate::ui::theme::*;

const HEAD: TextStyle = TextStyle::new(24.0, 800.0);

// ---------------------------------------------------------------- A tab with nothing in it yet

/// The demo's Prediction or Matchup, drawn as the tab draws the Viewer's own.
fn example(scope: &str, width: f32, k: Sig) -> Option<El> {
    thread_local! {
        static DEMO: OnceCell<State> = const { OnceCell::new() };
    }
    DEMO.with(|d| {
        let s = d.get_or_init(|| {
            let mut s = State::demo(Config { base: String::new(), token: None, dev: Dev::default() });
            s.ticker.on = false;
            s.preds = crate::demo::predictions().map_or(Load::Idle, Load::Ready);
            s.fantasy = crate::demo::fantasy().map_or(Load::Idle, Load::Ready);
            s
        });
        let one = if scope == "predictions" { Narrow::Prediction("pr_1".into()) } else { Narrow::Matchup("fl_mock_1".into()) };
        narrowing::phone_card(s, &one, width, k)
    })
}

/// Where a tab's own things would be: an example of them, what it takes, and what Sportsline could then do.
pub fn invite(s: &State, key: &'static str, scope: &str, f: Frame) -> El {
    let k = f.k;
    let kalshi = scope == "predictions";
    let (title, line, main, note) = if kalshi {
        (
            "Watch your bets play out",
            "Every position you hold on Kalshi, with the game it rides on.",
            Account::Kalshi,
            "Sportsline can see your positions. It can’t bet or move money. You can disconnect any time.",
        )
    } else {
        (
            "Your matchup, live",
            "See every play that moves your fantasy score.",
            Account::Espn,
            "Use either, or both. ESPN: you sign in on its own page, and Sportsline keeps that sign-in, never your password. Sleeper: just your username.",
        )
    };
    let web = s.phone.accounts.known == Known::Web;
    let card = example(scope, f.width - 32.0, k).map(|card| {
        let tag = row().h(22.0).px(9.0).center().radius(11.0).fill(k.fg).child(text("EXAMPLE").font(LABEL_3XS_BOLD).color(k.bg));
        let said = if kalshi { "An example of a Prediction" } else { "An example of a Matchup" };
        col()
            .key("example")
            .role("img")
            .label(said)
            .w_full()
            .min_w(0.0)
            .gap(10.0)
            .child(row().child(tag))
            .child(el().w_full().inert().a11y_hidden().child(card))
    });
    let words = col()
        .w_full()
        .gap(6.0)
        .child(wrapping(title).font(HEAD).color(k.fg).role("heading"))
        .child(wrapping(line).font(TextStyle::new(16.0, 400.0).lh(22.0)).color(k.muted));
    let keys = col().w_full().gap(10.0);
    let (keys, note) = if web {
        let site = format!("{}/{scope}", s.config.base);
        let key = link_key("connect-web", "Connect on the web", "Connect on the web", site, k);
        (keys.child(row().child(key)), "Connecting right here is coming soon.")
    } else {
        let name = format!("Connect {}", main.name());
        let key = wide_key("connect-main", &name, true, k).on_press(move |s: &mut State, tx: &mut Tx| super::connect(s, main, tx));
        let second = (!kalshi).then(|| {
            wide_key("connect-second", "Connect Sleeper", true, k)
                .on_press(|s: &mut State, tx: &mut Tx| super::connect(s, Account::Sleeper, tx))
        });
        (keys.child(key).children(second), note)
    };
    let note = wrapping(note).font(TEXT_SM).color(k.muted);
    let page = col().key(key).w_full().min_w(0.0).gap(20.0).pt(4.0);
    // On a small phone the key comes first, so it's there without looking for it.
    if f.height < 620.0 {
        page.child(words).child(keys).child(note).children(card)
    } else {
        page.children(card).child(words).child(keys).child(note)
    }
}

/// Accounts only the Viewer can put right, over the tab they fill.
pub fn lapsed(s: &State, scope: &str, k: Sig) -> Vec<El> {
    super::lapsed(s, scope)
        .into_iter()
        .map(|a| {
            let words = wrapping(format!("{} signed Sportsline out", a.name())).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0);
            let again = match a {
                Account::Kalshi => "lapsed-kalshi",
                Account::Espn => "lapsed-espn",
                Account::Sleeper => "lapsed-sleeper",
            };
            well(row(), k)
                .key(format!("{again}-row"))
                .role("alert")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .px(14.0)
                .py(8.0)
                .radius(18.0)
                .child(words)
                .child(nav::small_key(again, "Sign in again", k).on_press(move |s: &mut State, tx: &mut Tx| super::connect(s, a, tx)))
        })
        .collect()
}

// ---------------------------------------------------------------- An account's screen

pub fn page(s: &State, a: Account, f: Frame) -> El {
    let k = f.k;
    let l = &s.phone.accounts;
    let title = text(a.name()).font(TITLE).color(k.fg);
    let body = match &l.known {
        Known::Not => nav::waiting("your accounts", &[120.0, 50.0], k),
        Known::Failed(why) => col().child(nav::trouble("accounts-error", "Couldn’t check your accounts.", why, super::read, k)),
        Known::Web => on_the_web(s, a, k),
        Known::Yes(c) => match (l.step, c.of(a)) {
            (Step::Opening | Step::Sheet | Step::Trying | Step::Disconnecting, _) => busy(l.step, a, k),
            (Step::Key, _) => key_way(l, k),
            (Step::Done, Some(is)) if is.state != Standing::Reconnect => done(l, c, a, is, k),
            (_, Some(is)) if is.state != Standing::Reconnect && !l.replacing => standing(l, c, a, is, k),
            (_, is) => way_in(l, a, is.is_some() && !l.replacing, k),
        },
    };
    nav::screen(&format!("account-{}", a.slug()), title, None, body, f, |e| e.keyboard_dismiss_mode(rune::KeyboardDismissMode::OnDrag))
}

/// What it lets Sportsline do, said the same way for each: a tick for what it can, a cross for what it can't.
fn facts(a: Account, k: Sig) -> El {
    let all: &[(bool, &str)] = match a {
        Account::Kalshi => &[
            (true, "Sees your positions, what they cost and what they’re worth"),
            (false, "Can’t bet, sell or move money"),
            (false, "Never sees your Kalshi password. It keeps the permission to look, until you disconnect"),
        ],
        Account::Espn => &[
            (true, "Reads your leagues, rosters and scores"),
            (false, "Doesn’t touch your roster. That’s a separate switch, and it’s off"),
            (false, "Never sees your ESPN password. It keeps the sign-in, locked away, until you disconnect"),
        ],
        Account::Sleeper => &[
            (true, "Reads your leagues, rosters and scores"),
            (false, "Can’t change anything. It keeps your username, and there’s no password to give"),
        ],
    };
    let mut list = panel(k).key("account-facts").role("list");
    for (i, (can, said)) in all.iter().enumerate() {
        let mark = icon(if *can { &icons::CHECK } else { &icons::CROSS }, 14.0).color(if *can { k.fg } else { k.muted });
        list = list.child(ruled(
            row()
                .role("listitem")
                .label(said.to_string())
                .w_full()
                .min_w(0.0)
                .min_h(48.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .center_y()
                .child(mark)
                .child(wrapping(*said).font(TEXT_SM).color(k.fg).w(0.0).grow(1.0)),
            i + 1 == all.len(),
            k,
        ));
    }
    list
}

fn head(title: &str, line: Option<&str>, k: Sig) -> El {
    let c = col().w_full().gap(6.0).child(wrapping(title.to_string()).font(HEAD).color(k.fg).role("heading"));
    c.children(line.map(|t| wrapping(t.to_string()).font(TextStyle::new(16.0, 400.0).lh(22.0)).color(k.muted)))
}

fn trouble(l: &Look, k: Sig) -> Option<El> {
    Some(said_why("account-why", l.why.clone()?, k))
}

fn said_why(key: &'static str, why: String, k: Sig) -> El {
    well(row(), k)
        .key(key)
        .role("alert")
        .label(why.clone())
        .w_full()
        .min_w(0.0)
        .px(14.0)
        .py(12.0)
        .radius(14.0)
        .child(wrapping(why).font(TEXT_SM).color(k.fg).w(0.0).grow(1.0))
}

/// Not connected, or signed out by the service: the one key, and what it lets Sportsline do.
fn way_in(l: &Look, a: Account, again: bool, k: Sig) -> El {
    let title = if again { format!("Sign in to {} again", a.name()) } else { format!("Connect {}", a.name()) };
    let line = match (a, again) {
        (_, true) => "It signed Sportsline out. Nothing here is lost.",
        (Account::Kalshi, _) => "Sign in on Kalshi’s page, then tap Authorize.",
        (Account::Espn, _) => "Sign in on ESPN’s page. Your leagues come over by themselves.",
        (Account::Sleeper, _) => "Your username is all it takes.",
    };
    let body = col().w_full().gap(20.0).child(head(&title, Some(line), k)).children(trouble(l, k));
    if a == Account::Sleeper {
        let input = field(&l.username, "sleeper-name", "Sleeper username", |s| &mut s.phone.accounts.username, super::finish_sleeper, k);
        let go = wide_key("account-go", "Connect", true, k).on_press(|s: &mut State, tx: &mut Tx| {
            tx.blur();
            super::finish_sleeper(s);
        });
        return body.child(col().w_full().gap(10.0).child(input).child(go)).child(facts(a, k));
    }
    let name = if l.why.is_some() || l.other_way { "Try again".to_string() } else { format!("Sign in with {}", a.name()) };
    let mut keys = col().w_full().gap(10.0).child(wide_key("account-go", &name, true, k).on_press(super::begin));
    if a == Account::Kalshi && l.other_way {
        keys = keys.child(wide_key("account-key", "Use a key instead", false, k).on_press(super::use_key));
    }
    body.child(keys).child(facts(a, k))
}

pub fn field(of: &TextEdit, key: &'static str, name: &'static str, at: fn(&mut State) -> &mut TextEdit, go: fn(&mut State), k: Sig) -> El {
    rune::text_input(of, TextStyle::new(17.0, 500.0))
        .key(key)
        .label(name)
        .single_line()
        .autocapitalize(rune::Autocapitalize::None)
        .autocorrect(false)
        .placeholder(name, k.muted)
        .color(k.fg)
        .w_full()
        .h(50.0)
        .px(16.0)
        .py(13.0)
        .radius(14.0)
        .fill(k.well)
        .border(1.0, k.border)
        .on_edit(at)
        .on_submit(move |s: &mut State, tx: &mut Tx| {
            tx.blur();
            go(s);
        })
}

fn busy(step: Step, a: Account, k: Sig) -> El {
    let said = match (step, a) {
        (Step::Opening | Step::Sheet, _) => format!("Waiting for {}…", a.name()),
        (Step::Disconnecting, _) => format!("Disconnecting {}…", a.name()),
        (_, Account::Kalshi) => "Reading your positions…".into(),
        _ => "Finding your leagues…".into(),
    };
    let c = col()
        .key("account-busy")
        .role("status")
        .label(said.clone())
        .w_full()
        .gap(20.0)
        .child(head(&said, (step == Step::Trying).then_some("This can take a few seconds."), k))
        .child(nav::waiting(a.name(), &[72.0, 72.0], k).a11y_hidden());
    if matches!(step, Step::Opening | Step::Sheet) {
        return c.child(wide_key("account-stop", "Cancel", false, k).on_press(super::stop));
    }
    c
}

/// Three things to do, each with its own key: copy ours, make theirs, bring its ID back.
fn key_way(l: &Look, k: Sig) -> El {
    let step = |n: &str, title: &str, line: Option<&str>| {
        let words = col()
            .w_full()
            .gap(3.0)
            .child(wrapping(title.to_string()).font(TextStyle::new(17.0, 700.0)).color(k.fg))
            .children(line.map(|t| wrapping(t.to_string()).font(TEXT_SM).color(k.muted)));
        let n =
            el().size(26.0, 26.0).radius(13.0).center().fill(k.fg).child(text(n.to_string()).font(TextStyle::new(13.0, 800.0)).color(k.bg));
        row().w_full().min_w(0.0).gap(12.0).items_start().child(n).child(words.w(0.0).grow(1.0))
    };
    let one = panel(k).padding(16.0).gap(14.0);
    let copy = match &l.public_key {
        Some(_) => {
            let mark = l.copied.then(|| icon(&icons::CHECK, 16.0).color(k.fg));
            wide_key_with("key-copy", if l.copied { "Copied" } else { "Copy code" }, false, mark, k).on_press(
                |s: &mut State, tx: &mut Tx| {
                    let Some(p) = s.phone.accounts.public_key.clone() else { return };
                    tx.copy(p);
                    tx.haptic(rune::Haptic::Selection);
                    s.phone.accounts.copied = true;
                },
            )
        }
        None if l.why.is_some() => wide_key("key-again", "Get a code", false, k).on_press(super::use_key),
        None => el().w_full().h(50.0).radius(25.0).fill(k.well).role("status").label("Getting your code"),
    };
    let open = wide_key("key-open", "Open Kalshi", false, k).on_press(super::open_key_page);
    let input = field(&l.key_id, "key-id", "Key ID", |s| &mut s.phone.accounts.key_id, super::finish_key, k);
    let paste = nav::small_key("key-paste", "Paste", k).on_press(|_: &mut State, tx: &mut Tx| {
        tx.read_clipboard(|s: &mut State, c: &rune::ClipboardContent, _| {
            // Still our own code, from the first step: nothing they'd want in there.
            let t = c.text().trim();
            if !t.is_empty() && !t.contains("BEGIN") {
                s.phone.accounts.key_id = TextEdit::new(t);
                s.phone.accounts.why = None;
            } else {
                s.phone.accounts.why = Some("Copy the Key ID on Kalshi first.".into());
            }
        });
    });
    let go = wide_key("account-go", "Connect", true, k).on_press(|s: &mut State, tx: &mut Tx| {
        tx.blur();
        super::finish_key(s);
    });
    col()
        .w_full()
        .gap(16.0)
        .child(head("Use a key", Some("Three steps, all on this phone. The key can only look."), k))
        .child(one.child(step("1", "Copy this code", None)).child(copy))
        .child(
            panel(k)
                .padding(16.0)
                .gap(14.0)
                .child(step(
                    "2",
                    "Make a key on Kalshi",
                    Some("Under API Keys, tap Create key and choose your own public key. Paste the code, leave Write off, and save. Copy the Key ID, then close the page."),
                ))
                .child(open),
        )
        .child(
            panel(k)
                .padding(16.0)
                .gap(14.0)
                .child(row().w_full().gap(8.0).items_start().child(step("3", "Bring back the Key ID", None).w(0.0).grow(1.0)).child(paste))
                .child(input)
                .children(trouble(l, k))
                .child(go),
        )
}

/// It worked: what came over, and on to the tab.
fn done(l: &Look, c: &Connections, a: Account, is: &Connection, k: Sig) -> El {
    let n = c.leagues_of(a).count();
    let (title, line) = match a {
        Account::Kalshi => {
            ("Kalshi is connected".to_string(), "Your open positions are in Predictions, and update by themselves.".to_string())
        }
        _ if n == 0 => return none_found(l, c, a, is, k),
        _ => (
            format!("{} is connected", a.name()),
            format!("{} found. Turn off any you don’t want here.", if n == 1 { "1 league".into() } else { format!("{n} leagues") }),
        ),
    };
    let see = if a == Account::Kalshi { "See my Predictions" } else { "See my matchups" };
    let mut body = col()
        .key("account-done")
        .w_full()
        .gap(20.0)
        .child(el().size(56.0, 56.0).radius(28.0).center().fill(k.fg).child(icon(&icons::CHECK, 28.0).color(k.bg)))
        .child(head(&title, Some(&line), k))
        .children(leagues(c, a, k))
        .child(wide_key("account-see", see, true, k).on_press(move |s: &mut State, tx: &mut Tx| super::finish(s, a, tx)));
    body = body.children(other(c, a, k));
    body
}

/// Why there are no leagues, as far as is known: which, and what to make of it. ESPN's profile answers without the
/// sign-in, so nobody's told they're signed in.
fn why_none(a: Account, is: &Connection) -> (&'static str, String) {
    match (a, is.profile) {
        (Account::Espn, Some(Profile::None)) => (
            "No Fantasy profile",
            "ESPN has no Fantasy profile for that sign-in. If you play on ESPN, sign in again with the account your leagues are on.".into(),
        ),
        (Account::Espn, Some(Profile::Unread)) => (
            "Couldn’t check your leagues",
            "ESPN didn’t answer when Sportsline looked for them. It looks again within the hour, or when you pull down on Fantasy.".into(),
        ),
        _ => {
            ("No leagues found", format!("{} lists no leagues this season for this account. A new one shows up here by itself.", a.name()))
        }
    }
}

fn another_name(a: Account, is: &Connection) -> String {
    if is.profile == Some(Profile::None) { format!("Sign in to {} again", a.name()) } else { format!("Use another {} account", a.name()) }
}

/// Connected, and nothing came over: what's known of why, and each way on.
fn none_found(l: &Look, c: &Connections, a: Account, is: &Connection, k: Sig) -> El {
    let other = if a == Account::Espn { Account::Sleeper } else { Account::Espn };
    let (title, line) = why_none(a, is);
    let mut keys = col().w_full().gap(10.0).child(wide_key("account-another", &another_name(a, is), true, k).on_press(super::another));
    if c.of(other).is_none() {
        keys = keys.child(
            wide_key("account-other", &format!("Connect {}", other.name()), false, k)
                .on_press(move |s: &mut State, tx: &mut Tx| super::switch_to(s, other, tx)),
        );
    }
    col().key("account-none").w_full().gap(20.0).child(head(title, Some(&line), k)).child(keys).children(add_league(l, c, k))
}

/// A league by its link, for one that didn't come over by itself. Not offered by a server that can't.
pub fn add_league(l: &Look, c: &Connections, k: Sig) -> Option<El> {
    if !c.adds_leagues || (c.espn.is_none() && c.sleeper.is_none()) {
        return None;
    }
    let paste = nav::small_key("link-paste", "Paste", k).on_press(|_: &mut State, tx: &mut Tx| {
        tx.read_clipboard(|s: &mut State, c: &rune::ClipboardContent, _| {
            let t = c.text().trim();
            let link = &mut s.phone.accounts.link;
            if t.is_empty() {
                link.why = Some("There’s no link to paste. Copy the league’s first.".into());
            } else {
                (link.url, link.why) = (TextEdit::new(t), None);
            }
        });
    });
    let input = field(&l.link.url, "league-link", "League link", |s| &mut s.phone.accounts.link.url, super::add_league, k);
    let go = if l.link.adding {
        wide_key("link-add", "Adding…", false, k).role("status")
    } else {
        wide_key("link-add", "Add league", false, k).on_press(|s: &mut State, tx: &mut Tx| {
            tx.blur();
            super::add_league(s);
        })
    };
    let words = head_small("Add a league by its link", "From its page on ESPN or Sleeper, or an invite shared from ESPN’s app.", k);
    Some(
        panel(k)
            .key("add-league")
            .padding(16.0)
            .gap(14.0)
            .child(row().w_full().min_w(0.0).gap(8.0).items_start().child(words.w(0.0).grow(1.0)).child(paste))
            .child(input)
            .children(l.link.why.clone().map(|why| said_why("link-why", why, k)))
            .child(go),
    )
}

fn leagues(c: &Connections, a: Account, k: Sig) -> Option<El> {
    let all: Vec<_> = c.leagues_of(a).collect();
    if all.is_empty() {
        return None;
    }
    let n = all.len();
    let mut list = panel(k).key("account-leagues").role("list").label("Your leagues");
    for (i, l) in all.into_iter().enumerate() {
        let (id, on) = (l.id.clone(), l.enabled);
        let flip = switch(format!("league-on-{id}"), &l.name, on, move |s| super::switch_league(s, &id, !on), k);
        list = list.child(ruled(
            row().w_full().min_w(0.0).pl(16.0).center_y().child(fantasy::league_mark(&l.sport, 20.0)).child(flip.w(0.0).grow(1.0)),
            i + 1 == n,
            k,
        ));
    }
    Some(list)
}

/// ESPN's other, or Sleeper's, while it isn't connected.
fn other(c: &Connections, a: Account, k: Sig) -> Option<El> {
    let other = match a {
        Account::Espn => Account::Sleeper,
        Account::Sleeper => Account::Espn,
        Account::Kalshi => return None,
    };
    c.of(other).is_none().then(|| {
        wide_key("account-other", &format!("Connect {} too", other.name()), false, k)
            .on_press(move |s: &mut State, tx: &mut Tx| super::switch_to(s, other, tx))
    })
}

/// Connected: how it stands, what it does here, and the way out.
fn standing(l: &Look, c: &Connections, a: Account, is: &Connection, k: Sig) -> El {
    let (light, said, under) = match is.state {
        Standing::Ok => (k.gain, "Connected", is.username.as_ref().map(|u| format!("@{u}"))),
        _ => (k.negative, "Not answering", Some(format!("{} is having trouble. It’s tried again by itself.", a.name()))),
    };
    let head = panel(k).child(
        row().w_full().min_w(0.0).px(16.0).py(14.0).gap(12.0).center_y().child(el().size(10.0, 10.0).radius(5.0).fill(light)).child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(wrapping(said).font(TextStyle::new(17.0, 700.0)).color(k.fg))
                .children(under.map(|t| wrapping(t).font(TEXT_SM).color(k.muted))),
        ),
    );
    let mut body = col().key("account-standing").w_full().gap(20.0).child(head).children(trouble(l, k));
    if a != Account::Kalshi {
        body = body.child(match leagues(c, a, k) {
            Some(list) => col().w_full().gap(6.0).child(section_label("Leagues", None, None, k)).child(list),
            None => {
                let (title, line) = why_none(a, is);
                head_small(title, &line, k).key("account-none")
            }
        });
        if c.leagues_of(a).next().is_none() && a == Account::Espn {
            let again = wide_key("account-another", &another_name(a, is), true, k).on_press(super::another);
            body = body.child(again);
        }
        body = body.children(add_league(l, c, k));
    }
    body = body.child(match a {
        // What was switched on elsewhere isn't denied here.
        Account::Kalshi if is.trade_key => wrapping("Cash out is on. You turned it on with its own key.").font(TEXT_SM).color(k.muted),
        Account::Espn if is.moves_enabled => wrapping("Roster moves are on.").font(TEXT_SM).color(k.muted),
        _ => facts(a, k),
    });
    if a == Account::Espn && c.reconnects && l.step != Step::Leaving && c.leagues_of(a).next().is_some() {
        body = body
            .child(wide_key("account-again", "Sign in to ESPN again", false, k).on_press(super::again))
            .child(wrapping("Keeps your leagues and everything with them.").font(TEXT_SM).color(k.muted));
    }
    let out = match l.step {
        Step::Leaving => {
            let goes = match a {
                Account::Kalshi => "Sportsline forgets your Kalshi sign-in and your Predictions. Nothing changes on Kalshi.",
                Account::Espn => {
                    "Sportsline deletes your ESPN sign-in and leagues, and what ESPN can’t give back: your Who Has? answers, the moves you made here and your Matchups’ score charts. Connecting again brings back only the leagues. Nothing changes on ESPN."
                }
                Account::Sleeper => {
                    "Sportsline deletes your username and leagues, and what Sleeper can’t give back: your Who Has? answers and your Matchups’ score charts. Connecting again brings back only the leagues. Nothing changes on Sleeper."
                }
            };
            panel(k)
                .key("account-leaving")
                .padding(16.0)
                .gap(14.0)
                .child(head_small(&format!("Disconnect {}?", a.name()), goes, k))
                .child(wide_key("account-leave-yes", "Disconnect", true, k).on_press(super::disconnect))
                .child(wide_key("account-leave-no", "Keep it", false, k).on_press(super::stop))
        }
        _ => wide_key("account-leave", &format!("Disconnect {}", a.name()), false, k)
            .on_press(|s: &mut State| s.phone.accounts.step = Step::Leaving),
    };
    body.children(other(c, a, k)).child(out)
}

fn head_small(title: &str, line: &str, k: Sig) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(wrapping(title.to_string()).font(TextStyle::new(17.0, 700.0)).color(k.fg))
        .child(wrapping(line.to_string()).font(TEXT_SM).color(k.muted))
}

/// The server can't do it from here yet.
fn on_the_web(s: &State, a: Account, k: Sig) -> El {
    let site = format!("{}/{}", s.config.base, a.scope());
    col()
        .w_full()
        .gap(20.0)
        .child(head(a.name(), Some("Connecting from the app is coming soon. For now it’s done on the web."), k))
        .child(row().child(link_key("connect-web", "Open the web", &format!("{} on the web", a.name()), site, k)))
}

/// The three accounts, for Settings: each opens its own screen.
pub fn rows(s: &State, k: Sig) -> El {
    let mut list = panel(k).key("accounts");
    for (i, a) in Account::ALL.into_iter().enumerate() {
        let said = match &s.phone.accounts.known {
            Known::Yes(c) => match c.of(a).map(|c| c.state) {
                Some(Standing::Ok) => "Connected",
                Some(Standing::Reconnect) => "Sign in again",
                Some(Standing::Trouble) => "Not answering",
                None => "Not connected",
            },
            _ => "",
        };
        list = list.child(ruled(row_of(a, said, k), i == 2, k));
    }
    list
}

pub fn row_of(a: Account, said: &str, k: Sig) -> El {
    let key = match a {
        Account::Kalshi => "to-kalshi",
        Account::Espn => "to-espn",
        Account::Sleeper => "to-sleeper",
    };
    row()
        .key(key)
        .role("button")
        .label(if said.is_empty() { a.name().to_string() } else { format!("{}. {said}", a.name()) })
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH + 8.0)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(text(a.name()).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
        .child(text(said.to_string()).font(TEXT_SM).color(k.muted))
        .child(icon(&icons::CHEVRON_RIGHT, 16.0).color(k.muted))
        .on_press(move |s: &mut State, tx: &mut Tx| super::open(s, a, tx))
}
