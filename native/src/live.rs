//! The `/live` WebSocket (docs/api-v1.md, "Live"): frames of TimelineEvents, a `ping` every
//! 25s, jittered backoff on any close, and a refetch of the gap after every reconnect (the Hub
//! never replays). A dead socket is noticed by an unanswered ping, a wake (`nudge`, or the clocks
//! disagreeing) or a network change, and replaced at once. A second socket follows the Game open
//! in the pane (`/live?game=`). Each runs on its own thread; everything they learn goes to the
//! UI as a `Response`.

use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::api::{Change, Client, TimelineChanges, TimelineEvent};
use crate::backend::{self, Response};
use crate::{log, net};

pub const PING_EVERY: Duration = Duration::from_secs(25);
const MAX_BACKOFF_MS: u64 = 30_000;

/// What the socket follows: the Scope shown (for the gap refetch) and its Follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub query: Option<crate::api::TimelineQuery>,
    pub follows: String,
    /// The highest catch-up cursor applied for this Scope: its page's, then each event's `seq`.
    pub cursor: Option<u64>,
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

/// Open `/live?follows=` with the token on the upgrade request.
pub fn connect(client: &Client, follows: &str) -> Result<Ws, String> {
    connect_url(client, &client.live_url(follows))
}

/// Open `/live?game=` for one Game.
pub fn connect_game(client: &Client, game_id: &str) -> Result<Ws, String> {
    connect_url(client, &client.live_game_url(game_id))
}

/// Open a `/live` URL with the token on the upgrade request.
fn connect_url(client: &Client, url: &str) -> Result<Ws, String> {
    let mut req = url.into_client_request().map_err(|e| e.to_string())?;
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
    parse_changes(text).into_iter().map(|c| c.event).collect()
}

/// One frame's events with their `seq`.
pub fn parse_changes(text: &str) -> Vec<Change> {
    let Ok(Value::Array(raw)) = serde_json::from_str::<Value>(text) else { return vec![] };
    crate::api::changes_from(raw)
}

/// The events newer than `cursor` (those without a `seq`, from an older server, always), and
/// the highest `seq` among them. A frame read after a catch-up may hold changes it already
/// brought, in an older state: those are dropped.
pub fn fresh(changes: Vec<Change>, cursor: Option<u64>) -> (Vec<TimelineEvent>, Option<u64>) {
    let mut top = cursor;
    let events = changes
        .into_iter()
        .filter(|c| c.seq.is_none_or(|s| cursor.is_none_or(|at| s > at)))
        .map(|c| {
            top = top.max(c.seq);
            c.event
        })
        .collect();
    (events, top)
}

/// How a gap was filled.
#[derive(Debug)]
pub enum CatchUp {
    /// The changes since the cursor, in order, and the cursor to ask from next.
    Changes { events: Vec<TimelineEvent>, cursor: u64 },
    /// Nothing to ask from (no cursor: an older server), or the server says the cursor is too
    /// old: read the first page and the Games again.
    Reset,
}

/// Pages a catch-up holds at most before it reads the page again instead.
const CATCH_UP_PAGES: usize = 20;

/// Ask `fetch` for the changes since `since`, paging while `more` (docs/api-v1.md, "Catch-up").
/// A server without `/timeline/changes` (400/404) is a reset too.
pub fn catch_up(
    since: Option<u64>,
    mut fetch: impl FnMut(u64) -> Result<TimelineChanges, crate::api::Error>,
) -> Result<CatchUp, crate::api::Error> {
    let Some(mut cursor) = since else { return Ok(CatchUp::Reset) };
    let mut events = vec![];
    for _ in 0..CATCH_UP_PAGES {
        let page = match fetch(cursor) {
            Ok(p) => p,
            Err(e) if e.is_unsupported() => return Ok(CatchUp::Reset),
            Err(e) => return Err(e),
        };
        if page.reset {
            return Ok(CatchUp::Reset);
        }
        events.extend(page.changes.into_iter().map(|c| c.event));
        cursor = cursor.max(page.cursor);
        if !page.more {
            return Ok(CatchUp::Changes { events, cursor });
        }
    }
    Ok(CatchUp::Reset)
}

/// Move the session's cursor up to `cursor`, if it still follows `query`.
fn advance(target: &backend::Target, query: &Option<crate::api::TimelineQuery>, cursor: Option<u64>) {
    if let Ok(mut t) = target.lock()
        && t.query == *query
    {
        t.cursor = t.cursor.max(cursor);
    }
}

/// Just connected: fill the gap since the cursor (the page's, after a load; the last event's,
/// after a drop) with the changes, or on a reset with the first page and the Games again.
fn fill_gap(session: u64, client: &Client, target: &backend::Target) {
    let now = current(target);
    let Some(query) = now.query.clone() else { return };
    match catch_up(now.cursor, |since| client.timeline_changes(since, &query)) {
        Ok(CatchUp::Changes { events, cursor }) => {
            advance(target, &now.query, Some(cursor));
            if !events.is_empty() {
                backend::deliver(session, Response::Changes(query, events));
            }
        }
        Ok(CatchUp::Reset) => match (client.timeline(&query, None), client.games()) {
            (Ok(page), Ok(games)) => {
                if let Ok(mut t) = target.lock()
                    && t.query == now.query
                {
                    t.cursor = page.cursor;
                }
                backend::deliver(session, Response::GapFilled(query, page, games));
            }
            (Err(e), _) | (_, Err(e)) => log::warn("live", format!("refetch after a reset failed: {e}")),
        },
        Err(e) => log::warn("live", format!("catch-up failed: {e}")),
    }
}

enum Read {
    Frame(Vec<Change>),
    /// A pong or a control frame: the server is there.
    Heard,
    Idle,
    Closed(String),
}

fn read(ws: &mut Ws) -> Read {
    match ws.read() {
        Ok(Message::Text(t)) if t.as_str() == "pong" => Read::Heard,
        Ok(Message::Text(t)) => Read::Frame(parse_changes(t.as_str())),
        Ok(Message::Close(c)) => Read::Closed(format!("closed {c:?}")),
        Ok(_) => Read::Heard,
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Read::Idle,
        Err(e) => Read::Closed(log::redact(&e.to_string())),
    }
}

fn current(target: &backend::Target) -> Target {
    target.lock().map(|t| t.clone()).unwrap_or_default()
}

// ---------------------------------------------------------------- Waking and the network

/// Bumped when the Mac wakes (`on_power`): every socket reconnects now, without backoff.
static NUDGE: AtomicU64 = AtomicU64::new(0);

/// Ask every `/live` socket to reconnect now (the Mac woke; a sleeping socket is a dead one).
pub fn nudge() {
    NUDGE.fetch_add(1, Ordering::SeqCst);
}

/// How often the network's fingerprint is read.
const NET_EVERY: Duration = Duration::from_secs(2);
/// How long a ping may go unanswered.
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// No frame and no `pong` this long: the socket is dead (a half-open TCP connection after a
/// network change never errors by itself), and the header stops saying Live.
pub const SILENT_FOR: Duration = Duration::from_secs(PING_EVERY.as_secs() + ANSWER_WITHIN.as_secs());

/// What a held socket owes the server, or what its silence means.
#[derive(Debug, PartialEq)]
pub enum Due {
    Nothing,
    Ping,
    /// Nothing heard for `SILENT_FOR`: it's dead, whatever the socket says.
    Dead,
}

/// The keepalive: a `ping` every `PING_EVERY`, and anything heard (a frame, a `pong`) proves
/// the socket. The only way a socket stays Live is by being heard.
#[derive(Debug)]
pub struct Keepalive {
    pinged: Instant,
    heard: Instant,
}

impl Keepalive {
    pub fn new(now: Instant) -> Self {
        Keepalive { pinged: now, heard: now }
    }

    pub fn heard(&mut self, now: Instant) {
        self.heard = now;
    }

    pub fn pinged(&mut self, now: Instant) {
        self.pinged = now;
    }

    pub fn due(&self, now: Instant) -> Due {
        if now.saturating_duration_since(self.heard) >= SILENT_FOR {
            Due::Dead
        } else if now.saturating_duration_since(self.pinged) >= PING_EVERY {
            Due::Ping
        } else {
            Due::Nothing
        }
    }
}

/// Did the Mac sleep between two looks? `Instant` stops while asleep and the wall clock doesn't,
/// so a gap between them that `step` can't explain is time spent asleep.
pub fn slept(mono: Duration, wall: Duration) -> bool {
    wall > mono + Duration::from_secs(10)
}

/// What makes a socket stale apart from its own errors: a wake, a sleep seen in the clocks, a
/// new network.
struct Watch {
    nudge: u64,
    net: u64,
    net_at: Instant,
    mono: Instant,
    wall: SystemTime,
}

impl Watch {
    fn new() -> Self {
        Watch {
            nudge: NUDGE.load(Ordering::SeqCst),
            net: net::fingerprint(),
            net_at: Instant::now(),
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// Why to reconnect now, if anything changed since the last look.
    fn changed(&mut self) -> Option<&'static str> {
        let (mono, wall) = (self.mono.elapsed(), self.wall.elapsed().unwrap_or_default());
        self.mono = Instant::now();
        self.wall = SystemTime::now();
        if NUDGE.load(Ordering::SeqCst) != self.nudge {
            self.nudge = NUDGE.load(Ordering::SeqCst);
            return Some("the Mac woke");
        }
        if slept(mono, wall) {
            return Some("the Mac slept");
        }
        if self.net_at.elapsed() >= NET_EVERY {
            self.net_at = Instant::now();
            let now = net::fingerprint();
            if now != self.net {
                self.net = now;
                return Some("the network changed");
            }
        }
        None
    }
}

/// Wait out a backoff in short steps, cut short when the session ends, `stop` says so, or the
/// Mac wakes or changes network (then the retry is now). Whether it was cut short.
fn wait(session: u64, dur: Duration, watch: &mut Watch, stop: impl Fn() -> bool) -> bool {
    let until = Instant::now() + dur;
    while Instant::now() < until {
        if !backend::is_current(session) || stop() {
            return true;
        }
        if let Some(why) = watch.changed() {
            log::info("live", format!("retrying now: {why}"));
            return true;
        }
        std::thread::sleep(Duration::from_millis(250).min(until.saturating_duration_since(Instant::now())));
    }
    false
}

/// Why a held socket ended.
#[derive(Debug, PartialEq)]
enum End {
    /// The session ended: stop.
    Session,
    /// What it follows changed: reconnect now, nothing was missed.
    Retarget,
    /// The Mac woke or changed network: reconnect now, then refetch what was missed.
    Stale(&'static str),
    /// It closed or failed: back off, then refetch.
    Lost(String),
}

/// Hold `ws` open: keepalive pings that must be answered, frames to `on_frame`, until something
/// ends it.
fn hold(ws: &mut Ws, session: u64, watch: &mut Watch, retarget: impl Fn() -> bool, on_frame: impl Fn(Vec<Change>)) -> End {
    let mut keepalive = Keepalive::new(Instant::now());
    let end = loop {
        if !backend::is_current(session) {
            break End::Session;
        }
        if retarget() {
            break End::Retarget;
        }
        if let Some(why) = watch.changed() {
            break End::Stale(why);
        }
        match keepalive.due(Instant::now()) {
            Due::Dead => break End::Lost(format!("nothing heard for {}s", SILENT_FOR.as_secs())),
            Due::Ping => {
                if let Err(e) = ws.send(Message::text("ping")) {
                    break End::Lost(log::redact(&e.to_string()));
                }
                keepalive.pinged(Instant::now());
            }
            Due::Nothing => {}
        }
        match read(ws) {
            Read::Frame(events) => {
                keepalive.heard(Instant::now());
                if !events.is_empty() {
                    on_frame(events);
                }
            }
            Read::Heard => keepalive.heard(Instant::now()),
            Read::Idle => {}
            Read::Closed(why) => break End::Lost(why),
        }
    };
    let _ = ws.close(None);
    end
}

/// Hold `/live` open for `session` until it ends, following `target` as the Scope changes.
pub fn run(session: u64, client: Client, target: backend::Target) {
    let mut attempts = 0u32;
    let mut watch = Watch::new();
    while backend::is_current(session) {
        let now = current(&target);
        let conn = if attempts == 0 { Conn::Connecting } else { Conn::Reconnecting(attempts) };
        backend::deliver(session, Response::Conn(conn));
        match connect(&client, &now.follows) {
            Ok(mut ws) => {
                // The socket is open (its events buffer): fill what came before it.
                fill_gap(session, &client, &target);
                attempts = 0;
                backend::deliver(session, Response::Conn(Conn::Live));
                // Another Scope: reconnect to its Follows now (its page was just read).
                let end = hold(
                    &mut ws,
                    session,
                    &mut watch,
                    || current(&target).follows != now.follows,
                    |changes| {
                        let t = current(&target);
                        let (events, top) = fresh(changes, t.cursor);
                        advance(&target, &t.query, top);
                        if !events.is_empty() {
                            backend::deliver(session, Response::Live(events));
                        }
                    },
                );
                log::info("live", format!("ended: {end:?}"));
                match end {
                    End::Session => return,
                    End::Retarget => continue,
                    End::Stale(_) => continue,
                    End::Lost(_) => {}
                }
            }
            Err(e) => {
                log::warn("live", &e);
                backend::deliver(session, Response::Conn(Conn::Offline(e)));
            }
        }
        attempts = attempts.saturating_add(1);
        let pause = backoff(attempts, jitter());
        backend::deliver(session, Response::Conn(Conn::Reconnecting(attempts)));
        log::info("live", format!("retry in {pause:?}"));
        wait(session, pause, &mut watch, || false);
    }
}

/// The Game open in the pane, if any: its own `/live?game=` socket brings every event of it,
/// whatever the Scope follows.
pub type GameTarget = Arc<Mutex<Option<String>>>;

fn current_game(game: &GameTarget) -> Option<String> {
    game.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Hold `/live?game=` open for the Game in the pane while there is one. After a drop, the
/// Game Detail is read again (the Hub never replays).
pub fn run_game(session: u64, client: Client, game: GameTarget) {
    let mut attempts = 0u32;
    let mut missed = false;
    let mut watch = Watch::new();
    while backend::is_current(session) {
        let Some(id) = current_game(&game) else {
            attempts = 0;
            missed = false;
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        match connect_game(&client, &id) {
            Ok(mut ws) => {
                if missed {
                    let r = client.game(&id);
                    backend::deliver(session, Response::Game(id.clone(), r));
                }
                attempts = 0;
                missed = false;
                let end = hold(
                    &mut ws,
                    session,
                    &mut watch,
                    || current_game(&game).as_ref() != Some(&id),
                    |changes| backend::deliver(session, Response::GameLive(id.clone(), changes.into_iter().map(|c| c.event).collect())),
                );
                match end {
                    End::Session => return,
                    End::Retarget => continue,
                    End::Stale(_) => {
                        missed = true;
                        continue;
                    }
                    End::Lost(why) => log::info("live", format!("game socket lost: {why}")),
                }
            }
            Err(e) => log::info("live", format!("game socket: {e}")),
        }
        missed = true;
        attempts = attempts.saturating_add(1);
        wait(session, backoff(attempts, jitter()), &mut watch, || current_game(&game).as_ref() != Some(&id));
    }
}

/// Tooling: connect and wait up to `wait` for the first frame carrying an upsert.
pub fn first_frame(client: &Client, follows: &str, wait: Duration) -> Result<Vec<TimelineEvent>, String> {
    let mut ws = connect(client, follows)?;
    let start = Instant::now();
    ws.send(Message::text("ping")).map_err(|e| e.to_string())?;
    while start.elapsed() < wait {
        match read(&mut ws) {
            Read::Frame(ev) if ev.iter().any(|c| matches!(c.event, TimelineEvent::Upsert { .. })) => {
                return Ok(ev.into_iter().map(|c| c.event).collect());
            }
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

    fn page(from: u64, to: u64, more: bool) -> TimelineChanges {
        let item = crate::demo::items()[0].clone();
        let changes = (from..=to)
            .map(|seq| crate::api::Change { seq: Some(seq), event: TimelineEvent::Upsert { item: Box::new(item.clone()) } })
            .collect();
        TimelineChanges { changes, cursor: to, more, reset: false }
    }

    #[test]
    fn catch_up_pages_while_more_and_resets_when_told() {
        let mut asked = vec![];
        let r = catch_up(Some(100), |since| {
            asked.push(since);
            Ok(if since == 100 { page(101, 150, true) } else { page(151, 160, false) })
        });
        assert_eq!(asked, [100, 150], "each answer's cursor is the next since");
        match r {
            Ok(CatchUp::Changes { events, cursor }) => {
                assert_eq!(events.len(), 60);
                assert_eq!(cursor, 160);
            }
            other => panic!("{other:?}"),
        }
        let reset = catch_up(Some(1), |_| Ok(TimelineChanges { changes: vec![], cursor: 900, more: false, reset: true }));
        assert!(matches!(reset, Ok(CatchUp::Reset)));
        assert!(matches!(catch_up(None, |_| unreachable!("no cursor: nothing to ask")), Ok(CatchUp::Reset)), "a server without cursors");
        let old = catch_up(Some(1), |_| Err(crate::api::Error::Api { status: 404, code: "not_found".into(), message: String::new() }));
        assert!(matches!(old, Ok(CatchUp::Reset)), "a server without /timeline/changes");
        let down = catch_up(Some(1), |_| Err(crate::api::Error::Transport("offline".into())));
        assert!(down.is_err(), "a failure is retried with the next reconnect, not a reset");
        let mut n = 0;
        let endless = catch_up(Some(1), |s| {
            n += 1;
            Ok(page(s + 1, s + 2, true))
        });
        assert!(matches!(endless, Ok(CatchUp::Reset)) && n == CATCH_UP_PAGES, "too far behind: read the page again");
    }

    #[test]
    fn frames_drop_what_the_catch_up_already_brought() {
        let frame = r#"[{"type":"remove","seq":10,"id":"a","gameId":"g"},{"type":"remove","seq":12,"id":"b","gameId":"g"},{"type":"remove","id":"c","gameId":"g"}]"#;
        let (events, top) = fresh(parse_changes(frame), Some(10));
        assert_eq!(events.len(), 2, "seq 10 was applied; an event without seq (older server) always applies");
        assert_eq!(top, Some(12));
        let (events, top) = fresh(parse_changes(frame), None);
        assert_eq!((events.len(), top), (3, Some(12)));
    }

    #[test]
    fn a_gap_in_the_clocks_is_sleep() {
        assert!(!slept(Duration::from_millis(500), Duration::from_millis(520)), "a normal step");
        assert!(!slept(Duration::from_secs(25), Duration::from_secs(26)), "a slow step");
        assert!(slept(Duration::from_millis(500), Duration::from_secs(600)), "ten minutes asleep");
    }

    #[test]
    fn a_socket_is_live_only_while_it_is_heard() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut k = Keepalive::new(t0);
        assert_eq!(k.due(at(1)), Due::Nothing);
        assert_eq!(k.due(at(PING_EVERY.as_secs())), Due::Ping);
        k.pinged(at(25));
        assert_eq!(k.due(at(30)), Due::Nothing, "waiting on the pong");
        k.heard(at(26));
        assert_eq!(k.due(at(50)), Due::Ping, "answered: ping again on time");
        k.pinged(at(50));
        // No pong and no frame: dead within the ping interval and its margin.
        assert_eq!(k.due(at(26 + SILENT_FOR.as_secs() - 1)), Due::Nothing, "pinged at 50: still waiting");
        assert_eq!(k.due(at(26 + SILENT_FOR.as_secs())), Due::Dead);
        assert!(SILENT_FOR <= PING_EVERY + Duration::from_secs(15));
        // A frame proves the socket as a pong does.
        k.heard(at(70));
        assert_eq!(k.due(at(71)), Due::Nothing);
    }

    #[test]
    fn a_wake_is_seen_once() {
        let mut w = Watch::new();
        assert_eq!(w.changed(), None);
        nudge();
        assert_eq!(w.changed(), Some("the Mac woke"));
        assert_eq!(w.changed(), None);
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
