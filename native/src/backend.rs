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
use std::sync::{Arc, Mutex, OnceLock};

use rune::{AppHandle, Tx};

use crate::api::accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use crate::api::actions::{
    ActionError, CashOut, CashOutQuote, FantasyMove, FantasyPlayers, LeagueSettings, MoveDraft, MoveOptions, MyReactions, PlayersQuery,
    TradeProposal, Trading,
};
use crate::api::entity::{EntityAnswer, EntityRead};
use crate::api::fantasy_extras::{ExtraAct, ExtraRequest, ExtraResponse};
use crate::api::{
    self, Client, GameDetail, GameSummary, League, MeFollow, TimelineEvent, TimelinePage, TimelineQuery, TimelineScopes, TimelineStakes,
    ViewerState,
};
use crate::app::State;
use crate::cashout;
use crate::live::{self, Conn};
use crate::{demo, log};

pub type Result<T> = std::result::Result<T, api::Error>;

#[derive(Clone, Debug)]
pub enum Request {
    Boot,
    /// A Scope's first page (switching tabs; `/live` follows it).
    Timeline(TimelineQuery),
    /// The next older page (of `day`; None: today's).
    Older {
        query: TimelineQuery,
        before: String,
        day: Option<String>,
    },
    /// A past Sports Day: the Scope's first page and the day's Games.
    Day {
        query: TimelineQuery,
        day: String,
    },
    /// The tabs again (after the League order changed).
    Scopes,
    /// What these `/live` upserts did for the Viewer (they carry no Stakes).
    Stakes(Vec<String>),
    Game(String),
    Predictions,
    Fantasy,
    League(String),
    /// Every Game on a Sports Day, for a Lineup whose week the Timeline isn't showing.
    #[cfg(feature = "phone")]
    Games(String),
    /// What the Viewer still needs of the Games a filter shows.
    #[cfg(feature = "phone")]
    Outlook(String),
    /// A Fantasy extra (race, days, other Matchups, Activity, What-if, History, Who Has?, Alert
    /// levels): `api::fantasy_extras`.
    Extra(ExtraRequest),
    /// The entity pane's reads (Play, Player, Team, a Game opened in it).
    Entity(EntityRead),
    /// An action, or a read that goes with one.
    Act(Act),
}

impl Request {
    /// Whether it gets a thread of its own, so a Scope's page never waits behind it.
    fn may_be_slow(&self) -> bool {
        #[cfg(feature = "phone")]
        if matches!(self, Request::Games(_) | Request::Outlook(_)) {
            return true;
        }
        matches!(self, Request::Act(_) | Request::Predictions | Request::Fantasy | Request::League(_))
    }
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
    /// The Viewer's own Reactions, newest first; `turn` comes back with them.
    Reactions {
        turn: u32,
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
    /// A roster move from the phone, which it has written down first, and the reads around it.
    #[cfg(feature = "phone")]
    Roster(crate::phone::moves::net::Ask),
    /// A Lineup: reading it, and a change the phone has written down first.
    #[cfg(feature = "lineup")]
    Lineup(crate::phone::lineup::net::Ask),
    CashOut(cashout::Effect),
    /// A sale held for on the phone, which it has written down first.
    #[cfg(feature = "cash-out")]
    Sale(crate::phone::cash_out::net::Ask),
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
        /// The period the Viewer was shown it lands in.
        lands: Option<i64>,
    },
    /// Re-read `/viewer` (after a Follow whose answer was lost).
    Viewer,
    /// Sharp picks, odds windows, Alert levels, the price display (app/extras.rs).
    More(crate::app::extras::Ask, crate::app::extras::Before),
    /// A Fantasy extra's action (a Who Has? answer, Alert levels).
    Extra(ExtraAct),
    /// What only the phone asks (phone/ask.rs).
    #[cfg(feature = "phone")]
    Phone(crate::phone::ask::PhoneAsk),
}

pub struct Boot {
    pub me: ViewerState,
    pub scopes: TimelineScopes,
    /// The Scope it opened on, and how it was asked for.
    pub scope: String,
    pub query: TimelineQuery,
    pub page: TimelinePage,
    pub games: Vec<GameSummary>,
}

impl Boot {
    /// What `/live` subscribes with for the first page.
    pub fn follows(&self) -> String {
        live_follows(&self.query, &self.page)
    }
}

/// The Follows `/live` takes for a page: what the server resolved its Scope to.
pub fn live_follows(_query: &TimelineQuery, page: &TimelinePage) -> String {
    page.follows.clone()
}

#[allow(clippy::large_enum_variant)] // one at a time, moved once: a message, not a store
pub enum Response {
    #[cfg(feature = "phone")]
    Phone(crate::phone::ask::PhoneAnswer),
    Booted(Result<Boot>),
    Page(TimelineQuery, Result<TimelinePage>),
    Scopes(Result<TimelineScopes>),
    /// Stakes for `/live` upserts, by id.
    Stakes(Result<TimelineStakes>),
    /// An older page, for the Scope it was asked for.
    Older(TimelineQuery, Result<TimelinePage>),
    /// A past Sports Day's first page and Games, for the Scope and day asked for.
    Day {
        query: TimelineQuery,
        day: String,
        result: Result<(TimelinePage, Vec<GameSummary>)>,
    },
    Game(String, Result<GameDetail>),
    Predictions(Result<(Predictions, PredictionRecord)>),
    Fantasy(Result<Fantasy>),
    League(String, Result<FantasyLeaguePage>),
    #[cfg(feature = "phone")]
    Games(String, Result<Vec<GameSummary>>),
    #[cfg(feature = "phone")]
    Outlook(String, Result<crate::api::outlook::Outlook>),
    Extra(ExtraResponse),
    Entity(Box<EntityAnswer>),
    Live(Vec<TimelineEvent>),
    /// Games as they stand that the Scope doesn't cover, for the Lineups: only ones already held.
    Boards(Vec<GameSummary>),
    /// The open Game's events from `/live`, whatever the Scope covers: for its pane, not the Timeline.
    GameLive(String, Vec<TimelineEvent>),
    /// After a reconnect: the first page and the Games again, merged by id.
    /// After a catch-up reset (or from a server without catch-up): the Scope's first page and
    /// the Games, read again in place of what was held.
    GapFilled(TimelineQuery, TimelinePage, Vec<GameSummary>),
    /// After a (re)connect: the changes since the cursor, for the Scope they were asked for.
    Changes(TimelineQuery, Vec<TimelineEvent>),
    Conn(Conn),
    Followed(std::result::Result<Vec<MeFollow>, ActionError>),
    Reacted {
        item_id: String,
        emoji: Option<String>,
        result: std::result::Result<(), ActionError>,
    },
    Reactions {
        turn: u32,
        result: Result<MyReactions>,
    },
    ReadMarked {
        read_at: String,
        result: std::result::Result<(), ActionError>,
    },
    LeagueOrdered(std::result::Result<LeagueSettings, ActionError>),
    /// By the key it was asked with: another sheet, or another count, may have been asked for since.
    Quoted(String, std::result::Result<CashOutQuote, ActionError>),
    CashOutStatus(std::result::Result<CashOut, String>),
    Sold(std::result::Result<CashOut, ActionError>),
    /// A Combo's request closed (nothing to show).
    CashOutClosed,
    #[cfg(feature = "cash-out")]
    Sale(Box<crate::phone::cash_out::net::Answer>),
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
    #[cfg(feature = "phone")]
    Roster(Box<crate::phone::moves::net::Answer>),
    #[cfg(feature = "lineup")]
    Lineup(Box<crate::phone::lineup::net::Answer>),
    MoveMade {
        league_id: String,
        move_id: String,
        result: std::result::Result<FantasyMove, ActionError>,
    },
    Viewer(Result<ViewerState>),
    More(crate::app::extras::Answer),
}

fn act(client: &Client, a: Act) -> Response {
    #[cfg(any(not(target_os = "ios"), feature = "cash-out"))]
    use cashout::Effect;
    match a {
        Act::Follow { key, kind, target, following } => Response::Followed(client.follow(&key, kind, &target, following)),
        Act::React { key, item_id, emoji } => {
            let result = client.react(&key, &item_id, emoji.as_deref());
            Response::Reacted { item_id, emoji, result }
        }
        Act::Reactions { turn } => Response::Reactions { turn, result: client.my_reactions() },
        Act::ReadMarker { key, read_at } => {
            let result = client.read_marker(&key, &read_at);
            Response::ReadMarked { read_at, result }
        }
        Act::LeagueOrder { key, order, hidden } => Response::LeagueOrdered(client.league_order(&key, &order, &hidden)),
        // No build for the iPhone can approve a trade or move a roster yet, or sell without the
        // `cash-out` feature (docs/design/iphone.md, "Builds"): the calls aren't compiled in, whatever
        // a screen does, and ios/check-app.sh looks.
        #[cfg(target_os = "ios")]
        Act::Decide { .. } | Act::Move { .. } => {
            log::warn("act", "not in the iPhone app");
            Response::CashOutClosed
        }
        #[cfg(all(target_os = "ios", not(feature = "cash-out")))]
        Act::CashOut(_) => {
            log::warn("act", "not in the iPhone app");
            Response::CashOutClosed
        }
        // On the phone a sale is written down before it's sent: `Act::Sale`, never this.
        #[cfg(feature = "cash-out")]
        Act::CashOut(Effect::Sell { .. }) => {
            log::warn("act", "a sale that wasn't written down isn't sent");
            Response::CashOutClosed
        }
        #[cfg(feature = "cash-out")]
        Act::Sale(ask) => Response::Sale(Box::new(crate::phone::cash_out::net::run(client, ask))),
        #[cfg(feature = "cash-out")]
        Act::CashOut(Effect::Quote { key, .. }) if !crate::phone::cash_out::net::may_sell(&client.base) => {
            Response::Quoted(key, Err(crate::phone::cash_out::net::refusal()))
        }
        #[cfg(any(not(target_os = "ios"), feature = "cash-out"))]
        Act::CashOut(Effect::Quote { prediction_id, key, count }) => {
            let r = client.cash_out_quote(&key, &prediction_id, count);
            Response::Quoted(key, r)
        }
        #[cfg(any(not(target_os = "ios"), feature = "cash-out"))]
        Act::CashOut(Effect::Poll { cash_out_id }) => {
            Response::CashOutStatus(client.cash_out_status(&cash_out_id).map_err(|e| e.user_message()))
        }
        #[cfg(not(any(target_os = "ios", feature = "cash-out")))]
        Act::CashOut(Effect::Sell { prediction_id, key, cash_out_id, quote_id, min_proceeds }) => {
            Response::Sold(client.cash_out(&key, &prediction_id, &cash_out_id, &quote_id, min_proceeds))
        }
        #[cfg(any(not(target_os = "ios"), feature = "cash-out"))]
        Act::CashOut(Effect::Cancel { cash_out_id, key }) => {
            if let Err(e) = client.cancel_cash_out(&key, &cash_out_id) {
                log::info("cash-out", format!("cancel {cash_out_id}: {e:?}"));
            }
            Response::CashOutClosed
        }
        #[cfg(any(not(target_os = "ios"), feature = "cash-out"))]
        Act::CashOut(Effect::Refresh) => Response::CashOutClosed,
        Act::Trades => Response::Trades(client.trades()),
        #[cfg(not(target_os = "ios"))]
        Act::Decide { key, id, approve } => {
            let result = client.decide_trade(&key, &id, approve);
            Response::Decided { id, result }
        }
        #[cfg(feature = "phone")]
        Act::Roster(ask) => Response::Roster(Box::new(crate::phone::moves::net::run(client, ask))),
        #[cfg(feature = "lineup")]
        Act::Lineup(ask) => Response::Lineup(Box::new(crate::phone::lineup::net::run(client, ask))),
        Act::Moves(league_id) => {
            let result = client.moves(&league_id);
            Response::Moves { league_id, result }
        }
        Act::Players { league_id, query } => {
            let result = client.available_players(&league_id, &query);
            Response::Players { league_id, query, result }
        }
        #[cfg(not(target_os = "ios"))]
        Act::Move { key, league_id, move_id, draft, lands } => {
            let result = client.roster_move(&key, &league_id, &move_id, &draft, lands);
            Response::MoveMade { league_id, move_id, result }
        }
        Act::Viewer => Response::Viewer(client.viewer()),
        Act::More(ask, before) => Response::More(ask.run(client, before)),
        Act::Extra(a) => Response::Extra(client.extra_act(a)),
        #[cfg(feature = "phone")]
        Act::Phone(a) => Response::Phone(a.run(client)),
    }
}

/// `/viewer` (with the tabs) → the first page of the Games filter last chosen → `/games`.
pub fn boot(client: &Client) -> Result<Boot> {
    let me = client.viewer()?;
    let scopes = me.scopes.clone();
    let kept = crate::prefs::load().last_league;
    let scope = crate::timeline::games_filter(kept.as_deref(), &scopes.leagues, !me.follows.is_empty());
    let query = TimelineQuery::Scope(scope.clone());
    let page = client.timeline(&query, None)?;
    let games = client.games()?;
    Ok(Boot { me, scopes, scope, query, page, games })
}

fn fetch(client: &Client, req: Request) -> Response {
    match req {
        Request::Boot => Response::Booted(boot(client)),
        Request::Timeline(query) => {
            let r = client.timeline(&query, None);
            Response::Page(query, r)
        }
        Request::Scopes => Response::Scopes(client.timeline_scopes()),
        Request::Stakes(ids) => Response::Stakes(client.timeline_stakes(&ids)),
        Request::Older { query, before, day } => {
            let r = client.timeline_on(&query, Some(&before), day.as_deref());
            Response::Older(query, r)
        }
        Request::Day { query, day } => {
            let result = client.timeline_on(&query, None, Some(&day)).and_then(|page| Ok((page, client.games_on(Some(&day))?)));
            Response::Day { query, day, result }
        }
        Request::Game(id) => {
            let r = client.game(&id);
            Response::Game(id, r)
        }
        // The whole Record goes unread (its summary is asked for by range): a phone doesn't fetch it,
        // every 30 seconds least of all.
        #[cfg(feature = "phone")]
        Request::Predictions => Response::Predictions(
            client.predictions().map(|p| (p, crate::api::accounts::PredictionRecord { linked: true, record: vec![] })),
        ),
        #[cfg(not(feature = "phone"))]
        Request::Predictions => Response::Predictions(client.predictions().and_then(|p| Ok((p, client.prediction_record()?)))),
        Request::Fantasy => Response::Fantasy(client.fantasy()),
        #[cfg(feature = "phone")]
        Request::Games(day) => {
            let r = client.games_on(Some(&day));
            Response::Games(day, r)
        }
        #[cfg(feature = "phone")]
        Request::Outlook(scope) => {
            let r = client.outlook(&scope);
            Response::Outlook(scope, r)
        }
        Request::League(id) => {
            let r = client.fantasy_league(&id);
            Response::League(id, r)
        }
        Request::Extra(r) => Response::Extra(client.extra(r)),
        Request::Entity(r) => Response::Entity(Box::new(client.read_entity(r))),
        Request::Act(a) => act(client, a),
    }
}

// ---------------------------------------------------------------- Sessions

static HANDLE: OnceLock<AppHandle<State>> = OnceLock::new();
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Called once, before the app runs, so threads can reach the UI.
/// The running app's handle (None in tests and headless tooling until `install`).
pub fn handle() -> Option<&'static AppHandle<State>> {
    HANDLE.get()
}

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

/// A session with no app around it, for tests of what runs under one.
#[cfg(test)]
pub fn test_session() -> u64 {
    SESSION.fetch_add(1, Ordering::SeqCst) + 1
}

#[cfg(test)]
pub fn end_test_session(session: u64) {
    let _ = SESSION.compare_exchange(session, session + 1, Ordering::SeqCst, Ordering::SeqCst);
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
    /// The Game open on screen, whose events `/live` hands over whatever the Scope covers.
    game: live::GameTarget,
}

/// What a session shows of its `/live`: the Scope, and the Follows it resolved to. The worker
/// moves it when the Viewer switches Scope; the socket stays.
pub type Target = Arc<Mutex<live::Target>>;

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
    let target: Target = Arc::new(Mutex::new(live::Target::default()));
    let worker_target = target.clone();
    let game: live::GameTarget = Arc::new(Mutex::new(None));
    let shown_game = game.clone();
    let spawned = std::thread::Builder::new().name("sportsline-worker".into()).spawn(move || {
        while let Ok(req) = rx.recv() {
            if !is_current(id) {
                break;
            }
            let r = fetch(&worker, req);
            // A new Scope's page (today's, or a past day's): `/live` is narrowed to its Follows.
            let page = match &r {
                Response::Page(q, Ok(page)) | Response::Day { query: q, result: Ok((page, _)), .. } => Some((q, page)),
                _ => None,
            };
            if let Some((q, page)) = page
                && let Ok(mut t) = worker_target.lock()
            {
                *t = live::Target { query: Some(q.clone()), follows: live_follows(q, page), cursor: page.cursor };
            }
            deliver(id, r);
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
        let first = b.as_ref().ok().map(|b| live::Target { query: Some(b.query.clone()), follows: b.follows(), cursor: b.page.cursor });
        deliver(id, Response::Booted(b));
        if let Some(first) = first {
            if let Ok(mut t) = target.lock() {
                *t = first;
            }
            live::run(id, client, target, shown_game);
        }
    });
    if let Err(e) = booting {
        log::warn("backend", format!("couldn't start loading: {e}"));
    }
    Session { id, inbox: Mutex::new(tx), client: session_client, game }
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

    /// Hand over every event of `game` (the one open on screen); None stops.
    pub fn watch_game(&self, game: Option<String>) {
        if let Backend::Threaded(s) = self
            && let Ok(mut g) = s.game.lock()
        {
            *g = game;
        }
    }

    /// The session's own client, to start it over with.
    pub fn session_client(&self) -> Option<Client> {
        match self {
            Backend::Threaded(s) => Some(s.client.clone()),
            Backend::Inline(c) => Some(c.clone()),
            Backend::None | Backend::Demo => None,
        }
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
                    (Response::Booted(Ok(b)), true) => Some(match live::connect(client, &b.follows()) {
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
            // Actions on their own thread: a retrying POST never holds up reads. So are the
            // account reads (Kalshi, ESPN, Sleeper behind them can be slow): a Scope's page never
            // waits behind them.
            Backend::Threaded(s) if req.may_be_slow() => {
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
