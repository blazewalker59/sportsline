//! A Lineup change once it's tapped: written down before it's sent, and keeping its league from
//! another until it's known how it came out (docs/design/iphone.md, "ROSTER"). Pure: time is passed in.

use serde::{Deserialize, Serialize};

use super::Change;
use super::board::{Period, Step};
use crate::api::actions::{ActionError, LandsOn};
pub use crate::phone::moves::record::{MINUTE, NOT_SENT_AFTER, SECOND, SENDING_FOR, now};

/// Asked about after 3 seconds, then every 10, then, past the server's own wait, each minute.
const FIRST_LOOK: i64 = 3 * SECOND;
const LOOK_EVERY: i64 = 10 * SECOND;
const LOOK_FOR: i64 = 3 * MINUTE;
const THEN_EVERY: i64 = MINUTE;

pub const FILE: &str = "lineup-changes.json";

/// One change, as it's kept. No token is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// Whose it is: another Viewer signed in here neither sees nor asks about it.
    pub viewer: String,
    pub league_id: String,
    pub league: String,
    /// The change's id, which the server never sends to ESPN twice.
    pub id: String,
    pub key: String,
    pub period: i64,
    pub revision: String,
    /// When it lands, as the Viewer was shown.
    pub lands: LandsOn,
    pub moves: Vec<Step>,
    /// Who was picked up.
    pub who: String,
    pub sent_at: i64,
    /// A day of Quick lineup's (quick.rs).
    #[serde(default)]
    pub quick: bool,
}

impl Kept {
    pub fn change(&self) -> Change {
        Change { moves: self.moves.clone() }
    }

    /// What it did, or didn't: "Bub Carrington wasn’t moved".
    pub fn did(&self) -> &'static str {
        if self.quick { "set" } else { "moved" }
    }

    pub fn body(&self) -> serde_json::Value {
        serde_json::json!({
            "changeId": self.id, "period": self.period, "revision": self.revision, "landsOn": self.lands.period, "moves": self.moves
        })
    }

    /// Since it was sent; a clock set back since counts as none.
    pub fn age(&self, now: i64) -> i64 {
        (now - self.sent_at).max(0)
    }

    /// When it's next asked about, the last time at `last`.
    pub fn next_look(&self, looks: usize, last: Option<i64>, now: i64) -> i64 {
        let Some(last) = last else { return now };
        let gap = match looks {
            0 => FIRST_LOOK,
            _ if self.age(now) < LOOK_FOR => LOOK_EVERY,
            _ => THEN_EVERY,
        };
        (last + gap).min(now + gap)
    }
}

/// `LineupChange`: the server's record of one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineupChange {
    pub id: String,
    pub period: Period,
    /// sending | done | refused | unknown
    pub status: String,
    pub reason: Option<String>,
}

/// How a change came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    Done,
    /// It wasn't made, or it can't be known, and why.
    Not(String),
    /// "Can make roster moves" is off for this iPhone, so nothing went.
    NoSwitch,
}

/// What its record says; None: still not known.
pub fn recorded(k: &Kept, r: &LineupChange, now: i64) -> Option<Over> {
    if r.id != k.id {
        return None;
    }
    match r.status.as_str() {
        "done" => Some(Over::Done),
        "refused" => Some(Over::Not(r.reason.clone().unwrap_or_else(|| "ESPN refused it.".into()))),
        // The Lineup was changed some other way since: the server has stopped looking.
        "unknown" if k.age(now) >= NOT_SENT_AFTER => r.reason.clone().map(Over::Not),
        _ => None,
    }
}

/// What asking about it says. No record means it was never sent, once the server would have given up on
/// the request.
pub fn followed(k: &Kept, r: Option<&LineupChange>, now: i64) -> Option<Over> {
    match r {
        Some(r) => recorded(k, r, now),
        None => (k.age(now) >= NOT_SENT_AFTER).then(|| Over::Not("It never reached ESPN.".into())),
    }
}

/// The server's own refusals of a change. It gives them only once it has looked for a record under the
/// same key and id, so one after a lost try is true of the first too. A 401, 403 or 429 comes before that.
fn of_the_change(e: &ActionError) -> bool {
    matches!(e, ActionError::Conflict { code, .. } if code == "player_locked" || code == "lineup_changed")
}

/// What the answer to sending it says; None: ask about it. `lost`: an earlier try had no answer, so a
/// refusal of a later one doesn't always say what became of the first.
pub fn sent(k: &Kept, r: &Result<LineupChange, ActionError>, lost: bool, now: i64) -> Option<Over> {
    match r {
        Ok(r) => recorded(k, r, now),
        Err(ActionError::Uncertain(_)) => None,
        Err(e) if lost && !of_the_change(e) => None,
        Err(ActionError::MissingScope { .. }) => Some(Over::NoSwitch),
        Err(e) => Some(Over::Not(e.user_message())),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn kept() -> Kept {
        Kept {
            viewer: "v1".into(),
            league_id: "l1".into(),
            league: "Work League".into(),
            id: "ch".into(),
            key: "key-1234".into(),
            period: 67,
            revision: "r1".into(),
            lands: LandsOn { period: 67, date: "2026-12-25".parse().ok(), is_now: true },
            moves: vec![Step { man: 1, to: 12 }, Step { man: 2, to: 3 }],
            who: "Bub Carrington".into(),
            sent_at: 0,
            quick: false,
        }
    }

    fn record(status: &str, reason: Option<&str>) -> LineupChange {
        LineupChange { id: "ch".into(), period: Period { id: 67, date: None }, status: status.into(), reason: reason.map(Into::into) }
    }

    #[test]
    fn a_200_is_only_done_when_it_says_so() {
        let k = kept();
        let sent = |status, reason| sent(&k, &Ok(record(status, reason)), false, SECOND);
        assert_eq!(sent("done", None), Some(Over::Done));
        assert_eq!(sent("refused", Some("Full.")), Some(Over::Not("Full.".into())));
        assert_eq!(sent("sending", None), None);
        assert_eq!(sent("unknown", None), None);
        assert_eq!(sent("a new one", None), None);
    }

    #[test]
    fn a_refusal_after_a_lost_try_says_nothing_of_the_first() {
        let no = || Err(ActionError::Refused { status: 429, code: "rate_limited".into(), message: "Changed.".into() });
        assert_eq!(sent(&kept(), &no(), true, SECOND), None);
        let its = Err(ActionError::Conflict { code: "lineup_changed".into(), message: "Changed.".into() });
        assert_eq!(sent(&kept(), &its, true, SECOND), Some(Over::Not("Changed.".into())), "it looked for the first");
        assert_eq!(sent(&kept(), &no(), false, SECOND), Some(Over::Not("Changed.".into())));
        assert_eq!(sent(&kept(), &Err(ActionError::Uncertain("cut".into())), false, SECOND), None);
    }

    #[test]
    fn no_record_is_never_sent_only_after_two_minutes() {
        assert_eq!(followed(&kept(), None, NOT_SENT_AFTER - 1), None);
        assert!(matches!(followed(&kept(), None, NOT_SENT_AFTER), Some(Over::Not(_))));
        // Nor is one that can't be told, until the server stops looking.
        let r = record("unknown", Some("Changed since."));
        assert_eq!(followed(&kept(), Some(&r), MINUTE), None);
        assert_eq!(followed(&kept(), Some(&r), NOT_SENT_AFTER), Some(Over::Not("Changed since.".into())));
    }

    #[test]
    fn its_asked_about_at_the_servers_pace() {
        let k = kept();
        assert_eq!(k.next_look(0, None, 5), 5);
        assert_eq!(k.next_look(0, Some(1000), 1000), 1000 + FIRST_LOOK);
        assert_eq!(k.next_look(1, Some(4000), 4000), 4000 + LOOK_EVERY);
        let late = 4 * MINUTE;
        assert_eq!(k.next_look(20, Some(late), late), late + THEN_EVERY);
    }
}
