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
use crate::api::actions::{
    ActionError, CashOut, CashOutQuote, FantasyMove, FantasyPlayers, LeagueSettings, MoveDraft, MoveOptions, PlayersQuery, TradeProposal,
    Trading,
};
use crate::api::fantasy_extras::{ExtraAct, ExtraRequest, ExtraResponse};
use crate::api::{self, Client, GameDetail, GameSummary, League, Me, MeFollow, TimelineEvent, TimelinePage};
use crate::app::State;
use crate::cashout;
use crate::live::{self, Conn};
use crate::{demo, log};

pub type Result<T> = std::result::Result<T, api::Error>;

#[derive(Clone, Debug)]
pub enum Request {
    Boot,
    Older {
        follows: String,
        before: String,
    },
    Game(String),
    Predictions,
    Fantasy,
    League(String),
    /// A Fantasy extra (race, days, other Matchups, Activity, What-if, History, Who Has?, Alert
    /// levels): `api::fantasy_extras`.
    Extra(ExtraRequest),
    /// An action, or a read that goes with one.
    Act(Act),
}

/// What the Viewer does (POSTs with an Idempotency-Key each), and the reads around them.
#[derive(Clone, Debug)]
pub enum Act {
    Follow {
        key: String,
        kind: &'static str,
        target: String,
        following: bool,
    },
    React {
        key: String,
        item_id: String,
        emoji: Option<String>,
    },
    ReadMarker {
        key: String,
        read_at: String,
    },
    LeagueOrder {
        key: String,
        order: Vec<League>,
        hidden: Vec<League>,
    },
    CashOut(cashout::Effect),
    Trades,
    Decide {
        key: String,
        id: String,
        approve: bool,
    },
    Moves(String),
    Players {
        league_id: String,
        query: PlayersQuery,
    },
    Move {
        key: String,
        league_id: String,
        move_id: String,
        draft: MoveDraft,
    },
    /// Re-read `/me` (after a Follow whose answer was lost).
    Me,
    /// A Fantasy extra's action (a Who Has? answer, Alert levels).
    Extra(ExtraAct),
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
    Extra(ExtraResponse),
    Live(Vec<TimelineEvent>),
    /// After a reconnect: the first page and the Games again, merged by id.
    GapFilled(TimelinePage, Vec<GameSummary>),
    Conn(Conn),
    Followed(std::result::Result<Vec<MeFollow>, ActionError>),
    Reacted {
        item_id: String,
        emoji: Option<String>,
        result: std::result::Result<(), ActionError>,
    },
    ReadMarked {
        read_at: String,
        result: std::result::Result<(), ActionError>,
    },
    LeagueOrdered(std::result::Result<LeagueSettings, ActionError>),
    Quoted(std::result::Result<CashOutQuote, ActionError>),
    CashOutStatus(std::result::Result<CashOut, String>),
    Sold(std::result::Result<CashOut, ActionError>),
    /// A Combo's request closed (nothing to show).
    CashOutClosed,
    Trades(Result<Trading>),
    Decided {
        id: String,
        result: std::result::Result<Option<TradeProposal>, ActionError>,
    },
    Moves {
        league_id: String,
        result: Result<MoveOptions>,
    },
    Players {
        league_id: String,
        query: PlayersQuery,
        result: Result<FantasyPlayers>,
    },
    MoveMade {
        league_id: String,
        move_id: String,
        result: std::result::Result<FantasyMove, ActionError>,
    },
    Me(Result<Me>),
}

fn act(client: &Client, a: Act) -> Response {
    use cashout::Effect;
    match a {
        Act::Follow { key, kind, target, following } => Response::Followed(client.follow(&key, kind, &target, following)),
        Act::React { key, item_id, emoji } => {
            let result = client.react(&key, &item_id, emoji.as_deref());
            Response::Reacted { item_id, emoji, result }
        }
        Act::ReadMarker { key, read_at } => {
            let result = client.read_marker(&key, &read_at);
            Response::ReadMarked { read_at, result }
        }
        Act::LeagueOrder { key, order, hidden } => Response::LeagueOrdered(client.league_order(&key, &order, &hidden)),
        Act::CashOut(Effect::Quote { prediction_id, key, count }) => Response::Quoted(client.cash_out_quote(&key, &prediction_id, count)),
        Act::CashOut(Effect::Poll { cash_out_id }) => {
            Response::CashOutStatus(client.cash_out_status(&cash_out_id).map_err(|e| e.user_message()))
        }
        Act::CashOut(Effect::Sell { prediction_id, key, cash_out_id, quote_id, min_proceeds }) => {
            Response::Sold(client.cash_out(&key, &prediction_id, &cash_out_id, &quote_id, min_proceeds))
        }
        Act::CashOut(Effect::Cancel { cash_out_id, key }) => {
            if let Err(e) = client.cancel_cash_out(&key, &cash_out_id) {
                log::info("cash-out", format!("cancel {cash_out_id}: {e:?}"));
            }
            Response::CashOutClosed
        }
        Act::CashOut(Effect::Refresh) => Response::CashOutClosed,
        Act::Trades => Response::Trades(client.trades()),
        Act::Decide { key, id, approve } => {
            let result = client.decide_trade(&key, &id, approve);
            Response::Decided { id, result }
        }
        Act::Moves(league_id) => {
            let result = client.moves(&league_id);
            Response::Moves { league_id, result }
        }
        Act::Players { league_id, query } => {
            let result = client.available_players(&league_id, &query);
            Response::Players { league_id, query, result }
        }
        Act::Move { key, league_id, move_id, draft } => {
            let result = client.roster_move(&key, &league_id, &move_id, &draft);
            Response::MoveMade { league_id, move_id, result }
        }
        Act::Me => Response::Me(client.me()),
        Act::Extra(a) => Response::Extra(client.extra_act(a)),
    }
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
        Request::Extra(r) => Response::Extra(client.extra(r)),
        Request::Act(a) => act(client, a),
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
    client: Client,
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
    let session_client = client.clone();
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
    Session { id, inbox: Mutex::new(tx), client: session_client }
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
            // Actions on their own thread: a retrying POST never holds up reads.
            Backend::Threaded(s) if matches!(req, Request::Act(_)) => {
                let (id, client) = (s.id, s.client.clone());
                let spawned = std::thread::Builder::new().name("sportsline-action".into()).spawn(move || deliver(id, fetch(&client, req)));
                if let Err(e) = spawned {
                    log::warn("backend", format!("couldn't start an action: {e}"));
                }
                vec![]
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
