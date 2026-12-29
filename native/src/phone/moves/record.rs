//! A roster move once it's confirmed: written down before it's sent, and keeping its league from
//! another until it's known how it came out (docs/design/iphone.md, "Roster moves"). Pure: time is
//! passed in, in milliseconds since 1970 by the phone's clock, so it means the same after a restart.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::api::actions::{ActionError, Counts, FantasyMove, LandsOn, MoveDraft, MoveOptions, MovePlayer};

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
/// Never sent, or sent again, later than this after it's confirmed: well inside [`NOT_SENT_AFTER`],
/// so "nothing changed" can't be said of one still to go out.
pub const SEND_WITHIN: i64 = MINUTE;
/// Sending, retries and all, is over by now even if its answer never comes back to the screen.
pub const SENDING_FOR: i64 = SEND_WITHIN + 30 * SECOND;
/// No record means it was never sent only once the server would have given up on the request.
pub const NOT_SENT_AFTER: i64 = 2 * MINUTE;
/// The first reads after an answer is lost, then every [`READ_EVERY`].
const FIRST_READS: [i64; 3] = [2 * SECOND, 5 * SECOND, 15 * SECOND];
const READ_EVERY: i64 = MINUTE;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Add,
    Claim,
    Drop,
}

/// One move, as it's kept. No token is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    /// Whose it is: another Viewer signed in here neither sees nor asks about it.
    pub viewer: String,
    pub league_id: String,
    pub league: String,
    pub id: String,
    pub key: String,
    pub kind: Kind,
    pub add: Option<MovePlayer>,
    pub drop: Option<MovePlayer>,
    pub bid: Option<i64>,
    /// When it lands, as the Viewer was shown.
    #[serde(default)]
    pub lands: Option<LandsOn>,
    pub sent_at: i64,
}

impl Move {
    /// What's sent; None if it names no one.
    pub fn draft(&self) -> Option<MoveDraft> {
        let (add, drop, bid) = (self.add.clone(), self.drop.clone(), self.bid);
        Some(match self.kind {
            Kind::Drop => MoveDraft::Drop { player: drop? },
            Kind::Add => MoveDraft::Add { add: add?, drop },
            Kind::Claim => MoveDraft::Claim { add: add?, drop, bid },
        })
    }

    pub fn words(&self) -> String {
        words(self.kind, self.add.as_ref(), self.drop.as_ref(), self.bid)
    }

    /// Since it was confirmed; a clock set back since counts as none.
    pub fn age(&self, now: i64) -> i64 {
        (now - self.sent_at).max(0)
    }

    /// When it's next asked about: `reads` so far, the last at `last`.
    pub fn next_read(&self, reads: usize, last: Option<i64>, now: i64) -> i64 {
        let Some(last) = last else { return now };
        let gap = FIRST_READS.get(reads).copied().unwrap_or(READ_EVERY);
        // A clock set back must not put it off.
        (last + gap).min(now + gap)
    }
}

/// "Claim Bub Carrington ($4), drop Jordan Clarkson" (lib/fantasy/moves.ts `moveSummary`).
pub fn words(kind: Kind, add: Option<&MovePlayer>, drop: Option<&MovePlayer>, bid: Option<i64>) -> String {
    let Some(add) = add.filter(|_| kind != Kind::Drop) else {
        return drop.map_or("Drop".into(), |d| format!("Drop {}", d.name));
    };
    let verb = if kind == Kind::Claim { "Claim" } else { "Add" };
    let bid = bid.filter(|_| kind == Kind::Claim).map(|b| format!(" (${b})")).unwrap_or_default();
    let drop = drop.map(|d| format!(", drop {}", d.name)).unwrap_or_default();
    format!("{verb} {}{bid}{drop}", add.name)
}

/// How a move came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    /// Its record: made, waiting for waivers, lost, or refused by ESPN.
    Record(FantasyMove),
    /// Nothing went to ESPN, and why.
    Nothing(String),
    /// "Can make roster moves" is off for this iPhone, so nothing went.
    NoSwitch,
}

/// What a look for it found.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // one at a time
pub enum Found {
    Record(FantasyMove),
    /// The server has none under its id.
    NoRecord,
    /// That says nothing.
    Unread,
}

/// Look for a move in its league's latest. The list is short, so one missing from it may only have
/// been pushed off by newer ones.
pub fn find(mv: &Move, m: &MoveOptions) -> Found {
    if let Some(r) = m.moves.iter().find(|r| r.id == mv.id) {
        return Found::Record(r.clone());
    }
    let at = |r: &FantasyMove| chrono::DateTime::parse_from_rfc3339(&r.created_at).map(|t| t.timestamp_millis()).ok();
    let whole = m.moves.len() < LISTED || m.moves.iter().any(|r| at(r).is_some_and(|t| t < mv.sent_at - MINUTE));
    if whole { Found::NoRecord } else { Found::Unread }
}

/// How many of a league's moves the server lists (rosterMoves.ts `MOVES_SHOWN`).
const LISTED: usize = 8;

/// What a look settles; None: still not known, so the league stays locked. `rosters`: ESPN's were read
/// again since the move was sent.
pub fn settle(mv: &Move, found: &Found, rosters: bool, now: i64) -> Option<Over> {
    match found {
        Found::Record(r) if r.id != mv.id => None,
        // ESPN's own answer, or what its rosters showed the server since.
        Found::Record(r) => settled(r).then(|| Over::Record(r.clone())),
        Found::NoRecord => {
            (rosters && mv.age(now) >= NOT_SENT_AFTER).then(|| Over::Nothing("It never reached ESPN. Nothing changed.".into()))
        }
        Found::Unread => None,
    }
}

fn settled(r: &FantasyMove) -> bool {
    matches!(r.status.as_str(), "done" | "pending" | "lost" | "refused")
}

/// What the answer to sending it settles; None: look for its record. `lost`: an earlier try had no
/// answer, so a refusal of a later one doesn't say what became of the first.
pub fn sent(r: Result<FantasyMove, ActionError>, lost: bool, by: Counts) -> Option<Over> {
    match r {
        Ok(r) => settled(&r).then_some(Over::Record(r)),
        Err(ActionError::Uncertain(_)) => None,
        Err(_) if lost => None,
        Err(ActionError::MissingScope { .. }) => Some(Over::NoSwitch),
        Err(ActionError::Landing { lands_on, .. }) => Some(Over::Nothing(format!("{}. Nothing changed.", lands_on.now_effect(by)))),
        Err(e) => {
            let why = e.user_message();
            let said = ["Nothing was sent", "othing changed"].iter().any(|w| why.contains(w));
            Some(Over::Nothing(if said { why } else { format!("{why} Nothing changed.") }))
        }
    }
}

// ---------------------------------------------------------------- Where they're kept

/// The file the moves are kept in.
#[derive(Clone, Debug, Default)]
pub enum Book {
    /// Nowhere: no move can be sent.
    #[default]
    Closed,
    /// The demo's, which sends nothing.
    Demo,
    Dir(PathBuf),
}

const FILE: &str = "roster-moves.json";

impl Book {
    /// The kept moves. `Err`: there's a file, and it can't be read.
    pub fn read(&self) -> io::Result<Vec<Move>> {
        self.read_as(FILE)
    }

    pub fn read_as<T: serde::de::DeserializeOwned>(&self, file: &str) -> io::Result<Vec<T>> {
        let Book::Dir(dir) = self else { return Ok(vec![]) };
        match std::fs::read(dir.join(file)) {
            Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    /// Keep exactly these. Once it returns they're on disk, whole, whatever happens to the app or the phone.
    pub fn write(&self, moves: &[Move]) -> io::Result<()> {
        self.write_as(FILE, moves)
    }

    pub fn write_as<T: Serialize>(&self, file: &str, kept: &[T]) -> io::Result<()> {
        match self {
            Book::Closed => Err(io::Error::other("nowhere to keep it")),
            Book::Demo => Ok(()),
            Book::Dir(dir) => write(dir, file, kept),
        }
    }

    /// Set aside a file that can't be read, so the next move has somewhere to go.
    pub fn set_aside(&self) {
        self.set_aside_as(FILE);
    }

    pub fn set_aside_as(&self, file: &str) {
        if let Book::Dir(dir) = self {
            let _ = std::fs::rename(dir.join(file), dir.join(file.replace(".json", ".unreadable.json")));
        }
    }
}

fn write<T: Serialize>(dir: &Path, file: &str, kept: &[T]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let (tmp, file) = (dir.join(format!("{file}.tmp")), dir.join(file));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(kept).map_err(io::Error::other)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, &file)?;
    // The rename itself, too.
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::api::actions::Scope;

    fn who(id: i64, name: &str) -> MovePlayer {
        MovePlayer { espn_id: id, name: name.into() }
    }

    pub fn claim() -> Move {
        Move {
            viewer: "v1".into(),
            league_id: "l1".into(),
            league: "Work League".into(),
            id: "mv".into(),
            key: "key-1234".into(),
            kind: Kind::Claim,
            add: Some(who(1, "Bub Carrington")),
            drop: Some(who(2, "Jordan Clarkson")),
            bid: Some(4),
            lands: None,
            sent_at: 1_766_000_000_000,
        }
    }

    fn record(id: &str, status: &str, at: i64) -> FantasyMove {
        let created_at = chrono::DateTime::from_timestamp_millis(at).unwrap().to_rfc3339();
        FantasyMove {
            id: id.into(),
            kind: "claim".into(),
            add: None,
            drop: None,
            bid: None,
            status: status.into(),
            reason: None,
            lands_on: None,
            created_at,
        }
    }

    fn list(moves: Vec<FantasyMove>) -> MoveOptions {
        MoveOptions { enabled: true, roster: vec![], budget: None, lands_on: None, moves }
    }

    #[test]
    fn a_move_in_words_is_the_webs() {
        let mut m = claim();
        assert_eq!(m.words(), "Claim Bub Carrington ($4), drop Jordan Clarkson");
        (m.kind, m.drop, m.bid) = (Kind::Add, None, None);
        assert_eq!(m.words(), "Add Bub Carrington");
        (m.kind, m.drop) = (Kind::Drop, Some(who(2, "Jordan Clarkson")));
        assert_eq!(m.words(), "Drop Jordan Clarkson");
        m.drop = None;
        assert_eq!(m.draft(), None, "a drop of no one isn't sent");
    }

    #[test]
    fn only_a_settled_record_unlocks_the_league() {
        let (m, later) = (claim(), claim().sent_at + 60 * MINUTE);
        for status in ["sending", "unknown", "something new"] {
            assert_eq!(settle(&m, &Found::Record(record("mv", status, m.sent_at)), true, later), None, "{status}");
        }
        for status in ["done", "pending", "lost", "refused"] {
            assert!(matches!(settle(&m, &Found::Record(record("mv", status, m.sent_at)), false, m.sent_at), Some(Over::Record(_))));
        }
        assert_eq!(settle(&m, &Found::Record(record("another", "done", m.sent_at)), true, later), None);
        assert_eq!(settle(&m, &Found::Unread, true, later), None);
    }

    #[test]
    fn no_record_means_nothing_sent_only_after_2_minutes_and_another_look_at_the_rosters() {
        let m = claim();
        assert_eq!(settle(&m, &Found::NoRecord, true, m.sent_at + NOT_SENT_AFTER - 1), None);
        assert_eq!(settle(&m, &Found::NoRecord, false, m.sent_at + 60 * MINUTE), None, "the rosters weren't read");
        assert!(matches!(settle(&m, &Found::NoRecord, true, m.sent_at + NOT_SENT_AFTER), Some(Over::Nothing(_))));
        assert_eq!(settle(&m, &Found::NoRecord, true, m.sent_at - 60 * MINUTE), None, "a clock set back");
    }

    #[test]
    fn a_move_pushed_off_a_full_list_isnt_taken_for_unsent() {
        let m = claim();
        assert_eq!(find(&m, &list(vec![])), Found::NoRecord);
        let newer: Vec<_> = (0..8).map(|i| record(&format!("n{i}"), "done", m.sent_at + MINUTE)).collect();
        assert_eq!(find(&m, &list(newer.clone())), Found::Unread);
        let mut some_older = newer;
        some_older[7] = record("old", "done", m.sent_at - 60 * MINUTE);
        assert_eq!(find(&m, &list(some_older)), Found::NoRecord);
        assert!(matches!(find(&m, &list(vec![record("mv", "done", m.sent_at)])), Found::Record(_)));
    }

    #[test]
    fn a_refusal_counts_only_when_no_earlier_try_was_lost() {
        let refused = |m: &str| Err(ActionError::Refused { status: 400, code: "bad_request".into(), message: m.into() });
        let scope = || Err(ActionError::MissingScope { scope: Scope::Roster, message: String::new() });
        assert_eq!(sent(scope(), false, Counts::default()), Some(Over::NoSwitch));
        assert_eq!(sent(scope(), true, Counts::default()), None);
        assert_eq!(
            sent(refused("Bub Carrington is on another team now."), false, Counts::default()),
            Some(Over::Nothing("Bub Carrington is on another team now. Nothing changed.".into()))
        );
        assert_eq!(
            sent(refused("Couldn’t read the league from ESPN. Nothing was sent."), false, Counts::default()),
            Some(Over::Nothing("Couldn’t read the league from ESPN. Nothing was sent.".into()))
        );
        assert_eq!(sent(refused("x"), true, Counts::default()), None);
        assert_eq!(sent(Err(ActionError::Uncertain("cut".into())), false, Counts::default()), None);
        assert_eq!(sent(Ok(record("mv", "unknown", 0)), false, Counts::default()), None);
        assert!(matches!(sent(Ok(record("mv", "pending", 0)), true, Counts::default()), Some(Over::Record(_))));
    }

    #[test]
    fn a_kept_move_is_the_same_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("sportsline-moves-{}", std::process::id()));
        let book = Book::Dir(dir.clone());
        assert_eq!(book.read().unwrap(), vec![]);
        book.write(&[claim()]).unwrap();
        assert_eq!(book.read().unwrap(), vec![claim()]);
        std::fs::write(dir.join(FILE), "{").unwrap();
        assert!(book.read().is_err());
        book.set_aside();
        assert_eq!(book.read().unwrap(), vec![]);
        assert!(Book::Closed.write(&[]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
