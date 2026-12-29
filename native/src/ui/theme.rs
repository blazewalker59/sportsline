//! Signal, the design system (docs/design): colour tokens, type styles, and the small
//! primitives every screen uses (LED, buttons, cards, the segmented meter).

use rune::tok::TextStyle;
use rune::{Color, El, col, el, row, text};

/// Rune colours are linear-light; Sportsline's tokens are sRGB hex.
pub fn rgb(hex: u32) -> Color {
    let d = |v: u32| {
        let c = (v & 0xff) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: d(hex >> 16), g: d(hex >> 8), b: d(hex), a: 1.0 }
}

/// The colour tokens for one appearance.
#[derive(Clone, Copy)]
pub struct Sig {
    pub bg: Color,
    pub surface: Color,
    pub well: Color,
    pub border: Color,
    pub fg: Color,
    pub muted: Color,
    /// Live/orange text.
    pub live: Color,
    pub notable: Color,
    /// A card's lit top edge.
    pub highlight: Color,
    pub gain: Color,
    /// Health: a doubtful or day-to-day Player (Q, DTD).
    pub warning: Color,
    /// Health: out (O, IR); money lost.
    pub negative: Color,
    /// A key's cap, top to bottom, its darker edge, the shade under it and its lit top edge.
    pub key_top: Color,
    pub key_bottom: Color,
    pub key_edge: Color,
    pub key_shade: Color,
    pub key_highlight: Color,
    pub dark: bool,
    /// The iPhone's material; None is Signal's own.
    pub glass: Option<Glass>,
}

/// Glass: a panel's face top to bottom, its lit rim, the ring round a key or a tray, and a meter's empty cell.
#[derive(Clone, Copy)]
pub struct Glass {
    pub top: Color,
    pub bottom: Color,
    pub rim_top: Color,
    pub rim_bottom: Color,
    pub ring: Color,
    pub cell: Color,
}

/// Signal orange: the LED, the meter.
pub fn signal() -> Color {
    rgb(0xff4f00)
}

pub fn sig(dark: bool) -> Sig {
    if dark {
        Sig {
            bg: rgb(0x111111),
            surface: rgb(0x1a1a1a),
            well: rgb(0x0b0b0b),
            border: rgb(0x262626),
            fg: rgb(0xecebe6),
            muted: rgb(0x8f8e88),
            live: rgb(0xff6a2b),
            notable: rgb(0xc4c3bd),
            highlight: Color::WHITE.alpha(0.06),
            gain: rgb(0x3fb26b),
            warning: rgb(0xe0bd4a),
            negative: rgb(0xff7586),
            key_top: rgb(0x2e2e2e),
            key_bottom: rgb(0x222222),
            key_edge: rgb(0x050505),
            key_shade: Color::BLACK.alpha(0.6),
            key_highlight: Color::WHITE.alpha(0.07),
            dark: true,
            glass: None,
        }
    } else {
        Sig {
            bg: rgb(0xe9e8e3),
            surface: rgb(0xf5f4ef),
            well: rgb(0xdcdbd4),
            border: rgb(0xd6d5ce),
            fg: rgb(0x121212),
            muted: rgb(0x64635d),
            live: rgb(0xb33600),
            notable: rgb(0x3b3b38),
            highlight: Color::WHITE.alpha(0.8),
            gain: rgb(0x1d7a44),
            warning: rgb(0x80600a),
            negative: rgb(0xa3182f),
            key_top: rgb(0xffffff),
            key_bottom: rgb(0xe4e3dd),
            key_edge: rgb(0xbdbcb4),
            key_shade: Color::BLACK.alpha(0.16),
            key_highlight: Color::WHITE.alpha(0.8),
            dark: false,
            glass: None,
        }
    }
}

pub const LABEL: TextStyle = TextStyle::new(10.5, 700.0).mono().tracking(0.4);
pub const LABEL_LIGHT: TextStyle = TextStyle::new(10.5, 400.0).mono();
pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0);
pub const BODY_BOLD: TextStyle = TextStyle::new(15.0, 700.0).lh(20.0);
pub const SMALL: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
pub const HEADLINE: TextStyle = TextStyle::new(22.0, 800.0).tracking(-0.4);
pub const NUM: TextStyle = TextStyle::new(34.0, 900.0).tracking(-1.0).features("\"tnum\"");
pub const NUM_SM: TextStyle = TextStyle::new(20.0, 900.0).tracking(-0.5).features("\"tnum\"");
pub const NUM_XL: TextStyle = TextStyle::new(64.0, 900.0).tracking(-2.0).features("\"tnum\"");
pub const WORDMARK: TextStyle = TextStyle::new(17.0, 800.0).mono().tracking(2.0);

/// The status light: lit (signal orange, glowing) or an empty ring.
pub fn led(lit: bool) -> El {
    let e = el().size(8.0, 8.0).radius(4.0);
    if lit { e.fill(signal()).shadow(0.0, 6.0, signal().alpha(0.6)) } else { e.border(1.5, rgb(0x8f8e88)) }
}

pub fn button(key: &'static str, label: &str, primary: bool, k: Sig) -> El {
    text(label.to_string())
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .font(BODY_BOLD)
        .color(if primary { k.bg } else { k.fg })
        .px(18.0)
        .py(12.0)
        .radius(12.0)
        .fill(if primary { k.fg } else { k.surface })
        .border(1.0, if primary { k.fg } else { k.border })
        .press_scale(0.98)
}

/// A small keycap-style control in a bar (REFRESH, CLOSE ×, theme).
pub fn pill(key: &'static str, label: impl Into<String>, k: Sig) -> El {
    let label = label.into();
    text(label.clone())
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .font(LABEL)
        .color(k.fg)
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(k.surface)
        .border(1.0, k.border)
}

/// A surface card that fills its column and never forces it wider.
pub fn card(k: Sig) -> El {
    col().w_full().min_w(0.0).padding(16.0).gap(8.0).radius(18.0).fill(k.surface).border(1.0, k.border).shadow(1.0, 0.0, k.highlight)
}

/// A selectable card: a heavier rule when selected.
pub fn selectable(e: El, selected: bool, k: Sig) -> El {
    e.role("button")
        .focusable(true)
        .checked(selected)
        .border(if selected { 2.0 } else { 1.0 }, if selected { k.fg } else { k.border })
        .press_scale(0.99)
}

/// A segmented meter, like the web's `Meter`: `value` in 0..=1 over 20 segments.
pub fn meter(value: f64, k: Sig) -> El {
    let lit = (value.clamp(0.0, 1.0) * 20.0).round() as usize;
    let mut r = row().gap(2.0).w_full().min_w(0.0);
    for i in 0..20 {
        r = r.child(el().h(6.0).w(0.0).grow(1.0).radius(1.5).fill(if i < lit { signal() } else { k.well }));
    }
    r
}

/// A section label above a group (OPEN · 3).
pub fn section(label: String, k: Sig) -> El {
    text(label).font(LABEL).color(k.muted).mt(10.0)
}

/// Body text that wraps inside its column, never widening it.
pub fn wrapping(t: impl Into<String>) -> El {
    text(t.into()).wrap().shrink().min_w(0.0)
}
