//! The `/api/v1` slice (docs/api-v1.md): serde types hand-written against api/schema/*.json,
//! a blocking HTTP client, and just enough Scope logic to build `follows`.
//! Unknown fields are ignored (v1 answers may gain fields).

pub mod accounts;
pub mod actions;
pub mod alerts;
pub mod legacy;
pub mod record;
pub mod sharp;

use serde::{Deserialize, Serialize};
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
    pub overturn_of: Option<String>,
    pub players: Vec<Player>,
    /// The card's big line ("Touchdown", "Sack"), from the server; null for Routine Plays and
    /// on servers from before it (then `playType` stands in).
    #[serde(default)]
    pub headline: Option<String>,
    /// A Scoring Play's or Overturn's short "who did what" ("Judge homers").
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub detail: Value,
    /// Its Reactions, on a `/timeline` page and Game Detail; absent (None) where the server
    /// doesn't read them (a `/live` or `/timeline/changes` upsert, `/reactions`, entity
    /// screens): the Timeline keeps the ones it has (docs/api-v1.md, "Reactions on items").
    #[serde(default)]
    pub reactions: Option<ItemReactions>,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Situation {
    pub segment_label: String,
    #[serde(default)]
    pub detail: Value,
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
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePage {
    pub sports_day: String,
    pub items: Vec<TimelineItem>,
    pub next_before: Option<String>,
    /// The Follows the Scope resolved to: what `/live` subscribes with. (Older servers, asked
    /// with `follows=`, don't say: empty.)
    #[serde(default)]
    pub follows: String,
    /// The Scope asked for (null for `follows=`).
    #[serde(default)]
    pub scope: Option<String>,
    /// What the Scope needs before it shows anything: following | predictions | fantasy |
    /// fantasy-matchups.
    #[serde(default)]
    pub setup: Option<String>,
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

/// How a Timeline page is asked for: by Scope (the server resolves it), or, on a server from
/// before Scopes, by Follows built here (`legacy`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TimelineQuery {
    Scope(String),
    Follows(String),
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

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub viewer: Viewer,
    pub follows: Vec<MeFollow>,
    pub read_at: Option<String>,
    pub leagues: MeLeagues,
    /// How the Viewer reads Kalshi prices (cents unless they chose otherwise).
    #[serde(default)]
    pub price_display: sharp::PriceDisplay,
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

    /// What a server from before Scopes answers `scope=` (400) or `/timeline/scopes` (404).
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
            Error::Api { status: 401, .. } => "Your sign-in has expired or was revoked.".into(),
            Error::Api { status: 403, code, .. } if code == "missing_scope" => {
                "This Mac isn't allowed to do that yet: switch it on on the web's Agents page.".into()
            }
            Error::Api { status: 404, .. } => "That's no longer there.".into(),
            Error::Api { status: 429, .. } => "Too many requests just now. Try again in a minute.".into(),
            Error::Api { status, .. } if *status >= 500 => "Sportsline had a problem. Try again shortly.".into(),
            Error::Api { message, .. } => message.clone(),
            Error::Transport(_) => "Couldn't reach Sportsline. Check your connection.".into(),
        }
    }
}

impl Client {
    pub fn new(base: &str, token: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent(concat!("sportsline-mac/", env!("CARGO_PKG_VERSION")))
            .build();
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

    pub fn me(&self) -> Result<Me, Error> {
        self.get("/api/v1/me", &[])
    }

    pub fn timeline(&self, query: &TimelineQuery, before: Option<&str>) -> Result<TimelinePage, Error> {
        let mut q = match query {
            TimelineQuery::Scope(scope) => vec![("scope", scope.as_str())],
            TimelineQuery::Follows(follows) => vec![("follows", follows.as_str())],
        };
        q.push(("includeRoutine", "true"));
        if let Some(b) = before {
            q.push(("before", b));
        }
        self.get("/api/v1/timeline", &q)
    }

    pub fn timeline_scopes(&self) -> Result<TimelineScopes, Error> {
        self.get("/api/v1/timeline/scopes", &[])
    }

    pub fn games(&self) -> Result<Vec<GameSummary>, Error> {
        self.get("/api/v1/games", &[])
    }

    pub fn game(&self, id: &str) -> Result<GameDetail, Error> {
        self.get(&format!("/api/v1/games/{id}"), &[])
    }

    /// `ws(s)://host/live?follows=…&routine=1`
    pub fn live_url(&self, follows: &str) -> String {
        let ws = if let Some(rest) = self.base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            self.base.clone()
        };
        format!("{ws}/live?follows={follows}&routine=1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    // Real responses recorded from the local dev server (`bun run dev`, local D1), 2026-12-05.
    const ME: &str = include_str!("../../tests/fixtures/me.json");
    const TIMELINE: &str = include_str!("../../tests/fixtures/timeline-scope-all.json");
    const TIMELINE_LEGACY: &str = include_str!("../../tests/fixtures/timeline-legacy-follows.json");
    const SCOPES: &str = include_str!("../../tests/fixtures/timeline-scopes.json");
    const SCOPE_SETUP: &str = include_str!("../../tests/fixtures/timeline-scope-predictions.json");
    const SCOPE_400: &str = include_str!("../../tests/fixtures/timeline-scope-400.json");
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
        let me: Me = serde_json::from_str(ME).unwrap();
        assert_eq!(me.leagues.order.len(), 6);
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
    fn an_older_server_is_told_apart() {
        // A page from before Scopes: no follows/scope/setup.
        let page: TimelinePage = serde_json::from_str(TIMELINE_LEGACY).unwrap();
        assert_eq!((page.follows.as_str(), page.scope.as_ref(), page.setup.as_ref()), ("", None, None));
        // What it answers `scope=`: 400 bad_request, the fallback's cue.
        let e: ApiError = serde_json::from_str(SCOPE_400).unwrap();
        let err = Error::Api { status: 400, code: e.error.code, message: e.error.message };
        assert!(err.is_unsupported());
        assert!(!Error::Api { status: 401, code: "unauthorized".into(), message: String::new() }.is_unsupported());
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
