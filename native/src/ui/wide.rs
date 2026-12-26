//! A stat table wider than a phone: whose each row is stays at its left while the figures scroll
//! sideways under it, and gives them room as they go, down to a photo and a last name. It opens out
//! again when they're scrolled back.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::tok::TextStyle;
use rune::{Color, El, Live, ScrollPos, col, el, row, text};

use super::theme::Sig;

/// A table's parts that follow its scroll.
#[derive(Clone)]
struct Held {
    width: Live<f32>,
    /// How much of what goes is still there.
    left: Live<f32>,
    /// What presses it out from the other side, so what stays closes up to the photo.
    press: Live<f32>,
    /// Whether there's more past the right edge.
    more: Live<f32>,
}

/// The light at the right edge, over figures that go on.
const FADE: f32 = 24.0;
/// More than any name leaves beside it.
const PRESS: f32 = 240.0;

thread_local! {
    static HELD: RefCell<HashMap<String, Held>> = RefCell::default();
}

/// A table's names: `wide` at rest, `narrow` once the figures have scrolled that much of the way.
pub(crate) struct Names {
    wide: f32,
    narrow: f32,
    held: Held,
}

impl Names {
    /// `id`: which table, of all there are.
    pub(crate) fn new(id: String, wide: f32, narrow: f32) -> Names {
        let held = HELD.with_borrow_mut(|h| {
            let new = || Held { width: Live::new(wide), left: Live::new(1.0), press: Live::new(0.0), more: Live::new(1.0) };
            h.entry(id).or_insert_with(new).clone()
        });
        Names { wide, narrow: narrow.min(wide), held }
    }

    /// A part of a line that goes first as the names close up, and is gone when they have.
    pub(crate) fn goes(&self, e: El) -> El {
        // It gives way before anything beside it does, by so much that nothing else moves until it has.
        row().min_w(0.0).shrink_by(1.0e6).clip_rounded(0.0).child(e.shrink_by(0.0)).live_opacity(&self.held.left)
    }

    /// At a line's end: takes the room of what goes.
    pub(crate) fn press(&self) -> El {
        el().w(0.0).h(1.0).min_w(0.0).shrink_by(1.0e3).live_width(&self.held.press)
    }

    /// "CJ McCollum", down to "McCollum": the parts of a line that ends with a `press`.
    pub(crate) fn name(&self, name: &str, room: f32, font: TextStyle, ink: Color) -> Vec<El> {
        let (first, last) = split(name, room, font.size);
        let first = (!first.is_empty()).then(|| self.goes(text(first).font(font).color(ink).pr(font.size * 0.27)));
        first.into_iter().chain([text(last).font(font).color(ink).truncate().shrink().min_w(0.0)]).collect()
    }

    /// The names (`people`, from the top) over the figures, which scroll. Both start with a header
    /// `stuck` points under the scroller's top once it's there.
    pub(crate) fn table(self, key: &'static str, people: El, figures: El, k: Sig) -> El {
        let Names { wide, narrow, held } = self;
        let people = people
            .absolute(0.0, 0.0)
            .w(wide)
            .live_width(&held.width)
            .min_w(0.0)
            .fill(k.surface)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.border)
            .sticky_left(0.0);
        let inside = row().items_start().child(figures.ml(wide)).child(people);
        // Over them rather than a mask: a header that stays would let the rows under it through.
        let light = el()
            .pin(None, Some(0.0), Some(0.0), Some(0.0))
            .w(FADE)
            .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, k.surface.alpha(0.0)), (1.0, k.surface)])
            .live_opacity(&held.more)
            .inert()
            .a11y_hidden();
        let view = col().key(key).w_full().min_w(0.0).child(inside).scroll_x().on_scroll_offset(move |at: ScrollPos| {
            let gone = at.offset[0].clamp(0.0, wide - narrow);
            let share = if wide > narrow { gone / (wide - narrow) } else { 0.0 };
            held.width.set(wide - gone);
            // Faded out a little before it's squeezed out.
            held.left.set((1.0 - share / 0.7).clamp(0.0, 1.0));
            held.press.set(share * PRESS);
            held.more.set(((at.max[0] - at.offset[0]) / FADE).clamp(0.0, 1.0));
        });
        col().w(0.0).grow(1.0).min_w(0.0).child(view).child(light)
    }
}

/// A name in the part that goes and the part that stays; the first of them as an initial where the
/// whole of it wouldn't fit `room`.
fn split(name: &str, room: f32, size: f32) -> (String, String) {
    let words: Vec<&str> = name.split_whitespace().collect();
    // A team's defense, and anyone of one name.
    if words.len() < 2 || name.ends_with("D/ST") {
        return (String::new(), name.to_string());
    }
    let last = words[1..].join(" ");
    let fits = |s: &str| s.chars().count() as f32 * size * 0.55 <= room;
    let initial = format!("{}.", words[0].chars().next().unwrap_or(' '));
    let first = if fits(name) {
        words[0].to_string()
    } else if fits(&format!("{initial} {last}")) {
        initial
    } else {
        String::new()
    };
    (first, last)
}

/// About how wide a name's last part sets.
pub(crate) fn last_w(name: &str, size: f32) -> f32 {
    split(name, 0.0, size).1.chars().count() as f32 * size * 0.55
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_last_part() {
        let of = |n: &str, room: f32| {
            let (a, b) = split(n, room, 13.0);
            (a.as_str().to_owned(), b.as_str().to_owned())
        };
        assert_eq!(of("CJ McCollum", 110.0), ("CJ".into(), "McCollum".into()));
        assert_eq!(of("Shai Gilgeous-Alexander", 160.0), ("S.".into(), "Gilgeous-Alexander".into()));
        assert_eq!(of("Shai Gilgeous-Alexander", 110.0), (String::new(), "Gilgeous-Alexander".into()));
        assert_eq!(of("Nenê", 110.0), (String::new(), "Nenê".into()));
        assert_eq!(of("Ravens D/ST", 110.0), (String::new(), "Ravens D/ST".into()));
        assert_eq!(of("Jaren Jackson Jr.", 200.0), ("Jaren".into(), "Jackson Jr.".into()));
    }
}
