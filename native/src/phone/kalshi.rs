//! What the Predictions screens share (predictions/PredictionParts.tsx, lib/kalshi/legTeam.ts):
//! money and Odds in words, a Leg's glyph and progress, whose a Prediction is, figures in threes.

use rune::tok::TextStyle;
use rune::{Color, El, Span, Tx, col, el, row, text};

use super::nav::wash;
use super::{Frame, TOUCH};
use crate::api::accounts::{Leg, Prediction, Progress};
use crate::api::{GameSummary, TeamRef};
use crate::app::{Load, State};
use crate::timeline::is_live;
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// Less than half a cent is nothing.
const EVEN: f64 = 0.004;

pub fn arrow(d: f64) -> &'static str {
    if d > EVEN {
        "▲"
    } else if d < -EVEN {
        "▼"
    } else {
        "·"
    }
}

/// Money's tone: made, lost, or neither. Never the live orange.
pub fn money_ink(d: f64, k: Sig) -> Color {
    if d > EVEN {
        k.gain
    } else if d < -EVEN {
        k.negative
    } else {
        k.muted
    }
}

fn sign(d: f64) -> &'static str {
    if d > EVEN {
        "+"
    } else if d < -EVEN {
        "−"
    } else {
        ""
    }
}

/// "+$3.40", "−$1.10", "$0.00".
pub fn change(d: f64) -> String {
    format!("{}{}", sign(d), money(d))
}

/// Whole dollars from a thousand up, as the Record's figures are.
pub fn usd(d: f64) -> String {
    let t = money(d);
    if d.abs() >= 1000.0 { t.split('.').next().unwrap_or_default().to_string() } else { t }
}

pub fn usd_change(d: f64) -> String {
    format!("{}{}", sign(d), usd(d))
}

/// What cashing out now would make or lose.
#[derive(Clone, Copy)]
pub struct Profit {
    pub dollars: f64,
    pub share: Option<f64>,
}

pub fn profit(value: Option<f64>, cost: f64) -> Option<Profit> {
    let dollars = value? - cost;
    Some(Profit { dollars, share: (cost > 0.0).then(|| dollars / cost) })
}

impl Profit {
    pub fn percent(self) -> Option<String> {
        let n = (self.share? * 100.0).round();
        Some(format!(
            "{}{}%",
            if n > 0.0 {
                "+"
            } else if n < 0.0 {
                "−"
            } else {
                ""
            },
            n.abs()
        ))
    }

    /// In dollars or as a return, as the Viewer reads it on the web.
    pub fn text(self, s: &State) -> String {
        let percent = s.phone.ask.percent().unwrap_or_else(|| percent_saved(s));
        self.percent().filter(|_| percent).unwrap_or_else(|| change(self.dollars))
    }
}

/// Profit and loss as a percent, by the Viewer's account.
pub fn percent_saved(s: &State) -> bool {
    s.preds.ready().and_then(|(p, _)| p.connection.as_ref()?.change_display.as_deref()) == Some("percent")
}

pub fn find<'a>(s: &'a State, id: &str) -> Option<&'a Prediction> {
    s.preds.ready()?.0.predictions.iter().find(|p| p.id == id)
}

/// On a Game being played now.
pub fn live(p: &Prediction) -> bool {
    p.status == "open" && p.legs.iter().any(|l| l.game.as_ref().is_some_and(is_live))
}

pub fn lead_game(p: &Prediction) -> Option<&GameSummary> {
    p.legs.iter().find_map(|l| l.game.as_ref())
}

/// Its title, whole, with a quiet "Not: " before one against.
pub fn title(side: &str, title: &str, font: TextStyle, k: Sig) -> El {
    let not = if side == "no" { "Not: " } else { "" };
    wrapping(format!("{not}{title}")).font(font).color(k.fg).spans(vec![Span { color: Some(k.muted), ..Span::new(0, not.len()) }])
}

pub fn result(p: &Prediction) -> &'static str {
    match (p.status.as_str(), p.result.as_deref()) {
        ("closed", _) => "Closed out",
        (_, Some("won")) => "Won",
        (_, Some("lost")) => "Lost",
        _ => "Voided",
    }
}

// ---------------------------------------------------------------- Whose it is

/// A Leg's Team in its Game: its Player's, or the one picked.
pub fn leg_team(l: &Leg) -> Option<&TeamRef> {
    let (g, id) = (l.game.as_ref()?, l.team_id.as_deref()?);
    [&g.away_team, &g.home_team].into_iter().find(|t| t.id == id)
}

/// One Team when every Leg is that Team's; the Game's two when every Leg is in it; else none.
pub fn teams(legs: &[Leg]) -> Option<(&TeamRef, Option<&TeamRef>)> {
    let first = legs.first()?;
    if let Some(t) = leg_team(first)
        && legs.iter().all(|l| leg_team(l).is_some_and(|x| x.id == t.id))
    {
        return Some((t, None));
    }
    let g = first.game.as_ref()?;
    legs.iter().all(|l| l.game.as_ref().is_some_and(|x| x.id == g.id)).then_some((&g.away_team, Some(&g.home_team)))
}

/// A Team's color down the side of a row.
pub fn pip(t: &TeamRef, k: Sig) -> El {
    el().size(4.0, 14.0).radius(2.0).fill(wash(t.colors.as_ref(), k).unwrap_or(k.muted)).mt(3.0)
}

// ---------------------------------------------------------------- Legs

/// ● won, ○ lost, ◐ still to play.
pub fn glyph(status: &str) -> &'static str {
    match status {
        "won" => "●",
        "lost" => "○",
        _ => "◐",
    }
}

/// One for each Leg, the rest counted.
pub fn leg_dots(legs: &[Leg], k: Sig) -> El {
    const SHOWN: usize = 6;
    let mut r = row().gap(5.0).center_y();
    for l in legs.iter().take(SHOWN) {
        r = r.child(text(glyph(&l.status)).font(TEXT_XS).color(if l.status == "lost" { k.muted } else { k.fg }));
    }
    if legs.len() > SHOWN { r.child(label(format!("+{}", legs.len() - SHOWN), k)) } else { r }
}

/// A stat's count against its line; "No" shows the room left instead. Settled, only the count.
pub fn progress(p: &Progress, side: &str, settled: bool, thin: bool, k: Sig) -> El {
    let reached = p.current >= p.target;
    let lead = if p.current > 0.0 {
        format!("Up {}", num(p.current))
    } else if p.current < 0.0 {
        format!("Down {}", num(-p.current))
    } else {
        "Tied".into()
    };
    let figure = match p.margin {
        Some(true) => format!("{lead} · by {}+", num(p.target)),
        _ => format!("{} of {} {}", num(p.current), num(p.target), p.label),
    };
    let left = match (reached || settled, side) {
        (true, _) => None,
        (_, "no") => Some(format!("{} to spare", num(p.target - 1.0 - p.current))),
        _ => Some(format!("{} to go", num(p.target - p.current))),
    };
    let hit = reached && side != "no";
    let said = text(format!("{}{figure}", if hit { "✓ " } else { "" }).to_uppercase());
    let said = if hit { said.font(LABEL_3XS_BOLD).color(k.fg) } else { said.font(LABEL_3XS).color(k.muted) };
    let mut under = row().w_full().min_w(0.0).gap(8.0).justify_between().flex_wrap().child(said);
    if !thin && let Some(t) = left {
        under = under.child(label(t, k));
    }
    let share = p.current.max(0.0) / p.target.max(1.0);
    col().w_full().min_w(0.0).gap(5.0).child(segmented_meter(share, if thin { 16 } else { 20 }, thin, k).label(figure)).child(under)
}

/// The Odds as a meter, and under it: now, when they got in, and what cashing out would bring.
pub fn odds_meter(p: &Prediction, f: Frame, k: Sig) -> Option<El> {
    let now = p.chance?;
    let mut under = row().w_full().min_w(0.0).gap(8.0).justify_between().flex_wrap().child(label(format!("Odds {}", pct(now)), k));
    if let Some(e) = p.entry_chance {
        under = under.child(label(format!("Got in at {}", pct(e)), k));
    }
    under = under.child(label(format!("Cash out {}", p.value.map_or("—".into(), money)), k));
    let segments = if f.width < 340.0 { 18 } else { 24 };
    Some(
        col().w_full().min_w(0.0).gap(6.0).child(segmented_meter(now, segments, false, k).label(format!("Odds {}", pct(now)))).child(under),
    )
}

// ---------------------------------------------------------------- Figures

/// A figure as large as `max`, or as its room allows.
pub fn figure(t: String, max: f32, room: f32) -> El {
    let size = (room / (t.chars().count() as f32 * 0.6)).min(max);
    text(t).font(num_style(size))
}

/// Facts in a row under their labels; one to a line where there's no room for that.
pub fn facts(cells: Vec<(&str, El, Option<El>)>, f: Frame, k: Sig) -> El {
    if f.width < 330.0 {
        let mut c = col().w_full().gap(8.0);
        for (name, value, sub) in cells {
            let right = col().items_end().child(value).children(sub);
            c = c.child(row().w_full().gap(8.0).justify_between().child(label(name, k)).child(right));
        }
        return c;
    }
    let mut r = row().w_full().min_w(0.0).gap(8.0);
    for (name, value, sub) in cells {
        r = r.child(col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(label(name, k)).child(value).children(sub));
    }
    r
}

/// A panel of headline figures (layout/StatTile.tsx): three across, two on a small phone.
pub fn stats(key: &'static str, tiles: Vec<(&str, String, Color, Option<String>)>, f: Frame, k: Sig) -> El {
    let across = if f.width < 340.0 { 2 } else { 3 };
    let gap = 12.0;
    let room = (f.width - 32.0 - 2.0 - 32.0 - gap * (across - 1) as f32) / across as f32;
    let mut p = panel(k).key(key).padding(16.0).gap(18.0);
    for run in tiles.chunks(across) {
        let mut r = row().w_full().min_w(0.0).gap(gap);
        for (name, value, ink, sub) in run {
            r = r.child(
                col()
                    .w(room)
                    .gap(5.0)
                    .child(figure(value.clone(), 24.0, room).color(*ink))
                    .child(wrapping(name.to_uppercase()).font(LABEL_3XS.lh(14.0)).color(k.muted))
                    .children(sub.as_ref().map(|t| wrapping(t.clone()).font(TEXT_XS).color(k.muted))),
            );
        }
        p = p.child(r);
    }
    p
}

/// A choice of a few in a tray, each key as tall as a finger.
pub fn choice<T: Copy + PartialEq + 'static>(
    key: &'static str,
    name: &'static str,
    options: &[(T, &str)],
    value: T,
    pick: fn(&mut State, T),
    k: Sig,
) -> El {
    let mut tray = well(row(), k).key(key).role("tablist").label(name).w_full().min_w(0.0).padding(4.0).gap(2.0).radius(13.0);
    for (i, (v, t)) in options.iter().enumerate() {
        let (v, on) = (*v, *v == value);
        tray = tray.child(
            segment(row(), on, k)
                .key(format!("{key}-{i}"))
                .role("tab")
                .label(t.to_string())
                .checked(on)
                .focusable(true)
                // As wide as its words, then a share of what's left.
                .px(4.0)
                .grow(1.0)
                .h(TOUCH - 4.0)
                .center()
                .radius(10.0)
                .child(text(t.to_uppercase()).font(LABEL_3XS_BOLD.tracking(0.2)).color(if on { k.fg } else { k.muted }))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    pick(s, v);
                    tx.haptic(rune::Haptic::Selection);
                }),
        );
    }
    tray
}

/// On or off.
pub fn switch(key: &'static str, name: &str, on: bool, flip: impl Fn(&mut State) + 'static, k: Sig) -> El {
    let knob = el().size(24.0, 24.0).radius(12.0).fill(if on { k.surface } else { k.muted }).offset(if on { 21.0 } else { 3.0 }, 3.0);
    row()
        .key(key)
        .role("switch")
        .label(name.to_string())
        .checked(on)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(56.0)
        .px(16.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(wrapping(name.to_string()).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
        .child(el().size(48.0, 30.0).radius(15.0).fill(if on { k.fg } else { k.well }).border(1.0, k.border).child(knob))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            flip(s);
            tx.haptic(rune::Haptic::Selection);
        })
}

/// A key that opens a page outside the app.
pub fn link_key(key: impl Into<String>, name: &str, said: &str, url: String, k: Sig) -> El {
    row().key(key.into()).role("link").label(said.to_string()).focusable(true).h(TOUCH).center_y().on_press(go_to(url)).child(
        key_cap(row().h(36.0).px(12.0).center().radius(10.0), false, k)
            .child(text(format!("{} ↗", name.to_uppercase())).font(LABEL_3XS_BOLD).color(k.fg)),
    )
}

pub fn go_to(url: String) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |_: &mut State, tx: &mut Tx| {
        if let Err(e) = tx.open_url(&url) {
            crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
        }
    }
}

/// A load that's still coming.
pub fn coming<T>(l: &Load<T>) -> bool {
    matches!(l, Load::Idle | Load::Loading)
}
