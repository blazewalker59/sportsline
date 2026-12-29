//! Charts drawn with Rune primitives (a `Shape` on a `canvas`, labels laid over it), matching the
//! web's `GameFlow`, `PlayerForm`, `TeamResults`, `LeanMeter` and their `ChartCard` (src/components/
//! charts, games, players, teams): ink for ahead / the home team, muted (dashed) for behind / the
//! away team, and Signal orange only for "now" (a live Game's line ends, the latest bar). Each
//! chart draws into a fixed plot box centred in its card, so labels sit at exact positions.

use rune::shape::LineCap;
use rune::{Align, Color, El, Shape, canvas, col, el, row, text};

use super::entity::{cmd_button, value};
use super::format::{humanize, num};
use super::theme::*;
use crate::api::players::{Form, RecentGame};
use crate::api::teams::TeamGame;
use crate::api::{GameSummary, ItemKind, ItemStatus, League, Side, TimelineItem};
use crate::app::entity::scoring_plays;

/// The plot box every chart draws into in the Mac's pane (points).
pub const W: f32 = 336.0;
const LEFT: f32 = 30.0;
const RIGHT: f32 = 8.0;
const TOP: f32 = 6.0;

/// `n` points around a circle of radius `r` at (`cx`, `cy`).
pub fn circle_points(cx: f32, cy: f32, r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [cx + a.cos() * r, cy + a.sin() * r]
        })
        .collect()
}

/// The smallest round number (1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8 × 10ⁿ) at least `v`: a y axis's top.
pub(crate) fn nice_max(v: f64) -> f64 {
    if v <= 0.0 {
        return 1.0;
    }
    let base = 10f64.powf(v.log10().floor());
    [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].into_iter().map(|m| m * base).find(|m| v <= *m + 1e-9).unwrap_or(10.0 * base)
}

/// How many gridlines split `0..=max` into whole steps (4 where it can).
fn ticks(max: f64) -> usize {
    [4usize, 5, 3, 2].into_iter().find(|n| (max / *n as f64).fract() == 0.0).unwrap_or(1)
}

/// Where `v` of `max` falls across a plot `w` wide.
fn x_in(v: f64, max: f64, w: f32) -> f32 {
    LEFT + (v / if max > 0.0 { max } else { 1.0 }) as f32 * (w - LEFT - RIGHT)
}

fn y_of(v: f64, min: f64, max: f64, h: f32, bottom: f32) -> f32 {
    let span = if max > min { max - min } else { 1.0 };
    TOP + (1.0 - ((v - min) / span) as f32) * (h - TOP - bottom)
}

/// A polyline as dashes (`on`, `off` long): Rune strokes are solid.
pub(crate) fn dashed(mut shape: Shape, pts: &[[f32; 2]], on: f32, off: f32, width: f32, color: Color) -> Shape {
    let mut drawing = true;
    let mut left = on;
    for w in pts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        while len > 0.0 {
            let step = left.min(len);
            let t = step / len;
            let c = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if drawing {
                shape = shape.line(a, c, width, LineCap::Butt, color);
            }
            left -= step;
            len -= step;
            a = c;
            if left <= 0.0 {
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
    }
    shape
}

#[derive(Clone, Copy)]
pub enum Swatch {
    Box,
    Line,
    Dash,
}

/// A chart's card: the legend and a headline figure above, the chart centred under them.
pub fn chart_card(key: &'static str, legend: Vec<(String, Color, Swatch)>, headline: Option<El>, body: El, k: Sig) -> El {
    let mut caption = row().w(0.0).grow(1.0).min_w(0.0).gap(12.0).center_y();
    for (label, color, swatch) in legend {
        let mark = match swatch {
            Swatch::Box => el().size(8.0, 8.0).radius(2.0).fill(color),
            Swatch::Line => el().size(14.0, 2.0).radius(1.0).fill(color),
            Swatch::Dash => row().gap(2.0).child(el().size(5.0, 2.0).fill(color)).child(el().size(5.0, 2.0).fill(color)),
        };
        caption = caption.child(row().gap(5.0).center_y().child(mark).child(text(label).font(LABEL_LIGHT).color(k.muted)));
    }
    let mut head = row().w_full().min_w(0.0).gap(10.0).center_y().child(caption);
    if let Some(h) = headline {
        head = head.child(h);
    }
    col()
        .key(key)
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(10.0)
        .gap(8.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(head)
        .child(col().w_full().items_center().child(body))
}

// ---------------------------------------------------------------- Game flow (lib/games/flow.ts)

pub struct FlowStep {
    pub x: f64,
    pub score: f64,
}

pub struct FlowScore {
    pub x: f64,
    pub id: String,
    pub side: Side,
    pub score: f64,
}

pub struct FlowSegment {
    pub x: f64,
    pub label: String,
}

pub struct Flow {
    pub away: Vec<FlowStep>,
    pub home: Vec<FlowStep>,
    pub scores: Vec<FlowScore>,
    pub segments: Vec<FlowSegment>,
    pub end: f64,
}

/// A segment's short name from its label: "Q2 4:31" → "Q2", "Top 3rd" → "3", "2nd 4:10" → "P2"
/// in hockey; halftime and the end of the Game are none.
pub fn segment_of(label: &str, league: League) -> Option<String> {
    let t = label.trim();
    if t.is_empty() {
        return None;
    }
    let mut words = t.split_whitespace();
    let first = words.next().unwrap_or_default();
    if league == League::Mlb {
        let half = first.to_lowercase();
        if ["top", "bot", "mid", "end"].iter().any(|p| half.starts_with(p)) {
            let inning: String = words.next()?.chars().take_while(char::is_ascii_digit).collect();
            return (!inning.is_empty()).then_some(inning);
        }
        return None;
    }
    let lower = t.to_lowercase();
    if lower.starts_with("half") || lower.starts_with("final") || lower.starts_with("end of game") {
        return None;
    }
    if league == League::Nhl {
        let digits: String = first.chars().take_while(char::is_ascii_digit).collect();
        let suffix = first[digits.len()..].to_lowercase();
        if digits.len() == 1 && ["st", "nd", "rd", "th"].contains(&suffix.as_str()) {
            return Some(format!("P{digits}"));
        }
    }
    if first.eq_ignore_ascii_case("end") { None } else { Some(first.to_string()) }
}

/// Stepped series from a Game's items in order: each team's line holds its high mark and steps at
/// the play that raised it; Scoring Plays are its markers; segments start where their label does.
pub fn build_flow(items: &[TimelineItem], league: League) -> Flow {
    let mut away = vec![FlowStep { x: 0.0, score: 0.0 }];
    let mut home = vec![FlowStep { x: 0.0, score: 0.0 }];
    let (mut scores, mut segments) = (vec![], vec![]);
    let (mut a, mut h) = (0.0f64, 0.0f64);
    let mut last: Option<String> = None;
    let ordered: Vec<&TimelineItem> = items.iter().filter(|i| i.kind != ItemKind::Overturn && i.status == ItemStatus::Active).collect();
    let scoring: Vec<&str> = scoring_plays(items).into_iter().map(|i| i.id.as_str()).collect();
    for (index, item) in ordered.iter().enumerate() {
        let x = index as f64 + 1.0;
        if let Some(seg) = segment_of(&item.segment_label, league)
            && last.as_ref() != Some(&seg)
        {
            segments.push(FlowSegment { x: x - 0.5, label: seg.clone() });
            last = Some(seg);
        }
        let (na, nh) = (a.max(item.score.away), h.max(item.score.home));
        if na != a {
            away.extend([FlowStep { x, score: a }, FlowStep { x, score: na }]);
            a = na;
        }
        if nh != h {
            home.extend([FlowStep { x, score: h }, FlowStep { x, score: nh }]);
            h = nh;
        }
        if let Some(side) = item.side.filter(|_| scoring.contains(&item.id.as_str())) {
            scores.push(FlowScore { x, id: item.id.clone(), side, score: if side == Side::Away { na } else { nh } });
        }
    }
    let end = (ordered.len() as f64).max(1.0);
    away.push(FlowStep { x: end, score: a });
    home.push(FlowStep { x: end, score: h });
    Flow { away, home, scores, segments, end }
}

/// Basketball scores too often for a dot each.
pub fn flow_dots(league: League) -> bool {
    !matches!(league, League::Nba | League::Cbb)
}

/// The scoring play nearest a tap `x` points into a plot `w` wide.
#[cfg(feature = "phone")]
pub fn flow_nearest(flow: &Flow, x: f32, w: f32) -> Option<&FlowScore> {
    let off = |s: &&FlowScore| (x_in(s.x, flow.end, w) - x).abs();
    flow.scores.iter().min_by(|a, b| off(a).total_cmp(&off(b)))
}

/// The flow's plot, `w` wide: each team's score as a stepped line (home ink, away muted and
/// dashed), a dot on each Scoring Play (not in basketball), segments along the bottom, and the
/// lines' ends lit while live.
pub fn flow_plot(game: &GameSummary, flow: &Flow, pick: Option<&str>, w: f32, k: Sig) -> El {
    let live = game.status == "live" || game.status == "delayed";
    let dots = flow_dots(game.league);
    let (h, bottom) = (170.0f32, 22.0f32);
    let ymax = nice_max(flow.away.iter().chain(&flow.home).map(|s| s.score).fold(0.0, f64::max));
    let x_of = |v: f64| x_in(v, flow.end, w);
    let pt = |x: f64, score: f64| [x_of(x), y_of(score, 0.0, ymax, h, bottom)];

    let n = ticks(ymax);
    let mut shape = Shape::new().view_box(w, h);
    for t in 0..=n {
        let y = y_of(ymax * t as f64 / n as f64, 0.0, ymax, h, bottom);
        shape = shape.line([LEFT, y], [w - RIGHT, y], 1.0, LineCap::Butt, if t == 0 { k.border } else { k.border.alpha(0.55) });
    }
    // A Play the feed put right late can drop back a segment: each starts once.
    let mut starts: Vec<&FlowSegment> = vec![];
    for s in &flow.segments {
        if !starts.iter().any(|had| had.label == s.label) {
            starts.push(s);
        }
    }
    for s in &starts {
        let x = x_of(s.x);
        shape = shape.line([x, TOP], [x, h - bottom], 1.0, LineCap::Butt, k.border.alpha(0.45));
    }
    let line = |steps: &[FlowStep]| steps.iter().map(|s| pt(s.x, s.score)).collect::<Vec<_>>();
    shape = dashed(shape, &line(&flow.away), 5.0, 3.0, 2.0, k.muted);
    shape = shape.stroke(line(&flow.home), 2.0, k.fg);
    if dots {
        for s in &flow.scores {
            let [x, y] = pt(s.x, s.score);
            shape = shape.fill(circle_points(x, y, 3.5, 20), if s.side == Side::Away { k.muted } else { k.fg }).stroke_with(
                circle_points(x, y, 3.5, 20),
                true,
                1.5,
                LineCap::Round,
                k.surface,
            );
        }
        if let Some(s) = pick.and_then(|p| flow.scores.iter().find(|s| s.id == p)) {
            let [x, y] = pt(s.x, s.score);
            shape = shape.fill(circle_points(x, y, 6.5, 28), k.surface).stroke_with(
                circle_points(x, y, 6.5, 28),
                true,
                2.0,
                LineCap::Round,
                k.fg,
            );
        }
    }
    if live {
        for steps in [&flow.away, &flow.home] {
            if let Some(last) = steps.last() {
                let [x, y] = pt(last.x, last.score);
                shape = shape.fill(circle_points(x, y, 3.5, 20), signal()).stroke_with(
                    circle_points(x, y, 3.5, 20),
                    true,
                    1.5,
                    LineCap::Round,
                    k.surface,
                );
            }
        }
    }
    let mut overlay = el().absolute(0.0, 0.0).size(w, h);
    for t in 0..=n {
        let v = ymax * t as f64 / n as f64;
        let y = y_of(v, 0.0, ymax, h, bottom);
        overlay = overlay.child(text(num(v)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, y - 7.0).w(LEFT - 6.0).align(Align::End));
    }
    // A label that would run into the one before it is left out (a segment two Plays long).
    let mut last = f32::MIN;
    for s in &starts {
        let x = x_of(s.x);
        if x - last < 20.0 {
            continue;
        }
        last = x;
        overlay = overlay.child(
            text(s.label.clone()).font(LABEL_LIGHT).color(k.muted).absolute(x - 18.0, h - bottom + 5.0).w(36.0).align(Align::Center),
        );
    }
    let (away, home) = (&game.away_team.abbreviation, &game.home_team.abbreviation);
    let leader = match game.score.away.total_cmp(&game.score.home) {
        std::cmp::Ordering::Greater => Some(away),
        std::cmp::Ordering::Less => Some(home),
        std::cmp::Ordering::Equal => None,
    };
    let aria = format!(
        "{away} {}, {home} {}: each team's score over the game{}",
        num(game.score.away),
        num(game.score.home),
        leader.map(|l| format!(", {l} leading")).unwrap_or_default()
    );
    el().key("flow-plot").size(w, h).role("img").label(aria).child(canvas(shape).size(w, h)).child(overlay)
}

/// The Game flow chart (the web's GameFlow): the plot, and a key-play panel stepping through
/// the scoring.
pub fn flow_chart(game: &GameSummary, items: &[TimelineItem], pick: Option<&str>, k: Sig) -> Option<El> {
    let flow = build_flow(items, game.league);
    if flow.end < 2.0 {
        return None;
    }
    let live = game.status == "live" || game.status == "delayed";
    let dots = flow_dots(game.league);
    let (away, home) = (game.away_team.abbreviation.clone(), game.home_team.abbreviation.clone());
    let chart = flow_plot(game, &flow, pick, W, k);
    let status = if live {
        " · LIVE"
    } else if game.status == "final" {
        " · FINAL"
    } else {
        ""
    };
    let mut headline = row().gap(6.0).center_y();
    if live {
        headline = headline.child(led(true));
    }
    headline = headline.child(value(format!("{away} {} – {} {home}{status}", num(game.score.away), num(game.score.home)), k));
    let mut card =
        chart_card("flow-chart", vec![(away.clone(), k.muted, Swatch::Dash), (home.clone(), k.fg, Swatch::Line)], Some(headline), chart, k);
    if game.score.away == game.score.home && game.status == "final" {
        card = card.child(text("Tied at the end").font(LABEL_LIGHT).color(k.muted));
    }
    if dots && !flow.scores.is_empty() {
        let picked = pick.and_then(|p| items.iter().find(|i| i.id == p));
        let at = pick.and_then(|p| flow.scores.iter().position(|s| s.id == p));
        card = card.child(key_play_panel(picked, at, flow.scores.len(), &away, &home, k));
    }
    Some(card)
}

/// Step through the scoring plays (‹ ›, bound to `flow.previous` / `flow.next`) and read the
/// picked one: what, when, and the score after.
fn key_play_panel(item: Option<&TimelineItem>, at: Option<usize>, count: usize, away: &str, home: &str, k: Sig) -> El {
    let body = match item {
        Some(it) => {
            let side = if it.side == Some(Side::Away) { k.muted } else { k.fg };
            let what = it.play_type.as_deref().map(humanize).unwrap_or_else(|| "Scoring play".into()).to_uppercase();
            col()
                .gap(3.0)
                .min_w(0.0)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .min_w(0.0)
                        .child(el().size(8.0, 8.0).radius(2.0).fill(side))
                        .child(text(what).font(LABEL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                        .child(text(it.segment_label.clone()).font(LABEL_LIGHT).color(k.muted)),
                )
                .child(text(it.description.clone()).font(SMALL).color(k.muted).wrap().max_lines(2).shrink().min_w(0.0))
                .child(text(format!("{away} {} – {} {home}", num(it.score.away), num(it.score.home))).font(LABEL_LIGHT).color(k.fg))
        }
        None => col().center().child(
            text(format!("{count} SCORING {}", super::format::plural(count as f64, "PLAY", "PLAYS"))).font(LABEL_LIGHT).color(k.muted),
        ),
    };
    let position = at.map(|i| format!("{} of {count}", i + 1)).unwrap_or_default();
    row()
        .key("key-plays")
        .role("group")
        .label(format!("Scoring plays {position}"))
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .padding(6.0)
        .radius(12.0)
        .fill(k.well)
        .child(cmd_button("flow.previous", "‹", false, k))
        .child(body.w(0.0).grow(1.0).min_w(0.0))
        .child(cmd_button("flow.next", "›", false, k))
}

// ---------------------------------------------------------------- Player form

/// A Player's recent form (the web's PlayerForm): their headline stat per game as bars, oldest to
/// newest, against their average as a dashed rule; above-average bars ink, the latest lit.
pub fn player_form(form: &Form, recent: &[RecentGame], w: f32, k: Sig) -> Option<El> {
    let bars: Vec<(f64, &RecentGame)> = recent.iter().rev().filter_map(|g| g.value.map(|v| (v, g))).collect();
    if bars.len() < 2 {
        return None;
    }
    let (h, bottom) = (130.0f32, 22.0f32);
    let ymax = nice_max(bars.iter().map(|(v, _)| *v).fold(form.average.unwrap_or(0.0), f64::max));
    let band = (w - LEFT - RIGHT) / bars.len() as f32;
    let bar_w = (band * 0.6).min(28.0);
    let n = ticks(ymax).min(4);
    let mut shape = Shape::new().view_box(w, h);
    for t in 0..=n {
        let y = y_of(ymax * t as f64 / n as f64, 0.0, ymax, h, bottom);
        shape = shape.line([LEFT, y], [w - RIGHT, y], 1.0, LineCap::Butt, if t == 0 { k.border } else { k.border.alpha(0.55) });
    }
    let y0 = y_of(0.0, 0.0, ymax, h, bottom);
    for (i, (v, _)) in bars.iter().enumerate() {
        let cx = LEFT + band * (i as f32 + 0.5);
        let y1 = y_of(*v, 0.0, ymax, h, bottom);
        let above = form.average.is_none_or(|a| *v >= a);
        let color = if i + 1 == bars.len() {
            signal()
        } else if above {
            k.fg
        } else {
            k.muted.alpha(0.55)
        };
        shape = shape.rounded_rect([cx - bar_w / 2.0, y1.min(y0 - 2.0), bar_w, (y0 - y1).max(2.0)], 2.0, color);
    }
    if let Some(avg) = form.average {
        let y = y_of(avg, 0.0, ymax, h, bottom);
        shape = dashed(shape, &[[LEFT, y], [w - RIGHT, y]], 4.0, 3.0, 1.25, k.fg.alpha(0.7));
    }
    let mut overlay = el().absolute(0.0, 0.0).size(w, h);
    for t in 0..=n {
        let v = ymax * t as f64 / n as f64;
        let y = y_of(v, 0.0, ymax, h, bottom);
        overlay = overlay
            .child(text(stat(v, &form.label)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, y - 7.0).w(LEFT - 6.0).align(Align::End));
    }
    // As many opponents under the bars as have room.
    let every = (bars.len() as f32 * 34.0 / (w - LEFT - RIGHT)).ceil().max(1.0) as usize;
    for (i, (_, g)) in bars.iter().enumerate().filter(|(i, _)| (bars.len() - 1 - i).is_multiple_of(every)) {
        let cx = LEFT + band * (i as f32 + 0.5);
        let tick = format!("{}{}", if g.home { "" } else { "@" }, g.opponent);
        overlay =
            overlay.child(text(tick).font(LABEL_LIGHT).color(k.muted).absolute(cx - 24.0, h - bottom + 5.0).w(48.0).align(Align::Center));
    }
    let values: Vec<String> = bars.iter().map(|(v, g)| format!("{} {}", g.opponent, stat(*v, &form.label))).collect();
    let chart = el()
        .key("form-plot")
        .size(w, h)
        .role("img")
        .label(format!("{} by game, oldest first: {}", form.label, values.join(", ")))
        .child(canvas(shape).size(w, h))
        .child(overlay);
    let mut legend = vec![(form.label.to_uppercase(), k.fg, Swatch::Box)];
    if let Some(avg) = form.average {
        legend.push((format!("{} {}", form.average_label.to_uppercase(), stat(avg, &form.label)), k.fg, Swatch::Dash));
    }
    Some(chart_card("form-chart", legend, None, chart, k))
}

/// A stat as the form chart prints it: rates as ".478", counts whole, averages to one place.
fn stat(v: f64, label: &str) -> String {
    if label.contains('%') && v < 1.0 { format!("{v:.3}").trim_start_matches('0').to_string() } else { num((v * 10.0).round() / 10.0) }
}

// ---------------------------------------------------------------- Team results

/// A Team's season so far (the web's TeamResults): each Final's margin as a bar, up for a win
/// and down for a loss, oldest to newest (the last 20), the latest lit.
pub fn team_results(games: &[TeamGame], w: f32, k: Sig) -> Option<El> {
    let finals: Vec<&TeamGame> = games.iter().filter(|g| g.status == "final" && g.result.is_some()).collect();
    let bars = &finals[finals.len().saturating_sub(20)..];
    if bars.len() < 2 {
        return None;
    }
    let (h, bottom) = (130.0f32, 22.0f32);
    let margins: Vec<f64> = bars.iter().map(|g| (g.score.team - g.score.opponent) as f64).collect();
    let top = nice_max(margins.iter().fold(1.0f64, |m, v| m.max(v.abs())));
    let (ymin, ymax) = (-top, top);
    let band = (w - LEFT - RIGHT) / bars.len() as f32;
    let bar_w = (band * 0.6).min(22.0);
    let y0 = y_of(0.0, ymin, ymax, h, bottom);
    let mut shape = Shape::new().view_box(w, h);
    for v in [ymin, ymax] {
        let y = y_of(v, ymin, ymax, h, bottom);
        shape = shape.line([LEFT, y], [w - RIGHT, y], 1.0, LineCap::Butt, k.border.alpha(0.55));
    }
    shape = shape.line([LEFT, y0], [w - RIGHT, y0], 1.0, LineCap::Butt, k.fg.alpha(0.35));
    for (i, (g, m)) in bars.iter().zip(&margins).enumerate() {
        let cx = LEFT + band * (i as f32 + 0.5);
        let y1 = y_of(*m, ymin, ymax, h, bottom);
        let (y, hh) = if *m >= 0.0 { (y1, (y0 - y1).max(2.0)) } else { (y0, (y1 - y0).max(2.0)) };
        let won = g.result.as_deref() == Some("W");
        let color = if i + 1 == bars.len() {
            signal()
        } else if won {
            k.fg
        } else {
            k.muted.alpha(0.6)
        };
        shape = shape.rounded_rect([cx - bar_w / 2.0, y, bar_w, hh], 2.0, color);
    }
    let every = bars.len().div_ceil((w / 42.0) as usize);
    let mut overlay = el().absolute(0.0, 0.0).size(w, h);
    for v in [ymax, 0.0, ymin] {
        let y = y_of(v, ymin, ymax, h, bottom);
        overlay = overlay.child(text(signed(v)).font(LABEL_LIGHT).color(k.muted).absolute(0.0, y - 7.0).w(LEFT - 6.0).align(Align::End));
    }
    for (i, g) in bars.iter().enumerate().filter(|(i, _)| i % every == 0) {
        let cx = LEFT + band * (i as f32 + 0.5);
        let tick = format!("{}{}", if g.home { "" } else { "@" }, g.opponent.abbreviation);
        overlay =
            overlay.child(text(tick).font(LABEL_LIGHT).color(k.muted).absolute(cx - 24.0, h - bottom + 5.0).w(48.0).align(Align::Center));
    }
    let wins = bars.iter().filter(|g| g.result.as_deref() == Some("W")).count();
    let net: f64 = margins.iter().sum();
    let chart = el()
        .key("results-plot")
        .size(w, h)
        .role("img")
        .label(format!("Last {} results: {wins} won, {} lost, net {}", bars.len(), bars.len() - wins, signed(net)))
        .child(canvas(shape).size(w, h))
        .child(overlay);
    Some(chart_card(
        "results-chart",
        vec![("WON BY".into(), k.fg, Swatch::Box), ("LOST BY".into(), k.muted.alpha(0.6), Swatch::Box)],
        Some(value(format!("{wins}–{} · {} NET", bars.len() - wins, signed(net)), k)),
        chart,
        k,
    ))
}

fn signed(v: f64) -> String {
    match v.total_cmp(&0.0) {
        std::cmp::Ordering::Greater => format!("+{}", num(v)),
        std::cmp::Ordering::Less => format!("−{}", num(-v)),
        std::cmp::Ordering::Equal => "0".into(),
    }
}

// ---------------------------------------------------------------- Lean meter

/// A head-to-head lean (the web's LeanMeter): segments from the middle, lit toward whoever leads;
/// `lean` from 1 (all the left's) through 0 to −1 (all the right's).
pub fn lean_meter(lean: f64, left: Color, right: Color, k: Sig) -> El {
    const SEGMENTS: usize = 10;
    let lit = (lean.abs().min(1.0) * SEGMENTS as f64).round() as usize;
    let half = |is_left: bool| {
        let on = lean != 0.0 && (lean > 0.0) == is_left;
        let mut r = row().gap(2.0).w(0.0).grow(1.0).min_w(0.0);
        for i in 0..SEGMENTS {
            let from_middle = if is_left { SEGMENTS - 1 - i } else { i };
            let c = if on && from_middle < lit { if is_left { left } else { right } } else { k.well };
            r = r.child(el().h(5.0).w(0.0).grow(1.0).radius(1.5).fill(c));
        }
        r
    };
    row().w_full().gap(3.0).center_y().child(half(true)).child(el().size(1.0, 9.0).fill(k.border)).child(half(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_read_as_the_web_reads_them() {
        assert_eq!(segment_of("Q2 4:31", League::Nfl).as_deref(), Some("Q2"));
        assert_eq!(segment_of("Top 3rd", League::Mlb).as_deref(), Some("3"));
        assert_eq!(segment_of("BOT 8", League::Mlb).as_deref(), Some("8"));
        assert_eq!(segment_of("Middle 7th", League::Mlb).as_deref(), Some("7"));
        assert_eq!(segment_of("2nd 4:10", League::Nhl).as_deref(), Some("P2"));
        assert_eq!(segment_of("OT 3:00", League::Nhl).as_deref(), Some("OT"));
        assert_eq!(segment_of("Halftime", League::Nba), None);
        assert_eq!(segment_of("End", League::Nba), None);
        assert_eq!(segment_of("Final", League::Nfl), None);
        assert_eq!(segment_of("", League::Nfl), None);
    }

    #[test]
    fn nice_maxima_round_up() {
        assert_eq!(nice_max(0.0), 1.0);
        assert_eq!(nice_max(7.0), 8.0);
        assert_eq!(nice_max(17.0), 20.0);
        assert_eq!(nice_max(103.0), 120.0);
        assert_eq!(nice_max(41.0), 50.0);
        assert_eq!(nice_max(331.0), 400.0);
        assert_eq!([1.0, 5.0, 8.0, 20.0, 120.0, 400.0].map(ticks), [1, 5, 4, 4, 4, 4]);
    }

    #[test]
    fn flow_steps_hold_high_marks_and_mark_scoring_plays() {
        let d = crate::demo::detail("gm_kc_buf").unwrap();
        let f = build_flow(&d.items, League::Nfl);
        assert_eq!(f.end as usize, d.items.len());
        assert!(f.away.windows(2).all(|w| w[1].score >= w[0].score));
        assert_eq!(f.away.last().map(|s| s.score), Some(17.0));
        assert_eq!(f.home.last().map(|s| s.score), Some(20.0));
        assert_eq!(f.scores.len(), scoring_plays(&d.items).len());
        assert_eq!(f.segments.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["Q1", "Q2", "Q3"]);
    }

    #[test]
    fn a_lowered_score_doesnt_dip_the_line() {
        let mut d = crate::demo::detail("gm_kc_buf").unwrap();
        d.items[3].score.home = 0.0;
        let f = build_flow(&d.items, League::Nfl);
        assert!(f.home.windows(2).all(|w| w[1].score >= w[0].score));
    }

    #[test]
    fn dashes_alternate() {
        let s = dashed(Shape::new(), &[[0.0, 0.0], [16.0, 0.0]], 5.0, 3.0, 1.0, Color::WHITE);
        assert!(!s.is_empty());
    }
}
