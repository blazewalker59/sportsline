//! The `/api/v1` slice (docs/api-v1.md): serde types hand-written against api/schema/*.json,
//! and a blocking HTTP client.
//! Unknown fields are ignored (v1 answers may gain fields).

pub mod accounts;
pub mod actions;
pub mod alerts;
pub mod fantasy_extras;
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
    /// The Play's League-specific detail; None for Milestones, and for a shape this build
    /// can't read (the item still shows).
    #[serde(default, deserialize_with = "lenient")]
    pub detail: Option<PlayDetail>,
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

/// A field that's nice to have: one that doesn't decode is None rather than failing the page.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?.and_then(|v| serde_json::from_value(v).ok()))
}

/// Players credited without being named (an assist, a tackle).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub id: String,
    pub credit: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hit {
    pub exit_velocity: Option<f64>,
    pub launch_angle: Option<f64>,
    pub distance: Option<f64>,
    pub trajectory: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drive {
    pub number: f64,
    pub description: Option<String>,
    pub result: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Penalty {
    pub infraction: String,
    pub minutes: Option<f64>,
}

/// `PlayDetail` (docs/api-v1.md, "Items"), tagged by League. Every field is optional: older
/// items lack newer ones. Fields this build doesn't use are left out (unknown fields are ignored).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "league", rename_all = "lowercase")]
pub enum PlayDetail {
    Mlb(MlbPlay),
    Nfl(FootballPlay),
    Cfb(FootballPlay),
    Nba(BasketballPlay),
    Cbb(BasketballPlay),
    Nhl(HockeyPlay),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MlbPlay {
    pub event: Option<String>,
    pub rbi: Option<f64>,
    pub outs: Option<f64>,
    pub hit: Option<Hit>,
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FootballPlay {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub yards: Option<f64>,
    /// Down and distance before and after ("1st & 10").
    pub before: Option<String>,
    pub after: Option<String>,
    pub is_penalty: bool,
    pub is_turnover: bool,
    pub drive: Option<Drive>,
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BasketballPlay {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub points: Option<f64>,
    pub shot: bool,
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HockeyPlay {
    pub shot_type: Option<String>,
    pub strength: Option<String>,
    pub zone: Option<String>,
    pub reason: Option<String>,
    pub penalty: Option<Penalty>,
    pub credits: Vec<Credit>,
}

/// A number as a stat line shows it: whole numbers without decimals.
fn stat(v: f64) -> String {
    if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

impl PlayDetail {
    /// The detail worth a line under the Play: "104.2 mph · 28° · 431 ft", "+12 yds · 1st & 10".
    pub fn line(&self) -> Option<String> {
        let parts: Vec<String> = match self {
            PlayDetail::Mlb(p) => p
                .hit
                .iter()
                .flat_map(|h| {
                    [
                        h.exit_velocity.map(|v| format!("{} mph", stat(v))),
                        h.launch_angle.map(|v| format!("{}°", stat(v))),
                        h.distance.map(|v| format!("{} ft", stat(v))),
                    ]
                })
                .flatten()
                .collect(),
            PlayDetail::Nfl(p) | PlayDetail::Cfb(p) => {
                let yards = p.yards.filter(|y| *y != 0.0).map(|y| format!("{}{} yds", if y > 0.0 { "+" } else { "" }, stat(y)));
                [yards, p.after.clone(), p.is_turnover.then(|| "Turnover".to_string())].into_iter().flatten().collect()
            }
            PlayDetail::Nba(_) | PlayDetail::Cbb(_) => vec![],
            PlayDetail::Nhl(p) => [
                p.strength
                    .clone()
                    .filter(|s| !s.to_lowercase().starts_with("even") && !s.eq_ignore_ascii_case("ev"))
                    .map(|s| s.to_uppercase()),
                p.penalty.as_ref().map(|x| match x.minutes {
                    Some(m) => format!("{} · {} min", x.infraction, stat(m)),
                    None => x.infraction.clone(),
                }),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// A Situation's detail: tagged by League (servers since 3fda26d), or on an older server
/// untagged, read by the fields it carries (football's and basketball's read alike for either
/// League). None for a shape this build can't read.
fn situation_detail<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<SituationDetail>>, D::Error> {
    let Some(v) = Option::<Value>::deserialize(d)? else { return Ok(None) };
    if let Ok(tagged) = serde_json::from_value::<SituationDetail>(v.clone()) {
        return Ok(Some(Box::new(tagged)));
    }
    let has = |k: &str| v.get(k).is_some();
    let read = || -> Option<SituationDetail> {
        Some(if has("outs") || has("balls") || has("onFirst") {
            SituationDetail::Mlb(serde_json::from_value(v.clone()).ok()?)
        } else if has("downDistance") || has("possession") {
            SituationDetail::Nfl(serde_json::from_value(v.clone()).ok()?)
        } else if has("onCourt") {
            SituationDetail::Nba(serde_json::from_value(v.clone()).ok()?)
        } else if has("strength") || has("intermission") {
            SituationDetail::Nhl(serde_json::from_value(v.clone()).ok()?)
        } else {
            return None;
        })
    };
    Ok(read().map(Box::new))
}

/// A live Game's Situation detail (`SituationDetail`), tagged by League.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "league", rename_all = "lowercase")]
pub enum SituationDetail {
    Mlb(MlbSituation),
    Nfl(FootballSituation),
    Cfb(FootballSituation),
    Nba(CourtSituation),
    Cbb(CourtSituation),
    Nhl(HockeySituation),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MlbSituation {
    pub outs: Option<f64>,
    pub balls: Option<f64>,
    pub strikes: Option<f64>,
    pub on_first: bool,
    pub on_second: bool,
    pub on_third: bool,
    pub batter: Option<String>,
    pub pitcher: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FootballSituation {
    pub down_distance: Option<String>,
    pub possession: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CourtSituation {
    pub on_court: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HockeySituation {
    pub strength: Option<String>,
    pub intermission: bool,
}

impl SituationDetail {
    /// In words, after the segment: "2 outs · 1-2 · on 1st, 3rd", "3rd & 4 · KC ball", "PP".
    pub fn parts(&self) -> Vec<String> {
        match self {
            SituationDetail::Mlb(m) => {
                let bases: Vec<&str> = [(m.on_first, "1st"), (m.on_second, "2nd"), (m.on_third, "3rd")]
                    .into_iter()
                    .filter_map(|(on, b)| on.then_some(b))
                    .collect();
                [
                    m.outs.map(|o| format!("{} out{}", stat(o), if o == 1.0 { "" } else { "s" })),
                    m.balls.zip(m.strikes).map(|(b, s)| format!("{}-{}", stat(b), stat(s))),
                    (!bases.is_empty()).then(|| format!("on {}", bases.join(", "))),
                    m.batter.clone().map(|b| format!("{b} up")),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
            SituationDetail::Nfl(f) | SituationDetail::Cfb(f) => {
                [f.down_distance.clone(), f.possession.clone().map(|p| format!("{p} ball"))].into_iter().flatten().collect()
            }
            SituationDetail::Nba(_) | SituationDetail::Cbb(_) => vec![],
            SituationDetail::Nhl(h) => {
                let mut v: Vec<String> = h.strength.clone().into_iter().collect();
                if h.intermission {
                    v.push("Intermission".into());
                }
                v
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Situation {
    pub segment_label: String,
    /// Boxed: every GameSummary carries one, and most Games aren't live.
    #[serde(default, deserialize_with = "situation_detail")]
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
        self.timeline_on(query, before, None)
    }

    /// A page of `sports_day`'s Timeline (None: today's).
    pub fn timeline_on(&self, query: &TimelineQuery, before: Option<&str>, sports_day: Option<&str>) -> Result<TimelinePage, Error> {
        let mut q = match query {
            TimelineQuery::Scope(scope) => vec![("scope", scope.as_str())],
            TimelineQuery::Follows(follows) => vec![("follows", follows.as_str())],
        };
        q.push(("includeRoutine", "true"));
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
        let mut q = match query {
            TimelineQuery::Scope(scope) => vec![("scope", scope.as_str())],
            TimelineQuery::Follows(follows) => vec![("follows", follows.as_str())],
        };
        q.push(("includeRoutine", "true"));
        q.push(("since", since.as_str()));
        self.get("/api/v1/timeline/changes", &q)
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
