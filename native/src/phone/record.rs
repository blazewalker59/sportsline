//! The Record (predictions/PredictionRecord.tsx, RecordTrend.tsx, CalibrationChart.tsx): volume and
//! results over a range, the trend, whether they beat the price, the patterns worth noticing, and
//! where they win and lose.

use chrono::{Datelike, Local, Months, NaiveDate};
use rune::shape::LineCap;
use rune::tok::TextStyle;
use rune::{Align, Color, El, Shape, Tx, canvas, col, el, icon, row, text};

use super::kalshi::*;
use super::{Frame, TOUCH, icons, nav};
use crate::api::record::{Calibration, Line, Outcome, RangeKey, Record, Tone};
use crate::app::extras::Breakdown;
use crate::app::{Load, State};
use crate::ui::charts::{Swatch, chart_card, circle_points, dashed, nice_max};
use crate::ui::format::*;
use crate::ui::record::{CalCopy, edge_text, pct_or_dash};
use crate::ui::signal::*;
use crate::ui::theme::*;

pub fn section(s: &State, f: Frame) -> El {
    let k = f.k;
    let mut c = col().key("record").w_full().min_w(0.0).gap(12.0).child(section_label("Your record", None, None, k));
    c = c.child(choice("record-range", "Range", &RangeKey::ALL, s.more.range, |s, v| s.set_range(v), k));
    if s.more.range == RangeKey::Custom {
        c = c.child(days(s, f));
    }
    let sum = match s.more.record.as_ref().map(|(_, l)| l) {
        Some(Load::Ready(r)) => r,
        Some(Load::Failed(why)) => {
            return c.child(nav::trouble("record-error", "Couldn’t load your record.", why, State::load_record, k));
        }
        _ => return c.child(nav::waiting("your record", &[150.0, 190.0], k)),
    };
    let r = &sum.record;
    if r.totals.line.count == 0 {
        return c.child(super::game::quiet("record-empty", "No predictions in this range.", k));
    }
    let t = &r.totals;
    c = c.child(stats(
        "record-stats",
        vec![
            ("Volume", usd(t.line.staked), k.fg, None),
            ("Predictions", t.line.count.to_string(), k.fg, (t.open > 0).then(|| format!("{} open", t.open))),
            (
                "Net P&L",
                usd_change(t.line.pnl),
                money_ink(t.line.pnl, k),
                Some(if t.settled > 0 { format!("{} settled", t.settled) } else { "none settled".into() }),
            ),
            ("Win rate", pct_or_dash(t.line.win_rate()), k.fg, Some(format!("{}–{}", t.line.won, t.line.lost))),
            ("Return", pct_or_dash(t.roi), t.roi.map_or(k.fg, |r| money_ink(r, k)), None),
            ("Avg stake", usd(t.avg_stake), k.fg, None),
        ],
        f,
        k,
    ));
    c = c.children(trend(r, f)).children(calibration("record-calibration", &sum.calibration, &YOURS, f));
    c.children(insights(r, k)).child(breakdowns(s, r, f)).child(foot(r, k))
}

/// The patterns worth noticing (PredictionRecord.tsx `insights`).
fn insights(r: &Record, k: Sig) -> Option<El> {
    let mut c = panel(k).key("insights").role("list").label("Worth noticing").w_full().min_w(0.0).px(16.0).py(12.0).gap(8.0);
    for i in &r.insights {
        let (mark, ink) = match i.tone {
            Tone::Good => ("▲", money_ink(1.0, k)),
            Tone::Bad => ("▼", money_ink(-1.0, k)),
            Tone::Neutral => ("◐", k.muted),
        };
        c = c.child(
            row()
                .role("listitem")
                .label(i.text.clone())
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(text(mark).font(TEXT_XS.lh(20.0)).color(ink).w(12.0))
                .child(wrapping(i.text.clone()).font(TEXT_SM).color(k.fg).w(0.0).grow(1.0)),
        );
    }
    (!r.insights.is_empty()).then_some(c)
}

fn foot(r: &Record, k: Sig) -> El {
    let t = &r.totals;
    let mut notes: Vec<(&str, String, Color)> = vec![];
    if let Some(x) = &r.streak {
        let won = x.kind == Outcome::Won;
        notes.push(("Streak", format!("{}{}", x.length, if won { "W" } else { "L" }), if won { k.gain } else { k.negative }));
    }
    if r.longest_win > 1 {
        notes.push(("Longest win run", r.longest_win.to_string(), k.muted));
    }
    if r.near_misses > 0 {
        notes.push(("Combos lost by a leg", r.near_misses.to_string(), k.muted));
    }
    for (name, one) in [("Best", &t.best), ("Worst", &t.worst)] {
        if let Some(d) = one.as_ref().and_then(|e| e.pnl) {
            notes.push((name, usd_change(d), money_ink(d, k)));
        }
    }
    if t.open > 0 {
        notes.push(("Open stake", usd(t.open_staked), k.muted));
    }
    let mut c = row().key("record-foot").w_full().min_w(0.0).gap(14.0).flex_wrap();
    for (name, value, ink) in notes {
        c = c.child(row().gap(5.0).child(label(format!("{name}:"), k)).child(text(value).font(LABEL_3XS_BOLD).color(ink)));
    }
    c
}

// ---------------------------------------------------------------- A custom range

fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Its first and last day, each opening a month to pick from.
fn days(s: &State, f: Frame) -> El {
    let k = f.k;
    let (a, b) = s.more.custom;
    let field = |key: &'static str, name: &'static str, day: NaiveDate, first: bool| {
        well(row(), k)
            .key(key)
            .role("button")
            .label(format!("{name} {}", day.format("%B %-d, %Y")))
            .focusable(true)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .min_h(TOUCH)
            .px(12.0)
            .py(6.0)
            .center_y()
            .radius(12.0)
            .child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(label(name, k))
                    .child(text(day.format("%b %-d, %Y").to_string()).font(TEXT_SM_SEMI).color(k.fg)),
            )
            .on_press(move |s: &mut State| s.phone.predictions.picking = Some((first, day)))
    };
    let r = if f.width < 280.0 { col() } else { row() };
    r.w_full().min_w(0.0).gap(8.0).child(field("custom-from", "From", a, true).w_full()).child(field("custom-to", "To", b, false).w_full())
}

pub fn day_sheet(s: &State, f: Frame) -> Option<El> {
    let (first, shown) = s.phone.predictions.picking?;
    let name = if first { "First day" } else { "Last day" };
    Some(super::sheet("day-sheet", name, f, month(s, first, shown, name, f), |s| s.phone.predictions.picking = None))
}

fn month(s: &State, first: bool, shown: NaiveDate, name: &str, f: Frame) -> El {
    let k = f.k;
    let (a, b) = s.more.custom;
    let (chosen, least, most) = if first { (a, NaiveDate::MIN, b) } else { (b, a, today()) };
    let start = shown.with_day(1).unwrap_or(shown);
    let turn = |key: &'static str, said: &'static str, glyph, to: Option<NaiveDate>| {
        let cap = key_cap(el().size(TOUCH, 40.0).radius(22.0).center(), false, k).key(key).role("button").label(said);
        let cap = cap.child(icon(glyph, 16.0).color(k.fg));
        match to {
            Some(day) => cap.focusable(true).on_press(move |s: &mut State| s.phone.predictions.picking = Some((first, day))),
            None => cap.disabled(true).opacity(0.3),
        }
    };
    let before = start.checked_sub_months(Months::new(1)).filter(|_| start > least);
    let after = start.checked_add_months(Months::new(1)).filter(|d| *d <= most);
    let cell = ((f.width - 32.0) / 7.0).floor();
    let mut c = col()
        .key("month")
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .center_y()
                .pb(6.0)
                .child(turn("month-back", "Earlier month", &icons::CHEVRON_LEFT, before))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .items_center()
                        .child(label(name, k))
                        .child(text(start.format("%B %Y").to_string()).font(TITLE).color(k.fg)),
                )
                .child(turn("month-on", "Later month", &icons::CHEVRON_RIGHT, after)),
        )
        .child(row().justify_center().children(["S", "M", "T", "W", "T", "F", "S"].map(|d| el().w(cell).center().child(label(d, k)))));
    let lead = start.weekday().num_days_from_sunday() as i64;
    // Six weeks always, so the sheet keeps its height from month to month.
    for week in 0..6 {
        let mut r = row().w_full().justify_center();
        for day in 0..7 {
            let d = start + chrono::Duration::days(week * 7 + day - lead);
            if d.month() != start.month() {
                r = r.child(el().size(cell, 42.0));
                continue;
            }
            let (on, can) = (d == chosen, d >= least && d <= most);
            let ink = if on {
                k.bg
            } else if can {
                k.fg
            } else {
                k.muted.alpha(0.5)
            };
            let face = el().size(cell.min(38.0), 38.0).radius(12.0).center();
            let face = if on { face.fill(k.fg) } else { face };
            let weight = if d == today() { 800.0 } else { 500.0 };
            let e = el()
                .key(format!("pick-{}", d.format("%Y-%m-%d")))
                .role("button")
                .label(d.format("%A, %B %-d").to_string())
                .checked(on)
                .size(cell, 42.0)
                .center()
                .child(face.child(text(d.day().to_string()).font(TextStyle::new(15.0, weight).features("\"tnum\"")).color(ink)));
            r = r.child(if can {
                e.focusable(true).on_press(move |s: &mut State, tx: &mut Tx| {
                    let was = if first { s.more.custom.0 } else { s.more.custom.1 };
                    s.shift_custom(first, (d - was).num_days());
                    s.phone.predictions.picking = None;
                    tx.haptic(rune::Haptic::Selection);
                })
            } else {
                e.disabled(true)
            });
        }
        c = c.child(r);
    }
    c
}

// ---------------------------------------------------------------- Charts

/// Each day's volume as bars, and the running profit or loss as a line on its own scale.
fn trend(r: &Record, f: Frame) -> Option<El> {
    const H: f32 = 180.0;
    const TOP: f32 = 8.0;
    const BOTTOM: f32 = 22.0;
    let k = f.k;
    if r.days.len() < 2 {
        return None;
    }
    let mut run = 0.0;
    let rows: Vec<(f64, f64)> = r
        .days
        .iter()
        .map(|d| {
            run += d.pnl;
            (d.staked, run)
        })
        .collect();
    let ink = if run >= 0.0 { k.gain } else { k.negative };
    let most = nice_max(rows.iter().map(|r| r.0).fold(0.0, f64::max));
    let up = rows.iter().map(|r| r.1).fold(0.0, f64::max);
    let down = -rows.iter().map(|r| r.1).fold(0.0, f64::min);
    // Even gridlines either side of zero.
    let step = nice_max(up.max(down) / 2.0);
    let (hi, lo) = ((up / step).ceil() * step, -(down / step).ceil() * step);
    let short = |v: f64| {
        let t = if v.abs() >= 1000.0 { format!("{}k", num((v / 100.0).round() / 10.0)) } else { num(v.round()) };
        format!("${t}")
    };
    let signed_short = |v: f64| {
        if v == 0.0 { "$0".to_string() } else { format!("{}{}", if v > 0.0 { "+" } else { "−" }, short(v.abs())) }
    };
    let w = f.width - 32.0 - 2.0 - 20.0;
    let (left, right, floor) = (42.0, w - 48.0, H - BOTTOM);
    let y = |v: f64| TOP + (1.0 - ((v - lo) / (hi - lo).max(1e-9))) as f32 * (floor - TOP);
    let mut sh = Shape::new().view_box(w, H);
    let mut over = el().absolute(0.0, 0.0).size(w, H);
    for i in 0..=2 {
        let at = floor - i as f32 / 2.0 * (floor - TOP);
        sh = sh.line([left, at], [right, at], 1.0, LineCap::Butt, if i == 0 { k.border } else { k.border.alpha(0.55) });
        over = over.child(
            text(short(most * i as f64 / 2.0)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, at - 7.0).w(left - 6.0).align(Align::End),
        );
    }
    let band = (right - left) / rows.len() as f32;
    let bar = (band * 0.75).max(1.0);
    for (i, (staked, _)) in rows.iter().enumerate() {
        let h = (staked / most) as f32 * (floor - TOP);
        if h > 0.0 {
            let at = [left + i as f32 * band + (band - bar) / 2.0, floor - h, bar, h];
            sh = sh.rounded_rect(at, 2.0f32.min(bar / 2.0), k.fg.alpha(0.8));
        }
    }
    sh = dashed(sh, &[[left, y(0.0)], [right, y(0.0)]], 3.0, 3.0, 1.0, k.muted);
    let line: Vec<[f32; 2]> = rows.iter().enumerate().map(|(i, r)| [left + (i as f32 + 0.5) * band, y(r.1)]).collect();
    // A lighter edge, so it reads across the bars.
    sh = sh.stroke(line.clone(), 5.0, k.surface.alpha(0.7)).stroke(line, 2.25, ink);
    let mut v = lo;
    while v <= hi + step / 2.0 {
        over = over.child(text(signed_short(v)).font(LABEL_LIGHT).color(k.muted).absolute(right + 6.0, y(v) - 7.0));
        v += step;
    }
    let day = |i: usize| NaiveDate::parse_from_str(&r.days[i].day, "%Y-%m-%d").map(|d| d.format("%b %-d").to_string()).unwrap_or_default();
    let last = rows.len() - 1;
    let names = if rows.len() <= 4 { (0..rows.len()).collect() } else { vec![0, last / 2, last] };
    for i in names {
        let x = (left + (i as f32 + 0.5) * band - 30.0).min(w - 60.0);
        over = over.child(text(day(i)).font(LABEL_LIGHT).color(k.muted).absolute(x, floor + 7.0).w(60.0).align(Align::Center));
    }
    let plot = el()
        .size(w, H)
        .role("img")
        .label(format!("Volume over {} days; running profit and loss ends at {}", rows.len(), change(run)))
        .child(canvas(sh).size(w, H))
        .child(over);
    let names = vec![("Volume".to_string(), k.fg.alpha(0.8), Swatch::Box), ("Running P&L".into(), ink, Swatch::Line)];
    Some(chart_card("record-trend", names, Some(text(usd_change(run)).font(TEXT_SM_BOLD).color(ink)), plot, k))
}

const YOURS: CalCopy = CalCopy {
    x: "Price paid",
    y: "Won",
    legend: "Won vs. price",
    versus: "the odds implied",
    noun: "settled predictions",
    against: "vs odds",
};

/// How often they won against the chance they bought in at: above the line beats the price.
pub fn calibration(key: &'static str, c: &Calibration, words: &CalCopy, f: Frame) -> Option<El> {
    let k = f.k;
    let edge = c.edge.filter(|_| c.count > 0)?;
    let w = f.width - 32.0 - 2.0 - 20.0;
    let h = (w * 0.72).min(240.0);
    let (left, right, top, floor) = (40.0, w - 12.0, 12.0, h - 22.0);
    let at = |x: f64, y: f64| [left + x as f32 * (right - left), top + (1.0 - y as f32) * (floor - top)];
    let mut sh = Shape::new().view_box(w, h);
    let mut over = el().absolute(0.0, 0.0).size(w, h);
    for i in 0..=4 {
        let t = i as f64 / 4.0;
        let ink = if i == 0 { k.border } else { k.border.alpha(0.55) };
        sh = sh.line(at(0.0, t), at(1.0, t), 1.0, LineCap::Butt, ink).line(at(t, 0.0), at(t, 1.0), 1.0, LineCap::Butt, ink);
        over = over.child(text(pct(t)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, at(0.0, t)[1] - 7.0).w(left - 6.0).align(Align::End));
        if i % 2 == 0 {
            let x = (at(t, 0.0)[0] - 20.0).min(w - 40.0);
            over = over.child(text(pct(t)).font(LABEL_LIGHT).color(k.muted).absolute(x, floor + 7.0).w(40.0).align(Align::Center));
        }
    }
    sh = dashed(sh, &[at(0.0, 0.0), at(1.0, 1.0)], 4.0, 4.0, 1.5, k.muted);
    let most = c.buckets.iter().map(|b| b.count).max().unwrap_or(1).max(1) as f32;
    for b in &c.buckets {
        let r = 4.0 + 8.0 * (b.count as f32 / most).sqrt();
        let [x, y] = at(b.implied, b.actual);
        sh = sh.fill(circle_points(x, y, r + 1.5, 32), k.surface).fill(circle_points(x, y, r, 32), k.fg.alpha(0.8));
    }
    let said = edge_text(edge, words.versus);
    let plot = el().size(w, h).role("img").label(format!("{said}, over {} {}", c.count, words.noun));
    let body = col()
        .w(w)
        .gap(4.0)
        .child(label(format!("↑ {}", words.y), k))
        .child(plot.child(canvas(sh).size(w, h)).child(over))
        .child(row().w_full().justify_end().child(label(format!("{} →", words.x), k)));
    let points = (edge * 100.0).round();
    let head = text(format!(
        "{}{} pts",
        if points > 0.0 {
            "+"
        } else if points < 0.0 {
            "−"
        } else {
            ""
        },
        points.abs()
    ))
    .font(TEXT_SM_BOLD)
    .color(money_ink(points, k));
    Some(chart_card(key, vec![(words.legend.into(), k.fg, Swatch::Box)], Some(head), body, k))
}

// ---------------------------------------------------------------- Where they win and lose

fn breakdowns(s: &State, r: &Record, f: Frame) -> El {
    let k = f.k;
    let mut tabs = vec![(Breakdown::Sport, "Sport"), (Breakdown::Market, "Market")];
    if !r.by_combo_size.is_empty() {
        tabs.push((Breakdown::Size, "Size"));
    }
    if !r.legs.by_market.is_empty() {
        tabs.push((Breakdown::Legs, "Legs"));
    }
    let tab = if tabs.iter().any(|t| t.0 == s.more.breakdown) { s.more.breakdown } else { Breakdown::Sport };
    let c = panel(k).key("breakdowns").padding(12.0).gap(10.0).child(choice(
        "breakdown",
        "Breakdown",
        &tabs,
        tab,
        |s, v| s.more.breakdown = v,
        k,
    ));
    if tab == Breakdown::Legs {
        let line = |l: &Line| vec![(l.won.to_string(), k.fg), (l.lost.to_string(), k.muted), (pct_or_dash(l.win_rate()), k.fg)];
        let mut rows: Vec<_> = r.legs.by_market.iter().map(|l| (l.label.clone(), line(l))).collect();
        let all = Line { won: r.legs.won, lost: r.legs.lost, ..Line::default() };
        rows.push(("All legs".into(), line(&all)));
        let c = c.child(table("leg-table", "Leg", &[("Hit", 38.0), ("Miss", 38.0), ("Rate", 46.0)], rows, k));
        return c;
    }
    let lines = match tab {
        Breakdown::Market => &r.by_market,
        Breakdown::Size => &r.by_combo_size,
        _ => &r.by_sport,
    };
    // What was staked is the first to go on a small phone.
    let wide = f.width >= 350.0;
    let mut heads = vec![("#", 26.0), ("Won", 42.0)];
    if wide {
        heads.push(("Staked", 62.0));
    }
    heads.push(("P&L", 68.0));
    let rows = lines
        .iter()
        .map(|l| {
            let mut v = vec![(l.count.to_string(), k.muted), (pct_or_dash(l.win_rate()), k.fg)];
            if wide {
                v.push((usd(l.staked), k.muted));
            }
            v.push((usd_change(l.pnl), money_ink(l.pnl, k)));
            (l.label.clone(), v)
        })
        .collect();
    c.child(table("line-table", "Group", &heads, rows, k))
}

/// Named rows of figures under their heads; the last column is the one that matters.
pub fn table(key: &'static str, first: &str, heads: &[(&str, f32)], rows: Vec<(String, Vec<(String, Color)>)>, k: Sig) -> El {
    let figure =
        |w: f32, bold: bool| TextStyle::new(if w < 60.0 { 13.0 } else { 12.5 }, if bold { 600.0 } else { 400.0 }).features("\"tnum\"");
    let mut top = row().w_full().min_w(0.0).gap(6.0).child(label(first, k).w(0.0).grow(1.0));
    for (h, w) in heads {
        top = top.child(label(*h, k).w(*w).align(Align::End));
    }
    let mut c = col().key(key).role("table").w_full().min_w(0.0).gap(9.0).px(4.0).pb(4.0).child(top);
    for (name, values) in rows {
        let mut r = row()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .child(wrapping(name).font(TextStyle::new(13.0, 400.0).lh(17.0)).color(k.fg).w(0.0).grow(1.0));
        let last = values.len() - 1;
        for (i, ((v, ink), (_, w))) in values.into_iter().zip(heads).enumerate() {
            r = r.child(text(v).font(figure(*w, i == last)).color(ink).w(*w).align(Align::End));
        }
        c = c.child(r);
    }
    c
}
