//! The `/live` WebSocket (docs/api-v1.md, "Live"): frames of TimelineEvents, a `ping` every
//! 25s, jittered backoff on any close, and a refetch of the gap after every reconnect (the Hub
//! never replays). There's one, held as long as the app is in front: like the web's it asks for
//! every League, and what the Scope shown and the open Game don't cover is dropped here, so
//! moving around the app never opens another. A dead socket is noticed by an unanswered ping or
//! by losing the address it was on. It runs on its own thread; everything it learns goes to the
//! UI as a `Response`.

use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::api::{Change, Client, GameSummary, ItemKind, League, TimelineChanges, TimelineEvent};
use crate::backend::{self, Response};
use crate::{log, net};

pub const PING_EVERY: Duration = Duration::from_secs(25);
const MAX_BACKOFF_MS: u64 = 30_000;

/// What of the socket's is shown: the Scope (for the gap refetch) and its Follows.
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

/// Every League, as the web's Timeline asks: the one socket's `follows`.
pub fn every_league() -> String {
    League::ALL.map(|l| format!("league:{}", l.slug())).join(",")
}

/// Whether a page's `follows` cover this event (lib/model/timeline.ts `coversEvent`, Routine Plays
/// included): what the Hub would have sent a socket that asked for them.
pub fn covers(event: &TimelineEvent, follows: &str) -> bool {
    let any = |f: &dyn Fn(&str, &str) -> bool| follows.split(',').filter_map(|p| p.split_once(':')).any(|(kind, id)| f(kind, id));
    match event {
        TimelineEvent::Remove { .. } => true,
        TimelineEvent::Upsert { item } => {
            let names = |id: &str| item.kind != ItemKind::Milestone && item.players.iter().any(|p| p.id == id);
            any(&|kind, id| match kind {
                "league" => item.league.slug() == id,
                "team" => item.away_team.id == id || item.home_team.id == id,
                "game" => item.game_id == id,
                "player" => names(id),
                "fantasy" => id.split('|').any(names),
                _ => false,
            })
        }
        TimelineEvent::Game { game } => any(&|kind, id| match kind {
            "league" => game.league.slug() == id,
            "team" => game.away_team.id == id || game.home_team.id == id,
            "game" => game.id == id,
            // They name no Game, so they get every scoreboard.
            "player" | "fantasy" => true,
            _ => false,
        }),
    }
}

/// Keeps what `follows` covers, and hands back the other Games' scoreboards: a Lineup's Players are in
/// Games the Timeline's Scope may not cover, and who's on the court changes by the minute.
fn other_boards(events: &mut Vec<TimelineEvent>, follows: &str) -> Vec<GameSummary> {
    let (kept, others) = std::mem::take(events).into_iter().partition(|e| covers(e, follows));
    *events = kept;
    others.into_iter().filter_map(|e| if let TimelineEvent::Game { game } = e { Some(*game) } else { None }).collect()
}

/// Whether these cover every Game a Lineup can have a Player in.
fn every_board(follows: &str) -> bool {
    let has = |f: &str| follows.split(',').any(|p| p == f);
    follows.split(',').any(|p| p.starts_with("player:") || p.starts_with("fantasy:"))
        || ["league:nfl", "league:nba", "league:mlb"].into_iter().all(has)
}

/// One Game's events among these.
fn of_game(events: &[TimelineEvent], id: &str) -> Vec<TimelineEvent> {
    let its = |e: &&TimelineEvent| match e {
        TimelineEvent::Upsert { item } => item.game_id == id,
        TimelineEvent::Remove { game_id, .. } => game_id == id,
        TimelineEvent::Game { game } => game.id == id,
    };
    events.iter().filter(its).cloned().collect()
}

/// Open `/live?game=` for one Game (tooling: the app's one socket has every Game).
pub fn connect_game(client: &Client, game_id: &str) -> Result<Ws, String> {
    connect_url(client, &client.live_game_url(game_id))
}

/// How a refused sign-in reads.
const REFUSED: &str = "sign-in refused (401)";

/// Open a `/live` URL with the token on the upgrade request.
fn connect_url(client: &Client, url: &str) -> Result<Ws, String> {
    let mut req = url.into_client_request().map_err(|e| e.to_string())?;
    let auth = HeaderValue::from_str(&format!("Bearer {}", client.token()))
        .map_err(|_| "the saved token has characters a header can't carry".to_string())?;
    req.headers_mut().insert("Authorization", auth);
    if let Ok(agent) = HeaderValue::from_str(crate::api::user_agent()) {
        req.headers_mut().insert("User-Agent", agent);
    }
    let (ws, _) = tungstenite::connect(req).map_err(|e| match e {
        tungstenite::Error::Http(res) if res.status() == 401 => REFUSED.to_string(),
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
            // The changes are the Scope's own.
            if !every_board(&now.follows) {
                match client.games() {
                    Ok(games) => backend::deliver(session, Response::Boards(games)),
                    Err(e) => log::warn("live", format!("the other Games weren't read: {e}")),
                }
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
    /// The sign-in behind it ended.
    Ended,
}

/// What the server closes `/live` with when the sign-in behind it ends.
const SIGN_IN_ENDED: u16 = 4401;

fn read(ws: &mut Ws) -> Read {
    match ws.read() {
        Ok(Message::Text(t)) if t.as_str() == "pong" => Read::Heard,
        Ok(Message::Text(t)) => Read::Frame(parse_changes(t.as_str())),
        Ok(Message::Close(Some(c))) if u16::from(c.code) == SIGN_IN_ENDED => Read::Ended,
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

/// Bumped when the Mac wakes (`on_power`) or the app comes to the front.
static NUDGE: AtomicU64 = AtomicU64::new(0);
/// The app is behind another, or the phone is locked (the Mac's windows never say so).
static AWAY: AtomicBool = AtomicBool::new(false);

/// Ask the socket to prove itself now: a held one is pinged and replaced only if nothing answers;
/// a backoff ends.
pub fn nudge() {
    NUDGE.fetch_add(1, Ordering::SeqCst);
}

/// The app went behind another (`false`), or came to the front. Behind, the socket is let go after
/// [`LET_GO`]; a shorter trip away keeps it.
pub fn in_front(front: bool) {
    if AWAY.swap(!front, Ordering::SeqCst) == front {
        return; // it already was
    }
    if front {
        nudge();
    }
}

fn away() -> bool {
    AWAY.load(Ordering::SeqCst)
}

/// How long the app is away before its socket closes.
const LET_GO: Duration = Duration::from_secs(4);
/// How often the socket's address and the way out are looked at.
const NET_EVERY: Duration = Duration::from_secs(2);
/// How long a ping may go unanswered.
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// How long a nudged socket has to answer.
const PROVE_WITHIN: Duration = Duration::from_secs(5);
/// No frame and no `pong` this long: the socket is dead (a half-open TCP connection after a
/// network change never errors by itself), and the header stops saying Live.
pub const SILENT_FOR: Duration = Duration::from_secs(PING_EVERY.as_secs() + ANSWER_WITHIN.as_secs());

/// What a held socket owes the server, or what its silence means.
#[derive(Debug, PartialEq)]
pub enum Due {
    Nothing,
    Ping,
    /// Nothing heard for `SILENT_FOR`, or for `PROVE_WITHIN` once asked: it's dead, whatever the
    /// socket says.
    Dead,
}

/// The keepalive: a `ping` every `PING_EVERY`, and anything heard (a frame, a `pong`) proves
/// the socket. The only way a socket stays Live is by being heard.
#[derive(Debug)]
pub struct Keepalive {
    pinged: Instant,
    heard: Instant,
    /// Asked to answer by then.
    prove: Option<Instant>,
}

impl Keepalive {
    pub fn new(now: Instant) -> Self {
        Keepalive { pinged: now, heard: now, prove: None }
    }

    pub fn heard(&mut self, now: Instant) {
        self.heard = now;
        self.prove = None;
    }

    pub fn pinged(&mut self, now: Instant) {
        self.pinged = now;
    }

    /// Pinged out of turn: it has `PROVE_WITHIN` to answer. Being asked again gives it no longer.
    pub fn asked(&mut self, now: Instant) {
        self.pinged = now;
        self.prove.get_or_insert(now + PROVE_WITHIN);
    }

    pub fn due(&self, now: Instant) -> Due {
        if self.prove.is_some_and(|by| now >= by) || (self.prove.is_none() && now.saturating_duration_since(self.heard) >= SILENT_FOR) {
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

/// What a look around found.
#[derive(Debug, PartialEq)]
enum Look {
    Same,
    /// Woken, in front again, or held still by the system: the socket may be dead.
    Doubt,
    /// The address it was on is gone: it is.
    Gone(&'static str),
}

/// What makes a socket stale apart from its own errors.
struct Watch {
    nudge: u64,
    net_at: Instant,
    /// The way out of here, as an address of ours.
    way: Option<IpAddr>,
    mono: Instant,
    wall: SystemTime,
}

impl Watch {
    fn new() -> Self {
        Watch {
            nudge: NUDGE.load(Ordering::SeqCst),
            net_at: Instant::now(),
            way: net::way_out(),
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// What changed since the last look, for a socket on `own` address. Other interfaces come and
    /// go all the time on a phone (tunnels, AirDrop, the cellular ones): none of them matter to it.
    fn look(&mut self, own: Option<IpAddr>) -> Look {
        let (mono, wall) = (self.mono.elapsed(), self.wall.elapsed().unwrap_or_default());
        self.mono = Instant::now();
        self.wall = SystemTime::now();
        let nudged = self.nudged();
        if slept(mono, wall) {
            return Look::Gone("slept");
        }
        if self.net_at.elapsed() >= NET_EVERY {
            self.net_at = Instant::now();
            if own.is_some_and(|ip| !net::has(ip)) {
                return Look::Gone("the network changed");
            }
        }
        if nudged || mono > Duration::from_secs(10) { Look::Doubt } else { Look::Same }
    }

    fn nudged(&mut self) -> bool {
        let now = NUDGE.load(Ordering::SeqCst);
        std::mem::replace(&mut self.nudge, now) != now
    }

    /// Whether there's another way out than before (none is no reason to try).
    fn found_a_way(&mut self) -> bool {
        if self.net_at.elapsed() < NET_EVERY {
            return false;
        }
        self.net_at = Instant::now();
        let now = net::way_out();
        std::mem::replace(&mut self.way, now) != now && now.is_some()
    }
}

/// How long to wait before the next connection. One that lasted starts the count again; short
/// ones, however they ended, each wait longer, so nothing can make it reconnect in a loop.
#[derive(Debug, Default)]
pub struct Pace {
    short: u32,
}

/// A socket that lasted this long did its work.
const LASTED: Duration = Duration::from_secs(30);

impl Pace {
    /// A connection ended after `lived` (None: it never opened). `now`: something says a new one
    /// will work, so the first is at once.
    pub fn next(&mut self, lived: Option<Duration>, now: bool, random: f64) -> Duration {
        if lived.is_some_and(|l| l >= LASTED) {
            self.short = 0;
        }
        self.short = self.short.saturating_add(1);
        match (now, self.short) {
            (true, 1) => Duration::ZERO,
            (true, n) => backoff(n - 1, random),
            (false, n) => backoff(n, random),
        }
    }

    pub fn tries(&self) -> u32 {
        self.short
    }

    /// The app was put away: coming back is a fresh start.
    fn rest(&mut self) {
        self.short = 0;
    }
}

/// The least a wait lasts before a nudge or a network can end it: neither may skip the backoff
/// over and over.
const AT_LEAST: Duration = Duration::from_secs(1);

/// Wait out a backoff in short steps, cut short when the session ends, the app is put away or
/// comes back, or there's a way out where there was none.
fn wait(session: u64, dur: Duration, watch: &mut Watch) {
    let from = Instant::now();
    while from.elapsed() < dur {
        if !backend::is_current(session) || away() {
            return;
        }
        // Both looked at each time, so neither is news later.
        let (nudged, way) = (watch.nudged(), watch.found_a_way());
        if (nudged || way) && from.elapsed() >= AT_LEAST.min(dur) {
            log::info("live", "retrying now");
            return;
        }
        std::thread::sleep(Duration::from_millis(250).min(dur.saturating_sub(from.elapsed())));
    }
}

/// Why a held socket ended.
#[derive(Debug, PartialEq)]
enum End {
    /// The session ended: stop.
    Session,
    /// The app is behind another: connect again when it's back.
    Away,
    /// It's dead for a reason that says a new one will work.
    Stale(&'static str),
    /// It closed or failed.
    Lost(String),
    /// The server no longer takes the sign-in, or says so.
    SignInEnded,
}

fn own_address(ws: &Ws) -> Option<IpAddr> {
    let at = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s.local_addr(),
        MaybeTlsStream::Rustls(s) => s.get_ref().local_addr(),
        _ => return None,
    };
    at.ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback())
}

/// Hold `ws` open: keepalive pings that must be answered, frames to `on_frame`, and `tend` at
/// each turn, until something ends it.
fn hold(ws: &mut Ws, session: u64, watch: &mut Watch, mut tend: impl FnMut(), on_frame: impl Fn(Vec<Change>)) -> End {
    let mut keepalive = Keepalive::new(Instant::now());
    let own = own_address(ws);
    let mut left: Option<Instant> = None;
    let end = loop {
        if !backend::is_current(session) {
            break End::Session;
        }
        match away() {
            true if left.get_or_insert_with(Instant::now).elapsed() >= LET_GO => break End::Away,
            true => {}
            false => left = None,
        }
        let asked = match watch.look(own) {
            Look::Gone(why) => break End::Stale(why),
            Look::Doubt => true,
            Look::Same => false,
        };
        let now = Instant::now();
        match if asked { Due::Ping } else { keepalive.due(now) } {
            Due::Dead if keepalive.prove.is_some() => break End::Stale("no answer"),
            Due::Dead => break End::Lost(format!("nothing heard for {}s", SILENT_FOR.as_secs())),
            Due::Ping => {
                if let Err(e) = ws.send(Message::text("ping")) {
                    break if asked { End::Stale("closed while away") } else { End::Lost(log::redact(&e.to_string())) };
                }
                if asked { keepalive.asked(now) } else { keepalive.pinged(now) }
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
            Read::Idle => tend(),
            Read::Closed(why) => break End::Lost(why),
            Read::Ended => break End::SignInEnded,
        }
    };
    let _ = ws.close(None);
    let _ = ws.flush();
    end
}

/// The Game open on screen, if any: its events are wanted whatever the Scope covers.
pub type GameTarget = Arc<Mutex<Option<String>>>;

fn current_game(game: &GameTarget) -> Option<String> {
    game.lock().map(|g| g.clone()).unwrap_or_default()
}

/// `/live` says the sign-in is over: one read of who's signed in settles it, and signs out here if so.
fn asked_and_ended(session: u64, client: &Client) -> bool {
    match client.viewer() {
        Err(e) if e.is_unauthorized() => {
            backend::deliver(session, Response::Booted(Err(e)));
            true
        }
        _ => false,
    }
}

/// Hold `/live` open for `session` until it ends, whatever Scope or Game is shown.
pub fn run(session: u64, client: Client, target: backend::Target, game: GameTarget) {
    let mut pace = Pace::default();
    let mut watch = Watch::new();
    let mut missed = false;
    let every = every_league();
    while backend::is_current(session) {
        if away() {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let conn = if pace.tries() == 0 { Conn::Connecting } else { Conn::Reconnecting(pace.tries()) };
        backend::deliver(session, Response::Conn(conn));
        let (lived, now) = match connect(&client, &every) {
            Ok(mut ws) => {
                let opened = Instant::now();
                watch.way = net::way_out();
                // The socket is open (its events buffer): fill what came before it.
                let mut shown = current(&target).query;
                fill_gap(session, &client, &target);
                if missed && let Some(id) = current_game(&game) {
                    let r = client.game(&id);
                    backend::deliver(session, Response::Game(id, r));
                }
                missed = true;
                backend::deliver(session, Response::Conn(Conn::Live));
                let end = hold(
                    &mut ws,
                    session,
                    &mut watch,
                    || {
                        // Another Scope: its page was read a moment ago, and what came since then
                        // may have been dropped as the last one's.
                        let now = current(&target).query;
                        if now != shown {
                            shown = now;
                            fill_gap(session, &client, &target);
                        }
                    },
                    |changes| {
                        if let Some(id) = current_game(&game) {
                            let all: Vec<_> = changes.iter().map(|c| c.event.clone()).collect();
                            let its = of_game(&all, &id);
                            if !its.is_empty() {
                                backend::deliver(session, Response::GameLive(id, its));
                            }
                        }
                        let t = current(&target);
                        let (mut events, top) = fresh(changes, t.cursor);
                        advance(&target, &t.query, top);
                        let boards = other_boards(&mut events, &t.follows);
                        if !events.is_empty() {
                            backend::deliver(session, Response::Live(events));
                        }
                        if !boards.is_empty() {
                            backend::deliver(session, Response::Boards(boards));
                        }
                    },
                );
                log::info("live", format!("ended after {:?}: {end:?}", opened.elapsed()));
                match end {
                    End::Session => return,
                    End::Away => {
                        pace.rest();
                        continue;
                    }
                    End::Stale(_) => (Some(opened.elapsed()), true),
                    End::SignInEnded => {
                        if asked_and_ended(session, &client) {
                            return;
                        }
                        (Some(opened.elapsed()), false)
                    }
                    End::Lost(_) => (Some(opened.elapsed()), false),
                }
            }
            Err(e) => {
                log::warn("live", &e);
                if e == REFUSED && asked_and_ended(session, &client) {
                    return;
                }
                backend::deliver(session, Response::Conn(Conn::Offline(e)));
                (None, false)
            }
        };
        let pause = pace.next(lived, now, jitter());
        backend::deliver(session, Response::Conn(Conn::Reconnecting(pace.tries())));
        log::info("live", format!("retry in {pause:?}"));
        wait(session, pause, &mut watch);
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
            Read::Ended => return Err(REFUSED.into()),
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
    fn a_nudged_socket_has_five_seconds_to_answer() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut k = Keepalive::new(t0);
        k.asked(at(10));
        k.asked(at(13));
        assert_eq!(k.due(at(14)), Due::Nothing);
        assert_eq!(k.due(at(15)), Due::Dead, "asked again at 13, it still has only until 15");
        k.heard(at(14));
        assert_eq!(k.due(at(16)), Due::Nothing, "it answered: the same socket stays");
    }

    #[test]
    fn short_connections_wait_longer_each_time_whatever_ends_them() {
        let mut p = Pace::default();
        let short = Some(Duration::from_millis(400));
        assert_eq!(p.next(Some(Duration::from_secs(600)), true, 0.0), Duration::ZERO, "one that lasted is replaced at once");
        let waits: Vec<u128> = (0..7).map(|_| p.next(short, true, 0.0).as_millis()).collect();
        assert_eq!(waits, [1000, 2000, 4000, 8000, 15_000, 15_000, 15_000]);
        assert_eq!(p.next(Some(LASTED), false, 0.0), Duration::from_secs(1), "and starts again after one that lasted");
        assert_eq!(p.next(None, false, 0.0), Duration::from_secs(2));
    }

    /// What the Hub would have sent for a page's `follows`, picked out of everything.
    #[test]
    fn follows_cover_what_the_hub_would_have_sent() {
        let item = |f: &dyn Fn(&crate::api::TimelineItem) -> bool| crate::demo::items().into_iter().find(|i| f(i)).expect("a demo item");
        let play = item(&|i| i.kind == ItemKind::Play && !i.players.is_empty());
        let up = |i: &crate::api::TimelineItem| TimelineEvent::Upsert { item: Box::new(i.clone()) };
        let who = play.players[0].id.clone();
        for follows in [
            format!("league:{}", play.league.slug()),
            format!("team:{}", play.home_team.id),
            format!("team:tm_x,game:{}", play.game_id),
            format!("player:{who}"),
            format!("fantasy:pl_x|{who}"),
            every_league(),
        ] {
            assert!(covers(&up(&play), &follows), "{follows}");
        }
        for follows in ["", "league:xfl", "team:tm_x", "player:pl_x", "fantasy:", "fantasy:pl_x|pl_y", "garbage"] {
            assert!(!covers(&up(&play), follows), "{follows}");
        }
        let mut named = play.clone();
        named.kind = ItemKind::Milestone;
        assert!(!covers(&up(&named), &format!("player:{who}")), "a Player Follow gets plays only");
        let game = crate::demo::games().into_iter().next().expect("a demo Game");
        let board = TimelineEvent::Game { game: Box::new(game.clone()) };
        assert!(covers(&board, &format!("team:{}", game.away_team.id)) && covers(&board, "fantasy:") && !covers(&board, "team:tm_x"));
        assert!(covers(&TimelineEvent::Remove { id: "a".into(), game_id: "g".into() }, ""), "a removal goes to everyone");
    }

    #[test]
    fn a_game_the_scope_leaves_out_still_moves_its_board() {
        let mut games = crate::demo::games();
        let (mut inside, mut outside) = (games.remove(0), games.remove(0));
        let mut tl = crate::timeline::Timeline::new(&inside.sports_day);
        tl.with_games([inside.clone(), outside.clone()]);
        (inside.score.home, outside.score.home) = (71.0, 72.0);
        let mut unheard = outside.clone();
        unheard.id = "gm_unheard".into();
        let play = crate::demo::items().into_iter().find(|i| i.game_id == outside.id).expect("a Play in it");
        let mut events: Vec<_> = [&inside, &outside, &unheard].map(|g| TimelineEvent::Game { game: Box::new(g.clone()) }).into();
        events.push(TimelineEvent::Upsert { item: Box::new(play) });
        let boards = other_boards(&mut events, &format!("game:{}", inside.id));
        assert_eq!(events.len(), 1, "its own Game's");
        assert_eq!(boards.len(), 2, "the Plays of the others are still dropped");
        assert!(tl.apply_boards(boards));
        assert_eq!(tl.games[&outside.id].score.home, 72.0);
        assert!(!tl.games.contains_key("gm_unheard"), "none is added");
        for (follows, every) in
            [("fantasy:pl_x", true), ("player:pl_x", true), (every_league().as_str(), true), ("league:nba", false), ("", false)]
        {
            assert_eq!(every_board(follows), every, "{follows}");
        }
    }

    // ------------------------------------------------------------ Against a Hub of our own

    /// A server on this Mac: `/live` sockets it counts and answers, and empty catch-ups.
    struct Hub {
        client: Client,
        opened: Arc<AtomicU64>,
        open: Arc<AtomicU64>,
        most: Arc<AtomicU64>,
        agent: Arc<Mutex<String>>,
        /// Hang up on each as soon as it opens.
        drops: Arc<AtomicBool>,
        /// Stop answering pings.
        deaf: Arc<AtomicBool>,
    }

    impl Hub {
        fn start() -> Hub {
            use std::io::{Read as _, Write as _};
            let on = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            let n = || Arc::new(AtomicU64::new(0));
            let hub = Hub {
                client: Client::new(&format!("http://{}", on.local_addr().expect("bound")), "sl_test"),
                opened: n(),
                open: n(),
                most: n(),
                agent: Arc::default(),
                drops: Arc::default(),
                deaf: Arc::default(),
            };
            let (opened, open, most) = (hub.opened.clone(), hub.open.clone(), hub.most.clone());
            let (agent, drops, deaf) = (hub.agent.clone(), hub.drops.clone(), hub.deaf.clone());
            std::thread::spawn(move || {
                for s in on.incoming().map_while(Result::ok) {
                    let (opened, open, most) = (opened.clone(), open.clone(), most.clone());
                    let (agent, drops, deaf) = (agent.clone(), drops.clone(), deaf.clone());
                    std::thread::spawn(move || {
                        let mut s = s;
                        let mut b = [0u8; 2048];
                        let n = s.peek(&mut b).unwrap_or(0);
                        if !b[..n].starts_with(b"GET /live") {
                            let _ = s.read(&mut b);
                            let body = r#"{"changes":[],"cursor":7,"more":false,"reset":false}"#;
                            let _ = write!(
                                s,
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            return;
                        }
                        let head = |r: &tungstenite::handshake::server::Request, a| {
                            let said = r.headers().get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or_default();
                            *agent.lock().unwrap() = said.to_string();
                            Ok(a)
                        };
                        let Ok(mut ws) = tungstenite::accept_hdr(s, head) else { return };
                        opened.fetch_add(1, Ordering::SeqCst);
                        most.fetch_max(open.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        while !drops.load(Ordering::SeqCst) {
                            match ws.read() {
                                Ok(Message::Text(_)) if !deaf.load(Ordering::SeqCst) => {
                                    let _ = ws.send(Message::text("pong"));
                                }
                                Ok(_) => {}
                                Err(_) => break,
                            }
                        }
                        open.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            });
            hub
        }

        fn opened(&self) -> u64 {
            self.opened.load(Ordering::SeqCst)
        }

        fn until(&self, what: &str, f: impl Fn(&Hub) -> bool) {
            let t = Instant::now();
            while !f(self) {
                assert!(t.elapsed() < Duration::from_secs(20), "never: {what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// The whole of what the app does to its socket, one thing after another (they share the
    /// session and the app's being in front, so it's one test).
    #[test]
    fn one_socket_however_the_app_is_used() {
        let hub = Hub::start();
        let session = backend::test_session();
        let page = |scope: &str| Target {
            query: Some(crate::api::TimelineQuery::Scope(scope.into())),
            follows: format!("team:{scope}"),
            cursor: Some(7),
        };
        let target: backend::Target = Arc::new(Mutex::new(page("all")));
        let game: GameTarget = Arc::default();
        let (c, t, g) = (hub.client.clone(), target.clone(), game.clone());
        let held = std::thread::spawn(move || run(session, c, t, g));
        hub.until("it connects", |h| h.opened() == 1);
        assert_eq!(*hub.agent.lock().unwrap(), crate::api::user_agent());

        // Every screen quickly, twice round.
        for i in 0..24 {
            *target.lock().unwrap() = page(["following", "all", "predictions", "fantasy"][i % 4]);
            *game.lock().unwrap() = (i % 3 != 0).then(|| format!("gm_{i}"));
            std::thread::sleep(Duration::from_millis(60));
        }
        // In and out of the app, and the Mac waking three ways at once.
        for _ in 0..4 {
            in_front(false);
            std::thread::sleep(Duration::from_millis(120));
            in_front(true);
            std::thread::sleep(Duration::from_millis(120));
        }
        (0..3).for_each(|_| nudge());
        std::thread::sleep(PROVE_WITHIN + Duration::from_millis(1500));
        assert_eq!((hub.opened(), hub.open.load(Ordering::SeqCst)), (1, 1), "the socket that opened first, still");

        // Away for longer lets it go, and coming back opens one.
        in_front(false);
        hub.until("it's let go", |h| h.open.load(Ordering::SeqCst) == 0);
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(hub.opened(), 1, "none while it's away");
        in_front(true);
        hub.until("it's back", |h| h.opened() == 2);

        // Dead without a word: found by asking, and replaced.
        hub.deaf.store(true, Ordering::SeqCst);
        nudge();
        hub.until("it's replaced", |h| h.opened() == 3);
        hub.deaf.store(false, Ordering::SeqCst);

        // A server that hangs up on every one, with everything else happening too.
        hub.drops.store(true, Ordering::SeqCst);
        let before = hub.opened();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(7) {
            nudge();
            *target.lock().unwrap() = page(if t.elapsed().as_millis().is_multiple_of(2) { "all" } else { "following" });
            std::thread::sleep(Duration::from_millis(50));
        }
        let tries = hub.opened() - before;
        assert!(tries <= 7, "{tries} in 7 s");
        assert_eq!(hub.most.load(Ordering::SeqCst), 1, "never two at once");
        backend::end_test_session(session);
        held.join().expect("it ends with its session");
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
