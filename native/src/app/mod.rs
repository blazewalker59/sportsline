//! The app's state, what the Viewer can do to it, and the one reducer every answer from the
//! server goes through (`State::apply`).

pub mod act;
pub mod entity;
mod scenes;
pub mod sign_in;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::{App, AppSpec, KeyEvent, MenuItem, Titlebar, Tx};

use crate::api::accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use crate::api::actions::{MoveOptions, Scope, Trading};
use crate::api::{self, Client, GameDetail, League, TimelineEvent};
use crate::backend::{self, Backend, Request, Response};
use crate::config::Config;
use crate::live::Conn;
use crate::timeline::Timeline;
use crate::{auth, demo, log};
use act::{Account, CashSheet, MoveSheet, Notice, Players, TradeDesk};

/// Who's signed in, or why nobody is.
#[derive(Clone, Debug, PartialEq)]
pub enum Auth {
    /// Demo mode: sample data, no server.
    Demo,
    /// A token from the Keychain, or `SPORTSLINE_TOKEN` (a developer's override, never stored).
    SignedIn { from_env: bool },
    /// Reading the Keychain at launch.
    Checking,
    /// The sign-in screen, with the last attempt's error if any.
    SignedOut(Option<String>),
    /// The browser is on /native/connect; the loopback listener waits.
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Timeline,
    Predictions,
    Fantasy,
    /// League order and hidden Leagues, and League Follows.
    Settings,
}

/// A screen's data: not asked for yet, on its way, here, or failed (with what to tell the Viewer).
#[derive(Debug)]
pub enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Failed(String),
    /// This Mac lacks the scope (switched on per Mac on the web's Agents page).
    Locked(Scope),
}

impl<T> Load<T> {
    fn from(r: backend::Result<T>) -> Self {
        match r {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e.user_message()),
        }
    }

    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// The Game open beside the Timeline.
pub struct Detail {
    pub id: String,
    pub load: Load<GameDetail>,
}

/// The demo's ticker: a Play every few seconds, as `/live` would bring them.
pub struct Ticker {
    pub on: bool,
    next: f64,
    n: u32,
}

pub struct State {
    pub config: Config,
    pub auth: Auth,
    pub backend: Backend,
    pub conn: Conn,
    pub tab: Tab,
    pub dark: Option<bool>,
    /// A problem the Viewer should see (not one that a screen already shows).
    pub error: Option<String>,

    // Timeline
    pub viewer: Option<String>,
    pub leagues: Vec<League>,
    pub follows: String,
    pub tl: Timeline,
    pub filter: Option<League>,
    pub selected: Option<String>,
    pub detail: Option<Detail>,
    pub loading_older: bool,
    /// Non-empty `/live` frames applied, and gap refetches after reconnects.
    pub frames: u32,
    pub refetches: u32,

    // Predictions and Fantasy
    pub preds: Load<(Predictions, PredictionRecord)>,
    pub pred_sel: Option<String>,
    pub fantasy: Load<Fantasy>,
    pub league: Option<(String, Load<FantasyLeaguePage>)>,
    pub matchup_sel: Option<String>,

    // Sign-in
    // Actions
    pub account: Account,
    pub cash: Option<CashSheet>,
    pub trades: Load<Trading>,
    pub desk: TradeDesk,
    pub moves: std::collections::HashMap<String, Load<MoveOptions>>,
    pub move_sheet: Option<MoveSheet>,
    pub players: Option<Players>,
    pub players_search: rune::TextEdit,
    pub notice: Option<Notice>,
    /// The Play opened in the Game pane (its Reactions and Follows).
    pub play_open: Option<String>,
    /// The entity pane above the Game: Plays, Players, Teams and Games, with back and forward.
    pub pane: entity::Pane,

    pub signin_cancel: Option<Arc<AtomicBool>>,
    pub signin_url: Option<String>,

    pub ticker: Ticker,
    /// Set by tooling scenes that inject data, shown in the header so screenshots don't lie.
    pub note: Option<&'static str>,
}

impl State {
    /// A fresh app for `config`: signed in with the env token, else checking the Keychain.
    pub fn new(config: Config) -> State {
        let auth = if config.token.is_some() { Auth::SignedIn { from_env: true } } else { Auth::Checking };
        State {
            config,
            auth,
            backend: Backend::None,
            conn: Conn::Connecting,
            tab: Tab::Timeline,
            dark: None,
            error: None,
            viewer: None,
            leagues: vec![],
            follows: String::new(),
            tl: Timeline::default(),
            filter: None,
            selected: None,
            detail: None,
            loading_older: false,
            frames: 0,
            refetches: 0,
            preds: Load::Idle,
            pred_sel: None,
            fantasy: Load::Idle,
            league: None,
            matchup_sel: None,
            account: Account::default(),
            cash: None,
            trades: Load::Idle,
            desk: TradeDesk::default(),
            moves: Default::default(),
            move_sheet: None,
            players: None,
            players_search: rune::TextEdit::new(""),
            notice: None,
            play_open: None,
            pane: entity::Pane::default(),
            signin_cancel: None,
            signin_url: None,
            ticker: Ticker { on: false, next: 4.0, n: 0 },
            note: None,
        }
    }

    /// Demo mode, loaded.
    pub fn demo(config: Config) -> State {
        let mut s = State::new(config);
        s.start_demo();
        s
    }

    pub fn is_demo(&self) -> bool {
        self.auth == Auth::Demo
    }

    /// Ask the backend; apply whatever is ready now.
    fn request(&mut self, req: Request) {
        for r in self.backend.request(req) {
            self.apply(r);
        }
    }

    /// Everything signed-in or demo is cleared (the backend's session ends with it).
    fn clear(&mut self) {
        self.backend = Backend::None;
        self.conn = Conn::Connecting;
        self.error = None;
        self.viewer = None;
        self.leagues.clear();
        self.follows.clear();
        self.tl = Timeline::default();
        self.filter = None;
        self.selected = None;
        self.detail = None;
        self.loading_older = false;
        self.frames = 0;
        self.refetches = 0;
        self.preds = Load::Idle;
        self.pred_sel = None;
        self.fantasy = Load::Idle;
        self.league = None;
        self.matchup_sel = None;
        self.ticker.on = false;
        self.note = None;
        self.account = Account::default();
        self.cash = None;
        self.trades = Load::Idle;
        self.desk = TradeDesk::default();
        self.moves.clear();
        self.move_sheet = None;
        self.players = None;
        self.notice = None;
        self.play_open = None;
        self.pane = entity::Pane::default();
    }

    pub fn start_demo(&mut self) {
        self.cancel_sign_in();
        self.clear();
        self.auth = Auth::Demo;
        self.conn = Conn::Demo;
        self.backend = Backend::Demo;
        self.ticker.on = !rune::is_headless() && !cfg!(test);
        self.request(Request::Boot);
    }

    /// Signed in with `client`; `booted` when sign-in already loaded the Timeline.
    pub fn signed_in(&mut self, client: Client, from_env: bool, booted: Option<backend::Boot>) {
        self.clear();
        self.signin_cancel = None;
        self.signin_url = None;
        self.auth = Auth::SignedIn { from_env };
        self.backend = Backend::for_client(client, booted);
        if !matches!(self.backend, Backend::Threaded(_)) {
            self.request(Request::Boot);
        }
    }

    pub fn signed_out(&mut self, why: Option<String>) {
        log::info("auth", format!("signed out ({})", why.as_deref().unwrap_or("by the Viewer")));
        self.cancel_sign_in();
        self.clear();
        self.tab = Tab::Timeline;
        self.auth = Auth::SignedOut(why);
    }

    fn cancel_sign_in(&mut self) {
        if let Some(c) = self.signin_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.signin_url = None;
    }

    // ------------------------------------------------------------ Reducer

    /// Fold one answer into state. Returns whether anything on screen changed.
    pub fn apply(&mut self, r: Response) -> bool {
        match r {
            Response::Booted(Ok(b)) => {
                self.viewer = Some(b.me.viewer.name.clone());
                self.account.follows = b.me.follows.clone();
                self.account.read_at = b.me.read_at.clone();
                self.account.leagues =
                    Some(crate::api::actions::LeagueSettings { order: b.me.leagues.order.clone(), hidden: b.me.leagues.hidden.clone() });
                self.leagues = b.leagues;
                self.follows = b.follows;
                // Keep what `/live` already brought for the same day.
                if self.tl.sports_day != b.page.sports_day {
                    self.tl = Timeline::new(&b.page.sports_day);
                }
                self.tl.next_before = b.page.next_before;
                self.tl.with_items(b.page.items);
                self.tl.with_games(b.games);
                self.error = None;
                if self.config.dev.selftest && !rune::is_headless() {
                    self.load_older();
                    let id = self.tl.ordered_games().first().map(|g| g.id.clone());
                    self.select(id);
                }
            }
            Response::Booted(Err(e)) if e.is_unauthorized() => {
                // A revoked or expired token: forget the saved one (off the UI thread) and ask again.
                if self.auth == (Auth::SignedIn { from_env: false }) {
                    let base = self.config.base.clone();
                    std::thread::spawn(move || auth::forget(&base));
                }
                self.signed_out(Some(e.user_message()));
            }
            Response::Booted(Err(e)) => {
                log::warn("boot", e.to_string());
                self.conn = Conn::Offline(e.user_message());
                self.error = Some(e.user_message());
            }
            Response::Older(r) => {
                self.loading_older = false;
                match r {
                    Ok(page) => {
                        self.tl.next_before = page.next_before;
                        self.tl.with_items(page.items);
                    }
                    Err(e) => self.error = Some(e.user_message()),
                }
            }
            Response::Game(id, r) => {
                let Some(d) = self.detail.as_mut().filter(|d| d.id == id) else { return false };
                d.load = Load::from(r);
            }
            Response::Predictions(r) => self.preds = Load::from(r),
            Response::Fantasy(r) => self.fantasy = Load::from(r),
            Response::League(id, r) => {
                let Some((open, slot)) = self.league.as_mut().filter(|(open, _)| *open == id) else { return false };
                let _ = open;
                *slot = Load::from(r);
            }
            Response::Entity(a) => return self.apply_entity(*a),
            Response::Live(events) => {
                self.frames += 1;
                return self.apply_events(events);
            }
            Response::GapFilled(page, games) => {
                self.refetches += 1;
                self.tl.with_items(page.items);
                self.tl.with_games(games);
            }
            Response::Conn(c) => {
                if self.conn == c {
                    return false;
                }
                self.conn = c;
            }
            other => return self.apply_action(other),
        }
        true
    }

    /// `/live` events into the Timeline, and into the open Game Detail for its Game.
    pub fn apply_events(&mut self, events: Vec<TimelineEvent>) -> bool {
        if let Some(Detail { id, load: Load::Ready(d) }) = &mut self.detail {
            for ev in &events {
                match ev {
                    TimelineEvent::Upsert { item } if &item.game_id == id => match d.items.iter_mut().find(|i| i.id == item.id) {
                        Some(slot) => *slot = (**item).clone(),
                        None => d.items.push((**item).clone()),
                    },
                    TimelineEvent::Remove { id: gone, .. } => d.items.retain(|i| &i.id != gone),
                    TimelineEvent::Game { game } if &game.id == id => d.game = (**game).clone(),
                    _ => {}
                }
            }
            d.items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
        }
        self.apply_entity_events(&events);
        self.tl.apply(events)
    }

    // ------------------------------------------------------------ Actions

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            Tab::Predictions if matches!(self.preds, Load::Idle) => {
                self.load_predictions();
                self.load_trades();
            }
            Tab::Fantasy if matches!(self.fantasy, Load::Idle) => self.load_fantasy(),
            _ => {}
        }
    }

    pub fn load_predictions(&mut self) {
        self.preds = Load::Loading;
        self.request(Request::Predictions);
    }

    pub fn load_fantasy(&mut self) {
        self.fantasy = Load::Loading;
        self.request(Request::Fantasy);
    }

    pub fn open_league(&mut self, id: String) {
        self.league = Some((id.clone(), Load::Loading));
        self.request(Request::League(id));
    }

    /// Open a Game beside the Timeline; the same Game again closes it.
    pub fn select(&mut self, id: Option<String>) {
        self.pane.reset();
        if id.is_some() && id == self.selected {
            self.selected = None;
            self.detail = None;
            return;
        }
        self.selected = id.clone();
        let Some(id) = id else {
            self.detail = None;
            return;
        };
        self.detail = Some(Detail { id: id.clone(), load: Load::Loading });
        self.request(Request::Game(id));
    }

    pub fn load_older(&mut self) {
        let Some(before) = self.tl.next_before.clone() else { return };
        if self.loading_older {
            return;
        }
        self.loading_older = true;
        self.request(Request::Older { follows: self.follows.clone(), before });
    }

    /// Open a Prediction in the pane; the same one again closes it.
    pub fn select_prediction(&mut self, id: String) {
        self.pred_sel = if self.pred_sel.as_deref() == Some(&id) { None } else { Some(id) };
    }

    /// Open a league's Matchup in the pane (and its roster moves, for ESPN); again closes it.
    pub fn select_matchup(&mut self, id: String) {
        if self.matchup_sel.as_deref() == Some(&id) {
            self.matchup_sel = None;
            return;
        }
        self.players = None;
        let espn = self.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == id)).is_some_and(|l| l.provider == "espn");
        if espn && !self.moves.contains_key(&id) {
            self.load_moves(&id);
        }
        self.matchup_sel = Some(id);
    }

    /// Esc: the topmost thing open closes (a sheet, a notice, then the pane).
    pub fn dismiss(&mut self) -> bool {
        if self.move_sheet.take().is_some() || self.desk.confirm.take().is_some() {
            return true;
        }
        if self.cash.is_some() {
            self.close_cash_out();
            return true;
        }
        if self.notice.take().is_some() {
            return true;
        }
        self.close_pane()
    }

    /// Close the screen's pane (Close, or Esc). Whether there was one.
    pub fn close_pane(&mut self) -> bool {
        if self.tab == Tab::Timeline && self.pane_back(None) {
            return true;
        }
        match self.tab {
            Tab::Timeline if self.detail.is_some() => self.select(None),
            Tab::Predictions if self.pred_sel.is_some() => self.pred_sel = None,
            Tab::Fantasy if self.players.is_some() => self.players = None,
            Tab::Fantasy if self.matchup_sel.is_some() => self.matchup_sel = None,
            _ => return false,
        }
        true
    }
}

/// The app's clock: the Read Marker's save, the cash-out sheet, the demo's ticker.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let clock = std::time::Instant::now();
    let mut changed = s.flush_read_marker(clock);
    changed |= s.tick_cash_out(clock, tx);
    changed |= s.tick_player_detail(clock, tx);
    if let Some(due) = s.account.save_read_at {
        tx.wake_after(due.saturating_duration_since(clock));
    }
    changed | demo_tick(s, now, tx)
}

/// The demo's ticker posts a Play every 4 seconds while on.
fn demo_tick(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !s.is_demo() || !s.ticker.on {
        return false;
    }
    if now < s.ticker.next {
        tx.wake_after(Duration::from_secs_f64(s.ticker.next - now));
        return false;
    }
    let item = demo::live_pool(s.ticker.n);
    s.ticker.n += 1;
    let mut events = vec![];
    if let Some(mut g) = s.tl.games.get(&item.game_id).cloned() {
        g.score = item.score;
        if let Some(sit) = &mut g.situation {
            sit.segment_label = item.segment_label.clone();
        }
        events.push(TimelineEvent::Game { game: Box::new(g) });
    }
    events.push(TimelineEvent::Upsert { item: Box::new(item) });
    s.apply_events(events);
    tx.animated();
    s.ticker.next = now + 4.0;
    tx.wake_after(Duration::from_secs(4));
    true
}

/// Esc closes the open pane, as on the web; the entity pane's keys (back, forward, follow) first.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    entity::on_key(s, ev, tx) || (matches!(ev.key, rune::Key::Escape) && s.dismiss())
}

/// Sign in with the env token, if there is one. Headless tooling (which runs its scene before
/// `setup`) also starts here: with a token against that server, else the demo.
fn start(s: &mut State) {
    if let Some(token) = s.config.token.clone() {
        let client = Client::new(&s.config.base, &token);
        s.signed_in(client, true, None);
    } else if rune::is_headless() {
        s.start_demo();
    }
}

/// At launch, in the app: the env token, the Keychain's, or the sign-in screen.
fn setup(s: &mut State, _: rune::Waker) {
    if rune::is_headless() {
        return;
    }
    if s.config.token.is_some() {
        start(s);
        return;
    }
    let base = s.config.base.clone();
    std::thread::spawn(move || match auth::saved_token(&base) {
        Some(token) => {
            let client = Client::new(&base, &token);
            backend::on_ui(move |s, _| s.signed_in(client, false, None));
        }
        None => backend::on_ui(|s, tx| {
            s.signed_out(None);
            if s.config.dev.autosignin {
                sign_in::start(s, Some(tx));
            }
        }),
    });
}

fn init() -> State {
    let mut s = State::new(Config::from_env());
    if rune::is_headless() {
        start(&mut s);
    }
    s
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: scenes::SCENES,
        poll: Some(poll),
        on_key: Some(on_key),
        setup: Some(setup),
        ..AppSpec::new("Sportsline", (1120.0, 860.0), init, crate::ui::view)
    }
}

/// The app: its spec, its own title bar (the traffic lights over its leading inset) and menu.
pub fn build() -> App<State> {
    App::new(spec())
        .titlebar(Titlebar::new(crate::ui::TITLEBAR_H))
        .menu_item(MenuItem::new("Sign Out", |s: &mut State, _| sign_in::sign_out(s)).id("sign-out"))
        .menu_item(MenuItem::new("Try the Demo", |s: &mut State, _| s.start_demo()).id("demo"))
}

/// Run the app (the window, or headless tooling when its flags are given).
pub fn run() {
    let app = build();
    backend::install(app.handle());
    app.run();
}

/// What `api` means by All, for the tests and tooling that build follows themselves.
pub fn all_follows(me: &api::Me) -> String {
    api::all_follows(&api::row_leagues(me))
}
