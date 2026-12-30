//! A Prediction's odds since they got in (predictions/OddsChart.tsx): the chance as an ink line, a
//! dashed rule where they bought in, the scoring plays that moved it as dots in the scoring Team's
//! color, and now, lit. It opens on the latest action, with the whole of it in a strip under it.
//! A tap finds the nearest play, which reads under the chart with the swing it caused.

use rune::shape::LineCap;
use rune::{Align, Color, El, Shape, Tx, canvas, col, el, icon, row, text};

use super::{Frame, TOUCH, icons, nav};
use crate::api::accounts::Prediction;
use crate::api::record::{PredictionDetail, PredictionMove};
use crate::app::{Load, State};
use crate::ui::charts::{circle_points, dashed};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;

const MINUTE: f64 = 60.0;
/// How long a play takes to show in the odds.
const SETTLE: f64 = 3.0 * MINUTE;
/// Odds moving this much, from the last such move, is a moment.
const SWING: f64 = 0.03;
/// Quiet this long between moments splits them into separate stretches.
const GAP: f64 = 45.0 * MINUTE;
const LEAD: f64 = 15.0 * MINUTE;
const LEAST: f64 = 30.0 * MINUTE;

const HEIGHT: f32 = 170.0;
const LEFT: f32 = 36.0;
const RIGHT: f32 = 10.0;
const TOP: f32 = 8.0;
const BOTTOM: f32 = 20.0;
const STRIP: f32 = 44.0;

/// What the chart shows, and the play picked on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    window: Window,
    pick: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Window {
    /// The latest stretch of action, to now.
    #[default]
    Action,
    All,
    /// Around a moment tapped on the strip.
    At(f64),
}

/// A play on the line: the odds when it happened, and once it sank in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Swing {
    /// Which of the detail's moves.
    of: usize,
    t: f64,
    chance: f64,
    after: f64,
}

struct Series {
    rows: Vec<(f64, f64)>,
    plays: Vec<Swing>,
    entry: Option<f64>,
}

/// A minute ("2026-10-04T19:42") or an instant, in seconds.
fn seconds(at: &str) -> Option<f64> {
    let full = if at.len() == 16 { format!("{at}:00Z") } else { at.to_string() };
    chrono::DateTime::parse_from_rfc3339(&full).ok().map(|t| t.timestamp() as f64)
}

fn key_of(m: &PredictionMove) -> String {
    format!("{}|{}|{}", m.at, m.headline, m.team.as_deref().unwrap_or_default())
}

fn series(d: &PredictionDetail, entry: Option<f64>) -> Option<Series> {
    let mut rows: Vec<(f64, f64)> = d.history.iter().filter_map(|p| Some((seconds(&p.at)?, p.chance.clamp(0.0, 1.0)))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One point a moment: the last wins.
    rows.reverse();
    rows.dedup_by_key(|r| r.0);
    rows.reverse();
    if rows.len() < 2 {
        return None;
    }
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    let at = |t: f64| rows[..rows.partition_point(|r| r.0 <= t)].last().map_or(first.1, |r| r.1);
    let after = |t: f64| rows.get(rows.partition_point(|r| r.0 < t)).map_or(last.1, |r| r.1);
    let plays = d
        .moves
        .iter()
        .enumerate()
        .filter_map(|(of, m)| {
            let t = seconds(&m.at).filter(|t| *t >= first.0 && *t <= last.0)?;
            Some(Swing { of, t, chance: at(t), after: after(t + SETTLE) })
        })
        .collect();
    Some(Series { rows, plays, entry: d.entry_chance.or(entry) })
}

impl Series {
    fn extent(&self) -> (f64, f64) {
        (self.rows[0].0, self.rows[self.rows.len() - 1].0)
    }

    /// From just before the latest stretch of moments to the end; all of it when nothing happened, or
    /// when that's most of it (charts/timeWindow.ts `actionWindow`).
    fn action(&self) -> (f64, f64) {
        let (start, end) = self.extent();
        let mut times: Vec<f64> = self.plays.iter().map(|p| p.t).collect();
        let mut anchor = self.rows[0].1;
        for (t, c) in &self.rows {
            if (c - anchor).abs() >= SWING {
                times.push(*t);
                anchor = *c;
            }
        }
        times.sort_by(f64::total_cmp);
        if times.is_empty() || end - start <= LEAST {
            return (start, end);
        }
        let mut first = times.len() - 1;
        while first > 0 && times[first] - times[first - 1] <= GAP {
            first -= 1;
        }
        let from = (times[first] - LEAD).min(end - LEAST).max(start);
        if (end - from) / (end - start) >= 0.7 { (start, end) } else { (from, end) }
    }

    fn shown(&self, w: Window) -> (f64, f64) {
        let (start, end) = self.extent();
        match w {
            Window::Action => self.action(),
            Window::All => (start, end),
            Window::At(t) => {
                // As much as the latest action, or a quarter where that's all of it.
                let (a, b) = self.action();
                let span = if (a, b) == (start, end) { (end - start) / 4.0 } else { b - a };
                let from = (t - span / 2.0).min(end - span).max(start);
                (from, from + span)
            }
        }
    }

    /// What `w` shows, and a point either side so the line runs to its edges, thinned to what a
    /// phone can draw (each stretch keeps its lowest and highest).
    fn within(&self, (a, b): (f64, f64)) -> Vec<(f64, f64)> {
        const MOST: usize = 160;
        let from = self.rows.partition_point(|r| r.0 < a).saturating_sub(1);
        let to = (self.rows.partition_point(|r| r.0 <= b) + 1).min(self.rows.len());
        let rows = &self.rows[from..to];
        if rows.len() <= 2 * MOST {
            return rows.to_vec();
        }
        let mut out = vec![rows[0]];
        for run in rows.chunks(rows.len().div_ceil(MOST)) {
            let low = run.iter().min_by(|x, y| x.1.total_cmp(&y.1)).copied();
            let high = run.iter().max_by(|x, y| x.1.total_cmp(&y.1)).copied();
            let mut two: Vec<_> = low.into_iter().chain(high).collect();
            two.sort_by(|x, y| x.0.total_cmp(&y.0));
            out.extend(two);
        }
        out.push(rows[rows.len() - 1]);
        out.dedup();
        out
    }
}

/// 0 to 100%, unless it never came near half: then 0 to a little above its peak.
fn axis(peak: f64) -> (f64, usize) {
    if peak > 0.4 {
        return (1.0, 4);
    }
    let step = if peak * 1.25 <= 0.2 { 0.05 } else { 0.1 };
    let n = ((peak * 1.25 / step - 1e-9).ceil()).max(if step == 0.05 { 2.0 } else { 1.0 });
    (n * step, n as usize)
}

fn clock(t: f64, days: bool) -> String {
    let form = if days { "%b %-d" } else { "%-I:%M %p" };
    chrono::DateTime::from_timestamp(t as i64, 0).map(|d| d.with_timezone(&chrono::Local).format(form).to_string()).unwrap_or_default()
}

fn hex(c: Option<&str>) -> Option<Color> {
    u32::from_str_radix(c?.strip_prefix('#')?, 16).ok().map(rgb)
}

pub fn chart(s: &State, p: &Prediction, f: Frame, k: Sig) -> El {
    let quiet = |t: &str| {
        well(wrapping(t.to_string()).key("no-odds").font(TEXT_XS).color(k.muted).align(Align::Center), k)
            .w_full()
            .px(16.0)
            .py(16.0)
            .radius(18.0)
    };
    let d = match s.more.odds.get(&p.id) {
        Some(Load::Ready(d)) => d,
        Some(Load::Failed(why)) => {
            return nav::trouble(
                "odds-error",
                "Couldn’t load the odds.",
                why,
                |s| {
                    nav::retry_failed(s);
                },
                k,
            );
        }
        _ => return nav::waiting("the odds", &[HEIGHT + 80.0], k),
    };
    let Some(all) = series(d, p.entry_chance) else { return quiet("No odds history.") };
    let mut look = s.phone.predictions.odds.get(&p.id).cloned().unwrap_or_default();
    let w = f.width - 32.0 - 2.0 - 20.0;
    let now = all.rows[all.rows.len() - 1].1;
    let live = p.status == "open";
    let said = text(pct(now)).font(TEXT_XS_SEMI).color(k.fg);
    let name = |t: &str, mark: El| row().gap(5.0).center_y().child(mark).child(label(t, k));
    let ink = |up: bool| if up { k.gain } else { k.negative };
    let over = all.entry.is_none_or(|e| now >= e);
    let line = if all.entry.is_some() { ink(over) } else { k.fg };
    let mut names =
        row().max_w_full().min_w(0.0).gap(12.0).flex_wrap().child(name("Your odds", el().size(12.0, 3.0).radius(1.5).fill(line)));
    if all.entry.is_some() {
        let dash = || el().size(5.0, 1.5).fill(k.muted);
        names = names.child(name("Got in", row().gap(2.0).child(dash()).child(dash())));
    }
    if !all.plays.is_empty() {
        names = names.child(name("Scores", el().size(8.0, 8.0).radius(4.0).fill(k.muted).border(1.0, k.fg)));
    }
    let head = row().w_full().min_w(0.0).gap(6.0).justify_between().flex_wrap().child(names).child(said);
    let shown = all.shown(look.window);
    let plays: Vec<Swing> = all.plays.iter().filter(|x| x.t >= shown.0 && x.t <= shown.1).copied().collect();
    // The latest scoring play in sight until another is picked.
    let key = |q: &Swing| key_of(&d.moves[q.of]);
    if !look.pick.as_ref().is_some_and(|p| plays.iter().any(|q| key(q) == *p)) {
        look.pick = plays.last().map(key);
    }
    let mut card = panel(k).key("odds").padding(10.0).gap(10.0).child(head).child(plot(p, d, &all, shown, &look, live, w, k));
    if !plays.is_empty() {
        card = card.child(reader(p, d, &plays, &look, k));
    }
    if all.action() != all.extent() || look.window != Window::Action {
        card = card.child(overview(p, &all, shown, &look, w, k));
    }
    card
}

#[allow(clippy::too_many_arguments)]
fn plot(p: &Prediction, d: &PredictionDetail, all: &Series, (a, b): (f64, f64), look: &View, live: bool, w: f32, k: Sig) -> El {
    let peak = all.rows.iter().map(|r| r.1).fold(all.entry.unwrap_or(0.0), f64::max);
    let (top, steps) = axis(peak);
    let (right, floor) = (w - RIGHT, HEIGHT - BOTTOM);
    let x = move |t: f64| LEFT + ((t - a) / (b - a).max(1.0)) as f32 * (right - LEFT);
    let y = move |c: f64| TOP + (1.0 - (c / top).min(1.0)) as f32 * (floor - TOP);
    let mut sh = Shape::new().view_box(w, HEIGHT);
    let mut over = el().absolute(0.0, 0.0).size(w, HEIGHT);
    for i in 0..=steps {
        let c = top * i as f64 / steps as f64;
        sh = sh.line([LEFT, y(c)], [right, y(c)], 1.0, LineCap::Butt, if i == 0 { k.border } else { k.border.alpha(0.55) });
        over = over.child(text(pct(c)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, y(c) - 7.0).w(LEFT - 6.0).align(Align::End));
    }
    if let Some(e) = all.entry {
        sh = dashed(sh, &[[LEFT, y(e)], [right, y(e)]], 4.0, 4.0, 1.0, k.muted);
    }
    // The points either side of the window are cut at its edges, where the line crosses them.
    let rows = all.within((a, b));
    let mut line: Vec<[f32; 2]> = vec![];
    for r in rows.windows(2) {
        let ((t0, c0), (t1, c1)) = (r[0], r[1]);
        let on = |t: f64| c0 + (c1 - c0) * ((t - t0) / (t1 - t0).max(1.0)).clamp(0.0, 1.0);
        let (from, to) = (t0.max(a), t1.min(b));
        if from > to {
            continue;
        }
        if line.is_empty() {
            line.push([x(from), y(on(from))]);
        }
        line.push([x(to), y(on(to))]);
    }
    let last = line.last().copied();
    sh = match all.entry {
        // Green over what they got in at, red under it.
        Some(e) => {
            let rect = [LEFT, TOP, right - LEFT, floor - TOP];
            let of = |v: f32| ((1.0 - (v - TOP) / (floor - TOP)) as f64) * top;
            let points: Vec<(f64, f64)> = line.iter().map(|q| (f64::from(q[0]), of(q[1]))).collect();
            super::line::odds::fill(sh, &points, e, rect, top, k.glass.map_or(k.surface, |g| g.bottom), k)
        }
        None => sh.stroke(line, 1.75, k.fg),
    };
    let plays: Vec<&Swing> = all.plays.iter().filter(|q| q.t >= a && q.t <= b).collect();
    for q in &plays {
        let ink = hex(d.moves[q.of].color.as_deref()).unwrap_or(k.muted);
        let (cx, cy) = (x(q.t), y(q.chance));
        // A ring, so a dark Team's color still shows on a dark card.
        sh = sh.fill(circle_points(cx, cy, 5.5, 24), k.surface).fill(circle_points(cx, cy, 5.0, 24), k.fg.alpha(0.55));
        sh = sh.fill(circle_points(cx, cy, 4.0, 20), ink);
    }
    if let Some(q) = look.pick.as_ref().and_then(|p| plays.iter().find(|q| key_of(&d.moves[q.of]) == *p)) {
        sh = sh.stroke_with(circle_points(x(q.t), y(q.chance), 8.0, 28), true, 2.0, LineCap::Round, k.fg);
    }
    if let Some([cx, cy]) = last.filter(|_| live && b >= all.extent().1) {
        sh = sh.fill(circle_points(cx, cy, 5.5, 24), k.surface).fill(circle_points(cx, cy, 4.0, 20), signal());
    }
    let days = b - a > 36.0 * 3600.0;
    let ticks = 3;
    let each = 62.0;
    for i in 0..ticks {
        let t = a + (b - a) * i as f64 / (ticks - 1) as f64;
        // The first and last keep inside the plot.
        let (left, align) = match i {
            0 => (LEFT, Align::Start),
            _ if i + 1 == ticks => (right - each, Align::End),
            _ => (x(t) - each / 2.0, Align::Center),
        };
        over = over.child(text(clock(t, days)).font(LABEL_LIGHT).color(k.muted).absolute(left, floor + 6.0).w(each).align(align));
    }
    let said = format!("Your odds moved from {} to {}", pct(all.rows[0].1), pct(all.rows[all.rows.len() - 1].1));
    let marked = if all.plays.is_empty() { String::new() } else { format!(", with {} scoring plays marked", all.plays.len()) };
    let e = el().key("odds-plot").size(w, HEIGHT).label(format!("{said}{marked}")).child(canvas(sh).size(w, HEIGHT)).child(over);
    // The only one is already shown.
    if plays.len() < 2 {
        return e.role("img");
    }
    let at: Vec<(f32, String)> = plays.iter().map(|q| (x(q.t), key_of(&d.moves[q.of]))).collect();
    let id = p.id.clone();
    e.on_press(move |s: &mut State, tx: &mut Tx| {
        let Some(x) = tx.press_point().map(|p| p.x) else { return };
        let Some((_, near)) = at.iter().min_by(|m, n| (m.0 - x).abs().total_cmp(&(n.0 - x).abs())) else { return };
        s.phone.predictions.odds.entry(id.clone()).or_default().pick = Some(near.clone());
        tx.haptic(rune::Haptic::Selection);
    })
}

/// The play picked: what, who, and the swing it caused, with a key either side to step.
fn reader(p: &Prediction, d: &PredictionDetail, plays: &[Swing], look: &View, k: Sig) -> El {
    let at = look.pick.as_ref().and_then(|key| plays.iter().position(|q| key_of(&d.moves[q.of]) == *key));
    let step = |key: &'static str, name: &'static str, glyph, to: Option<usize>| {
        let cap = key_cap(el().size(TOUCH, TOUCH).radius(22.0).center(), false, k).key(key).role("button").label(name);
        let cap = cap.child(icon(glyph, 18.0).color(k.fg));
        match to.and_then(|i| plays.get(i)) {
            Some(q) => {
                let (id, pick) = (p.id.clone(), key_of(&d.moves[q.of]));
                cap.focusable(true)
                    .on_press(move |s: &mut State| s.phone.predictions.odds.entry(id.clone()).or_default().pick = Some(pick.clone()))
            }
            None => cap.disabled(true).opacity(0.3),
        }
    };
    let last = plays.len().saturating_sub(1);
    let middle = match at {
        None => el(),
        Some(i) => {
            let (q, m) = (&plays[i], &d.moves[plays[i].of]);
            let swing = ((q.after - q.chance) * 100.0).round();
            let who = m.team.as_deref().map(|t| format!(" · {t}")).unwrap_or_default();
            let mut moved = format!("Odds {} → {}", pct(q.chance), pct(q.after));
            if swing != 0.0 {
                moved += &format!("  {}{}", super::kalshi::arrow(swing), swing.abs());
            }
            col()
                .key("odds-play")
                .w_full()
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(label(format!("{} of {}", i + 1, plays.len()), k))
                        .child(label(clock(q.t, false), k)),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .child(el().size(8.0, 8.0).radius(4.0).mt(4.0).fill(hex(m.color.as_deref()).unwrap_or(k.muted)))
                        .child(wrapping(format!("{}{who}", m.headline)).font(TEXT_XS_SEMI).color(k.fg).w(0.0).grow(1.0)),
                )
                .child(wrapping(m.description.clone()).font(TEXT_XS).color(k.muted).max_lines(2))
                .child(text(moved).font(TEXT_XS_SEMI).color(k.fg))
        }
    };
    // As the key plays under a Game's line.
    row()
        .key("odds-reader")
        .w_full()
        .min_w(0.0)
        .min_h(76.0)
        .gap(10.0)
        .center_y()
        .child(step("odds-back", "Previous scoring play", &icons::CHEVRON_LEFT, at.map_or(Some(last), |i| i.checked_sub(1))))
        .child(row().w(0.0).grow(1.0).min_w(0.0).justify_center().child(middle))
        .child(step("odds-on", "Next scoring play", &icons::CHEVRON_RIGHT, at.map_or(Some(0), |i| Some(i + 1).filter(|i| *i <= last))))
}

/// All of it, small, with the stretch shown marked: a tap moves there.
fn overview(p: &Prediction, all: &Series, (a, b): (f64, f64), look: &View, w: f32, k: Sig) -> El {
    let (start, end) = all.extent();
    let (left, right) = (LEFT, w - RIGHT);
    let x = move |t: f64| left + ((t - start) / (end - start).max(1.0)) as f32 * (right - left);
    let (low, high) = all.rows.iter().fold((1.0f64, 0.0f64), |(l, h), r| (l.min(r.1), h.max(r.1)));
    let y = move |c: f64| 12.0 + (1.0 - (c - low) / (high - low).max(0.01)) as f32 * (STRIP - 24.0);
    let line: Vec<[f32; 2]> = all.within((start, end)).iter().map(|(t, c)| [x(*t), y(*c)]).collect();
    let mark = [x(a), 8.0, (x(b) - x(a)).max(6.0), STRIP - 16.0];
    let sh = Shape::new()
        .view_box(w, STRIP)
        .rounded_rect([left, 8.0, right - left, STRIP - 16.0], 6.0, k.well)
        .stroke(line, 1.25, k.muted)
        .rounded_rect(mark, 6.0, k.fg.alpha(0.08))
        .stroke_with(
            vec![[mark[0], mark[1]], [mark[0] + mark[2], mark[1]], [mark[0] + mark[2], mark[1] + mark[3]], [mark[0], mark[1] + mark[3]]],
            true,
            1.25,
            LineCap::Round,
            k.fg.alpha(0.7),
        );
    let id = p.id.clone();
    let strip =
        el().key("odds-strip").size(w, STRIP).label("All of the odds. Tap to move there").child(canvas(sh).size(w, STRIP)).on_press(
            move |s: &mut State, tx: &mut Tx| {
                let Some(at) = tx.press_point().map(|p| p.x) else { return };
                let t = start + ((at - left) / (right - left)).clamp(0.0, 1.0) as f64 * (end - start);
                s.phone.predictions.odds.entry(id.clone()).or_default().window = Window::At(t);
                tx.haptic(rune::Haptic::Selection);
            },
        );
    let days = end - start > 18.0 * 3600.0;
    let at = |t: f64| if days { format!("{} {}", clock(t, true), clock(t, false)) } else { clock(t, false) };
    let pick = |s: &mut State, to: Window| {
        if let nav::Page::Prediction(id) = s.phone.nav.top().clone() {
            s.phone.predictions.odds.entry(id).or_default().window = to;
        }
    };
    let keys = el().w(196.0).child(super::kalshi::choice(
        "odds-window",
        "Odds shown",
        &[(Window::Action, "Latest action"), (Window::All, "All")],
        look.window,
        pick,
        k,
    ));
    let range = wrapping(format!("{} – {}", at(a), at(b))).font(TEXT_XS).color(k.muted);
    col()
        .key("odds-overview")
        .w_full()
        .min_w(0.0)
        .child(strip)
        .child(row().w_full().min_w(0.0).gap(8.0).justify_between().center_y().flex_wrap().child(range).child(keys))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::accounts::Point;

    fn at(minute: i64) -> String {
        let t = chrono::DateTime::from_timestamp(1_796_000_000 + minute * 60, 0).expect("a time");
        t.format("%Y-%m-%dT%H:%M").to_string()
    }

    fn detail(chances: &[(i64, f64)], plays: &[i64]) -> PredictionDetail {
        PredictionDetail {
            history: chances.iter().map(|(m, c)| Point { at: at(*m), chance: *c }).collect(),
            entry_chance: Some(0.5),
            moves: plays
                .iter()
                .map(|m| PredictionMove { at: at(*m), headline: "Goal".into(), description: "A goal.".into(), team: None, color: None })
                .collect(),
            share: None,
        }
    }

    /// Flat for ten hours, then a game: open on the game.
    #[test]
    fn it_opens_on_the_latest_action() {
        let flat = (0..600).map(|m| (m, 0.5));
        let game = (600..700).map(|m| (m, if m < 640 { 0.5 } else { 0.7 }));
        let s = series(&detail(&flat.chain(game).collect::<Vec<_>>(), &[640]), None).expect("a line");
        let (from, to) = s.action();
        assert_eq!(to, s.extent().1);
        assert_eq!(from, s.plays[0].t - LEAD, "a quarter of an hour before the goal");
        // The odds when it was scored, and once it sank in.
        assert_eq!((s.plays[0].chance, s.plays[0].after), (0.7, 0.7));
        assert!(s.within((from, to)).len() < 80);
        assert!(s.within(s.extent()).len() <= 330);
        // A tap on the strip moves the same stretch there, and never past either end.
        let (a, b) = s.shown(Window::At(s.extent().0));
        assert_eq!((a, b - a), (s.extent().0, to - from));
        assert_eq!(s.shown(Window::At(to)).1, to);
    }

    #[test]
    fn nothing_happening_shows_all_of_it() {
        let s = series(&detail(&(0..300).map(|m| (m, 0.5)).collect::<Vec<_>>(), &[]), None).expect("a line");
        assert_eq!(s.action(), s.extent());
        assert!(series(&detail(&[(0, 0.5)], &[]), None).is_none(), "one point isn't a line");
        // Two at one moment: the last counts, and a play outside the line has nowhere to sit.
        let s = series(&detail(&[(0, 0.5), (1, 0.6), (1, 0.8), (9, 0.8)], &[60]), None).expect("a line");
        assert_eq!((s.rows.len(), s.rows[1].1, s.plays.len()), (3, 0.8, 0));
    }

    #[test]
    fn a_long_shot_gets_a_shorter_axis() {
        assert_eq!(axis(0.7), (1.0, 4));
        assert_eq!(axis(0.04), (0.1, 2));
        let (top, n) = axis(0.19);
        assert!((top - 0.3).abs() < 1e-9 && n == 3, "{top} {n}");
    }
}
