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

pub fn bar(tone: Tone, k: Sig) -> Bar {
    let trough = if k.dark { k.well } else { k.surface };
    let ink = match tone {
        Tone::Toward => k.fg,
        Tone::Limit => k.warning,
        Tone::Made => k.gain,
        Tone::Missed => k.negative,
        Tone::Part => k.muted,
    };
    Bar { trough, fill: on(trough, ink, if k.dark { 0.17 } else { 0.13 }), rail: ink, rest: k.glass.map_or(k.border, |g| g.cell) }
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

/// The Leg that's open, by the Viewer's tap; a single's always is.
pub fn open_leg(s: &State, p: &Prediction) -> Option<usize> {
    if p.kind != "combo" {
        return Some(0);
    }
    s.phone.predictions.open_leg.as_ref().filter(|(id, _)| *id == p.id).map(|(_, i)| *i)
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
    for (n, (g, legs)) in groups(&p.legs).into_iter().enumerate() {
        if n > 0 {
            all = all.child(el().w_full().h(1.0).fill(k.border));
        }
        let g = g.map(|g| nav::fresh(s, &g.id, Some(g)).unwrap_or(g));
        let mut group = col().w_full().min_w(0.0);
        // A single's Game is under it, whole.
        group = match g.filter(|_| combo) {
            Some(g) => {
                let lined = legs.iter().any(|i| p.legs[*i].player_id.is_none());
                group.child(score(s, g, lined, f, k))
            }
            None => group.pt(6.0),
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
pub fn trough(key: &str, w: f32, share: Option<f32>, tone: Tone, body: El, k: Sig) -> El {
    let b = bar(tone, k);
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
    e.w_full().min_w(0.0).radius(10.0).clip_rounded(10.0).fill(bar(Tone::Toward, k).trough).border(1.0, k.border)
}

fn leg(s: &State, p: &Prediction, i: usize, g: Option<&GameSummary>, beside: bool, f: Frame, k: Sig) -> El {
    let l = &p.legs[i];
    let combo = p.kind == "combo";
    let begun = g.is_some_and(super::game::started);
    let open = open_leg(s, p) == Some(i);
    let w = f.width - 32.0 - 12.0;
    let lost = l.state() == "lost";
    let stale = p.price_age(Utc::now()).is_some();
    let count = count(l, begun);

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
        let taken = under.as_ref().map_or(0.0, |t| width_of(t) * 0.93 + 10.0) + 66.0 + 12.0;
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
        && let Some(t) = leg_team(l)
    {
        lead = lead.child(pip(t, k));
    }
    let said = |t: &String| wrapping(t.clone()).font(COUNT.features("\"tnum\"")).color(k.fg);
    let mut line = row().w_full().min_w(0.0).gap(10.0).center_y().px(11.0).pt(7.0).pb(7.0 + RAIL).min_h(TOUCH);
    line = if beside && l.state() != "between" {
        line.child(lead.child(called.w(0.0).grow(1.0))).children(under.as_ref().map(|t| said(t).shrink_by(0.0)))
    } else {
        line.child(lead.child(col().w(0.0).grow(1.0).min_w(0.0).gap(1.0).child(called).children(under.as_ref().map(said))))
    };
    line = line.children(now.map(|e| row().min_w(40.0).justify_end().shrink_by(0.0).child(e)));

    let left = left(l);
    let title = format!("{}{}", if l.side == "no" { "Not: " } else { "" }, l.title);
    let spoken: Vec<String> =
        [Some(title.clone()), count.map(|t| t.replace("✓ ", "made, ").replace("✕ ", "over, ")), left.clone(), Some(now_said)]
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
    let mut head = trough(&format!("{}-{i}", p.id), w, share(l, begun), tone(l), line, k)
        .key(format!("leg-open-{i}"))
        .role("group")
        .label(spoken.join(", "));
    if combo {
        let id = p.id.clone();
        head = head.role("button").expanded(open).focusable(true).on_press(move |s: &mut State, tx: &mut Tx| {
            let this = Some((id.clone(), i));
            s.phone.predictions.open_leg = if s.phone.predictions.open_leg == this { None } else { this };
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
pub fn scene(s: &mut State, props: bool) {
    let games = s.tl.games.clone();
    let Load::Ready((all, _)) = &mut s.preds else { return };
    let Some(p) = all.predictions.iter_mut().find(|p| p.id == "pr_3") else { return };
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
                let b = bar(t, k);
                for ground in [b.trough, b.fill] {
                    for ink in [k.fg, k.muted] {
                        assert!(contrast(ink, ground) >= READABLE, "{t:?}, dark {dark}: {}", contrast(ink, ground));
                    }
                }
                assert!(contrast(b.rail, b.rest) >= 3.0, "{t:?}, dark {dark}: the rail, {}", contrast(b.rail, b.rest));
            }
        }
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
