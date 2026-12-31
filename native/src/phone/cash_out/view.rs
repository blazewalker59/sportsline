//! What cash out looks like: its key on a Prediction, a sale still being checked, and the sheet.

use chrono::Utc;
use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};

use super::super::kalshi::{choice, facts, figure, find, link_key, title};
use super::super::nav::waiting;
use super::super::{Frame, TOUCH, icons, wide_key};
use super::sale::{MINUTE, Over, SECOND, Sale, now, reckon};
use super::{Held, Stage, Unlock, ask_once_more, check_and_unlock, close, confirm_asked, open, pick_count, press, release, seen, words};
use crate::api::accounts::Prediction;
use crate::app::State;
use crate::app::extras::CountMode;
use crate::cashout::{self, Phase, cents};
use crate::ui::format::{money, num, plural};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// 60, or 12.50.
fn count(n: f64) -> String {
    if n.fract() == 0.0 { num(n) } else { format!("{n:.2}") }
}

fn contracts(n: f64) -> String {
    format!("{} {}", count(n), plural(n, "contract", "contracts"))
}

// ---------------------------------------------------------------- On the Predictions screens

/// Cash out, on an open Prediction; while a sale of it is unsettled, the way to that instead.
pub fn key(s: &State, p: &Prediction, k: Sig) -> El {
    let id = p.id.clone();
    let lock = s.phone.sales.lock(&p.id);
    let combo = p.kind == "combo";
    let (name, said) = match (lock, p.value.filter(|_| p.price_age(chrono::Utc::now()).is_none())) {
        (Some(_), _) => ("Checking…".to_string(), "Checking a sale with Kalshi".to_string()),
        (_, Some(v)) => (format!("Cash out {}{}", if combo { "≈ " } else { "" }, money(v)), format!("Cash out, about {}", money(v))),
        _ => ("Cash out".into(), "Cash out".into()),
    };
    let e = row()
        .key(if lock.is_some() { "cash-out-checking" } else { "cash-out" })
        .role("button")
        .label(said)
        .focusable(true)
        .w_full()
        .min_h(48.0)
        .px(8.0)
        .gap(8.0)
        .center()
        .radius(25.0)
        .press_scale(0.98)
        .on_press(move |s: &mut State| open(s, &id));
    let words = |ink| text(name).font(TextStyle::new(15.0, 700.0)).color(ink);
    if lock.is_some() { key_cap(e, false, k).child(led_ink(k)).child(words(k.fg)) } else { e.fill(k.fg).child(words(k.bg)) }
}

/// Sales that need looking at: one still being checked, or an outcome not yet read. `of` one
/// Prediction, else every one.
pub fn rows(s: &State, of: Option<&str>, k: Sig) -> Option<El> {
    let mut c = col().key("sales").w_full().min_w(0.0).gap(8.0);
    let mut any = false;
    // Not the one whose sheet is up: it says so itself.
    let up = s.phone.sales.open.as_ref();
    for h in s.phone.sales.mine().filter(|h| of.is_none_or(|id| h.sale.prediction_id == id) && up != Some(&h.sale.cash_out_id)) {
        let (head, line) = match &h.stage {
            Stage::Over(o) => words(o),
            _ if !h.locks() => continue,
            Stage::Sending => ("Selling…", String::new()),
            Stage::Checking if h.sale.age(now()) < super::sale::CHECK_FOR => ("Checking a sale with Kalshi", String::new()),
            Stage::Checking => ("Couldn’t confirm a sale", String::new()),
        };
        any = true;
        let id = h.sale.cash_out_id.clone();
        let line = if line.is_empty() { h.sale.title.clone() } else { line };
        let mut words = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0);
        words = words.child(wrapping(head).font(TEXT_SM_SEMI).color(k.fg)).child(wrapping(line).font(TEXT_XS).color(k.muted));
        c = c.child(
            well(row(), k)
                .key(format!("sale-{id}"))
                .role("button")
                .label(format!("{head}. {}", h.sale.title))
                .focusable(true)
                .w_full()
                .min_w(0.0)
                .min_h(56.0)
                .px(14.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .radius(18.0)
                .press_scale(0.99)
                .child(if matches!(h.stage, Stage::Over(_)) { led_off(k) } else { led_ink(k) })
                .child(words)
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted))
                .on_press(move |s: &mut State| s.phone.sales.open = Some(id.clone())),
        );
    }
    any.then_some(c)
}

// ---------------------------------------------------------------- The sheet

/// The price and its hold, or the sale that came of it.
pub fn sheet(s: &State, f: Frame) -> Option<El> {
    let (body, foot) = match s.phone.sales.open.as_ref().and_then(|id| s.phone.sales.get(id)) {
        Some(h) => sale_sheet(s, h, f),
        None => quote_sheet(s, f)?,
    };
    let k = f.k;
    let shut = el()
        .key("cash-out-close")
        .role("button")
        .label("Close")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .mr(-10.0)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(close);
    let head = row().w_full().center_y().justify_between().child(text("Cash out").font(TITLE).color(k.fg)).child(shut);
    // The keys stay put; what's over them scrolls when a small phone or large text needs it.
    let feet = foot.len() as f32 * 62.0;
    let room = (f.height - f.top - f.bottom - 100.0 - feet).max(46.0);
    let feed = col().key("cash-out-scroll").w_full().max_h(room).min_h(0.0).child(body).scroll(ScrollSpec::default());
    let all = col().w_full().min_w(0.0).gap(12.0).child(head).child(feed).children(foot);
    Some(super::super::sheet("cash-out-sheet", "Cash out", f, all, close))
}

/// What's being sold.
fn what(side: &str, name: &str, k: Sig) -> El {
    title(side, name, TextStyle::new(15.0, 600.0).lh(20.0), k).key("cash-out-what")
}

fn card(key: &'static str, head: &str, lit: Option<bool>, k: Sig) -> El {
    let mut r = row().gap(8.0).center_y();
    if let Some(on) = lit {
        r = r.child(if on { led_ink(k) } else { led_off(k) });
    }
    well(col(), k).key(key).role("status").w_full().min_w(0.0).padding(16.0).gap(10.0).radius(18.0).child(r.child(label(head, k)))
}

fn says(t: impl Into<String>, k: Sig) -> El {
    wrapping(t.into()).font(TEXT_SM).color(k.fg)
}

fn quiet(t: impl Into<String>, k: Sig) -> El {
    wrapping(t.into()).font(TEXT_XS).color(k.muted)
}

fn again(name: &str, k: Sig) -> El {
    wide_key("cash-out-again", name, false, k).on_press(|s: &mut State| s.requote())
}

fn kalshi_key(id: &str, k: Sig) -> El {
    let id = id.to_string();
    wide_key("cash-out-kalshi", "Open in Kalshi ↗", false, k)
        .role("link")
        .label("Open in Kalshi")
        .on_press(move |s: &mut State, tx: &mut Tx| super::super::ask::open_market(s, &id, tx))
}

/// The switch is off, or there's no trade key: both are turned on on the web.
fn agents_page(s: &State, head: String, name: &str, k: Sig) -> El {
    let site = format!("{}/agents", s.config.base);
    well(row(), k)
        .key("cash-out-switch")
        .role("status")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .px(14.0)
        .py(8.0)
        .radius(18.0)
        .child(wrapping(head).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
        .child(link_key("agents-page", name, &format!("{name} on the web"), site, k))
}

fn switch_off(s: &State, k: Sig) -> El {
    agents_page(s, format!("Cash out is off for this {}", crate::api::DEVICE), "Turn on", k)
}

fn quote_sheet(s: &State, f: Frame) -> Option<(El, Vec<El>)> {
    let k = f.k;
    let flow = &s.cash.as_ref()?.flow;
    let mut body = col().w_full().min_w(0.0).gap(12.0);
    if let Some(p) = find(s, &flow.prediction_id) {
        body = body.child(what(&p.side, &p.title, k));
    }
    let at = Utc::now();
    let blocked = s.sell_blocked();
    let left = flow.seconds_left(at).unwrap_or(0);
    let price_of = |p: Price| proceeds(p, f);
    Some(match &flow.phase {
        Phase::Quoting => {
            (body.child(waiting(if flow.combo { "Kalshi’s market makers" } else { "Kalshi’s price" }, &[150.0, 52.0], k)), vec![])
        }
        // A number not yet priced: no price is shown for another count.
        Phase::Single { .. } | Phase::Asking { .. } if blocked.is_some() => (
            body.child(picker(s, k)).child(quiet(blocked.unwrap_or_default(), k).key("cash-out-blocked")),
            vec![wide_key("cash-out-price", "Get price", true, k).on_press(|s: &mut State, tx: &mut Tx| {
                s.quote_typed_count();
                tx.blur();
            })],
        ),
        Phase::Single { quote, count, side, .. } => (
            body.child(price_of(Price {
                net: quote.net,
                fees: quote.fees,
                price: quote.price,
                count: *count,
                side,
                note: Some(format!("Sells at {} or better.", cents(quote.limit_price))),
                time: format!("Price good for {left}s"),
                share: left as f64 / 30.0,
            }))
            .child(picker(s, k)),
            vec![hold_key(s, false, "Hold to cash out", format!("Sell {} at {}", contracts(*count), cents(quote.price)), f)],
        ),
        Phase::Asking { quote: Some(q), count, side, since, expires, .. } => (
            body.child(price_of(Price {
                net: q.net,
                fees: q.fees,
                price: q.price,
                count: *count,
                side,
                note: None,
                time: format!("Quotes open for {}:{:02}", left / 60, left % 60),
                share: left as f64 / (*expires - *since).num_seconds().max(1) as f64,
            }))
            .child(picker(s, k)),
            vec![hold_key(
                s,
                false,
                &format!("Hold to sell at {}", cents(q.price)),
                format!("Sell {} at {}", contracts(*count), cents(q.price)),
                f,
            )],
        ),
        Phase::Asking { quote: None, since, .. } => {
            let waited = (at - *since).num_milliseconds() as f64 / 1000.0 / cashout::QUOTE_WAIT_SECS as f64;
            let c = card("cash-out-asking", "Asking Kalshi’s market makers", Some(true), k)
                .child(segmented_meter(waited.clamp(0.0, 1.0), 24, true, k).label("Waiting for a price"));
            (body.child(c).child(picker(s, k)), vec![])
        }
        // A sale has its own sheet from the hold on; these are never shown.
        Phase::Selling { .. } | Phase::Checking { .. } | Phase::Done(_) => (body, vec![]),
        Phase::Moved { message } => {
            (body.child(card("cash-out-moved", "Not sold", Some(false), k).child(says(message.clone(), k))), vec![again("Look again", k)])
        }
        Phase::Expired => (
            body.child(card("cash-out-expired", "Price expired", Some(false), k).child(says("That price ran out. Nothing was sold.", k))),
            vec![again("Get a new price", k)],
        ),
        Phase::NoPrice => (
            body.child(
                card("cash-out-no-price", "No price came in", Some(false), k)
                    .child(says("No market maker made an offer. Nothing was sold.", k)),
            ),
            vec![again("Ask again", k)],
        ),
        Phase::MissingScope(_) => (body.child(switch_off(s, k)), vec![]),
        Phase::Problem(why) if why.contains("trade key") => {
            (body.child(agents_page(s, "Cash out needs a Kalshi trade key".into(), "Connect", k)), vec![])
        }
        // The demo account Apple's reviewers use sells nothing, however often it's asked.
        Phase::Problem(why) if s.phone.door.is_demo => {
            (body.child(card("cash-out-demo", "Not in the demo", None, k).child(says(why.clone(), k))), vec![])
        }
        Phase::Problem(why) => (
            body.child(card("cash-out-problem", "Can’t cash out now", Some(false), k).child(says(why.clone(), k))),
            vec![again("Try again", k)],
        ),
    })
}

struct Price<'a> {
    net: f64,
    fees: f64,
    price: f64,
    count: f64,
    side: &'a str,
    note: Option<String>,
    /// How long it's good for, in words and as a share of the whole.
    time: String,
    share: f64,
}

fn fact(t: String, k: Sig) -> El {
    text(t.clone()).label(t).font(TextStyle::new(16.0, 600.0).features("\"tnum\"")).color(k.fg)
}

/// What it would bring, large, with the arithmetic under it.
fn proceeds(p: Price, f: Frame) -> El {
    let k = f.k;
    let sell = format!("{} {}", count(p.count), p.side.to_uppercase());
    well(col(), k)
        .key("cash-out-proceeds")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .radius(18.0)
        .child(label("You get about", k).a11y_hidden())
        .child(figure(money(p.net), 52.0, f.width - 66.0).key("cash-out-net").label(format!("You get about {}", money(p.net))).color(k.fg))
        .child(facts(
            vec![("Sell", fact(sell, k), None), ("At", fact(cents(p.price), k), None), ("Fees", fact(money(p.fees), k), None)],
            f,
            k,
        ))
        .children(p.note.map(|n| quiet(n, k)))
        .child(
            col()
                .w_full()
                .gap(5.0)
                .child(segmented_meter(p.share.clamp(0.0, 1.0), 24, true, k).label(p.time.clone()))
                .child(label(p.time, k)),
        )
}

/// All, half, or a number.
fn picker(s: &State, k: Sig) -> El {
    let held = s.held().unwrap_or(0.0);
    let mode = s.cash.as_ref().map_or(CountMode::All, |c| c.count);
    let half = (held / 2.0).floor();
    let (all, half_name) = (format!("All {}", count(held)), format!("Half {}", count(half)));
    let mut options = vec![(CountMode::All, all.as_str())];
    if half >= 1.0 {
        options.push((CountMode::Half, half_name.as_str()));
    }
    options.push((CountMode::Custom, "Number"));
    let mut c = col().w_full().min_w(0.0).gap(8.0).child(choice("cash-out-count", "How many to sell", &options, mode, pick_count, k));
    if mode == CountMode::Custom {
        c = c.child(
            well(row(), k)
                .key("cash-out-number")
                .w_full()
                .min_w(0.0)
                .min_h(TOUCH)
                .px(14.0)
                .gap(8.0)
                .center_y()
                .radius(12.0)
                .child(label("Contracts", k))
                .child(
                    rune::text_input(&s.more.cash_count, TextStyle::new(17.0, 600.0))
                        .key("cash-out-input")
                        .label("Contracts to sell")
                        .single_line()
                        .input_mode(rune::InputMode::Decimal)
                        .placeholder("0", k.muted)
                        .color(k.fg)
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .on_edit(|s: &mut State| &mut s.more.cash_count)
                        .on_submit(|s: &mut State, _| s.quote_typed_count()),
                )
                .child(label(format!("of {}", count(held)), k)),
        );
    }
    c
}

// ---------------------------------------------------------------- The key that's held

const DOTS: usize = 24;

/// Held down until its ring closes (HoldKey.tsx). `asks`: what VoiceOver is asked before "yes".
fn hold_key(s: &State, unlocking: bool, name: &str, asks: String, f: Frame) -> El {
    let k = f.k;
    if s.phone.sales.asking {
        let (yes, no) = if unlocking { ("Yes, unlock", "Not yet") } else { ("Yes, sell", "No") };
        return col()
            .key("hold-asks")
            .role("group")
            .label(format!("{asks}?"))
            .w_full()
            .gap(8.0)
            .child(says(format!("{asks}?"), k))
            .child(wide_key("hold-yes", yes, true, k).on_press(confirm_asked))
            .child(wide_key("hold-no", no, false, k).on_press(|s: &mut State| s.phone.sales.asking = false));
    }
    let progress = s.phone.sales.progress(unlocking);
    let lit = (progress * DOTS as f32).round() as usize;
    let mut ring = el().size(28.0, 28.0);
    for i in 0..DOTS {
        let a = i as f32 / DOTS as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let ink = if i < lit { signal() } else { k.bg.alpha(0.3) };
        ring = ring.child(el().absolute(14.0 + 11.0 * a.cos() - 1.4, 14.0 + 11.0 * a.sin() - 1.4).size(2.8, 2.8).radius(1.4).fill(ink));
    }
    let key = row()
        .key("hold-confirm")
        .role("button")
        .label(format!("{asks}. {name}"))
        .focusable(true)
        .w_full()
        .min_h(54.0)
        .px(16.0)
        .gap(12.0)
        .center()
        .radius(27.0)
        .fill(k.fg)
        .a11y_actions(&[rune::a11y::Action::Click])
        .child(ring)
        .child(text(name.to_string()).font(TextStyle::new(16.0, 700.0)).color(k.bg))
        .on_drag(|s: &mut State, d: &mut rune::Drag, tx: &mut Tx| match d.phase {
            rune::Phase::Down => press(s, tx),
            rune::Phase::Up => release(s),
            // Off the key: let go. (A finger rocks a little; that's still on it.)
            rune::Phase::Move if d.x < -24.0 || d.y < -24.0 || d.x > d.w + 24.0 || d.y > d.h + 24.0 => release(s),
            rune::Phase::Move => {}
        });
    // VoiceOver's press: a finger's tap never gets here.
    col().w_full().child(key).on_a11y_action(|s: &mut State, _, action, _| {
        let pressed = action == rune::a11y::Action::Click;
        if pressed {
            ask_once_more(s);
        }
        pressed
    })
}

// ---------------------------------------------------------------- A sale, from the hold on

fn sale_sheet(s: &State, h: &Held, f: Frame) -> (El, Vec<El>) {
    let k = f.k;
    let p = &h.sale;
    let body = col().w_full().min_w(0.0).gap(12.0).child(what(&p.side, &p.title, k));
    match &h.stage {
        Stage::Sending => {
            let c =
                card("sale-sending", "Selling…", Some(true), k).child(says(format!("{} at {}.", contracts(p.count), cents(p.price)), k));
            (body.child(c), vec![])
        }
        Stage::Checking if p.unlocked_at.is_some() => (body.child(says("You unlocked this one.", k)), vec![]),
        Stage::Checking => checking(s, h, body, f),
        Stage::Over(o) => over(s, h, o, body, f),
    }
}

fn over(s: &State, h: &Held, o: &Over, body: El, f: Frame) -> (El, Vec<El>) {
    let k = f.k;
    if *o == Over::NoSwitch {
        return (body.child(switch_off(s, k)).child(quiet("Nothing was sold.", k)), vec![done(k)]);
    }
    let (head, line) = words(o);
    let got = match o {
        Over::Record(c) if matches!(c.status.as_str(), "filled" | "partial") => cashout::proceeds(c),
        _ => None,
    };
    let mut c = card("sale-outcome", head, Some(got.is_some()), k);
    if let Some(d) = got {
        c = c.child(figure(money(d), 52.0, f.width - 66.0).key("sale-got").color(k.fg));
    }
    c = c.child(says(line, k));
    if got.is_some() {
        c = c.child(quiet("After fees.", k));
    }
    let mut foot = vec![];
    let still = find(s, &h.sale.prediction_id).is_some_and(|p| p.status == "open");
    if got.is_none() && still {
        let (id, prediction) = (h.sale.cash_out_id.clone(), h.sale.prediction_id.clone());
        foot.push(wide_key("cash-out-look-again", "Look again", false, k).on_press(move |s: &mut State| {
            seen(s, &id);
            open(s, &prediction);
        }));
    }
    foot.push(done(k));
    (body.child(c), foot)
}

fn done(k: Sig) -> El {
    wide_key("cash-out-done", "Done", true, k).on_press(close)
}

/// No answer yet: checking, then couldn't confirm, then the way out.
fn checking(s: &State, h: &Held, body: El, f: Frame) -> (El, Vec<El>) {
    let k = f.k;
    let p = &h.sale;
    let age = p.age(now());
    let tried = tried(p);
    if age < super::sale::CHECK_FOR {
        let c = card("sale-checking", "Checking with Kalshi", Some(true), k)
            .child(says("No answer yet, so it may have sold. Cash out is locked until this settles.", k))
            .child(quiet(tried, k));
        return (body.child(c), vec![kalshi_key(&p.prediction_id, k)]);
    }
    let couldnt = |more: String| {
        card("sale-unconfirmed", "Couldn’t confirm", Some(false), k)
            .child(says("It may have sold. Cash out is locked until this settles.", k))
            .child(quiet(more, k))
    };
    if !p.can_unlock(now()) {
        let left = (super::sale::UNLOCK_AFTER - age + MINUTE - SECOND) / MINUTE;
        let when = format!("{tried} You can check and unlock it in {left} {}.", plural(left as f64, "minute", "minutes"));
        return (body.child(couldnt(when)), vec![kalshi_key(&p.prediction_id, k)]);
    }
    let check = |name: &str| wide_key("check-and-unlock", name, true, k).on_press(check_and_unlock);
    match &h.unlock {
        Unlock::No => {
            let c = couldnt(tried);
            (body.child(c), vec![kalshi_key(&p.prediction_id, k), check("Check and unlock")])
        }
        Unlock::Reading => (body.child(waiting("what Kalshi shows now", &[150.0], k)), vec![]),
        Unlock::Cant(why) => {
            let c = card("unlock-cant", "Still locked", Some(false), k).child(says(why.clone(), k));
            (body.child(c), vec![kalshi_key(&p.prediction_id, k), check("Check again")])
        }
        Unlock::Shown(shown, at) => {
            let c = card("unlock-shown", "What Kalshi shows", Some(true), k)
                .child(facts(
                    vec![
                        ("Held before", fact(count(p.held), k), None),
                        ("Tried to sell", fact(count(p.count), k), None),
                        ("Held now", fact(count(*shown), k), None),
                    ],
                    f,
                    k,
                ))
                .child(says(reckon(p, *shown), k).key("unlock-reckon"));
            if !(0..super::sale::POSITION_GOOD_FOR).contains(&(now() - at)) {
                let c = c.child(quiet("That was read over a minute ago.", k));
                return (body.child(c), vec![kalshi_key(&p.prediction_id, k), check("Check again")]);
            }
            let c = c.child(says("Look for this sale on Kalshi first.", k));
            (body.child(c), vec![kalshi_key(&p.prediction_id, k), hold_key(s, true, "I’ve checked Kalshi", "Unlock Cash out".into(), f)])
        }
    }
}

fn tried(p: &Sale) -> String {
    let at = chrono::DateTime::from_timestamp_millis(p.sent_at).map(|t| t.with_timezone(&chrono::Local).format("%-I:%M %p").to_string());
    format!("{} at {}{}.", contracts(p.count), cents(p.price), at.map(|t| format!(", {t}")).unwrap_or_default())
}
