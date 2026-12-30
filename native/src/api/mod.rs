//! The `/api/v1` slice (docs/api-v1.md): serde types hand-written against api/schema/*.json,
//! and a blocking HTTP client.
//! Unknown fields are ignored (v1 answers may gain fields).

pub mod accounts;
pub mod actions;
pub mod alerts;
pub mod detail;
pub mod entity;
pub mod fantasy_extras;
pub mod fantasy_stats;
pub mod last_night;
#[cfg(any(feature = "phone", test))]
pub mod outlook;
pub mod players;
pub mod plays;
pub mod record;
pub mod sharp;
pub mod standings;
pub mod teams;

use serde::{Deserialize, Serialize};

pub use detail::{BasketballPlay, Credit, Drive, FootballPlay, Hit, HockeyPlay, MlbPlay, Penalty, PlayDetail, SituationDetail};
use serde_json::Value;

// ---------------------------------------------------------------- Types (api/schema $defs)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum League {
    Mlb,
    Nba,
    Nfl,
    Cfb,
    Cbb,
    Nhl,
}

impl League {
    /// Every League, in the web's order (lib/model/types.ts).
    pub const ALL: [League; 6] = [League::Mlb, League::Nba, League::Nfl, League::Cfb, League::Cbb, League::Nhl];

    pub fn label(self) -> &'static str {
        match self {
            League::Mlb => "MLB",
            League::Nba => "NBA",
            League::Nfl => "NFL",
            League::Cfb => "CFB",
            League::Cbb => "CBB",
            League::Nhl => "NHL",
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            League::Mlb => "mlb",
            League::Nba => "nba",
            League::Nfl => "nfl",
            League::Cfb => "cfb",
            League::Cbb => "cbb",
            League::Nhl => "nhl",
        }
    }
    pub fn is_college(self) -> bool {
        matches!(self, League::Cfb | League::Cbb)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Away,
    Home,
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Score {
    pub away: f64,
    pub home: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Colors {
    pub primary: String,
    pub secondary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRef {
    pub id: String,
    pub abbreviation: String,
    pub logo_url: Option<String>,
    #[serde(default)]
    pub colors: Option<Colors>,
    #[serde(default)]
    pub rank: Option<f64>,
    #[serde(default)]
    pub conference: Option<String>,
    /// Only on GameSummary's teams (NamedTeamRef).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Play,
    Milestone,
    Overturn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Significance {
    Scoring,
    Notable,
    Routine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemStatus {
    Active,
    Overturned,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    pub id: String,
    pub game_id: String,
    pub league: League,
    pub sports_day: String,
    pub kind: ItemKind,
    pub side: Option<Side>,
    pub sequence: f64,
    pub occurred_at: String,
    pub segment_label: String,
    pub score: Score,
    pub away_team: TeamRef,
    pub home_team: TeamRef,
    pub description: String,
    pub play_type: Option<String>,
    pub significance: Option<Significance>,
    /// start | segment_end | final | delay | postponed
    pub milestone: Option<String>,
    pub status: ItemStatus,
    pub revised_at: Option<String>,
    /// What a Revision changed that's worth a mark: `score`, `result`, `yards`, `players`
    /// (docs/api-v1.md, "Items"). Empty when nothing was, and from servers from before it.
    #[serde(default)]
    pub revised_facts: Vec<String>,
    pub overturn_of: Option<String>,
    pub players: Vec<Player>,
    /// The card's big line ("Touchdown", "Sack"), from the server; null for Routine Plays and
    /// on servers from before it (then `playType` stands in).
    #[serde(default)]
    pub headline: Option<String>,
    /// A Scoring Play's or Overturn's short "who did what" ("Judge homers").
    #[serde(default)]
    pub summary: Option<String>,
    /// The Play's League-specific detail; None for Milestones, and for a shape this build
    /// can't read (the item still shows).
    #[serde(default, deserialize_with = "lenient")]
    pub detail: Option<PlayDetail>,
    /// Its Reactions, on a `/timeline` page and Game Detail; absent (None) where the server
    /// doesn't read them (a `/live` or `/timeline/changes` upsert, `/reactions`, entity
    /// screens): the Timeline keeps the ones it has (docs/api-v1.md, "Reactions on items").
    #[serde(default)]
    pub reactions: Option<ItemReactions>,
    /// What it did for the Viewer, as the server read it (docs/api-v1.md, "Stakes"):
    /// `Some(None)` when nothing; `None` where not read for a Viewer (a `/live` upsert: ask
    /// `/timeline/stakes` for a new one, keep the one held for a revision).
    #[serde(default, deserialize_with = "present")]
    pub stakes: Option<Option<ItemStakes>>,
}

/// Whose Fantasy Starter a play named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FantasySide {
    Mine,
    Opponent,
}

/// The Starters a play named, by surname, each once: the Viewer's own, else their opponents'.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FantasyStake {
    pub side: FantasySide,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StakePrediction {
    pub id: String,
    pub title: String,
    /// single | combo
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StakeLeg {
    pub title: String,
    pub player_name: Option<String>,
    /// Its count as the play was read.
    pub progress: Option<accounts::Progress>,
    /// pending | won | lost
    pub status: String,
}

/// One of the Viewer's open Predictions' pending Legs on a Player the play names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LegStake {
    pub prediction: StakePrediction,
    pub leg: StakeLeg,
}

/// What a play did for the Viewer (the server's Stakes, src/lib/timeline/stakes.ts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemStakes {
    /// "Mine": the Viewer's own Starter, or one of their Legs.
    pub affects_me: bool,
    pub fantasy: Option<FantasyStake>,
    pub legs: Vec<LegStake>,
}

/// What the Viewer has riding on a Game, for its tile's marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameStake {
    Following,
    Prediction,
    Fantasy,
    /// One a newer server sends that this build doesn't know.
    #[serde(other)]
    Other,
}

/// A field whose absence means something (not read) apart from null (nothing): absent is None,
/// null `Some(None)`. One that doesn't decode reads as absent.
fn present<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Ok(match Option::<Value>::deserialize(d)? {
        None => Some(None),
        Some(v) => serde_json::from_value(v).ok().map(Some),
    })
}

/// An item's Reaction tallies, as the web shows them under a bubble.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemReactions {
    /// Most first; emojis no one chose left out.
    pub counts: Vec<ReactionCount>,
    /// The Viewer's own, if any.
    pub mine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionCount {
    /// One of 🔥 😱 😭 💀 🐐 👏.
    pub emoji: String,
    pub count: u32,
}

/// A field that's nice to have: one that doesn't decode is None rather than failing the page.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?.and_then(|v| serde_json::from_value(v).ok()))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Situation {
    pub segment_label: String,
    /// Boxed: every GameSummary carries one, and most Games aren't live.
    #[serde(default, deserialize_with = "detail::situation_or_legacy")]
    pub detail: Option<Box<SituationDetail>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub id: String,
    pub league: League,
    pub sports_day: String,
    /// scheduled | live | delayed | final | postponed
    pub status: String,
    pub starts_at: String,
    pub away_team: TeamRef,
    pub home_team: TeamRef,
    pub score: Score,
    pub situation: Option<Situation>,
    /// What the Viewer has riding on it (on `/games` and catch-up); None where not read for a
    /// Viewer (a `/live` frame: keep the one held).
    #[serde(default)]
    pub stakes: Option<Vec<GameStake>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePage {
    /// The catch-up cursor as the page was read: every change up to it is in the page (None
    /// from a server older than catch-up).
    #[serde(default)]
    pub cursor: Option<u64>,
    pub sports_day: String,
    pub items: Vec<TimelineItem>,
    pub next_before: Option<String>,
    /// The Follows the Scope resolved to: what `/live` subscribes with.
    pub follows: String,
    /// The Scope asked for.
    #[serde(default)]
    pub scope: Option<String>,
    /// What the Scope needs before it shows anything: following | predictions | fantasy |
    /// fantasy-matchups.
    #[serde(default)]
    pub setup: Option<String>,
    /// The Viewer has a Starter or a pending Leg on a Player: "Mine" has something to keep.
    #[serde(default)]
    pub has_stakes: bool,
    /// There's something for Need to speak of: an open Prediction on a Game, or a Stake.
    #[serde(default)]
    pub has_outlook: bool,
}

/// `GET /timeline/stakes?items=`: what these items (`/live` upserts) did for the Viewer.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStakes {
    pub has_stakes: bool,
    pub items: Vec<ItemStakesOf>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ItemStakesOf {
    pub id: String,
    pub stakes: Option<ItemStakes>,
}

/// One of the Timeline's four tabs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ScopeTab {
    pub tab: String,
    pub scope: String,
    pub label: String,
    pub setup: Option<String>,
}

/// A League in the League row under All.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ScopeLeague {
    pub scope: String,
    pub league: League,
    pub label: String,
}

/// `GET /timeline/scopes`: the Viewer's tabs, the League row, and where to open.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TimelineScopes {
    pub default: String,
    pub tabs: Vec<ScopeTab>,
    pub leagues: Vec<ScopeLeague>,
}

/// How a Timeline page is asked for: by Scope (`all`, `league:nfl`, `prediction:<id>`,
/// `matchup:<leagueId>`…), which the server resolves.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TimelineQuery {
    Scope(String),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Linescore {
    pub segments: Vec<String>,
    pub away: Vec<Option<f64>>,
    pub home: Vec<Option<f64>>,
    pub total_columns: Vec<String>,
    pub away_totals: Vec<f64>,
    pub home_totals: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BoxRowPlayer {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BoxRow {
    pub player: BoxRowPlayer,
    pub note: Option<String>,
    pub sub: bool,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BoxTable {
    pub side: Side,
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<BoxRow>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBox {
    pub linescore: Linescore,
    pub tables: Vec<BoxTable>,
    #[serde(default)]
    pub team_stats: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameDetail {
    pub game: GameSummary,
    #[serde(rename = "box")]
    pub box_score: Option<GameBox>,
    pub items: Vec<TimelineItem>,
    /// Before it starts, from a server that has one to show.
    #[serde(default)]
    pub preview: Option<GamePreview>,
    /// Until it's over, when Kalshi has it.
    #[serde(default)]
    pub kalshi: Option<GameKalshi>,
}

/// A Game on Kalshi: prices are what a contract costs to buy (0–1).
#[derive(Clone, Debug, Deserialize)]
pub struct GameKalshi {
    pub url: String,
    pub winner: Option<KalshiWinner>,
    pub spread: Option<KalshiSpread>,
    pub total: Option<KalshiTotal>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct KalshiWinner {
    pub away: f64,
    pub home: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct KalshiSpread {
    pub away: KalshiSide,
    pub home: KalshiSide,
}

#[derive(Clone, Debug, Deserialize)]
pub struct KalshiSide {
    /// The points this side gives (−) or gets (+).
    pub line: f64,
    pub price: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct KalshiTotal {
    pub line: f64,
    pub over: f64,
    pub under: f64,
}

/// What's known before a Game starts (CONTEXT.md, "Game Preview").
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GamePreview {
    pub venue: Option<String>,
    pub channels: Vec<String>,
    pub line: Option<String>,
    pub over_under: Option<f64>,
    /// The home side's chance to win (0–1).
    pub home_chance: Option<f64>,
    pub series: Option<String>,
    pub away: PreviewSide,
    pub home: PreviewSide,
    pub leaders: Vec<PreviewLeaders>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreviewSide {
    pub record: Option<String>,
    /// At home, or on the road, as they'll play this one.
    pub venue_record: Option<String>,
    /// Their last five, oldest first.
    pub form: Vec<PreviewResult>,
    pub injuries: Vec<PreviewInjury>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PreviewResult {
    /// W | L | T
    pub result: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PreviewInjury {
    pub name: String,
    pub position: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PreviewLeaders {
    pub label: String,
    pub away: Option<PreviewLeader>,
    pub home: Option<PreviewLeader>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewLeader {
    pub player_id: Option<String>,
    pub name: String,
    pub headshot_url: Option<String>,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ViewerFollow {
    League {
        league: League,
    },
    Team {
        #[serde(rename = "teamId")]
        team_id: String,
    },
    Player {
        #[serde(rename = "playerId")]
        player_id: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeFollow {
    pub follow: ViewerFollow,
    pub label: String,
    pub detail: Option<String>,
    pub league: League,
    /// The Team's logo, or a Player's current Team's (`FollowEntry.logoUrl`).
    #[serde(default)]
    pub logo_url: Option<String>,
    /// A Player's headshot, when the roster sync has one.
    #[serde(default)]
    pub headshot_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Viewer {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MeLeagues {
    pub order: Vec<League>,
    pub hidden: Vec<League>,
}

/// `GET /api/v1/viewer`: who's signed in, their Follows, Read Marker, League row and price
/// display, and their Timeline tabs (`/timeline/scopes`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerState {
    pub viewer: Viewer,
    pub follows: Vec<MeFollow>,
    pub read_at: Option<String>,
    pub leagues: MeLeagues,
    /// How the Viewer reads Kalshi prices (cents unless they chose otherwise).
    #[serde(default)]
    pub price_display: sharp::PriceDisplay,
    pub scopes: TimelineScopes,
    /// The server's made-up account, for Apple's reviewers.
    #[serde(default)]
    pub demo: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TimelineEvent {
    Upsert {
        item: Box<TimelineItem>,
    },
    Remove {
        id: String,
        #[serde(rename = "gameId")]
        game_id: String,
    },
    Game {
        game: Box<GameSummary>,
    },
}

/// A `/live` event or a `/timeline/changes` change, with its catch-up cursor (`seq`; None from
/// a server older than catch-up).
#[derive(Clone, Debug)]
pub struct Change {
    pub seq: Option<u64>,
    pub event: TimelineEvent,
}

/// Events from raw JSON, in order. Ones of a type this build doesn't know are skipped.
pub fn changes_from(raw: Vec<Value>) -> Vec<Change> {
    raw.into_iter()
        .filter_map(|v| {
            let seq = v.get("seq").and_then(Value::as_u64);
            serde_json::from_value(v).ok().map(|event| Change { seq, event })
        })
        .collect()
}

/// `GET /timeline/changes`: what changed after a cursor, in order.
#[derive(Debug)]
pub struct TimelineChanges {
    pub changes: Vec<Change>,
    /// Send as `since` next.
    pub cursor: u64,
    /// Ask again at once.
    pub more: bool,
    /// The cursor is older than the changes kept: read `/timeline` and `/games` again.
    pub reset: bool,
}

impl<'de> Deserialize<'de> for TimelineChanges {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            changes: Vec<Value>,
            cursor: u64,
            #[serde(default)]
            more: bool,
            #[serde(default)]
            reset: bool,
        }
        let r = Raw::deserialize(d)?;
        Ok(TimelineChanges { changes: changes_from(r.changes), cursor: r.cursor, more: r.more, reset: r.reset })
    }
}

#[derive(Debug, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
}
#[derive(Debug, Deserialize)]
pub struct ApiError {
    pub error: ApiErrorBody,
}

// ---------------------------------------------------------------- Client

#[derive(Clone)]
pub struct Client {
    pub base: String,
    token: String,
    agent: ureq::Agent,
}

#[derive(Debug)]
pub enum Error {
    Api { status: u16, code: String, message: String },
    Transport(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Api { status, code, message } => write!(f, "{status} {code}: {message}"),
            Error::Transport(m) => write!(f, "{}", crate::log::redact(m)),
        }
    }
}

impl Error {
    /// A 403 for a scope this Mac doesn't have.
    pub fn is_missing_scope(&self) -> bool {
        matches!(self, Error::Api { status: 403, code, .. } if code == "missing_scope")
    }

    /// What a server without an endpoint (404) or a parameter (400) answers.
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Error::Api { status: 400 | 404, .. })
    }

    /// The token was refused: sign in again.
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Error::Api { status: 401, .. })
    }

    /// What to tell the Viewer (the log gets `Display`).
    pub fn user_message(&self) -> String {
        match self {
            Error::Api { status: 401, .. } => SIGNED_OUT.into(),
            Error::Api { status: 403, code, .. } if code == "missing_scope" => {
                format!("This {DEVICE} isn't allowed to do that yet: switch it on on the web's Agents page.")
            }
            Error::Api { status: 404, .. } => "That's no longer there.".into(),
            Error::Api { status: 429, .. } => "Too many requests just now. Try again in a minute.".into(),
            Error::Api { status, .. } if *status >= 500 => "Sportsline had a problem. Try again shortly.".into(),
            Error::Api { message, .. } => message.clone(),
            Error::Transport(_) => "Couldn't reach Sportsline. Check your connection.".into(),
        }
    }
}

/// A sign-in the server no longer takes. The phone isn't told why, so it doesn't guess.
pub const SIGNED_OUT: &str =
    if cfg!(feature = "phone") { "You’ve been signed out. Sign in again." } else { "Your sign-in has expired or was revoked." };

/// What this runs on, as messages to the Viewer call it.
pub const DEVICE: &str = if cfg!(target_os = "ios") { "iPhone" } else { "Mac" };

/// Who's asking, in the server's logs: the app, its platform, version and build, and nothing about
/// the Viewer or their device. `SPORTSLINE_BUILD` is set as a release is built (0: a local one).
pub fn user_agent() -> &'static str {
    static SAID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SAID.get_or_init(|| {
        let app = if cfg!(target_os = "ios") { "sportsline-ios" } else { "sportsline-mac" };
        let build = option_env!("SPORTSLINE_BUILD").filter(|b| !b.is_empty()).unwrap_or("0");
        format!("{app}/{} (build {build})", env!("CARGO_PKG_VERSION"))
    })
}

/// The app's HTTP agent (rustls, its User-Agent), for the API and for images (`media`).
pub fn agent(timeout: std::time::Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(timeout).user_agent(user_agent()).build()
}

impl Client {
    pub fn new(base: &str, token: &str) -> Self {
        let agent = agent(std::time::Duration::from_secs(15));
        Client { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn get<T: serde::de::DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T, Error> {
        let mut req = self.agent.get(&format!("{}{path}", self.base)).set("Authorization", &format!("Bearer {}", self.token));
        for (k, v) in query {
            req = req.query(k, v);
        }
        match req.call() {
            Ok(res) => res.into_json::<T>().map_err(|e| Error::Transport(format!("decode {path}: {e}"))),
            Err(ureq::Error::Status(status, res)) => {
                let body = res.into_string().unwrap_or_default();
                let (code, message) =
                    serde_json::from_str::<ApiError>(&body).map(|e| (e.error.code, e.error.message)).unwrap_or_else(|_| ("?".into(), body));
                Err(Error::Api { status, code, message })
            }
            Err(e) => Err(Error::Transport(e.to_string())),
        }
    }

    pub fn viewer(&self) -> Result<ViewerState, Error> {
        self.get("/api/v1/viewer", &[])
    }

    pub fn timeline(&self, query: &TimelineQuery, before: Option<&str>) -> Result<TimelinePage, Error> {
        self.timeline_on(query, before, None)
    }

    /// A page of `sports_day`'s Timeline (None: today's).
    pub fn timeline_on(&self, query: &TimelineQuery, before: Option<&str>, sports_day: Option<&str>) -> Result<TimelinePage, Error> {
        let TimelineQuery::Scope(scope) = query;
        let mut q = vec![("scope", scope.as_str()), ("includeRoutine", "true")];
        if let Some(b) = before {
            q.push(("before", b));
        }
        if let Some(d) = sports_day {
            q.push(("sportsDay", d));
        }
        self.get("/api/v1/timeline", &q)
    }

    /// What changed on `query`'s Timeline after `since` (docs/api-v1.md, "Catch-up").
    pub fn timeline_changes(&self, since: u64, query: &TimelineQuery) -> Result<TimelineChanges, Error> {
        let since = since.to_string();
        let TimelineQuery::Scope(scope) = query;
        self.get("/api/v1/timeline/changes", &[("scope", scope.as_str()), ("includeRoutine", "true"), ("since", since.as_str())])
    }

    /// What these items did for the Viewer: `/live` upserts carry no Stakes.
    pub fn timeline_stakes(&self, ids: &[String]) -> Result<TimelineStakes, Error> {
        self.get("/api/v1/timeline/stakes", &[("items", ids.join(",").as_str())])
    }

    pub fn timeline_scopes(&self) -> Result<TimelineScopes, Error> {
        self.get("/api/v1/timeline/scopes", &[])
    }

    pub fn games(&self) -> Result<Vec<GameSummary>, Error> {
        self.games_on(None)
    }

    /// `sports_day`'s Games (None: today's).
    pub fn games_on(&self, sports_day: Option<&str>) -> Result<Vec<GameSummary>, Error> {
        match sports_day {
            Some(d) => self.get("/api/v1/games", &[("sportsDay", d)]),
            None => self.get("/api/v1/games", &[]),
        }
    }

    pub fn game(&self, id: &str) -> Result<GameDetail, Error> {
        self.get(&format!("/api/v1/games/{id}"), &[])
    }

    /// `ws(s)://host/live?follows=…&routine=1`
    pub fn live_url(&self, follows: &str) -> String {
        format!("{}/live?follows={follows}&routine=1", self.ws_base())
    }

    /// `ws(s)://host/live?game=…`: every event of one Game.
    pub fn live_game_url(&self, game_id: &str) -> String {
        format!("{}/live?game={game_id}", self.ws_base())
    }

    fn ws_base(&self) -> String {
        if let Some(rest) = self.base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            self.base.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    // Real responses recorded from the local dev server (`bun run dev`, local D1), 2026-12-05.
    // `/viewer`: the recorded `/me` (less the web's own firstRunDone and isAdmin) with the
    // recorded `/timeline/scopes`, as the server composes it.
    const VIEWER: &str = include_str!("../../tests/fixtures/viewer.json");
    const TIMELINE: &str = include_str!("../../tests/fixtures/timeline-scope-all.json");
    const SCOPES: &str = include_str!("../../tests/fixtures/timeline-scopes.json");
    const SCOPE_SETUP: &str = include_str!("../../tests/fixtures/timeline-scope-predictions.json");
    // `/timeline/stakes`, in the shape src/lib/timeline/stakesRead.ts answers.
    const STAKES: &str = include_str!("../../tests/fixtures/timeline-stakes.json");
    const GAMES: &str = include_str!("../../tests/fixtures/games.json");
    const DETAIL: &str = include_str!("../../tests/fixtures/game-detail.json");
    const LIVE_FRAME: &str = include_str!("../../tests/fixtures/live-frame.json");

    fn schema(name: &str) -> Value {
        let path = format!("{}/../api/schema/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn keys(v: &Value) -> BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }

    fn props(schema: &Value, def: &str, field: &str) -> BTreeSet<String> {
        keys(&schema["$defs"][def][field])
    }

    #[test]
    fn recorded_responses_deserialize() {
        let me: ViewerState = serde_json::from_str(VIEWER).unwrap();
        assert_eq!(me.leagues.order.len(), 6);
        assert_eq!(me.scopes, serde_json::from_str::<TimelineScopes>(SCOPES).unwrap(), "the tabs come with the Viewer");
        let page: TimelinePage = serde_json::from_str(TIMELINE).unwrap();
        assert_eq!(page.items.len(), 100);
        assert!(page.next_before.is_some());
        assert_eq!(page.scope.as_deref(), Some("all"));
        assert_eq!(page.follows, "league:mlb,league:nba,league:nfl,league:nhl", "the server resolved All");
        assert_eq!(page.setup, None);
        let games: Vec<GameSummary> = serde_json::from_str(GAMES).unwrap();
        assert!(!games.is_empty());
        let d: GameDetail = serde_json::from_str(DETAIL).unwrap();
        assert!(d.box_score.is_some());
        let frame: Vec<TimelineEvent> = serde_json::from_str(LIVE_FRAME).unwrap();
        assert!(!frame.is_empty());
    }

    #[test]
    fn scopes_come_from_the_server() {
        let scopes: TimelineScopes = serde_json::from_str(SCOPES).unwrap();
        assert_eq!(scopes.default, "following");
        assert_eq!(scopes.tabs.iter().map(|t| t.scope.as_str()).collect::<Vec<_>>(), ["following", "all", "predictions", "fantasy"]);
        assert_eq!(scopes.tabs[2].setup.as_deref(), Some("predictions"), "no Kalshi link: set it up");
        assert!(scopes.leagues.iter().all(|l| l.scope == format!("league:{}", l.league.slug())));
        let setup: TimelinePage = serde_json::from_str(SCOPE_SETUP).unwrap();
        assert_eq!(setup.setup.as_deref(), Some("predictions"));
        assert!(setup.items.is_empty());
    }

    #[test]
    fn the_servers_stakes_decode() {
        let answer: TimelineStakes = serde_json::from_str(STAKES).unwrap();
        assert!(answer.has_stakes);
        let [kelce, tatum, run] = answer.items.as_slice() else { panic!("three items") };
        let k = kelce.stakes.as_ref().expect("Stakes");
        assert!(k.affects_me);
        assert_eq!(k.fantasy, Some(FantasyStake { side: FantasySide::Mine, names: vec!["Kelce".into()] }));
        assert_eq!(k.legs[0].leg.progress.as_ref().map(|p| (p.current, p.target)), Some((62.0, 80.0)));
        assert_eq!(k.legs[0].prediction.kind, "single");
        let t = tatum.stakes.as_ref().expect("Stakes");
        assert!(!t.affects_me, "an opponent's Starter doesn't affect the Viewer");
        assert_eq!(t.fantasy.as_ref().map(|f| f.side), Some(FantasySide::Opponent));
        assert_eq!(run.stakes, None, "nothing riding on it");

        // On an item: absent (a `/live` upsert) is not null (nothing).
        let raw: Value = serde_json::from_str(TIMELINE).unwrap();
        let mut item = raw["items"][0].clone();
        assert_eq!(serde_json::from_value::<TimelineItem>(item.clone()).unwrap().stakes, None, "not read");
        item["stakes"] = Value::Null;
        assert_eq!(serde_json::from_value::<TimelineItem>(item.clone()).unwrap().stakes, Some(None), "nothing");
        item["stakes"] = serde_json::to_value(k).unwrap();
        assert_eq!(serde_json::from_value::<TimelineItem>(item.clone()).unwrap().stakes, Some(Some(k.clone())));
        item["stakes"] = serde_json::json!({ "affectsMe": "yes" });
        assert_eq!(serde_json::from_value::<TimelineItem>(item).unwrap().stakes, None, "a shape this build can't read: as not read");

        // A Game's marks, and one this build doesn't know.
        let mut game = serde_json::from_str::<Value>(GAMES).unwrap()[0].clone();
        assert_eq!(serde_json::from_value::<GameSummary>(game.clone()).unwrap().stakes, None);
        game["stakes"] = serde_json::json!(["following", "prediction", "fantasy", "somethingNew"]);
        assert_eq!(
            serde_json::from_value::<GameSummary>(game).unwrap().stakes,
            Some(vec![GameStake::Following, GameStake::Prediction, GameStake::Fantasy, GameStake::Other])
        );
        let mut page: Value = serde_json::from_str(TIMELINE).unwrap();
        assert!(!serde_json::from_value::<TimelinePage>(page.clone()).unwrap().has_stakes);
        page["hasStakes"] = true.into();
        assert!(serde_json::from_value::<TimelinePage>(page).unwrap().has_stakes);
    }

    /// The Stakes types read exactly the schema's properties (no misspelt renames).
    #[test]
    fn stakes_types_match_json_schema() {
        let s = schema("timeline-stakes.response");
        let answer: TimelineStakes = serde_json::from_str(STAKES).unwrap();
        let k = serde_json::to_value(answer.items[0].stakes.as_ref().unwrap()).unwrap();
        assert_eq!(keys(&k), props(&s, "ItemStakes", "properties"));
        assert_eq!(keys(&k["legs"][0]), props(&s, "LegStake", "properties"));
        assert_eq!(keys(&k["legs"][0]["leg"]), keys(&s["$defs"]["LegStake"]["properties"]["leg"]["properties"]));
        assert_eq!(keys(&k["legs"][0]["prediction"]), keys(&s["$defs"]["LegStake"]["properties"]["prediction"]["properties"]));
        assert_eq!(keys(&k["fantasy"]), keys(&s["$defs"]["ItemStakes"]["properties"]["fantasy"]["anyOf"][0]["properties"]));
        let sides: Vec<&str> = s["$defs"]["FantasySide"]["enum"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(sides, ["mine", "opponent"]);
        let g = schema("games.response");
        let marks: Vec<&str> = g["$defs"]["GameStake"]["enum"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let ours: Vec<String> = [GameStake::Following, GameStake::Prediction, GameStake::Fantasy]
            .iter()
            .map(|m| serde_json::to_value(m).unwrap().as_str().unwrap().to_string())
            .collect();
        assert_eq!(marks, ours);
        // `/viewer`: every field it requires is one ViewerState reads.
        let v = schema("viewer.response");
        let required: BTreeSet<String> =
            v["$defs"]["Viewer"]["required"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        let read: BTreeSet<String> =
            ["viewer", "follows", "readAt", "leagues", "priceDisplay", "scopes"].into_iter().map(String::from).collect();
        assert_eq!(required, read);
    }

    /// Every field the schema requires is one our serde types read, and re-serializing a real
    /// item gives exactly the schema's properties (no misspelt renames).
    #[test]
    fn types_match_json_schema() {
        let s = schema("timeline.response");
        let page: TimelinePage = serde_json::from_str(TIMELINE).unwrap();
        let item = serde_json::to_value(&page.items[0]).unwrap();
        assert_eq!(keys(&item), props(&s, "TimelineItem", "properties"));
        let r = serde_json::to_value(ItemReactions { counts: vec![ReactionCount { emoji: "🔥".into(), count: 2 }], mine: None }).unwrap();
        assert_eq!(keys(&r), props(&s, "ItemReactions", "properties"));
        assert_eq!(keys(&r["counts"][0]), keys(&s["$defs"]["ItemReactions"]["properties"]["counts"]["items"]["properties"]));
        use actions::{MyReaction, MyReactions, ReactedItem};
        let mine = MyReactions {
            reactions: vec![MyReaction { item: ReactedItem { id: "p".into() }, emoji: "🔥".into(), reacted_at: "x".into() }],
            next_before: None,
        };
        let mine = serde_json::to_value(mine).unwrap();
        let ms = schema("reactions.response");
        assert_eq!(keys(&mine), props(&ms, "MyReactions", "properties"));
        assert_eq!(keys(&mine["reactions"][0]), keys(&ms["$defs"]["MyReactions"]["properties"]["reactions"]["items"]["properties"]));
        let team = keys(&item["awayTeam"]);
        assert!(team.is_subset(&props(&s, "TeamRef", "properties")), "{team:?}");

        let s = schema("games.response");
        let games: Vec<GameSummary> = serde_json::from_str(GAMES).unwrap();
        assert_eq!(keys(&serde_json::to_value(&games[0]).unwrap()), props(&s, "GameSummary", "properties"));

        let s = schema("live.frame");
        let required: BTreeSet<String> =
            s["$defs"]["TimelineItem"]["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert!(required.is_subset(&keys(&item)));
    }

    /// The typed details read every recorded one (a lenient field that silently dropped them
    /// all would pass the other tests).
    #[test]
    fn typed_details_read_the_recorded_ones() {
        let raw: Value = serde_json::from_str(TIMELINE).unwrap();
        let page: TimelinePage = serde_json::from_str(TIMELINE).unwrap();
        let with = raw["items"].as_array().unwrap().iter().filter(|i| i["detail"].is_object()).count();
        assert!(with > 50);
        assert_eq!(page.items.iter().filter(|i| i.detail.is_some()).count(), with, "every detail object decodes");
        let games: Vec<GameSummary> = serde_json::from_str(GAMES).unwrap();
        let sit = games.iter().filter_map(|g| g.situation.as_ref()?.detail.as_deref()).next().expect("a typed Situation");
        assert!(!sit.parts().is_empty(), "{sit:?}");
        // An older server's Situations carry no `league` (production until the next deploy).
        let old: Situation =
            serde_json::from_value(serde_json::json!({ "segmentLabel": "P3", "detail": { "strength": "5 on 5", "intermission": false } }))
                .unwrap();
        assert!(matches!(old.detail.as_deref(), Some(SituationDetail::Nhl(h)) if h.strength.as_deref() == Some("5 on 5")));
        let old: Situation = serde_json::from_value(
            serde_json::json!({ "segmentLabel": "BOT 8", "detail": { "outs": 1, "balls": 2, "strikes": 1, "onSecond": true } }),
        )
        .unwrap();
        assert_eq!(old.detail.map(|d| d.parts().join(" · ")).as_deref(), Some("1 out · 2-1 · on 2nd"));
        let pp = PlayDetail::Nhl(HockeyPlay { strength: Some("power play".into()), ..Default::default() });
        assert_eq!(pp.line().as_deref(), Some("POWER PLAY"));
        let even = PlayDetail::Nhl(HockeyPlay { strength: Some("even strength".into()), ..Default::default() });
        assert_eq!(even.line(), None, "even strength says nothing");
        let hit = PlayDetail::Mlb(MlbPlay {
            hit: Some(Hit { exit_velocity: Some(104.2), launch_angle: Some(28.0), distance: Some(431.0), trajectory: None }),
            ..Default::default()
        });
        assert_eq!(hit.line().as_deref(), Some("104.2 mph · 28° · 431 ft"));
        // A shape this build can't read leaves the item readable, its detail None.
        let mut odd = raw["items"][0].clone();
        odd["detail"] = serde_json::json!({ "league": "nhl", "strength": 5 });
        let it: TimelineItem = serde_json::from_value(odd).unwrap();
        assert_eq!(it.detail, None);
    }

    #[test]
    fn changes_and_cursors_read() {
        let page: TimelinePage = serde_json::from_str(TIMELINE).unwrap();
        assert_eq!(page.cursor, None, "a page from before catch-up");
        let mut raw: Value = serde_json::from_str(TIMELINE).unwrap();
        raw["cursor"] = 812.into();
        let page: TimelinePage = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(page.cursor, Some(812));
        let item = raw["items"][0].clone();
        let answer = serde_json::json!({
            "changes": [
                { "type": "upsert", "seq": 813, "item": item },
                { "type": "somethingNew", "seq": 814 },
                { "type": "remove", "seq": 815, "id": "x", "gameId": "g" }
            ],
            "cursor": 820, "more": true, "reset": false
        });
        let c: TimelineChanges = serde_json::from_value(answer).unwrap();
        assert_eq!(c.changes.iter().map(|c| c.seq).collect::<Vec<_>>(), [Some(813), Some(815)], "unknown types skipped, order kept");
        assert_eq!((c.cursor, c.more, c.reset), (820, true, false));
        let s = schema("timeline-changes.response");
        let required: BTreeSet<String> =
            s["$defs"]["TimelineChanges"]["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(required, ["changes", "cursor", "more", "reset"].into_iter().map(String::from).collect());
    }

    #[test]
    fn unknown_fields_and_events_are_ignored() {
        let page: TimelinePage = serde_json::from_str(TIMELINE).unwrap();
        let mut item = serde_json::to_value(&page.items[0]).unwrap();
        item["someFutureField"] = Value::Bool(true);
        let frame = serde_json::json!([
            { "type": "upsert", "item": item },
            { "type": "somethingNew", "x": 1 },
        ])
        .to_string();
        assert_eq!(crate::live::parse_frame(&frame).len(), 1);
    }
}
