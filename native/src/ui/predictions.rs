//! Predictions (Kalshi): the portfolio strip, open Predictions as cards, Sharp picks, the
//! Record, the price display, settled ones as rows, and a Prediction in full in the pane with its
//! odds since you got in (the web's PredictionsScreen and PredictionSheet), Open in Kalshi and
//! Cash out.
//!
//! Keys (app/commands.rs): ↑/↓ or K/J walk the Predictions and the pane follows; Return or →
//! opens the focused one; ← closes the pane; C cashes out the open one; A and R approve (asks
//! first) and reject the waiting trade.

use rune::{Color, El, Key, KeyEvent, LineCap, Shape, Tx, col, el, row, text};

use super::format::*;
use super::record::ring;
use super::theme::*;
use super::{Ui, list_column, loading_or_error, page, side_pane};
use crate::api::GameSummary;
use crate::api::accounts::{Point, Prediction};
use crate::api::record::{OddsWindow, PredictionMove};
use crate::app::commands::{self, CommandId};
use crate::app::{Load, State};

fn header(k: Sig) -> El {
    row().w_full().justify_between().center_y().child(text("PREDICTIONS · KALSHI").font(LABEL).color(k.fg)).child(
        ring(pill("refresh-predictions", "REFRESH", k)).on_press(|s: &mut State| {
            commands::run(s, CommandId::RefreshPredictions);
        }),
    )
}

/// The element key of a Prediction's row in the list.
fn row_key(s: &State, id: &str) -> String {
    let open = s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.id == id)).is_some_and(|p| p.status == "open");
    if open { format!("pred-{id}") } else { format!("settled-{id}") }
}

/// The screen's keys, wherever focus is in the list or the pane (not in a text field).
fn screen_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    let letter = |c: &str| matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case(c));
    let id = if matches!(ev.key, Key::Down) || letter("j") {
        CommandId::NextPrediction
    } else if matches!(ev.key, Key::Up) || letter("k") {
        CommandId::PreviousPrediction
    } else if letter("c") {
        CommandId::CashOut
    } else if letter("a") {
        CommandId::ApproveTrade
    } else if letter("r") {
        CommandId::RejectTrade
    } else if matches!(ev.key, Key::Left) && s.pred_sel.is_some() {
        let back = s.pred_sel.clone().map(|id| row_key(s, &id));
        s.close_pane();
        if let Some(k) = back {
            tx.focus(k, true);
        }
        return true;
    } else {
        return false;
    };
    let did = commands::run(s, id);
    if did
        && matches!(id, CommandId::NextPrediction | CommandId::PreviousPrediction)
        && let Some(sel) = s.pred_sel.clone()
    {
        tx.focus(row_key(s, &sel), true);
    }
    did
}

/// Return or → on a Prediction: open it in the pane (focus stays in the list).
fn open_keys(id: String) -> impl Fn(&mut State, &KeyEvent, &mut Tx) -> bool {
    move |s: &mut State, ev: &KeyEvent, _| match ev.key {
        Key::Enter | Key::Right if !ev.mods.cmd => {
            s.open_prediction(id.clone());
            true
        }
        _ => false,
    }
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
    if let Some(t) = super::actions::trades_section(s, k) {
        list = list.child(t);
    }
    list = list.child(section(format!("OPEN · {}", open.len()), k));
    if open.is_empty() {
        list = list.child(text("Nothing open.").font(SMALL).color(k.muted));
    }
    for p in open {
        list = list.child(prediction_card(p, s.pred_sel.as_deref() == Some(&p.id), k));
    }
    list = list.child(super::sharp::section(s, k)).child(super::record::section(s, k));
    list = list.child(section("KALSHI".into(), k)).child(
        row()
            .key("kalshi-prices")
            .w_full()
            .gap(12.0)
            .center_y()
            .child(text("Show prices as").font(SMALL).color(k.muted).w(0.0).grow(1.0))
            .child(super::settings::price_toggle(s, k).w(240.0)),
    );
    list = list.child(section(format!("SETTLED · {}", settled.len()), k));
    for p in settled {
        list = list.child(settled_row(p, s.pred_sel.as_deref() == Some(&p.id), k));
    }
    list_column("predictions-col", None, list.on_key(screen_keys))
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
        .focus_ring(2.0, 2.0, signal())
        .on_key(open_keys(p.id.clone()))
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
        .focus_ring(2.0, 2.0, signal())
        .on_key(open_keys(p.id.clone()))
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

/// The chance axis: 0–100%, unless it never got near the top half (a long-shot Combo), where
/// a full axis would flatten every swing: then 0 to a little above its peak (the web's).
fn chance_top(peak: f64) -> f64 {
    if peak > 0.4 {
        return 1.0;
    }
    let step = if peak * 1.25 <= 0.2 { 0.05 } else { 0.1 };
    ((peak * 1.25 / step).ceil() * step).max(0.1)
}

fn at_secs(at: &str) -> Option<f64> {
    // kalshi_prices minutes ("2026-10-04T19:42") or ISO instants.
    let full = if at.len() == 16 { format!("{at}:00Z") } else { at.to_string() };
    chrono::DateTime::parse_from_rfc3339(&full).ok().map(|t| t.timestamp() as f64)
}

/// The odds since you got in (or over the last day) as a line over the entry's dashed rule, with
/// the scoring plays that moved them as dots in the scoring team's colour (the web's OddsChart).
fn odds_chart(s: &State, p: &Prediction, k: Sig) -> Option<El> {
    let window = s.more.odds_window;
    let life = s.more.odds.get(&p.id);
    let (points, moves, entry): (Vec<Point>, Vec<PredictionMove>, Option<f64>) = match (window, life) {
        (OddsWindow::Life, Some(Load::Ready(d))) => (d.history.clone(), d.moves.clone(), d.entry_chance.or(p.entry_chance)),
        _ => (p.history.clone(), vec![], p.entry_chance),
    };
    let mut c = card(k).key("odds-chart").child(super::record::odds_windows(s, k));
    if window == OddsWindow::Life && matches!(life, Some(Load::Loading)) {
        return Some(c.child(text("Loading the odds…").font(SMALL).color(k.muted)));
    }
    if let (OddsWindow::Life, Some(Load::Failed(e))) = (window, life) {
        c = c.child(wrapping(format!("Couldn’t load its odds since you got in: {e}. The last day:")).font(SMALL).color(k.muted));
    }
    let pts: Vec<(f64, f64)> = points.iter().filter_map(|pt| at_secs(&pt.at).map(|t| (t, pt.chance.clamp(0.0, 1.0)))).collect();
    if pts.len() < 2 {
        return Some(c.child(text("Not enough odds to draw yet.").font(SMALL).color(k.muted)));
    }
    let (t0, t1) = (pts[0].0, pts[pts.len() - 1].0.max(pts[0].0 + 1.0));
    let peak = pts.iter().map(|p| p.1).fold(entry.unwrap_or(0.0), f64::max);
    let top = chance_top(peak);
    let chance_at = |t: f64| pts.iter().take_while(|p| p.0 <= t).last().map(|p| p.1).unwrap_or(pts[0].1);
    let dots: Vec<(f64, f64, Color)> = moves
        .iter()
        .filter_map(|m| {
            let t = at_secs(&m.at)?;
            let color =
                m.color.as_deref().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(rgb).unwrap_or(k.muted);
            (t >= t0 && t <= t1).then(|| (t, chance_at(t), color))
        })
        .collect();
    let (line_c, rule_c, grid_c, ring_c) = (signal(), k.muted, k.border, k.surface);
    let series = pts.clone();
    let plot = el().w_full().h(120.0).shape_with(move |[w, h], _| {
        let pad = 6.0;
        let x = |t: f64| ((t - t0) / (t1 - t0)) as f32 * w;
        let y = |c: f64| pad + (1.0 - (c / top).min(1.0) as f32) * (h - 2.0 * pad);
        let mut sh = Shape::new();
        for g in [0.0, 0.5, 1.0] {
            sh = sh.line([0.0, y(g * top)], [w, y(g * top)], 1.0, LineCap::Butt, grid_c);
        }
        if let Some(e) = entry {
            let mut t = 0.0;
            while t < w {
                sh = sh.line([t, y(e)], [(t + 4.0).min(w), y(e)], 1.0, LineCap::Butt, rule_c);
                t += 7.0;
            }
        }
        // As steps: odds hold until they move.
        let mut line: Vec<[f32; 2]> = vec![];
        for (i, (t, c)) in series.iter().enumerate() {
            if i > 0 {
                line.push([x(*t), line[line.len() - 1][1]]);
            }
            line.push([x(*t), y(*c)]);
        }
        sh = sh.stroke(line, 2.0, line_c);
        for (t, c, color) in &dots {
            let (cx, cy) = (x(*t), y(*c));
            let circle = |r: f32| -> Vec<[f32; 2]> {
                (0..16).map(|i| i as f32 * std::f32::consts::TAU / 16.0).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
            };
            sh = sh.fill(circle(5.5), ring_c).fill(circle(4.0), *color);
        }
        sh
    });
    let lo = pts.iter().map(|p| p.1).fold(1.0, f64::min);
    let hi = pts.iter().map(|p| p.1).fold(0.0, f64::max);
    let when = |t: f64| {
        chrono::DateTime::from_timestamp(t as i64, 0)
            .map(|d| d.with_timezone(&chrono::Local).format(if t1 - t0 > 86_400.0 { "%b %-d %-I:%M %p" } else { "%-I:%M %p" }).to_string())
            .unwrap_or_default()
    };
    c = c
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    text(format!(
                        "LOW {} · HIGH {}{}",
                        pct(lo),
                        pct(hi),
                        entry.map(|e| format!(" · IN AT {}", pct(e))).unwrap_or_default()
                    ))
                    .font(LABEL_LIGHT)
                    .color(k.muted)
                    .truncate()
                    .w(0.0)
                    .grow(1.0),
                )
                .child(text(if top < 1.0 { format!("AXIS 0–{}", pct(top)) } else { String::new() }).font(LABEL_LIGHT).color(k.muted)),
        )
        .child(
            col()
                .w_full()
                .role("img")
                .label(format!("Odds from {} to {}, low {} and high {}", when(t0), when(t1), pct(lo), pct(hi)))
                .child(plot)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(text(when(t0)).font(LABEL_LIGHT).color(k.muted))
                        .child(text(when(t1)).font(LABEL_LIGHT).color(k.muted)),
                ),
        );
    // The latest plays that moved it, newest first.
    for m in moves.iter().rev().take(3) {
        c = c.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().size(8.0, 8.0).radius(4.0).fill(
                    m.color.as_deref().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(rgb).unwrap_or(k.muted),
                ))
                .child(
                    text(format!("{}{}", m.headline.to_uppercase(), m.team.as_deref().map(|t| format!(" · {t}")).unwrap_or_default()))
                        .font(LABEL)
                        .color(k.fg),
                )
                .child(text(m.description.clone()).font(SMALL).color(k.muted).truncate().w(0.0).grow(1.0).min_w(0.0))
                .child(text(at_secs(&m.at).map(when).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted)),
        );
    }
    Some(c)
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
    body = body.child(super::actions::kalshi_actions(p, !settled, k));
    if let Some(ch) = odds_chart(s, p, k) {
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
    Some(side_pane("prediction-pane", if combo { "Combo".into() } else { "Prediction".into() }, None, None, body.on_key(screen_keys), k))
}
