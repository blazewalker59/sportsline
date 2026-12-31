//! What the Predictions screens share (predictions/PredictionParts.tsx, lib/kalshi/legTeam.ts):
//! money and Odds in words, a Leg's glyph and progress, whose a Prediction is, figures in threes.

use chrono::Utc;
use rune::tok::TextStyle;
use rune::{Color, El, Span, Tx, col, el, icon, row, text};

use super::{Frame, TOUCH, icons};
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

// ---------------------------------------------------------------- Whose it is

/// A Leg's Team in its Game: its Player's, or the one picked.
pub fn leg_team(l: &Leg) -> Option<&TeamRef> {
    let (g, id) = (l.game.as_ref()?, l.team_id.as_deref()?);
    [&g.away_team, &g.home_team].into_iter().find(|t| t.id == id)
}

/// One Team when every Leg is that Team's; the Game's two when every Leg is in it; else none.
pub fn teams(legs: &[Leg]) -> Option<(&TeamRef, Option<&TeamRef>)> {
    let first = legs.first()?;
    if let Some(t) = leg_for(first)
        && legs.iter().all(|l| leg_for(l).is_some_and(|x| x.id == t.id))
    {
        return Some((t, None));
    }
    let g = first.game.as_ref()?;
    legs.iter().all(|l| l.game.as_ref().is_some_and(|x| x.id == g.id)).then_some((&g.away_team, Some(&g.home_team)))
}

/// A Leg's colour down the side of its row.
pub fn pip(ink: Color) -> El {
    el().size(4.0, 14.0).radius(2.0).fill(ink).mt(3.0)
}

// ---------------------------------------------------------------- Legs

/// ● won, ○ lost, – settled in between, ◐ still to play.
pub fn glyph(state: &str) -> &'static str {
    match state {
        "won" => "●",
        "lost" => "○",
        "between" => "–",
        _ => "◐",
    }
}

/// One for each Leg, the rest counted.
pub fn leg_dots(legs: &[Leg], k: Sig) -> El {
    const SHOWN: usize = 6;
    let mut r = row().gap(5.0).center_y();
    for l in legs.iter().take(SHOWN) {
        r = r.child(text(glyph(l.state())).font(TEXT_XS).color(if l.status == "lost" { k.muted } else { k.fg }));
    }
    if legs.len() > SHOWN { r.child(label(format!("+{}", legs.len() - SHOWN), k)) } else { r }
}

/// On how many points there are, not on whose they are.
fn on_the_total(l: &Leg) -> bool {
    let t = l.title.rsplit(": ").next().unwrap_or(&l.title).to_lowercase();
    l.player_id.is_none() && (t.starts_with("over ") || t.starts_with("under "))
}

/// The Team a Leg is for: its Player's, or the one picked, or the other one where the pick is against it.
pub fn leg_for(l: &Leg) -> Option<&TeamRef> {
    let t = leg_team(l).filter(|_| !on_the_total(l))?;
    let g = l.game.as_ref().filter(|_| l.side == "no" && l.player_id.is_none());
    Some(match g {
        Some(g) if g.away_team.id == t.id => &g.home_team,
        Some(g) => &g.away_team,
        None => t,
    })
}

/// Each Leg's own colour, wherever its bar is: its Team's, told from the other Legs' where it can be. None on no Team.
pub fn leg_inks(legs: &[Leg], k: Sig) -> Vec<Option<Color>> {
    let all: Vec<_> = legs.iter().map(leg_for).collect();
    super::line::colour::among(&all, k.dark).into_iter().map(|c| c.map(|c| c.hi)).collect()
}

/// The space between a combo's parts.
const PARTS: f32 = 4.0;
/// The names under them, and about how wide one of their letters is.
const UNDER: TextStyle = TextStyle::new(10.0, 700.0).mono();
const LETTER: f32 = 6.1;

/// What to call each Leg in `room`: a Team's letters, a Player's last name (or their Team's letters). None where one of
/// them doesn't fit: the rows under it, in the same order, say who they are.
pub fn leg_names(legs: &[Leg], room: f32) -> Option<Vec<String>> {
    let most = (((room - PARTS * (legs.len().max(1) - 1) as f32) / legs.len().max(1) as f32) / LETTER) as usize;
    let fits = |t: &str| t.chars().count() <= most;
    legs.iter()
        .map(|l| {
            let last = l.player_name.as_deref().and_then(|n| n.rsplit(' ').next()).map(str::to_uppercase);
            let total = on_the_total(l).then(|| {
                let under = l.title.to_lowercase().contains("under ") != (l.side == "no");
                if under { "UNDER" } else { "OVER" }.to_string()
            });
            let all = [last, leg_for(l).map(|t| t.abbreviation.to_uppercase()), total];
            // Nothing to call it isn't a name too long.
            if all.iter().all(Option::is_none) { Some(String::new()) } else { all.into_iter().flatten().find(|t| fits(t)) }
        })
        .collect()
}

/// A combo as a bar with a part for each Leg, in its Team's colour and as full as its Odds. One that's settled is whole,
/// green with a tick or red with a cross, so no Team's own green or red can be taken for either. `room` is how wide it
/// is, where its parts are to be named.
pub fn leg_bar(legs: &[Leg], h: f32, room: Option<f32>, k: Sig) -> El {
    let count = |state: &str| legs.iter().filter(|l| l.state() == state).count();
    let said = format!("{} legs: {} won, {} lost, {} to play", legs.len(), count("won"), count("lost"), count("pending"));
    let cell = k.glass.map_or(k.well, |g| g.cell);
    let mut r = row().w_full().min_w(0.0).gap(PARTS);
    for (l, ink) in legs.iter().zip(leg_inks(legs, k)) {
        let part = row().w(0.0).grow(1.0).min_w(0.0).h(h).radius(h / 3.0);
        let settled = |ink: Color, mark| part.clone().fill(ink).center().child(icon(mark, h - 1.0).color(k.bg));
        r = r.child(match l.state() {
            "won" => settled(k.gain, &icons::CHECK),
            "lost" => settled(k.negative, &icons::CROSS),
            "between" => settled(k.muted, &icons::MINUS),
            _ => {
                let share = l.chance.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                let mut p = part.fill(cell).clip_rounded(h / 3.0);
                if share > 0.0 {
                    p = p.child(el().w(0.0).grow(share).h(h).radius(h / 3.0).fill(ink.unwrap_or(k.fg)));
                }
                p.child(el().w(0.0).grow(1.0 - share).h(h))
            }
        });
    }
    let c = col().key("leg-bar").role("img").label(said).w_full().min_w(0.0).gap(5.0).child(r);
    let Some(names) = room.and_then(|w| leg_names(legs, w)).filter(|n| n.iter().any(|t| !t.is_empty())) else { return c };
    let one = |t: String| row().w(0.0).grow(1.0).min_w(0.0).justify_center().child(text(t).font(UNDER).color(k.muted));
    c.child(row().key("leg-names").w_full().min_w(0.0).gap(PARTS).a11y_hidden().children(names.into_iter().map(one)))
}

/// "1 of 2 pts", "Up 4 · by 7+".
pub fn count_words(p: &Progress) -> String {
    let lead = if p.current > 0.0 {
        format!("Up {}", num(p.current))
    } else if p.current < 0.0 {
        format!("Down {}", num(-p.current))
    } else {
        "Tied".into()
    };
    match p.margin {
        Some(true) => format!("{lead} · by {}+", num(p.target)),
        _ => format!("{} of {} {}", num(p.current), num(p.target), p.label),
    }
}

/// A stat's count against its line; "No" shows the room left instead. Settled, only the count.
pub fn progress(p: &Progress, side: &str, settled: bool, thin: bool, k: Sig) -> El {
    let reached = p.current >= p.target;
    let figure = count_words(p);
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
    // One part for each to get, where they can be counted.
    let each = p.margin != Some(true) && p.target.fract() == 0.0 && (2.0..=20.0).contains(&p.target);
    let parts = if each { p.target as usize } else { 20 };
    col().w_full().min_w(0.0).gap(6.0).child(segmented_meter(share, parts, thin, k).label(figure)).child(under)
}

/// The Odds as a line from when they got in, and under it: when that was, and what cashing out would bring.
pub fn odds_meter(p: &Prediction, f: Frame, k: Sig) -> Option<El> {
    let now = p.chance?;
    let ground = k.glass.map_or(k.surface, |g| g.bottom);
    let line = super::line::odds::line(p, [f.width - 34.0, 58.0], ground, live(p), k);
    let mut under = row().w_full().min_w(0.0).gap(8.0).justify_between().flex_wrap();
    if line.is_none() {
        under = under.child(label(format!("Odds {}", pct(now)), k));
    }
    if let Some(e) = p.entry_chance {
        under = under.child(label(format!("Got in at {}", pct(e)), k));
    }
    under = under.child(label(
        match p.price_age(Utc::now()) {
            Some(age) => format!("Worth {} {age}", p.value.map_or("—".into(), money)),
            None => format!("Cash out {}", p.value.map_or("—".into(), money)),
        },
        k,
    ));
    let segments = if f.width < 340.0 { 18 } else { 24 };
    // The line runs to the panel's edges.
    let drawn = match line {
        Some(l) => row().mx(-16.0).child(l),
        None => segmented_meter(now, segments, false, k).label(format!("Odds {}", pct(now))),
    };
    Some(col().w_full().min_w(0.0).gap(6.0).child(drawn).child(under))
}

// ---------------------------------------------------------------- Figures

/// A figure as large as `max`, or as its room allows.
pub fn figure(t: String, max: f32, room: f32) -> El {
    let size = (room / (t.chars().count() as f32 * 0.6)).min(max);
    text(t).font(num_style(size))
}

/// Facts in a row under their labels; one to a line where there's no room for that.
pub fn facts(cells: Vec<(&str, El, Option<El>)>, f: Frame, k: Sig) -> El {
    // A figure that says itself is read with its name, "Cost: $7.50", and the name isn't read alone.
    let cells = cells.into_iter().map(|(name, value, sub)| match value.label_ref().map(|v| format!("{name}: {v}")) {
        Some(said) => (label(name, k).a11y_hidden(), value.label(said), sub),
        None => (label(name, k), value, sub),
    });
    if f.width < 330.0 {
        let mut c = col().w_full().gap(8.0);
        for (name, value, sub) in cells {
            let right = col().items_end().child(value).children(sub);
            c = c.child(row().w_full().gap(8.0).justify_between().child(name).child(right));
        }
        return c;
    }
    let mut r = row().w_full().min_w(0.0).gap(8.0);
    for (name, value, sub) in cells {
        r = r.child(col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(name).child(value).children(sub));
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
    let mut tray = well(row(), k).key(key).role("tablist").label(name).w_full().min_w(0.0).padding(4.0).gap(2.0).radius(24.0);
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
                .radius(20.0)
                .child(text(t.to_uppercase()).font(LABEL_3XS_BOLD.tracking(0.2)).color(segment_ink(on, k)))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    pick(s, v);
                    tx.haptic(rune::Haptic::Selection);
                }),
        );
    }
    tray
}

/// On or off.
pub fn switch(key: impl Into<String>, name: &str, on: bool, flip: impl Fn(&mut State) + 'static, k: Sig) -> El {
    row()
        .key(key.into())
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
        .child(super::alerts::switch_cap(on, k))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            flip(s);
            tx.haptic(rune::Haptic::Selection);
        })
}

/// A key that opens a page outside the app.
pub fn link_key(key: impl Into<String>, name: &str, said: &str, url: String, k: Sig) -> El {
    row().key(key.into()).role("link").label(said.to_string()).focusable(true).h(TOUCH).center_y().on_press(go_to(url)).child(
        key_cap(row().h(36.0).px(12.0).center().radius(20.0), false, k)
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
