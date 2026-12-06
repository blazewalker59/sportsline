//! Sportsline live Timeline, an experimental native client on Rune, wired to `/api/v1` + `/live`.
//! SPORTSLINE_TOKEN unset: mock data. Set: real data from SPORTSLINE_URL (default localhost:3000).
//! `cargo run --release` opens the window; debug builds take Rune's headless flags:
//! `cargo run -- --snap screenshots/timeline.png --scene default`.

mod accounts;
mod api;
mod auth;
mod mock;
mod model;
mod net;
mod screens;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::tok::TextStyle;
use rune::{App, AppSpec, MenuItem, Color, Cx, El, ScrollSpec, Spring, Transition, Tx, col, el, row, text};

use api::{Client, GameDetail, GameSummary, ItemKind, ItemStatus, League, Side, Significance, TeamRef, TimelineEvent, TimelineItem};
use model::Timeline;
use accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use net::{Cmd, Conn};

// ---------------------------------------------------------------- Signal tokens (docs/design)

/// Rune colours are linear-light; Sportsline's tokens are sRGB hex.
fn rgb(hex: u32) -> Color {
    let d = |v: u32| {
        let c = (v & 0xff) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: d(hex >> 16), g: d(hex >> 8), b: d(hex), a: 1.0 }
}

#[derive(Clone, Copy)]
struct Sig {
    bg: Color,
    surface: Color,
    well: Color,
    border: Color,
    fg: Color,
    muted: Color,
    live: Color, // orange text
    notable: Color,
    highlight: Color, // lit top edge
}

#[allow(non_snake_case)]
fn SIGNAL() -> Color { rgb(0xff4f00) }

fn sig(dark: bool) -> Sig {
    if dark {
        Sig {
            bg: rgb(0x111111),
            surface: rgb(0x1a1a1a),
            well: rgb(0x0b0b0b),
            border: rgb(0x262626),
            fg: rgb(0xecebe6),
            muted: rgb(0x8f8e88),
            live: rgb(0xff6a2b),
            notable: rgb(0xc4c3bd),
            highlight: Color::WHITE.alpha(0.06),
        }
    } else {
        Sig {
            bg: rgb(0xe9e8e3),
            surface: rgb(0xf5f4ef),
            well: rgb(0xdcdbd4),
            border: rgb(0xd6d5ce),
            fg: rgb(0x121212),
            muted: rgb(0x64635d),
            live: rgb(0xb33600),
            notable: rgb(0x3b3b38),
            highlight: Color::WHITE.alpha(0.8),
        }
    }
}

const LABEL: TextStyle = TextStyle::new(10.5, 700.0).mono().tracking(0.4);
const LABEL_LIGHT: TextStyle = TextStyle::new(10.5, 400.0).mono();
const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0);
const BODY_BOLD: TextStyle = TextStyle::new(15.0, 700.0).lh(20.0);
const SMALL: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
const HEADLINE: TextStyle = TextStyle::new(22.0, 800.0).tracking(-0.4);
const NUM: TextStyle = TextStyle::new(34.0, 900.0).tracking(-1.0).features("\"tnum\"");
const NUM_SM: TextStyle = TextStyle::new(20.0, 900.0).tracking(-0.5).features("\"tnum\"");
const WORDMARK: TextStyle = TextStyle::new(17.0, 800.0).mono().tracking(2.0);

// ---------------------------------------------------------------- State

pub struct Detail {
    id: String,
    data: Option<GameDetail>,
    error: Option<String>,
}

/// Where the token came from, or why there isn't one.
#[derive(Clone, Debug, PartialEq)]
pub enum Auth {
    /// The Viewer chose mock data (or a headless run without a token).
    Mock,
    /// SPORTSLINE_TOKEN (a dev override) or the Keychain.
    SignedIn { from_env: bool },
    /// Reading the Keychain at launch.
    Checking,
    /// The sign-in screen, with the last attempt's error if any.
    SignedOut(Option<String>),
    /// The browser is open on /native/connect; the loopback listener waits.
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab { Timeline, Predictions, Fantasy }

/// A screen's data: not asked for yet, on its way, here, or failed.
pub enum Load<T> { Idle, Loading, Ready(T), Failed(String) }

impl<T> Load<T> {
    fn from(r: Result<T, String>) -> Self { match r { Ok(v) => Load::Ready(v), Err(e) => Load::Failed(e) } }
}

pub struct State {
    pub auth: Auth,
    pub tab: Tab,
    pub preds: Load<(Predictions, PredictionRecord)>,
    pub fantasy: Load<Fantasy>,
    /// The Fantasy league page open, by id.
    pub league: Option<(String, Load<FantasyLeaguePage>)>,
    /// The Prediction open in the pane, by id.
    pub pred_sel: Option<String>,
    /// The Fantasy league whose Matchup is open in the pane, by id.
    pub matchup_sel: Option<String>,
    base: String,
    signin_cancel: Option<Arc<AtomicBool>>,
    signin_url: Option<String>,
    mock: bool,
    client: Option<Client>,
    pub conn: Conn,
    viewer: Option<String>,
    leagues: Vec<League>,
    follows: String,
    pub tl: Timeline,
    filter: Option<League>,
    selected: Option<String>,
    detail: Option<Detail>,
    dark: Option<bool>,
    pub loading_older: bool,
    pub error: Option<String>,
    /// Non-empty `/live` frames applied, and gap refetches after reconnects.
    pub frames: u32,
    pub refetches: u32,
    /// Set by scenes that inject data, shown in the header so screenshots don't lie.
    note: Option<&'static str>,
    // Mock ticker.
    ticking: bool,
    next_tick: f64,
    tick_n: u32,
}

fn headless() -> bool {
    std::env::args().any(|a| matches!(a.as_str(), "--snap" | "--tree" | "--script" | "--video" | "--strip"))
}

fn config() -> (String, Option<String>) {
    // Debug builds talk to the local dev server; release builds to production.
    let default = if cfg!(debug_assertions) { "http://localhost:3000" } else { "https://sportsline.dev" };
    let url = std::env::var("SPORTSLINE_URL").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| default.into());
    let token = std::env::var("SPORTSLINE_TOKEN").ok().filter(|t| !t.trim().is_empty());
    (url, token)
}

impl State {
    fn init() -> State {
        let (url, token) = config();
        let mut s = State {
            auth: match (&token, headless()) {
                (Some(_), _) => Auth::SignedIn { from_env: true },
                (None, true) => Auth::Mock,
                (None, false) => Auth::Checking,
            },
            base: url.trim_end_matches('/').to_string(),
            tab: Tab::Timeline,
            preds: Load::Idle,
            fantasy: Load::Idle,
            league: None,
            pred_sel: None,
            matchup_sel: None,
            signin_cancel: None,
            signin_url: None,
            mock: token.is_none() && headless(),
            client: token.as_deref().map(|t| Client::new(&url, t)),
            conn: if token.is_none() && headless() { Conn::Mock } else { Conn::Connecting },
            viewer: None,
            leagues: vec![League::Mlb, League::Nba, League::Nfl, League::Nhl],
            follows: String::new(),
            tl: Timeline::new(mock::SPORTS_DAY),
            filter: None,
            selected: None,
            detail: None,
            dark: None,
            loading_older: false,
            error: None,
            frames: 0,
            refetches: 0,
            note: None,
            ticking: false,
            next_tick: 4.0,
            tick_n: 0,
        };
        if s.mock {
            s.tl.with_games(mock::games());
            s.tl.with_items(mock::items());
        } else if headless() {
            // Headless runs use virtual time; load synchronously so a snapshot sees real data.
            let client = s.client.clone().unwrap();
            match net::boot(&client) {
                Ok(b) => {
                    let follows = b.follows.clone();
                    s.apply_boot(b);
                    // Prove the live upgrade works; the interactive app holds it open instead.
                    s.conn = match net::connect(&client, &follows) {
                        Ok(mut ws) => { ws.close(None).ok(); Conn::Live }
                        Err(e) => Conn::Offline(e),
                    };
                }
                Err(e) => { s.conn = Conn::Offline(e.to_string()); s.error = Some(e.to_string()); }
            }
        }
        s
    }

    fn load_mock(&mut self) {
        net::end_session();
        self.reset();
        self.auth = Auth::Mock;
        self.mock = true;
        self.conn = Conn::Mock;
        self.ticking = !headless();
        self.tl = Timeline::new(mock::SPORTS_DAY);
        self.tl.with_games(mock::games());
        self.tl.with_items(mock::items());
    }

    /// Back to an empty, signed-out app (data, selection and errors cleared).
    fn reset(&mut self) {
        self.client = None;
        self.mock = false;
        self.viewer = None;
        self.follows.clear();
        self.tl = Timeline::default();
        self.filter = None;
        self.selected = None;
        self.detail = None;
        self.loading_older = false;
        self.error = None;
        self.frames = 0;
        self.refetches = 0;
        self.note = None;
        self.ticking = false;
        self.conn = Conn::Connecting;
        self.preds = Load::Idle;
        self.fantasy = Load::Idle;
        self.league = None;
        self.pred_sel = None;
        self.matchup_sel = None;
    }

    /// Close whichever pane the screen has open (Close, or Esc).
    pub fn close_pane(&mut self) -> bool {
        match self.tab {
            Tab::Timeline if self.detail.is_some() => self.select(None),
            Tab::Predictions if self.pred_sel.is_some() => self.pred_sel = None,
            Tab::Fantasy if self.matchup_sel.is_some() => self.matchup_sel = None,
            _ => return false,
        }
        true
    }

    /// Open a Prediction in the pane; again closes it.
    pub fn select_prediction(&mut self, id: String) {
        self.pred_sel = if self.pred_sel.as_deref() == Some(&id) { None } else { Some(id) };
    }

    /// Open a league's Matchup in the pane; again closes it.
    pub fn select_matchup(&mut self, id: String) {
        self.matchup_sel = if self.matchup_sel.as_deref() == Some(&id) { None } else { Some(id) };
    }

    fn go(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            Tab::Predictions if matches!(self.preds, Load::Idle) => self.load_predictions(),
            Tab::Fantasy if matches!(self.fantasy, Load::Idle) => self.load_fantasy(),
            _ => {}
        }
    }

    pub fn load_predictions(&mut self) {
        if self.mock { self.preds = Load::Ready(mock::predictions()); return; }
        let Some(c) = self.client.clone() else { return };
        if headless() {
            self.preds = Load::from(c.predictions().and_then(|p| Ok((p, c.prediction_record()?))).map_err(|e| e.to_string()));
        } else {
            self.preds = Load::Loading;
            net::send(Cmd::LoadPredictions);
        }
    }

    pub fn load_fantasy(&mut self) {
        if self.mock { self.fantasy = Load::Ready(mock::fantasy()); return; }
        let Some(c) = self.client.clone() else { return };
        if headless() {
            self.fantasy = Load::from(c.fantasy().map_err(|e| e.to_string()));
        } else {
            self.fantasy = Load::Loading;
            net::send(Cmd::LoadFantasy);
        }
    }

    fn open_league(&mut self, id: String) {
        let load = if self.mock {
            Load::from(mock::fantasy_league(&id).ok_or_else(|| "no such league".to_string()))
        } else if headless() {
            match &self.client { Some(c) => Load::from(c.fantasy_league(&id).map_err(|e| e.to_string())), None => Load::Idle }
        } else {
            net::send(Cmd::LoadLeague(id.clone()));
            Load::Loading
        };
        self.league = Some((id, load));
    }

    pub fn signed_in(&mut self, client: Client, from_env: bool) {
        self.reset();
        self.client = Some(client);
        self.auth = Auth::SignedIn { from_env };
        self.signin_cancel = None;
        self.signin_url = None;
    }

    pub fn signed_out(&mut self, why: Option<String>) {
        if net::log() { eprintln!("auth: signed out ({why:?})"); }
        net::end_session();
        if let Some(c) = &self.signin_cancel { c.store(true, Ordering::Relaxed); }
        self.reset();
        self.signin_cancel = None;
        self.signin_url = None;
        self.auth = Auth::SignedOut(why);
    }

    pub fn apply_boot(&mut self, b: net::Boot) {
        self.viewer = Some(b.me.viewer.name.clone());
        self.leagues = b.leagues;
        self.follows = b.follows;
        // Keep anything `/live` already delivered for the same day.
        if self.tl.sports_day != b.page.sports_day { self.tl = Timeline::new(&b.page.sports_day); }
        self.tl.next_before = b.page.next_before;
        self.tl.with_items(b.page.items);
        self.tl.with_games(b.games);
        // SPORTSLINE_SELFTEST: exercise the worker's paging and Game Detail without clicking.
        if std::env::var_os("SPORTSLINE_SELFTEST").is_some() && !headless() {
            self.load_older();
            let id = first_live_game(self);
            self.select(id);
        }
    }

    pub fn apply_events(&mut self, events: Vec<TimelineEvent>) -> bool {
        // The open Game Detail takes the same upserts/removals for its Game.
        if let Some(Detail { id, data: Some(d), .. }) = &mut self.detail {
            for ev in &events {
                match ev {
                    TimelineEvent::Upsert { item } if &item.game_id == id => {
                        match d.items.iter_mut().find(|i| i.id == item.id) {
                            Some(slot) => *slot = (**item).clone(),
                            None => d.items.push((**item).clone()),
                        }
                    }
                    TimelineEvent::Remove { id: rid, .. } => d.items.retain(|i| &i.id != rid),
                    TimelineEvent::Game { game } if &game.id == id => d.game = (**game).clone(),
                    _ => {}
                }
            }
            d.items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
        }
        self.tl.apply(events)
    }

    pub fn set_detail(&mut self, id: &str, r: Result<GameDetail, String>) {
        if self.detail.as_ref().is_none_or(|d| d.id != id) { return; }
        if net::log() { eprintln!("ui: game detail {id}: {}", r.as_ref().map(|d| format!("{} items", d.items.len())).unwrap_or_else(|e| e.clone())); }
        self.detail = Some(match r {
            Ok(d) => Detail { id: id.into(), data: Some(d), error: None },
            Err(e) => Detail { id: id.into(), data: None, error: Some(e) },
        });
    }

    fn select(&mut self, id: Option<String>) {
        if id == self.selected { self.selected = None; self.detail = None; return; }
        self.selected = id.clone();
        let Some(id) = id else { self.detail = None; return };
        self.detail = Some(Detail { id: id.clone(), data: None, error: None });
        if self.mock {
            let d = mock::detail(&id, &self.tl.ordered());
            self.set_detail(&id, d.ok_or_else(|| "no such Game".into()));
        } else if headless() {
            let r = self.client.as_ref().unwrap().game(&id).map_err(|e| e.to_string());
            self.set_detail(&id, r);
        } else {
            net::send(Cmd::LoadGame(id));
        }
    }

    fn load_older(&mut self) {
        let Some(before) = self.tl.next_before.clone() else { return };
        if self.loading_older { return; }
        if headless() {
            match self.client.as_ref().unwrap().timeline(&self.follows, Some(&before)) {
                Ok(p) => { self.tl.next_before = p.next_before; self.tl.with_items(p.items); }
                Err(e) => self.error = Some(e.to_string()),
            }
        } else {
            self.loading_older = true;
            net::send(Cmd::LoadOlder { follows: self.follows.clone(), before });
        }
    }
}

/// The mock ticker: every few seconds a Play lands on top, as a `/live` upsert would.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !s.mock || !s.ticking { return false; }
    if now < s.next_tick {
        tx.wake_after(Duration::from_secs_f64(s.next_tick - now));
        return false;
    }
    let item = mock::live_pool(s.tick_n);
    s.tick_n += 1;
    let mut events = vec![];
    if let Some(g) = s.tl.games.get(&item.game_id) {
        let mut g = g.clone();
        g.score = item.score;
        if let Some(sit) = &mut g.situation { sit.segment_label = item.segment_label.clone(); }
        events.push(TimelineEvent::Game { game: Box::new(g) });
    }
    events.push(TimelineEvent::Upsert { item: Box::new(item) });
    s.apply_events(events);
    tx.animated();
    s.next_tick = now + 4.0;
    tx.wake_after(Duration::from_secs(4));
    true
}

// ---------------------------------------------------------------- Helpers

fn team_color(t: &TeamRef) -> Color {
    t.colors.as_ref()
        .and_then(|c| u32::from_str_radix(c.primary.trim_start_matches('#'), 16).ok())
        .map(rgb)
        .unwrap_or(rgb(0x6b6b6b))
}

fn league_color(l: League) -> Color {
    match l {
        League::Mlb => rgb(0x2b5fa8), League::Nba => rgb(0xc9082a), League::Nfl => rgb(0x013369),
        League::Nhl => rgb(0x8a8d8f), League::Cfb | League::Cbb => rgb(0x6b4f2a),
    }
}

/// `missed-shot` → `Missed shot`
fn humanize(s: &str) -> String {
    let t = s.replace(['-', '_'], " ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn ago(iso: &str) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(iso) else { return String::new() };
    let m = (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_minutes();
    match m { ..=0 => "now".into(), 1..=59 => format!("{m}m"), _ => format!("{}h", m / 60) }
}

fn score(n: f64) -> String { format!("{n}") }

fn game_status(g: &GameSummary) -> String {
    match g.status.as_str() {
        "live" | "delayed" => g.situation.as_ref().map(|s| s.segment_label.clone()).unwrap_or_else(|| "LIVE".into()),
        "final" => "FINAL".into(),
        "scheduled" => chrono::DateTime::parse_from_rfc3339(&g.starts_at)
            .map(|t| t.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
            .unwrap_or_else(|_| "SCHED".into()),
        s => s.to_uppercase(),
    }
}

fn situation_text(g: &GameSummary) -> String {
    let Some(sit) = &g.situation else { return game_status(g) };
    // Situation detail is League-specific JSON; show its scalar fields.
    let mut parts = vec![sit.segment_label.clone()];
    if let Some(o) = sit.detail.as_object() {
        for (k, v) in o {
            match v {
                serde_json::Value::String(s) if k == "text" => parts.push(s.clone()),
                serde_json::Value::String(s) => parts.push(format!("{k} {s}")),
                serde_json::Value::Number(n) => parts.push(format!("{k} {n}")),
                serde_json::Value::Bool(true) => parts.push(k.clone()),
                _ => {}
            }
        }
    }
    parts.join(" · ")
}

// ---------------------------------------------------------------- View

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.system_dark());
    let k = sig(dark);
    if matches!(s.auth, Auth::Checking | Auth::SignedOut(_) | Auth::Waiting) { return sign_in_view(s, k); }
    let main = match s.tab {
        Tab::Timeline => col().key("feed-col").grow(1.0).min_w(0.0).min_h(0.0).h_full()
            .child(top_bar(s, k, dark)).child(header(s, k)).child(feed(s, k)),
        Tab::Predictions => col().key("preds-col").grow(1.0).min_w(0.0).min_h(0.0).h_full()
            .child(top_bar(s, k, dark)).child(screens::predictions(s, k)),
        Tab::Fantasy => col().key("fantasy-col").grow(1.0).min_w(0.0).min_h(0.0).h_full()
            .child(top_bar(s, k, dark)).child(screens::fantasy(s, k)),
    };
    let pane = match s.tab {
        Tab::Timeline => s.detail.as_ref().map(|d| game_pane(s, d, k)),
        Tab::Predictions => screens::prediction_pane(s, k),
        Tab::Fantasy => screens::matchup_pane(s, k),
    };
    split(main, pane, k)
}

fn led(lit: bool) -> El {
    let e = el().size(8.0, 8.0).radius(4.0);
    if lit { e.fill(SIGNAL()).shadow(0.0, 6.0, SIGNAL().alpha(0.6)) } else { e.border(1.5, rgb(0x8f8e88)) }
}

fn conn_pill(s: &State, k: Sig) -> El {
    let (label, color) = match &s.conn {
        Conn::Mock => (if s.ticking { "◇ MOCK · TICKING".to_string() } else { "◇ MOCK · PAUSED".to_string() }, k.muted),
        Conn::Connecting => ("◌ CONNECTING".into(), k.muted),
        Conn::Live => ("● LIVE".into(), k.live),
        Conn::Reconnecting(n) => (format!("◌ RECONNECTING · {n}"), k.notable),
        Conn::Offline(_) => ("○ OFFLINE".into(), k.muted),
    };
    text(label).key("conn").role("status").font(LABEL).color(color)
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press(|s: &mut State| if s.mock { s.ticking = !s.ticking })
}

/// Wordmark, the three screens, connection, theme, account, and the server host.
fn top_bar(s: &State, k: Sig, dark: bool) -> El {
    let theme_key = text(if dark { "☀ LIGHT" } else { "☾ DARK" }).key("theme-toggle").font(LABEL).color(k.fg)
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press(move |s: &mut State| s.dark = Some(!dark));
    let host = if s.mock { String::new() } else { s.base.trim_start_matches("http://").trim_start_matches("https://").to_string() };
    let mut nav = row().key("nav").gap(4.0).role("tablist").label("Screens").ml(16.0);
    for (tab, key, label) in [(Tab::Timeline, "nav-timeline", "TIMELINE"), (Tab::Predictions, "nav-predictions", "PREDICTIONS"), (Tab::Fantasy, "nav-fantasy", "FANTASY")] {
        let on = s.tab == tab;
        nav = nav.child(text(label).key(key).role("tab").label(label).checked(on).focusable(true).font(LABEL)
            .color(if on { k.fg } else { k.muted }).px(10.0).py(7.0).radius(9.0)
            .fill(if on { k.well } else { k.bg })
            .on_press(move |s: &mut State| s.go(tab)));
    }
    row().w_full().center_y().justify_between().px(20.0).pt(18.0).pb(6.0)
        .child(row().gap(10.0).center_y().child(led(s.conn == Conn::Live || s.conn == Conn::Mock))
            .child(text("SPORTSLINE").font(WORDMARK).color(k.fg)).child(nav))
        .child(row().gap(8.0).center_y()
            .child(text(host).key("host").font(LABEL_LIGHT).color(k.muted).mr(4.0))
            .child(conn_pill(s, k)).child(theme_key).child(account_key(s, k)))
}

/// The Timeline's own header: counts, the scoreboard strip and the League row.
fn header(s: &State, k: Sig) -> El {
    let source = match &s.client {
        None => "MOCK DATA".to_string(),
        Some(_) => s.viewer.clone().unwrap_or_else(|| "…".into()),
    };
    let mut stats = format!("{source} · {} · {} ITEMS · {} FRAMES", s.tl.sports_day, s.tl.items.len(), s.frames);
    if s.refetches > 0 { stats.push_str(&format!(" · {} REFETCH", s.refetches)); }
    if let Some(n) = s.note { stats.push_str(" · "); stats.push_str(n); }
    let sub = text(stats).key("stats").font(LABEL_LIGHT).color(k.muted).px(20.0).pb(8.0);

    let games: Vec<&GameSummary> = s.tl.ordered_games().into_iter().filter(|g| s.filter.is_none_or(|l| l == g.league)).collect();
    let live = games.iter().filter(|g| g.status == "live").count();
    let mut chips = row().key("league-row").gap(6.0).role("tablist").label("Leagues");
    chips = chips.child(chip(s.filter.is_none(), None, k));
    for &l in &s.leagues { chips = chips.child(chip(s.filter == Some(l), Some(l), k)); }
    let hero = col().key("hero").mx(20.0).padding(16.0).gap(12.0).radius(18.0).fill(k.surface).border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(row().gap(8.0).center_y().child(led(live > 0))
            .child(text(format!("{} · {live} LIVE · {} GAMES", s.filter.map_or("ALL", |l| l.label()), games.len())).font(LABEL).color(k.muted)))
        .child(scoreboard_strip(s, &games, k))
        .child(chips);
    let mut c = col().w_full().gap(2.0).child(sub).child(hero);
    if let Some(e) = &s.error {
        c = c.child(text(format!("ERROR · {e}")).key("error").font(SMALL).color(k.live).mx(20.0).mt(8.0).px(12.0).py(8.0).radius(10.0).fill(k.well).wrap());
    }
    c
}

fn chip(on: bool, l: Option<League>, k: Sig) -> El {
    let label = l.map_or("ALL LEAGUES", |l| l.label());
    let key = l.map_or("all", |l| l.slug());
    let mut r = row().key(format!("chip-{key}")).role("tab").label(label).checked(on).focusable(true)
        .h(32.0).px(11.0).gap(6.0).center_y().radius(10.0)
        .fill(if on { k.fg } else { k.surface }).border(1.0, if on { k.fg } else { k.border })
        .motion(Spring::new(0.25, 0.1));
    if let Some(l) = l { r = r.child(el().size(10.0, 10.0).radius(2.0).fill(league_color(l))); }
    r.child(text(label).font(LABEL).color(if on { k.bg } else { k.fg }))
        .on_press(move |s: &mut State| { s.filter = l; s.select(None); })
}

fn scoreboard_strip(s: &State, games: &[&GameSummary], k: Sig) -> El {
    let mut strip = row().key("tiles").gap(8.0);
    if games.is_empty() {
        strip = strip.child(text("No Games on this Sports Day.").font(SMALL).color(k.muted));
    }
    for g in games {
        let id = g.id.clone();
        let sel = s.selected.as_deref() == Some(&g.id);
        let line = |team: &TeamRef, sc: f64, lead: bool| {
            row().gap(6.0).center_y()
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(team)))
                .child(text(team.abbreviation.clone()).font(LABEL).color(if lead { k.fg } else { k.muted }).w(34.0))
                .child(text(score(sc)).font(NUM_SM).color(if lead { k.fg } else { k.muted }))
        };
        let status_color = if g.status == "live" { k.live } else { k.muted };
        let tile = col().key(format!("tile-{}", g.id)).w(112.0).padding(10.0).gap(4.0).radius(12.0)
            .fill(k.well).border(if sel { 1.5 } else { 0.0 }, k.fg)
            .child(text(format!("{} · {}", g.league.label(), game_status(g))).font(LABEL_LIGHT).color(status_color))
            .child(line(&g.away_team, g.score.away, g.score.away >= g.score.home))
            .child(line(&g.home_team, g.score.home, g.score.home >= g.score.away))
            .on_press(move |s: &mut State| s.select(Some(id.clone())));
        strip = strip.child(tile);
    }
    strip.scroll_x()
}

fn feed(s: &State, k: Sig) -> El {
    let mut list = col().key("timeline").gap(14.0).px(20.0).pt(14.0).pb(40.0).max_w(640.0).w_full()
        .role("list").label("Timeline");
    if let Some(id) = &s.selected {
        let label = s.tl.games.get(id).map(|g| format!("ONLY {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation))
            .unwrap_or_else(|| "ONLY THIS GAME".into());
        list = list.child(
            row().key("narrow-strip").w_full().justify_between().center_y().px(12.0).py(8.0).radius(10.0).fill(k.well)
                .child(text(label).font(LABEL).color(k.fg))
                .child(text("SHOW ALL ×").font(LABEL).color(k.muted).on_press(|s: &mut State| s.select(None))),
        );
    }
    let shown: Vec<&TimelineItem> = s.tl.ordered().into_iter()
        .filter(|it| s.filter.is_none_or(|l| l == it.league) && s.selected.as_ref().is_none_or(|id| id == &it.game_id))
        .collect();
    if shown.is_empty() {
        let msg = match &s.conn {
            Conn::Connecting => "Loading…",
            _ => "Nothing yet. Plays will appear here as they happen.",
        };
        list = list.child(text(msg).font(SMALL).color(k.muted).padding(24.0).radius(18.0).fill(k.well));
    }
    for it in shown {
        list = list.child(if it.kind == ItemKind::Milestone { milestone(it, k) } else { cluster(s, it, k) });
    }
    if s.tl.next_before.is_some() && s.selected.is_none() {
        let label = if s.loading_older { "LOADING…" } else { "LOAD OLDER" };
        list = list.child(text(label).key("load-older").role("button").font(LABEL).color(k.fg).px(14.0).py(10.0)
            .radius(10.0).fill(k.surface).border(1.0, k.border).on_press(|s: &mut State| s.load_older()));
    }
    col().key("feed-scroll").w_full().grow(1.0).min_h(0.0).items_center()
        .child(list)
        .scroll(ScrollSpec::default())
}

fn milestone(it: &TimelineItem, k: Sig) -> El {
    let line = || el().h(1.0).grow(1.0).fill(k.border);
    row().key(format!("item-{}", it.id)).w_full().gap(10.0).center_y().py(4.0)
        .transition(Transition::offset(0.0, -28.0))
        .child(line())
        .child(text(format!("{} · {} · {} {} – {} {}", it.league.label(), it.description.to_uppercase(),
            it.away_team.abbreviation, score(it.score.away), score(it.score.home), it.home_team.abbreviation))
            .font(LABEL_LIGHT).color(k.muted))
        .child(line())
}

/// One Play: the acting team's avatar, the label line, and the bubble.
fn cluster(s: &State, it: &TimelineItem, k: Sig) -> El {
    let team = match it.side { Some(Side::Home) => Some(&it.home_team), Some(Side::Away) => Some(&it.away_team), None => None };
    let (abbr, fill) = team.map_or((it.league.label().to_string(), league_color(it.league)), |t| (t.abbreviation.clone(), team_color(t)));
    let avatar = el().size(32.0, 32.0).center().radius(16.0).fill(fill)
        .child(text(abbr.clone()).font(TextStyle::new(10.0, 800.0)).color(Color::WHITE));
    let fresh = s.tl.live_ids.iter().rev().take(50).any(|id| id == &it.id);
    let mut label = row().px(4.0).gap(0.0)
        .child(text(format!("{} ", it.league.label())).font(LABEL_LIGHT).color(k.muted))
        .child(text(abbr).font(LABEL).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {} · {}", it.segment_label, ago(&it.occurred_at))).font(LABEL_LIGHT).color(k.muted));
    if fresh { label = label.child(text(" · LIVE").font(LABEL).color(k.live)); }
    let id = it.game_id.clone();
    let bubble = bubble(it, k).on_press(move |s: &mut State| s.select(Some(id.clone())));
    row().key(format!("item-{}", it.id)).w_full().gap(8.0).items_end()
        .transition(Transition::offset(0.0, -28.0))
        .transition_motion(Spring::new(0.5, 0.3), Spring::new(0.3, 0.0))
        .motion(Spring::new(0.5, 0.25))
        .child(avatar)
        .child(col().gap(4.0).shrink().min_w(0.0).child(label).child(bubble))
}

fn struck(e: El, s: &str, on: bool) -> El { if on { e.strike(0, s.len(), None) } else { e } }

fn bubble(it: &TimelineItem, k: Sig) -> El {
    let is_struck = it.status == ItemStatus::Overturned;
    let overturn = it.kind == ItemKind::Overturn;
    let revised = it.revised_at.is_some();
    let headline = it.play_type.as_deref().map(humanize).unwrap_or_default();
    if it.significance == Some(Significance::Scoring) || overturn {
        let (fill, ink) = if overturn { (k.surface, k.fg) } else { (k.fg, k.bg) };
        let mut b = col().role("button").label(it.description.clone()).focusable(true)
            .max_w(380.0).px(16.0).pt(12.0).pb(14.0).gap(6.0).radius(18.0).fill(fill)
            .press_scale(0.98);
        b = if overturn { b.border(2.0, k.fg) } else { b.shadow(2.0, 0.0, Color::BLACK).shadow(8.0, 18.0, Color::BLACK.alpha(0.25)) };
        if is_struck { b = b.opacity(0.6); }
        let mut tag = if overturn { "OVERTURN".to_string() } else if is_struck { "SCORE · OVERTURNED".into() } else { "SCORE".into() };
        if revised { tag.push_str(" · UPDATED"); }
        let head = if overturn { "OVERTURNED".to_string() } else { headline.to_uppercase() };
        b.child(row().gap(8.0).center_y().child(led(!overturn && !is_struck))
                .child(text(tag).font(LABEL).color(if overturn { k.muted } else { ink.alpha(0.7) })))
            .child(struck(text(head.clone()).font(HEADLINE).color(ink), &head, is_struck))
            .child(struck(text(it.description.clone()).font(BODY_BOLD).color(ink).wrap().shrink(), &it.description, is_struck))
            .child(row().mt(2.0).pt(8.0).gap(8.0).center_y().border_sides([1.0, 0.0, 0.0, 0.0], ink.alpha(0.15))
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(&it.away_team)))
                .child(text(format!("{} {} – {} {}", it.away_team.abbreviation, score(it.score.away), score(it.score.home), it.home_team.abbreviation)).font(LABEL).color(ink))
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(&it.home_team))))
    } else {
        let team = if it.side == Some(Side::Home) { &it.home_team } else { &it.away_team };
        let tint = team_color(team).alpha(0.07);
        let mut line = String::new();
        if it.significance == Some(Significance::Notable) && !headline.is_empty() { line.push_str(&headline); line.push_str(". "); }
        let lead_len = line.len();
        line.push_str(&it.description);
        let desc_end = line.len();
        if revised { line.push_str("  · updated"); }
        if is_struck { line.push_str("  · overturned"); }
        let mut tx = text(line.clone()).font(BODY).color(k.fg).wrap().shrink();
        if lead_len > 0 { tx = tx.spans(vec![rune::Span { color: Some(k.notable), ..rune::Span::new(0, lead_len).weight(700.0) }]); }
        if desc_end < line.len() {
            tx = tx.spans(vec![rune::Span { color: Some(k.muted), ..rune::Span::new(desc_end, line.len()).weight(600.0) }]);
        }
        if is_struck { tx = tx.strike(0, desc_end, None); }
        let mut b = el().role("button").label(it.description.clone()).focusable(true)
            .max_w(380.0).px(14.0).py(10.0).radius(18.0).fill(k.surface).border(1.0, k.border)
            .shadow(1.0, 0.0, k.highlight).hover_fill(k.surface.mix(k.fg, 0.04)).press_scale(0.98)
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(18.0).fill(tint))
            .child(tx);
        if is_struck { b = b.opacity(0.6); }
        b
    }
}

/// Game Detail beside the feed: scoreboard, Situation, linescore, and every Play (newest first).
/// How wide the detail pane is beside a list, on every screen.
pub const PANE_W: f32 = 400.0;

/// The detail pane every screen opens beside its list (the web's DetailPane/GamePane from `lg`):
/// a header with the title, an optional action and Close (Esc closes it too), an optional
/// pinned part, then content that scrolls on its own. Close goes to `State::close_pane`.
fn side_pane(key: &'static str, title: String, action: Option<El>, pinned: Option<El>, body: El, k: Sig) -> El {
    let close = text("CLOSE ×").key("close-pane").role("button").label("Close").font(LABEL).color(k.fg)
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press(|s: &mut State| { s.close_pane(); });
    let mut head = row().w_full().gap(10.0).center_y()
        .child(text(title.to_uppercase()).font(LABEL).color(k.fg).grow(1.0).shrink().min_w(0.0));
    if let Some(a) = action { head = head.child(a); }
    let mut pane = col().key(key).role("dialog").label(title).w(PANE_W).h_full().padding(16.0).gap(14.0)
        .fill(k.bg).border_sides([0.0, 0.0, 0.0, 1.0], k.border)
        .transition(Transition::offset(40.0, 0.0)).transition_motion(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0))
        .child(head.child(close));
    if let Some(p) = pinned { pane = pane.child(p); }
    pane.child(col().key(format!("{key}-scroll")).grow(1.0).min_h(0.0).w_full().child(body).scroll(ScrollSpec::default()))
}

/// A list column and, when something is selected, its pane beside it.
fn split(main: El, pane: Option<El>, k: Sig) -> El {
    let mut body = row().key("body").w_full().h_full().fill(k.bg).child(main);
    if let Some(p) = pane { body = body.child(p); }
    body
}

fn game_pane(s: &State, d: &Detail, k: Sig) -> El {
    let Some(data) = &d.data else {
        let msg = d.error.clone().map_or("Loading Game…".to_string(), |e| format!("Couldn't load: {e}"));
        return side_pane("game-pane", "Game".into(), None, None, text(msg).font(SMALL).color(k.muted), k);
    };
    // The Timeline's copy of the Game is fresher when `/live` updated it.
    let g = s.tl.games.get(&d.id).unwrap_or(&data.game);
    let side = |team: &TeamRef, sc: f64| {
        col().gap(4.0).items_center()
            .child(el().size(28.0, 28.0).radius(6.0).fill(team_color(team)))
            .child(text(team.abbreviation.clone()).font(LABEL).color(k.muted))
            .child(text(score(sc)).font(NUM).color(k.fg))
    };
    let live = g.status == "live";
    let mut board = col().padding(16.0).gap(10.0).radius(18.0).fill(k.surface).border(1.0, k.border).shadow(1.0, 0.0, k.highlight)
        .child(row().gap(8.0).center_y().child(led(live))
            .child(text(format!("{} · {} · {}", g.league.label(), g.status.to_uppercase(), game_status(g))).font(LABEL).color(if live { k.live } else { k.muted })))
        .child(row().w_full().justify_between().center_y().px(12.0)
            .child(side(&g.away_team, g.score.away))
            .child(text("@").font(LABEL).color(k.muted))
            .child(side(&g.home_team, g.score.home)))
        .child(text(situation_text(g).to_uppercase()).font(LABEL_LIGHT).color(k.muted).px(10.0).py(8.0).radius(10.0).fill(k.well).w_full().wrap());
    if let Some(bx) = &data.box_score {
        let ls = &bx.linescore;
        let cell = |t: String, w: f32, c: Color| text(t).font(LABEL_LIGHT).color(c).w(w);
        let mut hdr = row().child(cell(String::new(), 44.0, k.muted));
        for seg in &ls.segments { hdr = hdr.child(cell(seg.clone(), 24.0, k.muted)); }
        for t in &ls.total_columns { hdr = hdr.child(cell(t.clone(), 34.0, k.muted)); }
        let line = |team: &TeamRef, by: &[Option<f64>], tot: &[f64]| {
            let mut r = row().child(cell(team.abbreviation.clone(), 44.0, k.fg));
            for v in by { r = r.child(cell(v.map(score).unwrap_or("-".into()), 24.0, k.fg)); }
            for v in tot { r = r.child(cell(score(*v), 34.0, k.fg)); }
            r
        };
        board = board.child(col().key("linescore").gap(4.0).child(hdr)
            .child(line(&g.away_team, &ls.away, &ls.away_totals))
            .child(line(&g.home_team, &ls.home, &ls.home_totals)));
    }
    let mut plays = col().gap(0.0);
    for it in data.items.iter().rev() {
        let sig_ = it.significance;
        let glyph = match (it.kind, sig_) {
            (ItemKind::Milestone, _) => "■", (ItemKind::Overturn, _) => "↺",
            (_, Some(Significance::Scoring)) => "●", (_, Some(Significance::Notable)) => "◐", _ => "○",
        };
        let mut desc = it.description.clone();
        if it.revised_at.is_some() { desc.push_str(" · updated"); }
        let mut t = text(desc.clone()).font(SMALL).color(if sig_ == Some(Significance::Routine) { k.muted } else { k.fg }).wrap().shrink();
        if it.status == ItemStatus::Overturned { t = t.strike(0, desc.len(), None); }
        plays = plays.child(row().key(format!("pane-item-{}", it.id)).w_full().gap(10.0).py(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(glyph).font(SMALL).color(if sig_ == Some(Significance::Scoring) { k.live } else { k.muted }).w(12.0))
            .child(text(it.segment_label.clone()).font(LABEL_LIGHT).color(k.muted).w(70.0))
            .child(t));
    }
    let pinned = col().w_full().gap(14.0).child(board).child(text(format!("PLAYS · {}", data.items.len())).font(LABEL).color(k.muted));
    side_pane("game-pane", format!("Game · {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation), None, Some(pinned), plays.w_full(), k)
}

// ---------------------------------------------------------------- Sign in

/// "Sign in with Google": bind the loopback listener, open the browser on /native/connect, and
/// wait off the UI thread. SPORTSLINE_CONNECT_URL (dev) points the connect page elsewhere, e.g. a
/// stub; SPORTSLINE_OPENER (dev) runs a command with the URL instead of the system browser.
fn sign_in(s: &mut State, tx: Option<&mut Tx>) {
    let pending = match auth::begin() {
        Ok(p) => p,
        Err(e) => { s.auth = Auth::SignedOut(Some(format!("couldn't listen on 127.0.0.1: {e}"))); return; }
    };
    let connect_base = std::env::var("SPORTSLINE_CONNECT_URL").unwrap_or_else(|_| s.base.clone());
    let url = auth::connect_url(&connect_base, pending.port, &pending.state, &auth::device_name());
    s.signin_cancel = Some(pending.cancel.clone());
    s.signin_url = Some(url.clone());
    s.auth = Auth::Waiting;
    if let Ok(opener) = std::env::var("SPORTSLINE_OPENER") {
        let _ = std::process::Command::new("sh").arg("-c").arg(format!("{opener} '{url}'")).spawn();
    } else if let Some(tx) = tx {
        if let Err(e) = tx.open_url(&url) { s.auth = Auth::SignedOut(Some(format!("couldn't open the browser: {e:?}"))); return; }
    }
    if headless() { return; }
    let base = s.base.clone();
    std::thread::Builder::new().name("sl-signin".into()).spawn(move || {
        let token = match auth::wait(pending) {
            Ok(t) => t,
            Err(e) => {
                let why = (e != "cancelled").then_some(e);
                net::push(move |s, _| if s.auth == Auth::Waiting { s.signed_out(why) });
                return;
            }
        };
        if let Some(h) = net::HANDLE.get() { h.open(); } // back to the front
        let client = Client::new(&base, &token);
        match net::boot(&client) {
            Ok(b) => {
                if let Err(e) = auth::write_token(&base, &token) { eprintln!("sportsline: {e}"); }
                if net::log() { eprintln!("auth: signed in, token stored in Keychain"); }
                let c = client.clone();
                net::push(move |s, _| s.signed_in(c, false));
                net::start(client, Some(b));
            }
            Err(e) => net::push(move |s, _| s.signed_out(Some(format!("the server didn't accept the new token: {e}")))),
        }
    }).ok();
}

fn sign_out(s: &mut State, _: &mut Tx) {
    if let Auth::SignedIn { from_env: false } = s.auth {
        let base = s.base.clone();
        std::thread::spawn(move || auth::delete_token(&base));
    }
    s.signed_out(None);
}

fn button(key: &'static str, label: &str, primary: bool, k: Sig) -> El {
    text(label.to_string()).key(key).role("button").label(label.to_string()).focusable(true).font(BODY_BOLD)
        .color(if primary { k.bg } else { k.fg })
        .px(18.0).py(12.0).radius(12.0)
        .fill(if primary { k.fg } else { k.surface }).border(1.0, if primary { k.fg } else { k.border })
        .press_scale(0.98)
}

fn sign_in_view(s: &State, k: Sig) -> El {
    let host = s.base.trim_start_matches("http://").trim_start_matches("https://").to_string();
    let mut card = col().key("sign-in").role("dialog").label("Sign in").w(420.0).padding(28.0).gap(16.0).radius(22.0)
        .fill(k.surface).border(1.0, k.border).shadow(1.0, 0.0, k.highlight)
        .child(row().gap(10.0).center_y().child(led(true)).child(text("SPORTSLINE").font(WORDMARK).color(k.fg)));
    match &s.auth {
        Auth::Checking => {
            card = card.child(text("Checking for a saved sign-in…").font(BODY).color(k.muted));
        }
        Auth::Waiting => {
            card = card
                .child(text("Finish signing in with Google in your browser.").font(HEADLINE).color(k.fg).wrap())
                .child(text("The app is waiting for the browser to send you back. This times out after 5 minutes.").font(SMALL).color(k.muted).wrap())
                .child(text(s.signin_url.as_deref().map(|u| {
                        let page = u.split('?').next().unwrap_or(u);
                        let port = u.split("127.0.0.1%3A").nth(1).and_then(|r| r.split('%').next()).unwrap_or("?");
                        format!("{page}\n→ back to 127.0.0.1:{port}")
                    }).unwrap_or_default()).key("connect-url").font(LABEL_LIGHT).color(k.muted).wrap()
                    .px(10.0).py(8.0).radius(10.0).fill(k.well))
                .child(row().gap(8.0)
                    .child(button("sign-in-reopen", "Open the page again", false, k).on_press_tx(|s: &mut State, tx: &mut Tx| {
                        if let Some(u) = s.signin_url.clone() { let _ = tx.open_url(&u); }
                    }))
                    .child(button("sign-in-cancel", "Cancel", false, k).on_press(|s: &mut State| s.signed_out(None))));
        }
        Auth::SignedOut(why) => {
            card = card
                .child(text("Your live Timeline, on the Mac.").font(HEADLINE).color(k.fg).wrap())
                .child(text(format!("Sign in with the Google account you use on {host}. Your browser opens; when you're done it sends you back here.")).font(SMALL).color(k.muted).wrap());
            if let Some(e) = why {
                card = card.child(text(format!("Couldn't sign in: {e}")).key("sign-in-error").font(SMALL).color(k.live).wrap()
                    .px(10.0).py(8.0).radius(10.0).fill(k.well));
            }
            card = card
                .child(button("sign-in-google", "Sign in with Google", true, k)
                    .on_press_tx(|s: &mut State, tx: &mut Tx| sign_in(s, Some(tx))))
                .child(button("use-mock", "Use mock data", false, k).on_press(|s: &mut State| s.load_mock()))
                .child(text(format!("SERVER · {host}")).font(LABEL_LIGHT).color(k.muted));
        }
        _ => {}
    }
    col().key("sign-in-screen").w_full().h_full().fill(k.bg).center().child(card)
}

fn account_key(s: &State, k: Sig) -> El {
    let label = if s.auth == Auth::Mock { "SIGN IN" } else { "SIGN OUT" };
    text(label).key("account").role("button").font(LABEL).color(k.fg)
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press_tx(|s: &mut State, tx: &mut Tx| sign_out(s, tx))
}

// ---------------------------------------------------------------- Scenes (headless)

fn first_live_game(s: &State) -> Option<String> {
    s.tl.ordered_games().iter().find(|g| g.status == "live").or(s.tl.ordered_games().first()).map(|g| g.id.clone())
}

/// A hand-built `/live` frame over real data: a Revision, an Overturn pair, a Removal, a new
/// Scoring Play and a Game update, through the same `apply_events` the socket uses.
fn simulate_frame(s: &mut State) {
    let items: Vec<TimelineItem> = s.tl.ordered().into_iter().filter(|i| i.kind == ItemKind::Play).take(6).cloned().collect();
    if items.len() < 4 { return; }
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let mut fresh = items[0].clone();
    fresh.id = format!("{}~sim-goal", fresh.game_id);
    fresh.occurred_at = now.clone();
    fresh.sequence += 1000.0;
    fresh.significance = Some(Significance::Scoring);
    fresh.play_type = Some("goal".into());
    fresh.description = "SIMULATED: wrist shot from the slot beats the goaltender glove side.".into();
    if fresh.side == Some(Side::Away) { fresh.score.away += 1.0 } else { fresh.score.home += 1.0 }
    let mut revised = items[1].clone();
    revised.description = format!("{} (SIMULATED revision)", revised.description);
    revised.revised_at = Some(now.clone());
    let mut overturned = items[2].clone();
    overturned.status = ItemStatus::Overturned;
    let mut overturn = items[2].clone();
    overturn.id = format!("{}~sim-overturn", overturn.id);
    overturn.kind = ItemKind::Overturn;
    overturn.overturn_of = Some(items[2].id.clone());
    overturn.occurred_at = now;
    overturn.sequence += 1000.0;
    overturn.description = format!("SIMULATED: on review, overturned: {}", items[2].description);
    let removed = items[3].id.clone();
    let mut events = vec![
        TimelineEvent::Upsert { item: Box::new(fresh.clone()) },
        TimelineEvent::Upsert { item: Box::new(revised) },
        TimelineEvent::Upsert { item: Box::new(overturned) },
        TimelineEvent::Upsert { item: Box::new(overturn) },
        TimelineEvent::Remove { id: removed, game_id: items[3].game_id.clone() },
    ];
    if let Some(g) = s.tl.games.get(&fresh.game_id) {
        let mut g = g.clone();
        g.score = fresh.score;
        events.push(TimelineEvent::Game { game: Box::new(g) });
    }
    // Round-trip through JSON so the frame takes the socket's parse path too.
    let json = serde_json::to_string(&events.iter().map(event_json).collect::<Vec<_>>()).unwrap();
    let parsed = net::parse_frame(&json);
    assert_eq!(parsed.len(), events.len());
    s.frames += 1;
    s.apply_events(parsed);
    s.note = Some("SIMULATED FRAME");
}

fn event_json(e: &TimelineEvent) -> serde_json::Value {
    match e {
        TimelineEvent::Upsert { item } => serde_json::json!({ "type": "upsert", "item": item }),
        TimelineEvent::Remove { id, game_id } => serde_json::json!({ "type": "remove", "id": id, "gameId": game_id }),
        TimelineEvent::Game { game } => serde_json::json!({ "type": "game", "game": game }),
    }
}

/// Wait (blocking, up to 90s) for one real `/live` frame and apply it.
fn real_frame(s: &mut State) {
    let Some(c) = s.client.clone() else { return };
    match net::first_frame(&c, &s.follows, Duration::from_secs(90)) {
        Ok(ev) => {
            let n = ev.len();
            eprintln!("sportsline: real /live frame with {n} events");
            s.frames += 1;
            s.apply_events(ev);
            s.note = Some("REAL /LIVE FRAME");
        }
        Err(e) => { eprintln!("sportsline: no real frame: {e}"); s.error = Some(format!("no /live frame: {e}")); }
    }
}

/// Scenes: open the first open Prediction of a kind in the pane.
fn open_prediction(s: &mut State, kind: &str) {
    if let Load::Ready((p, _)) = &s.preds {
        if let Some(p) = p.predictions.iter().find(|p| p.kind == kind && p.status == "open") { let id = p.id.clone(); s.select_prediction(id); }
    }
}

/// Esc closes the open pane, as on the web.
fn on_key(s: &mut State, ev: &rune::KeyEvent, _: &mut Tx) -> bool {
    matches!(ev.key, rune::Key::Escape) && s.close_pane()
}

fn main() {
    // `--sign-out`: forget the Keychain token for SPORTSLINE_URL and exit.
    if std::env::args().any(|a| a == "--sign-out") {
        let (url, _) = config();
        auth::delete_token(&url);
        println!("signed out of {url} (Keychain item {:?} removed)", auth::service(&url));
        return;
    }
    // `--probe-live`: print raw `/live` frames to stdout (no UI).
    if std::env::args().any(|a| a == "--probe-live") {
        let (url, token) = config();
        let c = Client::new(&url, &token.expect("SPORTSLINE_TOKEN"));
        let me = c.me().expect("/me");
        let follows = api::all_follows(&api::row_leagues(&me));
        let mut ws = net::connect(&c, &follows).expect("connect");
        println!("connected {}", c.live_url(&follows));
        loop {
            match ws.read() {
                Ok(m) => println!("{m}"),
                Err(tungstenite::Error::Io(_)) => {}
                Err(e) => { println!("closed: {e}"); break; }
            }
        }
        return;
    }
    let spec = AppSpec::<State> {
        scenes: &[
            ("default", |_| {}),
            ("dark", |s| s.dark = Some(true)),
            ("light", |s| s.dark = Some(false)),
            ("nhl", |s| s.filter = Some(League::Nhl)),
            ("nba", |s| s.filter = Some(League::Nba)),
            ("detail", |s| { let id = first_live_game(s); s.select(id); }),
            ("detail-dark", |s| { s.dark = Some(true); let id = first_live_game(s); s.select(id); }),
            ("older", |s| { s.load_older(); s.note = Some("PAGE 2 LOADED"); }),
            ("live-sim", simulate_frame),
            ("live-real", real_frame),
            ("reconnecting", |s| { s.conn = Conn::Reconnecting(3); s.note = Some("FORCED STATE"); }),
            ("ticking", |s| s.ticking = true),
            ("predictions", |s| s.go(Tab::Predictions)),
            ("fantasy", |s| s.go(Tab::Fantasy)),
            ("fantasy-league", |s| {
                s.go(Tab::Fantasy);
                if let Load::Ready(f) = &s.fantasy { if let Some(l) = f.leagues.first() { let id = l.id.clone(); s.open_league(id); } }
            }),
            ("predictions-dark", |s| { s.dark = Some(true); s.go(Tab::Predictions); }),
            ("predictions-pane", |s| { s.go(Tab::Predictions); open_prediction(s, "single"); }),
            ("predictions-pane-combo", |s| { s.go(Tab::Predictions); open_prediction(s, "combo"); }),
            ("predictions-pane-dark", |s| { s.dark = Some(true); s.go(Tab::Predictions); open_prediction(s, "single"); }),
            ("fantasy-pane", |s| {
                s.go(Tab::Fantasy);
                if let Load::Ready(f) = &s.fantasy { if let Some(l) = f.leagues.first() { let id = l.id.clone(); s.select_matchup(id); } }
            }),
            ("fantasy-league-pane", |s| {
                s.go(Tab::Fantasy);
                if let Load::Ready(f) = &s.fantasy { if let Some(l) = f.leagues.first() { let id = l.id.clone(); s.open_league(id.clone()); s.select_matchup(id); } }
            }),
            ("signin", |s| s.signed_out(None)),
            ("signin-error", |s| s.signed_out(Some("timed out waiting for the browser".into()))),
            ("signin-waiting", |s| { s.signed_out(None); sign_in(s, None); }),
        ],
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Sportsline", (1120.0, 860.0), State::init, view)
    };
    let app = App::new(spec)
        .menu_item(MenuItem::new("Sign Out", sign_out).id("sign-out"))
        .menu_item(MenuItem::new("Use Mock Data", |s: &mut State, _| s.load_mock()).id("use-mock"));
    net::HANDLE.set(app.handle()).ok();
    if !headless() {
        let (url, token) = config();
        match token {
            // SPORTSLINE_TOKEN: the dev override, never stored.
            Some(t) => net::start(Client::new(&url, &t), None),
            None => {
                std::thread::spawn(move || match auth::read_token(&url) {
                    Some(t) => {
                        let c = Client::new(&url, &t);
                        let c2 = c.clone();
                        net::push(move |s, _| s.signed_in(c2, false));
                        net::start(c, None);
                    }
                    None => net::push(|s, tx| {
                        s.signed_out(None);
                        if std::env::var_os("SPORTSLINE_AUTOSIGNIN").is_some() { sign_in(s, Some(tx)); }
                    }),
                });
            }
        }
    }
    app.run();
}
