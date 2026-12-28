//! What the Lineup asks of the server: read one, send a change, and look for what became of it.

use super::Board;
use super::record::{Kept, LineupChange, now};
use crate::api::actions::{ActionError, Transport};
use crate::api::{Client, Error};
use crate::log;
use crate::phone::moves::net::{deliver, local};

#[derive(Clone, Debug)]
pub enum Ask {
    /// `period`: None is now's, by ESPN's own idea of it.
    Read {
        league_id: String,
        period: Option<i64>,
    },
    /// A day for Quick lineup (quick.rs), by its sheet's id.
    Look {
        id: String,
        league_id: String,
        period: i64,
    },
    /// Only for a change already written down.
    Send(Kept),
    Follow {
        league_id: String,
        id: String,
    },
}

pub enum Answer {
    Read {
        league_id: String,
        period: Option<i64>,
        asked_at: i64,
        result: Result<Board, Error>,
    },
    Looked {
        id: String,
        period: i64,
        result: Result<Board, Error>,
    },
    /// `lost`: a try before the last had no answer.
    Sent {
        id: String,
        result: Result<LineupChange, ActionError>,
        lost: bool,
    },
    /// None: the server has no such change.
    Followed {
        id: String,
        result: Result<Option<LineupChange>, Error>,
    },
}

fn send<T: Transport>(to: &T, k: &Kept) -> (Result<LineupChange, ActionError>, bool) {
    deliver(to, k.sent_at, &format!("/api/v1/fantasy/{}/lineup", k.league_id), &k.key, &k.body())
}

pub fn run(client: &Client, ask: Ask) -> Answer {
    match ask {
        Ask::Read { league_id, period } => {
            let asked_at = now();
            let on = period.map(|p| p.to_string());
            let query: Vec<(&str, &str)> = on.iter().map(|p| ("period", p.as_str())).collect();
            let result = client.get(&format!("/api/v1/fantasy/{league_id}/lineup"), &query);
            Answer::Read { league_id, period, asked_at, result }
        }
        Ask::Look { id, league_id, period } => {
            let on = period.to_string();
            let result = client.get(&format!("/api/v1/fantasy/{league_id}/lineup"), &[("period", on.as_str())]);
            Answer::Looked { id, period, result }
        }
        Ask::Send(k) if cfg!(debug_assertions) && !local(&client.base) => {
            let message = "A development build only changes a Lineup against a server on this Mac.".into();
            Answer::Sent { id: k.id, result: Err(ActionError::Refused { status: 0, code: "not_local".into(), message }), lost: false }
        }
        Ask::Send(k) => {
            let (result, lost) = send(client, &k);
            log::info("lineup", format!("sent {}: {}", k.id, result.as_ref().map_or_else(|e| format!("{e:?}"), |r| r.status.clone())));
            Answer::Sent { id: k.id, result, lost }
        }
        Ask::Follow { league_id, id } => {
            let result = match client.get(&format!("/api/v1/fantasy/{league_id}/lineup/changes/{id}"), &[]) {
                Ok(r) => Ok(Some(r)),
                Err(Error::Api { status: 404, .. }) => Ok(None),
                Err(e) => Err(e),
            };
            Answer::Followed { id, result }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::record::tests::kept;
    use super::*;
    use crate::api::actions::Raw;
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::time::Duration;

    struct Fake(RefCell<Vec<Result<Raw, String>>>, RefCell<Vec<(String, String, Value)>>);

    impl Transport for Fake {
        fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
            self.1.borrow_mut().push((path.into(), key.into(), body.clone()));
            self.0.borrow_mut().remove(0)
        }
        fn sleep(&self, _: Duration) {}
    }

    #[test]
    fn a_lost_answer_is_asked_for_again_with_the_same_key_and_body() {
        let done = json!({ "id": "ch", "period": { "period": 67, "date": "2026-12-25" }, "status": "done", "reason": null });
        let ok = Raw { status: 200, retry_after: None, body: done.to_string() };
        let f = Fake(RefCell::new(vec![Err("cut".into()), Ok(ok)]), Default::default());
        let (r, lost) = send(&f, &Kept { sent_at: now(), ..kept() });
        assert!(r.unwrap().status == "done" && lost);
        let sent = f.1.borrow();
        assert_eq!((sent.len(), &sent[0]), (2, &sent[1]));
        assert_eq!(sent[0].0, "/api/v1/fantasy/l1/lineup");
        let moves = json!([{ "espnId": 1, "toSlotId": 12 }, { "espnId": 2, "toSlotId": 3 }]);
        assert_eq!(sent[0].2, json!({ "changeId": "ch", "period": 67, "revision": "r1", "landsOn": 67, "moves": moves }));
    }

    #[test]
    fn nothing_is_sent_a_minute_after_the_tap() {
        let f = Fake(Default::default(), Default::default());
        let (r, _) = send(&f, &Kept { sent_at: now() - 61_000, ..kept() });
        assert!(matches!(r, Err(ActionError::Uncertain(_))) && f.1.borrow().is_empty());
    }
}
