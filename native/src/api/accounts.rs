//! Predictions (Kalshi) and Fantasy (ESPN, Sleeper), read-only: `/api/v1/predictions`,
//! `/predictions/record`, `/fantasy`, `/fantasy/{leagueId}`. Hand-written against
//! api/schema/{predictions,prediction-record,fantasy,fantasy-league}.response.json; only the
//! fields the screens use are typed, the rest ignored.

use serde::Deserialize;

use crate::api::{Client, Error, GameSummary};

// ---------------------------------------------------------------- Predictions

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KalshiConnection {
    pub status: String,
    pub last_error: Option<String>,
    pub synced_at: Option<String>,
    /// How the Viewer reads profit and loss: dollars | percent
    #[serde(default)]
    pub change_display: Option<String>,
}

/// A stat prop's count so far against its line (212 of 300 rec yds).
#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct Progress {
    pub current: f64,
    pub target: f64,
    pub label: String,
    /// A spread's margin rather than a count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    pub title: String,
    pub side: String,
    pub chance: Option<f64>,
    /// pending | won | lost
    pub status: String,
    pub game: Option<GameSummary>,
    pub player_name: Option<String>,
    pub progress: Option<Progress>,
    /// Kalshi's event, for "Open in Kalshi".
    #[serde(default)]
    pub event_ticker: Option<String>,
    /// The Player the Leg is about (Stakes match plays naming them), if it's about one.
    #[serde(default)]
    pub player_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Point {
    pub at: String,
    pub chance: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prediction {
    pub id: String,
    /// single | combo
    pub kind: String,
    pub side: String,
    pub title: String,
    /// What it pays if it hits, in dollars (one dollar a contract).
    pub contracts: f64,
    pub cost: f64,
    /// open | settled | closed
    pub status: String,
    /// won | lost | void
    pub result: Option<String>,
    pub pnl: Option<f64>,
    /// What a settled one paid.
    #[serde(default)]
    pub payout: Option<f64>,
    pub opened_at: String,
    pub chance: Option<f64>,
    pub entry_chance: Option<f64>,
    /// What cashing out now would get, in dollars.
    pub value: Option<f64>,
    /// The most an open one can still pay, in dollars. An older server doesn't say.
    #[serde(default)]
    pub max_payout: Option<f64>,
    pub history: Vec<Point>,
    pub legs: Vec<Leg>,
}

impl Prediction {
    /// The most it can pay: a dollar a contract, unless the server knows of a Leg that lowered it.
    pub fn most(&self) -> f64 {
        self.max_payout.unwrap_or(self.contracts)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Predictions {
    pub linked: bool,
    pub connection: Option<KalshiConnection>,
    pub predictions: Vec<Prediction>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordEntry {
    pub id: String,
    pub cost: f64,
    pub status: String,
    pub result: Option<String>,
    pub pnl: Option<f64>,
    // What the Record builds on (api/record.rs).
    /// single | combo
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub made_at: String,
    #[serde(default)]
    pub settled_at: Option<String>,
    #[serde(default)]
    pub entry_chance: Option<f64>,
    #[serde(default)]
    pub legs: Vec<crate::api::record::RecordLeg>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PredictionRecord {
    pub linked: bool,
    pub record: Vec<RecordEntry>,
}

/// The Record's headline: settled wins and losses, and net profit.
pub struct RecordSummary {
    pub won: usize,
    pub lost: usize,
    pub pnl: f64,
    pub staked: f64,
}

impl PredictionRecord {
    pub fn summary(&self) -> RecordSummary {
        let settled = self.record.iter().filter(|r| r.status == "settled");
        let mut s = RecordSummary { won: 0, lost: 0, pnl: 0.0, staked: 0.0 };
        for r in settled {
            match r.result.as_deref() {
                Some("won") => s.won += 1,
                Some("lost") => s.lost += 1,
                _ => {}
            }
            s.pnl += r.pnl.unwrap_or(0.0);
            s.staked += r.cost;
        }
        s
    }
}

// ---------------------------------------------------------------- Fantasy

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EspnConnection {
    pub status: String,
    pub last_error: Option<String>,
    #[serde(default)]
    pub synced_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SleeperConnection {
    pub username: String,
    pub status: String,
    pub last_error: Option<String>,
    #[serde(default)]
    pub synced_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineupPlayer {
    pub name: String,
    /// Points by stat: what "Show breakdown" lists on the web.
    #[serde(default)]
    pub breakdown: Vec<StatPoints>,
    /// A category league's line for the day ("2 PTS · 1 REB").
    #[serde(default)]
    pub day_line: Option<Vec<DayStat>>,
    pub slot: String,
    pub starter: bool,
    pub points: Option<f64>,
    pub projected: Option<f64>,
    pub injury: Option<String>,
    #[serde(default)]
    pub team_abbrev: Option<String>,
    /// ESPN's player id (a key for the box score and Who Has?).
    #[serde(default)]
    pub espn_id: Option<i64>,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub pro_team_id: Option<i64>,
    /// Our Player and Team ids, when matched (Stakes: whose Starter a play named).
    #[serde(default)]
    pub player_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub team_logo: Option<String>,
    #[serde(default)]
    pub owned: Option<f64>,
    /// A category league's raw stats by stat id (what the box score reads).
    #[serde(default)]
    pub day_stats: Option<std::collections::HashMap<String, f64>>,
    /// Another provider's Player: its own id (the headshot then comes from `headshot`).
    #[serde(default)]
    pub source_player_id: Option<String>,
    /// A headshot the server matched (when ESPN's id can't give one).
    #[serde(default)]
    pub headshot: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatPoints {
    #[serde(default)]
    pub stat_id: Option<i64>,
    /// Named by the server when it isn't one of ESPN's (`fantasy_stats::stat_name`).
    #[serde(default)]
    pub label: Option<String>,
    pub value: f64,
    pub points: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DayStat {
    pub label: String,
    pub value: String,
}

/// One side of another Matchup in the league, as its scoreboard shows it (its Lineups open on
/// demand: `GET /fantasy/{id}/matchups/{teamId}`, by the left side's `team_id`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherSide {
    pub name: String,
    pub record: Option<String>,
    /// Fantasy points, or in a category league the categories it leads.
    pub score: f64,
    #[serde(default)]
    pub team_id: Option<i64>,
    #[serde(default)]
    pub abbrev: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LeagueMatchup {
    pub left: OtherSide,
    pub right: Option<OtherSide>,
    /// Category leagues: categories neither side leads.
    #[serde(default)]
    pub ties: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchupSide {
    pub name: String,
    pub abbrev: String,
    pub record: Option<String>,
    pub score: f64,
    pub projected: Option<f64>,
    pub lineup: Vec<LineupPlayer>,
    #[serde(default)]
    pub team_id: Option<i64>,
    #[serde(default)]
    pub logo: Option<String>,
    /// A category league's whole-matchup line (everyone who counted).
    #[serde(default)]
    pub summary: Option<Vec<LineupPlayer>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryResult {
    pub label: String,
    pub mine: String,
    pub opponent: String,
    pub leader: Option<String>,
    #[serde(default)]
    pub stat_id: Option<i64>,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub mine_value: Option<f64>,
    #[serde(default)]
    pub opponent_value: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Matchup {
    pub sport: String,
    pub scoring_type: String,
    pub matchup_period: f64,
    pub mine: MatchupSide,
    pub opponent: Option<MatchupSide>,
    #[serde(default)]
    pub categories: Option<Vec<CategoryResult>>,
    #[serde(default)]
    pub as_of: Option<String>,
    #[serde(default)]
    pub others: Option<Vec<LeagueMatchup>>,
    #[serde(default)]
    pub league_name: Option<String>,
    #[serde(default)]
    pub scoring_period: Option<i64>,
    #[serde(default)]
    pub ties: Option<i64>,
    #[serde(default)]
    pub today: Option<Vec<CategoryResult>>,
    #[serde(default)]
    pub days: Option<Vec<i64>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FantasyLeague {
    pub id: String,
    pub sport: String,
    /// espn | sleeper
    pub provider: String,
    pub name: String,
    pub team_name: Option<String>,
    pub enabled: bool,
    /// Its Injury Events may ask Who Has?
    #[serde(default)]
    pub who_has_enabled: bool,
    pub last_error: Option<String>,
    pub matchup: Option<Matchup>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Fantasy {
    pub linked: bool,
    pub espn: Option<EspnConnection>,
    pub sleeper: Option<SleeperConnection>,
    pub leagues: Vec<FantasyLeague>,
    /// Available players having a Big night (three at most); none from an older server.
    #[serde(default, rename = "bigNights")]
    pub big_nights: Vec<BigNight>,
}

/// One number on a Big night card, over the Player's normal ("12.4 avg").
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BigNightFigure {
    pub label: String,
    pub value: String,
    pub normal: String,
}

/// An Available player having a Big night, in the league it's for (CONTEXT.md, "Big night").
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BigNight {
    pub id: String,
    pub league_id: String,
    pub league_name: String,
    pub sport: String,
    pub player: super::actions::AvailablePlayer,
    pub game: super::GameSummary,
    pub figures: Vec<BigNightFigure>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandingRow {
    pub name: String,
    pub rank: f64,
    pub wins: f64,
    pub losses: f64,
    pub ties: f64,
    pub points_for: Option<f64>,
    #[serde(default)]
    pub points_against: Option<f64>,
    pub streak: Option<String>,
    pub mine: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Standings {
    pub rows: Vec<StandingRow>,
    pub playoff_teams: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaderPlayer {
    pub name: String,
    #[serde(default)]
    pub espn_id: Option<i64>,
    /// Another provider's Player: its own id (the headshot then comes from `headshot`).
    #[serde(default)]
    pub source_player_id: Option<String>,
    /// A headshot the server matched (when ESPN's id can't give one).
    #[serde(default)]
    pub headshot: Option<String>,
    #[serde(default)]
    pub team_logo: Option<String>,
    pub points: f64,
    pub fantasy_team: String,
    pub mine: bool,
    #[serde(default)]
    pub team_abbrev: Option<String>,
    /// Our Player, when matched.
    #[serde(default)]
    pub player_id: Option<String>,
    #[serde(default)]
    pub starter: Option<bool>,
    /// In a Category: its figure as the Category shows it, and a rate's parts ("8-15").
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub parts: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionLeaders {
    pub position_id: i64,
    pub players: Vec<LeaderPlayer>,
}

/// A Category's top Players, its leader first.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryLeaders {
    pub stat_id: i64,
    pub label: String,
    pub reverse: bool,
    /// A rate's volume to rank: "5+ FGA".
    #[serde(default)]
    pub minimum: Option<String>,
    pub players: Vec<LeaderPlayer>,
}

/// A Fantasy team in a ranking: its points, or its figure in a Category.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamPlace {
    pub name: String,
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub value: Option<String>,
    pub mine: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamCategoryLeaders {
    pub stat_id: i64,
    pub label: String,
    pub reverse: bool,
    pub teams: Vec<TeamPlace>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoringLeaders {
    pub scoring_period: f64,
    pub players: Vec<LeaderPlayer>,
    #[serde(default)]
    pub positions: Option<Vec<PositionLeaders>>,
    #[serde(default)]
    pub teams: Vec<TeamPlace>,
    /// Category leagues: today's, then over the Matchup.
    #[serde(default)]
    pub categories: Vec<CategoryLeaders>,
    #[serde(default)]
    pub matchup_categories: Option<Vec<CategoryLeaders>>,
    #[serde(default)]
    pub team_categories: Option<Vec<TeamCategoryLeaders>>,
    #[serde(default)]
    pub matchup_team_categories: Option<Vec<TeamCategoryLeaders>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FantasyLeaguePage {
    pub league: FantasyLeague,
    pub standings: Option<Standings>,
    pub leaders: Option<ScoringLeaders>,
}

impl Client {
    pub fn predictions(&self) -> Result<Predictions, Error> {
        self.get("/api/v1/predictions", &[])
    }
    pub fn prediction_record(&self) -> Result<PredictionRecord, Error> {
        self.get("/api/v1/predictions/record", &[])
    }
    pub fn fantasy(&self) -> Result<Fantasy, Error> {
        self.get("/api/v1/fantasy", &[])
    }
    pub fn fantasy_league(&self, id: &str) -> Result<FantasyLeaguePage, Error> {
        self.get(&format!("/api/v1/fantasy/{id}"), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_unlinked_answers_deserialize() {
        // Recorded from the local dev server for a Viewer with nothing linked.
        let p: Predictions = serde_json::from_str(r#"{"linked":false,"connection":null,"predictions":[]}"#).unwrap();
        assert!(!p.linked);
        let r: PredictionRecord = serde_json::from_str(r#"{"linked":false,"record":[]}"#).unwrap();
        assert_eq!(r.summary().won, 0);
        let f: Fantasy = serde_json::from_str(r#"{"linked":false,"espn":null,"sleeper":null,"leagues":[]}"#).unwrap();
        assert!(f.leagues.is_empty());
    }

    #[test]
    fn mock_linked_answers_deserialize() {
        let (p, r) = crate::demo::predictions().expect("demo predictions decode");
        assert!(p.linked && p.predictions.len() >= 3);
        assert!(r.summary().won > 0);
        let f = crate::demo::fantasy().expect("demo fantasy decodes");
        assert!(f.linked && !f.leagues.is_empty());
        let page = crate::demo::fantasy_league(&f.leagues[0].id).expect("demo league decodes");
        assert!(page.standings.is_some() && page.leaders.is_some());
    }

    #[test]
    fn the_most_it_can_pay_is_the_servers_else_a_dollar_a_contract() {
        let mut p = crate::demo::predictions().expect("demo predictions decode").0.predictions.remove(0);
        assert_eq!(p.most(), p.contracts);
        p.max_payout = Some(12.5);
        assert_eq!(p.most(), 12.5);
    }

    /// The fields we read are ones the schema has, under the same names.
    #[test]
    fn typed_fields_exist_in_the_schema() {
        let read = |n: &str| -> serde_json::Value {
            let p = format!("{}/../api/schema/{n}.json", env!("CARGO_MANIFEST_DIR"));
            serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
        };
        let has = |s: &serde_json::Value, def: &str, fields: &[&str]| {
            for f in fields {
                assert!(s["$defs"][def]["properties"].get(*f).is_some(), "{def}.{f}");
            }
        };
        let s = read("predictions.response");
        has(
            &s,
            "Prediction",
            &[
                "payout",
                "id",
                "kind",
                "side",
                "title",
                "contracts",
                "cost",
                "status",
                "result",
                "pnl",
                "openedAt",
                "chance",
                "entryChance",
                "value",
                "maxPayout",
                "history",
                "legs",
            ],
        );
        has(&s, "Leg", &["title", "side", "chance", "status", "game", "playerName", "progress"]);
        has(&s, "KalshiConnection", &["status", "lastError", "syncedAt"]);
        let s = read("fantasy-league.response");
        has(&s, "FantasyLeague", &["id", "sport", "provider", "name", "teamName", "enabled", "lastError", "matchup"]);
        has(&s, "Matchup", &["sport", "scoringType", "matchupPeriod", "mine", "opponent", "categories", "asOf"]);
        has(&s, "MatchupSide", &["name", "abbrev", "record", "score", "projected", "lineup"]);
        has(&s, "LineupPlayer", &["name", "slot", "starter", "points", "projected", "injury", "teamAbbrev", "breakdown", "dayLine"]);
        has(&s, "Matchup", &["others"]);
        has(&s, "LeagueMatchup", &["left", "right"]);
        has(&s, "LeaderPlayer", &["name", "points", "fantasyTeam", "mine", "teamAbbrev"]);
        has(&s, "ScoringLeaders", &["scoringPeriod", "players"]);
        let rows = &s["$defs"]["Standings"]["properties"]["rows"]["items"]["properties"];
        for f in ["name", "rank", "wins", "losses", "ties", "pointsFor", "streak", "mine"] {
            assert!(rows.get(f).is_some(), "rows.{f}");
        }
    }
}
