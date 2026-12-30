//! The line as a picture, where there's no Game yet: the demo's own, on the sign-in screen. It says nothing and is nobody's
//! score, so it has no Teams, clock or numbers on it, and VoiceOver passes it by.

use rune::{Color, El, Shape, canvas, el};

use super::colour::kits;
use super::demo::history;
use super::ribbon::{self, Dom, Look};
use super::series::{Series, readings};

pub fn line(size: [f32; 2], ground: Color, dark: bool) -> Option<El> {
    let d = crate::demo::entities::game("gm_bos_nyk").ok()?;
    let g = &d.game;
    let series = Series::new(g, &history(g, &readings(d.items.iter())))?;
    let [w, h] = size;
    let (up, down) = series.reach(0.0, series.now);
    let m = (up + down).max(1.0) * 1.16;
    let look = Look {
        series: &series,
        kits: kits(&g.away_team, &g.home_team, dark),
        rect: [0.0, 6.0, w, h - 12.0],
        dom: Dom { a: 0.0, b: series.now, m: m / 2.0, mid: (up + (m - up - down) / 2.0) / m },
        t: series.now,
        strands: 9,
        line: 2.6,
        run: 1.6,
        strand: 1.0,
        climb: 12.0,
        soft: 7.0,
        wave: None,
        flash: None,
        knots: true,
        shown: 1.0,
        ground,
        dark,
    };
    let (shape, _) = ribbon::draw(Shape::new(), &look);
    Some(el().key("sign-in-line").a11y_hidden().size(w, h).child(canvas(shape).size(w, h)))
}
