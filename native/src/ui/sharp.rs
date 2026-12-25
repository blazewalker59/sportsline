//! Sharp picks (the web's SharpPicks; CONTEXT.md, "Sharp pick"; docs/adr/0006): the day's five
//! Kalshi prices furthest below the sharp books' fair price after Kalshi's fee, and one combo;
//! each graded, re-checked until its Game starts, then judged by the closing price and the
//! result. Plus the picks' own track record.

use chrono::{DateTime, Local, NaiveDate, Utc};
use rune::{Align, Color, El, col, el, row, text};

use super::format::*;
use super::record::{CalCopy, calibration_chart, tile, tile_grid};
use super::theme::*;
use crate::api::record::{Called, calibration};
use crate::api::sharp::{
    Grade, PickKind, PickLine, PickOutcome, PickResult, PriceDisplay, SharpPick, format_price, kalshi_event_url, market_kind_name, pct1,
    picks_record, pts, source_name,
};
use crate::app::{Load, State};

const PICKS: CalCopy = CalCopy {
    x: "Fair chance at the pick",
    y: "How often it won",
    legend: "Picks, by fair chance",
    versus: "the fair price said",
    noun: "settled picks",
    against: "vs fair price",
};

fn open_url(key: impl Into<String>, label: &str, url: String, k: Sig) -> El {
    let label = label.to_string();
    text(format!("{label} ↗"))
        .key(key.into())
        .role("link")
        .label(label)
        .focusable(true)
        .font(LABEL)
        .color(k.fg)
        .px(10.0)
        .py(7.0)
        .radius(9.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .on_press(move |_: &mut State, tx: &mut rune::Tx| {
            if let Err(e) = tx.open_url(&url) {
                crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
            }
        })
}

/// The grade and the edge in one cap: "+3.1 STRONG". Strong is inked; Thin reads faint.
fn edge_chip(p: &SharpPick, k: Sig) -> El {
    let (fill, color, border) = match p.grade {
        Grade::Strong => (k.fg, k.bg, k.fg),
        Grade::Edge => (k.surface, k.fg, k.border),
        Grade::Thin => (k.surface, k.muted, k.border),
    };
    text(format!("{}{:.1} {}", if p.edge >= 0.0 { "+" } else { "−" }, (p.edge * 100.0).abs(), p.grade.label().to_uppercase()))
        .key(format!("grade-{}", p.id))
        .font(LABEL)
        .color(color)
        .px(7.0)
        .py(5.0)
        .radius(7.0)
        .fill(fill)
        .border(1.0, border)
}

fn clock(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map(|t| t.with_timezone(&Local).format("%-I:%M %p").to_string()).unwrap_or_default()
}

/// Where a pick stands: its start time, then live, then the result.
fn status(p: &SharpPick, k: Sig) -> El {
    let started = DateTime::parse_from_rfc3339(&p.starts_at).is_ok_and(|t| Utc::now() >= t);
    match p.result {
        Some(PickResult::Won) => text("● WON").font(LABEL).color(k.gain),
        Some(PickResult::Lost) => text("○ LOST").font(LABEL).color(k.live),
        Some(PickResult::Void) => text("VOID").font(LABEL_LIGHT).color(k.muted),
        None if started => row().gap(5.0).center_y().child(led(true)).child(text("LIVE").font(LABEL_LIGHT).color(k.muted)),
        None => text(clock(&p.starts_at)).font(LABEL_LIGHT).color(k.muted),
    }
}

fn pick_row(s: &State, p: &SharpPick, last: bool, k: Sig) -> El {
    let display = s.more.price_display;
    let open = s.more.open_picks.contains(&p.id);
    let id = p.id.clone();
    let mut head = row().w_full().gap(8.0).center_y().min_w(0.0);
    if let Some(l) = p.league {
        head = head.child(super::images::league_logo(l, 14.0));
    }
    head = head
        .child(text(p.title.clone()).font(BODY_BOLD).color(k.fg).truncate().shrink().min_w(0.0))
        .child(text(p.game_label.to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate().w(0.0).grow(1.0).min_w(0.0))
        .child(edge_chip(p, k));
    let line = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(format!("Kalshi {} · sharp books {}", format_price(p.price, display), pct1(p.fair)))
                .font(SMALL)
                .color(k.muted)
                .truncate()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(status(p, k));
    let mut c = col()
        .key(format!("pick-{}", p.id))
        .role("button")
        .label(format!("{}, {}", p.title, p.game_label))
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .px(16.0)
        .py(12.0)
        .border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], k.border)
        .hover_fill(k.well)
        .on_press(move |s: &mut State| s.toggle_pick(&id))
        .child(head)
        .child(line);
    if open {
        let mut what = format!("{} + {} fee", cents(p.price), cents(p.fee));
        if let Some(m) = &p.market_kind {
            what += &format!(" · {}", market_kind_name(m));
        }
        if let Some(side) = &p.side {
            what += &format!(" · {}", side.to_uppercase());
        }
        what += &format!(" · {}", clock(&p.starts_at));
        c = c.child(text(what).key(format!("pick-detail-{}", p.id)).font(SMALL).color(k.muted).pt(4.0));
        if let Some(f) = &p.form {
            let (glyph, words) = if f.lean > 0.05 {
                ("▲", "Form backs it")
            } else if f.lean < -0.05 {
                ("▼", "Form leans against")
            } else {
                ("·", "Form is even")
            };
            c = c.child(wrapping(format!("{glyph} {words}: {}", f.note)).font(SMALL).color(k.fg));
        }
        let mut srcs = row().w_full().gap(6.0).center_y().flex_wrap();
        for src in &p.sources {
            let prob = if p.side.as_deref() == Some("no") { 1.0 - src.prob } else { src.prob };
            srcs = srcs.child(
                text(format!("{} {}", source_name(&src.source), pct1(prob)))
                    .font(LABEL_LIGHT)
                    .color(k.fg)
                    .px(6.0)
                    .py(3.0)
                    .radius(6.0)
                    .fill(k.well),
            );
        }
        srcs = srcs.child(el().w(0.0).grow(1.0));
        if let Some(t) = &p.market_ticker {
            srcs = srcs.child(open_url(format!("kalshi-{}", p.id), "Open in Kalshi", kalshi_event_url(t, p.game_title.as_deref()), k));
        }
        c = c.child(srcs);
    }
    c
}

fn cents(p: f64) -> String {
    format!("{}¢", (p * 100.0).round())
}

fn combo_row(s: &State, p: &SharpPick, k: Sig) -> El {
    let display = s.more.price_display;
    let open = s.more.open_picks.contains(&p.id);
    let worth = format_price(p.worth_it_under.unwrap_or(0.0), display);
    let legs = p.legs.clone().unwrap_or_default();
    let id = p.id.clone();
    let take = match display {
        PriceDisplay::Multiplier => format!("Take it at {worth} or more"),
        PriceDisplay::Cents => format!("Take it under {worth}"),
    };
    let mut line =
        row().w_full().gap(8.0).center_y().child(
            text(format!("{take} · sharp books {}", pct1(p.fair))).font(SMALL).color(k.muted).truncate().w(0.0).grow(1.0).min_w(0.0),
        );
    if p.result.is_some() {
        line = line.child(status(p, k));
    }
    let mut c = col()
        .key("pick-combo")
        .role("button")
        .label("Combo")
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .px(16.0)
        .py(12.0)
        .hover_fill(k.well)
        .on_press(move |s: &mut State| s.toggle_pick(&id))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Combo").font(BODY_BOLD).color(k.fg))
                .child(
                    text(legs.iter().map(|l| l.title.clone()).collect::<Vec<_>>().join(" + ").to_uppercase())
                        .font(LABEL_LIGHT)
                        .color(k.muted)
                        .truncate()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(edge_chip(p, k)),
        )
        .child(line);
    if open {
        for (i, l) in legs.iter().enumerate() {
            let mark = match l.result {
                Some(PickResult::Won) => "● ",
                Some(PickResult::Lost) => "○ ",
                _ => "",
            };
            c = c.child(
                row()
                    .key(format!("combo-leg-{i}"))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(super::images::league_logo(l.league, 12.0))
                    .child(text(format!("{} {}", l.title, l.game_label)).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                    .child(text(format!("{mark}{} · {}", format_price(l.price, display), pct1(l.fair))).font(LABEL_LIGHT).color(k.muted))
                    .child(open_url(format!("combo-kalshi-{i}"), "Kalshi", kalshi_event_url(&l.market_ticker, l.game_title.as_deref()), k)),
            );
        }
    }
    c
}

// ---------------------------------------------------------------- Record

fn roi_text(roi: Option<f64>) -> String {
    roi.map(|r| format!("{}{}%", if r >= 0.0 { "+" } else { "−" }, (r * 100.0).abs().round())).unwrap_or_else(|| "—".into())
}

fn picks_record_section(rows: &[PickOutcome], k: Sig) -> Option<El> {
    if rows.is_empty() {
        return None;
    }
    let r = picks_record(rows);
    let s = &r.singles;
    let mut c = col().key("picks-record").w_full().gap(8.0).child(
        row()
            .w_full()
            .child(text("PICKS RECORD").font(LABEL).color(k.muted).w(0.0).grow(1.0))
            .child(text(format!("{} PICKS", s.picks)).font(LABEL_LIGHT).color(k.muted)),
    );
    let beat = if s.closed > 0 { format!("{}%", (s.beat_close as f64 / s.closed as f64 * 100.0).round()) } else { "—".into() };
    c = c.child(tile_grid(
        "picks-tiles",
        vec![
            tile("Beat the close", beat, k.fg, (s.closed > 0).then(|| format!("{} of {}", s.beat_close, s.closed)), k),
            tile("Avg vs close", s.avg_clv.map(pts).unwrap_or_else(|| "—".into()), k.fg, None, k),
            tile(
                "Record",
                format!("{}–{}", s.won, s.lost),
                k.fg,
                Some(if s.roi.is_none() { "none settled".into() } else { format!("{} return", roi_text(s.roi)) }),
                k,
            ),
        ],
    ));
    let cell = |t: String, w: f32, color: Color| text(t).font(SMALL).color(color).w(w).align(Align::End);
    let mut table = card(k).key("grade-table").gap(8.0).child(
        row()
            .w_full()
            .gap(8.0)
            .child(text("GRADE").font(LABEL_LIGHT).color(k.muted).w(0.0).grow(1.0))
            .child(text("#").font(LABEL_LIGHT).color(k.muted).w(36.0).align(Align::End))
            .child(text("CLOSE").font(LABEL_LIGHT).color(k.muted).w(70.0).align(Align::End))
            .child(text("W–L").font(LABEL_LIGHT).color(k.muted).w(56.0).align(Align::End))
            .child(text("RETURN").font(LABEL_LIGHT).color(k.muted).w(56.0).align(Align::End)),
    );
    let lines: Vec<&PickLine> = r.by_grade.iter().chain(std::iter::once(&r.combos)).collect();
    for l in lines {
        table = table.child(
            row()
                .key(format!("grade-row-{}", l.label.to_lowercase()))
                .w_full()
                .gap(8.0)
                .child(text(l.label).font(SMALL).color(k.fg).w(0.0).grow(1.0))
                .child(cell(l.picks.to_string(), 36.0, k.muted))
                .child(cell(l.avg_clv.map(pts).unwrap_or_else(|| "—".into()), 70.0, k.fg))
                .child(cell(format!("{}–{}", l.won, l.lost), 56.0, k.fg))
                .child(cell(roi_text(l.roi), 56.0, l.roi.map(|r| tone(r, k)).unwrap_or(k.fg))),
        );
    }
    c = c.child(table);
    let called: Vec<Called> = rows
        .iter()
        .filter(|r| r.kind == PickKind::Single)
        .filter_map(|r| match r.result {
            Some(PickResult::Won) => Some(Called { chance: r.fair, won: true }),
            Some(PickResult::Lost) => Some(Called { chance: r.fair, won: false }),
            _ => None,
        })
        .collect();
    let cal = calibration(&called);
    if cal.count >= 10
        && let Some(ch) = calibration_chart("picks-calibration", &cal, &PICKS, k)
    {
        c = c.child(ch);
    }
    Some(c)
}

// ---------------------------------------------------------------- The section

fn short_day(day: &str) -> String {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").map(|d| d.format("%a %b %-d").to_string().to_uppercase()).unwrap_or_default()
}

pub fn section(s: &State, k: Sig) -> El {
    let mut head = row().w_full().gap(10.0).center_y().child(text("SHARP PICKS").font(LABEL).color(k.muted).w(0.0).grow(1.0));
    if let Load::Ready(Some(sl)) = &s.more.slate {
        head = head.child(text(short_day(&sl.day)).font(LABEL_LIGHT).color(k.muted));
    }
    let mut c = col().key("sharp").w_full().gap(10.0).mt(10.0).child(head);
    c = match &s.more.slate {
        Load::Ready(Some(sl)) => {
            let singles: Vec<&SharpPick> = sl.picks.iter().filter(|p| p.kind == PickKind::Single).collect();
            let combo = sl.picks.iter().find(|p| p.kind == PickKind::Combo);
            let mut list = col().key("slate").w_full().min_w(0.0).radius(18.0).fill(k.surface).border(1.0, k.border).clip_rounded(18.0);
            for (i, p) in singles.iter().enumerate() {
                list = list.child(pick_row(s, p, i + 1 == singles.len() && combo.is_none(), k));
            }
            if let Some(p) = combo {
                list = list.child(combo_row(s, p, k));
            }
            c.child(list)
        }
        Load::Ready(None) => c.child(
            text("No Sharp picks yet.")
                .key("no-slate")
                .font(SMALL)
                .color(k.muted)
                .w_full()
                .align(Align::Center)
                .padding(18.0)
                .radius(14.0)
                .fill(k.well),
        ),
        Load::Failed(e) => c.child(
            row()
                .key("slate-error")
                .w_full()
                .gap(10.0)
                .center_y()
                .padding(12.0)
                .radius(12.0)
                .fill(k.well)
                .child(wrapping(format!("Couldn’t load today’s Sharp picks: {e}")).font(SMALL).color(k.live).w(0.0).grow(1.0))
                .child(pill("slate-retry", "TRY AGAIN", k).on_press(|s: &mut State| s.load_sharp())),
        ),
        Load::Locked(_) | Load::Idle | Load::Loading => c.child(text("Loading…").font(SMALL).color(k.muted)),
    };
    if let Some(r) = s.more.history.ready().and_then(|h| picks_record_section(h, k)) {
        c = c.child(r);
    }
    c
}
