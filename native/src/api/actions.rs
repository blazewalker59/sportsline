//! `/api/v1` actions (docs/api-v1.md, "Actions"): the types, and one POST client for all of them.
//!
//! Every action the Viewer takes gets a fresh `Idempotency-Key`; every retry of it sends the same
//! key, so the server runs it at most once. The client retries on its own when it's safe: a 409
//! `idempotency_in_progress` (the first try is still running) after `Retry-After`, and a lost
//! connection or a 5xx with backoff. When it still can't tell what happened it says so
//! (`ActionError::Uncertain`): the caller re-reads the state instead of assuming it failed.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Client, League, MeFollow};
use crate::log;

// ---------------------------------------------------------------- Types

/// What a device token may do (docs/adr/0013, "Actions from native").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Read,
    Account,
    Trade,
    Roster,
}

impl Scope {
    /// The switch's name on the web's Agents page.
    pub fn switch_name(self) -> &'static str {
        match self {
            Scope::Trade => "Can cash out",
            Scope::Roster => "Can make roster moves",
            Scope::Account => "Account",
            Scope::Read => "Read",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleQuote {
    pub quote_id: String,
    pub price: f64,
    pub limit_price: f64,
    pub gross: f64,
    pub fees: f64,
    pub net: f64,
    pub min_proceeds: f64,
}

/// `POST /predictions/{id}/cash-out/quote`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashOutQuote {
    /// single | combo
    pub kind: String,
    pub cash_out_id: String,
    pub prediction_id: String,
    pub side: String,
    pub count: f64,
    /// A single's quote; null for a Combo (poll the cash-out for makers' quotes).
    pub quote: Option<SingleQuote>,
    pub expires_at: String,
    pub error: Option<String>,
}

/// A Combo's best maker quote now.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MakerQuote {
    pub id: String,
    pub price: f64,
    pub gross: f64,
    pub fees: f64,
    pub net: f64,
}

/// `CashOut`, as it stands.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashOut {
    pub id: String,
    /// quoting | accepted | placing | filled | partial | unfilled | failed | expired | unknown
    pub status: String,
    pub kind: String,
    pub side: String,
    pub count: f64,
    pub filled_count: Option<f64>,
    pub avg_price_dollars: Option<f64>,
    pub fees_dollars: Option<f64>,
    pub quote: Option<MakerQuote>,
    pub error: Option<String>,
}

impl CashOut {
    /// Still on its way (read it again).
    pub fn in_flight(&self) -> bool {
        matches!(self.status.as_str(), "accepted" | "placing" | "unknown")
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LeagueSettings {
    pub order: Vec<League>,
    pub hidden: Vec<League>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeKey {
    pub max_order_dollars: f64,
    pub max_daily_dollars: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeProposal {
    pub id: String,
    pub agent_name: String,
    pub market_ticker: String,
    pub market_title: String,
    pub side: String,
    /// buy | sell
    pub action: String,
    pub count: f64,
    pub limit_cents: f64,
    pub max_cost_dollars: f64,
    pub note: Option<String>,
    pub status: String,
    pub created_at: String,
    pub expires_at: String,
    pub filled_count: Option<f64>,
    pub avg_price_dollars: Option<f64>,
    pub error: Option<String>,
}

impl TradeProposal {
    /// The web's describeOrder (src/lib/agents/proposal.ts), in cents.
    pub fn describe(&self) -> String {
        let what = format!("{} {}", crate::ui::format::num(self.count), self.side.to_uppercase());
        if self.action == "sell" {
            format!("Sell {what} for at least {}¢", crate::ui::format::num(self.limit_cents))
        } else {
            format!("Buy {what} at up to {}¢", crate::ui::format::num(self.limit_cents))
        }
    }
}

/// `GET /trades`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trading {
    pub key: Option<TradeKey>,
    pub spent_today: f64,
    pub trades: Vec<TradeProposal>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterPlayer {
    pub espn_id: i64,
    pub name: String,
    pub slot: String,
    pub starter: bool,
    pub injury: Option<String>,
    #[serde(default)]
    pub team_abbrev: Option<String>,
    /// Another provider's Player: its own id (the headshot then comes from `headshot`).
    #[serde(default)]
    pub source_player_id: Option<String>,
    /// A headshot the server matched (when ESPN's id can't give one).
    #[serde(default)]
    pub headshot: Option<String>,
    #[serde(default)]
    pub team_logo: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovePlayer {
    pub espn_id: i64,
    pub name: String,
}

/// When an add or drop lands, by ESPN's own word: in basketball and baseball it's the next day once
/// the day's first Game has started. An older server doesn't say.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LandsOn {
    /// ESPN's scoring period: a day, or a football week.
    pub period: i64,
    #[serde(default, with = "day")]
    pub date: Option<chrono::NaiveDate>,
    pub is_now: bool,
}

/// "2026-12-26", or null. One that can't be read is no day, not a failed answer.
pub mod day {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(d: &Option<NaiveDate>, s: S) -> Result<S::Ok, S::Error> {
        d.map(|d| d.to_string()).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NaiveDate>, D::Error> {
        Ok(Option::<String>::deserialize(d)?.and_then(|t| t.parse().ok()))
    }
}

/// What a league counts its periods in, and the one it's in as last read: that can be behind, never ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub weeks: bool,
    pub now: Option<i64>,
}

impl LandsOn {
    /// The day `effect` names, as a Sports Day: in football, one of the week's.
    pub fn day(&self, by: Counts, today: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
        let ahead = by.now.map(|now| self.period - now).filter(|n| *n >= 0);
        match (self.is_now, self.date) {
            (true, _) => Some(today),
            (_, Some(d)) => Some(d),
            _ if by.weeks => Some(today + chrono::Duration::weeks(ahead?)),
            _ => ahead.filter(|n| *n == 1).map(|n| today + chrono::Duration::days(n)),
        }
    }

    /// "Takes effect today", "Takes effect Saturday, December 26", or football's "Takes effect Week 17".
    /// A day has no date while ESPN's schedule is down: then "tomorrow" if it's the next one, else "later".
    pub fn effect(&self, by: Counts) -> String {
        let when = match (self.is_now, self.date) {
            (true, _) => "today".to_string(),
            (_, Some(d)) => d.format("%A, %B %-d").to_string(),
            _ if by.weeks => format!("Week {}", self.period),
            _ if by.now == Some(self.period - 1) => "tomorrow".to_string(),
            _ => "later".to_string(),
        };
        format!("Takes effect {when}")
    }

    /// "This now takes effect Saturday, December 26": it isn't the day it was.
    pub fn now_effect(&self, by: Counts) -> String {
        self.effect(by).replacen("Takes", "This now takes", 1)
    }

    /// The same, only when that's later: for a move already made.
    pub fn later(&self, by: Counts) -> Option<String> {
        (!self.is_now).then(|| self.effect(by))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FantasyMove {
    pub id: String,
    /// add | claim | drop
    pub kind: String,
    pub add: Option<MovePlayer>,
    pub drop: Option<MovePlayer>,
    pub bid: Option<f64>,
    /// sending | done | pending | lost | refused | unknown
    pub status: String,
    pub reason: Option<String>,
    /// None for a claim, which lands when waivers run.
    #[serde(default)]
    pub lands_on: Option<LandsOn>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Budget {
    pub left: f64,
    pub total: f64,
    pub minimum: f64,
}

/// `GET /fantasy/{id}/moves`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MoveOptions {
    pub enabled: bool,
    pub roster: Vec<RosterPlayer>,
    pub budget: Option<Budget>,
    /// When an add or drop made now lands.
    #[serde(default, rename = "landsOn")]
    pub lands_on: Option<LandsOn>,
    pub moves: Vec<FantasyMove>,
}

/// A roster move to send. `Drop` is what the app offers today; `Add` and `Claim` are here for
/// when the available-players endpoint lands (the server already takes them).
#[derive(Clone, Debug, PartialEq)]
pub enum MoveDraft {
    Drop { player: MovePlayer },
    Add { add: MovePlayer, drop: Option<MovePlayer> },
    Claim { add: MovePlayer, drop: Option<MovePlayer>, bid: Option<i64> },
}

/// What dropping someone means.
pub fn goes_to_waivers(name: &str) -> String {
    format!("{name} goes to waivers, where any team can claim them.")
}

/// When a claim does.
pub const CLAIM_EFFECT: &str = "Takes effect when waivers run, if your claim wins";

impl MoveDraft {
    /// The body of `POST /fantasy/{id}/moves`. `lands`: the period the Viewer was shown; the server
    /// sends nothing if it would land in another.
    pub fn body(&self, move_id: &str, lands: Option<i64>) -> Value {
        let player = |p: &MovePlayer| serde_json::json!({ "espnId": p.espn_id, "name": p.name });
        let mut body = match self {
            MoveDraft::Drop { player: p } => {
                serde_json::json!({ "moveId": move_id, "kind": "drop", "add": null, "dropId": p.espn_id, "bid": null })
            }
            MoveDraft::Add { add, drop } => serde_json::json!({
                "moveId": move_id, "kind": "add", "add": player(add), "dropId": drop.as_ref().map(|d| d.espn_id), "bid": null
            }),
            MoveDraft::Claim { add, drop, bid } => serde_json::json!({
                "moveId": move_id, "kind": "claim", "add": player(add), "dropId": drop.as_ref().map(|d| d.espn_id), "bid": bid
            }),
        };
        if let Some(period) = lands.filter(|_| !matches!(self, MoveDraft::Claim { .. })) {
            body["landsOn"] = period.into();
        }
        body
    }
}

// ---------------------------------------------------------------- Available players

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PositionFilter {
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayerColumn {
    pub key: String,
    pub label: String,
    pub reverse: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailablePlayer {
    pub espn_id: i64,
    pub name: String,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub team_abbrev: Option<String>,
    pub injury: Option<String>,
    pub owned: Option<f64>,
    /// On waivers: a claim, not an add.
    pub waivers: bool,
    /// Their Player here, when they're one of ours.
    #[serde(default)]
    pub player_id: Option<String>,
    /// Another provider's Player: its own id (the headshot then comes from `headshot`).
    #[serde(default)]
    pub source_player_id: Option<String>,
    /// A headshot the server matched (when ESPN's id can't give one).
    #[serde(default)]
    pub headshot: Option<String>,
    #[serde(default)]
    pub team_logo: Option<String>,
    /// Their Team's next Game, which can be on already.
    #[serde(default)]
    pub next_game: Option<ProGame>,
    /// Their Team's next few, where the server says: what's after the one today.
    #[serde(default)]
    pub upcoming: Option<Vec<ProGame>>,
    #[serde(default)]
    pub cells: std::collections::BTreeMap<String, String>,
    /// The Fantasy team that has them in this league; none when they're available.
    #[serde(default)]
    pub rostered_by: Option<RosteredBy>,
}

/// The Fantasy team that has a Player in a league.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct RosteredBy {
    /// Its name, when it's known.
    pub team: Option<String>,
    /// The Viewer's own.
    pub mine: bool,
}

impl RosteredBy {
    /// "Yours" or "Rostered".
    pub fn word(&self) -> &'static str {
        if self.mine { "Yours" } else { "Rostered" }
    }
}

/// A Game on ESPN's schedule for one of its Teams.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProGame {
    /// Epoch milliseconds.
    pub starts_at: i64,
    pub opponent: Option<String>,
    pub home: bool,
    /// The day is known, the time isn't.
    #[serde(default)]
    pub tbd: bool,
    /// ESPN's scoring period, as `LandsOn` counts them.
    #[serde(default)]
    pub period: Option<i64>,
}

impl ProGame {
    pub fn at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        chrono::DateTime::from_timestamp_millis(self.starts_at)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayerTable {
    pub title: Option<String>,
    pub columns: Vec<PlayerColumn>,
    pub sort: Option<String>,
    pub total: f64,
    pub players: Vec<AvailablePlayer>,
}

/// `GET /fantasy/{id}/players`: a page of Available players.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FantasyPlayers {
    pub provider: String,
    pub recent_label: Option<String>,
    pub positions: Vec<PositionFilter>,
    pub position: Option<String>,
    pub span: String,
    pub found: f64,
    pub tables: Vec<PlayerTable>,
    pub offset: f64,
    pub limit: f64,
    pub more: bool,
    /// `all` or `available`: whom it lists. An older server doesn't say, and has only the available ones.
    #[serde(default)]
    pub who: Option<String>,
    /// Everyone was asked for, and who's rostered couldn't be read.
    #[serde(default)]
    pub rostered_missing: bool,
}

/// What to ask `/players` for: the web's Players tab controls.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlayersQuery {
    pub q: String,
    pub position: Option<String>,
    /// `recent` instead of the season.
    pub recent: bool,
    pub sort: Option<String>,
    pub flipped: bool,
    pub offset: u32,
    /// Rostered Players too, each with whose they are; else only the available ones.
    pub everyone: bool,
}

impl PlayersQuery {
    pub const PAGE: u32 = 50;

    pub fn params(&self) -> Vec<(&'static str, String)> {
        let mut q = vec![("limit", Self::PAGE.to_string()), ("offset", self.offset.to_string())];
        if !self.q.trim().is_empty() {
            q.push(("q", self.q.trim().to_string()));
        }
        if let Some(p) = &self.position {
            q.push(("position", p.clone()));
        }
        if self.everyone {
            q.push(("who", "all".into()));
        }
        if self.recent {
            q.push(("span", "recent".into()));
        }
        if let Some(s) = &self.sort {
            q.push(("sort", s.clone()));
            if self.flipped {
                q.push(("flipped", "1".into()));
            }
        }
        q
    }
}

impl AvailablePlayer {
    pub fn as_move_player(&self) -> MovePlayer {
        MovePlayer { espn_id: self.espn_id, name: self.name.clone() }
    }

    /// Picking them up: a claim when they're on waivers, else an add (optionally dropping).
    pub fn draft(&self, drop: Option<MovePlayer>) -> MoveDraft {
        if self.waivers {
            MoveDraft::Claim { add: self.as_move_player(), drop, bid: None }
        } else {
            MoveDraft::Add { add: self.as_move_player(), drop }
        }
    }
}

pub const REACTIONS: [&str; 6] = ["🔥", "😱", "😭", "💀", "🐐", "👏"];

/// `GET /reactions`: the Viewer's own, newest first, a page at a time.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyReactions {
    pub reactions: Vec<MyReaction>,
    /// None: that's all of them.
    pub next_before: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyReaction {
    pub item: ReactedItem,
    pub emoji: String,
    pub reacted_at: String,
}

/// The Play it's on: only which (the answer has all of it).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ReactedItem {
    pub id: String,
}

// ---------------------------------------------------------------- Errors

#[derive(Clone, Debug, PartialEq)]
pub enum ActionError {
    /// This Mac lacks the scope: the Viewer switches it on on the web's Agents page.
    MissingScope { scope: Scope, message: String },
    /// A 409 the action itself gives (`price_moved`, `quote_expired`): nothing was sent.
    Conflict { code: String, message: String },
    /// A roster move would land on another day than the Viewer was shown: nothing was sent.
    Landing { lands_on: LandsOn, message: String },
    /// The server refused it (400, 404, 422…): nothing happened.
    Refused { status: u16, code: String, message: String },
    /// The sign-in is no longer accepted.
    Unauthorized,
    RateLimited {
        message: String,
        /// Seconds until it can be sent again.
        retry_after: Option<u64>,
    },
    /// No answer we can trust (connection lost, the server erring after retries): it may or may
    /// not have happened. Re-read the state; don't assume either way.
    Uncertain(String),
}

impl ActionError {
    pub fn user_message(&self) -> String {
        match self {
            ActionError::MissingScope { scope, .. } => {
                format!("Turn on “{}” for this {} on the web’s Agents page.", scope.switch_name(), super::DEVICE)
            }
            ActionError::Conflict { message, .. } | ActionError::Landing { message, .. } | ActionError::Refused { message, .. } => {
                message.clone()
            }
            ActionError::Unauthorized => super::SIGNED_OUT.into(),
            ActionError::RateLimited { .. } => "Too many requests just now. Try again in a minute.".into(),
            ActionError::Uncertain(_) => "No answer from Sportsline. Checking whether it went through…".into(),
        }
    }
}

// ---------------------------------------------------------------- Idempotency keys

/// A fresh key for one action the Viewer takes: a random (v4) UUID.
pub fn new_key() -> String {
    let mut b = [0u8; 16];
    if getrandom::getrandom(&mut b).is_err() {
        // No randomness from the OS: a time-and-counter key is still unique on this Mac.
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        b[..8].copy_from_slice(&(t as u64).to_le_bytes());
        b[8..].copy_from_slice(&N.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ---------------------------------------------------------------- The client

/// A raw answer: status, `Retry-After` seconds, body.
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: String,
}

/// How a POST reaches the server: the HTTP client, or a fake in tests.
pub trait Transport {
    /// `Err` is a transport failure (no answer).
    fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String>;
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
}

impl Transport for Client {
    fn post(&self, path: &str, key: &str, body: &Value) -> Result<Raw, String> {
        let req = self
            .agent
            .post(&format!("{}{path}", self.base))
            .set("Authorization", &format!("Bearer {}", self.token()))
            .set("Idempotency-Key", key)
            .set("Content-Type", "application/json");
        let answer = |res: ureq::Response| {
            let status = res.status();
            let retry_after = res.header("Retry-After").and_then(|v| v.trim().parse().ok());
            let body = res.into_string().unwrap_or_default();
            Raw { status, retry_after, body }
        };
        match req.send_string(&body.to_string()) {
            Ok(res) => Ok(answer(res)),
            Err(ureq::Error::Status(_, res)) => Ok(answer(res)),
            Err(e) => Err(log::redact(&e.to_string())),
        }
    }
}

/// How hard to try before calling it uncertain.
pub const IN_PROGRESS_TRIES: u32 = 10;
pub const LOST_TRIES: u32 = 3;

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    code: String,
    message: String,
    #[serde(default)]
    scope: Option<Scope>,
    #[serde(default, rename = "landsOn")]
    lands_on: Option<LandsOn>,
}

/// POST `body` to `path` as one action with `key`, retrying with the same key when that's safe.
/// `Ok(None)` is a 204.
pub fn post<T: Transport + ?Sized>(t: &T, path: &str, key: &str, body: &Value) -> Result<Option<Value>, ActionError> {
    let mut busy = 0;
    let mut lost = 0;
    loop {
        let raw = match t.post(path, key, body) {
            Ok(raw) => raw,
            Err(e) => {
                lost += 1;
                log::info("action", format!("{path}: no answer ({e}), try {lost}"));
                if lost >= LOST_TRIES {
                    return Err(ActionError::Uncertain(e));
                }
                t.sleep(Duration::from_millis(500 << lost));
                continue;
            }
        };
        if (200..300).contains(&raw.status) {
            if raw.status == 204 || raw.body.trim().is_empty() {
                return Ok(None);
            }
            return serde_json::from_str(&raw.body).map(Some).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}")));
        }
        let err: Option<ErrorDetail> = serde_json::from_str::<ErrorBody>(&raw.body).ok().map(|b| b.error);
        let (code, message) = err.as_ref().map(|e| (e.code.clone(), e.message.clone())).unwrap_or_default();
        match raw.status {
            409 if code == "idempotency_in_progress" => {
                busy += 1;
                if busy >= IN_PROGRESS_TRIES {
                    return Err(ActionError::Uncertain("still running on the server".into()));
                }
                t.sleep(Duration::from_secs(raw.retry_after.unwrap_or(1).clamp(1, 10)));
            }
            409 => {
                let lands_on = err.and_then(|e| e.lands_on).filter(|_| code == "landing_changed");
                return Err(match lands_on {
                    Some(lands_on) => ActionError::Landing { lands_on, message },
                    None => ActionError::Conflict { code, message },
                });
            }
            403 if code == "missing_scope" => {
                let scope = err.and_then(|e| e.scope).unwrap_or(Scope::Account);
                return Err(ActionError::MissingScope { scope, message });
            }
            401 => return Err(ActionError::Unauthorized),
            429 => return Err(ActionError::RateLimited { message, retry_after: raw.retry_after }),
            s if s >= 500 => {
                // Not kept by the server: the same key runs it again; each money or roster
                // action carries its own id besides, so it still can't happen twice.
                lost += 1;
                if lost >= LOST_TRIES {
                    return Err(ActionError::Uncertain(format!("server error {s}")));
                }
                t.sleep(Duration::from_millis(500 << lost));
            }
            s => return Err(ActionError::Refused { status: s, code, message }),
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(v: Option<Value>) -> Result<T, ActionError> {
    v.ok_or_else(|| ActionError::Uncertain("empty answer".into()))
        .and_then(|v| serde_json::from_value(v).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}"))))
}

/// The actions, by endpoint.
impl Client {
    pub fn follow(&self, key: &str, kind: &str, target: &str, following: bool) -> Result<Vec<MeFollow>, ActionError> {
        let body = serde_json::json!({ "kind": kind, "target": target, "following": following });
        decode(post(self, "/api/v1/follows", key, &body)?)
    }

    pub fn react(&self, key: &str, item_id: &str, emoji: Option<&str>) -> Result<(), ActionError> {
        post(self, "/api/v1/reactions", key, &serde_json::json!({ "itemId": item_id, "emoji": emoji })).map(|_| ())
    }

    /// The newest page of the Viewer's own Reactions.
    pub fn my_reactions(&self) -> Result<MyReactions, super::Error> {
        self.get("/api/v1/reactions", &[])
    }

    pub fn read_marker(&self, key: &str, read_at: &str) -> Result<(), ActionError> {
        post(self, "/api/v1/read-marker", key, &serde_json::json!({ "readAt": read_at })).map(|_| ())
    }

    pub fn league_order(&self, key: &str, order: &[League], hidden: &[League]) -> Result<LeagueSettings, ActionError> {
        decode(post(self, "/api/v1/league-order", key, &serde_json::json!({ "order": order, "hidden": hidden }))?)
    }

    pub fn cash_out_quote(&self, key: &str, prediction_id: &str, count: Option<f64>) -> Result<CashOutQuote, ActionError> {
        let body = match count {
            Some(c) => serde_json::json!({ "count": c }),
            None => serde_json::json!({}),
        };
        decode(post(self, &format!("/api/v1/predictions/{prediction_id}/cash-out/quote"), key, &body)?)
    }

    pub fn cash_out(
        &self,
        key: &str,
        prediction_id: &str,
        cash_out_id: &str,
        quote_id: &str,
        min_proceeds: f64,
    ) -> Result<CashOut, ActionError> {
        let body = serde_json::json!({ "cashOutId": cash_out_id, "quoteId": quote_id, "minProceeds": min_proceeds });
        decode(post(self, &format!("/api/v1/predictions/{prediction_id}/cash-out"), key, &body)?)
    }

    pub fn cancel_cash_out(&self, key: &str, cash_out_id: &str) -> Result<CashOut, ActionError> {
        decode(post(self, &format!("/api/v1/cash-outs/{cash_out_id}/cancel"), key, &serde_json::json!({}))?)
    }

    pub fn decide_trade(&self, key: &str, id: &str, approve: bool) -> Result<Option<TradeProposal>, ActionError> {
        let verb = if approve { "approve" } else { "reject" };
        let v = post(self, &format!("/api/v1/trades/{id}/{verb}"), key, &serde_json::json!({}))?;
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(v) => serde_json::from_value(v).map(Some).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}"))),
        }
    }

    pub fn roster_move(
        &self,
        key: &str,
        league_id: &str,
        move_id: &str,
        draft: &MoveDraft,
        lands: Option<i64>,
    ) -> Result<FantasyMove, ActionError> {
        decode(post(self, &format!("/api/v1/fantasy/{league_id}/moves"), key, &draft.body(move_id, lands))?)
    }

    // Reads that go with the actions.
    pub fn cash_out_status(&self, id: &str) -> Result<CashOut, super::Error> {
        self.get(&format!("/api/v1/cash-outs/{id}"), &[])
    }

    pub fn trades(&self) -> Result<Trading, super::Error> {
        self.get("/api/v1/trades", &[])
    }

    pub fn available_players(&self, league_id: &str, query: &PlayersQuery) -> Result<FantasyPlayers, super::Error> {
        let params = query.params();
        let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.get(&format!("/api/v1/fantasy/{league_id}/players"), &refs)
    }

    pub fn moves(&self, league_id: &str) -> Result<MoveOptions, super::Error> {
        self.get(&format!("/api/v1/fantasy/{league_id}/moves"), &[])
    }
}

#[cfg(test)]
mod tests;
