//! The action UI: the cash-out sheet (the web's CashOutSheet), Agents' trades (the Agents page's
//! "Waiting for you"), roster moves and Available players, Follows and Reactions, League
//! settings, and the cards that say a scope is off for this Mac.

use std::time::Instant;

use chrono::{DateTime, Utc};
use rune::{Color, El, Phase as Press, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error};
use crate::api::League;
use crate::api::accounts::Prediction;
use crate::api::actions::{
    CLAIM_EFFECT, FantasyPlayers, MoveDraft, MoveOptions, REACTIONS, Scope, TradeProposal, Trading, goes_to_waivers,
};
use crate::app::act::{HOLD, MoveState, move_outcome, pending};
use crate::app::extras::CountMode;
use crate::app::{Load, State};
use crate::cashout::{self, Phase};

// ---------------------------------------------------------------- Shared

/// "This Mac can't do that yet": the switch's name and the Agents page.
pub fn scope_card(s: &State, scope: Scope, what: &str, k: Sig) -> El {
    let url = format!("{}/agents", s.config.base);
    card(k)
        .key(match scope {
            Scope::Trade => "scope-trade",
            Scope::Roster => "scope-roster",
            _ => "scope-account",
        })
        .child(text("TURNED OFF FOR THIS MAC").font(LABEL).color(k.muted))
        .child(wrapping(format!("{what} Turn on “{}” for this Mac on the web’s Agents page.", scope.switch_name())).font(SMALL).color(k.fg))
        .child(row().child(button("open-agents", "Open the Agents page", false, k).on_press(move |_: &mut State, tx: &mut rune::Tx| {
            if let Err(e) = tx.open_url(&url) {
                crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
            }
        })))
}

/// A message about an action, across the bottom, until dismissed.
pub fn notice_bar(s: &State, k: Sig) -> Option<El> {
    let n = s.notice.as_ref()?;
    let mut r = row()
        .key("notice")
        .role("status")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .center_y()
        .px(16.0)
        .py(10.0)
        .fill(k.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
        .child(wrapping(n.text.clone()).font(SMALL).color(k.fg).w(0.0).grow(1.0));
    if n.scope.is_some() {
        let url = format!("{}/agents", s.config.base);
        r = r.child(pill("notice-agents", "AGENTS PAGE ↗", k).on_press(move |_: &mut State, tx: &mut rune::Tx| {
            let _ = tx.open_url(&url);
        }));
    }
    Some(r.child(pill("notice-close", "×", k).label("Dismiss").on_press(|s: &mut State| s.notice = None)))
}

/// A modal sheet over the window: dimmed backdrop, the card centred.
pub fn modal(key: &'static str, title: &str, body: El, ui: Ui, close: fn(&mut State)) -> El {
    modal_w(key, title, body, ui, close, 440.0)
}

/// [`modal`] with its card `width` wide (at most the window less a margin).
pub fn modal_w(key: &'static str, title: &str, body: El, ui: Ui, close: fn(&mut State), width: f32) -> El {
    let k = ui.k;
    let card = col()
        .key(key)
        .role("dialog")
        .label(title.to_string())
        .w(width)
        .max_w(ui.width - 32.0)
        .min_w(0.0)
        .padding(20.0)
        .gap(14.0)
        .radius(22.0)
        .fill(k.bg)
        .border(1.0, k.border)
        .shadow(18.0, 40.0, Color::BLACK.alpha(0.45))
        .child(
            row()
                .w_full()
                .center_y()
                .child(text(title.to_uppercase()).font(LABEL).color(k.fg).w(0.0).grow(1.0))
                .child(pill("sheet-close", "CLOSE ×", k).label("Close").focus_ring(2.0, 2.0, signal()).on_press(close)),
        )
        .child(body);
    // Focus stays in the sheet while it's open (Tab cycles inside; Esc closes it and hands focus
    // back to what opened it).
    col().key("sheet-layer").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45)).center().child(card.modal(false, close))
}

fn label_value(label: &str, value: String, k: Sig) -> El {
    col()
        .gap(3.0)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(label.to_string()).font(LABEL_LIGHT).color(k.muted))
        .child(text(value).font(BODY_BOLD).color(k.fg).truncate())
}

// ---------------------------------------------------------------- Cash out

/// Kalshi's page for a Prediction (the web's KalshiActions): a single's event, else (a Combo,
/// or no event known) the Viewer's portfolio, where Combos live.
pub fn kalshi_url(p: &Prediction) -> String {
    let event = if p.kind == "single" { p.legs.first().and_then(|l| l.event_ticker.as_deref()) } else { None };
    match event.and_then(|e| e.split('-').next().map(|series| (series, e))) {
        Some((series, e)) if !series.is_empty() => format!("https://kalshi.com/markets/{}/{}", series.to_lowercase(), e.to_lowercase()),
        _ => "https://kalshi.com/portfolio".into(),
    }
}

/// The Prediction pane's keys: Open in Kalshi, and Cash out ≈ $28.40 (open ones).
pub fn kalshi_actions(p: &Prediction, open: bool, k: Sig) -> El {
    let url = kalshi_url(p);
    let market = !url.ends_with("/portfolio");
    let kalshi = text("Open in Kalshi ↗")
        .key("open-kalshi")
        .role("link")
        .label(if market { "Open this market in Kalshi" } else { "Open your Kalshi portfolio" })
        .focusable(true)
        .focus_ring(2.0, 2.0, signal())
        .font(BODY_BOLD)
        .color(k.fg)
        .w(0.0)
        .grow(1.0)
        .align(rune::Align::Center)
        .px(16.0)
        .py(12.0)
        .radius(12.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .press_scale(0.98)
        .on_press(move |_: &mut State, tx: &mut rune::Tx| {
            if let Err(e) = tx.open_url(&url) {
                crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
            }
        });
    let mut r = row().key("kalshi-actions").w_full().gap(10.0).child(kalshi);
    if open {
        r = r.child(cash_out_key(p, k).w(0.0).grow(1.0));
    }
    r
}

/// Cash out ≈ $28.40: opens the sheet (also C); the hold key takes focus when its price shows.
pub fn cash_out_key(p: &Prediction, k: Sig) -> El {
    let combo = p.kind == "combo";
    let value = p.value.map(|v| format!("  {}{}", if combo { "≈ " } else { "" }, money(v))).unwrap_or_default();
    let id = p.id.clone();
    let key = row()
        .key("cash-out")
        .role("button")
        .label("Cash out")
        .focusable(true)
        .focus_ring(2.0, 2.0, signal())
        .press_on_return()
        .center()
        .child(text(format!("Cash out{value}")).font(BODY_BOLD).color(k.bg))
        .child(super::keys::hint("predictions.cash-out", k))
        .px(16.0)
        .py(12.0)
        .radius(12.0)
        .fill(k.fg)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            if s.pred_sel.as_deref() != Some(&id) {
                s.open_prediction(id.clone());
            }
            if crate::keys::run(s, "predictions.cash-out", tx) {
                tx.focus_when_shown("hold-confirm", false);
            }
        });
    super::keys::shortcut(key, "predictions.cash-out")
}

/// Hold to confirm: the key fills while it's held and sells when full; letting go early stops.
/// `blocked`: why it can't sell now (a typed count not yet priced); the key is off and says so.
fn hold_key(label: String, held: Option<Instant>, blocked: Option<&str>, k: Sig) -> El {
    if let Some(why) = blocked {
        return row()
            .key("hold-confirm")
            .role("button")
            .label(format!("{label}: {why}"))
            .disabled(true)
            .w_full()
            .h(48.0)
            .center()
            .radius(12.0)
            .fill(k.well)
            .border(1.0, k.border)
            .child(text(why.to_string()).key("hold-blocked").font(SMALL).color(k.muted));
    }
    let progress = held.map(|t| (t.elapsed().as_secs_f32() / HOLD.as_secs_f32()).min(1.0)).unwrap_or(0.0);
    el().key("hold-confirm")
        .role("button")
        .label(format!("{label} (press and hold)"))
        .focusable(true)
        .w_full()
        .h(48.0)
        .radius(12.0)
        .fill(k.surface)
        .border(1.5, k.fg)
        .focus_ring(2.0, 2.0, signal())
        .child(el().absolute(0.0, 0.0).h_full().w_frac(progress).radius(12.0).fill(signal()))
        .child(row().absolute(0.0, 0.0).w_full().h_full().center().child(text(label).font(BODY_BOLD).color(k.fg)))
        .on_drag(|s: &mut State, d: &mut rune::Drag, tx| match d.phase {
            Press::Down => s.hold_cash_out(true, tx),
            Press::Up => s.hold_cash_out(false, tx),
            Press::Move => {}
        })
        // Held Return or Space confirms, as the pointer does; a tap never does. Repeats are the
        // same hold; letting go, or focus leaving the key, stops it.
        .on_key(|s: &mut State, ev: &rune::KeyEvent, tx| {
            if !is_hold_key(ev) {
                return false;
            }
            if !tx.key_repeat() {
                s.hold_cash_out(true, tx);
            }
            true
        })
        .on_key_up(|s: &mut State, ev: &rune::KeyEvent, tx| {
            if !is_hold_key(ev) {
                return false;
            }
            s.hold_cash_out(false, tx);
            true
        })
        .on_focus_change(|s: &mut State, focused, tx| {
            if !focused {
                s.hold_cash_out(false, tx);
            }
        })
}

fn is_hold_key(ev: &rune::KeyEvent) -> bool {
    !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
        && (matches!(ev.key, rune::Key::Enter) || matches!(&ev.key, rune::Key::Text(t) if t == " "))
}

/// What the sheet would sell at, and for how long.
struct Offer {
    net: f64,
    fees: f64,
    price: f64,
    count: f64,
    side: String,
    note: String,
    /// Seconds left on the quote, and its whole window.
    left: Option<i64>,
    window: f64,
    /// A Combo's window is its request's (quotes change inside it), not one price's.
    combo: bool,
}

fn proceeds_card(o: Offer, k: Sig) -> El {
    let Offer { net, fees, price, count, side, note, left, window, combo } = o;
    let mut c = card(k)
        .key("proceeds")
        .child(text("YOU GET ABOUT").font(LABEL_LIGHT).color(k.muted))
        .child(text(money(net)).font(NUM_XL).color(k.fg))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(label_value("SELL", format!("{} {}", num(count), side.to_uppercase()), k))
                .child(label_value("AT", cashout::cents(price), k))
                .child(label_value("FEES", money(fees), k)),
        )
        .child(wrapping(note).font(SMALL).color(k.muted));
    if let Some(left) = left {
        c = c
            .child(
                text(if combo { format!("QUOTES OPEN FOR {}:{:02}", left / 60, left % 60) } else { format!("PRICE GOOD FOR {left}S") })
                    .key("countdown")
                    .font(LABEL)
                    .color(if left <= 5 { k.live } else { k.muted }),
            )
            .child(meter(left as f64 / window, k));
    }
    c
}

pub fn cash_out_sheet(s: &State, ui: Ui) -> Option<El> {
    let sheet = s.cash.as_ref()?;
    let k = ui.k;
    let f = &sheet.flow;
    let prediction = s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.id == f.prediction_id));
    let now: DateTime<Utc> = Utc::now();
    let mut body = col().w_full().gap(12.0);
    if let Some(p) = prediction {
        body = body.child(wrapping(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)).font(BODY_BOLD).color(k.fg));
    }
    let again = |label: &'static str| pill("requote", label, k).focus_ring(2.0, 2.0, signal()).on_press(|s: &mut State| s.requote());
    let held = prediction.map(|p| p.contracts).unwrap_or(0.0);
    let half = (held / 2.0).floor();
    let blocked = s.sell_blocked();
    // All, half, or a typed number (the web's CountPicker). A typed one sells only once its own
    // price is shown: until then the key says why it can't.
    let count_picker = || {
        let mode = sheet.count;
        let mut r = row().key("count").role("tablist").label("How many to sell").focus_group().gap(6.0).child(
            chip_key("count-all", &format!("ALL {}", num(held)), mode == CountMode::All, k)
                .on_press(|s: &mut State| s.cash_count_mode(CountMode::All)),
        );
        if half >= 1.0 {
            r = r.child(
                chip_key("count-half", &format!("HALF ({})", num(half)), mode == CountMode::Half, k)
                    .on_press(|s: &mut State| s.cash_count_mode(CountMode::Half)),
            );
        }
        r = r.child(
            chip_key("count-custom", "CUSTOM", mode == CountMode::Custom, k).on_press(|s: &mut State| s.cash_count_mode(CountMode::Custom)),
        );
        let mut c = col().w_full().gap(8.0).child(r);
        if mode == CountMode::Custom {
            c = c.child(
                row()
                    .key("count-typed")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .px(12.0)
                    .py(6.0)
                    .radius(10.0)
                    .fill(k.well)
                    .child(text("CONTRACTS").font(LABEL_LIGHT).color(k.muted))
                    .child(
                        rune::text_input(&s.more.cash_count, BODY_BOLD)
                            .key("count-input")
                            .label("Contracts to sell")
                            .single_line()
                            .placeholder("0", k.muted)
                            .color(k.fg)
                            .w(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .on_edit(|s: &mut State| &mut s.more.cash_count)
                            .on_submit(|s: &mut State, _| s.quote_typed_count()),
                    )
                    .child(text(format!("OF {}", num(held))).font(LABEL_LIGHT).color(k.muted))
                    .child(
                        pill("count-quote", "GET PRICE", k).focus_ring(2.0, 2.0, signal()).on_press(|s: &mut State| s.quote_typed_count()),
                    ),
            );
        }
        c
    };
    body = match &f.phase {
        Phase::Quoting => {
            body.child(text(if f.combo { "Asking Kalshi…" } else { "Reading Kalshi…" }).key("quoting").font(LABEL).color(k.muted))
        }
        // A typed count not yet priced: no price is shown for another count.
        Phase::Single { .. } | Phase::Asking { quote: Some(_), .. } if blocked.is_some() => body
            .child(
                card(k)
                    .key("count-unpriced")
                    .child(text("HOW MANY TO SELL").font(LABEL_LIGHT).color(k.muted))
                    .child(wrapping("Type a number of contracts, then Return or GET PRICE for its price.").font(SMALL).color(k.fg)),
            )
            .child(count_picker())
            .child(hold_key("Hold to cash out".into(), None, blocked, k)),
        Phase::Single { quote, count, side, .. } => body
            .child(proceeds_card(
                Offer {
                    net: quote.net,
                    fees: quote.fees,
                    price: quote.price,
                    count: *count,
                    side: side.clone(),
                    note: format!("Fills now at {} or better.", cashout::cents(quote.limit_price)),
                    left: f.seconds_left(now),
                    window: 30.0,
                    combo: false,
                },
                k,
            ))
            .child(count_picker())
            .child(hold_key("Hold to cash out".into(), sheet.hold, blocked, k)),
        Phase::Asking { quote: Some(q), count, side, expires, since, .. } => body
            .child(proceeds_card(
                Offer {
                    net: q.net,
                    fees: q.fees,
                    price: q.price,
                    count: *count,
                    side: side.clone(),
                    note: "The best quote now. It updates as market makers requote.".into(),
                    left: f.seconds_left(now),
                    window: (*expires - *since).num_seconds().max(1) as f64,
                    combo: true,
                },
                k,
            ))
            .child(count_picker())
            .child(hold_key(format!("Hold to sell at {}", cashout::cents(q.price)), sheet.hold, blocked, k)),
        Phase::Asking { quote: None, since, .. } => {
            let waited = (now - *since).num_milliseconds() as f64 / 1000.0;
            body.child(count_picker()).child(
                card(k)
                    .key("asking")
                    .child(
                        row().gap(8.0).center_y().child(led(true)).child(text("ASKING KALSHI’S MARKET MAKERS").font(LABEL).color(k.muted)),
                    )
                    .child(meter(waited / cashout::QUOTE_WAIT_SECS as f64, k))
                    .child(wrapping("Kalshi’s market makers quote it. Nothing sells until you hold to accept.").font(SMALL).color(k.muted)),
            )
        }
        Phase::Selling { .. } => body.child(text("Selling…").key("selling").font(BODY_BOLD).color(k.fg)),
        Phase::Checking { .. } => body.child(
            card(k)
                .key("checking")
                .child(text("CHECKING WITH KALSHI").font(LABEL).color(k.muted))
                .child(wrapping("The answer didn’t reach this Mac. Reading what happened…").font(SMALL).color(k.fg)),
        ),
        Phase::Done(c) => {
            let (head, line) = cashout::outcome_words(c);
            let sold = matches!(c.status.as_str(), "filled" | "partial");
            let mut out = card(k)
                .key("outcome")
                .role("status")
                .child(row().gap(8.0).center_y().child(led(sold)).child(text(head.to_uppercase()).font(LABEL).color(k.muted)));
            if let (true, Some(got)) = (sold, cashout::proceeds(c)) {
                out = out.child(text(money(got)).font(NUM_XL).color(k.fg));
            }
            out = out.child(wrapping(line).font(SMALL).color(k.fg));
            let mut b = body.child(out);
            if c.status == "unfilled" {
                b = b.child(again("LOOK AGAIN"));
            }
            b
        }
        Phase::Moved { message } => {
            body.child(wrapping(message.clone()).key("moved").font(SMALL).color(k.fg)).child(again("GET A NEW PRICE"))
        }
        Phase::Expired => {
            body.child(text("That price expired. Nothing was sold.").key("expired").font(SMALL).color(k.fg)).child(again("GET A NEW PRICE"))
        }
        Phase::NoPrice => {
            body.child(text("No price came in. Nothing was sold.").key("no-price").font(SMALL).color(k.fg)).child(again("ASK AGAIN"))
        }
        Phase::MissingScope(_) => body.child(scope_card(s, Scope::Trade, "Cashing out sells on Kalshi from this Mac.", k)),
        Phase::Problem(m) => body.child(wrapping(m.clone()).key("cash-problem").font(SMALL).color(k.live)).child(again("TRY AGAIN")),
    };
    Some(modal("cash-out-sheet", "Cash out", body, ui, |s: &mut State| s.close_cash_out()))
}

fn chip_key(key: &'static str, label: &str, on: bool, k: Sig) -> El {
    text(label.to_string())
        .key(key)
        .role("tab")
        .checked(on)
        .focusable(true)
        .focus_ring(2.0, 2.0, signal())
        .press_on_return()
        .font(LABEL)
        .color(if on { k.bg } else { k.fg })
        .px(11.0)
        .py(8.0)
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
}

// ---------------------------------------------------------------- Trades

/// Agents' proposals waiting on the Viewer (the web's "Waiting for you"), above Predictions.
pub fn trades_section(s: &State, k: Sig) -> Option<El> {
    match &s.trades {
        Load::Locked(scope) => Some(scope_card(s, *scope, "Approving your Agents’ trades places orders on Kalshi from this Mac.", k)),
        Load::Failed(e) => Some(wrapping(format!("Couldn’t read your Agents’ trades: {e}")).font(SMALL).color(k.muted)),
        Load::Ready(t) => trades(s, t, k),
        Load::Idle | Load::Loading => None,
    }
}

fn trades(s: &State, t: &Trading, k: Sig) -> Option<El> {
    let waiting = pending(t);
    let outcome = s.desk.outcome.as_ref().map(|(_, o)| o.clone());
    if waiting.is_empty() && outcome.is_none() {
        return None;
    }
    let mut c = col().key("trades").w_full().gap(10.0).child(section(format!("WAITING FOR YOU · {}", waiting.len()), k));
    if let Some(o) = outcome {
        c = c.child(wrapping(o).key("trade-outcome").role("status").font(SMALL).color(k.fg).padding(12.0).radius(12.0).fill(k.well));
    }
    for p in waiting {
        c = c.child(trade_card(s, p, k));
    }
    Some(c)
}

fn trade_card(s: &State, t: &TradeProposal, k: Sig) -> El {
    let left = DateTime::parse_from_rfc3339(&t.expires_at).map(|e| (e.with_timezone(&Utc) - Utc::now()).num_minutes().max(0) + 1).ok();
    let busy = s.desk.busy.as_deref() == Some(&t.id);
    let cost = if t.action == "buy" {
        format!(
            "Costs at most {}, fees included. Fills what it can at your price right away; the rest is cancelled.",
            money(t.max_cost_dollars)
        )
    } else {
        format!("Sells only contracts you hold. Fees at most {}.", money(t.max_cost_dollars))
    };
    let mut c = card(k)
        .key(format!("trade-{}", t.id))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(format!(
                        "{} PROPOSES{}",
                        t.agent_name.to_uppercase(),
                        left.map(|m| format!(" · {m} MIN LEFT")).unwrap_or_default()
                    ))
                    .font(LABEL)
                    .color(k.muted)
                    .w(0.0)
                    .grow(1.0),
                )
                .child(led(true)),
        )
        .child(wrapping(t.describe()).font(HEADLINE).color(k.fg))
        .child(wrapping(t.market_title.clone()).font(SMALL).color(k.fg))
        .child(wrapping(t.market_ticker.clone()).font(LABEL_LIGHT).color(k.muted));
    if let Some(n) = &t.note {
        c = c.child(wrapping(format!("“{n}”")).font(SMALL).color(k.notable).px(12.0).py(8.0).radius(10.0).fill(k.well));
    }
    let (reject_id, approve_id, key_id) = (t.id.clone(), t.id.clone(), t.id.clone());
    // A asks before approving (as the button); R rejects. Focus anywhere on the card.
    let c = c.on_key(move |s: &mut State, ev: &rune::KeyEvent, _| {
        let letter = |l: &str| !ev.mods.cmd && !ev.mods.ctrl && matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case(l));
        if s.desk.busy.is_some() {
            return false;
        }
        if letter("a") {
            s.desk.confirm = Some(key_id.clone());
            true
        } else if letter("r") {
            s.decide_trade(key_id.clone(), false);
            true
        } else {
            false
        }
    });
    c.child(wrapping(cost).font(SMALL).color(k.muted)).child(
        row()
            .w_full()
            .gap(10.0)
            .child(super::keys::hinted_button("trade-reject", "Reject", false, "predictions.reject-trade", k).w(0.0).grow(1.0).on_press(
                move |s: &mut State| {
                    if s.desk.busy.is_none() {
                        s.decide_trade(reject_id.clone(), false)
                    }
                },
            ))
            .child(
                super::keys::hinted_button(
                    "trade-approve",
                    if busy { "Placing…" } else { "Approve" },
                    true,
                    "predictions.approve-trade",
                    k,
                )
                .w(0.0)
                .grow(1.0)
                .on_press(move |s: &mut State| {
                    if s.desk.busy.is_none() {
                        s.desk.confirm = Some(approve_id.clone())
                    }
                }),
            ),
    )
}

/// "Send this order to Kalshi now?" (the web's confirm before approving).
pub fn trade_confirm_sheet(s: &State, ui: Ui) -> Option<El> {
    let id = s.desk.confirm.as_ref()?;
    let t = s.trades.ready()?.trades.iter().find(|t| &t.id == id)?;
    let k = ui.k;
    let yes = t.id.clone();
    let body = col()
        .w_full()
        .gap(12.0)
        .child(wrapping(t.describe()).font(HEADLINE).color(k.fg))
        .child(wrapping(t.market_title.clone()).font(SMALL).color(k.fg))
        .child(wrapping("Send this order to Kalshi now?").font(BODY).color(k.fg))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(
                    button("trade-cancel", "Cancel", false, k)
                        .focus_ring(2.0, 2.0, signal())
                        .autofocus()
                        .w(0.0)
                        .grow(1.0)
                        .on_press(|s: &mut State| s.desk.confirm = None),
                )
                .child(
                    button("trade-send", "Send to Kalshi", true, k)
                        .focus_ring(2.0, 2.0, signal())
                        .w(0.0)
                        .grow(1.0)
                        .on_press(move |s: &mut State| s.decide_trade(yes.clone(), true)),
                ),
        );
    Some(modal("trade-confirm", "Approve", body, ui, |s: &mut State| s.desk.confirm = None))
}

// ---------------------------------------------------------------- Roster

/// The Matchup pane's roster moves: drop a Player, or add one from Available players.
/// A league's sport, from the leagues read (football when it isn't known).
fn league_sport(s: &State, league_id: &str) -> String {
    let listed = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == league_id)).map(|l| l.sport.clone());
    let paged = match &s.league {
        Some((_, Load::Ready(pg))) if pg.league.id == league_id => Some(pg.league.sport.clone()),
        _ => None,
    };
    listed.or(paged).unwrap_or_else(|| "football".into())
}

/// A Fantasy Player's avatar from what a roster or Available row carries (the web's
/// PlayerAvatar with `headshotOf`), badged with their Team's logo from 28 points up.
#[allow(clippy::too_many_arguments)]
fn fantasy_player_avatar(
    sport: &str,
    name: &str,
    espn_id: i64,
    source_player_id: Option<&str>,
    headshot: Option<&str>,
    team_abbrev: Option<&str>,
    team_logo: Option<&str>,
    size: f32,
    k: Sig,
) -> El {
    let url = crate::media::source::fantasy_headshot(sport, Some(espn_id), source_player_id, headshot, team_logo);
    let team = super::matchup::badge_team(team_abbrev, team_logo);
    super::images::player_avatar(name, url.as_deref(), team.as_ref(), size, k)
}

pub fn roster_section(s: &State, league_id: &str, k: Sig) -> Option<El> {
    use super::signal::{TEXT_SM, key, label, panel, section_label, slot_chip};
    let load = s.moves.get(league_id)?;
    let head = |trailing: Option<El>| section_label("Roster moves", None, trailing, k);
    let c = col().key("roster").w_full();
    let m: &MoveOptions = match load {
        Load::Ready(m) => m,
        Load::Locked(scope) => {
            return Some(c.child(head(None)).child(scope_card(
                s,
                *scope,
                "Adding and dropping Players changes your ESPN team from this Mac.",
                k,
            )));
        }
        other => return Some(c.child(head(None)).child(loading_or_error(other, k).unwrap_or_else(|| text("")))),
    };
    if !m.enabled {
        return Some(
            c.child(head(None)).child(
                wrapping("Turn on roster moves for ESPN on the Fantasy page in the web app to add, drop and claim players here.")
                    .font(SMALL)
                    .color(k.muted),
            ),
        );
    }
    let id = league_id.to_string();
    let add = key("browse-players", "Add a player", k).on_press(move |s: &mut State| s.browse_players(&id));
    let mut c = c.child(head(Some(add)));
    if let Some(b) = &m.budget {
        c = c.child(label(format!("FAAB ${} of ${} left · min bid ${}", num(b.left), num(b.total), num(b.minimum)), k).pb(6.0));
    }
    let sport = league_sport(s, league_id);
    let mut list = col().role("list").label("Your roster").focus_group().w_full();
    let n = m.roster.len();
    for (i, p) in m.roster.iter().enumerate() {
        let (league, player) = (league_id.to_string(), crate::api::actions::MovePlayer { espn_id: p.espn_id, name: p.name.clone() });
        list = list.child(
            row()
                .key(format!("roster-{}", p.espn_id))
                .role("listitem")
                .label(p.name.clone())
                .w_full()
                .gap(10.0)
                .px(12.0)
                .py(6.0)
                .center_y()
                .border_sides([0.0, 0.0, if i + 1 < n { 1.0 } else { 0.0 }, 0.0], k.border)
                .child(col().w(40.0).child(slot_chip(&p.slot, k)))
                .child(fantasy_player_avatar(
                    &sport,
                    &p.name,
                    p.espn_id,
                    p.source_player_id.as_deref(),
                    p.headshot.as_deref(),
                    p.team_abbrev.as_deref(),
                    p.team_logo.as_deref(),
                    24.0,
                    k,
                ))
                .child(
                    text(format!("{}{}", p.name, p.team_abbrev.as_deref().map(|t| format!(" · {t}")).unwrap_or_default()))
                        .font(TEXT_SM)
                        .color(k.fg)
                        .truncate()
                        .w(0.0)
                        .grow(1.0),
                )
                .child(key(format!("drop-{}", p.espn_id), "Drop", k).label(format!("Drop {}", p.name)).on_press(move |s: &mut State| {
                    s.open_move(league.clone(), MoveDraft::Drop { player: player.clone() });
                })),
        );
    }
    c = c.child(panel(k).child(list));
    let (by, today) = (s.counts(league_id), super::matchup::sports_today(s));
    for mv in m.moves.iter().take(5) {
        // A day without a date was the one after it was made: once that's here, it isn't still to come.
        let made = parse_instant(&mv.created_at).map(crate::timeline::sports_day_of);
        let past = mv.lands_on.as_ref().is_some_and(|l| l.date.is_none() && !by.weeks) && made != Some(today);
        let mv = &crate::api::actions::FantasyMove { lands_on: mv.lands_on.clone().filter(|_| !past), ..mv.clone() };
        c = c.child(wrapping(move_outcome(mv, by)).font(LABEL_LIGHT).color(k.muted).pt(6.0));
    }
    Some(c)
}

pub(super) fn pill_keyed(key: String, label: &str, k: Sig) -> El {
    text(label.to_string())
        .key(key)
        .role("button")
        .focusable(true)
        .focus_ring(2.0, 2.0, signal())
        .font(LABEL)
        .color(k.fg)
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(k.surface)
        .border(1.0, k.border)
}

/// Available players (the web's Players tab): search, position, span, sort, pages of 50.
pub fn players_panel(s: &State, k: Sig) -> Option<El> {
    let p = s.players.as_ref()?;
    let mut c = col().key("players").w_full().gap(10.0).child(
        row()
            .w_full()
            .center_y()
            .child(text("AVAILABLE PLAYERS").font(LABEL).color(k.fg).w(0.0).grow(1.0))
            .child(pill("players-close", "BACK TO MATCHUP", k).on_press(|s: &mut State| s.players = None)),
    );
    // Search: every word must start a word of the Player's name or Team; Return searches.
    c = c.child(
        rune::text_input(&s.players_search, SMALL)
            .key("players-search")
            .label("Search Players or Teams")
            .single_line()
            .placeholder("Search Players or Teams, then Return", k.muted)
            .color(k.fg)
            .w_full()
            .px(12.0)
            .py(9.0)
            .radius(10.0)
            .fill(k.well)
            .border(1.0, k.border)
            .on_edit(|s: &mut State| &mut s.players_search)
            .on_submit(|s: &mut State, _| {
                let q = s.players_search.text.clone();
                s.query_players(move |query| {
                    query.q = q;
                    query.offset = 0;
                });
            }),
    );
    let sport = league_sport(s, &p.league_id);
    let data: Option<&FantasyPlayers> = p.load.ready();
    if let Some(d) = data {
        let mut filters =
            row().key("positions").gap(6.0).child(chip_key("pos-all", "ALL", d.position.is_none(), k).on_press(|s: &mut State| {
                s.query_players(|q| {
                    q.position = None;
                    q.offset = 0;
                })
            }));
        for pos in &d.positions {
            let label = pos.label.clone();
            let on = d.position.as_deref() == Some(&label);
            filters = filters.child(chip_key_owned(format!("pos-{label}"), &label, on, k).on_press(move |s: &mut State| {
                let l = label.clone();
                s.query_players(move |q| {
                    q.position = Some(l);
                    q.offset = 0;
                })
            }));
        }
        if let Some(recent) = &d.recent_label {
            let on = d.span == "recent";
            filters = filters.child(chip_key_owned("span-recent".into(), &recent.to_uppercase(), on, k).on_press(move |s: &mut State| {
                s.query_players(move |q| {
                    q.recent = !on;
                    q.offset = 0;
                })
            }));
        }
        c = c.child(filters.scroll_x()).child(text(format!("{} FOUND", num(d.found))).font(LABEL_LIGHT).color(k.muted));
        for t in &d.tables {
            if let Some(title) = &t.title {
                c = c.child(section(title.to_uppercase(), k));
            }
            let mut head = row().w_full().gap(6.0).child(text("PLAYER").font(LABEL_LIGHT).color(k.muted).w(0.0).grow(1.0));
            for col_ in t.columns.iter().take(4) {
                let key = col_.key.clone();
                let on = t.sort.as_deref() == Some(&key);
                let label = format!("{}{}", col_.label, if on { if p.query.flipped { " ↑" } else { " ↓" } } else { "" });
                head = head.child(
                    text(label)
                        .key(format!("sort-{key}"))
                        .role("button")
                        .font(LABEL_LIGHT)
                        .color(if on { k.fg } else { k.muted })
                        .w(44.0)
                        .on_press(move |s: &mut State| {
                            let key = key.clone();
                            s.query_players(move |q| {
                                q.flipped = q.sort.as_deref() == Some(&key) && !q.flipped;
                                q.sort = Some(key);
                                q.offset = 0;
                            })
                        }),
                );
            }
            c = c.child(head.child(el().w(56.0)));
            for pl in &t.players {
                let mut r = row()
                    .key(format!("avail-{}", pl.espn_id))
                    .w_full()
                    .gap(6.0)
                    .py(6.0)
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                    .child(fantasy_player_avatar(
                        &sport,
                        &pl.name,
                        pl.espn_id,
                        pl.source_player_id.as_deref(),
                        pl.headshot.as_deref(),
                        pl.team_abbrev.as_deref(),
                        pl.team_logo.as_deref(),
                        32.0,
                        k,
                    ))
                    .child(
                        col().w(0.0).grow(1.0).min_w(0.0).child(text(pl.name.clone()).font(SMALL).color(k.fg).truncate()).child(
                            text(format!(
                                "{}{}{}",
                                pl.team_abbrev.clone().unwrap_or_default(),
                                pl.injury.as_deref().map(|i| format!(" · {i}")).unwrap_or_default(),
                                if pl.waivers { " · WAIVERS" } else { "" }
                            ))
                            .font(LABEL_LIGHT)
                            .color(k.muted)
                            .truncate(),
                        ),
                    );
                for col_ in t.columns.iter().take(4) {
                    r = r
                        .child(text(pl.cells.get(&col_.key).cloned().unwrap_or_default()).font(LABEL_LIGHT).color(k.fg).w(44.0).truncate());
                }
                let (league, who, drop) = (p.league_id.clone(), pl.clone(), p.drop.clone());
                r = r.child(pill_keyed(format!("add-{}", pl.espn_id), if pl.waivers { "CLAIM" } else { "ADD" }, k).w(56.0).on_press(
                    move |s: &mut State| {
                        s.open_move(league.clone(), who.draft(drop.clone()));
                    },
                ));
                c = c.child(r);
            }
        }
        let mut pages = row().gap(8.0);
        if d.offset > 0.0 {
            pages = pages.child(pill("players-prev", "‹ PREVIOUS", k).on_press(|s: &mut State| {
                s.query_players(|q| q.offset = q.offset.saturating_sub(crate::api::actions::PlayersQuery::PAGE))
            }));
        }
        if d.more {
            pages = pages.child(
                pill("players-next", "NEXT ›", k)
                    .on_press(|s: &mut State| s.query_players(|q| q.offset += crate::api::actions::PlayersQuery::PAGE)),
            );
        }
        c = c.child(pages);
    } else if let Some(e) = loading_or_error(&p.load, k) {
        c = c.child(e);
    }
    Some(c)
}

pub(super) fn chip_key_owned(key: String, label: &str, on: bool, k: Sig) -> El {
    text(label.to_string())
        .key(key)
        .role("tab")
        .checked(on)
        .focusable(true)
        .focus_ring(2.0, 2.0, signal())
        .press_on_return()
        .font(LABEL)
        .color(if on { k.bg } else { k.fg })
        .px(11.0)
        .py(8.0)
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
}

/// "Drop Josh Allen?" / "Add …?" with what it can't undo, then what ESPN said.
pub fn move_sheet(s: &State, ui: Ui) -> Option<El> {
    let sheet = s.move_sheet.as_ref()?;
    let k = ui.k;
    let roster: Vec<crate::api::actions::MovePlayer> = s
        .moves
        .get(&sheet.league_id)
        .and_then(|l| l.ready())
        .map(|m| m.roster.iter().map(|p| crate::api::actions::MovePlayer { espn_id: p.espn_id, name: p.name.clone() }).collect())
        .unwrap_or_default();
    let lands = s.moves.get(&sheet.league_id).and_then(|l| l.ready()).and_then(|m| m.lands_on.as_ref());
    let effect = lands.map(|l| l.effect(s.counts(&sheet.league_id)));
    let (title, confirm, add, drop, effect) = match &sheet.draft {
        MoveDraft::Drop { player } => ("Drop player", "Confirm drop", None, Some(player), effect),
        MoveDraft::Add { add, drop: None } => ("Add player", "Confirm add", Some(add), None, effect),
        MoveDraft::Add { add, drop } => ("Add/Drop", "Confirm add/drop", Some(add), drop.as_ref(), effect),
        MoveDraft::Claim { add, drop, .. } => ("Waiver claim", "Confirm claim", Some(add), drop.as_ref(), Some(CLAIM_EFFECT.to_string())),
    };
    let warning = drop.map(|d| goes_to_waivers(&d.name));
    let sides = [(true, add), (false, drop)].into_iter().filter_map(|(plus, p)| {
        let name = wrapping(p?.name.clone()).font(HEADLINE).color(k.fg).w(0.0).grow(1.0);
        Some(row().w_full().gap(8.0).items_start().child(super::signal::move_sign(plus, HEADLINE, k)).child(name))
    });
    let sides = col().w(0.0).grow(1.0).gap(4.0).children(sides.collect::<Vec<_>>());
    // Whom it's about, as the web's MoveSheet opens: their face beside the question.
    let who = match &sheet.draft {
        MoveDraft::Drop { player } => player,
        MoveDraft::Add { add, .. } | MoveDraft::Claim { add, .. } => add,
    };
    // The roster's or the Available list's own row, for a matched headshot and the Team.
    let roster_row = s.moves.get(&sheet.league_id).and_then(|l| l.ready()).and_then(|m| m.roster.iter().find(|p| p.espn_id == who.espn_id));
    let avail_row = s
        .players
        .as_ref()
        .and_then(|p| p.load.ready())
        .and_then(|d| d.tables.iter().flat_map(|t| &t.players).find(|p| p.espn_id == who.espn_id));
    let (source, shot, abbrev, logo) = match (roster_row, avail_row) {
        (Some(r), _) => (r.source_player_id.as_deref(), r.headshot.as_deref(), r.team_abbrev.as_deref(), r.team_logo.as_deref()),
        (_, Some(a)) => (a.source_player_id.as_deref(), a.headshot.as_deref(), a.team_abbrev.as_deref(), a.team_logo.as_deref()),
        _ => (None, None, None, None),
    };
    let face = fantasy_player_avatar(&league_sport(s, &sheet.league_id), &who.name, who.espn_id, source, shot, abbrev, logo, 36.0, k);
    let mut body = col().w_full().gap(12.0).child(row().w_full().gap(12.0).center_y().child(face).child(sides));
    // Adding with a drop: pick whom (optional, as the web's sheet).
    if let MoveDraft::Add { drop, .. } | MoveDraft::Claim { drop, .. } = &sheet.draft
        && matches!(sheet.state, MoveState::Confirm)
    {
        let mut pick = col()
            .key("drop-pick")
            .w_full()
            .gap(4.0)
            .child(text("DROP A PLAYER").font(LABEL_LIGHT).color(k.muted))
            .child(chip_key("drop-none", "NO DROP", drop.is_none(), k).on_press(|s: &mut State| set_drop(s, None)));
        for p in roster {
            let on = drop.as_ref().is_some_and(|d| d.espn_id == p.espn_id);
            pick = pick.child(
                chip_key_owned(format!("drop-pick-{}", p.espn_id), &format!("DROP {}", p.name.to_uppercase()), on, k)
                    .on_press(move |s: &mut State| set_drop(s, Some(p.clone()))),
            );
        }
        body = body.child(pick);
    }
    // A claim's FAAB bid (budget leagues): ui/fantasy_extras.rs.
    if let Some(bid) = super::fantasy_extras::bid_control(s, sheet, k) {
        body = body.child(bid);
    }
    if matches!(sheet.state, MoveState::Confirm | MoveState::Failed(_)) {
        body = body
            .children(warning.map(|w| wrapping(w).key("move-warning").font(SMALL).color(k.muted)))
            .children(effect.map(|t| wrapping(t).key("move-effect").font(BODY_BOLD).color(k.fg)));
    }
    body = match &sheet.state {
        MoveState::Confirm => body.child(
            row()
                .w_full()
                .gap(10.0)
                .child(button("move-cancel", "Cancel", false, k).w(0.0).grow(1.0).on_press(|s: &mut State| s.move_sheet = None))
                .child(button("move-send", confirm, true, k).w(0.0).grow(1.0).on_press(|s: &mut State| s.send_move())),
        ),
        MoveState::Sending => body.child(text("Sending to ESPN…").key("move-sending").font(BODY_BOLD).color(k.fg)),
        MoveState::Checking => body.child(text("No answer yet. Checking your roster…").key("move-checking").font(SMALL).color(k.fg)),
        MoveState::Done(m) => {
            let by = s.counts(&sheet.league_id);
            let today = m.lands_on.as_ref().filter(|l| l.is_now && m.status == "done").map(|l| format!(" {}.", l.effect(by)));
            let said = format!("{}{}", move_outcome(m, by), today.unwrap_or_default());
            body.child(wrapping(said).key("move-done").role("status").font(BODY_BOLD).color(k.fg))
        }
        MoveState::Failed(e) => body
            .child(wrapping(e.clone()).key("move-failed").font(SMALL).color(k.live))
            .child(row().child(button("move-retry", "Try again", false, k).on_press(|s: &mut State| s.send_move()))),
    };
    Some(modal("move-sheet", title, body, ui, |s: &mut State| s.move_sheet = None))
}

fn set_drop(s: &mut State, who: Option<crate::api::actions::MovePlayer>) {
    if let Some(sheet) = &mut s.move_sheet {
        match &mut sheet.draft {
            MoveDraft::Add { drop, .. } | MoveDraft::Claim { drop, .. } => *drop = who,
            MoveDraft::Drop { .. } => {}
        }
    }
}

// ---------------------------------------------------------------- Follows and Reactions

/// ☆ Follow / ★ Following, for a Team, Player or League.
pub fn follow_pill(s: &State, kind: &'static str, target: &str, label: &str, league: League, k: Sig) -> El {
    let on = s.is_following(kind, target);
    let (t, l) = (target.to_string(), label.to_string());
    text(format!("{} {}", if on { "★" } else { "☆" }, label.to_uppercase()))
        .key(format!("follow-{kind}-{target}"))
        .role("button")
        .label(format!("{} {label}", if on { "Unfollow" } else { "Follow" }))
        .checked(on)
        .focusable(true)
        .font(LABEL)
        .color(if on { k.bg } else { k.fg })
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
        .on_press(move |s: &mut State| s.toggle_follow(kind, t.clone(), l.clone(), league))
}

/// The six Reactions on a Play; this Mac's is lit.
pub fn reaction_strip(s: &State, item_id: &str, k: Sig) -> El {
    let mine = s.account.reactions.get(item_id).cloned().flatten();
    let mut r = row().key(format!("react-{item_id}")).gap(6.0);
    for (i, e) in REACTIONS.iter().enumerate() {
        let on = mine.as_deref() == Some(*e);
        let id = item_id.to_string();
        r = r.child(
            text(*e)
                .key(format!("react-{item_id}-{i}"))
                .role("button")
                .label(format!("React {e}"))
                .checked(on)
                .focusable(true)
                .font(BODY)
                .px(8.0)
                .py(4.0)
                .radius(10.0)
                .fill(if on { k.well } else { k.surface })
                .border(if on { 1.5 } else { 1.0 }, if on { k.fg } else { k.border })
                .on_press(move |s: &mut State| s.react(id.clone(), REACTIONS[i])),
        );
    }
    r
}
