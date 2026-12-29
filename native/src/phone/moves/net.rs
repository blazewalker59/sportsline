//! What a confirmed move asks of the server: send it, and look for what became of it.

use std::cell::Cell;
use std::time::Duration;

use serde_json::{Value, json};

use super::record::{Move, SEND_WITHIN, now};
use crate::api::actions::{self, ActionError, AvailablePlayer, FantasyMove, MoveOptions, PlayersQuery, Raw, Transport, new_key};
use crate::api::{Client, Error};
use crate::log;

#[derive(Clone, Debug)]
pub enum Ask {
    /// Only for a move already written down.
    Send(Move),
    /// Have the server read ESPN's rosters, then read the league's moves.
    Look { league_id: String },
    /// The league's moves and the Viewer's roster, as stored.
    Read { league_id: String },
    /// Whether a Player is available in the league.
    Find { league_id: String, player_id: String, name: String },
}

pub enum Answer {
    /// `lost`: a try before the last had no answer.
    Sent {
        id: String,
        result: Result<FantasyMove, ActionError>,
        lost: bool,
    },
    /// `rosters`: ESPN's were read for this.
    Looked {
        league_id: String,
        rosters: bool,
        asked_at: i64,
        result: Result<MoveOptions, Error>,
    },
    Read {
        league_id: String,
        result: Result<MoveOptions, Error>,
    },
    Found {
        league_id: String,
        player_id: String,
        result: Result<Option<AvailablePlayer>, Error>,
    },
}

/// A server on this Mac: the only one a development build may send a move to.
pub fn local(base: &str) -> bool {
    let host = base.split_once("://").map_or("", |(_, rest)| rest).split('/').next().unwrap_or_default();
    let name = host.strip_prefix("[::1]").map(|_| "localhost").unwrap_or_else(|| host.split(':').next().unwrap_or_default());
    base.starts_with("http://") && matches!(name, "127.0.0.1" | "localhost") && !host.contains('@')
}

/// Sends nothing after `until`, however long iOS held the app still in between, and notes whether
/// any try went without an answer.
struct Timely<'a, T: Transport> {
    to: &'a T,
    until: i64,
    lost: Cell<bool>,
}

impl<T: Transport> Transport for Timely<'_, T> {
    fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
        if now() > self.until {
            return Err("too late to send".into());
        }
        let r = self.to.post(path, key, body);
        if r.as_ref().map_or(true, |raw| raw.status >= 500) {
            self.lost.set(true);
        }
        r
    }

    fn sleep(&self, d: Duration) {
        self.to.sleep(d)
    }
}

fn send<T: Transport>(to: &T, m: &Move) -> (Result<FantasyMove, ActionError>, bool) {
    let Some(draft) = m.draft() else {
        return (Err(ActionError::Refused { status: 0, code: "empty".into(), message: "Choose a player first.".into() }), false);
    };
    let body = draft.body(&m.id, m.lands.as_ref().map(|l| l.period));
    deliver(to, m.sent_at, &format!("/api/v1/fantasy/{}/moves", m.league_id), &m.key, &body)
}

/// Send what was written down at `kept_at`, and whether a try before the last had no answer.
pub fn deliver<T: Transport, R: serde::de::DeserializeOwned>(
    to: &T,
    kept_at: i64,
    path: &str,
    key: &str,
    body: &Value,
) -> (Result<R, ActionError>, bool) {
    let t = Timely { to, until: kept_at + SEND_WITHIN, lost: Cell::new(false) };
    let r = actions::post(&t, path, key, body)
        .and_then(|v| v.and_then(|v| serde_json::from_value(v).ok()).ok_or_else(|| ActionError::Uncertain("unreadable answer".into())));
    (r, t.lost.get())
}

pub fn run(client: &Client, ask: Ask) -> Answer {
    match ask {
        Ask::Send(m) if cfg!(debug_assertions) && !local(&client.base) => {
            let message = "A development build only makes roster moves against a server on this Mac.".into();
            Answer::Sent { id: m.id, result: Err(ActionError::Refused { status: 0, code: "not_local".into(), message }), lost: false }
        }
        Ask::Send(m) => {
            let (result, lost) = send(client, &m);
            log::info("moves", format!("sent {}: {}", m.id, result.as_ref().map_or_else(|e| format!("{e:?}"), |r| r.status.clone())));
            Answer::Sent { id: m.id, result, lost }
        }
        Ask::Look { league_id } => {
            let asked_at = now();
            let rosters = actions::post(client, "/api/v1/fantasy/sync", &new_key(), &json!({})).is_ok();
            let result = client.moves(&league_id);
            Answer::Looked { league_id, rosters, asked_at, result }
        }
        Ask::Read { league_id } => {
            let result = client.moves(&league_id);
            Answer::Read { league_id, result }
        }
        Ask::Find { league_id, player_id, name } => {
            let q = PlayersQuery { q: name, ..PlayersQuery::default() };
            let its = |p: &AvailablePlayer| p.player_id.as_ref() == Some(&player_id);
            let result = client.available_players(&league_id, &q).map(|d| d.tables.into_iter().flat_map(|t| t.players).find(its));
            Answer::Found { league_id, player_id, result }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::record::tests::claim;
    use super::*;
    use std::cell::RefCell;

    /// Answers in turn, and keeps every request.
    struct Fake(RefCell<Vec<Result<Raw, String>>>, RefCell<Vec<(String, String, String)>>);

    impl Transport for Fake {
        fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
            self.1.borrow_mut().push((path.into(), key.into(), body.to_string()));
            self.0.borrow_mut().remove(0)
        }
        fn sleep(&self, _: Duration) {}
    }

    fn raw(status: u16, body: Value) -> Result<Raw, String> {
        Ok(Raw { status, retry_after: None, body: body.to_string() })
    }

    #[test]
    fn a_lost_answer_is_asked_for_again_with_the_same_key_and_move() {
        let scope = json!({ "error": { "code": "missing_scope", "message": "", "scope": "roster" } });
        let f = Fake(RefCell::new(vec![Err("cut".into()), raw(403, scope)]), Default::default());
        let (r, lost) = send(&f, &Move { sent_at: now(), ..claim() });
        assert!(matches!(r, Err(ActionError::MissingScope { .. })) && lost, "the first may have gone through");
        let sent = f.1.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
        assert_eq!(sent[0].0, "/api/v1/fantasy/l1/moves");
        let body: Value = serde_json::from_str(&sent[0].2).unwrap();
        assert_eq!(
            body,
            json!({ "moveId": "mv", "kind": "claim", "add": { "espnId": 1, "name": "Bub Carrington" }, "dropId": 2, "bid": 4 })
        );
    }

    #[test]
    fn nothing_is_sent_or_resent_after_a_minute() {
        let f = Fake(Default::default(), Default::default());
        let (r, lost) = send(&f, &Move { sent_at: now() - SEND_WITHIN - 1, ..claim() });
        assert!(matches!(r, Err(ActionError::Uncertain(_))) && !lost);
        assert!(f.1.borrow().is_empty());
    }

    #[test]
    fn only_a_server_on_this_mac() {
        for ok in ["http://127.0.0.1:8799", "http://localhost:8799/", "http://[::1]:8799"] {
            assert!(local(ok), "{ok}");
        }
        for no in ["https://sportsline.dev", "http://127.0.0.1.example.com", "http://localhost:80@example.com", "https://localhost", ""] {
            assert!(!local(no), "{no}");
        }
    }
}
