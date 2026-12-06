//! Predictions (Kalshi), read-only: the portfolio strip, open Predictions as cards, settled
//! ones as rows, and a Prediction in full in the pane (the web's PredictionsScreen and
//! PredictionDetail). Cash-out stays in the web app (docs/adr/0013).

use rune::{Color, El, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, list_column, loading_or_error, page, side_pane};
use crate::api::GameSummary;
use crate::api::accounts::Prediction;
use crate::app::{Load, State};

fn header(k: Sig) -> El {
    row()
        .w_full()
        .justify_between()
        .center_y()
        .child(text("PREDICTIONS · KALSHI").font(LABEL).color(k.fg))
        .child(pill("refresh-predictions", "REFRESH", k).on_press(|s: &mut State| s.load_predictions()))
}

/// "Link it in the web app": the page there where linking lives.
pub fn link_card(s: &State, key: &'static str, title: &str, body: &str, path: &'static str, k: Sig) -> El {
    let url = format!("{}{path}", s.config.base);
    let label = format!("Open {}", crate::config::host(&url));
    card(k)
        .key(key)
        .child(wrapping(title.to_string()).font(HEADLINE).color(k.fg))
        .child(wrapping(body.to_string()).font(SMALL).color(k.muted))
        .child(row().child(button("open-web", &label, true, k).on_press_tx(move |_: &mut State, tx| {
            if let Err(e) = tx.open_url(&url) {
                crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
            }
        })))
        .child(wrapping("Linking stays in the web app: the Mac app only reads.").font(LABEL_LIGHT).color(k.muted))
}

fn stat(label: &str, value: String, color: Color, k: Sig) -> El {
    col()
        .gap(2.0)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(label.to_string()).font(LABEL_LIGHT).color(k.muted).truncate())
        .child(text(value).font(NUM_SM).color(color).truncate())
}

pub fn list(s: &State, ui: Ui) -> El {
    let k = ui.k;
    let mut list = page("predictions").child(header(k));
    let (p, record) = match &s.preds {
        Load::Ready(v) => (&v.0, &v.1),
        other => {
            if let Some(e) = loading_or_error(other, k) {
                list = list.child(e);
            }
            return list_column("predictions-col", None, list);
        }
    };
    if !p.linked {
        list = list.child(link_card(
            s,
            "link-kalshi",
            "Link Kalshi in the web app",
            "Your Predictions come from a read-only Kalshi key. Add one on the Predictions page in Sportsline on the web, then refresh here.",
            "/predictions",
            k,
        ));
        return list_column("predictions-col", None, list);
    }
    if let Some(c) = p.connection.as_ref().filter(|c| c.status == "error") {
        list = list.child(
            wrapping(format!("Kalshi stopped answering: {}. Fix the key in the web app.", c.last_error.clone().unwrap_or_default()))
                .key("kalshi-error")
                .font(SMALL)
                .color(k.live)
                .padding(12.0)
                .radius(12.0)
                .fill(k.well),
        );
    }
    let open: Vec<&Prediction> = p.predictions.iter().filter(|p| p.status == "open").collect();
    let settled: Vec<&Prediction> = p.predictions.iter().filter(|p| p.status != "open").collect();
    let value: f64 = open.iter().filter_map(|p| p.value).sum();
    let cost: f64 = open.iter().map(|p| p.cost).sum();
    let r = record.summary();
    list = list.child(
        card(k).key("portfolio").child(
            row()
                .w_full()
                .gap(12.0)
                .child(stat("OPEN", open.len().to_string(), k.fg, k))
                .child(stat("WORTH NOW", money(value), k.fg, k))
                .child(stat("IF CASHED OUT", signed(value - cost), tone(value - cost, k), k))
                .child(stat("RECORD", format!("{}–{}", r.won, r.lost), k.fg, k))
                .child(stat("NET", signed(r.pnl), tone(r.pnl, k), k)),
        ),
    );
    list = list.child(section(format!("OPEN · {}", open.len()), k));
    if open.is_empty() {
        list = list.child(text("Nothing open.").font(SMALL).color(k.muted));
    }
    for p in open {
        list = list.child(prediction_card(p, s.pred_sel.as_deref() == Some(&p.id), k));
    }
    list = list.child(section(format!("SETTLED · {}", settled.len()), k));
    for p in settled {
        list = list.child(settled_row(p, s.pred_sel.as_deref() == Some(&p.id), k));
    }
    list_column("predictions-col", None, list)
}

fn settled_row(p: &Prediction, selected: bool, k: Sig) -> El {
    let won = p.result.as_deref() == Some("won");
    let pnl = p.pnl.unwrap_or(0.0);
    let id = p.id.clone();
    row()
        .key(format!("settled-{}", p.id))
        .role("button")
        .label(p.title.clone())
        .focusable(true)
        .checked(selected)
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .py(9.0)
        .px(6.0)
        .center_y()
        .radius(8.0)
        .fill(if selected { k.well } else { k.bg })
        .hover_fill(k.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
        .on_press(move |s: &mut State| s.select_prediction(id.clone()))
        .child(
            text(p.result.clone().unwrap_or_else(|| p.status.clone()).to_uppercase())
                .font(LABEL)
                .color(if won { k.gain } else { k.muted })
                .w(52.0),
        )
        // A long combo title wraps to two lines and then trails off; the amount always shows.
        .child(
            text(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title))
                .font(SMALL)
                .color(k.fg)
                .wrap()
                .max_lines(2)
                .w(0.0)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(text(signed(pnl)).font(LABEL).color(tone(pnl, k)))
}

fn lead_game(p: &Prediction) -> Option<&GameSummary> {
    p.legs.iter().find_map(|l| l.game.as_ref())
}

fn prediction_card(p: &Prediction, selected: bool, k: Sig) -> El {
    let game = lead_game(p);
    let won = p.legs.iter().filter(|l| l.status == "won").count();
    let head = if p.kind == "combo" {
        format!("COMBO · {won}/{} HIT", p.legs.len())
    } else if let Some(g) = game {
        format!("{} · {} @ {} · {}", g.league.label(), g.away_team.abbreviation, g.home_team.abbreviation, game_status(g))
    } else {
        "PREDICTION".into()
    };
    let live = game.is_some_and(|g| g.status == "live");
    let id = p.id.clone();
    let mut c = selectable(card(k).key(format!("pred-{}", p.id)).label(p.title.clone()), selected, k)
        .on_press(move |s: &mut State| s.select_prediction(id.clone()))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .min_w(0.0)
                .child(led(live))
                .child(text(head).font(LABEL).color(if live { k.live } else { k.muted }).truncate().shrink().min_w(0.0)),
        )
        .child(wrapping(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)).font(BODY_BOLD).color(k.fg));
    let mut side = col().gap(2.0).items_end().shrink().min_w(0.0);
    if let Some(d) = p.value.map(|v| v - p.cost) {
        side = side.child(text(format!("{} {}", if d >= 0.0 { "▲" } else { "▼" }, signed(d))).font(LABEL).color(tone(d, k)));
    }
    if let (Some(c), Some(e)) = (p.chance, p.entry_chance) {
        let mv = ((c - e) * 100.0).round();
        side = side.child(
            text(format!("{} {} FROM {}", if mv >= 0.0 { "▲" } else { "▼" }, mv.abs(), pct(e))).font(LABEL_LIGHT).color(k.muted).truncate(),
        );
    }
    side = side.child(text(format!("PAYS {} · COST {}", money(p.contracts), money(p.cost))).font(LABEL_LIGHT).color(k.muted).truncate());
    c = c.child(
        row()
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .justify_between()
            .items_end()
            .child(text(p.chance.map(pct).unwrap_or_else(|| "—".into())).font(NUM).color(k.fg))
            .child(side),
    );
    if let Some(ch) = p.chance {
        c = c.child(meter(ch, k));
    }
    if p.kind == "single" {
        if let Some(pr) = p.legs.first().and_then(|l| l.progress.as_ref()) {
            c = c.child(text(format!("{} / {} {}", num(pr.current), num(pr.target), pr.label)).font(LABEL).color(k.fg));
        }
    } else {
        for l in &p.legs {
            c = c.child(leg_line(l, k));
        }
    }
    c
}

fn leg_glyph(status: &str, k: Sig) -> (&'static str, Color) {
    match status {
        "won" => ("●", k.gain),
        "lost" => ("×", k.live),
        _ => ("○", k.muted),
    }
}

fn leg_line(l: &crate::api::accounts::Leg, k: Sig) -> El {
    let (g, gc) = leg_glyph(&l.status, k);
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(text(g).font(SMALL).color(gc).w(12.0))
        .child(text(l.title.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
        .child(text(l.chance.map(pct).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
}

// ---------------------------------------------------------------- Pane

fn kv(label: &str, value: String, sub: Option<(String, Color)>, k: Sig) -> El {
    let mut c = col()
        .gap(3.0)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(label.to_string()).font(LABEL_LIGHT).color(k.muted).truncate())
        .child(text(value).font(NUM_SM).color(k.fg).truncate());
    if let Some((t, color)) = sub {
        c = c.child(text(t).font(LABEL).color(color).truncate());
    }
    c
}

/// The last day's odds as bars, below the entry in grey: the web's OddsChart, from `history`.
fn odds_chart(p: &Prediction, k: Sig) -> Option<El> {
    if p.history.len() < 2 {
        return None;
    }
    let h = 64.0;
    let n = p.history.len().min(60);
    let pts = &p.history[p.history.len() - n..];
    let mut bars = row().w_full().h(h).gap(2.0).items_end();
    for pt in pts {
        let above = p.entry_chance.is_none_or(|e| pt.chance >= e);
        bars = bars.child(el().w(0.0).grow(1.0).h((pt.chance.clamp(0.0, 1.0) * h as f64).max(2.0) as f32).radius(1.5).fill(if above {
            signal()
        } else {
            k.muted
        }));
    }
    let lo = pts.iter().map(|p| p.chance).fold(1.0, f64::min);
    let hi = pts.iter().map(|p| p.chance).fold(0.0, f64::max);
    let range = format!("LOW {} · HIGH {}{}", pct(lo), pct(hi), p.entry_chance.map(|e| format!(" · IN AT {}", pct(e))).unwrap_or_default());
    Some(
        card(k)
            .key("odds-chart")
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_between()
                    .child(text("ODDS · LAST DAY").font(LABEL).color(k.muted))
                    .child(text(range).font(LABEL_LIGHT).color(k.muted).truncate().shrink().min_w(0.0)),
            )
            .child(bars),
    )
}

fn game_line(g: &GameSummary, k: Sig) -> El {
    let live = g.status == "live";
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .px(10.0)
        .py(8.0)
        .radius(10.0)
        .fill(k.well)
        .child(led(live))
        .child(
            text(format!(
                "{} · {} {} – {} {}",
                g.league.label(),
                g.away_team.abbreviation,
                num(g.score.away),
                num(g.score.home),
                g.home_team.abbreviation
            ))
            .font(LABEL)
            .color(k.fg)
            .truncate()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0),
        )
        .child(text(game_status(g)).font(LABEL_LIGHT).color(if live { k.live } else { k.muted }))
}

/// A Prediction in full, beside the list: what the web's PredictionDetail shows, read-only.
pub fn pane(s: &State, ui: Ui) -> Option<El> {
    let k = ui.k;
    let id = s.pred_sel.as_ref()?;
    let (preds, _) = s.preds.ready()?;
    let Some(p) = preds.predictions.iter().find(|p| &p.id == id) else {
        return Some(side_pane(
            "prediction-pane",
            "Prediction".into(),
            None,
            None,
            text("This Prediction is no longer listed.").font(SMALL).color(k.muted),
            k,
        ));
    };
    let combo = p.kind == "combo";
    let settled = p.status != "open";
    let live = p.legs.iter().any(|l| l.game.as_ref().is_some_and(|g| g.status == "live"));
    let stake = format!(
        "{}{} TO WIN {}",
        if combo { format!("{} LEGS · ", p.legs.len()) } else { String::new() },
        money(p.cost),
        money(p.contracts)
    );
    let mut head = card(k)
        .key("prediction-head")
        .child(row().gap(8.0).center_y().child(led(live)).child(text(stake).font(LABEL).color(k.muted).truncate().shrink().min_w(0.0)))
        .child(wrapping(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)).font(HEADLINE).color(k.fg));
    if settled {
        let what = if p.status == "closed" {
            "Closed out"
        } else {
            match p.result.as_deref() {
                Some("won") => "Won",
                Some("lost") => "Lost",
                _ => "Voided",
            }
        };
        let pnl = p.pnl.unwrap_or(0.0);
        head = head.child(
            row()
                .gap(8.0)
                .child(text(format!("{} {what}", if p.result.as_deref() == Some("won") { "●" } else { "○" })).font(BODY_BOLD).color(k.fg))
                .child(text(signed(pnl)).font(BODY_BOLD).color(tone(pnl, k))),
        );
    } else {
        let mut right = col().items_end().gap(2.0).shrink().min_w(0.0).child(text("ODDS NOW").font(LABEL_LIGHT).color(k.muted));
        if let (Some(c), Some(e)) = (p.chance, p.entry_chance) {
            let mv = ((c - e) * 100.0).round();
            let arrow = if mv > 0.0 {
                "▲"
            } else if mv < 0.0 {
                "▼"
            } else {
                "·"
            };
            right = right
                .child(text(format!("{arrow} {} PTS FROM {}", mv.abs(), pct(e))).font(LABEL_LIGHT).color(k.muted))
                .child(text("WHEN YOU GOT IN").font(LABEL_LIGHT).color(k.muted));
        }
        head = head.child(
            row()
                .w_full()
                .justify_between()
                .items_end()
                .child(text(p.chance.map(pct).unwrap_or_else(|| "—".into())).font(NUM_XL).color(k.fg))
                .child(right),
        );
        if let Some(c) = p.chance {
            head = head.child(meter(c, k));
        }
    }
    let mut body = col().w_full().gap(14.0).child(head);
    if !settled {
        body = body.child(
            text("Cash out in the web app")
                .key("cash-out-disabled")
                .role("button")
                .label("Cash out in the web app (unavailable here)")
                .font(BODY_BOLD)
                .color(k.muted)
                .w_full()
                .px(16.0)
                .py(12.0)
                .radius(12.0)
                .fill(k.well)
                .border(1.0, k.border)
                .opacity(0.7),
        );
    }
    if let Some(ch) = odds_chart(p, k) {
        body = body.child(ch);
    }
    let third = if settled {
        kv("PAYOUT", p.payout.map(money).unwrap_or_else(|| "—".into()), None, k)
    } else {
        let profit = p.value.map(|v| v - p.cost).map(|d| {
            let pct_s = if p.cost > 0.0 {
                format!(" ({}{}%)", if d >= 0.0 { "+" } else { "−" }, (d / p.cost * 100.0).abs().round())
            } else {
                String::new()
            };
            (format!("{}{pct_s}", signed(d)), tone(d, k))
        });
        kv("CASH OUT NOW", p.value.map(money).unwrap_or_else(|| "—".into()), profit, k)
    };
    body = body.child(card(k).key("prediction-money").child(
        row().w_full().gap(12.0).child(kv("CONTRACTS", num(p.contracts), None, k)).child(kv("COST", money(p.cost), None, k)).child(third),
    ));
    let done = p.legs.iter().filter(|l| l.status != "pending").count();
    body =
        body.child(section(if combo { format!("{} LEGS · {done} OF {} SETTLED", p.legs.len(), p.legs.len()) } else { "MARKET".into() }, k));
    for (i, l) in p.legs.iter().enumerate() {
        let (glyph, gc) = leg_glyph(&l.status, k);
        let mut leg = card(k).key(format!("leg-{i}")).gap(6.0).child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(if combo { format!("{}", i + 1) } else { glyph.to_string() }).font(LABEL).color(gc).w(16.0))
                .child(
                    wrapping(format!("{}{}", if l.side == "no" { "Not: " } else { "" }, l.title))
                        .font(BODY_BOLD)
                        .color(k.fg)
                        .w(0.0)
                        .grow(1.0),
                )
                .child(text(l.chance.map(pct).unwrap_or_default()).font(LABEL).color(k.fg)),
        );
        if combo {
            leg = leg.child(text(format!("{glyph} {}", l.status.to_uppercase())).font(LABEL_LIGHT).color(gc));
        }
        if let Some(name) = &l.player_name {
            leg = leg.child(text(name.to_uppercase()).font(LABEL_LIGHT).color(k.muted));
        }
        if let Some(pr) = &l.progress {
            let frac = if pr.target > 0.0 { (pr.current / pr.target).min(1.0) } else { 0.0 };
            leg = leg.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(text(format!("{} / {} {}", num(pr.current), num(pr.target), pr.label)).font(LABEL).color(k.fg))
                    .child(meter(frac, k).w(0.0).grow(1.0)),
            );
        }
        if let Some(g) = &l.game {
            leg = leg.child(game_line(s.tl.games.get(&g.id).unwrap_or(g), k));
        }
        body = body.child(leg);
    }
    Some(side_pane("prediction-pane", if combo { "Combo".into() } else { "Prediction".into() }, None, None, body, k))
}
