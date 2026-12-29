//! Quick lineup: the best Lineup (best.rs) for the day shown, or for each day left in the Matchup. What
//! would change is shown by the day, and nothing's sent until the Viewer says so. ESPN takes one day at
//! a time, and what's set for one can carry over to the days after it, so they go in order: each day is
//! read again, brought to the Lineup that was confirmed for it, sent as any change is (record.rs), and
//! the next waits until it's known how that came out.

use std::collections::HashMap;

use rune::{Haptic, HapticOutcome, ImpactStrength, Tx};

use super::best::best;
use super::board::{Board, Change, Kind, Period, Step};
use super::guard::{self, Guard};
use super::net::Ask;
use super::record::{Kept, MINUTE, Over, now};
use super::{Held, Pick, Stage, ask, board, on_screen, sent, tab};
use crate::api::Error;
use crate::api::accounts::FantasyLeague;
use crate::api::actions::{LandsOn, new_key};
use crate::app::{Load, State};
use crate::live::Conn;
use crate::phone::{fantasy, voice};

/// Past this since it was confirmed, what's left isn't sent.
const GOES_FOR: i64 = 5 * MINUTE;
/// Days read at once.
const AT_ONCE: usize = 3;
const NOT_SENT: &str = "Not sent.";

/// One day's Lineup as it was read, and who changes place in it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub board: Board,
    /// None when the schedule couldn't be read: nothing's done that day.
    pub steps: Option<Vec<Step>>,
}

impl Plan {
    fn changes(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| !s.is_empty())
    }

    /// How it will be.
    pub fn after(&self) -> Board {
        let mut b = self.board.clone();
        b.make(&Change { moves: self.steps.clone().unwrap_or_default() });
        b
    }
}

/// How a day came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Went {
    Set,
    /// There was nothing to do.
    Same,
    /// It wasn't set, or it can't be known, and why.
    Not(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Doing {
    /// The next day is still to be begun.
    Next,
    /// Read again, just before it's sent.
    Reading,
    /// Sent: the change's id.
    Sending(String),
}

#[derive(Clone, Debug)]
struct Run {
    since: i64,
    doing: Doing,
    /// An earlier day was sent, which may have carried over.
    any: bool,
    /// The Viewer said stop, or no other day can go.
    stop: bool,
}

pub struct Quick {
    pub league_id: String,
    pub league: String,
    pub sport: String,
    /// Which opening of the sheet this is: an answer to another one's isn't its own.
    pub id: String,
    /// The day it was opened on, and every day left in the Matchup.
    pub day: i64,
    pub rest: Vec<i64>,
    pub week: bool,
    pub plans: HashMap<i64, Load<Plan>>,
    pub went: HashMap<i64, Went>,
    owned: HashMap<i64, f64>,
    run: Option<Run>,
    /// Opened for a Starter who's out, by the Alert or the Fantasy tab.
    pub guarded: bool,
    /// The minutes its clock shows.
    left: Option<i64>,
}

impl Quick {
    /// The days it's for, in order.
    pub fn days(&self) -> Vec<i64> {
        if self.week { self.rest.clone() } else { vec![self.day] }
    }

    pub fn plan(&self, day: i64) -> Option<&Plan> {
        self.plans.get(&day)?.ready()
    }

    pub fn loading(&self) -> bool {
        self.days().iter().any(|d| matches!(self.plans.get(d), None | Some(Load::Loading)))
    }

    pub fn trouble(&self) -> Option<&str> {
        self.days().iter().find_map(|d| match self.plans.get(d) {
            Some(Load::Failed(why)) => Some(why.as_str()),
            _ => None,
        })
    }

    pub fn changes(&self) -> bool {
        self.days().iter().filter_map(|d| self.plan(*d)).any(Plan::changes)
    }

    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    pub fn stopping(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.stop)
    }

    /// As if it had been confirmed that long ago, for a test.
    #[doc(hidden)]
    pub fn confirmed_ago(&mut self, ago: i64) {
        self.run.iter_mut().for_each(|r| r.since -= ago);
    }

    pub fn over(&self) -> bool {
        self.run.is_none() && !self.went.is_empty()
    }

    /// The day that's being read again or sent.
    pub fn at(&self) -> Option<i64> {
        self.run.as_ref()?;
        self.days().into_iter().find(|d| !self.went.contains_key(d))
    }

    /// Whether it can be confirmed: every day is in, and something would change.
    fn ready(&self) -> bool {
        self.run.is_none() && self.went.is_empty() && !self.loading() && self.trouble().is_none() && self.changes()
    }

    /// Who's out on the one day shown, and by when.
    pub fn guard(&self, t: i64) -> Option<Guard> {
        let p = self.plan(self.day).filter(|_| !self.week)?;
        guard::guard(&p.board, p.steps.as_deref()?, t)
    }

    /// When it takes effect: one day's own words, or that each day has its own.
    pub fn effect(&self) -> Option<String> {
        let days: Vec<&Plan> = self.days().iter().filter_map(|d| self.plan(*d)).filter(|p| p.changes()).collect();
        match days.as_slice() {
            [] => None,
            [p] => {
                let c = Change { moves: p.steps.clone()? };
                Some(p.board.lands(&c)?.effect(p.board.periods.counts()))
            }
            _ => Some("Takes effect on each day shown".into()),
        }
    }
}

/// Head-to-head leagues only: a season-long one counts the Games each place has left, which the server
/// doesn't give, and starting everyone would use them up.
pub fn offered(l: &FantasyLeague) -> bool {
    l.provider == "espn" && l.matchup.as_ref().is_some_and(|m| m.scoring_type.starts_with("H2H"))
}

fn open_one(s: &mut State) -> Option<&mut Quick> {
    s.phone.lineups.quick.as_mut()
}

pub fn open(s: &mut State, id: &str) {
    if sent(s, id).is_some() {
        return;
    }
    let Some(l) = fantasy::find(s, id).filter(|l| offered(l)) else { return };
    let (league, sport, m) = (l.name.clone(), l.sport.clone(), l.matchup.as_ref());
    let days = m.and_then(|m| m.days.clone()).unwrap_or_default();
    let owned = m.map(|m| m.mine.lineup.iter().filter_map(|p| Some((p.espn_id?, p.owned?))).collect()).unwrap_or_default();
    let demo = s.is_demo();
    let Some(t) = tab(s, id) else { return };
    let Some(b) = t.board() else { return };
    let (day, current, last, weekly) = (b.period.id, b.periods.current.id, b.periods.last.id, b.weekly());
    t.put_back();
    t.refused = None;
    let mut rest: Vec<i64> = days.into_iter().filter(|d| !weekly && (current..=last).contains(d)).collect();
    if demo && !weekly {
        rest = (current..=current + 2).collect(); // to its Sunday
    }
    rest.sort();
    rest.dedup();
    s.phone.lineups.quick = Some(Quick {
        league_id: id.into(),
        league,
        sport,
        id: new_key(),
        day,
        rest,
        week: false,
        plans: HashMap::new(),
        went: HashMap::new(),
        owned,
        run: None,
        guarded: false,
        left: None,
    });
    more(s);
}

/// The day shown, or all that's left of the Matchup.
pub fn span(s: &mut State, week: bool) {
    if let Some(q) = open_one(s).filter(|q| q.run.is_none() && q.went.is_empty()) {
        q.week = week;
    }
    more(s);
}

/// Days that couldn't be read are read again.
pub fn retry(s: &mut State) {
    if let Some(q) = open_one(s) {
        q.plans.retain(|_, p| !matches!(p, Load::Failed(_)));
    }
    more(s);
}

/// Shut; or while days are going, stop after the one that's on its way.
pub fn close(s: &mut State) {
    match open_one(s).and_then(|q| q.run.as_mut()) {
        Some(r) => r.stop = true,
        None => s.phone.lineups.quick = None,
    }
}

/// Back in front, or past its lock: what isn't sent is worked out again.
pub fn refresh(s: &mut State) {
    if let Some(q) = open_one(s).filter(|q| q.run.is_none() && q.went.is_empty()) {
        q.plans.clear();
        more(s);
    }
}

/// Its clock, by the minute.
pub fn clock(s: &mut State, t: i64, tx: &mut Tx) -> bool {
    let Some(q) = open_one(s).filter(|q| q.run.is_none() && q.went.is_empty()) else { return false };
    let left = q.guard(t).map(|g| g.locks_at - t);
    if let Some(l) = left {
        super::wake(tx, t + if l % MINUTE == 0 { MINUTE } else { l % MINUTE }, t);
    }
    let was = std::mem::replace(&mut q.left, left.map(guard::minutes));
    let over = was.is_some() && q.left.is_none() && !q.week && !q.loading();
    let changed = was != q.left;
    if over {
        refresh(s);
    }
    changed
}

/// Read the days that are wanted and not here.
fn more(s: &mut State) {
    let Some(q) = open_one(s) else { return };
    let going = q.plans.values().filter(|p| matches!(p, Load::Loading)).count();
    let want: Vec<i64> = q.days().into_iter().filter(|d| !q.plans.contains_key(d)).take(AT_ONCE.saturating_sub(going)).collect();
    want.iter().for_each(|d| {
        q.plans.insert(*d, Load::Loading);
    });
    want.into_iter().for_each(|d| look(s, d));
}

fn look(s: &mut State, period: i64) {
    let Some(q) = open_one(s) else { return };
    let (id, league_id) = (q.id.clone(), q.league_id.clone());
    if !s.is_demo() {
        return ask(s, Ask::Look { id, league_id, period });
    }
    let b = tab(s, &league_id).map(|t| match t.boards.get(&period) {
        Some(Load::Ready(b)) => b.clone(),
        _ => board::demo(&league_id, period - t.current().unwrap_or(period)),
    });
    if let Some(b) = b {
        looked(s, &id, period, Ok(b));
    }
}

/// A day's Lineup came in: to be planned, or to be sent against.
pub fn looked(s: &mut State, id: &str, period: i64, result: Result<Board, Error>) -> bool {
    let demo = s.is_demo();
    let Some(q) = open_one(s).filter(|q| q.id == id) else { return false };
    if q.run.as_ref().is_some_and(|r| r.doing == Doing::Reading) && q.at() == Some(period) {
        match result {
            Ok(b) => go_day(s, period, b),
            Err(e) => over(s, period, Went::Not(e.user_message())),
        }
        return true;
    }
    if !matches!(q.plans.get(&period), Some(Load::Loading)) {
        return false;
    }
    let plan = match result {
        // The demo's Games are long over.
        Ok(b) => Load::Ready(Plan { steps: best(&b, &q.owned, if demo { 0 } else { now() }), board: b }),
        Err(e) => Load::Failed(e.user_message()),
    };
    q.plans.insert(period, plan);
    more(s);
    true
}

/// "Set lineup".
pub fn confirm(s: &mut State, tx: &mut Tx) {
    let offline = matches!(s.conn, Conn::Offline(_));
    let Some(q) = open_one(s).filter(|q| q.ready()) else { return };
    if offline {
        let day = q.days();
        q.went.extend(day.into_iter().map(|d| (d, Went::Not("This iPhone is offline.".into()))));
        tx.haptic(Haptic::Notify(HapticOutcome::Error));
        return;
    }
    q.run = Some(Run { since: now(), doing: Doing::Next, any: false, stop: false });
    tx.haptic(Haptic::Impact(ImpactStrength::Medium));
}

/// Begin the next day, once the last is settled. Only with the app in front. Whether anything changed.
pub fn step(s: &mut State) -> bool {
    let mut changed = false;
    loop {
        let Some(q) = open_one(s) else { return changed };
        let Some(r) = q.run.clone().filter(|r| r.doing == Doing::Next) else { return changed };
        changed = true;
        let Some(day) = q.at() else {
            finish(s);
            return true;
        };
        let plan = q.plan(day);
        if r.stop || !(0..GOES_FOR).contains(&(now() - r.since)) {
            let went = if plan.is_some_and(Plan::changes) || r.any { Went::Not(NOT_SENT.into()) } else { Went::Same };
            q.went.insert(day, went);
        } else if plan.is_none_or(|p| p.steps.is_none()) {
            q.went.insert(day, Went::Not("No schedule from ESPN.".into()));
        } else if !r.any && !plan.is_some_and(Plan::changes) {
            // Nothing has been sent that could have carried over to it.
            q.went.insert(day, Went::Same);
        } else {
            q.run.as_mut().expect("it runs").doing = Doing::Reading;
            look(s, day);
        }
    }
}

/// What takes this day from how it is now to what was confirmed for it; or why it's left alone.
fn still(plan: &Plan, fresh: &Board, any: bool) -> Result<Vec<Step>, String> {
    let changed = || "Your lineup changed on ESPN.".to_string();
    if !fresh.editable || fresh.period.id != plan.board.period.id {
        return Err(changed());
    }
    let places = |b: &Board| {
        let men = b.rows.iter().filter_map(|r| Some((r.player.as_ref()?.id(), r.slot_id)));
        men.collect::<HashMap<i64, i64>>()
    };
    let (was, is, will) = (places(&plan.board), places(fresh), places(&plan.after()));
    // Only an earlier day of this one's may have moved anyone, and never to or from IR.
    let ir = |b: &Board, slot: i64| b.slots.iter().any(|s| s.slot_id == slot && s.kind == Kind::Ir);
    let same_men =
        was.len() == is.len() && was.iter().all(|(m, at)| is.get(m).is_some_and(|x| x == at || (any && !ir(fresh, *x) && !ir(fresh, *at))));
    if !same_men {
        return Err(changed());
    }
    let start = |m: i64| plan.board.slots.iter().any(|s| s.kind == Kind::Starter && will.get(&m) == Some(&s.slot_id));
    let mut steps = vec![];
    // In the order they're on the roster, so the same change is always the same.
    for m in fresh.rows.iter().filter_map(|r| r.player.as_ref()) {
        let (id, to) = (m.id(), will[&m.id()]);
        let then = plan.board.man(id).expect("the same men");
        // Whoever was to start since hurt, or without the Game, or the other way round.
        if start(id) && (m.out(), m.off()) != (then.out(), then.off()) {
            return Err(format!("{} changed since.", m.p.name));
        }
        if is[&id] == to {
            continue;
        }
        if m.locked() {
            return Err(format!("{} is locked.", m.p.name));
        }
        if !m.moves.iter().any(|w| w.slot_id == to && w.lands_on.period == fresh.period.id) {
            return Err(changed());
        }
        steps.push(Step { man: id, to });
    }
    Ok(steps)
}

fn go_day(s: &mut State, day: i64, fresh: Board) {
    let viewer = s.phone.moves.viewer.clone();
    let Some(q) = open_one(s) else { return };
    let (Some(plan), Some(r)) = (q.plan(day), q.run.clone()) else { return };
    let steps = match still(plan, &fresh, r.any) {
        Ok(steps) => steps,
        Err(why) => return over(s, day, Went::Not(why)),
    };
    let planned = plan.changes();
    let (league_id, league) = (q.league_id.clone(), q.league.clone());
    if steps.is_empty() {
        return over(s, day, if planned { Went::Set } else { Went::Same });
    }
    // The app went behind another while it was read, or another change is on its way.
    let blocked = s.phone.lineups.away || sent(s, &league_id).is_some() || r.stop;
    let change = Change { moves: steps };
    let (Some(viewer), Some(lands), false) = (viewer, fresh.lands(&change).cloned(), blocked) else {
        return over(s, day, Went::Not(NOT_SENT.into()));
    };
    let kept = Kept {
        viewer,
        league_id,
        league,
        id: new_key(),
        key: new_key(),
        period: day,
        revision: fresh.revision.clone(),
        lands,
        moves: change.moves,
        who: format!("Lineup for {}", name(&fresh.period, &fresh)),
        sent_at: now(),
        quick: true,
    };
    // As it's shown, and what's made on it if it goes.
    if let Some(t) = tab(s, &kept.league_id) {
        t.boards.insert(day, Load::Ready(fresh));
    }
    s.phone.lineups.held.push(Held::new(kept.clone(), Stage::Saving));
    if let Err(e) = s.phone.lineups.save(s.phone.moves.viewer.as_deref()) {
        crate::log::warn("lineup", format!("not sent, couldn't keep it: {e}"));
        s.phone.lineups.held.pop();
        return over(s, day, Went::Not("This iPhone couldn’t save the change, so it wasn’t sent.".into()));
    }
    if let Some(r) = open_one(s).and_then(|q| q.run.as_mut()) {
        (r.doing, r.any) = (Doing::Sending(kept.id.clone()), true);
    }
    ask(s, Ask::Send(kept));
}

fn name(p: &Period, b: &Board) -> String {
    let n = b.periods.name(p);
    if n == "Today" || n == "Tomorrow" { n.to_lowercase() } else { n }
}

/// This change is the open sheet's: it says how it came out, and nothing else does.
pub fn owns(s: &State, change: &str) -> bool {
    let run = s.phone.lineups.quick.as_ref().and_then(|q| q.run.as_ref());
    run.is_some_and(|r| r.doing == Doing::Sending(change.into()))
}

/// A day that was sent is settled.
pub fn settled(s: &mut State, day: i64, o: &Over) {
    let went = match o {
        Over::Done => Went::Set,
        Over::Not(why) => Went::Not(why.clone()),
        Over::NoSwitch => Went::Not("Roster moves are off for this iPhone.".into()),
    };
    if *o == Over::NoSwitch {
        halt(s);
    }
    over(s, day, went);
}

/// Nothing was sent: that day began, and every other is a day nearer too. What's left is the Viewer's to
/// look at again.
pub fn landing(s: &mut State, day: i64, lands: &LandsOn) {
    halt(s);
    let by = open_one(s).and_then(|q| q.plan(day)).map(|p| p.board.periods.counts());
    let why = by.map_or(NOT_SENT.to_string(), |by| format!("Not sent. {}.", lands.now_effect(by)));
    over(s, day, Went::Not(why));
}

fn halt(s: &mut State) {
    if let Some(r) = open_one(s).and_then(|q| q.run.as_mut()) {
        r.stop = true;
    }
}

fn over(s: &mut State, day: i64, went: Went) {
    let Some(q) = open_one(s) else { return };
    q.went.insert(day, went);
    if let Some(r) = &mut q.run {
        r.doing = Doing::Next;
    }
}

fn finish(s: &mut State) {
    let Some(q) = open_one(s) else { return };
    q.run = None;
    let (said, bad) = summary(q);
    let league = q.league_id.clone();
    voice::say(&said);
    s.phone.lineups.feel = Some(Haptic::Notify(if bad { HapticOutcome::Error } else { HapticOutcome::Success }));
    if let Some(t) = tab(s, &league) {
        t.read.clear();
    }
    if !bad {
        guard::clear(s, &league);
    }
    super::super::moves::changed(s, &league);
}

/// "Lineup set", or how many days were; and whether any wasn't.
pub fn summary(q: &Quick) -> (String, bool) {
    let set = q.went.values().filter(|w| **w == Went::Set).count();
    let not = q.went.values().filter(|w| matches!(w, Went::Not(_))).count();
    let said = match (set, not) {
        (_, 0) => "Lineup set".to_string(),
        (0, _) => "Lineup not set".to_string(),
        _ => format!("{set} of {} days set", set + not),
    };
    (said, not > 0)
}

/// Left behind by another league's screen, or by signing out.
pub fn tidy(s: &mut State) {
    let gone = s.phone.lineups.quick.as_ref().is_some_and(|q| q.run.is_none() && !on_screen(s, &q.league_id));
    if gone {
        s.phone.lineups.quick = None;
    }
}

/// Where a Player is now and where they'd go, for each who moves that day.
pub fn moves(p: &Plan) -> Vec<(super::Man, String, String, bool)> {
    let b = &p.board;
    let short = |slot: i64| match b.slots.iter().find(|s| s.slot_id == slot) {
        Some(s) if s.kind == Kind::Bench => "BN".to_string(),
        Some(s) => s.slot.to_uppercase(),
        None => String::new(),
    };
    let starts = |slot: i64| b.slots.iter().any(|s| s.slot_id == slot && s.kind == Kind::Starter);
    let line = |s: &Step| {
        let from = b.rows.iter().find(|r| r.pick() == Pick::Man(s.man))?;
        Some((from.player.clone()?, short(from.slot_id), short(s.to), !starts(from.slot_id) && starts(s.to)))
    };
    p.steps.iter().flatten().filter_map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        let board = board::demo("nba", 1);
        Plan { steps: best(&board, &HashMap::new(), 0), board }
    }

    fn swapped(b: &Board) -> Board {
        // One benched, as a day carried over from the one before would have it.
        let mut b = b.clone();
        let who: Vec<i64> = b.of(Kind::Starter).iter().filter_map(|r| r.player.as_ref()).map(|m| m.id()).take(1).collect();
        b.make(&Change { moves: who.into_iter().map(|man| Step { man, to: 12 }).collect() });
        for r in &mut b.rows {
            let (from, lands) = (r.slot_id, LandsOn { period: b.period.id, date: None, is_now: false });
            let Some(m) = &mut r.player else { continue };
            m.moves =
                (0..=12).filter(|x| *x != from).map(|slot_id| super::super::board::Way { slot_id, lands_on: lands.clone() }).collect();
        }
        b
    }

    #[test]
    fn a_day_is_brought_to_what_was_confirmed() {
        let p = plan();
        let mut steps = still(&p, &p.board, false).unwrap();
        let mut wanted = p.steps.clone().unwrap();
        steps.sort_by_key(|s| s.man);
        wanted.sort_by_key(|s| s.man);
        assert_eq!(steps, wanted);
        // The day before carried over: other moves, to the same Lineup.
        let carried = swapped(&p.board);
        assert!(still(&p, &carried, false).is_err(), "nothing of ours could have moved them");
        let steps = still(&p, &carried, true).unwrap();
        let mut b = carried.clone();
        b.make(&Change { moves: steps });
        let places = |b: &Board| b.rows.iter().filter_map(|r| Some((r.player.as_ref()?.id(), r.slot_id))).collect::<HashMap<_, _>>();
        assert_eq!(places(&b), places(&p.after()));
        assert_eq!(still(&p, &p.after(), true), Ok(vec![]), "it's there already");
    }

    #[test]
    fn a_day_that_isnt_as_it_was_is_left_alone() {
        let p = plan();
        let first = p.steps.clone().unwrap()[0].man;
        let with = |f: &dyn Fn(&mut super::super::Man)| {
            let mut b = p.board.clone();
            b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == first).for_each(f);
            still(&p, &b, true)
        };
        assert!(with(&|_| {}).is_ok());
        assert!(with(&|m| m.lock.locked = true).unwrap_err().ends_with("is locked."));
        assert!(with(&|m| m.p.injury = Some("OUT".into())).unwrap_err().ends_with("changed since."));
        assert!(with(&|m| m.games = Some(vec![])).unwrap_err().ends_with("changed since."));
        let mut dropped = p.board.clone();
        dropped.rows.iter_mut().filter(|r| r.pick() == Pick::Man(first)).for_each(|r| r.player = None);
        assert!(still(&p, &dropped, true).is_err());
        let mut off = p.board.clone();
        off.editable = false;
        assert!(still(&p, &off, true).is_err());
    }
}
