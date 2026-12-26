//! A league's Matchup tab (fantasy/MatchupSheet.tsx): the score, then a category Matchup's days and
//! categories or a points Matchup's race, and both Lineups with each Player's Game. The Viewer's own,
//! or another of the league's in its place. Drawn from the Mac's parts.

use rune::tok::TextStyle;
use rune::{Color, Drag, El, Live, Phase, Spring, Tx, col, el, icon, row, text};

use super::nav::{self, Page};
use super::{Frame, TOUCH, fantasy, icons};
use crate::api::accounts::{FantasyLeague, LineupPlayer, Matchup};
use crate::app::fantasy_extras::LeagueExtras;
use crate::app::{Load, State};
use crate::ui::fantasy_extras as fx;
use crate::ui::matchup::{
    Rows, box_score, category_bars, day_date, day_label, day_nav, lineup_rows, pinned_header, score_text, sports_today, starters_in_play,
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

fn colors(m: &Matchup, own: bool, k: Sig) -> (Color, Color) {
    matchup_colors(m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id), own, k)
}

/// Its two colors, for the top of the screen.
pub fn crown(s: &State, id: &str, own_m: &Matchup, f: Frame) -> Option<El> {
    let (m, own) = in_view(s, id, own_m);
    let (a, b) = colors(m?, own, f.k);
    nav::crown(Some(a), Some(b), f)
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
            .child(figures(m, k).key("score-line")),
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
    let other = m.opponent.as_ref().map_or("Bye", |o| &o.name);
    let id = id.to_string();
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
        .child(figures(m, k))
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
    let mut score = pinned_header(s, l, m, own, colors, (back, marks), k);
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
    let shown = day.map_or(today, |d| day_date(m, d, today));
    let width = f.width - 34.0;

    body = body.children(day_nav(s, id, m, e, true, k));
    body = match category_bars(s, id, m, e, colors, true, k) {
        Some(bars) => body.child(bars),
        // Nothing to draw until the score has moved.
        None if own && known.is_some_and(|e| raced(&e.race, m)) => body.children(race(s, id, m, colors, f)),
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
        knows_games: !summary && shown >= today && fantasy::knows_games(s, m, shown),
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
            _ => Err(nav::waiting(&format!("{}’s Lineups", day_label(m, d, today)), &[420.0], k)),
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

/// The race: a line with its shape, which opens to the whole of it and stays as it was left.
fn race(s: &State, id: &str, m: &Matchup, colors: (Color, Color), f: Frame) -> Option<El> {
    let k = f.k;
    let open = s.phone.fantasy.race_open;
    let (spark, said) = fx::race_spark(s, id, m, colors)?;
    let mut line = row()
        .key("race-toggle")
        .role("button")
        .label(format!("The race: {said}"))
        .expanded(open)
        .focusable(true)
        .w_full()
        .h(TOUCH)
        .px(14.0)
        .gap(14.0)
        .center_y()
        .child(text("THE RACE").font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)));
    // Open, the whole of it is under this.
    line = line.child(if open { el().w(0.0).grow(1.0) } else { spark.w(0.0).grow(1.0).h(22.0) });
    let line =
        line.child(icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 14.0).color(k.muted)).on_press(|s: &mut State| {
            let open = !s.phone.fantasy.race_open;
            s.phone.fantasy.race_open = open;
            crate::prefs::update(|p| p.race_open = open);
        });
    let c = col().key("race").w_full().min_w(0.0);
    if !open {
        return Some(c.child(panel(k).clip_rounded(14.0).radius(14.0).child(line)));
    }
    Some(c.child(line).children(fx::race_panel(s, id, m, colors, f.width < 350.0, k)))
}

/// Whether the race has two scores to draw a line between (`race_card` adds the one shown now).
fn raced(race: &Load<Vec<crate::api::fantasy_extras::RacePoint>>, m: &crate::api::accounts::Matchup) -> bool {
    let Load::Ready(p) = race else { return false };
    let now = m.opponent.as_ref().map(|o| (m.mine.score, o.score));
    p.len() >= 2 || p.last().is_some_and(|l| Some((l.mine, l.opponent)) != now)
}
