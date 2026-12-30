//! A Matchup as a line: the Viewer's lead over the period. Theirs over it, the other's under it.

use rune::{Color, El, Shape, canvas, el};

use super::colour::{Kit, on};
use super::ribbon::{self, Dom, Look};
use super::series::Series;
use crate::ui::theme::{Sig, rgb, signal};

/// The Viewer's in the theme's own ink, the other's in their manager's.
pub fn kits(theirs: Color, k: Sig) -> [Kit; 2] {
    let mine = Kit { base: on(k.fg, k.bg, 0.45), hi: k.fg, deep: on(k.fg, k.bg, 0.75), hollow: false };
    let hi = if k.dark { on(theirs, Color::WHITE, 0.12) } else { theirs };
    [mine, Kit { base: theirs, hi, deep: on(theirs, k.bg, 0.5), hollow: false }]
}

/// Its line, `size` big. `points`: (how far along, the Viewer's, the other's), in order.
pub fn line(points: &[(f64, f64, f64)], theirs: Color, size: [f32; 2], live: bool, said: String, k: Sig) -> Option<El> {
    let series = Series::of_race(points, live)?;
    let [w, h] = size;
    let (up, down) = series.reach(0.0, series.now);
    // Level wherever leaves the least of it empty; a few points in a long Matchup isn't a swing.
    let most = points.last().map_or(0.0, |p| p.1.max(p.2)) as f32;
    let edge = (most * 0.01).max(1.0);
    let (up, down) = (up.max(edge), down.max(edge));
    let m = ((up + down) * 1.12).max(edge * 6.0);
    let mid = ((up + (m - up - down) / 2.0) / m).clamp(0.12, 0.88);
    let look = Look {
        series: &series,
        kits: kits(theirs, k),
        rect: [0.0, 6.0, w, h - 12.0],
        dom: Dom { a: 0.0, b: series.axis.end() * 1.08, m: m / 2.0, mid },
        t: series.now,
        strands: 8,
        line: 3.0,
        run: 0.8,
        strand: 0.9,
        climb: 14.0,
        soft: 6.0,
        wave: None,
        flash: None,
        knots: true,
        shown: 1.0,
        ground: k.bg,
        dark: k.dark,
    };
    let (mut shape, end) = ribbon::draw(Shape::new(), &look);
    let lit = if k.dark { rgb(0xff5a14) } else { signal() };
    shape = ribbon::dot(shape, end, 4.5, if live { lit } else { k.fg }, k.bg, None);
    Some(el().key("race-line").role("img").label(said).size(w, h).child(canvas(shape).size(w, h)))
}
