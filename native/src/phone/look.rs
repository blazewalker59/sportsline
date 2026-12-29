//! The iPhone's own light and dark (docs/design/iphone.md, "The Lead"): near-black ground, glass with a lit edge, white
//! pills. The Mac keeps Signal's (`ui::theme::sig`); the shared parts draw glass when they're given some.

use rune::Color;

use crate::ui::theme::{Glass, Sig, rgb};

pub fn sig(dark: bool) -> Sig {
    let base = crate::ui::theme::sig(dark);
    if dark {
        Sig {
            bg: rgb(0x070708),
            surface: rgb(0x17171a),
            well: rgb(0x0f0f11),
            border: rgb(0x2a2a2f),
            fg: rgb(0xf1f0ec),
            muted: rgb(0xa9a8a3),
            live: rgb(0xff7d44),
            notable: rgb(0xd6d5d0),
            highlight: Color::TRANSPARENT,
            gain: rgb(0x4cc27a),
            key_top: rgb(0x29292d),
            key_bottom: rgb(0x1a1a1d),
            key_edge: Color::TRANSPARENT,
            key_shade: Color::TRANSPARENT,
            key_highlight: Color::TRANSPARENT,
            glass: Some(Glass {
                top: rgb(0x1d1d21),
                bottom: rgb(0x111113),
                rim_top: rgb(0x515155),
                rim_bottom: rgb(0x262629),
                ring: Color::WHITE.alpha(0.09),
                cell: rgb(0x2a2a2f),
            }),
            ..base
        }
    } else {
        Sig {
            surface: rgb(0xf7f6f2),
            well: rgb(0xdedcd5),
            border: rgb(0xcdccc4),
            muted: rgb(0x5c5b56),
            gain: rgb(0x14643a),
            warning: rgb(0x735608),
            highlight: Color::TRANSPARENT,
            key_top: rgb(0xffffff),
            key_bottom: rgb(0xf3f2ed),
            key_edge: Color::TRANSPARENT,
            key_shade: Color::TRANSPARENT,
            key_highlight: Color::TRANSPARENT,
            glass: Some(Glass {
                top: rgb(0xffffff),
                bottom: rgb(0xf3f2ed),
                rim_top: rgb(0xd9d8d1),
                rim_bottom: rgb(0xb9b8af),
                ring: Color::BLACK.alpha(0.14),
                cell: rgb(0xcfcdc5),
            }),
            ..base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::signal::contrast;

    /// Every ink on everything it's written on: 4.5 to 1.
    #[test]
    fn inks_read_on_every_ground() {
        for dark in [true, false] {
            let k = sig(dark);
            let g = k.glass.unwrap();
            for on in [k.bg, k.surface, k.well, g.top, g.bottom, k.key_top, k.key_bottom] {
                for (name, ink) in
                    [("fg", k.fg), ("muted", k.muted), ("live", k.live), ("gain", k.gain), ("negative", k.negative), ("warning", k.warning)]
                {
                    // Green and gold words are on panels, not in wells.
                    if on == k.well && matches!(name, "gain" | "warning" | "live") {
                        continue;
                    }
                    assert!(contrast(ink, on) >= 4.5, "{name}, dark {dark}: {}", contrast(ink, on));
                }
            }
            assert!(contrast(k.fg, k.bg) >= 4.5, "a pill's words");
        }
    }
}
