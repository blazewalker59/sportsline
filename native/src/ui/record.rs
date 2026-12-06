//! Your record (the web's PredictionRecord): a range (7D, 30D, all, or two days picked), the
//! totals, the trend (daily volume as bars, running P&L as a line), "are you beating the odds?"
//! (CalibrationChart), what's worth noticing, and where you win and lose. Built on the Mac from
//! `/predictions/record` (api/record.rs). The two charts are drawn here with Rune shapes.

use chrono::NaiveDate;
use rune::{Align, Color, El, Key, LineCap, Shape, col, el, row, text};

use super::format::*;
use super::theme::*;
use crate::api::record::{Calibration, Line, OddsWindow, Outcome, RangeKey, Record, Tone};
use crate::app::extras::Breakdown;
use crate::app::{Load, State};

// ---------------------------------------------------------------- Shared pieces

/// A stat tile: its label, the number, and a line under it.
pub fn tile(label: &str, value: String, color: Color, sub: Option<String>, k: Sig) -> El {
    let mut c = col()
        .gap(3.0)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .padding(12.0)
        .radius(14.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(text(label.to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate())
        .child(text(value).font(NUM_SM).color(color).truncate());
    if let Some(s) = sub {
        c = c.child(text(s.to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate());
    }
    c
}

/// Tiles three to a row.
pub fn tile_grid(key: &'static str, tiles: Vec<El>) -> El {
    let mut g = col().key(key).w_full().gap(8.0);
    let mut it = tiles.into_iter().peekable();
    while it.peek().is_some() {
        let mut r = row().w_full().gap(8.0);
        for _ in 0..3 {
            r = r.child(it.next().unwrap_or_else(|| el().w(0.0).grow(1.0)));
        }
        g = g.child(r);
    }
    g
}

/// The keyboard-focus ring (Signal: 2pt, offset 2pt, signal orange; keyboard focus only).
pub fn ring(e: El) -> El {
    e.focus_ring(2.0, 2.0, signal())
}

/// A segmented control (the web's Segmented): one key pressed among a few. Tab reaches the
/// pressed one; ← and → choose the one beside it (wrapping), Return or Space the focused one.
pub fn segmented<T: Copy + PartialEq + 'static>(
    key: &str,
    label: &str,
    options: &[(T, &str)],
    value: T,
    on: fn(&mut State, T),
    k: Sig,
) -> El {
    let values: Vec<T> = options.iter().map(|o| o.0).collect();
    let at = values.iter().position(|v| *v == value).unwrap_or(0);
    let prefix = key.to_string();
    let mut r = row()
        .key(key.to_string())
        .role("tablist")
        .label(label.to_string())
        .focus_group()
        .w_full()
        .gap(3.0)
        .padding(3.0)
        .radius(11.0)
        .fill(k.well)
        .on_key(move |s: &mut State, ev: &rune::KeyEvent, tx| {
            let n = values.len();
            let next = match ev.key {
                rune::Key::Left | rune::Key::Up => (at + n - 1) % n,
                rune::Key::Right | rune::Key::Down => (at + 1) % n,
                rune::Key::Home => 0,
                rune::Key::End => n - 1,
                _ => return false,
            };
            if next != at {
                on(s, values[next]);
            }
            tx.focus(format!("{prefix}-{next}"), true);
            true
        });
    for (i, (v, name)) in options.iter().copied().enumerate() {
        let on_ = v == value;
        r = r.child(ring(
            text(name.to_string())
                .key(format!("{key}-{i}"))
                .role("tab")
                .label(name.to_string())
                .checked(on_)
                .focusable(true)
                .press_on_return()
                .font(LABEL)
                .color(if on_ { k.fg } else { k.muted })
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .align(Align::Center)
                .py(7.0)
                .radius(8.0)
                .fill(if on_ { k.surface } else { k.well })
                .border(1.0, if on_ { k.border } else { k.well })
                .on_press(move |s: &mut State| on(s, v)),
        ));
    }
    r
}

/// A chart's frame: a legend over it, its headline on the right, a footnote under.
fn chart_card(
    key: &'static str,
    legend: Vec<(Color, &str, bool)>,
    headline: Option<(String, Color)>,
    chart: El,
    foot: Option<El>,
    k: Sig,
) -> El {
    let mut lg = row().gap(12.0).center_y().w(0.0).grow(1.0).min_w(0.0);
    for (c, name, line) in legend {
        let mark = if line { el().w(14.0).h(2.0).radius(1.0).fill(c) } else { el().size(8.0, 8.0).radius(4.0).fill(c) };
        lg = lg.child(row().gap(5.0).center_y().child(mark).child(text(name.to_uppercase()).font(LABEL_LIGHT).color(k.muted)));
    }
    let mut head = row().w_full().center_y().child(lg);
    if let Some((h, c)) = headline {
        head = head.child(text(h).font(BODY_BOLD).color(c));
    }
    let mut c = card(k).key(key).child(head).child(chart);
    if let Some(f) = foot {
        c = c.child(f);
    }
    c
}

/// A dashed line from `a` to `b`.
fn dashed(mut s: Shape, a: [f32; 2], b: [f32; 2], w: f32, color: Color) -> Shape {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 {
        return s;
    }
    let n = (len / 7.0).floor() as usize;
    for i in 0..=n {
        let t0 = i as f32 * 7.0 / len;
        let t1 = ((i as f32 * 7.0 + 4.0) / len).min(1.0);
        if t0 >= 1.0 {
            break;
        }
        s = s.line([a[0] + dx * t0, a[1] + dy * t0], [a[0] + dx * t1, a[1] + dy * t1], w, LineCap::Butt, color);
    }
    s
}

/// A pill with an owned key.
pub fn pill_owned(key: String, label: &str, k: Sig) -> El {
    text(label.to_string())
        .key(key)
        .role("button")
        .label(label.to_string())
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

pub fn pct_or_dash(n: Option<f64>) -> String {
    n.map(pct).unwrap_or_else(|| "—".into())
}

// ---------------------------------------------------------------- Calibration

/// The words around the calibration chart: the Viewer's predictions, or Sharp picks'.
pub struct CalCopy {
    pub x: &'static str,
    pub y: &'static str,
    pub legend: &'static str,
    pub versus: &'static str,
    pub noun: &'static str,
    pub footnote: &'static str,
}

pub const YOURS: CalCopy = CalCopy {
    x: "Chance you bought in at",
    y: "How often you won",
    legend: "Your predictions, by price",
    versus: "the odds implied",
    noun: "settled predictions",
    footnote: "Above the line, you beat the price.",
};

/// "Won 6 pts less often than the odds implied".
pub fn edge_text(edge: f64, versus: &str) -> String {
    let points = (edge.abs() * 100.0).round() as i64;
    if points == 0 {
        format!("Won about as often as {versus}")
    } else {
        format!("Won {points} pt{} {} often than {versus}", if points == 1 { "" } else { "s" }, if edge > 0.0 { "more" } else { "less" })
    }
}

/// Buckets as dots (area by how many bets) over a dashed fair line; above it, beating the price.
pub fn calibration_chart(key: &'static str, c: &Calibration, copy: &CalCopy, k: Sig) -> Option<El> {
    let edge = c.edge?;
    if c.count == 0 {
        return None;
    }
    let largest = c.buckets.iter().map(|b| b.count).max().unwrap_or(1).max(1) as f32;
    let pts: Vec<(f32, f32, f32)> =
        c.buckets.iter().map(|b| (b.implied as f32, b.actual as f32, 4.0 + 10.0 * (b.count as f32 / largest).sqrt())).collect();
    let (muted, grid, dot, ring) = (k.muted, k.border, signal().alpha(0.8), k.surface);
    let plot = el().w_full().h(200.0).shape_with(move |[w, h], _| {
        let (pad, x0) = (6.0, 4.0);
        let (pw, ph) = (w - x0 - pad, h - 2.0 * pad);
        let at = |x: f32, y: f32| [x0 + x * pw, pad + (1.0 - y) * ph];
        let mut s = Shape::new();
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            s = s.line(at(0.0, t), at(1.0, t), 1.0, LineCap::Butt, grid).line(at(t, 0.0), at(t, 1.0), 1.0, LineCap::Butt, grid);
        }
        s = dashed(s, at(0.0, 0.0), at(1.0, 1.0), 1.5, muted);
        for (x, y, r) in &pts {
            let [cx, cy] = at(*x, *y);
            let ring_pts: Vec<[f32; 2]> = (0..24)
                .map(|i| (i as f32) * std::f32::consts::TAU / 24.0)
                .map(|a| [cx + (r + 1.5) * a.cos(), cy + (r + 1.5) * a.sin()])
                .collect();
            let disc: Vec<[f32; 2]> =
                (0..24).map(|i| (i as f32) * std::f32::consts::TAU / 24.0).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect();
            s = s.fill(ring_pts, ring).fill(disc, dot);
        }
        s
    });
    let axis = |labels: [&str; 3]| {
        row()
            .w_full()
            .justify_between()
            .child(text(labels[0]).font(LABEL_LIGHT).color(k.muted))
            .child(text(labels[1]).font(LABEL_LIGHT).color(k.muted))
            .child(text(labels[2]).font(LABEL_LIGHT).color(k.muted))
    };
    let chart = col()
        .w_full()
        .gap(4.0)
        .label(format!("{}, over {} {}", edge_text(edge, copy.versus), c.count, copy.noun))
        .role("img")
        .child(text(format!("↑ {}", copy.y.to_uppercase())).font(LABEL_LIGHT).color(k.muted))
        .child(plot)
        .child(axis(["0%", "50%", "100%"]))
        .child(text(format!("{} →", copy.x.to_uppercase())).font(LABEL_LIGHT).color(k.muted).self_end());
    let tone_c = if edge > 0.005 {
        k.gain
    } else if edge < -0.005 {
        k.live
    } else {
        k.fg
    };
    let head = format!(
        "{}{} pts",
        if edge > 0.0 {
            "+"
        } else if edge < 0.0 {
            "−"
        } else {
            ""
        },
        (edge.abs() * 100.0).round()
    );
    let foot =
        wrapping(format!("{}, over {} {}. {}", edge_text(edge, copy.versus), c.count, copy.noun, copy.footnote)).font(SMALL).color(k.muted);
    Some(chart_card(key, vec![(signal(), copy.legend, false), (k.muted, "Fair", true)], Some((head, tone_c)), chart, Some(foot), k))
}

// ---------------------------------------------------------------- Trend

fn trend_chart(r: &Record, k: Sig) -> Option<El> {
    if r.days.len() < 2 {
        return None;
    }
    let mut running = 0.0;
    let rows: Vec<(f32, f32)> = r
        .days
        .iter()
        .map(|d| {
            running += d.pnl;
            (d.staked as f32, running as f32)
        })
        .collect();
    let end = running;
    let line_c = if end >= 0.0 { k.gain } else { k.live };
    let (bar_c, zero_c) = (signal().alpha(0.8), k.muted);
    let max_staked = rows.iter().map(|r| r.0).fold(1.0f32, f32::max);
    let lo = rows.iter().map(|r| r.1).fold(0.0f32, f32::min);
    let hi = rows.iter().map(|r| r.1).fold(0.0f32, f32::max);
    let span = (hi - lo).max(1.0);
    let n = rows.len();
    let plot = el().w_full().h(150.0).shape_with(move |[w, h], _| {
        let pad = 6.0;
        let band = w / n as f32;
        let bar_w = (band * 0.75).max(1.0);
        let y_money = |v: f32| pad + (1.0 - (v - lo) / span) * (h - 2.0 * pad);
        let mut s = Shape::new();
        for (i, (staked, _)) in rows.iter().enumerate() {
            let bh = (staked / max_staked) * (h - 2.0 * pad);
            s = s.rounded_rect([i as f32 * band + (band - bar_w) / 2.0, h - pad - bh, bar_w, bh.max(1.0)], 2.0_f32.min(bar_w / 2.0), bar_c);
        }
        s = dashed(s, [0.0, y_money(0.0)], [w, y_money(0.0)], 1.0, zero_c);
        let line: Vec<[f32; 2]> = rows.iter().enumerate().map(|(i, (_, run))| [i as f32 * band + band / 2.0, y_money(*run)]).collect();
        s.stroke(line, 2.0, line_c)
    });
    let short = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|d| d.format("%b %-d").to_string()).unwrap_or_default();
    let first = r.days.first().map(|d| short(&d.day)).unwrap_or_default();
    let last = r.days.last().map(|d| short(&d.day)).unwrap_or_default();
    let chart = col()
        .w_full()
        .gap(4.0)
        .role("img")
        .label(format!("Volume over {n} days; running profit and loss ends at {}", signed(end)))
        .child(plot)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text(first).font(LABEL_LIGHT).color(k.muted))
                .child(text(format!("PEAK DAY {}", money(max_staked as f64))).font(LABEL_LIGHT).color(k.muted))
                .child(text(last).font(LABEL_LIGHT).color(k.muted)),
        );
    Some(chart_card(
        "record-trend",
        vec![(signal(), "Daily volume", false), (line_c, "Running P&L", true)],
        Some((signed(end), line_c)),
        chart,
        None,
        k,
    ))
}

// ---------------------------------------------------------------- The section

pub fn section(s: &State, k: Sig) -> El {
    let mut c = col().key("record").w_full().gap(10.0).child(super::theme::section("YOUR RECORD".into(), k));
    c = c.child(segmented("record-range", "Range", &RangeKey::ALL, s.more.range, |s, v| s.set_range(v), k));
    if s.more.range == RangeKey::Custom {
        let (a, b) = s.more.custom;
        // A day picker: ← and → (or the keys) move the day; Return isn't needed.
        let stepper = |key: &'static str, label: &'static str, day: NaiveDate, from: bool| {
            row()
                .key(key)
                .role("group")
                .label(format!("{label} {}", day.format("%B %-d, %Y")))
                .focusable(true)
                .focus_ring(2.0, 2.0, signal())
                .gap(6.0)
                .center_y()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .padding(6.0)
                .radius(10.0)
                .fill(k.well)
                .on_key(move |s: &mut State, ev: &rune::KeyEvent, _| match ev.key {
                    Key::Left | Key::Down => {
                        s.shift_custom(from, -1);
                        true
                    }
                    Key::Right | Key::Up => {
                        s.shift_custom(from, 1);
                        true
                    }
                    _ => false,
                })
                .child(text(label.to_string()).font(LABEL_LIGHT).color(k.muted))
                .child(text(day.format("%a %b %-d, %Y").to_string()).font(LABEL).color(k.fg).w(0.0).grow(1.0).truncate())
                .child(
                    pill_owned(format!("{key}-back"), "‹", k)
                        .label(format!("{label} a day earlier"))
                        .on_press(move |s: &mut State| s.shift_custom(from, -1)),
                )
                .child(
                    pill_owned(format!("{key}-on"), "›", k)
                        .label(format!("{label} a day later"))
                        .on_press(move |s: &mut State| s.shift_custom(from, 1)),
                )
        };
        c = c.child(row().w_full().gap(8.0).child(stepper("custom-from", "FROM", a, true)).child(stepper("custom-to", "TO", b, false)));
    }
    let summary = match s.more.record.as_ref().map(|(_, l)| l) {
        Some(Load::Ready(r)) => r,
        Some(Load::Failed(e)) => {
            return c.child(
                row()
                    .key("record-error")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .padding(12.0)
                    .radius(12.0)
                    .fill(k.well)
                    .child(wrapping(format!("Couldn’t load your record: {e}")).font(SMALL).color(k.live).w(0.0).grow(1.0))
                    .child(pill("record-retry", "TRY AGAIN", k).on_press(|s: &mut State| s.load_record())),
            );
        }
        _ => return c.child(text("Loading your record…").key("record-loading").font(SMALL).color(k.muted)),
    };
    let r = &summary.record;
    if r.totals.line.count == 0 {
        return c.child(
            text("No predictions in this range.")
                .key("record-empty")
                .font(SMALL)
                .color(k.muted)
                .w_full()
                .align(Align::Center)
                .padding(18.0)
                .radius(14.0)
                .fill(k.well),
        );
    }
    let t = &r.totals;
    c = c.child(tile_grid(
        "record-tiles",
        vec![
            tile("Volume", money(t.line.staked), k.fg, None, k),
            tile("Predictions", t.line.count.to_string(), k.fg, (t.open > 0).then(|| format!("{} open", t.open)), k),
            tile(
                "Net P&L",
                signed(t.line.pnl),
                tone(t.line.pnl, k),
                Some(if t.settled > 0 { format!("{} settled", t.settled) } else { "none settled".into() }),
                k,
            ),
            tile("Win rate", pct_or_dash(t.line.win_rate()), k.fg, Some(format!("{}–{}", t.line.won, t.line.lost)), k),
            tile("Return", pct_or_dash(t.roi), t.roi.map(|r| tone(r, k)).unwrap_or(k.fg), Some("on settled".into()), k),
            tile("Avg stake", money(t.avg_stake), k.fg, None, k),
        ],
    ));
    if let Some(ch) = trend_chart(r, k) {
        c = c.child(ch);
    }
    if let Some(ch) = calibration_chart("record-calibration", &summary.calibration, &YOURS, k) {
        c = c.child(ch);
    }
    if !r.insights.is_empty() {
        let mut list = card(k).key("insights").gap(6.0);
        for i in &r.insights {
            let (glyph, color) = match i.tone {
                Tone::Good => ("▲", k.gain),
                Tone::Bad => ("▼", k.live),
                Tone::Neutral => ("◐", k.muted),
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(text(glyph).font(SMALL).color(color).w(12.0))
                    .child(wrapping(i.text.clone()).font(SMALL).color(k.fg).w(0.0).grow(1.0)),
            );
        }
        c = c.child(list);
    }
    c = c.child(breakdowns(s, r, k));
    let mut notes: Vec<(String, Color)> = vec![];
    if let Some(st) = &r.streak {
        let won = st.kind == Outcome::Won;
        notes.push((format!("STREAK: {}{}", st.length, if won { "W" } else { "L" }), if won { k.gain } else { k.live }));
    }
    if r.longest_win > 1 {
        notes.push((format!("LONGEST WIN RUN: {}", r.longest_win), k.muted));
    }
    if let Some(b) = t.best.as_ref().and_then(|e| e.pnl) {
        notes.push((format!("BEST: {}", signed(b)), k.gain));
    }
    if let Some(w) = t.worst.as_ref().and_then(|e| e.pnl) {
        notes.push((format!("WORST: {}", signed(w)), k.live));
    }
    if t.open > 0 {
        notes.push((format!("OPEN STAKE: {}", money(t.open_staked)), k.muted));
    }
    let mut foot = row().key("record-foot").w_full().gap(14.0).flex_wrap();
    for (t, color) in notes {
        foot = foot.child(text(t).font(LABEL_LIGHT).color(color));
    }
    c.child(foot)
}

fn breakdowns(s: &State, r: &Record, k: Sig) -> El {
    let mut tabs: Vec<(Breakdown, &str)> = vec![(Breakdown::Sport, "SPORT"), (Breakdown::Market, "MARKET")];
    if !r.by_combo_size.is_empty() {
        tabs.push((Breakdown::Size, "COMBO SIZE"));
    }
    if !r.legs.by_market.is_empty() {
        tabs.push((Breakdown::Legs, "LEGS"));
    }
    let tab = if tabs.iter().any(|(b, _)| *b == s.more.breakdown) { s.more.breakdown } else { Breakdown::Sport };
    let mut c = card(k).key("breakdowns").child(segmented("breakdown", "Breakdown", &tabs, tab, |s, v| s.more.breakdown = v, k));
    let head = |cells: &[(&str, f32)]| {
        let mut r = row().w_full().gap(8.0);
        for (i, (h, w)) in cells.iter().enumerate() {
            let t = text(h.to_uppercase()).font(LABEL_LIGHT).color(k.muted);
            r = r.child(if i == 0 { t.w(0.0).grow(1.0) } else { t.w(*w).align(Align::End) });
        }
        r
    };
    if tab == Breakdown::Legs {
        c = c.child(head(&[("Leg", 0.0), ("Hit", 40.0), ("Miss", 40.0), ("Rate", 44.0)]));
        let leg_row = |l: &Line, bold: bool| {
            row()
                .w_full()
                .gap(8.0)
                .child(text(l.label.clone()).font(if bold { BODY_BOLD } else { SMALL }).color(k.fg).truncate().w(0.0).grow(1.0))
                .child(text(l.won.to_string()).font(SMALL).color(k.fg).w(40.0).align(Align::End))
                .child(text(l.lost.to_string()).font(SMALL).color(k.muted).w(40.0).align(Align::End))
                .child(text(pct_or_dash(l.win_rate())).font(BODY_BOLD).color(k.fg).w(44.0).align(Align::End))
        };
        for l in &r.legs.by_market {
            c = c.child(leg_row(l, false));
        }
        let all = Line { label: "All legs".into(), won: r.legs.won, lost: r.legs.lost, ..Line::default() };
        c = c.child(leg_row(&all, true));
        if r.near_misses > 0 {
            c = c.child(
                text(format!("{} lost {} missed by a single leg.", r.near_misses, if r.near_misses == 1 { "combo" } else { "combos" }))
                    .font(SMALL)
                    .color(k.muted),
            );
        }
        return c;
    }
    let lines = match tab {
        Breakdown::Market => &r.by_market,
        Breakdown::Size => &r.by_combo_size,
        _ => &r.by_sport,
    };
    c = c.child(head(&[("Group", 0.0), ("#", 28.0), ("Won", 40.0), ("Staked", 64.0), ("P&L", 72.0)]));
    for l in lines {
        c = c.child(
            row()
                .w_full()
                .gap(8.0)
                .child(text(l.label.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                .child(text(l.count.to_string()).font(SMALL).color(k.muted).w(28.0).align(Align::End))
                .child(text(pct_or_dash(l.win_rate())).font(SMALL).color(k.fg).w(40.0).align(Align::End))
                .child(text(money(l.staked)).font(SMALL).color(k.muted).w(64.0).align(Align::End))
                .child(text(signed(l.pnl)).font(BODY_BOLD).color(tone(l.pnl, k)).w(72.0).align(Align::End)),
        );
    }
    c
}

/// The odds chart's window keys.
pub fn odds_windows(s: &State, k: Sig) -> El {
    segmented("odds-window", "Odds over", &OddsWindow::ALL, s.more.odds_window, |s, w| s.set_odds_window(w), k)
}
