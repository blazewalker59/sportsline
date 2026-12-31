//! Whose it is: one rule for the colour each Team's part of a line has, worked out from the two colours it comes with.
//!  1. its first colour; its second when that's near black, grey or too near the orange that means live;
//!  2. at one brightness, so navy and wine show as well as gold;
//!  3. the away Team gives way: too like the home Team's, it takes its other colour, else silver;
//!  4. two silvers: the away Team's is drawn hollow.

use rune::Color;

use crate::api::{Colors, TeamRef};
use crate::ui::signal::{contrast, srgb_mix};
use crate::ui::theme::rgb;

/// Lightness, colourfulness and hue (degrees) as the eye has them (OKLCH).
fn lch(c: Color) -> (f32, f32, f32) {
    let l = (0.412_221_46 * c.r + 0.536_332_55 * c.g + 0.051_445_995 * c.b).cbrt();
    let m = (0.211_903_5 * c.r + 0.680_699_5 * c.g + 0.107_396_96 * c.b).cbrt();
    let s = (0.088_302_46 * c.r + 0.281_718_85 * c.g + 0.629_978_7 * c.b).cbrt();
    let big = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (big, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

/// The colour there, or as colourful as the screen can be there.
fn from_lch(l: f32, c: f32, h: f32) -> Color {
    let (sin, cos) = h.to_radians().sin_cos();
    let mut c = c;
    loop {
        let (a, b) = (c * cos, c * sin);
        let (x, y, z) = (
            (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3),
            (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3),
            (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3),
        );
        let v = [
            4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z,
            -1.268_438 * x + 2.609_757_4 * y - 0.341_319_38 * z,
            -0.004_196_086 * x - 0.703_418_6 * y + 1.707_614_7 * z,
        ];
        if c <= 0.0 || v.iter().all(|v| (-0.001..=1.001).contains(v)) {
            let [r, g, b] = v.map(|v| v.clamp(0.0, 1.0));
            return Color { r, g, b, a: 1.0 };
        }
        c -= 0.004;
    }
}

/// A Team's light before it's one of the parts: its hue, or None for silver.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Light {
    l: f32,
    c: f32,
    h: f32,
}

fn usable(c: Color) -> bool {
    let (_, chroma, h) = lch(c);
    chroma > 0.045 && contrast(c, rgb(0x0a0a0b)) > 1.25 && !(h > 32.0 && h < 66.0)
}

fn lift(c: Color) -> Light {
    let (_, chroma, mut h) = lch(c);
    // Reds lean crimson and golds yellow, clear of the orange.
    if h > 8.0 && h <= 32.0 {
        h = 12.0;
    }
    if (66.0..96.0).contains(&h) {
        h = 90.0;
    }
    Light { l: if (90.0..115.0).contains(&h) { 0.76 } else { 0.6 }, c: chroma.clamp(0.12, 0.19), h }
}

fn light(colors: Option<&Colors>, not: Option<Light>) -> Option<Light> {
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches('#'), 16).ok().map(rgb);
    let c = colors?;
    let far = |l: &Light| {
        not.is_none_or(|n| {
            let d = (l.h - n.h).abs();
            d.min(360.0 - d) > 32.0
        })
    };
    [hex(&c.primary), hex(&c.secondary)].into_iter().flatten().filter(|c| usable(*c)).map(lift).find(far)
}

/// One side's colours: what fills it, the line along its edge, and its shade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kit {
    pub base: Color,
    pub hi: Color,
    pub deep: Color,
    /// Drawn as an outline with nothing in it: the other side is silver too.
    pub hollow: bool,
}

fn kit(l: Option<Light>, hollow: bool, dark: bool) -> Kit {
    let Some(Light { c, h, .. }) = l else {
        let (base, hi, deep) = match (hollow, dark) {
            (true, true) => (0x969ca6, 0xe2e6ee, 0x0a0a0c),
            (false, true) => (0x8e96a3, 0xc9d0dc, 0x4d535d),
            (true, false) => (0x8b8f96, 0x2f3238, 0xf7f6f2),
            (false, false) => (0xa9aeb7, 0x5b606a, 0x3f434b),
        };
        return Kit { base: rgb(base), hi: rgb(hi), deep: rgb(deep), hollow };
    };
    if dark {
        let hi = if h < 40.0 || h > 340.0 { 0.71 } else { 0.78 };
        Kit { base: from_lch(0.62, c, h), hi: from_lch(hi, c * 0.95, h), deep: from_lch(0.4, c, h), hollow }
    } else {
        // On a light page the line is ink: dark enough to be an edge, over a body a print would have.
        Kit { base: from_lch(0.72, c * 0.9, h), hi: from_lch(0.47, c, h), deep: from_lch(0.36, c * 0.8, h), hollow }
    }
}

/// Both Teams' parts of a Game's line: away, home.
pub fn kits(away: &TeamRef, home: &TeamRef, dark: bool) -> [Kit; 2] {
    let h = light(home.colors.as_ref(), None);
    let a = light(away.colors.as_ref(), h);
    [kit(a, a.is_none() && h.is_none(), dark), kit(h, false, dark)]
}

/// One Team's, where there's no other to tell it from.
pub fn team(colors: &Colors, dark: bool) -> Kit {
    kit(light(Some(colors), None), false, dark)
}

/// The colours of a bet's Teams, side by side: each its own first colour, and its other one where that tells it from a
/// Team it would be taken for and from all the rest. One Team is one colour throughout.
pub fn among(teams: &[Option<&TeamRef>], dark: bool) -> Vec<Option<Kit>> {
    let alike = |a: Light, b: Light| {
        let d = (a.h - b.h).abs();
        d.min(360.0 - d) <= 32.0
    };
    let mut lights: Vec<Option<Light>> = teams.iter().map(|t| t.and_then(|t| light(t.colors.as_ref(), None))).collect();
    for i in 0..teams.len() {
        let (Some(t), Some(now)) = (teams[i], lights[i]) else { continue };
        // The others, but for its own other Legs.
        let clear = |of: Light, lights: &[Option<Light>]| {
            teams.iter().zip(lights).all(|(o, l)| o.is_none_or(|o| o.id == t.id) || l.is_none_or(|l| !alike(l, of)))
        };
        if !clear(now, &lights)
            && let Some(other) = light(t.colors.as_ref(), Some(now)).filter(|o| clear(*o, &lights))
        {
            for (o, l) in teams.iter().zip(&mut lights) {
                if o.is_some_and(|o| o.id == t.id) {
                    *l = Some(other);
                }
            }
        }
    }
    teams.iter().zip(lights).map(|(t, l)| t.map(|_| kit(l, false, dark))).collect()
}

/// `over` at `amount` on `ground`, as one solid colour.
pub fn on(ground: Color, over: Color, amount: f32) -> Color {
    srgb_mix(ground, over, amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(p: &str, s: &str) -> TeamRef {
        TeamRef {
            id: p.into(),
            abbreviation: p.into(),
            logo_url: None,
            colors: Some(Colors { primary: p.into(), secondary: s.into() }),
            rank: None,
            conference: None,
            name: None,
        }
    }

    fn hue(k: Kit) -> f32 {
        lch(k.hi).2
    }

    #[test]
    fn there_and_back() {
        for hex in [0x1d428a, 0xce1141, 0x00471b, 0xfdb927] {
            let (l, c, h) = lch(rgb(hex));
            let b = from_lch(l, c, h);
            assert!((b.r - rgb(hex).r).abs() < 0.01 && (b.b - rgb(hex).b).abs() < 0.01, "{hex:x}");
        }
    }

    #[test]
    fn alike_teams_are_told_apart() {
        // Red at home, a darker red away with no other colour: silver, drawn whole beside a colour.
        let [a, h] = kits(&team("#ce1141", "#000000"), &team("#98002e", "#000000"), true);
        assert!(lch(h.hi).1 > 0.1 && lch(a.hi).1 < 0.05 && !a.hollow);
        // Black against black: both silver, the away one hollow.
        let [a, h] = kits(&team("#000000", "#c4ced4"), &team("#000000", "#ffffff"), true);
        assert!(a.hollow && !h.hollow);
        // The Knicks are blue: their orange means live.
        let [_, h] = kits(&team("#008348", "#ffffff"), &team("#1d428a", "#f58426"), true);
        assert!((240.0..290.0).contains(&hue(h)), "{}", hue(h));
        let [_, h] = kits(&team("#008348", "#ffffff"), &team("#f58426", "#1d428a"), true);
        assert!((240.0..290.0).contains(&hue(h)), "whichever comes first: {}", hue(h));
    }

    #[test]
    fn a_bets_teams_are_told_apart_where_they_can_be() {
        let (blue, blue_only) = (team("#1d428a", "#c8102e"), team("#006bb6", "#f58426"));
        let (red, purple) = (team("#ce1141", "#000000"), team("#1d1160", "#e56020"));
        let of = |t: &[&TeamRef]| {
            among(&t.iter().map(|t| Some(*t)).collect::<Vec<_>>(), true).into_iter().map(|k| hue(k.unwrap())).collect::<Vec<_>>()
        };
        // The blue one with a red takes it, and the one whose other colour is the orange that means live doesn't.
        let two = of(&[&blue, &blue_only]);
        assert!(!(200.0..300.0).contains(&two[0]) && (200.0..300.0).contains(&two[1]), "{two:?}");
        // Not where there's a red already: nothing's gained.
        let four = of(&[&blue, &red, &blue_only, &purple]);
        assert!((200.0..300.0).contains(&four[0]) && !(200.0..300.0).contains(&four[1]), "{four:?}");
        // One Team is one colour, however many of the Legs are its.
        let same = of(&[&blue, &blue, &blue_only]);
        assert_eq!(same[0], same[1]);
        assert!(among(&[None, Some(&blue)], true)[0].is_none());
    }

    /// Every pairing in every League: each side's line stands out from the page and from the orange, and the two differ.
    #[test]
    fn every_pairing_reads() {
        let table = regex_lite::Regex::new(r"'(\w+):([^']+)': \['(#\w{6})', '(#\w{6})'\]").unwrap();
        let src = include_str!("../../../../src/lib/brand/teamColors.ts");
        let teams: Vec<(String, TeamRef)> = table.captures_iter(src).map(|c| (c[1].to_string(), team(&c[3], &c[4]))).collect();
        assert!(teams.len() > 200);
        for dark in [true, false] {
            let page = if dark { rgb(0x1d1d21) } else { rgb(0xe9e8e3) };
            for (league, h) in &teams {
                for (_, a) in teams.iter().filter(|t| t.0 == *league) {
                    let [ka, kh] = kits(a, h, dark);
                    for k in [ka, kh] {
                        assert!(contrast(k.hi, page) >= 3.0, "{a:?} at {h:?}, dark {dark}: {}", contrast(k.hi, page));
                        let (_, c, hue) = lch(k.hi);
                        assert!(c < 0.05 || !(36.0..62.0).contains(&hue), "{a:?} at {h:?} is orange: {hue}");
                    }
                    let ((_, ca, ha), (_, ch, hh)) = (lch(ka.hi), lch(kh.hi));
                    let d = (ha - hh).abs();
                    let apart = ka.hollow || (ca < 0.05) != (ch < 0.05) || d.min(360.0 - d) > 18.0;
                    assert!(apart, "{} and {}, dark {dark}: {ha} {hh}", a.id, h.id);
                }
            }
        }
    }
}
