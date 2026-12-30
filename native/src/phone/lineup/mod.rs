//! The Viewer's own Lineup in a league: who starts where, and moving them. A tap picks a Player up,
//! the places they can go light up, and a tap on one sends that change by itself. Where it can only
//! count from a later day, the screen goes to that day with them, and the change waits there, in
//! place, for one more tap. One change at a time in a league: it's written down before it's sent, and
//! until it's known how it came out, no other is.

mod best;
mod board;
pub mod guard;
pub mod net;
pub mod quick;
mod quick_view;
pub mod record;
mod scenes;
mod view;

use std::collections::HashMap;
use std::time::Duration;

use chrono::NaiveDate;
use rune::{Haptic, HapticOutcome, ImpactStrength, Tx};

pub use self::board::{Board, Change, Kind, Man, Period, Row, Step, Way};
use self::net::{Answer, Ask};
pub use self::quick_view::sheet;
use self::record::{FILE, Kept, MINUTE, Over, SECOND, SENDING_FOR, now};
pub use self::scenes::SCENES;
pub use self::view::view;
use super::moves::record::Book;
use super::moves::stop_at;
use super::nav::Page;
use super::{fantasy, league, voice};
use crate::api::Error;
use crate::api::actions::{ActionError, LandsOn, Scope, new_key};
use crate::app::act::Notice;
use crate::app::{Auth, Load, State};
use crate::backend::{Act, Request};
use crate::live::Conn;
use crate::log;

/// What's been tapped, and waits for where.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Man(i64),
    /// An empty place, by its slot.
    Empty(i64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Saving,
    /// No answer that says: its record is being read.
    Checking,
}

/// A change that isn't settled.
#[derive(Clone, Debug)]
pub struct Held {
    pub kept: Kept,
    pub stage: Stage,
    looks: usize,
    last: Option<i64>,
}

impl Held {
    pub fn new(kept: Kept, stage: Stage) -> Held {
        Held { kept, stage, looks: 0, last: None }
    }

    pub fn moves(&self, man: i64) -> bool {
        self.kept.moves.iter().any(|m| m.man == man)
    }
}

/// Now's period, before ESPN has said which that is.
const NOW: i64 = 0;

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
    /// It was sent, and would have landed on another day than it said: the new one, to be told again.
    pub moved: Option<LandsOn>,
    /// Which way the last day came in from.
    pub later: bool,
    /// The last change that didn't happen: whose, and why.
    pub refused: Option<(i64, String)>,
    /// The server can't read this league's Lineups (Sleeper's, or a server without them): the Matchup's
    /// is shown as it is.
    pub absent: bool,
    /// When each was last read, or tried.
    read: HashMap<i64, i64>,
    /// The read on its way.
    asked: Option<(i64, i64)>,
    /// A read asked for before this says how things stood before the last change.
    settled_at: i64,
}

#[derive(Default)]
pub struct Lineups {
    pub leagues: HashMap<String, Tab>,
    pub held: Vec<Held>,
    pub book: Book,
    /// Quick lineup's sheet, while it's up.
    pub quick: Option<quick::Quick>,
    /// It's to be opened, once there's a roster to open it on.
    wish: Option<guard::Wish>,
    /// The minutes the Fantasy tab's cards show.
    cards: Vec<i64>,
    /// The app isn't in front.
    away: bool,
    /// What an answer has the phone do, once there's a frame to do it in.
    feel: Option<Haptic>,
    bring: Option<String>,
    /// The row to bring clear of the dock.
    row: Option<String>,
    /// The period a pick was last taken to and shown: a read again there moves nothing.
    came: Option<i64>,
}

impl Tab {
    fn board(&self) -> Option<&Board> {
        self.boards.get(&self.period)?.ready()
    }

    /// ESPN's own idea of now.
    fn current(&self) -> Option<i64> {
        self.boards.values().filter_map(Load::ready).map(|b| b.periods.current.id).max()
    }

    fn put_back(&mut self) {
        (self.pick, self.waits, self.taken, self.moved) = (None, None, false, None);
    }

    /// When the period shown is to be read again; None: not until something changes.
    fn due(&self, t: i64) -> Option<i64> {
        let Some(read) = self.read.get(&self.period) else { return Some(t) };
        let Some(b) = self.board() else { return Some(read + MINUTE) };
        if self.current() != Some(self.period) || b.rows.iter().filter_map(|r| r.player.as_ref()).all(|m| m.locked()) {
            return None;
        }
        let soon = |m: &Man| {
            let at = m.lock.at.as_deref().and_then(crate::ui::format::parse_instant).map(|x| x.timestamp_millis());
            !m.locked() && at.is_some_and(|at| (at - t).abs() <= 10 * MINUTE)
        };
        let near = b.rows.iter().filter_map(|r| r.player.as_ref()).any(soon);
        // A clock set back must not put it off.
        Some((read + if near { 15 * SECOND } else { MINUTE }).min(t + MINUTE))
    }
}

/// The change this league waits on.
pub fn sent<'a>(s: &'a State, id: &str) -> Option<&'a Held> {
    let viewer = s.phone.moves.viewer.as_ref()?;
    s.phone.lineups.held.iter().find(|h| h.kept.league_id == id && h.kept.viewer == *viewer)
}

/// The Lineup on screen, with a change that's on its way or waiting made, as the Viewer expects it.
pub fn shown(s: &State, id: &str) -> Option<Board> {
    let t = s.phone.lineups.leagues.get(id)?;
    let mut b = t.board()?.clone();
    // This iPhone's own switch isn't the server's to say here.
    b.editable &= !matches!(s.moves.get(id), Some(Load::Locked(_)));
    let sent = sent(s, id).filter(|x| x.kept.period == t.period).map(|x| x.kept.change());
    if let Some(c) = sent.as_ref().or(t.waits.as_ref()) {
        b.make(c);
    }
    Some(b)
}

/// The day a league's ROSTER shows, for its Games; None if that's still to come, or isn't on screen.
pub fn day_shown(s: &State, id: &str, today: NaiveDate) -> Option<NaiveDate> {
    let t = s.phone.lineups.leagues.get(id)?;
    let d = t.board()?.period.date.unwrap_or(today);
    (d <= today).then_some(d)
}

fn tab<'a>(s: &'a mut State, id: &str) -> Option<&'a mut Tab> {
    s.phone.lineups.leagues.get_mut(id)
}

fn on_screen(s: &State, id: &str) -> bool {
    *s.phone.nav.top() == Page::League(id.into()) && league::tab(s, id) == league::Tab::Roster
}

/// The changes this phone was in the middle of when the app last stopped.
pub fn load(s: &mut State, book: Book) {
    let kept: Vec<Kept> = book.read_as(FILE).unwrap_or_else(|e| {
        log::warn("lineup", format!("the kept changes can't be read: {e}"));
        book.set_aside_as(FILE);
        s.notice = Some(Notice {
            text: "Couldn’t read a Lineup change kept on this iPhone. Check ESPN before you make another.".into(),
            scope: None,
        });
        vec![]
    });
    s.phone.lineups.book = book;
    s.phone.lineups.held = kept.into_iter().map(|k| Held::new(k, Stage::Checking)).collect();
}

impl Lineups {
    /// The demo's never go near a file, whichever this phone has.
    fn save(&self, viewer: Option<&str>) -> std::io::Result<()> {
        let book = if viewer == Some(super::moves::DEMO) { &Book::Demo } else { &self.book };
        book.write_as(FILE, &self.held.iter().map(|h| h.kept.clone()).collect::<Vec<_>>())
    }

    /// Nothing of theirs shows. A change that isn't settled stays written down.
    fn signed_out(&mut self) {
        self.leagues.clear();
        (self.quick, self.wish) = (None, None);
        self.held.iter_mut().for_each(|h| h.last = None);
    }
}

/// Their account is gone, and so is what was kept for it.
pub fn forget(s: &mut State, viewer: &str) {
    s.phone.lineups.held.retain(|h| h.kept.viewer != viewer);
    if let Err(e) = s.phone.lineups.save(None) {
        log::warn("lineup", format!("couldn't forget the kept changes: {e}"));
    }
}

fn ask(s: &mut State, a: Ask) {
    s.request(Request::Act(Act::Lineup(a)));
}

// ---------------------------------------------------------------- Days

/// Another day, picked by the Viewer.
pub fn show(s: &mut State, id: &str, period: i64) {
    if let Some(t) = tab(s, id) {
        t.put_back();
        t.refused = None;
    }
    go(s, id, period);
}

/// To a period, which is read again: how it stands decides what can be done there.
fn go(s: &mut State, id: &str, period: i64) {
    let Some(t) = tab(s, id) else { return };
    t.later = period > t.period;
    t.period = period;
    t.read.remove(&period);
    s.phone.lineups.bring = Some(format!("roster-day-{period}"));
    if s.is_demo() {
        read(s, id);
    }
}

/// What's picked up only counts from another day than the one shown: go there with it.
fn take(s: &mut State, id: &str, lands: impl FnOnce(&Board) -> Option<i64>) -> bool {
    let Some(t) = tab(s, id) else { return false };
    let Some(period) = t.board().and_then(lands).filter(|p| *p != t.period) else { return false };
    t.taken = true;
    s.phone.lineups.came = None;
    go(s, id, period);
    true
}

/// Read again when it's next looked at.
pub fn again(s: &mut State, id: &str) {
    if let Some(t) = tab(s, id) {
        t.read.clear();
        t.absent = false;
    }
}

fn read(s: &mut State, id: &str) {
    let demo = s.is_demo();
    let Some(t) = tab(s, id) else { return };
    let period = t.period;
    if demo {
        // The demo's stay as they were left.
        if !matches!(t.boards.get(&period), Some(Load::Ready(_))) {
            let now = t.current().unwrap_or(period);
            let b = board::demo(id, period - now);
            t.period = b.period.id;
            t.boards.insert(b.period.id, Load::Ready(b));
        }
        t.read.insert(t.period, now());
        return;
    }
    t.asked = Some((period, now()));
    t.boards.entry(period).or_insert(Load::Loading);
    // Now's by ESPN's own idea of it, which turns over during the night.
    let period = (period != NOW && t.current() != Some(period)).then_some(period);
    ask(s, Ask::Read { league_id: id.into(), period });
}

/// A Lineup as just read. Someone picked up whom ESPN has locked since is put back.
pub fn came_in(s: &mut State, id: &str, b: Board) {
    let Some(t) = tab(s, id) else { return };
    let (period, here) = (b.period.id, b.period.id == t.period);
    t.boards.insert(period, Load::Ready(b));
    let Some(b) = t.board().filter(|_| here) else { return };
    let (held, stands) = match (&t.waits, &t.pick) {
        (Some(c), _) => (c.moves[0].man, b.takes(c)),
        (None, Some(Pick::Man(m))) => (*m, b.man(*m).is_some_and(|m| !m.locked())),
        _ => return,
    };
    let waits = t.waits.clone();
    if !stands {
        let who = b.man(held).map(|m| (m.p.name.clone(), m.locked()));
        t.put_back();
        // They can still go somewhere: only that place is gone.
        if let Some((_, false)) = who {
            t.pick = Some(Pick::Man(held));
            t.taken = true;
        }
        s.phone.lineups.feel = Some(Haptic::Notify(HapticOutcome::Warning));
        if let Some((name, true)) = who {
            voice::say(&format!("{name} is locked"));
        }
        return;
    }
    let to = |b: &Board| waits.as_ref().map_or_else(|| b.man(held)?.soonest(), |c| b.lands(c).map(|l| l.period));
    if take(s, id, to) {
        // Its day isn't the day it was put on: it waits on the new one.
        s.phone.lineups.feel = Some(Haptic::Selection);
    }
    // The day it was taken to has just come in.
    if tab(s, id).is_some_and(|t| t.taken) && s.phone.lineups.came != Some(period) {
        s.phone.lineups.came = Some(period);
        reveal(s, id);
    }
}

// ---------------------------------------------------------------- Taps

/// Pick up, put back, or put down.
fn tap(s: &mut State, id: &str, here: Pick, tx: &mut Tx) {
    let busy = sent(s, id).is_some();
    let Some(b) = shown(s, id) else { return };
    let Some(t) = tab(s, id) else { return };
    if t.waits.is_some() || t.pick.as_ref() == Some(&here) {
        // Anywhere but its key: back where they were.
        t.put_back();
        tx.haptic(Haptic::Selection);
        return;
    }
    // One at a time: nothing's picked up until the last one is settled.
    if busy {
        return;
    }
    if let Some(change) = t.pick.as_ref().and_then(|p| b.change(p, &here)) {
        if take(s, id, |b| b.lands(&change).map(|l| l.period)) || tab(s, id).is_some_and(|t| t.taken) {
            if let Some(t) = tab(s, id) {
                (t.pick, t.waits) = (None, Some(change));
            }
            tx.haptic(Haptic::Selection);
            reveal(s, id);
        } else {
            send(s, id, change, tx);
        }
        flush(s, tx);
        return;
    }
    if b.can_pick(&here) {
        (t.pick, t.refused) = (Some(here.clone()), None);
        tx.haptic(Haptic::Selection);
        if let Pick::Man(m) = here {
            take(s, id, |b| b.man(m)?.soonest());
        }
        reveal(s, id);
        flush(s, tx);
    }
}

/// Write the change down, then send it. If it can't be written down it isn't sent.
fn send(s: &mut State, id: &str, change: Change, tx: &mut Tx) {
    stop_at("confirmed");
    let (away, offline) = (s.phone.lineups.away, matches!(s.conn, Conn::Offline(_)));
    let (Some(viewer), Some(l)) = (s.phone.moves.viewer.clone(), fantasy::find(s, id)) else { return };
    let league = l.name.clone();
    if away || sent(s, id).is_some() {
        return;
    }
    let Some(t) = tab(s, id) else { return };
    let Some(b) = t.board() else { return };
    let man = change.moves[0].man;
    let (Some(lands), Some(who)) = (b.lands(&change).cloned(), b.man(man).map(|m| m.p.name.clone())) else { return };
    let kept = Kept {
        viewer,
        league_id: id.into(),
        league,
        id: new_key(),
        key: new_key(),
        period: b.period.id,
        revision: b.revision.clone(),
        lands,
        moves: change.moves,
        who,
        sent_at: now(),
        quick: false,
    };
    t.put_back();
    t.refused = None;
    if offline {
        t.refused = Some((man, "This iPhone is offline.".into()));
        tx.haptic(Haptic::Notify(HapticOutcome::Error));
        return;
    }
    s.phone.lineups.held.push(Held::new(kept.clone(), Stage::Saving));
    if let Err(e) = s.phone.lineups.save(s.phone.moves.viewer.as_deref()) {
        log::warn("lineup", format!("not sent, couldn't keep it: {e}"));
        s.phone.lineups.held.pop();
        if let Some(t) = tab(s, id) {
            t.refused = Some((man, "This iPhone couldn’t save the change, so it wasn’t sent.".into()));
        }
        tx.haptic(Haptic::Notify(HapticOutcome::Error));
        return;
    }
    stop_at("saved");
    tx.haptic(Haptic::Impact(ImpactStrength::Medium));
    ask(s, Ask::Send(kept));
}

/// "Move".
fn go_on(s: &mut State, id: &str, tx: &mut Tx) {
    if sent(s, id).is_none()
        && let Some(change) = tab(s, id).and_then(|t| t.waits.take())
    {
        send(s, id, change, tx);
    }
}

// ---------------------------------------------------------------- Answers

/// Whether anything on screen changed.
pub fn apply(s: &mut State, a: Answer) -> bool {
    match a {
        Answer::Read { league_id, period, asked_at, result } => return was_read(s, &league_id, period, asked_at, result),
        Answer::Looked { id, period, result } => return quick::looked(s, &id, period, result),
        Answer::Sent { id, result, lost } => {
            stop_at("answered");
            let Some(h) = s.phone.lineups.held.iter_mut().find(|h| h.kept.id == id) else { return false };
            if h.stage != Stage::Saving {
                return false; // given up on; its record is being read
            }
            // Said only once the server has looked for a record of it: true of a lost try too.
            if let Err(ActionError::Landing { lands_on, .. }) = &result {
                if quick::owns(s, &id) {
                    let period = h_period(s, &id);
                    s.phone.lineups.held.retain(|h| h.kept.id != id);
                    keep(s);
                    quick::landing(s, period, lands_on);
                } else {
                    ask_again(s, &id, lands_on);
                }
                return true;
            }
            match record::sent(&h.kept, &result, lost, now()) {
                Some(o) => finish(s, &id, o),
                None => (h.stage, h.looks, h.last) = (Stage::Checking, 0, Some(now())),
            }
        }
        Answer::Followed { id, result } => {
            let Some(h) = s.phone.lineups.held.iter_mut().find(|h| h.kept.id == id) else { return false };
            let over = result.ok().and_then(|r| record::followed(&h.kept, r.as_ref(), now()));
            let Some(o) = over else { return false };
            finish(s, &id, o);
        }
    }
    true
}

fn was_read(s: &mut State, id: &str, period: Option<i64>, asked_at: i64, result: Result<Board, Error>) -> bool {
    let Some(t) = tab(s, id) else { return false };
    let Some((asked, _)) = t.asked.take_if(|(_, at)| *at <= asked_at) else { return false };
    if asked_at < t.settled_at {
        return true; // how it stood before the last change: read again
    }
    match result {
        Ok(b) => {
            let new = b.period.id;
            t.read.insert(new, now());
            t.boards.remove(&NOW);
            // ESPN's day began, or it's the first read: what was now's is another day's.
            if period.is_none() && t.period == asked && new != asked {
                if asked != NOW {
                    t.put_back();
                }
                t.later = true;
                t.period = new;
            }
            came_in(s, id, b);
        }
        Err(Error::Api { status: 404, .. }) => t.absent = true,
        Err(e) => {
            log::info("lineup", format!("{id} not read: {e}"));
            t.read.insert(asked, now());
            if t.boards.get(&asked).is_none_or(|b| b.ready().is_none()) {
                t.boards.insert(asked, Load::Failed(e.user_message()));
            }
        }
    }
    true
}

/// Nothing was sent: it would land on another day than the one shown. It waits there, with the new day,
/// for another tap.
fn ask_again(s: &mut State, id: &str, lands: &LandsOn) {
    let Some(i) = s.phone.lineups.held.iter().position(|h| h.kept.id == id) else { return };
    let kept = s.phone.lineups.held.remove(i).kept;
    keep(s);
    let league = kept.league_id.clone();
    s.phone.lineups.feel = Some(Haptic::Notify(HapticOutcome::Warning));
    let by = tab(s, &league).and_then(|t| t.board()).map(|b| b.periods.counts());
    let now_takes = lands.now_effect(by.unwrap_or_else(|| s.counts(&league)));
    voice::say(&now_takes);
    if !on_screen(s, &league) {
        s.notice = Some(Notice { text: format!("{}: {} wasn’t moved. {}.", kept.league, kept.who, now_takes), scope: None });
    }
    if let Some(t) = tab(s, &league) {
        t.put_back();
        (t.waits, t.taken, t.moved) = (Some(kept.change()), true, Some(lands.clone()));
        t.read.clear();
    }
    s.phone.lineups.came = None;
    go(s, &league, lands.period);
    reveal(s, &league);
}

fn h_period(s: &State, id: &str) -> i64 {
    s.phone.lineups.held.iter().find(|h| h.kept.id == id).map_or(NOW, |h| h.kept.period)
}

fn keep(s: &mut State) {
    if let Err(e) = s.phone.lineups.save(s.phone.moves.viewer.as_deref()) {
        log::warn("lineup", format!("couldn't keep the changes: {e}"));
    }
}

fn finish(s: &mut State, id: &str, over: Over) {
    let Some(i) = s.phone.lineups.held.iter().position(|h| h.kept.id == id) else { return };
    let kept = s.phone.lineups.held.remove(i).kept;
    let quick = quick::owns(s, id);
    keep(s);
    let league = kept.league_id.clone();
    let here = on_screen(s, &league);
    if over == Over::NoSwitch {
        s.moves.insert(league.clone(), Load::Locked(Scope::Roster));
    }
    if let Some(t) = tab(s, &league) {
        t.settled_at = now();
        // Every day may have changed with it.
        t.read.clear();
        if let (Over::Done, Some(Load::Ready(b))) = (&over, t.boards.get_mut(&kept.period)) {
            b.make(&kept.change());
        }
    }
    if quick {
        return quick::settled(s, kept.period, &over);
    }
    s.phone.lineups.feel = Some(Haptic::Notify(if over == Over::Done { HapticOutcome::Success } else { HapticOutcome::Error }));
    match over {
        Over::Done => {
            voice::say(&format!("{} {}", kept.who, kept.did()));
            if kept.lands.is_now {
                super::moves::changed(s, &league);
            }
        }
        Over::Not(why) => {
            voice::say(&format!("{} wasn’t {}. {why}", kept.who, kept.did()));
            let man = kept.moves.first().map(|m| m.man).filter(|_| !kept.quick);
            let shows = here && shown(s, &league).is_some_and(|b| man.is_some_and(|m| b.man(m).is_some()));
            if shows {
                if let (Some(t), Some(m)) = (tab(s, &league), man) {
                    t.refused = Some((m, why));
                }
            } else {
                s.notice = Some(Notice { text: format!("{}: {} wasn’t {}. {why}", kept.league, kept.who, kept.did()), scope: None });
            }
        }
        Over::NoSwitch => voice::say(&format!("{} wasn’t {}", kept.who, kept.did())),
    }
}

// ---------------------------------------------------------------- The clock

/// Behind another app, or in front again: what's shown is read once, and what's unsettled asked about.
pub fn on_visibility(s: &mut State, visible: bool) {
    let l = &mut s.phone.lineups;
    if !visible {
        l.away = true;
    } else if std::mem::take(&mut l.away) {
        l.leagues.values_mut().for_each(|t| t.read.clear());
        l.held.iter_mut().for_each(|h| h.last = None);
        quick::refresh(s);
    }
}

/// Bring into view what there is to do next: who waits, with the key that sends them, or the nearest
/// place they can go.
fn reveal(s: &mut State, id: &str) {
    let Some(b) = shown(s, id) else { return };
    let Some(t) = tab(s, id) else { return };
    let rows: Vec<&Row> = b.rows.iter().collect();
    let key = |i: usize| match &rows[i].player {
        Some(m) => format!("man-{}", m.id()),
        None => {
            let (list, kind) = (rows[i].kind.key(), rows[i].kind);
            format!("{list}-empty-{}", rows[..i].iter().filter(|r| r.kind == kind).count())
        }
    };
    let at = match (&t.waits, &t.pick) {
        (Some(c), _) => rows.iter().position(|r| r.pick() == Pick::Man(c.moves[0].man)),
        (None, Some(pick)) => {
            let from = rows.iter().position(|r| r.pick() == *pick).unwrap_or(0);
            let lit = (0..rows.len()).filter(|i| b.change(pick, &rows[*i].pick()).is_some());
            lit.min_by_key(|i| i.abs_diff(from))
        }
        _ => None,
    };
    let row = at.map(key);
    s.phone.lineups.row = row;
}

fn flush(s: &mut State, tx: &mut Tx) {
    if let Some(row) = s.phone.lineups.row.take() {
        tx.scroll_into_view_in("league-roster-scroll", row);
    }
    if let Some(h) = s.phone.lineups.feel.take() {
        tx.haptic(h);
    }
    if let Some(key) = s.phone.lineups.bring.take() {
        tx.scroll_into_view_in("roster-days", key);
    }
}

fn wake(tx: &mut Tx, at: i64, t: i64) {
    tx.wake_after(Duration::from_millis((at - t).max(1) as u64));
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        s.phone.lineups.signed_out();
        return false;
    }
    flush(s, tx);
    let Some(viewer) = s.phone.moves.viewer.clone().filter(|_| !s.phone.lineups.away && s.query.is_some()) else { return false };
    let (t, demo, mut changed, mut due) = (now(), s.is_demo(), false, vec![]);
    for h in s.phone.lineups.held.iter_mut().filter(|h| h.kept.viewer == viewer) {
        if h.stage == Stage::Saving {
            let left = SENDING_FOR - h.kept.age(t);
            if left > 0 {
                wake(tx, t + left, t);
                continue;
            }
            (h.stage, h.looks, h.last, changed) = (Stage::Checking, 0, None, true);
        }
        let at = h.kept.next_look(h.looks, h.last, t);
        if at > t {
            wake(tx, at, t);
        } else if !demo {
            // Counted from the asking, so an answer that never comes is asked for again.
            h.last = Some(t);
            h.looks += 1;
            due.push(Ask::Follow { league_id: h.kept.league_id.clone(), id: h.kept.id.clone() });
        }
    }
    due.into_iter().for_each(|a| ask(s, a));
    quick::tidy(s);
    changed |= quick::step(s);
    changed |= read_for_screen(s, t, tx);
    changed |= guard::grant(s);
    changed | quick::clock(s, t, tx) | guard::tick(s, t, tx)
}

/// The Lineup on screen, as often as its locks ask for.
fn read_for_screen(s: &mut State, t: i64, tx: &mut Tx) -> bool {
    let Page::League(id) = s.phone.nav.top().clone() else { return false };
    if !on_screen(s, &id)
        || s.phone.lineups.quick.is_some()
        || s.phone.moves.sheet_up()
        || !fantasy::find(s, &id).is_some_and(|l| l.provider == "espn")
    {
        return false;
    }
    let tab = s.phone.lineups.leagues.entry(id.clone()).or_default();
    if tab.absent {
        return false;
    }
    // One at a time; an answer that hasn't come in a minute isn't coming.
    if let Some((_, at)) = tab.asked.filter(|(period, at)| (0..MINUTE).contains(&(t - at)) && *period == tab.period) {
        wake(tx, at + MINUTE, t);
        return false;
    }
    match tab.due(t) {
        Some(at) if at <= t => {
            read(s, &id);
            true
        }
        Some(at) => {
            wake(tx, at, t);
            false
        }
        None => false,
    }
}

/// The demo's answers: it moves no one.
pub fn demo(a: Ask) -> Answer {
    let no = || Error::Transport("the demo".into());
    match a {
        Ask::Read { league_id, period } => Answer::Read { league_id, period, asked_at: now(), result: Err(no()) },
        // Its days are read where they're kept (quick.rs), and a test's own Viewer is answered by the test: these
        // are no one's.
        Ask::Look { period, .. } => Answer::Looked { id: String::new(), period, result: Err(no()) },
        Ask::Send(k) if k.viewer != super::moves::DEMO => Answer::Followed { id: String::new(), result: Err(no()) },
        Ask::Send(k) => {
            let period = Period { id: k.period, date: k.lands.date };
            let r = record::LineupChange { id: k.id.clone(), period, status: "done".into(), reason: None };
            Answer::Sent { id: k.id, result: Ok(r), lost: false }
        }
        Ask::Follow { id, .. } => Answer::Followed { id, result: Err(no()) },
    }
}
