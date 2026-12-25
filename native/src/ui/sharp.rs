//! Sharp picks (the web's SharpPicks; CONTEXT.md, "Sharp pick"; docs/adr/0006): the day's five
//! Kalshi prices furthest below the sharp books' fair price after Kalshi's fee, and one combo;
//! each graded, re-checked until its Game starts, then judged by the closing price and the
//! result. Plus how picks work, and the picks' own track record.

use chrono::{DateTime, Local, NaiveDate, Utc};
use rune::{Align, Color, El, LineCap, Shape, col, el, row, text};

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
    footnote: "On the line, the fair prices were right.",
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
        let rule = match display {
            PriceDisplay::Multiplier => format!("paying {worth} or more"),
            PriceDisplay::Cents => format!("under {worth}"),
        };
        c = c.child(
            wrapping(format!("Kalshi prices a combo when you build it. Any quote {rule} is worth taking.")).font(SMALL).color(k.muted),
        );
    }
    c
}

// ---------------------------------------------------------------- How picks work

fn step(n: u32, caption: &str, drawing: El, k: Sig) -> El {
    col()
        .key(format!("how-{n}"))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .radius(14.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(el().w_full().h(64.0).child(drawing))
        .child(
            row()
                .gap(6.0)
                .child(text(format!("0{n}")).font(LABEL).color(k.fg))
                .child(wrapping(caption.to_string()).font(SMALL).color(k.muted).w(0.0).grow(1.0)),
        )
}

fn explainer(k: Sig) -> El {
    let [a, b, c, d] = how_it_works(k);
    col()
        .key("how-picks-work")
        .w_full()
        .gap(8.0)
        .child(row().w_full().gap(8.0).child(a).child(b))
        .child(row().w_full().gap(8.0).child(c).child(d))
}

/// How picks work, drawn: the edge, the cut to five, the grades, the close.
pub(crate) fn how_it_works(k: Sig) -> [El; 4] {
    let (fg, muted, well) = (k.fg, k.muted, k.well);
    // 44¢ on Kalshi, a 2¢ fee, 48% fair: +2 pts of edge, on a 38–54% track.
    let edge = col()
        .w_full()
        .gap(6.0)
        .child(
            row().w_full().justify_between().child(text("KALSHI 44¢").font(LABEL).color(fg)).child(text("FAIR 48%").font(LABEL).color(fg)),
        )
        .child(el().w_full().h(14.0).shape_with(move |[w, h], _| {
            let at = |p: f32| (p - 0.38) / 0.16 * w;
            Shape::new()
                .rounded_rect([0.0, 3.0, w, h - 6.0], (h - 6.0) / 2.0, well)
                .rect([at(0.44), 3.0, at(0.46) - at(0.44), h - 6.0], muted.alpha(0.5))
                .rect([at(0.46), 3.0, at(0.48) - at(0.46), h - 6.0], fg)
                .line([at(0.44), 0.0], [at(0.44), h], 2.0, LineCap::Round, fg)
                .line([at(0.48), 0.0], [at(0.48), h], 2.0, LineCap::Round, fg)
        }))
        .child(text("2¢ FEE · +2 PTS EDGE").font(LABEL_LIGHT).color(k.muted).self_center());
    let funnel = col()
        .w_full()
        .gap(3.0)
        .items_center()
        .child(text("~600 PRICES").font(LABEL_LIGHT).color(fg).w_frac(1.0).align(Align::Center).py(2.0).radius(5.0).fill(well))
        .child(
            text("PRICED VS FAIR")
                .font(LABEL_LIGHT)
                .color(fg)
                .w_frac(0.72)
                .align(Align::Center)
                .py(2.0)
                .radius(5.0)
                .fill(muted.alpha(0.25)),
        )
        .child(text("5 PICKS + COMBO").font(LABEL).color(k.bg).w_frac(0.44).align(Align::Center).py(2.0).radius(5.0).fill(fg));
    let mut grades = row().w_full().gap(6.0);
    for (g, range, color) in [("THIN", "UNDER 1 PT", muted.alpha(0.4)), ("EDGE", "1–3 PTS", fg.alpha(0.55)), ("STRONG", "3+ PTS", fg)] {
        grades = grades.child(
            col()
                .w(0.0)
                .grow(1.0)
                .gap(4.0)
                .items_center()
                .child(el().w_full().h(8.0).radius(4.0).fill(color))
                .child(text(g).font(LABEL).color(k.fg))
                .child(text(range).font(LABEL_LIGHT).color(k.muted)),
        );
    }
    // Picked at 44¢; Kalshi at 47¢ by the start: beat the close by 3.
    let close = col()
        .w_full()
        .gap(2.0)
        .child(el().w_full().h(44.0).shape_with(move |[w, h], _| {
            let path = [44.0, 44.5, 44.0, 45.5, 46.0, 45.5, 47.0f32];
            let x = |i: usize| 4.0 + i as f32 / (path.len() - 1) as f32 * (w - 8.0);
            let y = |c: f32| h - 4.0 - (c - 43.5) / 4.0 * (h - 8.0);
            let line: Vec<[f32; 2]> = path.iter().enumerate().map(|(i, c)| [x(i), y(*c)]).collect();
            let mut s = Shape::new();
            let mut t = 0.0;
            while t < w {
                s = s.line([t, y(44.0)], [(t + 4.0).min(w), y(44.0)], 1.0, LineCap::Butt, muted);
                t += 7.0;
            }
            s.stroke(line, 2.0, fg)
        }))
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text("PICK 44¢").font(LABEL_LIGHT).color(k.muted))
                .child(text("CLOSE 47¢ · +3").font(LABEL).color(k.fg)),
        );
    [
        step(1, "Kalshi vs the sharp books. The gap after the fee is the edge.", edge, k),
        step(2, "Main lines only, cut to the biggest edges that recent form doesn't argue against.", funnel, k),
        step(3, "Some days Kalshi is priced about right, so picks are Thin.", grades, k),
        step(4, "Kalshi moving toward the pick before the game: a good pick, win or lose.", close, k),
    ]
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
            tile(
                "Beat the close",
                beat,
                k.fg,
                Some(if s.closed > 0 { format!("{} of {}", s.beat_close, s.closed) } else { "after first starts".into() }),
                k,
            ),
            tile("Avg vs close", s.avg_clv.map(pts).unwrap_or_else(|| "—".into()), k.fg, Some("closing line value".into()), k),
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
    let explain = s.more.explain;
    let mut head = row().w_full().gap(10.0).center_y().child(text("SHARP PICKS").font(LABEL).color(k.muted).w(0.0).grow(1.0));
    if let Load::Ready(Some(sl)) = &s.more.slate {
        head = head.child(text(short_day(&sl.day)).font(LABEL_LIGHT).color(k.muted));
    }
    head = head.child(
        pill("how-picks", if explain { "HIDE" } else { "HOW PICKS WORK" }, k)
            .checked(explain)
            .on_press(move |s: &mut State| s.more.explain = !explain),
    );
    let mut c = col().key("sharp").w_full().gap(10.0).mt(10.0).child(head);
    if explain {
        c = c.child(explainer(k));
    }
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
            text("The first slate comes out at 10am Eastern.")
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
