//! Where the app's data comes from. The UI asks with a `Request`; every answer is a `Response`
//! that one reducer (`State::apply`) folds into state, however it arrived:
//!
//! - `Threaded` (the app): requests go to a worker thread, answers come back through
//!   `AppHandle::update` on the UI thread. Each sign-in is a session; when it ends its threads
//!   stop and their late answers are dropped.
//! - `Inline` (headless tooling and tests): the request runs on the spot.
//! - `Demo`: built-in sample data, no server.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

use rune::{AppHandle, Tx};

use crate::api::accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use crate::api::{self, Client, GameDetail, GameSummary, League, Me, TimelineEvent, TimelinePage};
use crate::app::State;
use crate::live::{self, Conn};
use crate::{demo, log};

pub type Result<T> = std::result::Result<T, api::Error>;

#[derive(Clone, Debug)]
pub enum Request {
    Boot,
    Older { follows: String, before: String },
    Game(String),
    Predictions,
    Fantasy,
    League(String),
}

pub struct Boot {
    pub me: Me,
    pub leagues: Vec<League>,
    pub follows: String,
    pub page: TimelinePage,
    pub games: Vec<GameSummary>,
}

pub enum Response {
    Booted(Result<Boot>),
    Older(Result<TimelinePage>),
    Game(String, Result<GameDetail>),
    Predictions(Result<(Predictions, PredictionRecord)>),
    Fantasy(Result<Fantasy>),
    League(String, Result<FantasyLeaguePage>),
    Live(Vec<TimelineEvent>),
    /// After a reconnect: the first page and the Games again, merged by id.
    GapFilled(TimelinePage, Vec<GameSummary>),
    Conn(Conn),
}

/// `/me` → All's follows → the first `/timeline` page and `/games`.
pub fn boot(client: &Client) -> Result<Boot> {
    let me = client.me()?;
    let leagues = api::row_leagues(&me);
    let follows = api::all_follows(&leagues);
    let page = client.timeline(&follows, None)?;
    let games = client.games()?;
    Ok(Boot { me, leagues, follows, page, games })
}

fn fetch(client: &Client, req: Request) -> Response {
    match req {
        Request::Boot => Response::Booted(boot(client)),
        Request::Older { follows, before } => Response::Older(client.timeline(&follows, Some(&before))),
        Request::Game(id) => {
            let r = client.game(&id);
            Response::Game(id, r)
        }
        Request::Predictions => Response::Predictions(client.predictions().and_then(|p| Ok((p, client.prediction_record()?)))),
        Request::Fantasy => Response::Fantasy(client.fantasy()),
        Request::League(id) => {
            let r = client.fantasy_league(&id);
            Response::League(id, r)
        }
    }
}

// ---------------------------------------------------------------- Sessions

static HANDLE: OnceLock<AppHandle<State>> = OnceLock::new();
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Called once, before the app runs, so threads can reach the UI.
pub fn install(handle: AppHandle<State>) {
    let _ = HANDLE.set(handle);
}

/// Run `f` on the UI thread (dropped before the app runs, and in tests).
pub fn on_ui(f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
    if let Some(h) = HANDLE.get() {
        h.update(f);
    }
}

/// Bring the window to the front (after the browser hands sign-in back).
pub fn activate() {
    if let Some(h) = HANDLE.get() {
        h.open();
    }
}

pub fn is_current(session: u64) -> bool {
    SESSION.load(Ordering::SeqCst) == session
}

/// Hand `response` to the UI, unless its session has ended by then.
pub fn deliver(session: u64, response: Response) {
    on_ui(move |s, tx| {
        if is_current(session) && s.apply(response) {
            tx.animated();
        }
    });
}

/// A running session: the worker's inbox. Dropping it (sign-out, demo, a new sign-in) ends it.
pub struct Session {
    id: u64,
    inbox: Mutex<Sender<Request>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = SESSION.compare_exchange(self.id, self.id + 1, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// Start a session for `client`: a worker for requests, then boot (or use `booted`, when
/// sign-in already loaded it), then hold `/live` open.
fn start(client: Client, booted: Option<Boot>) -> Session {
    let id = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = channel::<Request>();
    let worker = client.clone();
    let spawned = std::thread::Builder::new().name("sportsline-worker".into()).spawn(move || {
        while let Ok(req) = rx.recv() {
            if !is_current(id) {
                break;
            }
            deliver(id, fetch(&worker, req));
        }
    });
    if let Err(e) = spawned {
        log::warn("backend", format!("couldn't start the worker: {e}"));
    }
    let booting = std::thread::Builder::new().name("sportsline-boot".into()).spawn(move || {
        let b = match booted {
            Some(b) => Ok(b),
            None => boot(&client),
        };
        let follows = b.as_ref().ok().map(|b| b.follows.clone());
        deliver(id, Response::Booted(b));
        if let Some(follows) = follows {
            live::run(id, client, follows);
        }
    });
    if let Err(e) = booting {
        log::warn("backend", format!("couldn't start loading: {e}"));
    }
    Session { id, inbox: Mutex::new(tx) }
}

pub enum Backend {
    /// Signed out: nothing to ask.
    None,
    Demo,
    Inline(Client),
    Threaded(Session),
}

impl Backend {
    /// The app's backend for a signed-in client: threaded, or inline under headless tooling
    /// (virtual time, so it loads before the first frame).
    pub fn for_client(client: Client, booted: Option<Boot>) -> Backend {
        if rune::is_headless() { Backend::Inline(client) } else { Backend::Threaded(start(client, booted)) }
    }

    pub fn client(&self) -> Option<&Client> {
        match self {
            Backend::Inline(c) => Some(c),
            _ => None,
        }
    }

    /// Ask. Answers that are ready now come back; the rest arrive through `deliver`.
    pub fn request(&self, req: Request) -> Vec<Response> {
        match self {
            Backend::None => vec![],
            Backend::Demo => demo::respond(req).into_iter().collect(),
            Backend::Inline(client) => {
                let boot = matches!(req, Request::Boot);
                let r = fetch(client, req);
                // Headless tooling: show whether the live upgrade works; the app holds it open.
                let conn = match (&r, boot) {
                    (Response::Booted(Ok(b)), true) => Some(match live::connect(client, &b.follows) {
                        Ok(mut ws) => {
                            let _ = ws.close(None);
                            Conn::Live
                        }
                        Err(e) => Conn::Offline(e),
                    }),
                    _ => None,
                };
                std::iter::once(r).chain(conn.map(Response::Conn)).collect()
            }
            Backend::Threaded(s) => {
                let sent = s.inbox.lock().map(|tx| tx.send(req).is_ok()).unwrap_or(false);
                if !sent {
                    log::warn("backend", "the worker has stopped");
                }
                vec![]
            }
        }
    }
}
