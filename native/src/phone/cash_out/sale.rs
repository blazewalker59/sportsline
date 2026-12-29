//! A sale once it's been held for: written down before it's sent, read until its record settles,
//! and locking its Prediction meanwhile (docs/design/iphone-cash-out.md). Pure: time is passed in,
//! in milliseconds since 1970 by the phone's clock, so it means the same after a restart.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::api::accounts::{Prediction, Predictions};
use crate::api::actions::{ActionError, CashOut};

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
/// The first reads after an answer is lost, then every [`READ_EVERY`] (the web's).
const FIRST_READS: [i64; 4] = [SECOND, 2 * SECOND, 4 * SECOND, 8 * SECOND];
const READ_EVERY: i64 = 15 * SECOND;
/// "Checking with Kalshi" until then, "Couldn't confirm" after (the web's).
pub const CHECK_FOR: i64 = 5 * MINUTE;
/// How often it's read after that, while it's on screen.
const SLOW_READS: i64 = MINUTE;
/// No record means nothing was sent only once the server would have given up on the request.
pub const NOT_SENT_AFTER: i64 = 2 * MINUTE;
/// The Viewer can't unlock it sooner.
pub const UNLOCK_AFTER: i64 = 15 * MINUTE;
/// How old the position shown may be when it's unlocked.
pub const POSITION_GOOD_FOR: i64 = MINUTE;
/// An unlocked sale's record is still read this long, this often.
const READ_ON: i64 = 24 * 60 * MINUTE;
const READ_ON_EVERY: i64 = 5 * MINUTE;
/// A sale is never sent, or sent again, later than this after the hold: well inside
/// [`NOT_SENT_AFTER`], so "nothing was sold" can't be said of one still to go out.
pub const SEND_WITHIN: i64 = MINUTE;
/// Sending, retries and all, is over by now even if its answer never comes back to the screen.
pub const SENDING_FOR: i64 = SEND_WITHIN + 30 * SECOND;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// One sale, as it's kept. No token is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sale {
    /// Whose it is: another Viewer signed in here neither sees nor asks about it.
    pub viewer: String,
    pub prediction_id: String,
    pub title: String,
    pub side: String,
    pub combo: bool,
    pub cash_out_id: String,
    pub key: String,
    pub quote_id: String,
    pub count: f64,
    /// Contracts held when it was sent.
    pub held: f64,
    pub price: f64,
    pub min_proceeds: f64,
    pub sent_at: i64,
    /// When the Viewer said they'd checked Kalshi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at: Option<i64>,
    /// How it came out has been said over another screen. It's said once; its row stays until it's opened.
    #[serde(default)]
    pub told: bool,
}

impl Sale {
    /// Since it was held for; a clock set back since counts as none.
    pub fn age(&self, now: i64) -> i64 {
        (now - self.sent_at).max(0)
    }

    pub fn can_unlock(&self, now: i64) -> bool {
        self.age(now) >= UNLOCK_AFTER
    }

    /// When its record is next read: `reads` so far since its answer was lost or the app opened, the
    /// last at `last`. None: not until the app opens again.
    pub fn next_read(&self, reads: usize, last: Option<i64>, on_screen: bool, now: i64) -> Option<i64> {
        let Some(last) = last else { return Some(now) };
        let gap = match self.unlocked_at {
            Some(at) if now - at >= READ_ON => return None,
            Some(_) => READ_ON_EVERY,
            None if self.age(now) < CHECK_FOR => FIRST_READS.get(reads).copied().unwrap_or(READ_EVERY),
            None if on_screen => SLOW_READS,
            None => return None,
        };
        // A clock set back must not put it off.
        Some((last + gap).min(now + gap))
    }

    /// An unlocked one, read long enough.
    pub fn forgotten(&self, now: i64) -> bool {
        self.unlocked_at.is_some_and(|at| now - at >= READ_ON)
    }
}

/// How a sale came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    /// Its record: sold, partly, not sold, or refused by Kalshi.
    Record(CashOut),
    /// Nothing was sent to Kalshi, and why.
    Nothing(String),
    /// The price moved or ran out first, so nothing was sent.
    Moved(String),
    /// "Can cash out" is off for this iPhone, so nothing was sent.
    NoSwitch,
}

/// The cash out's record, as read.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Record(CashOut),
    /// The server has none under its id.
    NoRecord,
    /// Couldn't be read: that says nothing.
    Unread(String),
}

/// What a read settles; None: still not known. A Combo still being quoted was never accepted.
pub fn settle(sale: &Sale, found: &Found, now: i64) -> Option<Over> {
    let unsent = match found {
        Found::Record(c) if c.id != sale.cash_out_id => return None,
        Found::Record(c) => match c.status.as_str() {
            "filled" | "partial" | "unfilled" | "failed" | "expired" => return Some(Over::Record(c.clone())),
            "quoting" => true,
            _ => false,
        },
        Found::NoRecord => true,
        Found::Unread(_) => false,
    };
    (unsent && sale.age(now) >= NOT_SENT_AFTER).then(|| Over::Nothing("The sale never reached Kalshi. Nothing was sold.".into()))
}

/// What the answer to sending it settles; None: read its record. `lost`: an earlier try had no
/// answer, so a refusal of a later one doesn't say what became of the first.
pub fn sent(r: Result<CashOut, ActionError>, lost: bool) -> Option<Over> {
    match r {
        Ok(c) => (!c.in_flight() && c.status != "quoting").then_some(Over::Record(c)),
        // The server's own word that nothing was sent, kept for its key.
        Err(ActionError::Conflict { code, message }) => Some(Over::Moved(match code.as_str() {
            "price_moved" => "The price moved before it sold. Nothing was sold.".into(),
            "quote_expired" => "That price expired before it sold. Nothing was sold.".into(),
            _ => message,
        })),
        Err(ActionError::Uncertain(_)) => None,
        Err(_) if lost => None,
        // Under its id already: only its record says how it went.
        Err(ActionError::Refused { message, .. }) if message.contains("already") => None,
        Err(ActionError::MissingScope { .. }) => Some(Over::NoSwitch),
        Err(e) => {
            let why = e.user_message();
            Some(Over::Nothing(if why.contains("othing was") { why } else { format!("{why} Nothing was sold.") }))
        }
    }
}

/// What Kalshi's position says about a sale that couldn't be confirmed.
pub fn reckon(sale: &Sale, shown: f64) -> &'static str {
    let near = |a: f64, b: f64| (a - b).abs() < 0.005;
    if near(shown, sale.held - sale.count) {
        "It probably sold."
    } else if near(shown, sale.held) {
        "It probably didn’t sell."
    } else if shown < sale.held {
        "Some of it may have sold."
    } else {
        "That doesn’t say whether it sold."
    }
}

/// Contracts held in Kalshi's latest read, or why that can't be trusted.
pub fn position(sale: &Sale, p: &Predictions, just_read: bool, now: i64) -> Result<f64, String> {
    let c = p.connection.as_ref().ok_or("Kalshi isn’t linked, so Sportsline can’t read what you hold.")?;
    if c.status != "ok" || c.last_error.is_some() {
        return Err("Kalshi couldn’t be read just now.".into());
    }
    let read = c.synced_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
    if !just_read && !read.is_some_and(|at| at > sale.sent_at && now - at < POSITION_GOOD_FOR) {
        return Err("Sportsline has just read Kalshi a few times. Try again in a minute.".into());
    }
    let held = |x: &&Prediction| x.id == sale.prediction_id && x.status == "open" && x.side == sale.side;
    Ok(p.predictions.iter().find(held).map_or(0.0, |x| x.contracts))
}

// ---------------------------------------------------------------- Where they're kept

/// The file the sales are kept in.
#[derive(Clone, Debug, Default)]
pub enum Book {
    /// Nowhere: nothing can be sold.
    #[default]
    Closed,
    /// The demo's, which sells nothing.
    Demo,
    Dir(PathBuf),
}

const FILE: &str = "sales.json";

impl Book {
    /// The kept sales. `Err`: there's a file, and it can't be read.
    pub fn read(&self) -> io::Result<Vec<Sale>> {
        let Book::Dir(dir) = self else { return Ok(vec![]) };
        match std::fs::read(dir.join(FILE)) {
            Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    /// Keep exactly these. Once it returns they're on disk, whole, whatever happens to the app or the phone.
    pub fn write(&self, sales: &[Sale]) -> io::Result<()> {
        match self {
            Book::Closed => Err(io::Error::other("nowhere to keep it")),
            Book::Demo => Ok(()),
            Book::Dir(dir) => write(dir, sales),
        }
    }

    /// Set aside a file that can't be read, so the next sale has somewhere to go.
    pub fn set_aside(&self) {
        if let Book::Dir(dir) = self {
            let _ = std::fs::rename(dir.join(FILE), dir.join("sales.unreadable.json"));
        }
    }
}

fn write(dir: &Path, sales: &[Sale]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let (tmp, file) = (dir.join("sales.json.tmp"), dir.join(FILE));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(sales).map_err(io::Error::other)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, &file)?;
    // The rename itself, too.
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sale() -> Sale {
        Sale {
            viewer: "v1".into(),
            prediction_id: "p".into(),
            title: "Toronto vs Detroit Winner?".into(),
            side: "yes".into(),
            combo: false,
            cash_out_id: "co".into(),
            key: "key-1234".into(),
            quote_id: "q".into(),
            count: 60.0,
            held: 120.0,
            price: 0.5,
            min_proceeds: 28.8,
            sent_at: 1_000_000,
            unlocked_at: None,
            told: false,
        }
    }

    fn record(status: &str) -> CashOut {
        serde_json::from_value(serde_json::json!({
            "id": "co", "status": status, "kind": "single", "side": "yes", "count": 60, "filledCount": 60,
            "avgPriceDollars": 0.5, "feesDollars": 1.05, "quote": null, "error": null
        }))
        .unwrap()
    }

    #[test]
    fn reads_at_1_2_4_8_then_every_15_seconds_then_every_minute_on_screen() {
        let s = sale();
        let (mut at, mut reads, mut seen) = (s.sent_at, 0, vec![]);
        while s.age(at) < CHECK_FOR {
            at = s.next_read(reads, Some(at), false, at).unwrap();
            reads += 1;
            seen.push((at - s.sent_at) / SECOND);
        }
        assert_eq!(seen[..7], [1, 3, 7, 15, 30, 45, 60]);
        assert_eq!(*seen.last().unwrap(), 300);
        assert_eq!(s.next_read(reads, Some(at), false, at), None, "off screen it waits for the app to open");
        assert_eq!(s.next_read(reads, Some(at), true, at), Some(at + MINUTE));
        assert_eq!(s.next_read(0, None, false, at), Some(at), "opening the app reads at once");
        let mut u = sale();
        u.unlocked_at = Some(at);
        assert_eq!(u.next_read(3, Some(at), false, at), Some(at + 5 * MINUTE));
        assert!(!u.forgotten(at + 23 * 60 * MINUTE) && u.forgotten(at + 24 * 60 * MINUTE));
    }

    #[test]
    fn a_clock_set_back_neither_unlocks_it_nor_stops_the_reads() {
        let s = sale();
        let back = s.sent_at - 60 * MINUTE;
        assert!(!s.can_unlock(back));
        assert_eq!(settle(&s, &Found::NoRecord, back), None);
        assert_eq!(s.next_read(9, Some(s.sent_at), false, back), Some(back + 15 * SECOND));
    }

    #[test]
    fn unlocks_only_from_15_minutes() {
        let s = sale();
        assert!(!s.can_unlock(s.sent_at + UNLOCK_AFTER - 1));
        assert!(s.can_unlock(s.sent_at + UNLOCK_AFTER));
    }

    #[test]
    fn no_record_means_nothing_sent_only_after_2_minutes() {
        let s = sale();
        for f in [Found::NoRecord, Found::Record(record("quoting"))] {
            assert_eq!(settle(&s, &f, s.sent_at + NOT_SENT_AFTER - 1), None);
            assert!(matches!(settle(&s, &f, s.sent_at + NOT_SENT_AFTER), Some(Over::Nothing(_))));
        }
        let later = s.sent_at + 60 * MINUTE;
        for status in ["placing", "accepted", "unknown", "something new"] {
            assert_eq!(settle(&s, &Found::Record(record(status)), later), None, "{status}");
        }
        assert_eq!(settle(&s, &Found::Unread("offline".into()), later), None);
        assert!(matches!(settle(&s, &Found::Record(record("filled")), s.sent_at), Some(Over::Record(_))));
        let other = CashOut { id: "another".into(), ..record("filled") };
        assert_eq!(settle(&s, &Found::Record(other), later), None);
    }

    #[test]
    fn a_refusal_counts_only_when_no_earlier_try_was_lost() {
        let refused = |m: &str| Err(ActionError::Refused { status: 400, code: "bad_request".into(), message: m.into() });
        let scope = || Err(ActionError::MissingScope { scope: crate::api::actions::Scope::Trade, message: String::new() });
        assert_eq!(sent(scope(), false), Some(Over::NoSwitch));
        assert_eq!(sent(scope(), true), None);
        for e in [ActionError::Unauthorized, ActionError::RateLimited { message: String::new(), retry_after: None }] {
            assert!(matches!(sent(Err(e.clone()), false), Some(Over::Nothing(_))));
            assert_eq!(sent(Err(e), true), None);
        }
        assert_eq!(
            sent(refused("No one’s buying this right now."), false),
            Some(Over::Nothing("No one’s buying this right now. Nothing was sold.".into()))
        );
        assert_eq!(sent(refused("No one’s buying this right now."), true), None);
        assert_eq!(sent(refused("This cash out was already sent."), false), None);
        assert_eq!(sent(Err(ActionError::Uncertain("cut".into())), false), None);
        for status in ["placing", "accepted", "unknown", "quoting"] {
            assert_eq!(sent(Ok(record(status)), false), None, "{status}");
        }
        let moved = ActionError::Conflict { code: "price_moved".into(), message: String::new() };
        assert!(matches!(sent(Err(moved), true), Some(Over::Moved(_))), "the server kept that answer for its key");
    }

    #[test]
    fn the_position_says_what_probably_happened() {
        let s = sale();
        assert_eq!(reckon(&s, 60.0), "It probably sold.");
        assert_eq!(reckon(&s, 120.0), "It probably didn’t sell.");
        assert_eq!(reckon(&s, 95.0), "Some of it may have sold.");
        assert_eq!(reckon(&s, 150.0), "That doesn’t say whether it sold.");
    }

    #[test]
    fn an_old_or_failed_read_of_kalshi_isnt_a_position() {
        let s = sale();
        let now = s.sent_at + 20 * MINUTE;
        let read = |ago: i64, status: &str, trouble: Option<&str>| -> Predictions {
            let at = chrono::DateTime::from_timestamp_millis(now - ago).unwrap().to_rfc3339();
            serde_json::from_value(serde_json::json!({
                "linked": true, "predictions": [],
                "connection": { "status": status, "lastError": trouble, "syncedAt": at }
            }))
            .unwrap()
        };
        assert_eq!(position(&s, &read(2 * MINUTE, "ok", None), true, now), Ok(0.0), "gone from the list: none held");
        assert!(position(&s, &read(2 * MINUTE, "ok", None), false, now).is_err());
        assert_eq!(position(&s, &read(20 * SECOND, "ok", None), false, now), Ok(0.0));
        assert!(position(&s, &read(0, "error", Some("503")), true, now).is_err());
        assert!(position(&s, &read(0, "ok", Some("Kalshi asked us to slow down; the rest syncs shortly.")), true, now).is_err());
    }

    #[test]
    fn a_sale_is_kept_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let book = Book::Dir(dir.path().join("Sportsline"));
        assert_eq!(book.read().unwrap(), vec![]);
        book.write(&[sale()]).unwrap();
        assert_eq!(book.read().unwrap(), vec![sale()]);
        // Stopped partway through the next one: the last whole one is still what's read.
        std::fs::write(dir.path().join("Sportsline/sales.json.tmp"), b"[{\"viewer\":").unwrap();
        assert_eq!(book.read().unwrap(), vec![sale()]);
        std::fs::write(dir.path().join("Sportsline/sales.json"), b"[{").unwrap();
        assert!(book.read().is_err());
        book.set_aside();
        assert_eq!(book.read().unwrap(), vec![]);
        assert!(Book::Closed.write(&[]).is_err());
        // Somewhere that can't be written.
        std::fs::write(dir.path().join("file"), b"").unwrap();
        assert!(Book::Dir(dir.path().join("file/Sportsline")).write(&[sale()]).is_err());
    }
}
