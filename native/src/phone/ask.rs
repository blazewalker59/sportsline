//! What only the phone asks of the server so far: Kalshi, ESPN and Sleeper read again when the
//! Viewer pulls, a past Sports Day nobody has opened, where Kalshi keeps a Prediction, and the two
//! settings the web has (profit and loss as a percent; which Fantasy leagues are on, their order,
//! and Who Has?). A server without one of these answers 404 or 405: its keys stay hidden, or what
//! was there before it is done instead, and nothing is said.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use rune::Tx;
use serde::Deserialize;
use serde_json::{Value, json};

use super::accounts::{self, Call, Connections};
use super::alerts::{self, PhoneAlerts};
use super::nav::Page;
use super::{fantasy, predictions};
use crate::api::accounts::{Fantasy, FantasyLeague};
use crate::api::actions::{ActionError, Transport, new_key, post};
use crate::api::{Client, Error, GameSummary, League, MeFollow, TimelinePage, TimelineQuery, TimelineStakes};
use crate::app::act::Notice;
use crate::app::{Load, State};
use crate::backend::{Act, Request};
use crate::live::Conn;
use crate::log;

/// Where every Prediction can be found, when Kalshi hasn't said which market it is.
pub const PORTFOLIO: &str = "https://kalshi.com/portfolio";
/// A past day's Plays arrive over this long after its Games are stored (usePastDay.ts).
const FILL: [Duration; 4] = [Duration::from_secs(3), Duration::from_secs(8), Duration::from_secs(15), Duration::from_secs(30)];
/// A tap on "Open in Kalshi" waits this long for the market's address.
const LINK_WAIT: Duration = Duration::from_secs(3);
/// The server tags up to 100 Plays at once, in an address of at most 4,000 characters.
const STAKES_AT_ONCE: usize = 40;
/// A 429 is tried again after its wait, this many times.
const QUIET_TRIES: u8 = 3;
/// Whether a setting can be saved, asked again after this long when there was no answer.
const PROBE_AGAIN: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Kalshi,
    Fantasy,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::Kalshi, Service::Fantasy];

    fn sync_path(self) -> &'static str {
        match self {
            Service::Kalshi => "/api/v1/predictions/sync",
            Service::Fantasy => "/api/v1/fantasy/sync",
        }
    }

    fn settings_path(self) -> &'static str {
        match self {
            Service::Kalshi => "/api/v1/predictions/change-display",
            Service::Fantasy => "/api/v1/fantasy/leagues",
        }
    }
}

/// Changes to the Viewer's leagues: whether each is on and offers Who Has?, and their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch {
    pub leagues: BTreeMap<String, (Option<bool>, Option<bool>)>,
    pub order: Option<Vec<String>>,
}

impl Patch {
    pub fn is_empty(&self) -> bool {
        self.leagues.is_empty() && self.order.is_none()
    }

    fn add(&mut self, later: Patch) {
        for (id, (on, who)) in later.leagues {
            let e = self.leagues.entry(id).or_default();
            *e = (on.or(e.0), who.or(e.1));
        }
        if later.order.is_some() {
            self.order = later.order;
        }
    }

    pub fn body(&self) -> Value {
        let mut body = json!({});
        if !self.leagues.is_empty() {
            let one = |(id, (on, who)): (&String, &(Option<bool>, Option<bool>))| {
                let mut l = json!({ "id": id });
                if let Some(on) = on {
                    l["enabled"] = json!(on);
                }
                if let Some(who) = who {
                    l["whoHasEnabled"] = json!(who);
                }
                l
            };
            body["leagues"] = self.leagues.iter().map(one).collect();
        }
        if let Some(order) = &self.order {
            body["order"] = json!(order);
        }
        body
    }

    /// Onto what was read; whether that said otherwise.
    fn onto(&self, all: &mut [FantasyLeague]) -> bool {
        let mut changed = false;
        for l in all.iter_mut() {
            let Some((on, who)) = self.leagues.get(&l.id) else { continue };
            if let Some(on) = on.filter(|on| *on != l.enabled) {
                (l.enabled, changed) = (on, true);
            }
            if let Some(who) = who.filter(|who| *who != l.who_has_enabled) {
                (l.who_has_enabled, changed) = (who, true);
            }
        }
        if let Some(order) = &self.order {
            let was: Vec<String> = all.iter().map(|l| l.id.clone()).collect();
            // Any the order doesn't know follow, as the server keeps them.
            all.sort_by_key(|l| order.iter().position(|id| *id == l.id).unwrap_or(order.len()));
            changed |= all.iter().map(|l| &l.id).ne(was.iter());
        }
        changed
    }
}

/// `GET /predictions/{id}/links`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Links {
    pub market: Option<String>,
    pub portfolio: String,
    #[serde(default)]
    pub legs: HashMap<String, String>,
}

/// `POST /sports-days/{day}/ensure`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Ensured {
    pub games: u32,
    pub loading: bool,
}

#[derive(Clone, Debug)]
pub enum PhoneAsk {
    Sync {
        service: Service,
        key: String,
    },
    /// Whether the server can save this one's setting: it's sent nothing to save, which one that
    /// can refuses (400) and one that can't doesn't know (404, 405).
    CanSave(Service),
    SaveDisplay {
        key: String,
        percent: bool,
    },
    SaveLeagues {
        key: String,
        patch: Patch,
    },
    /// Hide a Big night card, and its Player in that league for a week.
    HideBigNight {
        key: String,
        id: String,
    },
    Links(String),
    Ensure {
        key: String,
        day: String,
    },
    /// Teams and Players to follow, by name.
    Search(String),
    /// Every Team in these Leagues.
    Teams(Vec<League>),
    /// Whether the server can send this phone Alerts, and does.
    Alerts,
    AlertsOn {
        key: String,
        token: alerts::Token,
    },
    AlertsOff {
        key: String,
    },
    /// A day still filling in, read again.
    Again {
        query: TimelineQuery,
        day: String,
    },
    /// What's riding on the day shown, after a refresh: its first page, its Games, and the Stakes of these Plays.
    Shown {
        query: TimelineQuery,
        day: String,
        ids: Vec<String>,
    },
    /// How these Games' scores went, for tiles whose Plays aren't all here.
    Lines(Vec<String>),
    /// How Kalshi, ESPN and Sleeper stand.
    Accounts,
    /// Connect or let go of one; `turn` comes back with the answer.
    Account {
        key: String,
        turn: u64,
        call: Call,
    },
}

type Done<T> = Result<T, ActionError>;

#[derive(Debug)]
pub enum PhoneAnswer {
    Synced(Service, Done<()>),
    CanSave(Service, Option<bool>),
    DisplaySaved { percent: bool, result: Done<()> },
    LeaguesSaved(Done<()>),
    BigNightHidden { id: String, result: Done<()> },
    Links(String, Result<Links, Error>),
    Ensured { day: String, result: Done<Ensured> },
    Search(String, Result<Vec<MeFollow>, Error>),
    Teams(Vec<League>, Result<Vec<MeFollow>, Error>),
    Alerts(Result<PhoneAlerts, Error>),
    AlertsOn(Done<PhoneAlerts>),
    AlertsOff(Done<()>),
    Again { query: TimelineQuery, day: String, result: Result<(TimelinePage, Vec<GameSummary>), Error> },
    Shown { query: TimelineQuery, day: String, result: Result<(TimelinePage, Vec<GameSummary>, Vec<TimelineStakes>), Error> },
    Lines(Result<GameLines, Error>),
    Accounts(Result<Connections, Error>),
    Account { turn: u64, call: Call, result: Done<Value> },
}

/// `GET /games/lines?games=`: `[sequence, segment label, away, home, plays]`, the first and last Play at each score.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct GameLines {
    pub games: Vec<GameLine>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameLine {
    pub game_id: String,
    pub scores: Vec<(f64, String, f64, f64, usize)>,
}

/// The server answered, and has no such address.
fn unknown(e: &ActionError) -> bool {
    matches!(e, ActionError::Refused { status: 404 | 405, .. })
}

fn send<T: Transport + ?Sized>(t: &T, a: PhoneAsk) -> Option<PhoneAnswer> {
    Some(match a {
        PhoneAsk::Sync { service, key } => PhoneAnswer::Synced(service, post(t, service.sync_path(), &key, &json!({})).map(|_| ())),
        PhoneAsk::CanSave(service) => {
            let r = post(t, service.settings_path(), &new_key(), &json!({}));
            let can = match &r {
                Err(ActionError::Refused { status: 400, .. }) => Some(true),
                Err(ActionError::Uncertain(_) | ActionError::RateLimited { .. } | ActionError::Unauthorized) => None,
                _ => Some(false),
            };
            PhoneAnswer::CanSave(service, can)
        }
        PhoneAsk::SaveDisplay { key, percent } => {
            let body = json!({ "changeDisplay": if percent { "percent" } else { "dollars" } });
            PhoneAnswer::DisplaySaved { percent, result: post(t, Service::Kalshi.settings_path(), &key, &body).map(|_| ()) }
        }
        PhoneAsk::SaveLeagues { key, patch } => {
            PhoneAnswer::LeaguesSaved(post(t, Service::Fantasy.settings_path(), &key, &patch.body()).map(|_| ()))
        }
        PhoneAsk::HideBigNight { key, id } => {
            let path = format!("/api/v1/fantasy/big-nights/{id}/dismiss");
            PhoneAnswer::BigNightHidden { result: post(t, &path, &key, &json!({})).map(|_| ()), id }
        }
        PhoneAsk::Ensure { key, day } => {
            let result = post(t, &format!("/api/v1/sports-days/{day}/ensure"), &key, &json!({})).and_then(|v| {
                serde_json::from_value(v.unwrap_or_default()).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}")))
            });
            PhoneAnswer::Ensured { day, result }
        }
        PhoneAsk::AlertsOn { key, token } => {
            let body = json!({ "token": token.0, "environment": alerts::ENVIRONMENT, "timeZone": crate::api::record::local_zone() });
            PhoneAnswer::AlertsOn(post(t, "/api/v1/alerts/phone", &key, &body).and_then(|v| {
                serde_json::from_value(v.unwrap_or_default()).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}")))
            }))
        }
        PhoneAsk::AlertsOff { key } => PhoneAnswer::AlertsOff(post(t, "/api/v1/alerts/phone/remove", &key, &json!({})).map(|_| ())),
        PhoneAsk::Account { key, turn, call } => PhoneAnswer::Account { result: call.send(t, &key), turn, call },
        PhoneAsk::Alerts
        | PhoneAsk::Accounts
        | PhoneAsk::Links(_)
        | PhoneAsk::Search(_)
        | PhoneAsk::Teams(_)
        | PhoneAsk::Again { .. }
        | PhoneAsk::Lines(_)
        | PhoneAsk::Shown { .. } => return None,
    })
}

impl PhoneAsk {
    pub fn run(self, c: &Client) -> PhoneAnswer {
        match self {
            PhoneAsk::Links(id) => {
                let r = c.get(&format!("/api/v1/predictions/{id}/links"), &[]);
                PhoneAnswer::Links(id, r)
            }
            PhoneAsk::Alerts => PhoneAnswer::Alerts(c.get("/api/v1/alerts/phone", &[("environment", alerts::ENVIRONMENT)])),
            PhoneAsk::Search(q) => {
                let r = c.search_followables(&q);
                PhoneAnswer::Search(q, r)
            }
            PhoneAsk::Teams(leagues) => {
                let r = c.followable_teams(&leagues);
                PhoneAnswer::Teams(leagues, r)
            }
            PhoneAsk::Again { query, day } => {
                let result = c.timeline_on(&query, None, Some(&day)).and_then(|page| Ok((page, c.games_on(Some(&day))?)));
                PhoneAnswer::Again { query, day, result }
            }
            PhoneAsk::Shown { query, day, ids } => {
                let result = c.timeline_on(&query, None, Some(&day)).and_then(|page| {
                    let games = c.games_on(Some(&day))?;
                    let older: Vec<String> = ids.into_iter().filter(|id| !page.items.iter().any(|i| i.id == *id)).collect();
                    let stakes = older.chunks(STAKES_AT_ONCE).map(|ids| c.timeline_stakes(ids)).collect::<Result<_, _>>()?;
                    Ok((page, games, stakes))
                });
                PhoneAnswer::Shown { query, day, result }
            }
            PhoneAsk::Lines(ids) => PhoneAnswer::Lines(c.get("/api/v1/games/lines", &[("games", ids.join(",").as_str())])),
            PhoneAsk::Accounts => PhoneAnswer::Accounts(c.get("/api/v1/connections", &[])),
            a => send(c, a).expect("every other ask is a POST"),
        }
    }

    /// The demo saves nothing past itself, and has nothing to wait for.
    pub fn demo(self) -> PhoneAnswer {
        match self {
            PhoneAsk::Sync { service, .. } => PhoneAnswer::Synced(service, Ok(())),
            PhoneAsk::CanSave(service) => PhoneAnswer::CanSave(service, Some(true)),
            PhoneAsk::SaveDisplay { percent, .. } => PhoneAnswer::DisplaySaved { percent, result: Ok(()) },
            PhoneAsk::SaveLeagues { .. } => PhoneAnswer::LeaguesSaved(Ok(())),
            PhoneAsk::HideBigNight { id, .. } => PhoneAnswer::BigNightHidden { id, result: Ok(()) },
            PhoneAsk::Links(id) => PhoneAnswer::Links(id, Ok(Links { portfolio: PORTFOLIO.into(), ..Links::default() })),
            PhoneAsk::Ensure { day, .. } => PhoneAnswer::Ensured { day, result: Ok(Ensured { games: 0, loading: false }) },
            PhoneAsk::Alerts => PhoneAnswer::Alerts(Ok(PhoneAlerts { available: true, on: false })),
            PhoneAsk::AlertsOn { .. } => PhoneAnswer::AlertsOn(Ok(PhoneAlerts { available: true, on: true })),
            PhoneAsk::AlertsOff { .. } => PhoneAnswer::AlertsOff(Ok(())),
            PhoneAsk::Search(q) => {
                let found = super::following::demo(&League::ALL, &q);
                PhoneAnswer::Search(q, Ok(found))
            }
            PhoneAsk::Teams(leagues) => {
                let teams = super::following::demo(&leagues, "");
                PhoneAnswer::Teams(leagues, Ok(teams))
            }
            PhoneAsk::Again { query, day } => PhoneAnswer::Again { query, day, result: Err(Error::Transport("the demo".into())) },
            PhoneAsk::Lines(_) => PhoneAnswer::Lines(Ok(GameLines::default())),
            PhoneAsk::Accounts => PhoneAnswer::Accounts(Ok(accounts::demo())),
            PhoneAsk::Account { turn, call, .. } => PhoneAnswer::Account { result: call.demo(), turn, call },
            // The demo's own, as they are.
            PhoneAsk::Shown { query, .. } => {
                PhoneAnswer::Shown { query, day: String::new(), result: Err(Error::Transport("the demo".into())) }
            }
        }
    }
}

// ---------------------------------------------------------------- What's on its way

#[derive(Default)]
struct Sync {
    /// Sent, and not answered.
    busy: bool,
    /// The Viewer is waiting on it.
    asked: bool,
    key: String,
    /// Over the limit: the same one goes again then.
    again: Option<Instant>,
    tries: u8,
    /// The server has no such address.
    missing: bool,
}

/// A past day being filled in: when each read is due.
struct Fill {
    day: String,
    /// The server hasn't said what it has yet.
    asking: bool,
    since: Instant,
    step: usize,
}

/// A choice shown at once and saved behind it, one at a time.
#[derive(Default)]
struct Saving {
    busy: bool,
    /// Chosen since the one on its way.
    more: bool,
}

#[derive(Default)]
pub struct Asks {
    sync: [Sync; 2],
    can: [Option<bool>; 2],
    probed: [Option<Instant>; 2],
    /// Profit and loss as a percent, once chosen here and until the server says the same.
    percent: Option<bool>,
    display: Saving,
    /// Leagues changed here, until the server says the same; and what's still to send.
    leagues: Patch,
    unsent: Patch,
    saving: Saving,
    links: HashMap<String, Load<Links>>,
    /// "Open in Kalshi" was tapped before its address was here.
    opening: Option<(String, Instant)>,
    fill: Option<Fill>,
    /// The day the Timeline last showed.
    day: Option<String>,
}

impl Asks {
    /// In front again: a server may have learned something since.
    pub fn look_again(&mut self) {
        for i in 0..2 {
            if self.can[i] == Some(false) {
                self.can[i] = None;
            }
            self.sync[i].missing = false;
        }
        self.probed = [None; 2];
        self.links.retain(|_, l| !matches!(l, Load::Failed(_)));
    }

    pub fn reading(&self, service: Service) -> bool {
        let sync = &self.sync[service as usize];
        sync.busy && sync.asked
    }

    pub fn syncing(&self, service: Service) -> bool {
        self.sync[service as usize].busy
    }

    pub fn busy(&self) -> bool {
        self.sync.iter().any(|s| s.busy)
    }

    /// Someone waits on the one that's on its way, now.
    pub fn say(&mut self, service: Service) {
        self.sync[service as usize].asked = true;
    }

    pub fn can_save(&self, service: Service) -> bool {
        self.can[service as usize] == Some(true)
    }

    /// A past day's Games or Plays are on their way.
    pub fn filling(&self) -> bool {
        self.fill.is_some()
    }

    pub fn links(&self, id: &str) -> Option<&Links> {
        self.links.get(id)?.ready()
    }

    pub fn percent(&self) -> Option<bool> {
        self.percent
    }

    /// Leagues just read, with what was changed here on them.
    pub fn amend(&mut self, all: &mut Fantasy) {
        if !self.leagues.onto(&mut all.leagues) && !self.saving.busy {
            self.leagues = Patch::default();
        }
    }

    /// Predictions just read, saying `percent`.
    pub fn agreed(&mut self, percent: bool) {
        if self.percent == Some(percent) && !self.display.busy {
            self.percent = None;
        }
    }
}

pub(super) fn ask(s: &mut State, a: PhoneAsk) {
    s.request(Request::Act(Act::Phone(a)));
}

/// A page on Kalshi's own site, and nowhere else.
pub(super) fn on_kalshi(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next());
    host.is_some_and(|h| h == "kalshi.com" || (h.ends_with(".kalshi.com") && !h.contains(['@', ':', '\\'])))
}

/// Where "Open in Kalshi" goes: the market's own page, else the Viewer's portfolio.
pub fn market(s: &State, id: &str) -> String {
    let links = s.phone.ask.links(id);
    let known = links.and_then(|l| l.market.clone().or(Some(l.portfolio.clone())));
    known.filter(|u| on_kalshi(u)).unwrap_or_else(|| PORTFOLIO.into())
}

/// A Leg's page on Kalshi, once it's known.
pub fn leg<'a>(s: &'a State, id: &str, event: Option<&String>) -> Option<&'a String> {
    s.phone.ask.links(id)?.legs.get(event?).filter(|u| on_kalshi(u))
}

pub fn open_market(s: &mut State, id: &str, tx: &mut Tx) {
    if matches!(s.phone.ask.links.get(id), Some(Load::Loading)) {
        s.phone.ask.opening = Some((id.to_string(), Instant::now()));
        tx.wake_after(LINK_WAIT);
        return;
    }
    super::kalshi::go_to(market(s, id))(s, tx);
}

// ---------------------------------------------------------------- What the Viewer does

/// Read the service itself, then what it said. Over the limit, or where the server can't, what's stored
/// is read, as before. `asked`: the Viewer waits on it.
pub fn refresh(s: &mut State, service: Service, asked: bool) {
    let linked = match service {
        Service::Kalshi => s.preds.ready().is_none_or(|(p, _)| p.linked),
        Service::Fantasy => s.fantasy.ready().is_none_or(|f| f.linked),
    };
    let sync = &mut s.phone.ask.sync[service as usize];
    if sync.busy {
        return;
    }
    if !linked || sync.missing || sync.again.is_some() {
        return read(s, service, asked);
    }
    *sync = Sync { busy: true, asked, key: new_key(), ..Sync::default() };
    let key = sync.key.clone();
    ask(s, PhoneAsk::Sync { service, key });
}

/// Read what's stored again, for the screen that's up.
fn read(s: &mut State, service: Service, asked: bool) {
    let top = s.phone.nav.top().clone();
    match service {
        Service::Kalshi => predictions::reread(s, &top, asked),
        Service::Fantasy => fantasy::reread_all(s, &top, asked),
    }
}

pub fn show_percent(s: &mut State, percent: bool) {
    if s.phone.ask.percent.unwrap_or_else(|| super::kalshi::percent_saved(s)) == percent {
        return;
    }
    s.phone.ask.percent = Some(percent);
    if s.phone.ask.display.busy {
        s.phone.ask.display.more = true;
        return;
    }
    s.phone.ask.display.busy = true;
    ask(s, PhoneAsk::SaveDisplay { key: new_key(), percent });
}

/// Turn a league on or off, offer Who Has? from it, or put them in order.
pub fn change_leagues(s: &mut State, patch: Patch) {
    if let Load::Ready(all) = &mut s.fantasy {
        patch.onto(&mut all.leagues);
    }
    s.phone.ask.leagues.add(patch.clone());
    s.phone.ask.unsent.add(patch);
    save_leagues(s);
}

pub fn set_league(s: &mut State, id: &str, on: Option<bool>, who_has: Option<bool>) {
    change_leagues(s, Patch { leagues: [(id.to_string(), (on, who_has))].into(), order: None });
}

fn save_leagues(s: &mut State) {
    let a = &mut s.phone.ask;
    if a.saving.busy || a.unsent.is_empty() {
        return;
    }
    a.saving.busy = true;
    let patch = std::mem::take(&mut a.unsent);
    ask(s, PhoneAsk::SaveLeagues { key: new_key(), patch });
}

// ---------------------------------------------------------------- The clock's part

/// Whether anything on screen changed.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = poll_day(s, tx);
    let top = s.phone.nav.top().clone();
    for service in Service::ALL {
        let sync = &mut s.phone.ask.sync[service as usize];
        if let Some(at) = sync.again {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                tx.wake_after(left);
            } else if s.conn == Conn::Live {
                sync.again = None;
                let key = sync.key.clone();
                ask(s, PhoneAsk::Sync { service, key });
            }
        }
        let shown = match service {
            Service::Kalshi => top == Page::Predictions,
            Service::Fantasy => matches!(top, Page::Fantasy | Page::League(_)),
        };
        let i = service as usize;
        if shown
            && s.phone.ask.can[i].is_none()
            && matches!(s.conn, Conn::Live | Conn::Demo)
            && s.phone.ask.probed[i].is_none_or(|at| at.elapsed() >= PROBE_AGAIN)
        {
            s.phone.ask.probed[i] = Some(Instant::now());
            ask(s, PhoneAsk::CanSave(service));
            changed |= s.phone.ask.can[i].is_some();
        }
    }
    if let Page::Prediction(id) = &top
        && super::kalshi::find(s, id).is_some()
        && !s.phone.ask.links.contains_key(id)
    {
        s.phone.ask.links.insert(id.clone(), Load::Loading);
        ask(s, PhoneAsk::Links(id.clone()));
        changed = true;
    }
    if let Some((id, at)) = s.phone.ask.opening.clone() {
        if top != Page::Prediction(id.clone()) {
            s.phone.ask.opening = None;
        } else if !matches!(s.phone.ask.links.get(&id), Some(Load::Loading)) || at.elapsed() >= LINK_WAIT {
            s.phone.ask.opening = None;
            super::kalshi::go_to(market(s, &id))(s, tx);
        } else {
            tx.wake_after(LINK_WAIT - at.elapsed());
        }
    }
    changed
}

/// A past day, each time it's gone to: have the server get its Games, then read it as they fill in.
fn poll_day(s: &mut State, tx: &mut Tx) -> bool {
    let day = s.view.day.clone().filter(|d| *d < s.view.today);
    let a = &mut s.phone.ask;
    if a.day != day {
        a.day.clone_from(&day);
        let had = a.fill.take().is_some();
        let Some(day) = day else { return had };
        a.fill = Some(Fill { day: day.clone(), asking: true, since: Instant::now(), step: 0 });
        ask(s, PhoneAsk::Ensure { key: new_key(), day });
        return true;
    }
    let Some(fill) = a.fill.as_mut().filter(|f| !f.asking) else { return false };
    let since = fill.since.elapsed();
    if since < FILL[fill.step] {
        tx.wake_after(FILL[fill.step] - since);
        return false;
    }
    fill.step += 1;
    // Away a while: one read for all that came due.
    while fill.step < FILL.len() && since >= FILL[fill.step] {
        fill.step += 1;
    }
    let day = fill.day.clone();
    match FILL.get(fill.step) {
        Some(next) => tx.wake_after(*next - since),
        None => a.fill = None,
    }
    if let Some(query) = s.query.clone() {
        ask(s, PhoneAsk::Again { query, day });
    }
    true
}

// ---------------------------------------------------------------- Answers

impl State {
    pub(crate) fn apply_phone(&mut self, a: PhoneAnswer) -> bool {
        match a {
            PhoneAnswer::Synced(service, r) => synced(self, service, r),
            PhoneAnswer::CanSave(service, can) => {
                self.phone.ask.can[service as usize] = can;
                return can == Some(true);
            }
            PhoneAnswer::DisplaySaved { percent, result } => {
                let a = &mut self.phone.ask;
                a.display.busy = false;
                let more = std::mem::take(&mut a.display.more);
                match result {
                    Ok(()) => {
                        if let Some(now) = a.percent.filter(|now| more && *now != percent) {
                            a.display.busy = true;
                            ask(self, PhoneAsk::SaveDisplay { key: new_key(), percent: now });
                        } else if let Load::Ready((p, _)) = &mut self.preds
                            && let Some(c) = &mut p.connection
                        {
                            // A read already on its way may still say what it was: ours holds till one agrees.
                            c.change_display = Some(if percent { "percent" } else { "dollars" }.into());
                        }
                    }
                    Err(e) => {
                        a.percent = None;
                        if unknown(&e) {
                            a.can[Service::Kalshi as usize] = Some(false);
                        } else {
                            self.fail(&e);
                        }
                        self.reread_predictions(false);
                    }
                }
            }
            PhoneAnswer::BigNightHidden { id, result } => super::big_night::hidden(self, &id, result),
            PhoneAnswer::LeaguesSaved(r) => {
                self.phone.ask.saving.busy = false;
                if let Err(e) = r {
                    let a = &mut self.phone.ask;
                    (a.leagues, a.unsent) = (Patch::default(), Patch::default());
                    // (A 404 is a league that's gone.)
                    if matches!(e, ActionError::Refused { status: 405, .. }) {
                        a.can[Service::Fantasy as usize] = Some(false);
                    } else {
                        self.fail(&e);
                    }
                }
                save_leagues(self);
                if !self.phone.ask.saving.busy {
                    fantasy::reread(self, false);
                }
            }
            PhoneAnswer::Alerts(r) => return alerts::read(self, r),
            PhoneAnswer::AlertsOn(r) => alerts::turned_on(self, r),
            PhoneAnswer::AlertsOff(r) => alerts::turned_off(self, r),
            PhoneAnswer::Search(q, r) => return super::following::found(self, &q, r),
            PhoneAnswer::Teams(leagues, r) => return super::following::teams(self, &leagues, r),
            PhoneAnswer::Lines(r) => return super::line::stage::told(r),
            PhoneAnswer::Accounts(r) => accounts::were_read(self, r),
            PhoneAnswer::Account { turn, call, result } => accounts::answered(self, turn, call, result),
            PhoneAnswer::Links(id, r) => {
                if let Err(e) = &r {
                    log::info("kalshi", format!("no links for {id}: {e}"));
                }
                self.phone.ask.links.insert(id, r.map_or_else(|e| Load::Failed(e.user_message()), Load::Ready));
            }
            PhoneAnswer::Ensured { day, result } => {
                let Some(fill) = self.phone.ask.fill.as_mut().filter(|f| f.day == day) else { return false };
                match result {
                    Ok(e) if e.loading => (fill.asking, fill.since) = (false, Instant::now()),
                    r => {
                        if let Err(e) = &r {
                            log::info("day", format!("{day}: {e:?}"));
                        }
                        self.phone.ask.fill = None;
                    }
                }
            }
            PhoneAnswer::Again { query, day, result } => {
                if self.query.as_ref() != Some(&query) || day != self.view.sports_day() {
                    return false;
                }
                match result {
                    Ok((page, games)) => {
                        self.note_items(&page.items);
                        // More of the day than was here: what's older is paged from the new page's end.
                        self.tl.next_before = page.next_before;
                        self.tl.with_items(page.items);
                        self.tl.with_games(games);
                        self.setup = page.setup;
                        self.has_stakes = page.has_stakes;
                        self.has_outlook = page.has_outlook;
                    }
                    Err(e) => {
                        log::info("day", format!("{day}: {e}"));
                        return false;
                    }
                }
            }
            PhoneAnswer::Shown { query, day, result } => {
                let asked = self.phone.refresh.asked();
                self.phone.refresh.timeline_in();
                if self.query.as_ref() != Some(&query) || day != self.view.sports_day() {
                    return true;
                }
                match result {
                    Ok((page, games, stakes)) => {
                        self.note_items(&page.items);
                        if self.view.is_today() {
                            self.follows = crate::backend::live_follows(&query, &page);
                        }
                        (self.has_stakes, self.has_outlook, self.setup) = (page.has_stakes, page.has_outlook, page.setup);
                        if self.tl.with_what_rides(page.items, games, stakes) {
                            // Games new to this Scope: what's older of them is paged from here.
                            self.tl.next_before = page.next_before;
                        }
                    }
                    Err(e) => {
                        log::info("refresh", format!("{day}: {e}"));
                        if asked && self.error.is_none() {
                            self.notice = Some(Notice { text: e.user_message(), scope: None });
                        }
                    }
                }
            }
        }
        true
    }
}

fn unanswered(service: Service) -> &'static str {
    match service {
        Service::Kalshi => "Couldn’t refresh your Predictions. Try again in a moment.",
        Service::Fantasy => "Couldn’t refresh your Fantasy leagues. Try again in a moment.",
    }
}

fn synced(s: &mut State, service: Service, r: Done<()>) {
    let sync = &mut s.phone.ask.sync[service as usize];
    // The Viewer may be waiting on the first; the ones after a limit are ours.
    let asked = std::mem::take(&mut sync.asked) & std::mem::take(&mut sync.busy);
    let mut said = None;
    match &r {
        Ok(()) => sync.tries = 0,
        Err(ActionError::RateLimited { retry_after, .. }) => {
            sync.tries += 1;
            if sync.tries <= QUIET_TRIES {
                sync.again = Some(Instant::now() + Duration::from_secs(retry_after.unwrap_or(20).clamp(1, 120)));
            }
            if !asked {
                return;
            }
        }
        Err(e) if unknown(e) => sync.missing = true,
        // Not linked any more, or no answer from the service: it says which.
        Err(ActionError::Refused { message, .. }) if asked => said = Some(message.clone()),
        Err(e) => {
            log::info("refresh", format!("{service:?}: {e:?}"));
            if let ActionError::Uncertain(_) = e {
                s.phone.refresh.unanswered();
                said = asked.then(|| unanswered(service).to_string());
            }
        }
    }
    if r.is_ok() {
        s.phone.refresh.read(service);
    }
    read(s, service, asked);
    // (Where the whole screen couldn't be read, it says so itself.)
    if let Some(text) = said.filter(|_| s.error.is_none()) {
        s.notice = Some(Notice { text, scope: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::actions::Raw;
    use std::cell::RefCell;

    struct Server(RefCell<Vec<(String, String, Value)>>, Raw);
    impl Transport for Server {
        fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
            self.0.borrow_mut().push((path.into(), key.into(), body.clone()));
            Ok(self.1.clone())
        }
        fn sleep(&self, _: Duration) {}
    }
    fn server(status: u16, body: Value) -> Server {
        Server(RefCell::default(), Raw { status, retry_after: Some(17), body: body.to_string() })
    }
    fn error(code: &str) -> Value {
        json!({ "error": { "code": code, "message": "m" } })
    }

    #[test]
    fn a_setting_shows_only_where_it_can_be_saved() {
        for (status, code, can) in [
            (400, "invalid_input", Some(true)),
            (404, "not_found", Some(false)),
            (405, "method_not_allowed", Some(false)),
            (403, "missing_scope", Some(false)),
            (429, "rate_limited", None),
            (500, "internal", None),
        ] {
            let t = server(status, error(code));
            assert!(
                matches!(send(&t, PhoneAsk::CanSave(Service::Fantasy)), Some(PhoneAnswer::CanSave(Service::Fantasy, c)) if c == can),
                "{status}"
            );
            assert!(t.0.borrow().iter().all(|(p, _, b)| p == "/api/v1/fantasy/leagues" && *b == json!({})), "nothing to save is sent");
        }
    }

    #[test]
    fn game_lines_read_as_the_server_writes_them() {
        let l: GameLines =
            serde_json::from_value(json!({ "games": [{ "gameId": "gm_1", "scores": [[12, "Q1 11:50", 0, 3, 2]] }] })).unwrap();
        assert_eq!(l.games[0].scores, [(12.0, "Q1 11:50".to_string(), 0.0, 3.0, 2)]);
    }

    #[test]
    fn a_limit_says_how_long() {
        let t = server(429, error("rate_limited"));
        let a = send(&t, PhoneAsk::Sync { service: Service::Kalshi, key: "k".into() });
        assert!(matches!(a, Some(PhoneAnswer::Synced(Service::Kalshi, Err(ActionError::RateLimited { retry_after: Some(17), .. })))));
        assert_eq!(t.0.borrow().len(), 1);
    }

    #[test]
    fn a_patch_sends_only_what_changed() {
        let mut p = Patch { leagues: [("a".into(), (Some(false), None))].into(), order: None };
        assert_eq!(p.body(), json!({ "leagues": [{ "id": "a", "enabled": false }] }));
        p.add(Patch { leagues: [("a".into(), (None, Some(true)))].into(), order: Some(vec!["b".into(), "a".into()]) });
        assert_eq!(p.body(), json!({ "leagues": [{ "id": "a", "enabled": false, "whoHasEnabled": true }], "order": ["b", "a"] }));
    }

    #[test]
    fn only_kalshis_own_pages_open() {
        for (url, ok) in [
            ("https://kalshi.com/markets/kxnba/x", true),
            ("https://www.kalshi.com/portfolio", true),
            ("http://kalshi.com/", false),
            ("https://kalshi.com.example.org/", false),
            ("https://kalshi.com@example.org/", false),
            ("https://example.org/#.kalshi.com", false),
        ] {
            assert_eq!(on_kalshi(url), ok, "{url}");
        }
    }
}
