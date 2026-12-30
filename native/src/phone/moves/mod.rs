//! Roster moves on the iPhone (docs/adr/0010): Add, Claim and Drop in an ESPN league, as the web has
//! them. From Confirm on it's a [`Move`], which outlives the app, and its league takes no other until
//! it's known how it came out.

pub mod net;
pub mod record;
mod view;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::{Haptic, HapticOutcome, ImpactStrength, TextEdit, Tx};

use self::net::{Answer, Ask};
use self::record::{Book, Kind, MINUTE, Move, NOT_SENT_AFTER, Over, SENDING_FOR, find, now, settle};
use super::nav::Page;
use super::{fantasy, league};
use crate::api::accounts::FantasyLeague;
use crate::api::actions::{ActionError, AvailablePlayer, FantasyMove, LandsOn, MoveOptions, MovePlayer, RosterPlayer, Scope, new_key};
use crate::app::act::Notice;
use crate::app::{Auth, Load, State};
use crate::backend::{Act, Request};
use crate::live::Conn;
use crate::log;
use crate::ui::matchup::sport_league;
pub use view::{drop_any, finished, found, player_key, sheet, table_key, waiting};
#[cfg(feature = "lineup")]
pub use view::{drop_key, switched_off};

/// Where a move stands.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // one to a move being sent
pub enum Stage {
    Sending,
    /// No answer that says: the league's moves and rosters are being read.
    Checking,
    Over(Over),
}

pub struct Held {
    pub mv: Move,
    pub stage: Stage,
    reads: usize,
    last: Option<i64>,
    /// What it was confirmed on, to go back to if its day has changed.
    sheet: Option<Sheet>,
}

impl Held {
    pub fn new(mv: Move, stage: Stage) -> Held {
        Held { mv, stage, reads: 0, last: None, sheet: None }
    }

    pub fn locks(&self) -> bool {
        !matches!(self.stage, Stage::Over(_))
    }
}

/// A Player as the sheet shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub who: MovePlayer,
    pub team: Option<String>,
    pub logo: Option<String>,
    pub source: Option<String>,
    pub shot: Option<String>,
    pub injury: Option<String>,
    /// Their place in the Viewer's Lineup.
    pub slot: Option<String>,
    /// Someone to add, as the list had them: what their next Game is read from.
    pub listed: Option<Box<AvailablePlayer>>,
}

impl From<&AvailablePlayer> for Face {
    fn from(p: &AvailablePlayer) -> Face {
        Face {
            who: MovePlayer { espn_id: p.espn_id, name: p.name.clone() },
            team: p.team_abbrev.clone(),
            logo: p.team_logo.clone(),
            source: p.source_player_id.clone(),
            shot: p.headshot.clone(),
            injury: p.injury.clone(),
            slot: None,
            listed: Some(Box::new(p.clone())),
        }
    }
}

impl From<&RosterPlayer> for Face {
    fn from(p: &RosterPlayer) -> Face {
        Face {
            who: MovePlayer { espn_id: p.espn_id, name: p.name.clone() },
            team: p.team_abbrev.clone(),
            logo: p.team_logo.clone(),
            source: p.source_player_id.clone(),
            shot: p.headshot.clone(),
            injury: p.injury.clone(),
            slot: Some(p.slot.clone()),
            listed: None,
        }
    }
}

/// A move being put together: nothing of it has been sent.
pub struct Sheet {
    pub league_id: String,
    pub league: String,
    pub sport: String,
    /// Made with the sheet, as the web's are: one sheet is one move, however often it's confirmed.
    id: String,
    key: String,
    pub kind: Kind,
    pub add: Option<Face>,
    pub drop: Option<Face>,
    /// Choosing who goes.
    pub picking: bool,
    /// When it lands, as shown; the server sends nothing if that isn't so any more.
    pub lands: Option<LandsOn>,
    /// That changed after Confirm, and the server's words for it: the new day, to confirm again.
    pub moved: Option<String>,
    pub problem: Option<String>,
    /// The Big night card it was opened from.
    pub night: Option<String>,
}

type Finds = HashMap<(String, String), Load<Option<AvailablePlayer>>>;

#[derive(Default)]
pub struct Moves {
    /// The signed-in Viewer's id.
    pub viewer: Option<String>,
    pub book: Book,
    pub list: Vec<Held>,
    /// The move being put together.
    pub sheet: Option<Sheet>,
    /// The move sent, or being checked, whose sheet is up.
    pub open: Option<String>,
    /// A claim's bid, as typed.
    pub bid: TextEdit,
    /// When each league's moves were last asked for by the screens.
    read: HashMap<String, Instant>,
    /// When each league was last looked at for a move, and not answered since.
    looking: HashMap<String, i64>,
    /// Whether a Player is available, by league and Player.
    finds: Finds,
    /// Leagues a move just changed, until ESPN's rosters have been read since: when that's next asked
    /// for, and how often it has been.
    changed: HashMap<String, (i64, u8)>,
    /// Every move the server listed is shown, not only the latest.
    pub all: bool,
    /// The app isn't in front.
    away: bool,
}

/// The demo's Viewer.
pub const DEMO: &str = "demo";
/// An answer that hasn't come by now isn't coming.
const ANSWER_WITHIN: i64 = MINUTE;
const READ_AGAIN: i64 = 20 * record::SECOND;
/// The screens' own reads, again after this long.
const STALE: Duration = Duration::from_secs(60);

impl Moves {
    /// For a scene: what it put there stays.
    #[cfg(feature = "lineup")]
    pub(super) fn just_read(&mut self, league_id: &str) {
        self.read.insert(league_id.into(), Instant::now());
    }

    pub fn sheet_up(&self) -> bool {
        self.sheet.is_some() || self.open.is_some()
    }

    /// The move that keeps this league from another.
    pub fn lock(&self, league_id: &str) -> Option<&Held> {
        self.mine().find(|h| h.mv.league_id == league_id && h.locks())
    }

    /// Theirs.
    fn mine(&self) -> impl Iterator<Item = &Held> {
        self.list.iter().filter(|h| Some(&h.mv.viewer) == self.viewer.as_ref())
    }

    pub fn get(&self, id: &str) -> Option<&Held> {
        self.list.iter().find(|h| h.mv.id == id)
    }

    /// The demo's never go near a file, whichever this phone has.
    fn save(&self) -> std::io::Result<()> {
        let book = if self.viewer.as_deref() == Some(DEMO) { &Book::Demo } else { &self.book };
        // How one came out isn't kept: the server has that.
        book.write(&self.list.iter().filter(|h| h.locks()).map(|h| h.mv.clone()).collect::<Vec<_>>())
    }

    /// Their account is gone, and so is what was kept for it.
    fn forget(&mut self, viewer: &str) {
        self.list.retain(|h| h.mv.viewer != viewer);
        self.keep();
    }

    fn keep(&self) {
        if let Err(e) = self.save() {
            log::warn("moves", format!("couldn't keep the moves: {e}"));
        }
    }

    /// Signed out: nothing of theirs shows. A move that isn't settled stays written down, so its
    /// league is still locked if they sign in again.
    pub fn signed_out(&mut self) {
        if self.viewer.is_none() && !self.sheet_up() {
            return;
        }
        self.list.retain(|h| h.locks() && h.mv.viewer != DEMO);
        for h in &mut self.list {
            h.last = None;
        }
        let (book, list) = (std::mem::take(&mut self.book), std::mem::take(&mut self.list));
        *self = Moves { book, list, away: self.away, ..Moves::default() };
    }
}

/// Stops the app dead at a step of a move (`SPORTSLINE_STOP_AT`), to see what it makes of it when
/// it's opened again. Development builds only.
pub(super) fn stop_at(step: &str) {
    if cfg!(debug_assertions) && std::env::var("SPORTSLINE_STOP_AT").is_ok_and(|s| s == step) {
        // SAFETY: sends this process a signal; nothing of ours runs after it.
        unsafe { libc::raise(libc::SIGKILL) };
    }
}

pub fn forget(s: &mut State, viewer: &str) {
    s.phone.moves.forget(viewer);
}

/// The moves this phone was in the middle of when the app last stopped.
pub fn load(s: &mut State, book: Book) {
    let kept = book.read().unwrap_or_else(|e| {
        log::warn("moves", format!("the kept moves can't be read: {e}"));
        book.set_aside();
        s.notice = Some(Notice {
            text: "Couldn’t read a roster move kept on this iPhone. Check ESPN before you make another.".into(),
            scope: None,
        });
        vec![]
    });
    s.phone.moves.book = book;
    s.phone.moves.list = kept.into_iter().map(|mv| Held::new(mv, Stage::Checking)).collect();
}

// ---------------------------------------------------------------- What can be done

fn league_of<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    fantasy::find(s, id).or_else(|| s.league.as_ref().filter(|(open, _)| open == id).and_then(|(_, l)| l.ready()).map(|p| &p.league))
}

/// This league's moves, where the Viewer can make them from here.
pub fn options<'a>(s: &'a State, league_id: &str) -> Option<&'a MoveOptions> {
    s.moves.get(league_id)?.ready().filter(|m| m.enabled)
}

/// The least and the most a claim can bid, in a league with a budget.
pub fn bids(s: &State, league_id: &str) -> Option<(i64, i64)> {
    let b = options(s, league_id)?.budget.as_ref()?;
    Some((b.minimum.ceil() as i64, b.left.floor() as i64))
}

/// The bid typed, when it's one that can be made.
pub fn bid(s: &State, league_id: &str) -> Option<i64> {
    let (least, most) = bids(s, league_id)?;
    s.phone.moves.bid.text.trim().parse().ok().filter(|b| (least..=most).contains(b))
}

/// A Drop, Add or Claim key: put the move together, or show the one its league is waiting on.
pub fn start(s: &mut State, league_id: &str, kind: Kind, who: Option<Face>) {
    if let Some(h) = s.phone.moves.lock(league_id) {
        s.phone.moves.open = Some(h.mv.id.clone());
        return;
    }
    let Some(l) = league_of(s, league_id) else { return };
    let (league, sport) = (l.name.clone(), l.sport.clone());
    let lands = options(s, league_id).and_then(|m| m.lands_on.clone()).filter(|_| kind != Kind::Claim);
    let least = bids(s, league_id).map_or(String::new(), |(least, _)| least.to_string());
    let (add, drop) = if kind == Kind::Drop { (None, who) } else { (who, None) };
    s.phone.moves.bid = TextEdit::new(least);
    s.phone.moves.open = None;
    s.phone.moves.sheet = Some(Sheet {
        league_id: league_id.into(),
        league,
        sport,
        id: new_key(),
        key: new_key(),
        kind,
        picking: kind == Kind::Drop && drop.is_none(),
        add,
        drop,
        lands,
        moved: None,
        problem: None,
        night: None,
    });
}

/// Whoever goes, or no one.
fn pick(s: &mut State, who: Option<Face>, tx: &mut Tx) {
    if let Some(sheet) = &mut s.phone.moves.sheet {
        (sheet.drop, sheet.picking, sheet.problem) = (who, false, None);
        tx.haptic(Haptic::Selection);
    }
}

fn step_bid(s: &mut State, by: i64) {
    let Some(id) = s.phone.moves.sheet.as_ref().map(|x| x.league_id.clone()) else { return };
    let Some((least, most)) = bids(s, &id) else { return };
    let was = s.phone.moves.bid.text.trim().parse().unwrap_or(least);
    s.phone.moves.bid = TextEdit::new((was + by).clamp(least, most.max(least)).to_string());
}

/// Whether what's on the sheet can be sent.
pub fn ready(s: &State) -> bool {
    s.phone.moves.sheet.as_ref().is_some_and(|x| {
        let bid_ok = x.kind != Kind::Claim || bids(s, &x.league_id).is_none() || bid(s, &x.league_id).is_some();
        !x.picking && bid_ok && !super::big_night::taken(s, x) && if x.kind == Kind::Drop { x.drop.is_some() } else { x.add.is_some() }
    })
}

/// Write the move down, then send it. If it can't be written down it isn't sent.
fn confirm(s: &mut State, tx: &mut Tx) {
    stop_at("confirmed");
    if !ready(s) || s.phone.moves.away {
        return;
    }
    let problem = |s: &mut State, why: &str, tx: &mut Tx| {
        if let Some(x) = &mut s.phone.moves.sheet {
            x.problem = Some(why.into());
        }
        tx.haptic(Haptic::Notify(HapticOutcome::Error));
    };
    if matches!(s.conn, Conn::Offline(_)) {
        return problem(s, "This iPhone is offline. Nothing was sent.", tx);
    }
    let Some(viewer) = s.phone.moves.viewer.clone() else { return };
    let Some(league_id) = s.phone.moves.sheet.as_ref().map(|x| x.league_id.clone()) else { return };
    if let Some(h) = s.phone.moves.lock(&league_id) {
        (s.phone.moves.open, s.phone.moves.sheet) = (Some(h.mv.id.clone()), None);
        return;
    }
    let bid = bid(s, &league_id);
    let Some(x) = &s.phone.moves.sheet else { return };
    let mv = Move {
        viewer,
        league_id,
        league: x.league.clone(),
        id: x.id.clone(),
        key: x.key.clone(),
        kind: x.kind,
        add: x.add.as_ref().map(|f| f.who.clone()),
        drop: x.drop.as_ref().map(|f| f.who.clone()),
        bid: bid.filter(|_| x.kind == Kind::Claim),
        lands: x.lands.clone(),
        sent_at: now(),
    };
    s.phone.moves.list.push(Held::new(mv.clone(), Stage::Sending));
    if let Err(e) = s.phone.moves.save() {
        log::warn("moves", format!("not sent, couldn't keep it: {e}"));
        s.phone.moves.list.pop();
        return problem(s, "This iPhone couldn’t save the move, so it wasn’t sent.", tx);
    }
    stop_at("saved");
    tx.haptic(Haptic::Impact(ImpactStrength::Medium));
    tx.blur();
    s.phone.moves.open = Some(mv.id.clone());
    let sheet = s.phone.moves.sheet.take();
    if let Some(h) = s.phone.moves.list.last_mut() {
        h.sheet = sheet;
    }
    ask(s, Ask::Send(mv));
}

/// Whichever sheet is up goes; an outcome goes with it.
pub fn close(s: &mut State) {
    let m = &mut s.phone.moves;
    if let Some(x) = &mut m.sheet
        && x.picking
        && (x.drop.is_some() || x.kind != Kind::Drop)
    {
        x.picking = false; // back to the move
        return;
    }
    m.sheet = None;
    if let Some(id) = m.open.take() {
        m.list.retain(|h| h.mv.id != id || h.locks());
    }
}

/// "Check now": without waiting for the next look.
fn check_now(s: &mut State) {
    let league = s.phone.moves.open.as_ref().and_then(|id| s.phone.moves.get(id)).filter(|h| h.stage == Stage::Checking);
    if let Some(id) = league.map(|h| h.mv.league_id.clone()) {
        look(s, &id);
    }
}

pub fn checking_now(s: &State, league_id: &str) -> bool {
    s.phone.moves.looking.get(league_id).is_some_and(|at| (0..ANSWER_WITHIN).contains(&(now() - at)))
}

// ---------------------------------------------------------------- Asking, and answers

fn ask(s: &mut State, a: Ask) {
    s.request(Request::Act(Act::Roster(a)));
}

/// Have ESPN's rosters read, then the league's moves.
fn look(s: &mut State, league_id: &str) {
    if checking_now(s, league_id) {
        return;
    }
    s.phone.moves.looking.insert(league_id.into(), now());
    ask(s, Ask::Look { league_id: league_id.into() });
}

/// An answer about a move. Whether anything on screen changed.
pub fn apply(s: &mut State, a: Answer) -> bool {
    match a {
        Answer::Sent { id, result, lost } => {
            stop_at("answered");
            let by = s.phone.moves.get(&id).map(|h| s.counts(&h.mv.league_id)).unwrap_or_default();
            let Some(h) = s.phone.moves.list.iter_mut().find(|h| h.mv.id == id) else { return false };
            if h.stage != Stage::Sending {
                return false; // given up on; its record is being read
            }
            if let (false, Err(ActionError::Landing { lands_on, .. })) = (lost, &result) {
                let (league_id, sheet) = (h.mv.league_id.clone(), h.sheet.take());
                if let Some(Load::Ready(m)) = s.moves.get_mut(&league_id) {
                    m.lands_on = Some(lands_on.clone());
                }
                if let Some(sheet) = sheet.filter(|_| s.phone.moves.open.as_deref() == Some(id.as_str())) {
                    ask_again(s, &id, sheet, lands_on.clone());
                    return true;
                }
            }
            let over = record::sent(result, lost, by);
            let Some(h) = s.phone.moves.list.iter_mut().find(|h| h.mv.id == id) else { return false };
            match over {
                Some(o) => finish(s, &id, o),
                None => {
                    h.stage = Stage::Checking;
                    (h.reads, h.last) = (0, Some(now()));
                }
            }
        }
        Answer::Looked { league_id, rosters, asked_at, result } => {
            s.phone.moves.looking.remove(&league_id);
            let mut over = vec![];
            for h in &mut s.phone.moves.list {
                if h.mv.league_id != league_id || h.stage != Stage::Checking || Some(&h.mv.viewer) != s.phone.moves.viewer.as_ref() {
                    continue;
                }
                (h.reads, h.last) = (h.reads + 1, Some(now()));
                if let Ok(m) = &result
                    && let Some(o) = settle(&h.mv, &find(&h.mv, m), rosters && asked_at - h.mv.sent_at >= NOT_SENT_AFTER, now())
                {
                    over.push((h.mv.id.clone(), o));
                }
            }
            keep_options(s, league_id.clone(), result);
            for (id, o) in over {
                finish(s, &id, o);
            }
            if rosters && s.phone.moves.changed.remove(&league_id).is_some() {
                fantasy::reread_all(s, &s.phone.nav.top().clone(), false);
                if matches!(s.phone.nav.top(), Page::Player(_)) {
                    s.reread_pane();
                }
            }
        }
        Answer::Read { league_id, result } => keep_options(s, league_id, result),
        Answer::Found { league_id, player_id, result } => {
            let load = result.map_or_else(|e| Load::Failed(e.user_message()), Load::Ready);
            s.phone.moves.finds.insert((league_id, player_id), load);
        }
    }
    true
}

/// Nothing was sent: the move would land on another day than the one confirmed. Its sheet is back, with
/// the new day, and only another Confirm sends it.
fn ask_again(s: &mut State, id: &str, sheet: Sheet, lands: LandsOn) {
    // In our words: the server's may count a day as a week.
    let said = format!("{}. Confirm again.", lands.now_effect(s.counts(&sheet.league_id)));
    let m = &mut s.phone.moves;
    m.list.retain(|h| h.mv.id != id);
    m.open = None;
    // The same move, so it still can't be made twice; a new key, since that one has its answer.
    m.sheet = Some(Sheet { key: new_key(), lands: Some(lands), moved: Some(said), ..sheet });
    m.keep();
}

/// A league's moves as just read. A failed read leaves what's there.
fn keep_options(s: &mut State, league_id: String, result: Result<MoveOptions, crate::api::Error>) {
    let load = match result {
        Ok(m) => {
            adopt(s, &league_id, &m);
            Load::Ready(m)
        }
        Err(e) if e.is_missing_scope() => Load::Locked(Scope::Roster),
        Err(e) => {
            log::info("moves", format!("{league_id} not read: {e}"));
            if s.moves.get(&league_id).is_some_and(|l| l.ready().is_some()) {
                return;
            }
            Load::Failed(e.user_message())
        }
    };
    s.moves.insert(league_id, load);
}

/// A move made somewhere else that ESPN hasn't answered locks its league here too.
fn adopt(s: &mut State, league_id: &str, m: &MoveOptions) {
    let Some(viewer) = s.phone.moves.viewer.clone() else { return };
    let league = league_of(s, league_id).map_or_else(String::new, |l| l.name.clone());
    for r in m.moves.iter().filter(|r| matches!(r.status.as_str(), "sending" | "unknown")) {
        if s.phone.moves.get(&r.id).is_none() {
            let mv = Move {
                viewer: viewer.clone(),
                league_id: league_id.into(),
                league: league.clone(),
                id: r.id.clone(),
                key: new_key(),
                kind: kind(r),
                add: r.add.clone(),
                drop: r.drop.clone(),
                bid: r.bid.map(|b| b as i64),
                lands: r.lands_on.clone(),
                sent_at: chrono::DateTime::parse_from_rfc3339(&r.created_at).map_or_else(|_| now(), |t| t.timestamp_millis()),
            };
            let mut h = Held::new(mv, Stage::Checking);
            h.last = Some(now());
            s.phone.moves.list.push(h);
        }
    }
}

pub fn kind(r: &FantasyMove) -> Kind {
    match r.kind.as_str() {
        "drop" => Kind::Drop,
        "claim" => Kind::Claim,
        _ => Kind::Add,
    }
}

fn finish(s: &mut State, id: &str, over: Over) {
    let up = s.phone.moves.open.as_deref() == Some(id);
    let by = s.phone.moves.get(id).map(|h| s.counts(&h.mv.league_id)).unwrap_or_default();
    let Some(h) = s.phone.moves.list.iter_mut().find(|h| h.mv.id == id) else { return };
    let league_id = h.mv.league_id.clone();
    if !up {
        let (head, line) = view::words(&h.mv, &over, by);
        s.notice = Some(Notice { text: format!("{}: {}. {head}. {line}", h.mv.league, h.mv.words()).trim().into(), scope: None });
    }
    match &over {
        Over::NoSwitch => {
            s.moves.insert(league_id.clone(), Load::Locked(Scope::Roster));
        }
        Over::Record(r) => {
            // Shown with the league's others at once.
            if let Some(Load::Ready(m)) = s.moves.get_mut(&league_id) {
                m.moves.retain(|x| x.id != r.id);
                m.moves.insert(0, r.clone());
            }
            if matches!(r.status.as_str(), "done" | "pending") {
                s.phone.moves.finds.retain(|(l, _), _| *l != league_id);
                s.phone.moves.changed.insert(league_id.clone(), (now(), 0));
            }
        }
        Over::Nothing(_) => {}
    }
    if let Some(h) = s.phone.moves.list.iter_mut().find(|h| h.mv.id == id) {
        h.stage = Stage::Over(over);
    }
    if !up {
        s.phone.moves.list.retain(|h| h.mv.id != id);
    }
    s.phone.moves.keep();
}

// ---------------------------------------------------------------- The clock

/// Behind another app, or in front again: what's unsettled is looked at now, and so is a switch
/// that may have been turned on meanwhile.
pub fn on_visibility(s: &mut State, visible: bool) {
    let m = &mut s.phone.moves;
    if !visible {
        m.away = true;
    } else if std::mem::take(&mut m.away) {
        m.read.clear();
        for h in &mut m.list {
            h.last = None;
        }
    }
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        s.phone.moves.signed_out();
        return false;
    }
    // The demo reads no `/viewer`.
    if s.is_demo() && s.phone.moves.viewer.is_none() {
        s.phone.moves.viewer = Some(DEMO.into());
    }
    if s.phone.moves.away || s.phone.moves.viewer.is_none() || s.query.is_none() {
        return false;
    }
    let (t, mut changed, mut due) = (now(), false, vec![]);
    let m = &mut s.phone.moves;
    for h in m.list.iter_mut().filter(|h| Some(&h.mv.viewer) == m.viewer.as_ref()) {
        if h.stage == Stage::Sending {
            let left = SENDING_FOR - h.mv.age(t);
            if left > 0 {
                tx.wake_after(Duration::from_millis(left as u64));
                continue;
            }
            (h.stage, h.last, changed) = (Stage::Checking, None, true);
        }
        if h.stage != Stage::Checking {
            continue;
        }
        let at =
            h.mv.next_read(h.reads, h.last, t)
                .max(m.looking.get(&h.mv.league_id).map_or(0, |asked| (asked + ANSWER_WITHIN).min(t + ANSWER_WITHIN)));
        if at <= t {
            due.push(h.mv.league_id.clone());
        } else {
            tx.wake_after(Duration::from_millis((at - t) as u64));
        }
    }
    // The server reads ESPN only so often: not yet is asked again, a few times.
    m.changed.retain(|_, (_, tries)| *tries < 4);
    for (id, (at, tries)) in &mut m.changed {
        if *at <= t {
            (*at, *tries) = (t + READ_AGAIN, *tries + 1);
            due.push(id.clone());
        }
        tx.wake_after(Duration::from_millis((*at - t).max(0) as u64));
    }
    for id in due {
        look(s, &id);
        changed = true;
    }
    changed | read_for_screen(s)
}

/// The leagues whose moves this screen shows.
fn read_for_screen(s: &mut State) -> bool {
    match s.phone.nav.top().clone() {
        Page::Home => {
            // Every one of them is asked for, not only up to the first.
            let ids = super::big_night::leagues(s);
            ids.iter().filter(|id| read(s, id)).count() > 0
        }
        Page::League(id) => {
            let tab = league::tab(s, &id);
            let shown = tab == league::Tab::Players;
            #[cfg(feature = "lineup")]
            let shown = shown || tab == league::Tab::Roster;
            let shown = shown && league_of(s, &id).is_some_and(|l| l.provider == "espn");
            shown && read(s, &id)
        }
        Page::Player(id) => {
            if matches!(s.fantasy, Load::Idle) {
                s.load_fantasy();
                return true;
            }
            let Some(who) = super::nav::player(s, &id).and_then(|p| p.screen.ready()).map(|p| (p.player.name.clone(), p.player.league))
            else {
                return false;
            };
            let on: Vec<String> = view::matchups_with(s, &id);
            let mut changed = false;
            for l in fantasy_leagues(s, who.1) {
                changed |= read(s, &l);
                let at = (l.clone(), id.clone());
                if options(s, &l).is_some() && !on.contains(&l) && !s.phone.moves.finds.contains_key(&at) {
                    s.phone.moves.finds.insert(at, Load::Loading);
                    ask(s, Ask::Find { league_id: l, player_id: id.clone(), name: who.0.clone() });
                    changed = true;
                }
            }
            changed
        }
        _ => false,
    }
}

/// The Viewer's ESPN leagues of a sport.
fn fantasy_leagues(s: &State, sport: crate::api::League) -> Vec<String> {
    let all = s.fantasy.ready().map(|f| f.leagues.as_slice()).unwrap_or_default();
    let its = |l: &&FantasyLeague| l.provider == "espn" && l.enabled && l.matchup.is_some() && sport_league(&l.sport) == Some(sport);
    all.iter().filter(its).map(|l| l.id.clone()).collect()
}

fn read(s: &mut State, league_id: &str) -> bool {
    if s.phone.moves.read.get(league_id).is_some_and(|at| at.elapsed() < STALE) {
        return false;
    }
    s.phone.moves.read.insert(league_id.into(), Instant::now());
    if s.moves.get(league_id).is_none_or(|l| matches!(l, Load::Failed(_))) {
        s.moves.insert(league_id.into(), Load::Loading);
    }
    ask(s, Ask::Read { league_id: league_id.into() });
    true
}

/// A league was changed some other way than a move: have ESPN's rosters read, and what shows them.
#[cfg(feature = "lineup")]
pub fn changed(s: &mut State, league_id: &str) {
    s.phone.moves.changed.insert(league_id.into(), (now(), 0));
}

/// Asked for again by hand.
pub fn again(s: &mut State) {
    s.phone.moves.read.clear();
}

/// The demo's answers: it moves no one.
pub fn demo(a: Ask) -> Answer {
    match a {
        Ask::Send(mv) => {
            let r = FantasyMove {
                id: mv.id.clone(),
                kind: format!("{:?}", mv.kind).to_lowercase(),
                add: mv.add,
                drop: mv.drop,
                bid: mv.bid.map(|b| b as f64),
                status: if mv.kind == Kind::Claim { "pending" } else { "done" }.into(),
                reason: None,
                lands_on: mv.lands,
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            Answer::Sent { id: mv.id, result: Ok(r), lost: false }
        }
        Ask::Look { league_id } => {
            Answer::Looked { rosters: false, asked_at: now(), result: Err(crate::api::Error::Transport("the demo".into())), league_id }
        }
        Ask::Read { league_id } => match crate::demo::respond(Request::Act(Act::Moves(league_id.clone()))) {
            Some(crate::backend::Response::Moves { result, .. }) => Answer::Read { league_id, result },
            _ => Answer::Read { league_id, result: Err(crate::api::Error::Transport("the demo".into())) },
        },
        Ask::Find { league_id, player_id, .. } => Answer::Found { league_id, player_id, result: Ok(None) },
    }
}
