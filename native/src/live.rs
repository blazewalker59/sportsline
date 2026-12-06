//! The `/live` WebSocket (docs/api-v1.md, "Live"): frames of TimelineEvents, a `ping` every
//! 25s, jittered backoff on any close, and a refetch of the gap after every reconnect (the Hub
//! never replays). Runs on its own thread; everything it learns goes to the UI as a `Response`.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::api::{Client, TimelineEvent};
use crate::backend::{self, Response};
use crate::log;

pub const PING_EVERY: Duration = Duration::from_secs(25);
const MAX_BACKOFF_MS: u64 = 30_000;

/// What the socket follows: the Scope shown (for the gap refetch) and its Follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub query: Option<crate::api::TimelineQuery>,
    pub follows: String,
}

/// The connection as the header shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Conn {
    /// Demo mode: no server.
    Demo,
    Connecting,
    Live,
    /// Lost; retrying (attempt n).
    Reconnecting(u32),
    /// Couldn't connect, with why.
    Offline(String),
}

/// The web app's backoff (useHubSocket.ts): doubling to 30s, then somewhere in its upper half.
/// `random` is in [0, 1).
pub fn backoff(attempts: u32, random: f64) -> Duration {
    let ceiling = (1000u64 << attempts.min(5)).min(MAX_BACKOFF_MS) as f64;
    Duration::from_millis((ceiling / 2.0 + random.clamp(0.0, 1.0) * ceiling / 2.0) as u64)
}

fn jitter() -> f64 {
    let mut b = [0u8; 2];
    match getrandom::getrandom(&mut b) {
        Ok(()) => u16::from_le_bytes(b) as f64 / 65536.0,
        Err(_) => 0.5,
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// Open `/live` with the token on the upgrade request.
pub fn connect(client: &Client, follows: &str) -> Result<Ws, String> {
    let mut req = client.live_url(follows).into_client_request().map_err(|e| e.to_string())?;
    let auth = HeaderValue::from_str(&format!("Bearer {}", client.token()))
        .map_err(|_| "the saved token has characters a header can't carry".to_string())?;
    req.headers_mut().insert("Authorization", auth);
    let (ws, _) = tungstenite::connect(req).map_err(|e| match e {
        tungstenite::Error::Http(res) if res.status() == 401 => "sign-in refused (401)".to_string(),
        tungstenite::Error::Http(res) => format!("upgrade refused: HTTP {}", res.status()),
        e => log::redact(&e.to_string()),
    })?;
    // A short read timeout so the loop can send its keepalive between frames.
    let timeout = Some(Duration::from_millis(500));
    let set = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s.set_read_timeout(timeout),
        MaybeTlsStream::Rustls(s) => s.get_ref().set_read_timeout(timeout),
        _ => Ok(()),
    };
    set.map_err(|e| e.to_string())?;
    Ok(ws)
}

/// One frame: a JSON array of events. Events of a type this build doesn't know are skipped.
pub fn parse_frame(text: &str) -> Vec<TimelineEvent> {
    let Ok(Value::Array(raw)) = serde_json::from_str::<Value>(text) else { return vec![] };
    raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
}

enum Read {
    Frame(Vec<TimelineEvent>),
    Idle,
    Closed(String),
}

fn read(ws: &mut Ws) -> Read {
    match ws.read() {
        Ok(Message::Text(t)) if t.as_str() == "pong" => Read::Idle,
        Ok(Message::Text(t)) => Read::Frame(parse_frame(t.as_str())),
        Ok(Message::Close(c)) => Read::Closed(format!("closed {c:?}")),
        Ok(_) => Read::Idle,
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Read::Idle,
        Err(e) => Read::Closed(log::redact(&e.to_string())),
    }
}

fn current(target: &backend::Target) -> Target {
    target.lock().map(|t| t.clone()).unwrap_or_default()
}

/// Hold `/live` open for `session` until it ends, following `target` as the Scope changes.
pub fn run(session: u64, client: Client, target: backend::Target) {
    let mut attempts = 0u32;
    let mut missed = false;
    while backend::is_current(session) {
        let now = current(&target);
        let conn = if attempts == 0 { Conn::Connecting } else { Conn::Reconnecting(attempts) };
        backend::deliver(session, Response::Conn(conn));
        match connect(&client, &now.follows) {
            Ok(mut ws) => {
                if missed && let Some(query) = &now.query {
                    match (client.timeline(query, None), client.games()) {
                        (Ok(page), Ok(games)) => backend::deliver(session, Response::GapFilled(page, games)),
                        (Err(e), _) | (_, Err(e)) => log::warn("live", format!("gap refetch failed: {e}")),
                    }
                }
                attempts = 0;
                backend::deliver(session, Response::Conn(Conn::Live));
                let mut pinged = Instant::now();
                let why = loop {
                    if !backend::is_current(session) {
                        let _ = ws.close(None);
                        return;
                    }
                    // Another Scope: reconnect to its Follows now (its page was just read).
                    if current(&target).follows != now.follows {
                        let _ = ws.close(None);
                        break "scope changed".to_string();
                    }
                    if pinged.elapsed() >= PING_EVERY {
                        if let Err(e) = ws.send(Message::text("ping")) {
                            break log::redact(&e.to_string());
                        }
                        pinged = Instant::now();
                    }
                    match read(&mut ws) {
                        Read::Frame(events) if !events.is_empty() => backend::deliver(session, Response::Live(events)),
                        Read::Frame(_) | Read::Idle => {}
                        Read::Closed(why) => break why,
                    }
                };
                log::info("live", format!("lost: {why}"));
                if why == "scope changed" {
                    attempts = 0;
                    missed = false;
                    continue;
                }
            }
            Err(e) => {
                log::warn("live", &e);
                backend::deliver(session, Response::Conn(Conn::Offline(e)));
            }
        }
        missed = true;
        attempts = attempts.saturating_add(1);
        let wait = backoff(attempts, jitter());
        backend::deliver(session, Response::Conn(Conn::Reconnecting(attempts)));
        log::info("live", format!("retry in {wait:?}"));
        std::thread::sleep(wait);
    }
}

/// Tooling: connect and wait up to `wait` for the first frame carrying an upsert.
pub fn first_frame(client: &Client, follows: &str, wait: Duration) -> Result<Vec<TimelineEvent>, String> {
    let mut ws = connect(client, follows)?;
    let start = Instant::now();
    ws.send(Message::text("ping")).map_err(|e| e.to_string())?;
    while start.elapsed() < wait {
        match read(&mut ws) {
            Read::Frame(ev) if ev.iter().any(|e| matches!(e, TimelineEvent::Upsert { .. })) => return Ok(ev),
            Read::Closed(why) => return Err(why),
            _ => {}
        }
    }
    Err(format!("no frame within {wait:?}"))
}

/// Tooling: print raw frames until the socket closes (`--probe-live`).
pub fn probe(client: &Client, follows: &str) -> Result<(), String> {
    let mut ws = connect(client, follows)?;
    println!("connected {}", client.live_url(follows));
    loop {
        match ws.read() {
            Ok(m) => println!("{m}"),
            Err(tungstenite::Error::Io(_)) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_a_cap_in_the_upper_half() {
        assert_eq!(backoff(1, 0.0), Duration::from_millis(1000));
        assert_eq!(backoff(1, 0.999_999), Duration::from_millis(1999));
        assert_eq!(backoff(3, 0.0), Duration::from_millis(4000));
        assert_eq!(backoff(10, 0.0), Duration::from_millis(15_000));
        assert!(backoff(40, 1.0) <= Duration::from_millis(30_000));
    }

    #[test]
    fn frames_skip_unknown_and_malformed_events() {
        assert!(parse_frame("not json").is_empty());
        assert!(parse_frame("{}").is_empty());
        let recorded = include_str!("../tests/fixtures/live-frame.json");
        let n = serde_json::from_str::<Vec<Value>>(recorded).map(|v| v.len()).unwrap_or(0);
        assert_eq!(parse_frame(recorded).len(), n);
        assert_eq!(parse_frame("[{\"type\":\"remove\",\"id\":\"a\",\"gameId\":\"g\"},{\"type\":\"future\"}]").len(), 1);
    }
}
