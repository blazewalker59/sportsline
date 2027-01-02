//! A league's Matchup tab (fantasy/MatchupSheet.tsx): the score, then a category Matchup's days and
//! categories or a points Matchup's race, and both Lineups with each Player's Game. The Viewer's own,
//! or another of the league's in its place. Drawn from the Mac's parts.

use rune::tok::TextStyle;
use rune::{Color, Drag, El, Live, Phase, Spring, Tx, col, el, row, text};

use super::nav::{self, Page};
use super::{Frame, TOUCH, fantasy};
use crate::api::accounts::{FantasyLeague, LineupPlayer, Matchup, MatchupSide};
use crate::app::fantasy_extras::LeagueExtras;
use crate::app::{Load, State};
use crate::ui::ahead;
use crate::ui::fantasy_extras as fx;
use crate::ui::matchup::{
    Rows, box_score, category_bars, day_nav, lineup_rows, playing_on, score_text, sports_today, starters_in_play, starters_with, tally,
    versus,
};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The Matchup in view: the Viewer's own, or the other one opened in its place once it's read.
fn in_view<'a>(s: &'a State, id: &str, own: &'a Matchup) -> (Option<&'a Matchup>, bool) {
    match s.fx.leagues.get(id).and_then(|e| e.other.as_ref()) {
        None => (Some(own), true),
        Some((_, load)) => (load.ready(), false),
    }
}

pub fn colors(m: &Matchup, own: bool, k: Sig) -> (Color, Color) {
    matchup_colors(m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id), own, k)
}

/// What stays under the tabs once the score's card has scrolled away: the score, and from another's
/// the way back to the Viewer's own.
pub fn pinned(s: &State, id: &str, own_m: &Matchup, gone: bool, f: Frame) -> Option<El> {
    let k = f.k;
    let (m, own) = in_view(s, id, own_m);
    let m = m.filter(|_| gone)?;
    if own {
        return Some(score_line(s, id, m, f));
    }
    Some(
        row()
            .w_full()
            .h(TOUCH)
            .px(16.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .child(back_to_own("own-matchup-pinned", id, k))
            .child(scored(s, id, m, k).items_end().key("score-line")),
    )
}

fn back_to_own(key: &'static str, id: &str, k: Sig) -> El {
    let id = id.to_string();
    nav::small_key(key, "‹ Your Matchup", k).on_press(move |s: &mut State, tx: &mut Tx| super::league::show_own(s, &id, tx))
}

/// "101.3 – 105.3", who's ahead in bold.
fn figures(m: &Matchup, k: Sig) -> El {
    let theirs = m.opponent.as_ref().map(|o| o.score);
    let figure = |v: f64, ahead: bool| {
        text(score_text(m, v))
            .font(TextStyle::new(15.0, if ahead { 700.0 } else { 500.0 }).features("\"tnum\""))
            .color(if ahead { k.fg } else { k.muted })
            .shrink_by(0.0)
    };
    let mut r = row().gap(6.0).center_y().shrink_by(0.0).child(figure(m.mine.score, theirs.is_none_or(|t| m.mine.score > t)));
    if let Some(t) = theirs {
        r = r.child(text("–").font(TEXT_XS).color(k.muted)).child(figure(t, t > m.mine.score));
    }
    r
}

/// The day under it, in a league that goes by the day: "TOMORROW · 8 V 6".
fn day_line(s: &State, id: &str, m: &Matchup) -> Option<String> {
    m.categories.as_ref()?;
    let e = s.fx.leagues.get(id);
    if e.is_some_and(|e| e.summary) {
        return Some("Summary".into());
    }
    let day = e.and_then(|e| e.day).or(m.scoring_period)?;
    let name = ahead::name_of(s, id, m, day);
    Some(playing_on(s, id, m, day).map_or(name.clone(), |n| format!("{name} · {}", versus(n))))
}

fn scored(s: &State, id: &str, m: &Matchup, k: Sig) -> El {
    let day = day_line(s, id, m).map(|d| text(d.to_uppercase()).key("score-day").font(LABEL_3XS).color(k.muted).shrink_by(0.0));
    col().shrink_by(0.0).gap(1.0).child(figures(m, k)).children(day)
}

/// The Viewer's Matchup in one line: a tap goes back up to it.
fn score_line(s: &State, id: &str, m: &Matchup, f: Frame) -> El {
    let k = f.k;
    let name = |t: &str| text(t.to_string()).font(TEXT_XS_SEMI).color(k.fg).truncate().shrink().min_w(0.0);
    let mut mine = row().w(0.0).grow(1.0).min_w(0.0).gap(6.0).center_y();
    if starters_in_play(s, m).0 > 0 {
        mine = mine.child(led_lit(6.0).role("img").label("Starters in play"));
    }
    let said = match &m.opponent {
        Some(o) => format!("{} {}, {} {}", m.mine.name, score_text(m, m.mine.score), o.name, score_text(m, o.score)),
        None => format!("{} {}, bye week", m.mine.name, score_text(m, m.mine.score)),
    };
    let said = day_line(s, id, m).map_or(said.clone(), |d| format!("{said}. {d}"));
    let other = m.opponent.as_ref().map_or("Bye", |o| &o.name);
    let (row_id, id) = (id, id.to_string());
    row()
        .key("score-line")
        .role("button")
        .label(said)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .h(TOUCH)
        .px(16.0)
        .gap(10.0)
        .center_y()
        .child(mine.child(name(&m.mine.name)))
        .child(scored(s, row_id, m, k).items_center())
        .child(row().w(0.0).grow(1.0).min_w(0.0).justify_end().child(name(other)))
        .on_press(move |s: &mut State, tx: &mut Tx| super::league::select(s, &id, super::league::Tab::Matchup, tx))
}

// ---------------------------------------------------------------- From one to the next

/// Between two Matchups, the width of the screen's margins.
const GAP: f32 = 32.0;
/// As quick as a screen being pushed, and never past where it's going.
const TURN: Spring = Spring::new(0.34, 0.0);
/// Long enough for the last of it to have come to rest.
const SETTLED: f64 = 0.55;

thread_local! {
    /// How far the row of Matchups has been moved along, to the one in view and with the finger.
    static ALONG: Live<[f32; 2]> = Live::new([0.0, 0.0]);
}

fn along(x: f32) -> [f32; 2] {
    [x, 0.0]
}

/// The Matchups either side are drawn only while they can be seen: under a finger, or coming to rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Turning {
    #[default]
    No,
    Finger,
    Until(f64),
}

/// Laps with a name of their own: enough that no two of the same Matchup, side by side, share one.
const LAPS: i64 = 4;

/// The league's Matchups go round: after the last is the first. Each has its place in an endless
/// row, so going past the last is going on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ring {
    /// How many times it's been round.
    lap: i64,
    /// The one in view when a finger first came down, which the others are placed around until it's all at
    /// rest: nothing is laid out afresh as it's let go, and no place is far enough along to be inexact.
    from: i64,
    /// Where a finger found the one in view, still on its way.
    grab: f32,
    /// Let go: from where, how fast and when.
    thrown: (f32, f32, f64),
}

impl Ring {
    fn along(&self, slot: i64) -> f32 {
        (slot - self.from) as f32
    }
}

fn place(s: &State, id: &str) -> (Vec<Option<i64>>, usize) {
    let all = s.matchups_of(id);
    let now = s.fx.leagues.get(id).and_then(|e| e.other_team());
    let at = all.iter().position(|t| *t == now).unwrap_or(0);
    (all, at)
}

/// The one in the `slot`th place of the row, of `n`: which it is, and the lap it's in.
fn round(slot: i64, n: usize) -> (usize, i64) {
    let n = n.max(1) as i64;
    (slot.rem_euclid(n) as usize, slot.div_euclid(n))
}

fn ring<'a>(s: &'a mut State, id: &str) -> &'a mut Ring {
    &mut s.phone.fantasy.leagues.entry(id.to_string()).or_default().ring
}

fn turning<'a>(s: &'a mut State, id: &str) -> &'a mut Turning {
    &mut s.phone.fantasy.leagues.entry(id.to_string()).or_default().turning
}

/// Come to rest: the ones beside it are put away. Whether that changed what's drawn.
pub fn poll(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    let Turning::Until(due) = *turning(s, id) else { return false };
    if tx.clock() < due {
        tx.wake_at(due);
        return false;
    }
    *turning(s, id) = Turning::No;
    // What was scrolled meanwhile: a score that's moving sideways can't tell.
    let down = super::league::down(id, super::league::Tab::Matchup);
    let look = s.phone.fantasy.leagues.entry(id.to_string()).or_default();
    if !(40.0..220.0).contains(&down) {
        look.score_gone = down >= 220.0;
    }
    true
}

/// Another takes its place at once, whatever was moving.
pub fn still(s: &mut State, id: &str) {
    *turning(s, id) = Turning::No;
}

/// The next or the one before, without a finger (VoiceOver's actions).
pub fn turn(s: &mut State, id: &str, by: i64, tx: &mut Tx) {
    let (all, at) = place(s, id);
    if all.len() < 2 {
        return;
    }
    still(s, id);
    s.turn_to(id, all[round(at as i64 + by, all.len()).0]);
    if let Some(m) = fx::matchup_in_view(s, id) {
        let said = format!("{} against {}", m.mine.name, m.opponent.as_ref().map_or("nobody", |o| o.name.as_str()));
        tx.announce(said, rune::LiveRegion::Polite);
    }
}

fn dragged(s: &mut State, id: &str, step: f32, still: bool, d: &mut Drag, tx: &mut Tx) {
    let (all, at) = place(s, id);
    let mut ring_ = *ring(s, id);
    let slot = ring_.lap * all.len() as i64 + at as i64;
    if d.phase == Phase::Down && *turning(s, id) == Turning::No {
        ring_.from = slot;
        ring(s, id).from = slot;
    }
    let home = -ring_.along(slot) * step;
    match d.phase {
        Phase::Down => {
            // One still on its way is taken hold of where it is.
            let grab = match *turning(s, id) {
                Turning::Until(_) => {
                    let (x, v, t) = ring_.thrown;
                    TURN.sample(x, v, 0.0, (tx.clock() - t).max(0.0) as f32).0
                }
                _ => 0.0,
            };
            ring(s, id).grab = grab;
            *turning(s, id) = Turning::Finger;
            s.read_beside(id);
            ALONG.with(|a| a.snap(along(home + grab)));
        }
        Phase::Move => {
            ALONG.with(|a| a.snap(along(home + ring_.grab + d.dx)));
            tx.live_only();
        }
        Phase::Up => {
            let speed = d.velocity()[0];
            let far = ring_.grab + d.dx;
            // Thrown, or far enough; a touch that hardly moved is neither.
            let moved = d.dx.abs() > 12.0 && !d.cancelled();
            let thrown = speed.abs() > 350.0;
            let by = match (moved, thrown) {
                (true, true) if speed * d.dx > 0.0 => -d.dx.signum() as i64,
                (true, false) if far * d.dx > 0.0 && far.abs() > step * 0.4 => -d.dx.signum() as i64,
                _ => 0,
            };
            if by != 0 {
                let (to, lap) = round(slot + by, all.len());
                s.turn_to(id, all[to]);
                ring(s, id).lap = lap;
                tx.haptic(rune::Haptic::Selection);
            }
            let rest = along(-ring_.along(slot + by) * step);
            if still {
                ALONG.with(|a| a.snap(rest));
                *turning(s, id) = Turning::No;
            } else {
                ALONG.with(|a| a.set_with_velocity(rest, along(speed)));
                let now = tx.clock();
                ring(s, id).thrown = (far + by as f32 * step, speed, now);
                *turning(s, id) = Turning::Until(now + SETTLED);
                tx.wake_at(now + SETTLED);
            }
        }
    }
}

/// Which of the league's Matchups this is.
fn marks(id: &str, at: usize, of: usize, k: Sig) -> Option<El> {
    // More than fit beside the league's name are a figure.
    const MOST: usize = 10;
    if of < 2 {
        return None;
    }
    let mut r = row().key("matchup-place").role("img").label(format!("Matchup {} of {of}", at + 1)).center_y().gap(5.0).shrink_by(0.0);
    if of > MOST {
        r = r.child(label(format!("{} / {of}", at + 1), k));
    } else {
        r = r.children((0..of).map(|i| el().size(5.0, 5.0).radius(2.5).fill(if i == at { k.fg } else { k.muted.alpha(0.4) })));
    }
    let (next, before) = (id.to_string(), id.to_string());
    Some(r.a11y_action("next-matchup", "Next Matchup", move |s: &mut State, tx: &mut Tx| turn(s, &next, 1, tx)).a11y_action(
        "previous-matchup",
        "Previous Matchup",
        move |s: &mut State, tx: &mut Tx| turn(s, &before, -1, tx),
    ))
}

/// The Matchup in view, and while it's being moved the ones either side.
pub fn view(s: &State, l: &FantasyLeague, own_m: &Matchup, body: El, f: Frame) -> El {
    let id = l.id.as_str();
    let (all, at) = place(s, id);
    let width = f.width - 32.0;
    let step = width + GAP;
    let (turning, ring) = s.phone.fantasy.leagues.get(id).map(|l| (l.turning, l.ring)).unwrap_or_default();
    let slot = ring.lap * all.len() as i64 + at as i64;
    // At rest the one in view stands where any screen does; moving, each has its place in the row.
    let rest = turning == Turning::No;
    if rest {
        ALONG.with(|a| a.snap(along(0.0)));
    }
    // Of two, the one before is also the one after: the lap tells them apart.
    let key = |i: usize, lap: i64| {
        let which = all[i].map_or("own".to_string(), |t| t.to_string());
        match lap.rem_euclid(LAPS) {
            0 => format!("matchup-{which}"),
            lap => format!("matchup-{which}~{lap}"),
        }
    };
    let one = |slot_: i64| {
        let (i, lap) = round(slot_, all.len());
        page(s, l, own_m, all[i], (i, all.len()), slot_ == slot, f).key(key(i, lap)).w(width).min_w(0.0)
    };
    let mut strip = col().key("matchups").w_full();
    if rest || all.len() < 2 {
        strip = strip.child(one(slot));
    } else {
        // Taken hold of on its way in, the one it follows can still be seen past its neighbour.
        let past = |on: bool| if on { 2 } else { 1 };
        let held = turning == Turning::Finger;
        let seen = slot - past(held && ring.grab > 1.0)..=slot + past(held && ring.grab < -1.0);
        for i in std::iter::once(ring.from).chain(seen.filter(|i| *i != ring.from)) {
            let e = if i == ring.from { one(i) } else { one(i).absolute(ring.along(i) * step, 0.0) };
            strip = strip.child(if i == slot { e } else { e.inert().a11y_hidden() });
        }
    }
    let strip = strip.live_offset(ALONG.with(|a| a.smooth(TURN)));
    let mut under = col().key("matchup-under").w_full().min_w(0.0).min_h((f.height - 320.0).max(0.0)).child(strip);
    if all.len() > 1 {
        // A finger on nothing that's pressed would otherwise be the pager's before a table under it
        // could scroll: this takes the press, and what scrolls sideways is asked first.
        under = under.on_press(|_: &mut State, tx: &mut Tx| tx.live_only()).focusable(false).role("group");
    }
    let mut pager = col().key("matchup-pager").w_full().min_w(0.0).child(under);
    if all.len() > 1 {
        let (id, still) = (id.to_string(), f.still);
        pager = pager.claims_drag_axis(true).on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            dragged(s, &id, step, still, d, tx);
        });
    }
    body.child(pager)
}

/// One of the league's Matchups, whole. `team`: another's left team. `now`: it's the one in view, as
/// the Viewer has it; beside it, one opens as it will be landed on.
fn page(s: &State, l: &FantasyLeague, own_m: &Matchup, team: Option<i64>, (at, of): (usize, usize), now: bool, f: Frame) -> El {
    let k = f.k;
    let id = l.id.as_str();
    let again: fn(&mut State) = |s| {
        nav::retry_failed(s);
    };
    let body = col().gap(20.0);
    let own = team.is_none();
    let known = s.fx.leagues.get(id);
    let blank = LeagueExtras::default();
    let e = if now { known } else { Some(&blank) };
    let load = match team {
        None => None,
        Some(_) if now => known.and_then(|e| e.other.as_ref()).map(|o| &o.1),
        Some(t) => known.and_then(|e| e.beside.get(&t)).map(|b| &b.0),
    };
    let m = if own { Some(own_m) } else { load.and_then(Load::ready) };
    let back = (!own).then(|| back_to_own("own-matchup", id, k));
    let marks = marks(id, at, of, k);
    let Some(m) = m else {
        let head = row().w_full().gap(8.0).center_y().justify_between().children(back).children(marks);
        return body.child(head).child(match load {
            Some(Load::Failed(why)) if now => nav::trouble("other-error", "Couldn’t load this Matchup.", why, again, k),
            _ => nav::waiting("the Matchup", &[80.0, 420.0], k),
        });
    };
    let colors = colors(m, own, k);
    let raced = own && m.categories.is_none() && known.is_some_and(|e| raced(&e.race, m));
    let all = ahead::of(s, id);
    let in_play = if own { starters_with(s, m, all) } else { (0, 0) };
    let mut score = col().key("matchup-score").w_full().min_w(0.0).gap(8.0);
    score = score.child(scores(m, own, in_play, colors, marks, !raced, false, f.width - 32.0, k)).children(back.map(|b| row().child(b)));
    if now {
        let of = id.to_string();
        score = score.on_visible(move |s: &mut State, on, _: &mut Tx| {
            // Under another screen, or another tab, nothing is visible.
            let still = *turning(s, &of) == Turning::No;
            if still && *s.phone.nav.top() == Page::League(of.clone()) && super::league::tab(s, &of) == super::league::Tab::Matchup {
                s.phone.fantasy.leagues.entry(of.clone()).or_default().score_gone = !on;
            }
        });
    }
    let mut body = body.child(score);
    let (summary, day) = e.map(|e| (e.summary, e.day)).unwrap_or_default();
    let today = sports_today(s);
    // The scoring period in view: the one it's on, unless another's picked.
    let period = day.or(m.scoring_period);
    let shown = match day {
        None if m.categories.is_none() => today,
        _ => period.map_or(today, |d| ahead::date_of(s, id, m, d)),
    };
    let width = f.width - 34.0;

    body = body.children(day_nav(s, id, m, e, true, k));
    body = match category_bars(s, id, m, e, colors, true, k) {
        Some(bars) => body.child(bars),
        // Nothing to draw until the score has moved.
        None if raced => body.children(race(s, id, m, colors, f)),
        None => body,
    };
    let rows = Rows {
        s,
        id,
        sport: &m.sport,
        owner: None,
        open: e.and_then(|e| e.open_cell.as_deref()),
        day: (!summary).then_some(shown),
        width,
        phone: true,
        // What a day already played doesn't know, it can't dim (CategoryLineup's `knowsGames`).
        knows_games: !summary && shown >= today && fantasy::knows_games(s, id, m, period, shown),
        ahead: all.zip(period),
        to_come: !summary && shown >= today,
        k,
    };
    let theirs = m.opponent.as_ref();
    let lineups: Result<(&[LineupPlayer], &[LineupPlayer]), El> = if summary {
        Ok((m.mine.summary.as_deref().unwrap_or_default(), theirs.and_then(|o| o.summary.as_deref()).unwrap_or_default()))
    } else if let Some(d) = day {
        match e.and_then(|e| e.day_load(d)) {
            Some(Load::Ready(Some(d))) => Ok((&d.mine, d.opponent.as_deref().unwrap_or_default())),
            Some(Load::Ready(None)) => Err(super::game::quiet("no-day", "No Lineups for this day.", k)),
            Some(Load::Failed(why)) => Err(nav::trouble("day-error", "Couldn’t load that day’s Lineups.", why, again, k)),
            _ => Err(nav::waiting(&format!("{}’s Lineups", ahead::name_of(s, id, m, d)), &[420.0], k)),
        }
    } else {
        Ok((&m.mine.lineup, theirs.map(|o| o.lineup.as_slice()).unwrap_or_default()))
    };
    body = match lineups {
        Err(instead) => body.child(instead),
        Ok((mine, theirs)) if m.categories.is_some() => {
            body.child(box_score(&rows, m, mine, theirs, summary, e.is_some_and(|e| e.box_opponent), colors))
        }
        Ok((mine, theirs)) if mine.is_empty() && theirs.is_empty() => body.child(super::game::quiet("no-lineups", "No Lineups yet.", k)),
        Ok((mine, theirs)) => {
            for (section, name, starter) in [("starters", "Starters", true), ("bench", "Bench", false)] {
                let side = |all: &'_ [LineupPlayer]| all.iter().filter(|p| p.starter == starter).cloned().collect::<Vec<_>>();
                let (a, b) = (side(mine), side(theirs));
                if a.is_empty() && b.is_empty() {
                    continue;
                }
                let list = lineup_rows(&rows, section, &a.iter().collect::<Vec<_>>(), &b.iter().collect::<Vec<_>>());
                body = body.child(col().w_full().min_w(0.0).child(section_label(name, None, None, k)).child(list));
            }
            body
        }
    };
    body
}

/// How it stands, each thing once: whose sides these are, their scores, and how it splits. `middle` goes between the
/// scores; `split`: the bar too, where no line under this says who leads. On a
/// `card` it's as tall for every league, since which one is shown can change.
#[allow(clippy::too_many_arguments)]
pub fn scores(
    m: &Matchup,
    own: bool,
    (live, to_go): (usize, usize),
    colors: (Color, Color),
    middle: Option<El>,
    split: bool,
    card: bool,
    width: f32,
    k: Sig,
) -> El {
    let theirs = m.opponent.as_ref();
    let small = TEXT_XS.features("\"tnum\"");
    // A record goes beside its name where both sides have the room, and under it on both where one hasn't.
    let chars = |t: &str| t.trim().chars().count() as f32;
    let beside = |t: &MatchupSide| chars(&t.name) * 8.4 + 7.0 + t.record.as_ref().map_or(0.0, |r| chars(r) * 7.0) <= (width - 16.0) / 2.0;
    let beside = !card && beside(&m.mine) && theirs.is_none_or(beside);
    let name = |t: &MatchupSide, ink: Color, right: bool| {
        let called =
            text(t.name.trim().to_string()).font(TextStyle::new(15.0, 650.0).lh(20.0)).color(ink).truncate().max_w_full().min_w(0.0);
        let rec = t.record.as_ref().map(|r| text(r.clone()).font(small).color(k.muted).shrink_by(0.0));
        if !beside {
            let c = col().w(0.0).grow(1.0).min_w(0.0).child(called).children(rec);
            return if right { c.items_end() } else { c.items_start() };
        }
        // The name's at the screen's edge on both sides, its record inside it.
        let r = row().w(0.0).grow(1.0).min_w(0.0).gap(7.0).center_y();
        if right { r.justify_end().children(rec).child(called) } else { r.child(called).children(rec) }
    };
    let mut names = row()
        .w_full()
        .min_w(0.0)
        .h(if beside { 20.0 } else { 36.0 })
        .min_h(0.0)
        .gap(16.0)
        .items_start()
        .child(name(&m.mine, colors.0, false));
    names = match theirs {
        Some(o) => names.child(name(o, colors.1, true)),
        None => names.child(text("Bye week").font(TEXT_SM).color(k.muted)),
    };
    // As large as they go side by side with what's between them, and one size.
    let long = [Some(&m.mine), theirs].into_iter().flatten().map(|t| score_text(m, t.score).chars().count()).max().unwrap_or(1) as f32;
    let size = ((width - 90.0) / 2.0 / (long * 0.6)).min(if width < 250.0 { 39.0 } else { 51.0 }).floor();
    let figure = |t: &MatchupSide, other: Option<f64>, mine: bool| {
        let (ahead, behind) = (other.is_some_and(|o| t.score > o), other.is_some_and(|o| t.score < o));
        // Orange is a score that's still being made.
        let ink = if mine && own && ahead && live > 0 {
            k.live
        } else if behind {
            k.muted
        } else {
            k.fg
        };
        text(score_text(m, t.score)).font(num_style(size).lh(size * 1.06)).color(ink).shrink_by(0.0)
    };
    // As tall whatever the scores are, so passing 100 doesn't move the page.
    let tall = if width < 250.0 { 42.0 } else { 54.0 };
    let mut line = row().w_full().min_w(0.0).h(tall).min_h(0.0).gap(8.0).center_y().justify_between().child(figure(
        &m.mine,
        theirs.map(|o| o.score),
        true,
    ));
    line = line.children(middle).children(theirs.map(|o| figure(o, Some(m.mine.score), false)));

    let cats = m.categories.as_deref().filter(|c| !c.is_empty());
    let part = |w: f32, ink| el().h(6.0).w(0.0).grow(w).min_w(0.0).radius(2.0).fill(ink);
    let (won, lost, tied) = cats.map(tally).unwrap_or_default();
    let bar = match (cats, theirs) {
        // A part for each category: the Viewer's, the level ones, the other's.
        (Some(c), Some(_)) => {
            let none = c.len().saturating_sub(won + lost + tied);
            let mut all = vec![];
            for (n, ink) in [(won, colors.0), (tied, k.muted), (none, k.glass.map_or(k.border, |g| g.cell)), (lost, colors.1)] {
                all.extend((0..n).map(|_| part(1.0, ink)));
            }
            Some(all)
        }
        (None, Some(o)) if split && m.mine.score + o.score > 0.0 => {
            let share = (m.mine.score / (m.mine.score + o.score)).clamp(0.02, 0.98) as f32;
            Some(vec![part(share, colors.0), part(1.0 - share, colors.1)])
        }
        _ => None,
    };
    let bar = bar.map(|all| row().key("matchup-split").w_full().min_w(0.0).gap(3.0).mt(4.0).a11y_hidden().children(all));

    let mut words = vec![];
    if live > 0 {
        words.push(format!("{live} in play"));
    }
    if to_go > 0 {
        words.push(format!("{to_go} to go"));
    }
    if tied > 0 {
        words.push(format!("{tied} tied"));
    }
    let word = words.join(" · ");
    let playing = (!word.is_empty()).then(|| {
        let r = row().key("in-play-count").gap(6.0).center_y().shrink_by(0.0);
        r.children((live > 0).then(|| led_lit(6.0))).child(text(word.clone()).font(small).color(k.muted))
    });
    let proj = |t: &MatchupSide| {
        let said = t.projected.filter(|p| cats.is_none() && *p > 0.0).map(|p| format!("Proj {}", crate::ui::matchup::pts(Some(p))));
        text(said.unwrap_or_default()).font(small).color(k.muted).shrink_by(0.0)
    };
    let foot = match (cats, theirs) {
        (None, Some(o)) => Some(row().justify_between().child(proj(&m.mine)).children(playing).child(proj(o))),
        _ => playing.map(|p| row().child(p)),
    };
    let foot = foot.filter(|_| !word.is_empty() || m.mine.projected.is_some_and(|p| p > 0.0));

    let whose = |t: &MatchupSide, you: bool| format!("{}{} {}", t.name.trim(), if you { " (you)" } else { "" }, score_text(m, t.score));
    let mut said = match theirs {
        Some(o) => format!("{}, {}", whose(&m.mine, own), whose(o, false)),
        None => format!("{}, bye week", whose(&m.mine, own)),
    };
    if cats.is_some() {
        said += " categories";
    }
    if !word.is_empty() {
        said += &format!(". {word}");
    }
    col()
        .key("scoreboard")
        .role("group")
        .label(said)
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(names)
        .child(line)
        .children(bar)
        .children(foot.map(|r| r.w_full().min_w(0.0).gap(8.0).mt(4.0).center_y().flex_wrap()))
}

/// The race: the Viewer's lead over the Matchup, from edge to edge.
fn race(s: &State, id: &str, m: &Matchup, colors: (Color, Color), f: Frame) -> Option<El> {
    let k = f.k;
    let o = m.opponent.as_ref()?;
    let (points, changes) = fx::race_lead(s, id, m)?;
    let live = starters_in_play(s, m).0 > 0;
    let said = format!("{} {}, {} {}; {changes}", m.mine.name, score_text(m, m.mine.score), o.name, score_text(m, o.score));
    let line = super::line::race::line(&points, colors.1, [f.width, 168.0], live, said, k)?;
    let foot = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .justify_between()
        .children(fx::race_from(s, id).map(|t| label(t, k)))
        .child(label(changes, k).truncate().shrink().min_w(0.0));
    Some(col().key("race").w_full().min_w(0.0).gap(2.0).child(row().mx(-16.0).child(line)).child(foot))
}

/// Whether the race has two scores to draw a line between (`race_card` adds the one shown now).
fn raced(race: &Load<Vec<crate::api::fantasy_extras::RacePoint>>, m: &crate::api::accounts::Matchup) -> bool {
    let Load::Ready(p) = race else { return false };
    let now = m.opponent.as_ref().map(|o| (m.mine.score, o.score));
    p.len() >= 2 || p.last().is_some_and(|l| Some((l.mine, l.opponent)) != now)
}
