//! A Prediction's Legs by their Games: a Game's score once, and under it each Leg as a bar of its own that fills toward its
//! number. A tap on a score opens the Game; one on a Leg opens what more there is of it.

use chrono::Utc;
use rune::tok::TextStyle;
use rune::{Color, El, Tx, col, el, icon, row, text};

use super::kalshi::*;
use super::line::colour::on;
use super::line::stage;
use super::nav::{self, Page};
use super::{Frame, TOUCH, ask, icons, predictions};
use crate::api::GameSummary;
use crate::api::accounts::{Leg, Prediction, Progress};
use crate::app::{Load, State};
use crate::timeline::is_live;
use crate::ui::format::*;
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

const NAME: TextStyle = TextStyle::new(14.0, 600.0).lh(19.0);
const COUNT: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
/// The rail along a bar's foot.
const RAIL: f32 = 3.0;

/// About how wide `t` is in Inter's semibold at 14.
pub fn width_of(t: &str) -> f32 {
    let wide = |c: char| match c {
        ' ' | 'i' | 'l' | 'j' | 'I' | '.' | ',' | ':' | '\'' | '’' | '·' => 3.9,
        'f' | 't' | 'r' | '-' | '(' | ')' => 5.4,
        'm' | 'w' | 'M' | 'W' | '%' => 12.0,
        c if c.is_uppercase() => 9.9,
        _ => 8.4,
    };
    t.chars().map(wide).sum::<f32>() * 0.97
}

// ---------------------------------------------------------------- How one stands

/// What a bar says by its color, which its words say too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    /// On its way to the number.
    Toward,
    /// On its way to a limit it has to stay under.
    Limit,
    Made,
    Missed,
    /// Settled in between.
    Part,
}

/// A bar's colors: its trough, what fills it, the rail over the fill and past it, the outline.
pub struct Bar {
    pub trough: Color,
    pub fill: Color,
    pub rail: Color,
    pub rest: Color,
}

/// `own` is the Leg's Team's colour, for one on its way.
pub fn bar(tone: Tone, own: Option<Color>, k: Sig) -> Bar {
    let trough = if k.dark { k.well } else { k.surface };
    let ink = match tone {
        Tone::Toward => own.unwrap_or(k.fg),
        Tone::Limit => k.warning,
        Tone::Made => k.gain,
        Tone::Missed => k.negative,
        Tone::Part => k.muted,
    };
    // A Team's own colour is its rail's alone: filled with it, a green Team on its way would look like one that's made.
    let wash = if tone == Tone::Toward { k.fg } else { ink };
    Bar { trough, fill: on(trough, wash, if k.dark { 0.17 } else { 0.13 }), rail: ink, rest: k.glass.map_or(k.border, |g| g.cell) }
}

/// Its number is reached and can't be lost by playing on: a count, not a lead.
pub fn reached(l: &Leg) -> bool {
    l.progress.as_ref().is_some_and(|p| p.margin != Some(true) && p.current >= p.target)
}

/// It's there: won, or its number made and only the settling left.
pub fn landed(l: &Leg) -> bool {
    l.state() == "won" || l.pending() && l.side != "no" && reached(l)
}

fn tone(l: &Leg) -> Tone {
    match (l.state(), l.side.as_str()) {
        ("won", _) => Tone::Made,
        ("lost", _) => Tone::Missed,
        ("between", _) => Tone::Part,
        (_, "no") if reached(l) => Tone::Missed,
        (_, "no") => Tone::Limit,
        _ if reached(l) => Tone::Made,
        _ => Tone::Toward,
    }
}

/// How full its bar is; None where nothing's counted.
fn share(l: &Leg, begun: bool) -> Option<f32> {
    let count = l.progress.as_ref().filter(|p| p.margin != Some(true));
    let of = |p: &Progress| (p.current.max(0.0) / p.target.max(1.0)).clamp(0.0, 1.0) as f32;
    match l.state() {
        "won" if l.side != "no" || count.is_none() => Some(1.0),
        "won" | "lost" => Some(count.map_or(1.0, of)),
        "between" => Some(l.chance.unwrap_or(0.0).clamp(0.0, 1.0) as f32),
        _ if begun => count.map(of),
        // Not begun: an empty bar, to be filled.
        _ => (count.is_some() || l.player_id.is_some()).then_some(0.0),
    }
}

/// "8 of 10 pts", "✓ 11 of 10 pts", "241 · under 275 pass yds"; before its Game, only the number.
fn count(l: &Leg, begun: bool) -> Option<String> {
    let Some(p) = &l.progress else {
        // It counts something, and what isn't known.
        return (begun && l.pending() && l.player_id.is_some()).then(|| "No count yet".into());
    };
    if p.margin == Some(true) {
        return Some(if begun { count_words(p) } else { format!("by {}+", num(p.target)) });
    }
    let under = l.side == "no";
    let over = !l.pending() || begun;
    let mark = match (reached(l) && over, under) {
        (true, false) => "✓ ",
        (true, true) => "✕ ",
        _ => "",
    };
    Some(match (over, under) {
        (true, false) => format!("{mark}{}", count_words(p)),
        (true, true) => format!("{mark}{} · under {} {}", num(p.current), num(p.target), p.label),
        (false, false) => format!("{}+ {}", num(p.target), p.label),
        (false, true) => format!("under {} {}", num(p.target), p.label),
    })
}

/// What's left of it: "2 to go", "33 to spare".
fn left(l: &Leg) -> Option<String> {
    let p = l.progress.as_ref().filter(|_| l.pending() && !reached(l))?;
    Some(match l.side.as_str() {
        "no" if p.margin == Some(true) => return None,
        "no" => format!("{} to spare", num(p.target - 1.0 - p.current)),
        _ if p.current >= p.target => return None,
        _ => format!("{} to go", num(p.target - p.current)),
    })
}

/// Whose or what it is: the Player where there's a count beside the name, else its title.
fn name(l: &Leg) -> String {
    match (&l.player_name, &l.progress) {
        (Some(n), Some(_)) => n.clone(),
        _ if l.side == "no" => format!("Not: {}", l.title),
        _ => l.title.clone(),
    }
}

/// "Giannis Antetokounmpo" → "G. Antetokounmpo".
fn short(l: &Leg) -> String {
    let whole = name(l);
    if l.player_name.as_ref() != Some(&whole) {
        return whole;
    }
    match (whole.chars().next(), whole.split_once(' ')) {
        (Some(c), Some((first, rest))) if first.chars().count() > 2 => format!("{c}. {rest}"),
        _ => whole,
    }
}

// ---------------------------------------------------------------- The list

/// Its Legs' places in it, by Game in the order they start; those of no Game last.
pub fn groups(legs: &[Leg]) -> Vec<(Option<&GameSummary>, Vec<usize>)> {
    let mut all: Vec<(Option<&GameSummary>, Vec<usize>)> = vec![];
    for (i, l) in legs.iter().enumerate() {
        let g = l.game.as_ref();
        match all.iter_mut().find(|(x, _)| x.map(|x| &x.id) == g.map(|g| &g.id)) {
            Some((_, of)) => of.push(i),
            None => all.push((g, vec![i])),
        }
    }
    // Stable: at one time, as the combo has them.
    all.sort_by(|a, b| (a.0.is_none(), a.0.map(|g| &g.starts_at)).cmp(&(b.0.is_none(), b.0.map(|g| &g.starts_at))));
    all
}

/// Every combo's Legs in the order its rows have them, by their Games' times, and its title in that order too where it's
/// only their names: so the title, the bar at the top and the rows all go the same way.
pub fn in_order(all: &mut [Prediction]) {
    for p in all.iter_mut().filter(|p| p.legs.len() > 1) {
        let to: Vec<usize> = groups(&p.legs).into_iter().flat_map(|(_, of)| of).collect();
        if to.iter().enumerate().all(|(i, n)| i == *n) {
            continue;
        }
        let names: Vec<&str> = p.title.split(" · ").collect();
        if names.len() == p.legs.len() && names.iter().zip(&p.legs).all(|(n, l)| n.ends_with(&l.title)) {
            p.title = to.iter().map(|i| names[*i]).collect::<Vec<_>>().join(" · ");
        }
        p.legs = to.iter().map(|i| p.legs[*i].clone()).collect();
    }
}

/// What a combo's won Leg is known by, wherever in it a re-read puts it; two that are just alike are told apart by which
/// comes first.
fn won_key(p: &Prediction, i: usize) -> String {
    let of = |l: &Leg| {
        let on = l.event_ticker.as_deref().or(l.game.as_ref().map(|g| g.id.as_str())).unwrap_or_default();
        format!("{on}|{}|{}", l.side, l.title)
    };
    let this = of(&p.legs[i]);
    let nth = p.legs[..i].iter().filter(|l| of(l) == this).count();
    format!("{}|{this}|{nth}", p.id)
}

/// A combo's Leg that's won: only its green bar, until it's opened.
fn folds(p: &Prediction, i: usize) -> bool {
    p.kind == "combo" && p.legs[i].state() == "won"
}

/// Whether a Leg is open, by the Viewer's tap; a single's always is. Those won each open by themselves, one of the rest
/// at a time; and one that wins while it's open shuts.
pub fn is_open(s: &State, p: &Prediction, i: usize) -> bool {
    let look = &s.phone.predictions;
    match p.kind.as_str() {
        _ if folds(p, i) => look.open_won.contains(&won_key(p, i)),
        "combo" => look.open_leg.as_ref().is_some_and(|(id, at)| *id == p.id && *at == i),
        _ => i == 0,
    }
}

/// A tap on a combo's Leg.
pub fn toggle(s: &mut State, id: &str, i: usize) {
    let won = find(s, id).filter(|p| i < p.legs.len() && folds(p, i)).map(|p| won_key(p, i));
    let look = &mut s.phone.predictions;
    if let Some(key) = won {
        if !look.open_won.remove(&key) {
            look.open_won.insert(key);
        }
        return;
    }
    let this = Some((id.to_string(), i));
    look.open_leg = if look.open_leg == this { None } else { this };
}

pub fn list(s: &State, p: &Prediction, f: Frame, k: Sig) -> El {
    let combo = p.kind == "combo";
    let done = p.legs.iter().filter(|l| !l.pending()).count();
    let count = combo.then(|| {
        let old = p.price_age(Utc::now()).filter(|_| p.status == "open").map(|t| format!("Odds {t} · ")).unwrap_or_default();
        label(format!("{old}{done} of {} settled", p.legs.len()), k)
    });
    let head = if combo { format!("{} legs", p.legs.len()) } else { "Market".into() };
    let mut c = col().key("legs").w_full().min_w(0.0).gap(8.0);
    // An old one was kept without them; and one on a Game, with nothing to count, is that Game, under this.
    if p.legs.is_empty() || !combo && p.legs.iter().all(|l| l.progress.is_none() && l.player_id.is_none() && l.game.is_some()) {
        return c;
    }
    c = c.child(section_label(head, None, count, k));
    let room = f.width - 34.0;
    // One arrangement for them all: beside each other where every one fits, else the count under the name.
    let beside = p.legs.iter().all(|l| {
        let begun = l.game.as_ref().and_then(|g| nav::fresh(s, &g.id, Some(g))).is_some_and(super::game::started);
        let said = self::count(l, begun).map_or(0.0, |t| width_of(&t) * 0.93 + 10.0);
        width_of(&short(l)) + said + 66.0 + 12.0 <= room - 12.0 - 24.0
    });
    let mut all = panel(k).key("leg-list").role("list").label(head_words(p));
    // Won Legs' bars one after another are close together, with nothing between them.
    let mut shut_before = false;
    for (n, (g, legs)) in groups(&p.legs).into_iter().enumerate() {
        // A Game's score and line are for the Legs that aren't just a bar.
        let whole: Vec<usize> = legs.iter().copied().filter(|i| !folds(p, *i) || is_open(s, p, *i)).collect();
        let shut = whole.is_empty();
        let close = shut && shut_before;
        shut_before = shut;
        if n > 0 && !close {
            all = all.child(el().w_full().h(1.0).fill(k.border));
        }
        let g = g.map(|g| nav::fresh(s, &g.id, Some(g)).unwrap_or(g));
        let mut group = col().w_full().min_w(0.0);
        // A single's Game is under it, whole.
        group = match g.filter(|_| combo && !shut) {
            Some(g) => {
                let lined = whole.iter().any(|i| p.legs[*i].player_id.is_none());
                group.child(score(s, g, lined, f, k))
            }
            None => group.pt(if close { 0.0 } else { 6.0 }),
        };
        let mut bars = col().w_full().min_w(0.0).px(6.0).pb(6.0).gap(4.0);
        for i in legs {
            bars = bars.child(leg(s, p, i, g, beside, f, k));
        }
        all = all.child(group.child(bars));
    }
    c.child(all)
}

fn head_words(p: &Prediction) -> String {
    if p.kind == "combo" { format!("{} legs, by game", p.legs.len()) } else { "Market".into() }
}

/// A Game's score, once for all the Legs on it, and its line where one of them is on who wins it or by how much.
fn score(s: &State, g: &GameSummary, lined: bool, f: Frame, k: Sig) -> El {
    let live = is_live(g);
    let id = g.id.clone();
    let at = standing(g);
    let said = format!(
        "{} {} at {} {}, {at}. Open the game",
        g.away_team.abbreviation,
        num(g.score.away),
        g.home_team.abbreviation,
        num(g.score.home)
    );
    let said = if super::game::started(g) {
        said
    } else {
        format!("{} at {}, {at}. Open the game", g.away_team.abbreviation, g.home_team.abbreviation)
    };
    let head = row()
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .px(14.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(
            row()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .flex_wrap()
                .child(row().gap(8.0).center_y().child(images::league_logo(g.league, 13.0)).child(predictions::game_line(g, 13.0, k)))
                .child(row().gap(6.0).center_y().children(live.then(|| led_lit(8.0))).child(text(at).font(TEXT_XS_SEMI).color(if live {
                    k.live
                } else {
                    k.muted
                }))),
        )
        .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(k.muted));
    let mut c = col()
        .key(format!("leg-game-{}", g.id))
        .role("button")
        .label(said)
        .focusable(true)
        .press_fill(k.well)
        .w_full()
        .min_w(0.0)
        .child(head)
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx));
    if lined && super::game::started(g) {
        let ground = k.glass.map_or(k.surface, |g| g.bottom);
        c = c.child(row().mt(-6.0).mb(4.0).child(stage::strip(s, "legs", g, [f.width - 34.0, 40.0], ground, k)));
    }
    c
}

/// Where a Game stands: its clock, "Final", or when it starts.
pub fn standing(g: &GameSummary) -> String {
    match g.status.as_str() {
        _ if is_live(g) => g.situation.as_ref().map_or("Live".into(), |x| x.segment_label.clone()),
        "final" => "Final".into(),
        "postponed" => "Postponed".into(),
        _ => start_time(&g.starts_at).unwrap_or_else(|| game_status(g)),
    }
}

/// A bar `w` wide with `body` on it, as full as `share`; without one, only its trough.
pub fn trough(key: &str, w: f32, share: Option<f32>, (tone, own): (Tone, Option<Color>), body: El, k: Sig) -> El {
    let b = bar(tone, own, k);
    let mut c = col().w_full().min_w(0.0).justify_center();
    if let Some(share) = share {
        let foot = |ink| el().w_full().h(RAIL).fill(ink);
        let full =
            |ink: Color, rail: Color| col().absolute(0.0, 0.0).w(w).h_full().fill(ink).child(el().h(0.0).grow(1.0)).child(foot(rail));
        c = c
            .child(full(b.trough, b.rest).a11y_hidden())
            .child(full(b.fill, b.rail).key("fill").a11y_hidden().live_offset(stage::fill(key, w, share)));
    }
    c.child(body)
}

/// Its outline.
pub fn outline(e: El, k: Sig) -> El {
    e.w_full().min_w(0.0).radius(10.0).clip_rounded(10.0).fill(bar(Tone::Toward, None, k).trough).border(1.0, k.border)
}

fn leg(s: &State, p: &Prediction, i: usize, g: Option<&GameSummary>, beside: bool, f: Frame, k: Sig) -> El {
    let l = &p.legs[i];
    let combo = p.kind == "combo";
    let begun = g.is_some_and(super::game::started);
    let open = is_open(s, p, i);
    // One that's won says that there's more of it.
    let folds = folds(p, i);
    let w = f.width - 32.0 - 12.0;
    let lost = l.state() == "lost";
    let stale = p.price_age(Utc::now()).is_some();
    let count = count(l, begun);
    // As its part of the bar at the top has it.
    let own = leg_inks(&p.legs, k)[i];

    let end = |t: String, ink| text(t).font(TextStyle::new(15.0, 700.0).lh(19.0).features("\"tnum\"")).color(ink).shrink_by(0.0);
    // How it came out, or its Odds; a single's are at the top already.
    let (now, now_said) = match (l.state(), l.chance) {
        ("won", _) => (Some(end("✓ Won".into(), k.fg)), "won".to_string()),
        ("lost", _) => (Some(end("✕ Lost".into(), k.fg)), "lost".into()),
        ("between", c) => (
            Some(end(c.map_or("—".into(), pct), k.fg)),
            c.map_or("settled in between".into(), |c| format!("settled in between, at {}", pct(c))),
        ),
        (_, Some(c)) if combo => (Some(end(pct(c), if stale { k.muted } else { k.fg })), format!("odds {}", pct(c))),
        _ => (None, String::new()),
    };
    let under = if l.state() == "between" { Some("Settled in between".to_string()) } else { count.clone() };

    let whole = name(l);
    let words = if beside {
        let taken = under.as_ref().map_or(0.0, |t| width_of(t) * 0.93 + 10.0) + 66.0 + 12.0 + if folds { 18.0 } else { 0.0 };
        if width_of(&whole) + taken <= w - 24.0 { whole.clone() } else { short(l) }
    } else {
        whole.clone()
    };
    let len = words.len();
    let mut called = wrapping(words).font(NAME).color(if lost { k.muted } else { k.fg });
    if lost {
        called = called.strikes([(0, len, None)]);
    }
    let mut lead = row().w(0.0).grow(1.0).min_w(0.0).gap(8.0);
    // Each Leg's own Team, unless the whole screen is one Team's.
    if !matches!(teams(&p.legs), Some((_, None)))
        && let Some(ink) = own
    {
        lead = lead.child(pip(ink));
    }
    let said = |t: &String| wrapping(t.clone()).font(COUNT.features("\"tnum\"")).color(k.fg);
    let mut line = row().w_full().min_w(0.0).gap(10.0).center_y().px(11.0).pt(7.0).pb(7.0 + RAIL).min_h(TOUCH);
    line = if beside && l.state() != "between" {
        line.child(lead.child(called.w(0.0).grow(1.0))).children(under.as_ref().map(|t| said(t).shrink_by(0.0)))
    } else {
        line.child(lead.child(col().w(0.0).grow(1.0).min_w(0.0).gap(1.0).child(called).children(under.as_ref().map(said))))
    };
    line = line.children(now.map(|e| {
        let more = folds.then(|| icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 12.0).color(k.muted).a11y_hidden());
        row().min_w(40.0).gap(6.0).center_y().justify_end().shrink_by(0.0).child(e).children(more)
    }));

    let left = left(l);
    let title = format!("{}{}", if l.side == "no" { "Not: " } else { "" }, l.title);
    let spoken: Vec<String> =
        [Some(title.clone()), count.map(|t| t.replace("✓ ", "made, ").replace("✕ ", "over, ")), left.clone(), Some(now_said)]
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
    let mut head = trough(&format!("{}-{i}", p.id), w, share(l, begun), (tone(l), own), line, k)
        .key(format!("leg-open-{i}"))
        .role("group")
        .label(spoken.join(", "));
    if combo {
        let id = p.id.clone();
        head = head.role("button").expanded(open).focusable(true).on_press(move |s: &mut State, tx: &mut Tx| {
            toggle(s, &id, i);
            tx.haptic(rune::Haptic::Selection);
        });
    }
    let c = outline(col(), k).key(format!("leg-{i}")).drawn_rect_into(&stage::spot(&format!("leg-{i}"))).child(head);
    if open { c.child(more(s, p, i, title, left, k)) } else { c }
}

/// What more there is of a Leg: its title whole, what's left, its Player's line in the box score, and the ways on.
fn more(s: &State, p: &Prediction, i: usize, title: String, left: Option<String>, k: Sig) -> El {
    let l = &p.legs[i];
    let combo = p.kind == "combo";
    let mut c = col().key(format!("leg-more-{i}")).w_full().min_w(0.0).px(11.0).pt(8.0).pb(8.0).gap(4.0);
    if combo && title != name(l) {
        c = c.child(wrapping(title).font(TEXT_SM).color(k.fg));
    }
    c = c.children(left.map(|t| wrapping(t).font(TEXT_SM_SEMI).color(k.fg)));
    let d = l.game.as_ref().and_then(|g| s.phone.predictions.games.get(&g.id)).and_then(Load::ready);
    if combo && let (Some(id), Some(b)) = (&l.player_id, d.and_then(|d| d.box_score.as_ref())) {
        for (_, line) in super::prediction::player_lines(b, id) {
            c = c.child(wrapping(line).font(TEXT_XS).color(k.muted));
        }
    }
    let mut ways = row().w_full().min_w(0.0).gap(8.0).flex_wrap();
    let mut any = false;
    if let Some(id) = l.player_id.clone() {
        any = true;
        let who = l.player_name.clone().unwrap_or_else(|| "Player".into());
        ways = ways.child(
            nav::small_key("leg-player", "Player ›", k)
                .key(format!("leg-player-{i}"))
                .label(who)
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx)),
        );
    }
    // A single's is the key at the top.
    if let Some(url) = ask::leg(s, &p.id, l.event_ticker.as_ref()).filter(|_| combo) {
        any = true;
        ways = ways.child(link_key(format!("leg-kalshi-{i}"), "Kalshi", &format!("Open {} in Kalshi", l.title), url.clone(), k));
    }
    if any { c.child(ways) } else { c }
}

/// The demo's combo with Legs of every kind and state, to look at.
#[cfg(debug_assertions)]
pub fn scene(s: &mut State, what: &str) {
    let games = s.tl.games.clone();
    let Load::Ready((all, _)) = &mut s.preds else { return };
    let Some(p) = all.predictions.iter_mut().find(|p| p.id == "pr_3") else { return };
    if let Some(many) = what.strip_prefix("teams") {
        winners(p, many);
        return in_order(&mut all.predictions);
    }
    // `won`: four to win, two of them over and won. `won-shared`: and more on one of those Games.
    if what.starts_with("won") {
        let mut legs = vec![];
        for (i, game) in ["gm_bos_nyk", "gm_tor_mtl", "gm_kc_buf", "gm_phi_dal"].into_iter().enumerate() {
            let Some(g) = s.tl.games.get_mut(game) else { return };
            g.starts_at = format!("2026-12-31T00:{:02}:00Z", i * 10);
            let mut l = p.legs[0].clone();
            let won = i % 3 == 0;
            if won {
                (g.status, g.situation) = ("final".into(), None);
            }
            (l.title, l.team_id) = (format!("{} wins", g.home_team.abbreviation), Some(g.home_team.id.clone()));
            (l.status, l.chance) = if won { ("won".into(), None) } else { ("pending".into(), Some(0.6)) };
            l.game = Some(g.clone());
            legs.push(l);
        }
        if what == "won-shared" {
            let mut l = legs[0].clone();
            (l.title, l.team_id, l.status, l.chance) = ("Over 224.5 points".into(), None, "pending".into(), Some(0.4));
            legs.insert(1, l);
        }
        p.title = legs.iter().map(|l| l.title.as_str()).collect::<Vec<_>>().join(" · ");
        p.legs = legs;
        return in_order(&mut all.predictions);
    }
    let props = what == "props";
    let whole = p.legs[0].clone();
    type Count = Option<(f64, f64, &'static str)>;
    let mut put = |game: &str, who: Option<&str>, title: &str, side: &str, status: &str, chance: f64, count: Count| {
        let mut l = whole.clone();
        l.game = games.get(game).cloned();
        l.team_id = l.game.as_ref().map(|g| if p.legs.len() % 2 == 0 { g.home_team.id.clone() } else { g.away_team.id.clone() });
        l.player_id = who.map(|_| "pl_matthews".into());
        l.player_name = who.map(Into::into);
        (l.title, l.side, l.status, l.chance) = (title.into(), side.into(), status.into(), Some(chance));
        l.progress = count.map(|(current, target, label)| Progress { current, target, label: label.into(), margin: None });
        if status == "between" {
            (l.status, l.settled) = ("pending".into(), Some("between".into()));
        }
        p.legs.push(l);
    };
    put("gm_bos_nyk", Some("Jayson Tatum"), "Jayson Tatum: 25+ points", "yes", "pending", 0.94, Some((21.0, 25.0, "pts")));
    put("gm_bos_nyk", Some("Karl-Anthony Towns"), "Karl-Anthony Towns: 10+ rebounds", "yes", "pending", 0.99, Some((11.0, 10.0, "reb")));
    put("gm_bos_nyk", Some("Jalen Brunson"), "Jalen Brunson: 8+ assists", "yes", "pending", 0.12, Some((0.0, 8.0, "ast")));
    put("gm_bos_nyk", None, "Over 224.5 points", "yes", "pending", 0.41, Some((204.0, 225.0, "pts")));
    put("gm_phi_dal", Some("Jalen Hurts"), "Jalen Hurts: 275+ passing yards", "no", "pending", 0.58, Some((241.0, 275.0, "pass yds")));
    put("gm_phi_dal", Some("Saquon Barkley"), "Saquon Barkley: 60+ rushing yards", "no", "pending", 0.02, Some((64.0, 60.0, "rush yds")));
    put("gm_phi_dal", Some("CeeDee Lamb"), "CeeDee Lamb: 5+ receptions", "yes", "pending", 0.5, None);
    put("gm_tor_mtl", Some("Auston Matthews"), "Auston Matthews: 2+ points", "yes", "lost", 0.0, Some((1.0, 2.0, "pts")));
    put("gm_tor_mtl", Some("Cole Caufield"), "Cole Caufield: 1+ goals", "yes", "between", 0.73, Some((0.0, 1.0, "goals")));
    if props {
        p.legs.retain(|l| l.progress.is_some() && l.side == "yes" && l.player_id.is_some());
    }
    in_order(&mut all.predictions);
}

/// A combo of made-up Teams to win: `teams4`, `teams7`, `teams10`, or `teams5-settled`, some of it over.
#[cfg(debug_assertions)]
fn winners(p: &mut Prediction, many: &str) {
    // Name, letters, its two colours, its Odds, and how far down the night its Game is.
    const ALL: [(&str, &str, &str, &str, f64, u32); 10] = [
        ("Harbor City", "HAR", "#1d428a", "#c8102e", 0.81, 0),
        ("Milltown", "MIL", "#006bb6", "#f58426", 0.68, 2),
        ("Pinecrest", "PIN", "#1d1160", "#e56020", 0.59, 3),
        ("Redfield", "RED", "#ce1141", "#000000", 0.72, 1),
        ("Greenvale", "GRN", "#007a33", "#ba9653", 0.64, 4),
        ("Gold Coast", "GLD", "#fdb927", "#552583", 0.55, 5),
        ("Slate Valley", "SLA", "#000000", "#c4ced4", 0.47, 6),
        ("Tidewater", "TIDE", "#00788c", "#1d1160", 0.77, 7),
        ("Rosewood", "ROS", "#98002e", "#f9a01b", 0.36, 8),
        ("Bluewater", "BLU", "#0c2340", "#236192", 0.90, 9),
    ];
    let whole = p.legs[0].clone();
    let n: usize = many.trim_end_matches("-settled").parse().unwrap_or(4);
    p.legs.clear();
    for (i, (name, short, one, two, chance, at)) in ALL.iter().take(n).enumerate() {
        let mut l = whole.clone();
        let Some(g) = &mut l.game else { return };
        (g.id, g.status, g.situation) = (format!("gm_{i}"), "scheduled".into(), None);
        g.starts_at = format!("2026-12-31T{:02}:{:02}:00Z", at / 2, at % 2 * 30);
        let t = &mut g.home_team;
        (t.id, t.abbreviation, t.logo_url) = (format!("tm_{i}"), (*short).into(), None);
        t.colors = Some(crate::api::Colors { primary: (*one).into(), secondary: (*two).into() });
        (l.team_id, l.title, l.chance) = (Some(t.id.clone()), format!("{name} wins"), Some(*chance));
        if many.ends_with("settled") && [0, 3].contains(&i) {
            (l.status, l.chance) = (if i == 3 { "lost" } else { "won" }.into(), None);
        }
        p.legs.push(l);
    }
    p.title = p.legs.iter().map(|l| l.title.as_str()).collect::<Vec<_>>().join(" · ");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(side: &str, status: &str, progress: Option<(f64, f64)>) -> Leg {
        serde_json::from_value(serde_json::json!({
            "title": "Matas Buzelis: 10+ points", "side": side, "chance": 0.5, "status": status, "game": null,
            "playerId": "p", "playerName": "Matas Buzelis",
            "progress": progress.map(|(c, t)| serde_json::json!({ "current": c, "target": t, "label": "pts" })),
        }))
        .unwrap()
    }

    /// Every word on a bar reads on its fill and past it, and the fill shows against the trough by its rail.
    #[test]
    fn words_read_on_and_off_the_fill() {
        for dark in [true, false] {
            let k = crate::phone::look::sig(dark);
            for t in [Tone::Toward, Tone::Limit, Tone::Made, Tone::Missed, Tone::Part] {
                let b = bar(t, None, k);
                for ground in [b.trough, b.fill] {
                    for ink in [k.fg, k.muted] {
                        assert!(contrast(ink, ground) >= READABLE, "{t:?}, dark {dark}: {}", contrast(ink, ground));
                    }
                }
                assert!(contrast(b.rail, b.rest) >= 3.0, "{t:?}, dark {dark}: the rail, {}", contrast(b.rail, b.rest));
            }
        }
    }

    /// Every Team in every League, light and dark: the words read on its fill, and its part of a bar shows beside the rest
    /// of it.
    #[test]
    fn a_teams_colour_reads() {
        let table = regex_lite::Regex::new(r"'(\w+):([^']+)': \['(#\w{6})', '(#\w{6})'\]").unwrap();
        let src = include_str!("../../../src/lib/brand/teamColors.ts");
        let mut n = 0;
        for c in table.captures_iter(src) {
            n += 1;
            let colors = crate::api::Colors { primary: c[3].into(), secondary: c[4].into() };
            for dark in [true, false] {
                let k = crate::phone::look::sig(dark);
                let ink = crate::phone::line::colour::team(&colors, dark).hi;
                let b = bar(Tone::Toward, Some(ink), k);
                for word in [k.fg, k.muted] {
                    assert!(contrast(word, b.fill) >= READABLE, "{} dark {dark}: words, {}", &c[2], contrast(word, b.fill));
                }
                assert!(contrast(ink, b.rest) >= 3.0, "{} dark {dark}: the bar, {}", &c[2], contrast(ink, b.rest));
            }
        }
        assert!(n > 200);
        for dark in [true, false] {
            let k = crate::phone::look::sig(dark);
            for ground in [k.gain, k.negative, k.muted] {
                assert!(contrast(k.bg, ground) >= 3.0, "dark {dark}: a settled part's mark, {}", contrast(k.bg, ground));
            }
        }
    }

    fn on_game(title: &str, side: &str, game: &str, at: &str, team: &str) -> Leg {
        let mut l = leg(side, "pending", None);
        let g = crate::demo::game_for_tests(game, at);
        (l.title, l.player_id, l.player_name) = (title.into(), None, None);
        l.team_id = Some(if team == "home" { g.home_team.id.clone() } else { g.away_team.id.clone() });
        l.game = Some(g);
        l
    }

    #[test]
    fn title_bar_and_rows_go_the_same_way() {
        let (_, mut p) =
            (0, crate::demo::predictions().unwrap().0.predictions.into_iter().find(|p| p.kind == "combo" && !p.legs.is_empty()).unwrap());
        p.legs = vec![
            on_game("A wins", "yes", "g1", "2026-12-31T00:00:00Z", "home"),
            on_game("B wins", "yes", "g2", "2026-12-31T02:00:00Z", "home"),
            on_game("C wins", "no", "g3", "2026-12-31T00:30:00Z", "home"),
        ];
        p.title = "A wins · B wins · Not: C wins".into();
        let mut all = vec![p];
        in_order(&mut all);
        assert_eq!(all[0].title, "A wins · Not: C wins · B wins");
        assert_eq!(all[0].legs.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), ["A wins", "C wins", "B wins"]);
        // Its rows are in that order already, and a name of its own is left alone.
        assert_eq!(groups(&all[0].legs).into_iter().flat_map(|g| g.1).collect::<Vec<_>>(), [0, 1, 2]);
        all[0].title = "My four".into();
        all[0].legs.swap(0, 2);
        in_order(&mut all);
        assert_eq!((all[0].title.as_str(), all[0].legs[0].title.as_str()), ("My four", "A wins"));
    }

    #[test]
    fn the_demos_combo_is_in_its_teams_colours() {
        let all = crate::demo::predictions().unwrap().0.predictions;
        let p = all.iter().find(|p| p.id == "pr_3").unwrap();
        assert!(leg_inks(&p.legs, crate::phone::look::sig(true)).iter().all(Option::is_some));
    }

    #[test]
    fn a_pick_against_a_team_is_for_the_other_and_a_total_is_nobodys() {
        let yes = on_game("A wins", "yes", "g1", "2026-12-31T00:00:00Z", "home");
        let no = on_game("A wins", "no", "g1", "2026-12-31T00:00:00Z", "home");
        let g = yes.game.clone().unwrap();
        assert_eq!(
            (leg_for(&yes).unwrap().id.as_str(), leg_for(&no).unwrap().id.as_str()),
            (g.home_team.id.as_str(), g.away_team.id.as_str())
        );
        let over = on_game("Full Game: Over 5.5 goals scored", "yes", "g1", "2026-12-31T00:00:00Z", "home");
        assert!(leg_for(&over).is_none() && leg_inks(std::slice::from_ref(&over), crate::phone::look::sig(true)) == [None]);
        assert_eq!(leg_names(&[over], 200.0), Some(vec!["OVER".into()]));
        // Ten of them on a narrow card: the rows say it.
        assert_eq!(leg_names(&vec![yes; 10], 180.0), None);
    }

    #[test]
    fn a_leg_says_how_it_stands() {
        let of = |l: &Leg, begun| (count(l, begun).unwrap_or_default(), share(l, begun), tone(l), landed(l));
        assert_eq!(of(&leg("yes", "pending", Some((8.0, 10.0))), true), ("8 of 10 pts".into(), Some(0.8), Tone::Toward, false));
        assert_eq!(of(&leg("yes", "pending", Some((0.0, 25.0))), true), ("0 of 25 pts".into(), Some(0.0), Tone::Toward, false));
        assert_eq!(of(&leg("yes", "pending", Some((0.0, 25.0))), false), ("25+ pts".into(), Some(0.0), Tone::Toward, false));
        assert_eq!(of(&leg("yes", "pending", Some((11.0, 10.0))), true), ("✓ 11 of 10 pts".into(), Some(1.0), Tone::Made, true));
        assert_eq!(of(&leg("yes", "lost", Some((6.0, 10.0))), true), ("6 of 10 pts".into(), Some(0.6), Tone::Missed, false));
        // Under: filling up is no good news, and over it is lost.
        assert_eq!(of(&leg("no", "pending", Some((8.0, 10.0))), true), ("8 · under 10 pts".into(), Some(0.8), Tone::Limit, false));
        assert_eq!(of(&leg("no", "pending", Some((12.0, 10.0))), true), ("✕ 12 · under 10 pts".into(), Some(1.0), Tone::Missed, false));
        assert_eq!(of(&leg("no", "won", Some((8.0, 10.0))), true), ("8 · under 10 pts".into(), Some(0.8), Tone::Made, true));
        assert_eq!(of(&leg("yes", "pending", None), true), ("No count yet".into(), None, Tone::Toward, false));
        assert_eq!(left(&leg("no", "pending", Some((8.0, 10.0)))).as_deref(), Some("1 to spare"));
        // A lead can be lost again.
        let mut spread = leg("yes", "pending", Some((9.0, 7.0)));
        spread.progress.as_mut().unwrap().margin = Some(true);
        assert_eq!(of(&spread, true), ("Up 9 · by 7+".into(), None, Tone::Toward, false));
        assert_eq!(short(&leg("yes", "pending", Some((8.0, 10.0)))), "M. Buzelis");
    }
}
