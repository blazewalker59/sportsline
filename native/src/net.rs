//! Networking off the UI thread. Blocking HTTP (ureq) and WebSocket (tungstenite) on plain
//! threads; results go to the UI through `AppHandle::update`, which runs the closure on the UI
//! thread before the next frame.

use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{AppHandle, Tx};
use serde_json::Value;
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::State;
use crate::api::{self, Client, GameSummary, League, Me, TimelineEvent, TimelinePage};

pub static HANDLE: OnceLock<AppHandle<State>> = OnceLock::new();
static CMDS: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);
/// The signed-in session; sign-out bumps it so the old session's threads stop and their late
/// answers are dropped.
static SESSION: AtomicU64 = AtomicU64::new(0);

pub fn current() -> u64 { SESSION.load(Ordering::SeqCst) }

pub fn end_session() {
    SESSION.fetch_add(1, Ordering::SeqCst);
    *CMDS.lock().unwrap() = None;
}

/// `push`, dropped if the session it belongs to has ended by the time it runs.
pub fn push_s(session: u64, f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
    push(move |s, tx| if current() == session { f(s, tx) });
}

/// Run `f` on the UI thread with the state (no-op before the app's handle exists).
pub fn log() -> bool { std::env::var_os("SPORTSLINE_LOG").is_some() }

pub fn push(f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
    if let Some(h) = HANDLE.get() { h.update(f); }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Conn {
    Mock,
    Connecting,
    Live,
    /// Lost, waiting to retry (attempt n).
    Reconnecting(u32),
    Offline(String),
}

pub enum Cmd {
    LoadOlder { follows: String, before: String },
    LoadGame(String),
    LoadPredictions,
    LoadFantasy,
    LoadLeague(String),
}

/// Ask the worker for something; the answer arrives through `push`.
pub fn send(cmd: Cmd) {
    if let Some(tx) = CMDS.lock().unwrap().as_ref() { let _ = tx.send(cmd); }
}

pub struct Boot {
    pub me: Me,
    pub leagues: Vec<League>,
    pub follows: String,
    pub page: TimelinePage,
    pub games: Vec<GameSummary>,
}

/// `/me` → All's follows → first `/timeline` page + `/games`.
pub fn boot(client: &Client) -> Result<Boot, api::Error> {
    let me = client.me()?;
    let leagues = api::row_leagues(&me);
    let follows = api::all_follows(&leagues);
    let page = client.timeline(&follows, None)?;
    let games = client.games()?;
    Ok(Boot { me, leagues, follows, page, games })
}

/// The interactive app: boot in the background (unless sign-in already did), then serve
/// commands and hold `/live` open, all tied to a fresh session.
pub fn start(client: Client, booted: Option<Boot>) {
    end_session();
    let session = current();
    let (tx, rx) = channel::<Cmd>();
    *CMDS.lock().unwrap() = Some(tx);
    let c = client.clone();
    std::thread::Builder::new().name("sl-boot".into()).spawn(move || {
        match booted.map(Ok).unwrap_or_else(|| boot(&c)) {
            Ok(b) => {
                let follows = b.follows.clone();
                push_s(session, move |s, _| { s.apply_boot(b); if log() { eprintln!("ui: booted, {} items, {} games", s.tl.items.len(), s.tl.games.len()); } });
                let live = c.clone();
                std::thread::Builder::new().name("sl-live".into())
                    .spawn(move || run_live(session, live, follows)).ok();
            }
            // A revoked or expired token: forget it and ask again.
            Err(api::Error::Api { status: 401, .. }) => {
                if crate::auth::read_token(&c.base).as_deref() == Some(c.token()) { crate::auth::delete_token(&c.base); }
                push_s(session, |s, _| s.signed_out(Some("your sign-in has expired or was revoked".into())));
            }
            Err(e) => push_s(session, move |s, _| { s.conn = Conn::Offline(e.to_string()); s.error = Some(e.to_string()); }),
        }
    }).ok();
    std::thread::Builder::new().name("sl-cmds".into()).spawn(move || {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                Cmd::LoadOlder { follows, before } => match client.timeline(&follows, Some(&before)) {
                    Ok(page) => push_s(session, move |s, _| {
                        s.tl.next_before = page.next_before; s.tl.with_items(page.items); s.loading_older = false;
                        if log() { eprintln!("ui: older page merged, {} items", s.tl.items.len()); }
                    }),
                    Err(e) => push_s(session, move |s, _| { s.loading_older = false; s.error = Some(e.to_string()); }),
                },
                Cmd::LoadPredictions => {
                    let r = client.predictions().and_then(|p| Ok((p, client.prediction_record()?))).map_err(|e| e.to_string());
                    push_s(session, move |s, _| s.preds = crate::Load::from(r));
                }
                Cmd::LoadFantasy => {
                    let r = client.fantasy().map_err(|e| e.to_string());
                    push_s(session, move |s, _| s.fantasy = crate::Load::from(r));
                }
                Cmd::LoadLeague(id) => {
                    let r = client.fantasy_league(&id).map_err(|e| e.to_string());
                    push_s(session, move |s, _| if let Some((open, slot)) = &mut s.league { if *open == id { *slot = crate::Load::from(r); } });
                }
                Cmd::LoadGame(id) => {
                    let r = client.game(&id).map_err(|e| e.to_string());
                    push_s(session, move |s, tx| { s.set_detail(&id, r); tx.animated(); });
                }
            }
        }
    }).ok();
}

/// The web app's backoff (useHubSocket.ts): doubling to 30s, then somewhere in its upper half.
pub fn backoff(attempts: u32) -> Duration {
    let ceiling = (1000u64 << attempts.min(5)).min(30_000) as f64;
    let r = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() % 1000) as f64 / 1000.0;
    Duration::from_millis((ceiling / 2.0 + r * ceiling / 2.0) as u64)
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

pub fn connect(client: &Client, follows: &str) -> Result<Ws, String> {
    let mut req = client.live_url(follows).into_client_request().map_err(|e| e.to_string())?;
    req.headers_mut().insert("Authorization", format!("Bearer {}", client.token()).parse().unwrap());
    let (ws, _) = tungstenite::connect(req).map_err(|e| match e {
        tungstenite::Error::Http(res) => format!("/live upgrade refused: HTTP {}", res.status()),
        e => format!("/live: {e}"),
    })?;
    // A short read timeout so the loop can send its keepalive between frames.
    let timeout = Some(Duration::from_millis(500));
    match ws.get_ref() {
        MaybeTlsStream::Plain(s) => { s.set_read_timeout(timeout).ok(); }
        MaybeTlsStream::Rustls(s) => { s.get_ref().set_read_timeout(timeout).ok(); }
        _ => {}
    }
    Ok(ws)
}

/// One frame: a JSON array of events. Unknown event types are skipped, not fatal.
pub fn parse_frame(text: &str) -> Vec<TimelineEvent> {
    let Ok(Value::Array(raw)) = serde_json::from_str::<Value>(text) else { return vec![] };
    raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
}

enum Read { Frame(Vec<TimelineEvent>), Idle, Closed(String) }

fn read(ws: &mut Ws) -> Read {
    match ws.read() {
        Ok(Message::Text(t)) if t.as_str() == "pong" => Read::Idle,
        Ok(Message::Text(t)) => Read::Frame(parse_frame(t.as_str())),
        Ok(Message::Close(c)) => Read::Closed(format!("closed {c:?}")),
        Ok(_) => Read::Idle,
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Read::Idle,
        Err(e) => Read::Closed(e.to_string()),
    }
}

/// Hold `/live` open forever: ping every 25s, reconnect with backoff, and after every reconnect
/// refetch the first `/timeline` page and `/games` to fill the gap (the Hub never replays).
pub fn run_live(session: u64, client: Client, follows: String) {
    let mut attempts = 0u32;
    let mut missed = false;
    while current() == session {
        push_s(session, move |s, _| s.conn = if attempts == 0 { Conn::Connecting } else { Conn::Reconnecting(attempts) });
        if log() { eprintln!("net: connecting (attempt {attempts})"); }
        match connect(&client, &follows) {
            Ok(mut ws) => {
                if missed {
                    if let (Ok(page), Ok(games)) = (client.timeline(&follows, None), client.games()) {
                        push_s(session, move |s, tx| {
                            s.tl.with_items(page.items); s.tl.with_games(games); s.refetches += 1; tx.animated();
                            if log() { eprintln!("ui: gap refetch {} merged, {} items", s.refetches, s.tl.items.len()); }
                        });
                    }
                }
                attempts = 0;
                push_s(session, |s, _| { s.conn = Conn::Live; if log() { eprintln!("ui: conn = live"); } });
                let mut pinged = Instant::now();
                let why = loop {
                    if current() != session { ws.close(None).ok(); return; }
                    if pinged.elapsed() >= Duration::from_secs(25) {
                        if let Err(e) = ws.send(Message::text("ping")) { break e.to_string(); }
                        pinged = Instant::now();
                    }
                    match read(&mut ws) {
                        Read::Frame(events) if !events.is_empty() => push_s(session, move |s, tx| {
                            s.frames += 1;
                            if log() { eprintln!("ui: frame {} ({} events), {} items", s.frames, events.len(), s.tl.items.len()); }
                            if s.apply_events(events) { tx.animated(); }
                        }),
                        Read::Frame(_) | Read::Idle => {}
                        Read::Closed(why) => break why,
                    }
                };
                eprintln!("sportsline: /live lost: {why}");
            }
            Err(e) => {
                eprintln!("sportsline: {e}");
                let e2 = e.clone();
                push_s(session, move |s, _| s.conn = Conn::Offline(e2));
            }
        }
        missed = true;
        attempts += 1;
        push_s(session, move |s, _| s.conn = Conn::Reconnecting(attempts));
        let wait = backoff(attempts);
        if log() { eprintln!("net: retry in {wait:?}"); }
        std::thread::sleep(wait);
    }
}

/// Headless verification: connect, wait up to `wait` for the first frame carrying an upsert.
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
