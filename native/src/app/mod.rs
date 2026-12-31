//! The app's state, what the Viewer can do to it, and the one reducer every answer from the
//! server goes through (`State::apply`).

pub mod act;
pub mod commands;
pub mod entity;
pub mod extras;
pub mod fantasy_extras;
pub mod reactions;
mod scenes;
/// Scenes the headless tests draw too.
pub use scenes::{mixed, narrow_fantasy, narrow_following, narrow_predictions};
pub mod sign_in;
pub mod standings;
#[cfg(test)]
mod tests;
/// The Timeline's view and commands (WS3).
pub mod timeline;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::{App, AppSpec, KeyEvent, Titlebar, Tx};

use crate::api::accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use crate::api::actions::{MoveOptions, Scope, Trading};
use crate::api::{Client, GameDetail, League, TimelineEvent, TimelineQuery, TimelineScopes};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    /// An answer. One that failed leaves what's shown: only something read again still has it (a
    /// first read, and every read on the Mac, is `Loading` until then).
    fn settle(&mut self, r: backend::Result<T>) {
        match r {
            Err(e) if self.ready().is_some() => log::warn("load", format!("re-read failed: {e}")),
            r => *self = Load::from(r),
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
    /// The tabs and League row (`/viewer`'s, then `/timeline/scopes`).
    pub scopes: Option<TimelineScopes>,
    /// The Scope shown (`all`, `following`, `league:nfl`…) and how its pages are asked for (the
    /// Scope, or the Prediction or Matchup it's narrowed to).
    pub scope: String,
    pub query: Option<TimelineQuery>,
    /// The Viewer has Stakes for "Mine" to keep (the page's `hasStakes`).
    pub has_stakes: bool,
    /// There's something for Need to speak of (the page's `hasOutlook`).
    pub has_outlook: bool,
    /// What the Scope needs before it shows anything (the server's `setup`).
    pub setup: Option<String>,
    /// A Scope's first page is on its way.
    pub page_loading: bool,
    /// The Follows the Scope resolved to (what `/live` follows).
    pub follows: String,
    pub tl: Timeline,
    /// How the Viewer looks at the Timeline (app/timeline.rs).
    pub view: crate::timeline::View,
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
    /// Fantasy extras and local Alerts (`app/fantasy_extras.rs`).
    pub fx: fantasy_extras::Extras,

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
    /// Sharp picks, the Record, odds windows, Alerts, display settings (app/extras.rs).
    pub more: extras::More,
    /// The keymap's own state: the ⌘K palette, the ⌘/ help, hints while ⌘ is held, the pane's
    /// history (keys/).
    pub keys: crate::keys::KeyState,
    /// The entity pane above the Game: Plays, Players, Teams and Games, with back and forward.
    pub pane: entity::Pane,
    pub standings: standings::Tables,

    pub signin_cancel: Option<Arc<AtomicBool>>,
    pub signin_url: Option<String>,

    pub ticker: Ticker,
    /// In-app updates (update/): this copy, the checks, the update sheet. Kept across sign-in.
    pub update: crate::update::Updater,
    /// The iPhone front end's own state (phone/).
    #[cfg(feature = "phone")]
    pub phone: crate::phone::Phone,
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
            dark: crate::prefs::load().dark,
            error: None,
            viewer: None,
            scopes: None,
            scope: "all".into(),
            query: None,
            has_stakes: false,
            has_outlook: false,
            setup: None,
            page_loading: false,
            follows: String::new(),
            tl: Timeline::default(),
            view: timeline::fresh_view(),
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
            fx: fantasy_extras::Extras::default(),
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
            more: extras::More::new(),
            keys: crate::keys::KeyState::default(),
            pane: entity::Pane::default(),
            standings: standings::Tables::default(),
            signin_cancel: None,
            signin_url: None,
            ticker: Ticker { on: false, next: 4.0, n: 0 },
            update: crate::update::Updater::new(),
            #[cfg(feature = "phone")]
            phone: Default::default(),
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

    /// Whether the scoreboards held are how the Games stand now: `/live` brings every League's (live.rs).
    pub fn boards_are_current(&self) -> bool {
        matches!(self.conn, Conn::Live | Conn::Demo)
    }

    /// Ask the backend; apply whatever is ready now.
    pub(crate) fn request(&mut self, req: Request) {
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
        self.scopes = None;
        self.scope = "all".into();
        self.query = None;
        self.has_stakes = false;
        self.has_outlook = false;
        self.setup = None;
        self.page_loading = false;
        self.follows.clear();
        self.tl = Timeline::default();
        self.view = timeline::fresh_view();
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
        self.fx = fantasy_extras::Extras::default();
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
        self.more = extras::More::new();
        self.keys.close_overlays();
        self.keys.history = crate::keys::History::default();
        self.pane = entity::Pane::default();
        self.standings = standings::Tables::default();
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

    /// The first load failed (no connection at launch): start the session over. `/live` only
    /// begins once that load is in.
    #[cfg(feature = "phone")]
    pub fn boot_again(&mut self) {
        let Some(client) = self.backend.session_client() else { return };
        self.conn = Conn::Connecting;
        self.backend = Backend::for_client(client, None);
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
        self.note_reactions(&r);
        #[cfg(feature = "phone")]
        crate::phone::outlook::heard(self, &r);
        match r {
            Response::Booted(Ok(b)) => {
                self.viewer = Some(b.me.viewer.name.clone());
                #[cfg(feature = "phone")]
                {
                    self.phone.moves.viewer = Some(b.me.viewer.id.clone());
                    self.phone.door.is_demo = b.me.demo;
                }
                #[cfg(feature = "cash-out")]
                {
                    self.phone.sales.signed_in(&b.me.viewer.id);
                }
                self.more.price_display = b.me.price_display;
                self.account.follows = b.me.follows.clone();
                self.account.read_at = b.me.read_at.clone();
                self.account.leagues =
                    Some(crate::api::actions::LeagueSettings { order: b.me.leagues.order.clone(), hidden: b.me.leagues.hidden.clone() });
                self.follows = b.follows();
                self.scopes = Some(b.scopes);
                self.has_stakes = b.page.has_stakes;
                self.has_outlook = b.page.has_outlook;
                self.scope = b.scope;
                self.query = Some(b.query);
                self.setup = b.page.setup.clone();
                // Keep what `/live` already brought for the same day.
                if self.tl.sports_day != b.page.sports_day {
                    self.tl = Timeline::new(&b.page.sports_day);
                }
                self.tl.next_before = b.page.next_before;
                self.tl.with_items(b.page.items);
                self.tl.with_games(b.games);
                self.booted_timeline(); // WS3
                self.error = None;
                self.booted_extras();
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
            Response::Page(query, r) => {
                if self.query.as_ref() != Some(&query) || !self.view.is_today() {
                    return false; // an earlier Scope's page, or today's while a past day shows
                }
                self.page_loading = false;
                match r {
                    // A later day's page (asked after the clock passed into it): today moves on,
                    // and its page and Games are read together.
                    Ok(page) if self.roll_to(page.sports_day.clone()) => {}
                    Ok(page) => {
                        self.error = None;
                        self.follows = crate::backend::live_follows(&query, &page);
                        self.tl = self.tl.rescoped(&page.sports_day);
                        self.tl.next_before = page.next_before;
                        self.tl.with_items(page.items);
                        self.setup = page.setup;
                        self.has_stakes = page.has_stakes;
                        self.has_outlook = page.has_outlook;
                    }
                    Err(e) => self.error = Some(e.user_message()),
                }
            }
            Response::Scopes(Ok(scopes)) => self.scopes = Some(scopes),
            Response::Scopes(Err(e)) => log::info("scopes", e.to_string()),
            Response::Stakes(Ok(answer)) => {
                self.has_stakes = answer.has_stakes;
                return self.tl.with_stakes(answer);
            }
            Response::Stakes(Err(e)) => {
                log::info("stakes", e.to_string());
                return false;
            }
            // WS3: older pages, past days, the open Game's socket (app/timeline.rs).
            r @ (Response::Older(..) | Response::Day { .. } | Response::GameLive(..) | Response::Changes(..) | Response::GapFilled(..)) => {
                return self.apply_timeline(r);
            }
            Response::Game(id, r) => {
                let shown = self.game_reread(&id, &r); // opened inside the pane
                let Some(d) = self.detail.as_mut().filter(|d| d.id == id) else { return shown };
                d.load = Load::from(r);
            }
            Response::Predictions(r) => {
                #[cfg(feature = "phone")]
                if let Some(asked) = self.more.rereading.take()
                    && let Err(e) = &r
                    && self.preds.ready().is_some()
                {
                    log::warn("predictions", format!("re-read failed: {e}"));
                    if asked {
                        self.notice = Some(act::Notice { text: e.user_message(), scope: None });
                    }
                    return asked;
                }
                self.preds = Load::from(r);
                #[cfg(feature = "phone")]
                if let Load::Ready((p, _)) = &mut self.preds {
                    crate::phone::legs::in_order(&mut p.predictions);
                }
                #[cfg(feature = "phone")]
                if self.preds.ready().is_some() {
                    let percent = crate::phone::kalshi::percent_saved(self);
                    self.phone.ask.agreed(percent);
                }
            }
            Response::Fantasy(r) => {
                #[cfg(feature = "phone")]
                self.phone.fantasy.answered(r.as_ref().err().map(|e| e.user_message()), &mut self.notice);
                self.fantasy.settle(r);
                #[cfg(feature = "phone")]
                if let Load::Ready(all) = &mut self.fantasy {
                    self.phone.ask.amend(all);
                }
                #[cfg(all(feature = "phone", feature = "lineup"))]
                crate::phone::lineup::guard::was_read(self);
            }
            #[cfg(feature = "phone")]
            Response::Games(day, r) => self.phone.fantasy.games.entry(day).or_insert(Load::Idle).settle(r),
            #[cfg(feature = "phone")]
            Response::Outlook(scope, r) => crate::phone::outlook::answered(self, scope, r),
            Response::Extra(r) => return self.apply_extra(r),
            Response::League(id, r) => {
                let Some((open, slot)) = self.league.as_mut().filter(|(open, _)| *open == id) else { return false };
                let _ = open;
                slot.settle(r);
            }
            #[cfg(feature = "phone")]
            Response::Entity(a) if crate::phone::refresh::page_in(self, &a) => {}
            Response::Entity(a) => return self.apply_entity(*a),
            Response::Live(events) => {
                self.frames += 1;
                self.alert_on(&events);
                let changed = self.apply_events(events);
                self.ask_stakes();
                return changed;
            }
            Response::Boards(games) => return self.tl.apply_boards(games),
            Response::Conn(c) => {
                if self.conn == c {
                    return false;
                }
                self.conn = c;
            }
            #[cfg(feature = "phone")]
            Response::Roster(a) => return crate::phone::moves::apply(self, *a),
            #[cfg(feature = "lineup")]
            Response::Lineup(a) => return crate::phone::lineup::apply(self, *a),
            #[cfg(feature = "cash-out")]
            Response::Sale(a) => return crate::phone::cash_out::apply(self, *a),
            other => return self.apply_action(other),
        }
        true
    }

    /// `/live` events into the Timeline, and into the open Game Detail for its Game.
    pub fn apply_events(&mut self, events: Vec<TimelineEvent>) -> bool {
        self.roll_on_events(&events); // a newer Sports Day began: today moves on
        self.detail_events(&events);
        self.apply_entity_events(&events); // an open Play, Player or Game in the entity pane
        self.tl.apply(events)
    }

    // ------------------------------------------------------------ Actions

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            // Predictions and Fantasy may have loaded at boot (the Timeline's Stakes read them).
            Tab::Predictions => {
                if matches!(self.preds, Load::Idle | Load::Failed(_)) {
                    self.load_predictions();
                }
                if matches!(self.trades, Load::Idle) {
                    self.load_trades();
                }
                // Sharp picks and the Record: the first time the tab opens (or after a failure).
                if matches!(self.more.slate, Load::Idle | Load::Failed(_)) {
                    self.load_sharp();
                }
            }
            Tab::Fantasy if matches!(self.fantasy, Load::Idle | Load::Failed(_)) => self.load_fantasy(),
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
        self.select_game(id);
        self.follow_open_game();
    }

    fn select_game(&mut self, id: Option<String>) {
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
        let Some(query) = self.query.clone() else { return };
        self.view.older_failed = false;
        self.request(Request::Older { query, before, day: self.view.day.clone() });
    }

    /// Show another Scope: its first page, and `/live` follows it.
    pub fn select_scope(&mut self, scope: &str) {
        if scope == self.scope && !self.page_loading && self.query.is_some() {
            return;
        }
        if self.scopes.is_none() {
            return;
        }
        let query = TimelineQuery::Scope(scope.to_string());
        self.scope = scope.to_string();
        self.query = Some(query.clone());
        self.select(None);
        self.tl = self.tl.rescoped(&self.tl.sports_day.clone());
        self.setup = None;
        self.loading_older = false;
        self.page_loading = true;
        self.request_page(query); // WS3: on the day shown
    }

    /// The League a `league:` Scope shows, if it is one.
    pub fn scope_league(&self) -> Option<League> {
        self.scopes.as_ref()?.leagues.iter().find(|l| l.scope == self.scope).map(|l| l.league)
    }

    /// Open a Prediction in the pane; the same one again closes it.
    pub fn select_prediction(&mut self, id: String) {
        self.pred_sel = if self.pred_sel.as_deref() == Some(&id) { None } else { Some(id) };
        self.load_odds();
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
        self.matchup_opened(&id);
        self.matchup_sel = Some(id);
    }

    /// Esc: the topmost thing open closes (a sheet, a notice, then the pane).
    pub fn dismiss(&mut self) -> bool {
        if self.dismiss_update() {
            return true;
        }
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
        if self.dismiss_extras() {
            return true;
        }
        self.close_pane() || self.timeline_escape()
    }

    /// Close the screen's pane (Close, or Esc). Whether there was one.
    pub fn close_pane(&mut self) -> bool {
        // The entity pane steps back before the Game closes (Timeline); the other Matchup
        // closes before the Fantasy pane.
        if self.tab == Tab::Timeline && self.pane_back(None) {
            return true;
        }
        if self.tab == Tab::Fantasy && self.close_other_matchup() {
            return true;
        }
        match self.tab {
            Tab::Timeline if self.detail.is_some() => self.select(None),
            Tab::Timeline if self.view.catchup_open => self.view.catchup_open = false,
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
    let mut changed = poll_data(s, now, tx);
    changed |= crate::keys::poll(s, now, tx);
    changed | crate::update::poll(s, tx)
}

/// The poll without the Mac's menu bar and updater: what the iPhone runs too.
pub(crate) fn poll_data(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let clock = std::time::Instant::now();
    // A later Sports Day on the clock than the Timeline's today: today's page is asked for.
    s.check_clock(chrono::Utc::now());
    let mut changed = s.flush_read_marker(clock);
    changed |= s.tick_cash_out(clock, tx);
    changed |= s.tick_player_detail(clock, tx);
    s.tick_reactions(clock, tx);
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
        if item.milestone.as_deref() == Some("final") {
            g.status = "final".into();
            g.situation = None;
        }
        events.push(TimelineEvent::Game { game: Box::new(g) });
    }
    events.push(TimelineEvent::Upsert { item: Box::new(item) });
    s.apply_events(events);
    #[cfg(feature = "phone")]
    crate::phone::demo_result(s);
    tx.animated();
    s.ticker.next = now + 4.0;
    tx.wake_after(Duration::from_secs(4));
    true
}

/// Keys the focused control passed on (or with nothing focused): the keymap's plain keys for
/// what's live (the entity pane's ← and F, Esc closing the topmost thing, the screen's letters
/// and arrows). Chords with ⌘ or ⌃ went through `keys::capture` first.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    crate::keys::plain(s, ev, tx)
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
    crate::notify::install();
    crate::update::setup(s);
    resume(s);
}

/// Sign in with what's saved: the env token, else the Keychain's, else the sign-in screen.
pub(crate) fn resume(s: &mut State) {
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

pub(crate) fn init() -> State {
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

/// The app: its spec, its own title bar (the traffic lights over its leading inset), the
/// keymap (capture hook, ⌘ held for hints, Tab through every control) and the menu bar the
/// keymap generates (the poll keeps its enabled and checked states current).
pub fn build() -> App<State> {
    let mut app = App::new(spec())
        .titlebar(Titlebar::new(crate::ui::TITLEBAR_H))
        .on_power(timeline::on_power)
        .on_key_capture(crate::keys::capture)
        .on_modifiers(crate::keys::on_modifiers)
        .tab_visits_controls(true);
    for item in crate::keys::menu::items(None) {
        app = app.menu_item(item);
    }
    app
}

/// Run the app (the window, or headless tooling when its flags are given).
pub fn run() {
    crate::prefs::enable(); // this Mac's preferences, one file for every screen
    let app = build();
    backend::install(app.handle());
    // Logos and headshots: worker threads and the disk cache (headless: the fixture cache only).
    crate::media::start(&Config::from_env().base);
    app.run();
}
