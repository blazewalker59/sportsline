//! The Viewer's own Lineup in a league: who starts where, and moving them. A tap picks a Player up,
//! the places they can go light up, and a tap on one sends that change by itself. Where it can only
//! count from a later day, the screen goes to that day with them, and the change waits there, in
//! place, for one more tap. One change at a time in a league: until it's known how it came out, no
//! other is sent.

mod board;
mod scenes;
mod view;

use std::collections::HashMap;

use rune::{Haptic, HapticOutcome, ImpactStrength, Tx};

pub use self::board::{Board, Change, Kind, Man, Period, Row};
pub use self::scenes::SCENES;
pub use self::view::view;
use crate::app::{Load, State};

/// What's been tapped, and waits for where.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Man(i64),
    /// An empty place, by its slot.
    Empty(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Saving,
    /// No answer that says: ESPN's Lineup is being read.
    Checking,
}

#[derive(Clone, Debug)]
pub struct Sent {
    pub change: Change,
    pub period: i64,
    pub stage: Stage,
}

/// A league's Lineups as its tab was left.
#[derive(Default)]
pub struct Tab {
    pub boards: HashMap<i64, Load<Board>>,
    /// The period shown.
    pub period: i64,
    pub pick: Option<Pick>,
    /// The screen came to this period by itself, for what's picked up: a change here isn't sent until
    /// the Viewer says so.
    pub taken: bool,
    /// That change, made on screen and not sent.
    pub waits: Option<Change>,
    /// Which way the last day came in from.
    pub later: bool,
    pub sent: Option<Sent>,
    /// The last change that didn't happen: whose, and why.
    pub refused: Option<(i64, String)>,
}

#[derive(Default)]
pub struct Lineups {
    pub leagues: HashMap<String, Tab>,
}

impl Tab {
    fn board(&self) -> Option<&Board> {
        self.boards.get(&self.period)?.ready()
    }

    /// The period's Lineup, with a change to it that's on its way made, as the Viewer expects it.
    pub fn shown(&self) -> Option<Board> {
        let mut b = self.board()?.clone();
        let sent = self.sent.as_ref().filter(|x| x.period == self.period).map(|x| &x.change);
        if let Some(c) = sent.or(self.waits.as_ref()) {
            b.make(c);
        }
        Some(b)
    }

    fn drop_everything(&mut self) {
        (self.pick, self.waits, self.taken) = (None, None, false);
    }
}

fn tab<'a>(s: &'a mut State, id: &str) -> Option<&'a mut Tab> {
    s.phone.lineups.leagues.get_mut(id)
}

/// Its tab is on screen: read it, unless it has been.
pub fn open(s: &mut State, id: &str) {
    if !s.is_demo() || s.phone.lineups.leagues.contains_key(id) {
        return;
    }
    let b = board::demo(id, 0);
    let t = s.phone.lineups.leagues.entry(id.to_string()).or_default();
    t.period = b.period.id;
    t.boards.insert(b.period.id, Load::Ready(b));
}

/// Another day, picked by the Viewer.
pub fn show(s: &mut State, id: &str, period: i64) {
    if let Some(t) = tab(s, id) {
        t.drop_everything();
        t.refused = None;
    }
    go(s, id, period);
}

fn go(s: &mut State, id: &str, period: i64) {
    let demo = s.is_demo();
    let Some(t) = tab(s, id) else { return };
    let now = t.board().map_or(period, |b| b.periods.current.id);
    t.later = period > t.period;
    t.period = period;
    if demo {
        t.boards.entry(period).or_insert_with(|| Load::Ready(board::demo(id, period - now)));
    }
}

/// What's picked up only counts from a later day: go there with it.
fn take(s: &mut State, id: &str, lands: impl FnOnce(&Board) -> Option<Period>, tx: &mut Tx) -> bool {
    let Some(t) = tab(s, id) else { return false };
    let Some(starts) = t.board().and_then(lands) else { return false };
    t.taken = true;
    go(s, id, starts.id);
    tx.scroll_into_view_in("roster-days", format!("roster-day-{}", starts.id));
    true
}

/// A Lineup as just read. Someone picked up whom ESPN has locked since is put back.
pub fn came_in(s: &mut State, id: &str, b: Board, tx: &mut Tx) {
    let Some(t) = tab(s, id) else { return };
    let (period, here) = (b.period.id, b.period.id == t.period);
    let held: Vec<i64> = match (&t.waits, &t.pick) {
        (Some(c), _) => c.moves.iter().map(|m| m.man).collect(),
        (None, Some(Pick::Man(m))) => vec![*m],
        _ => vec![],
    };
    t.boards.insert(period, Load::Ready(b));
    if !here || held.is_empty() {
        return;
    }
    let waits = t.waits.clone();
    let gone = t.board().is_some_and(|b| held.iter().any(|m| b.man(*m).is_none_or(|m| m.locked())));
    if gone {
        t.drop_everything();
        tx.haptic(Haptic::Notify(HapticOutcome::Warning));
    } else if take(s, id, |b| waits.map_or_else(|| b.man(held[0])?.starts(), |c| b.lands(&c)), tx) {
        // Its day isn't the day it was put on: it waits on the new one.
        tx.haptic(Haptic::Selection);
    }
}

/// Pick up, put back, or put down.
fn tap(s: &mut State, id: &str, here: Pick, tx: &mut Tx) {
    let Some(t) = tab(s, id) else { return };
    if t.waits.is_some() {
        // Anywhere but its key: back where they were.
        t.drop_everything();
        tx.haptic(Haptic::Selection);
        return;
    }
    let Some(b) = t.shown() else { return };
    if t.pick.as_ref() == Some(&here) {
        t.drop_everything();
        tx.haptic(Haptic::Selection);
        return;
    }
    if let Some(change) = t.pick.as_ref().and_then(|p| b.change(p, &here)) {
        // One at a time: what's picked stays picked until the last one is settled.
        if t.sent.is_some() {
            return;
        }
        if take(s, id, |b| b.lands(&change), tx) || tab(s, id).is_some_and(|t| t.taken) {
            if let Some(t) = tab(s, id) {
                (t.pick, t.waits) = (None, Some(change));
            }
            tx.haptic(Haptic::Selection);
        } else if let Some(t) = tab(s, id) {
            send(t, change, tx);
        }
        return;
    }
    if b.can_pick(&here) {
        (t.pick, t.refused) = (Some(here.clone()), None);
        tx.haptic(Haptic::Selection);
        if let Pick::Man(m) = here {
            take(s, id, |b| b.man(m)?.starts(), tx);
        }
    }
}

fn send(t: &mut Tab, change: Change, tx: &mut Tx) {
    t.drop_everything();
    t.refused = None;
    t.sent = Some(Sent { change, period: t.period, stage: Stage::Saving });
    tx.haptic(Haptic::Impact(ImpactStrength::Medium));
}

/// "Move Sat".
fn go_on(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some(t) = tab(s, id)
        && t.sent.is_none()
        && let Some(change) = t.waits.take()
    {
        send(t, change, tx);
    }
}

/// How the change came out. `Err`: ESPN's reason, and everyone goes back.
pub fn settled(s: &mut State, id: &str, r: Result<(), String>, tx: &mut Tx) {
    let Some(t) = tab(s, id) else { return };
    let Some(sent) = t.sent.take() else { return };
    match r {
        Ok(()) => {
            if let Some(Load::Ready(b)) = t.boards.get_mut(&sent.period) {
                b.make(&sent.change);
            }
            tx.haptic(Haptic::Notify(HapticOutcome::Success));
        }
        Err(why) => {
            t.refused = sent.change.moves.first().map(|m| (m.man, why));
            tx.haptic(Haptic::Notify(HapticOutcome::Error));
        }
    }
}
