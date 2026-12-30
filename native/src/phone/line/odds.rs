//! A Prediction as a line: its Odds, with what they got in at as level. Green over it, red under it.

use rune::{Color, El, Shape, canvas, el};

use super::colour::{Kit, on};
use super::ribbon::{self, Dom, Look};
use super::series::Series;
use crate::api::accounts::{Point, Prediction};
use crate::ui::format::pct;
use crate::ui::theme::{Sig, rgb, signal};

/// Made, lost.
pub fn kits(k: Sig) -> [Kit; 2] {
    let one = |c: Color| Kit { base: c, hi: if k.dark { on(c, Color::WHITE, 0.12) } else { c }, deep: on(c, k.bg, 0.5), hollow: false };
    [one(k.gain), one(k.negative)]
}

fn seconds(at: &str) -> Option<f64> {
    let full = if at.len() == 16 { format!("{at}:00Z") } else { at.to_string() };
    chrono::DateTime::parse_from_rfc3339(&full).ok().map(|t| t.timestamp() as f64)
}

/// When, and the chance then; in order.
pub fn points(history: &[Point]) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = history.iter().filter_map(|h| Some((seconds(&h.at)?, h.chance))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.dedup_by_key(|p| p.0);
    all
}

/// Its line, `size` big; None without a price to start from or with too little history to be one.
pub fn line(p: &Prediction, size: [f32; 2], ground: Color, live: bool, k: Sig) -> Option<El> {
    let entry = p.entry_chance?;
    let mut points = points(&p.history);
    if points.len() < 3 {
        return None;
    }
    // It ends where the figure beside it does.
    if let (Some(c), Some(last)) = (p.chance, points.last_mut()) {
        last.1 = c;
    }
    let series = Series::of_odds(&points, entry, live)?;
    let [w, h] = size;
    let (up, down) = series.reach(0.0, series.now);
    // A few points either way isn't a swing.
    let edge = 2.0;
    let (up, down) = (up.max(edge), down.max(edge));
    let m = ((up + down) * 1.12).max(12.0);
    let dom = Dom { a: 0.0, b: series.axis.end() * 1.04, m: m / 2.0, mid: ((up + (m - up - down) / 2.0) / m).clamp(0.1, 0.9) };
    let look = Look {
        series: &series,
        kits: kits(k),
        rect: [0.0, 4.0, w, h - 8.0],
        dom,
        t: series.now,
        strands: 5,
        line: 2.0,
        run: 0.8,
        strand: 0.9,
        climb: 14.0,
        soft: 6.0,
        wave: None,
        flash: None,
        knots: false,
        shown: 1.0,
        ground,
        dark: k.dark,
    };
    let (mut shape, end) = ribbon::draw(Shape::new(), &look);
    let lit = if k.dark { rgb(0xff5a14) } else { signal() };
    shape = ribbon::dot(shape, end, 3.5, if live { lit } else { k.fg }, ground, None);
    let said = format!("Odds {}, got in at {}", p.chance.map_or("unknown".into(), pct), pct(entry));
    Some(el().key("odds-line").role("img").label(said).size(w, h).child(canvas(shape).size(w, h)))
}

/// The same line within a chart's plot, whose points and height (`top`, from nothing) are the chart's own.
pub fn fill(shape: Shape, points: &[(f64, f64)], entry: f64, rect: [f32; 4], top: f64, ground: Color, k: Sig) -> Shape {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return shape };
    // Straight from point to point, as a chart's line is.
    const N: usize = 180;
    let at = |x: f64| {
        let i = points.partition_point(|p| p.0 <= x).clamp(1, points.len().max(2) - 1);
        let (Some(p), Some(q)) = (points.get(i - 1), points.get(i)) else { return first.1 };
        p.1 + (q.1 - p.1) * ((x - p.0) / (q.0 - p.0).max(1e-6)).clamp(0.0, 1.0)
    };
    let (from, to) = (first.0, last.0);
    let dense: Vec<(f64, f64)> = (0..=N).map(|i| from + (to - from) * i as f64 / N as f64).map(|x| (x, at(x))).collect();
    let Some(series) = Series::of_odds(&dense, entry, false) else { return shape };
    let [_, y, _, h] = rect;
    let dom = Dom { a: 0.0, b: series.axis.end(), m: (top * 50.0) as f32, mid: 1.0 - (entry / top) as f32 };
    let look = Look {
        series: &series,
        kits: kits(k),
        rect: [from as f32, y, (to - from) as f32, h],
        dom,
        t: series.now,
        strands: 7,
        line: 2.2,
        run: 0.0,
        strand: 0.9,
        climb: 2.0,
        soft: 0.0,
        wave: None,
        flash: None,
        knots: false,
        shown: 1.0,
        ground,
        dark: k.dark,
    };
    ribbon::draw(shape, &look).0
}
