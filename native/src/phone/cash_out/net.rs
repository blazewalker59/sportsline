//! What a held sale asks of the server: send it, read its record, read Kalshi's position.

use std::cell::Cell;
use std::time::Duration;

use serde_json::{Value, json};

use super::sale::{Found, SEND_WITHIN, Sale, now};
use crate::api::Client;
use crate::api::accounts::Predictions;
use crate::api::actions::{self, ActionError, CashOut, Raw, Transport, new_key};
use crate::config::PRODUCTION_URL;
use crate::log;

#[derive(Clone, Debug)]
pub enum Ask {
    /// Sell. Only for a sale already written down.
    Send(Sale),
    Read(String),
    /// Have the server read Kalshi, then read what's held: for a sale being unlocked, or after one.
    Position(Option<String>),
}

pub enum Answer {
    /// `lost`: a try before the last had no answer.
    Sent {
        id: String,
        result: Result<CashOut, ActionError>,
        lost: bool,
    },
    Read {
        id: String,
        found: Found,
    },
    Position {
        id: Option<String>,
        /// The server had just read Kalshi, rather than told us to wait.
        just_read: bool,
        result: Result<Box<Predictions>, String>,
    },
}

/// Where a build may ask for prices and sell: an iPhone's released build only on Sportsline itself, and every
/// other build (the simulator, this Mac, a development build) only on a server on this Mac.
pub fn may_sell(base: &str) -> bool {
    let released = cfg!(all(target_os = "ios", not(target_abi = "sim"), not(debug_assertions)));
    sells_on(base, released)
}

fn sells_on(base: &str, released: bool) -> bool {
    if released { base == PRODUCTION_URL } else { local(base) }
}

fn local(base: &str) -> bool {
    let host = base.split_once("://").map_or("", |(_, rest)| rest).split('/').next().unwrap_or_default();
    let name = host.strip_prefix("[::1]").map(|_| "localhost").unwrap_or_else(|| host.split(':').next().unwrap_or_default());
    base.starts_with("http://") && matches!(name, "127.0.0.1" | "localhost") && !host.contains('@')
}

pub const NOT_LOCAL: &str = "Cash out isn’t available here.";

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

fn send<T: Transport>(to: &T, s: &Sale) -> (Result<CashOut, ActionError>, bool) {
    let t = Timely { to, until: s.sent_at + SEND_WITHIN, lost: Cell::new(false) };
    let body = json!({ "cashOutId": s.cash_out_id, "quoteId": s.quote_id, "minProceeds": s.min_proceeds });
    let r = actions::post(&t, &format!("/api/v1/predictions/{}/cash-out", s.prediction_id), &s.key, &body)
        .and_then(|v| v.and_then(|v| serde_json::from_value(v).ok()).ok_or_else(|| ActionError::Uncertain("unreadable answer".into())));
    (r, t.lost.get())
}

pub fn run(client: &Client, ask: Ask) -> Answer {
    match ask {
        Ask::Send(s) if !may_sell(&client.base) => Answer::Sent { id: s.cash_out_id, result: Err(refusal()), lost: false },
        Ask::Send(s) => {
            let (result, lost) = send(client, &s);
            log::info(
                "cash-out",
                format!("sent {}: {}", s.cash_out_id, result.as_ref().map_or_else(|e| format!("{e:?}"), |c| c.status.clone())),
            );
            Answer::Sent { id: s.cash_out_id, result, lost }
        }
        Ask::Read(id) => {
            use crate::api::Error::Api;
            let found = match client.cash_out_status(&id) {
                Ok(c) => Found::Record(c),
                // The server's words for an id it has nothing under (400 today).
                Err(Api { status: 400 | 404, message, .. }) if message.starts_with("No such cash out") => Found::NoRecord,
                Err(e) => Found::Unread(e.user_message()),
            };
            Answer::Read { id, found }
        }
        Ask::Position(id) => {
            let asked = actions::post(client, "/api/v1/predictions/sync", &new_key(), &json!({}));
            let just_read = asked.is_ok();
            let result = match asked {
                // Asked too often, or a server that can't be asked: what it last read may do.
                Ok(_) | Err(ActionError::RateLimited { .. } | ActionError::Refused { status: 404, .. }) => {
                    client.predictions().map(Box::new).map_err(|e| e.user_message())
                }
                Err(ActionError::Uncertain(_)) => Err("Couldn’t reach Sportsline. Check your connection.".into()),
                Err(e) => Err(e.user_message()),
            };
            Answer::Position { id, just_read, result }
        }
    }
}

pub fn refusal() -> ActionError {
    ActionError::Refused { status: 0, code: "not_local".into(), message: NOT_LOCAL.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Answers in turn, and keeps every request.
    struct Fake(RefCell<Vec<Result<Raw, String>>>, RefCell<Vec<(String, String)>>);

    impl Transport for Fake {
        fn post(&self, _: &str, key: &str, body: &Value) -> Result<Raw, String> {
            self.1.borrow_mut().push((key.into(), body.to_string()));
            self.0.borrow_mut().remove(0)
        }
        fn sleep(&self, _: Duration) {}
    }

    fn raw(status: u16, body: Value) -> Result<Raw, String> {
        Ok(Raw { status, retry_after: None, body: body.to_string() })
    }

    fn sale(sent_at: i64) -> Sale {
        serde_json::from_value(json!({
            "viewer": "v1", "predictionId": "p", "title": "t", "side": "yes", "combo": false, "cashOutId": "co", "key": "key-1234",
            "quoteId": "q", "count": 10, "held": 20, "price": 0.22, "minProceeds": 2, "sentAt": sent_at
        }))
        .unwrap()
    }

    #[test]
    fn a_lost_answer_is_asked_for_again_with_the_same_key_and_body() {
        let scope = json!({ "error": { "code": "missing_scope", "message": "", "scope": "trade" } });
        let f = Fake(RefCell::new(vec![Err("cut".into()), raw(403, scope)]), Default::default());
        let (r, lost) = send(&f, &sale(now()));
        assert!(matches!(r, Err(ActionError::MissingScope { .. })) && lost, "the first may have sold");
        let sent = f.1.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
    }

    #[test]
    fn nothing_is_sent_or_resent_after_a_minute() {
        let f = Fake(Default::default(), Default::default());
        let (r, lost) = send(&f, &sale(now() - SEND_WITHIN - 1));
        assert!(matches!(r, Err(ActionError::Uncertain(_))) && !lost);
        assert!(f.1.borrow().is_empty());
    }

    #[test]
    fn a_released_iphone_build_sells_only_on_sportsline() {
        assert!(sells_on("https://sportsline.dev", true));
        for no in [
            "http://127.0.0.1:8799",
            "http://sportsline.dev",
            "https://sportsline.dev.example.com",
            "https://sportsline.dev@example.com",
            "",
        ] {
            assert!(!sells_on(no, true), "{no}");
        }
        assert!(!sells_on("https://sportsline.dev", false), "no other build ever does");
        assert!(sells_on("http://127.0.0.1:8799", false));
        assert!(!may_sell("https://sportsline.dev"), "this one is a Mac's");
    }

    #[test]
    fn only_a_server_on_this_mac() {
        for ok in ["http://127.0.0.1:8799", "http://localhost:8799/", "http://[::1]:8799"] {
            assert!(local(ok), "{ok}");
        }
        for no in [
            "https://sportsline.dev",
            "http://127.0.0.1.example.com",
            "http://localhost@example.com",
            "http://localhost:80@example.com",
            "http://192.168.1.4:8799",
            "https://localhost",
            "",
        ] {
            assert!(!local(no), "{no}");
        }
    }
}
