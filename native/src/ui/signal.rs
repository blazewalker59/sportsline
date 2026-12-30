//! Signal's parts as native components (docs/design/signal.md, src/components/signal/* and the
//! `.key`, `.well`, `.led`, `.meter-seg` classes in src/styles.css): a key cap that presses in,
//! a recessed well, a segmented meter whose last lit segment glows orange, the lean meter a
//! category row sits on, a section's head with its index and hairline, status lights, the
//! figure a screen is about, a Player's avatar and a Lineup slot's chip. The Fantasy Matchup
//! pane is built from these; other screens can take them up as they're reworked.

use rune::tok::TextStyle;
use rune::{Color, El, Shadow, col, el, row, text};

use super::theme::*;

// ---------------------------------------------------------------- Type

/// The web's `text-3xs uppercase`: Space Mono, 11px, letter-spaced.
pub const LABEL_3XS: TextStyle = TextStyle::new(11.0, 400.0).mono().tracking(0.66);
/// `text-3xs font-bold uppercase`: a heading in the label face.
pub const LABEL_3XS_BOLD: TextStyle = TextStyle::new(11.0, 700.0).mono().tracking(0.66);
/// `text-[10px]` mono: a section index ("H1").
pub const INDEX: TextStyle = TextStyle::new(10.0, 400.0).mono();
/// A Player's name in a Lineup cell (`text-[12.5px] font-semibold`).
pub const NAME: TextStyle = TextStyle::new(12.5, 600.0).lh(15.0);
/// A long name, a size down (`text-[12px] tracking-tight`).
pub const NAME_SM: TextStyle = TextStyle::new(12.0, 600.0).lh(15.0).tracking(-0.2);
/// The longest names (`text-3xs tracking-tight`, in Inter).
pub const NAME_XS: TextStyle = TextStyle::new(11.0, 600.0).lh(14.0).tracking(-0.2);
/// A Lineup cell's meta line: position · team · injury (`text-3xs font-medium`).
pub const META: TextStyle = TextStyle::new(11.0, 500.0).lh(13.0);
pub const META_BOLD: TextStyle = TextStyle::new(11.0, 700.0).lh(13.0);
/// Running text at `text-sm` (14px).
pub const TEXT_SM: TextStyle = TextStyle::new(14.0, 400.0).lh(19.0);
pub const TEXT_SM_SEMI: TextStyle = TextStyle::new(14.0, 600.0).lh(19.0);
pub const TEXT_SM_BOLD: TextStyle = TextStyle::new(14.0, 700.0).lh(19.0);
/// `text-xs` (12px).
pub const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);
pub const TEXT_XS_SEMI: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
pub const TEXT_XS_BOLD: TextStyle = TextStyle::new(12.0, 700.0).lh(16.0);
/// The pane's title (`font-semibold tracking-tight`, ~17px).
pub const TITLE: TextStyle = TextStyle::new(17.0, 700.0).tracking(-0.3);
/// A category's figure (`text-lg tabular-nums`), and its leader's.
pub const FIGURE: TextStyle = TextStyle::new(18.0, 500.0).features("\"tnum\"");
pub const FIGURE_BOLD: TextStyle = TextStyle::new(18.0, 700.0).features("\"tnum\"");

/// `<Num>`: heavy Inter, tight, tabular, at a size.
pub const fn num_style(size: f32) -> TextStyle {
    TextStyle::new(size, 800.0).tracking(-0.035 * size).features("\"tnum\"")
}
/// The scoreboard's numerals in a pinned header (`text-[34px]`) and a hero (`text-[44px]`).
pub const NUM_COMPACT: TextStyle = num_style(34.0);
pub const NUM_HERO: TextStyle = num_style(44.0);
/// A Lineup cell's figure (`text-[18px]`).
pub const NUM_CELL: TextStyle = num_style(18.0);

// ---------------------------------------------------------------- Material

/// `.panel` on `bg-surface rounded-card`: a raised card with a lit top edge and a hairline.
pub fn panel(k: Sig) -> El {
    if let Some(g) = k.glass {
        return col().w_full().min_w(0.0).radius(18.0).fill(g.top).gradient(g.top, g.bottom).border_gradient(1.0, g.rim_top, g.rim_bottom);
    }
    col()
        .w_full()
        .min_w(0.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .box_shadow(Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: k.highlight, inset: true })
        .box_shadow(Shadow { x: 0.0, y: 10.0, blur: 24.0, spread: -20.0, color: k.key_shade, inset: false })
}

/// `.well`: recessed into the page (segmented controls, readouts, a Game's strip).
pub fn well(e: El, k: Sig) -> El {
    if let Some(g) = k.glass {
        return e.fill(k.well).box_shadow(ring(g.ring));
    }
    e.fill(k.well).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 3.0, spread: 0.0, color: k.key_shade, inset: true })
}

/// A hairline just inside an edge.
fn ring(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// `.key`: a raised cap on a darker edge; `pressed` sits it in (the current choice).
pub fn key_cap(e: El, pressed: bool, k: Sig) -> El {
    if let Some(g) = k.glass {
        let e = if pressed { e.fill(g.cell) } else { e.fill(k.key_top).gradient(k.key_top, k.key_bottom).press_scale(0.98) };
        return e.box_shadow(ring(g.ring));
    }
    if pressed {
        e.fill(k.key_bottom).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 3.0, spread: 0.0, color: k.key_shade, inset: true }).mt(2.0)
    } else {
        e.fill(k.key_top)
            .gradient(k.key_top, k.key_bottom)
            .box_shadow(Shadow { x: 0.0, y: 2.0, blur: 0.0, spread: 0.0, color: k.key_edge, inset: false })
            .box_shadow(Shadow { x: 0.0, y: 4.0, blur: 8.0, spread: -4.0, color: k.key_shade, inset: false })
            .box_shadow(Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: k.key_highlight, inset: true })
            .mb(2.0)
            .press_scale(0.98)
    }
}

/// A key with a label in the label face (`key h-8 rounded-control px-2.5 text-3xs font-bold
/// uppercase`): a button by default.
pub fn key(id: impl Into<String>, label: impl Into<String>, k: Sig) -> El {
    let label = label.into();
    key_cap(
        row()
            .key(id.into())
            .role("button")
            .label(label.clone())
            .focusable(true)
            .press_on_return()
            .h(32.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(10.0)
            .child(text(label.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg)),
        false,
        k,
    )
}

/// A segmented choice's option (`Segmented`): pressed in when chosen, else quiet text in the well.
pub fn segment(e: El, on: bool, k: Sig) -> El {
    let e = e.radius(8.0).px(10.0).h(28.0).center_y().center().checked(on);
    if k.glass.is_some() {
        return if on { e.fill(k.fg) } else { e };
    }
    if on {
        key_cap(e, true, k).mt(0.0).fill(k.surface).box_shadow(Shadow {
            x: 0.0,
            y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: k.highlight,
            inset: true,
        })
    } else {
        e
    }
}

// ---------------------------------------------------------------- Lights and meters

/// `.led`: lit orange. Live (a Starter in play too) or a score, and nothing else.
pub fn led_lit(size: f32) -> El {
    let e = el().size(size, size).radius(size / 2.0).fill(signal());
    // The iPhone's has an edge and no glow.
    if cfg!(feature = "phone") {
        return e;
    }
    e.shadow(0.0, 8.0, signal().alpha(0.7))
}

/// `.led-ink`: a steady ink light (connected, OK).
pub fn led_ink(k: Sig) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(k.fg)
}

/// `.led-off`: an unlit well.
pub fn led_off(k: Sig) -> El {
    well(el().size(8.0, 8.0).radius(4.0), k)
}

/// One `.meter-seg`: an unlit well, ink when filled, the last filled one lit orange.
fn meter_seg(h: f32, state: u8, k: Sig) -> El {
    let s = el().h(h).w(0.0).grow(1.0).min_w(0.0).radius(2.0);
    if let Some(g) = k.glass {
        return s.fill(if state == 0 { g.cell } else { k.fg });
    }
    match state {
        0 => s.fill(k.well).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 1.0, spread: 0.0, color: k.key_shade, inset: true }),
        1 => s.fill(k.fg),
        _ => s.fill(signal()).shadow(0.0, 6.0, signal().alpha(0.8)),
    }
}

/// `<Meter>`: `segments` wells filled in ink up to `value` (0…1), the last lit. `thin` is the
/// pinned header's (h-1.5), else h-3.
pub fn segmented_meter(value: f64, segments: usize, thin: bool, k: Sig) -> El {
    let share = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
    let filled = (share * segments as f64).round() as usize;
    let h = if thin { 6.0 } else { 12.0 };
    let mut r = row().gap(3.0).w_full().min_w(0.0).role("meter").range_value(share * 100.0, 0.0, 100.0);
    for i in 0..segments {
        r = r.child(meter_seg(
            h,
            if i + 1 == filled {
                2
            } else if i < filled {
                1
            } else {
                0
            },
            k,
        ));
    }
    r
}

/// The same in ink to its end: nothing here is live.
pub fn ink_meter(share: f64, segments: usize, k: Sig) -> El {
    let filled = (share.clamp(0.0, 1.0) * segments as f64).round() as usize;
    let r = row().gap(3.0).w_full().min_w(0.0).role("meter").range_value(share * 100.0, 0.0, 100.0);
    r.children((0..segments).map(|i| meter_seg(6.0, u8::from(i < filled), k)).collect::<Vec<_>>())
}

/// One bar, `share` of it filled; past its `mark`, brighter.
#[cfg(feature = "phone")]
pub fn slim_bar(share: f64, mark: Option<f64>, h: f32, k: Sig) -> El {
    let share = share.clamp(0.0, 1.0);
    let mark = mark.map(|m| m.clamp(0.0, share));
    let part = |w: f64, ink| el().h(h).w(0.0).grow(w as f32).min_w(0.0).radius(1.5).fill(ink);
    let mut r = row().w_full().min_w(0.0).gap(2.0).a11y_hidden();
    let rest = k.glass.map_or(k.well, |g| g.cell);
    let parts = [(mark.unwrap_or(0.0), k.muted.alpha(0.6)), (share - mark.unwrap_or(0.0), k.fg), (1.0 - share, rest)];
    for (w, ink) in parts {
        if w > 0.004 {
            r = r.child(part(w, ink));
        }
    }
    r
}

/// The web's `LeanMeter`: ten segments each side of a hairline, lit from the middle out toward
/// whoever leads, as far as the lead is decisive (`lean` 1 left … −1 right).
pub fn lean_meter(lean: f64, left: Color, right: Color, k: Sig) -> El {
    const SEGMENTS: usize = 10;
    let filled = (lean.abs().min(1.0) * SEGMENTS as f64).round() as usize;
    let half = |side_left: bool| {
        let on = lean != 0.0 && (lean > 0.0) == side_left;
        let color = if side_left { left } else { right };
        let mut r = row().gap(3.0).w(0.0).grow(1.0).min_w(0.0);
        for i in 0..SEGMENTS {
            let out = if side_left { SEGMENTS - 1 - i } else { i };
            let seg = el().h(6.0).w(0.0).grow(1.0).min_w(0.0).radius(2.0);
            r = r.child(if on && out < filled {
                seg.fill(color)
            } else if let Some(g) = k.glass {
                seg.fill(g.cell)
            } else {
                seg.fill(k.well).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 1.0, spread: 0.0, color: k.key_shade, inset: true })
            });
        }
        r
    };
    row().w_full().gap(3.0).center_y().child(half(true)).child(el().w(1.0).h(10.0).fill(k.border)).child(half(false))
}

// ---------------------------------------------------------------- Heads

/// `<SectionLabel>`: an optional index ("H1") in a hairline box, the title in the label face,
/// a hairline to the end, then `trailing` (a count, a control).
pub fn section_label(title: impl Into<String>, index: Option<&str>, trailing: Option<El>, k: Sig) -> El {
    let title = title.into();
    let mut r = row().w_full().min_h(32.0).gap(10.0).center_y().role("heading").label(title.clone());
    if let Some(i) = index {
        r = r.child(text(i.to_string()).font(INDEX).color(k.muted).px(6.0).py(1.0).radius(5.0).border(1.0, k.border));
    }
    r = r
        .child(text(title.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)).truncate().shrink().min_w(0.0))
        .child(el().h(1.0).min_w(16.0).w(0.0).grow(1.0).fill(k.border));
    if let Some(t) = trailing {
        r = r.child(t);
    }
    r
}

/// The ink on a segmented choice, chosen or not.
pub fn segment_ink(on: bool, k: Sig) -> Color {
    match (on, k.glass) {
        (true, Some(_)) => k.bg,
        (true, None) => k.fg,
        _ => k.muted,
    }
}

/// Small uppercase text in the label face, muted (`text-3xs text-muted uppercase`).
pub fn label(t: impl Into<String>, k: Sig) -> El {
    text(t.into().to_uppercase()).font(LABEL_3XS).color(k.muted)
}

/// The web's `--positive`, which stays readable on a well too.
pub fn plus(k: Sig) -> Color {
    rgb(if k.dark { 0x5cc38a } else { 0x1d6e43 })
}

/// "+" beside a Player added, "−" beside one dropped.
pub fn move_sign(add: bool, font: TextStyle, k: Sig) -> El {
    let (sign, ink, said) = if add { ("+", plus(k), "Add") } else { ("−", k.negative, "Drop") };
    text(sign).label(said).font(font).color(ink).w(font.size * 0.9).shrink_by(0.0)
}

// ---------------------------------------------------------------- People and slots

/// Two initials ("JH"), as the web's PlayerAvatar falls back to.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = words.first().and_then(|w| w.chars().next());
    let last = if words.len() > 1 { words.last().and_then(|w| w.chars().next()) } else { None };
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// A team's small square chip (`TeamPip`, "team color is data"), as the web marks a Player's
/// team on their meta line (muted when unknown).
pub fn team_pip(color: Option<Color>, size: f32, k: Sig) -> El {
    el().size(size, size).radius(1.5).fill(color.unwrap_or(k.muted.alpha(0.5)))
}

/// A slot's chip in a Lineup row: the position group's color, faint behind its own ink
/// (format.ts `SLOT_TONES`), muted for the bench and anything unlisted.
pub fn slot_chip(slot: &str, k: Sig) -> El {
    let shown = if slot == "Bench" { "BN" } else { slot };
    let tone = slot_tone(slot, k);
    let (ink, bg) = match tone {
        Some(c) => (c, c.alpha(if k.dark { 0.2 } else { 0.15 })),
        None => (k.muted, k.well),
    };
    row().h(24.0).w_full().center().radius(6.0).fill(bg).child(text(shown.to_string()).font(LABEL_3XS_BOLD).color(ink))
}

/// The slot groups' colors (styles.css `--slot-1…8`).
pub fn slot_tone(slot: &str, k: Sig) -> Option<Color> {
    if k.glass.is_some() {
        return None; // the phone's colors are its Teams'
    }
    let n = match slot {
        "QB" | "SP" | "RP" | "P" => 1,
        "RB" | "OF" | "SF" | "PF" | "F" | "SG/SF" | "G/F" => 2,
        "WR" | "1B" | "2B" | "3B" | "SS" | "MI" | "CI" | "IF" | "PG" | "SG" | "G" => 3,
        "TE" => 4,
        "FLEX" | "RB/WR" | "WR/TE" | "OP" | "DH" | "UTIL" => 5,
        "D/ST" => 6,
        "K" => 7,
        "C" | "PF/C" | "F/C" => 8,
        _ => return None,
    };
    let light = [0xc2264b, 0x1d6e43, 0x1f5f8b, 0x8a5a00, 0x5b3d9a, 0x3b3b38, 0x7a6400, 0xa34a14];
    let dark = [0xff7a93, 0x5cc38a, 0x6fb6e8, 0xe0bd4a, 0xb49cff, 0xc4c3bd, 0xe8cf5a, 0xff9a5c];
    Some(rgb(if k.dark { dark[n - 1] } else { light[n - 1] }))
}

/// Sleeper's position colors, so a position reads without reading it (format.ts `POSITION_COLOR`).
pub fn position_color(position: &str, k: Sig) -> Option<Color> {
    if k.glass.is_some() {
        return None;
    }
    let (light, dark) = match position {
        "QB" => (0xe0245e, 0xff2a6d),
        "RB" => (0x00a594, 0x00ceb8),
        "WR" => (0x2f86e8, 0x58a7ff),
        "TE" => (0xe08a1e, 0xffae58),
        "K" => (0x9b4ae0, 0xbd66ff),
        "D/ST" => (0xa65f48, 0xbf755d),
        _ => return None,
    };
    Some(rgb(if k.dark { dark } else { light }))
}

/// A Fantasy manager's color (lib/brand/subject.ts `managerColor`): the Viewer's own in ink,
/// every other manager in one of eight hues by team.
pub fn manager_color(team_id: Option<i64>, mine: bool, k: Sig) -> Color {
    if mine {
        return k.fg;
    }
    let light = [0x0f7d6e, 0xa8461a, 0x6a3fc0, 0xa8235a, 0x1f5f8b, 0x866400, 0x1d6e43, 0x4446c2];
    let dark = [0x34d3bd, 0xfb8a4c, 0xb69cff, 0xf472b6, 0x5ab8f0, 0xe8b53a, 0x4ade80, 0x8f94ff];
    let n = team_id.unwrap_or(0).rem_euclid(8) as usize;
    rgb(if k.dark { dark[n] } else { light[n] })
}

/// Both sides' colors in a Matchup (`matchupColors`): the right side never wears the left's.
pub fn matchup_colors(left: Option<i64>, right: Option<i64>, left_mine: bool, k: Sig) -> (Color, Color) {
    let l = manager_color(left, left_mine, k);
    let r = manager_color(right, false, k);
    (l, if r == l { manager_color(right.map(|t| t + 1), false, k) } else { r })
}

/// A name in its team's ink (styles.css `.team-name`, timeline/chat.ts `nameColors`): the
/// team's primary toward black on light; on Graphite the brighter of its two colors toward
/// white, so a navy team still reads.
pub fn team_ink(colors: Option<&crate::api::Colors>, k: Sig) -> Option<Color> {
    let c = colors?;
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches('#'), 16).ok();
    let primary = hex(&c.primary)?;
    let lum = |h: u32| {
        let ch = |v: u32| {
            let c = (v & 0xff) as f64 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(h >> 16) + 0.7152 * ch(h >> 8) + 0.0722 * ch(h)
    };
    // color-mix(in srgb, base, toward), per channel.
    let mix = |base: u32, toward: u32, amount: f64| {
        let ch = |sh: u32| {
            let (a, b) = (((base >> sh) & 0xff) as f64, ((toward >> sh) & 0xff) as f64);
            ((a * amount + b * (1.0 - amount)).round() as u32) << sh
        };
        ch(16) | ch(8) | ch(0)
    };
    Some(rgb(if k.dark {
        let secondary = hex(&c.secondary).unwrap_or(primary);
        let base = if lum(secondary) > lum(primary) { secondary } else { primary };
        mix(base, 0xffffff, 0.68)
    } else {
        mix(primary, 0x000000, 0.72)
    }))
}

/// CSS's `color-mix(in srgb, over amount, base)`. Rune's `Color::mix` is in linear light, where a
/// little of a bright Team's color takes over a dark bubble.
pub(crate) fn srgb_mix(base: Color, over: Color, amount: f32) -> Color {
    let enc = |c: f32| if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    let dec = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let ch = |a: f32, b: f32| dec(enc(a) + (enc(b) - enc(a)) * amount);
    Color { r: ch(base.r, over.r), g: ch(base.g, over.g), b: ch(base.b, over.b), a: 1.0 }
}

/// How far apart two colors read (WCAG), 1 to 21.
pub fn contrast(a: Color, b: Color) -> f32 {
    let lum = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The least a name's color may stand out from what it's on.
pub const READABLE: f32 = 4.5;

/// `ink` as it is where it can be read on `on`; else as little lighter (on dark) or darker as makes
/// it so, in its own hue.
pub fn readable(ink: Color, on: Color) -> Color {
    let toward = if contrast(Color::WHITE, on) > contrast(Color::BLACK, on) { Color::WHITE } else { Color::BLACK };
    if contrast(ink, on) >= READABLE {
        return ink;
    }
    // A little over, so rounding to the screen's bytes doesn't take it back under.
    let step = |i: u8| srgb_mix(ink, toward, f32::from(i) / 50.0);
    (1..=50).map(step).find(|c| contrast(*c, on) >= READABLE + 0.05).unwrap_or(toward)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_read_like_the_web() {
        assert_eq!(initials("Jalen Hurts"), "JH");
        assert_eq!(initials("Kenneth Walker III"), "KI");
        assert_eq!(initials("Eagles D/ST"), "ED");
        assert_eq!(initials("Luka Dončić"), "LD");
        assert_eq!(initials("Prince"), "P");
    }

    #[test]
    fn slots_take_their_group_colors() {
        let k = sig(false);
        assert_eq!(slot_tone("QB", k), slot_tone("SP", k));
        assert_eq!(slot_tone("WR", k), slot_tone("PG", k));
        assert!(slot_tone("Bench", k).is_none());
        assert!(slot_tone("IR", k).is_none());
    }

    #[test]
    fn names_take_their_teams_ink() {
        let navy = crate::api::Colors { primary: "#002244".into(), secondary: "#69be28".into() };
        assert_eq!(team_ink(Some(&navy), sig(false)), Some(rgb(0x001831)), "72% navy, 28% black");
        // On Graphite the brighter green, toward white.
        assert_eq!(team_ink(Some(&navy), sig(true)), Some(rgb(0x99d36d)));
        assert_eq!(team_ink(None, sig(false)), None);
    }

    /// Every team the web has colors for, on a card in both themes.
    #[test]
    fn team_names_read_on_a_card() {
        let src = include_str!("../../../src/lib/brand/teamColors.ts");
        let hexes: Vec<&str> = src.split('\'').filter(|p| p.len() == 7 && p.starts_with('#')).collect();
        assert!(hexes.len() > 500, "{}", hexes.len());
        for dark in [false, true] {
            let k = sig(dark);
            for pair in hexes.as_chunks::<2>().0 {
                let c = crate::api::Colors { primary: pair[0].into(), secondary: pair[1].into() };
                let ink = team_ink(Some(&c), k).unwrap();
                let now = readable(ink, k.surface);
                assert!(contrast(now, k.surface) >= READABLE, "{pair:?}, dark {dark}: {}", contrast(now, k.surface));
                assert!(contrast(ink, k.surface) < READABLE || now == ink, "{pair:?} was fine");
            }
        }
    }

    #[test]
    fn the_right_side_never_wears_the_lefts_color() {
        let k = sig(true);
        let (l, r) = matchup_colors(Some(3), Some(11), false, k);
        assert_ne!(l, r);
        let (mine, _) = matchup_colors(Some(3), Some(4), true, k);
        assert_eq!(mine, k.fg);
    }
}
