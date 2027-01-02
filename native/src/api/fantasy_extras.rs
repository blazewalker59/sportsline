//! Fantasy extras, read-only: a Matchup's race, a category Matchup's past days, another
//! Matchup's full Lineups, a league's Activity, What-if standings, History, and Who Has?.
//! Hand-written against the `/api/v1` contract's extras (docs/api-v1.md,
//! `src/lib/api/schemasExtras.ts`), whose named types reuse the web's shared read functions'
//! output. Whole numbers are `i64`, money/points/chances are `f64`, matching the schemas.

use serde::Deserialize;

use super::accounts::{CategoryResult, LineupPlayer, Matchup};
use super::actions::ActionError;
use super::{Client, Error};

pub mod demo;
#[cfg(test)]
mod schema_tests;
#[cfg(test)]
mod tests;

// ---------------------------------------------------------------- Race

/// One moment in the race: both sides' score, oldest first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RacePoint {
    /// ISO instant.
    pub at: String,
    pub mine: f64,
    pub opponent: f64,
}

// ---------------------------------------------------------------- Matchup day (category)

/// One day of a category Matchup: each side's Lineup that day and each category from that day's
/// Starters alone.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchupDay {
    pub scoring_period: i64,
    pub categories: Vec<CategoryResult>,
    pub mine: Vec<LineupPlayer>,
    pub opponent: Option<Vec<LineupPlayer>>,
}

/// The pro Games on each day of a league's Matchup, whoever plays in them.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchupSchedule {
    pub teams: Vec<ScheduleTeam>,
    pub days: Vec<ScheduleDay>,
    /// A basketball category league's Players' season averages, by ESPN's player id and stat id.
    #[serde(default)]
    pub averages: Option<std::collections::HashMap<String, std::collections::HashMap<String, f64>>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTeam {
    pub pro_team_id: i64,
    /// Ours, once matched.
    pub team: Option<crate::api::TeamRef>,
    pub abbreviation: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleDay {
    pub scoring_period: i64,
    /// None for a football week.
    pub sports_day: Option<String>,
    pub games: Vec<ScheduleGame>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleGame {
    pub id: String,
    pub starts_at: String,
    /// The day is known, the time isn't.
    pub tbd: bool,
    /// ESPN's pro team ids.
    pub away: i64,
    pub home: i64,
}

/// Another Matchup in the league, read the way the Viewer's is (its away team on the left).
pub type MatchupView = Matchup;

// ---------------------------------------------------------------- Who Has?

/// A Player enough to name and link (the schema's `activityPlayerSchema`, also Who Has?'s).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPlayer {
    pub espn_id: i64,
    pub name: String,
    #[serde(default)]
    pub source_player_id: Option<String>,
    #[serde(default)]
    pub headshot: Option<String>,
    #[serde(default)]
    pub player_id: Option<String>,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub pro_team_id: Option<i64>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub team_abbrev: Option<String>,
    #[serde(default)]
    pub team_logo: Option<String>,
}

pub type WhoHasPlayer = ActivityPlayer;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhoHasOption {
    pub team_id: i64,
    pub name: String,
}

/// A Who Has? encounter, as it's offered: the Player and four teams.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhoHasView {
    pub id: String,
    pub sport: String,
    pub league_name: String,
    pub player: ActivityPlayer,
    pub status: String,
    pub options: Vec<WhoHasOption>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WhoHasRecord {
    pub right: i64,
    pub answered: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhoHasResponse {
    pub encounter: Option<WhoHasView>,
    pub record: WhoHasRecord,
}

/// What answering (or passing on) a Who Has? encounter said: who had them, and the record.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhoHasAnswer {
    pub owner_team_id: i64,
    pub record: WhoHasRecord,
}

// ---------------------------------------------------------------- Activity

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityTeam {
    pub team_id: i64,
    pub name: String,
    pub abbrev: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    /// add | drop
    pub action: String,
    pub player: ActivityPlayer,
    pub from_team_id: Option<i64>,
    pub to_team_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaiverClaim {
    pub team_id: i64,
    pub bid: Option<i64>,
    pub won: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    /// add | drop | add_drop | waiver | trade
    pub kind: String,
    pub at: String,
    pub team_ids: Vec<i64>,
    pub items: Vec<ActivityItem>,
    pub bid: Option<i64>,
    #[serde(default)]
    pub claims: Option<Vec<WaiverClaim>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeagueActivity {
    pub teams: Vec<ActivityTeam>,
    pub entries: Vec<ActivityEntry>,
}

// ---------------------------------------------------------------- What-if

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatIfRow {
    pub team_id: i64,
    pub name: String,
    pub abbrev: String,
    pub wins: i64,
    pub losses: i64,
    pub ties: i64,
    pub what_if_wins: i64,
    pub what_if_losses: i64,
    pub what_if_ties: i64,
    pub bench_left: f64,
    pub flips: i64,
    pub one_move_flips: i64,
    pub weeks: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeagueWhatIf {
    pub rows: Vec<WhatIfRow>,
    pub weeks: i64,
}

// ---------------------------------------------------------------- History

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySide {
    pub team: String,
    pub manager: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionRow {
    pub season: i64,
    pub complete: bool,
    pub champion: Option<HistorySide>,
    pub runner_up: Option<HistorySide>,
    pub mine: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerRow {
    pub id: String,
    pub name: String,
    pub seasons: i64,
    pub wins: i64,
    pub losses: i64,
    pub ties: i64,
    pub playoff_wins: i64,
    pub playoff_losses: i64,
    pub playoffs: i64,
    pub titles: i64,
    pub finals: i64,
    pub mine: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalLast {
    pub season: i64,
    pub period: i64,
    /// regular | playoff | consolation
    pub bracket: String,
    pub points: bool,
    pub mine: f64,
    pub theirs: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RivalRow {
    pub id: String,
    pub name: String,
    pub wins: i64,
    pub losses: i64,
    pub ties: i64,
    pub playoff_wins: i64,
    pub playoff_losses: i64,
    pub last: RivalLast,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreRecord {
    pub season: i64,
    pub period: i64,
    pub bracket: String,
    pub team: String,
    pub manager: String,
    pub score: f64,
    pub opponent: String,
    pub opponent_manager: String,
    pub opponent_score: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecords {
    pub highest: ScoreRecord,
    pub lowest: ScoreRecord,
    pub blowout: ScoreRecord,
    pub closest: ScoreRecord,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeagueHistory {
    pub seasons: Vec<i64>,
    pub champions: Vec<ChampionRow>,
    pub managers: Vec<ManagerRow>,
    pub rivals: Vec<RivalRow>,
    pub records: Option<HistoryRecords>,
    pub missing: Vec<i64>,
}

// ---------------------------------------------------------------- Client

impl Client {
    /// Both sides' points over the matchup period (points leagues), oldest first.
    pub fn fantasy_race(&self, id: &str) -> Result<Vec<RacePoint>, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/race"), &[])
    }

    /// One day of a category Matchup: the Viewer's, or another's by its left team.
    pub fn fantasy_day(&self, id: &str, scoring_period: i64, team_id: Option<i64>) -> Result<Option<MatchupDay>, Error> {
        let period = scoring_period.to_string();
        let team = team_id.map(|t| t.to_string());
        let mut q = vec![("scoringPeriod", period.as_str())];
        if let Some(t) = &team {
            q.push(("teamId", t.as_str()));
        }
        self.get(&format!("/api/v1/fantasy/{id}/day"), &q)
    }

    /// The pro Games on every day of the league's Matchup, those to come too (404 from an older server).
    pub fn fantasy_schedule(&self, id: &str) -> Result<MatchupSchedule, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/schedule"), &[])
    }

    /// Another Matchup in the league, in full, by its left team.
    pub fn fantasy_other_matchup(&self, id: &str, team_id: i64) -> Result<MatchupView, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/matchups/{team_id}"), &[])
    }

    /// The league's latest moves (up to 50, newest first).
    pub fn fantasy_activity(&self, id: &str) -> Result<LeagueActivity, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/activity"), &[])
    }

    /// A football points league's What-if standings (None for any other league).
    pub fn fantasy_what_if(&self, id: &str) -> Result<Option<LeagueWhatIf>, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/what-if"), &[])
    }

    /// The league's History over every season its provider keeps (None: nothing yet).
    pub fn fantasy_history(&self, id: &str) -> Result<Option<LeagueHistory>, Error> {
        self.get(&format!("/api/v1/fantasy/{id}/history"), &[])
    }

    /// A Who Has? encounter to offer now, across the Viewer's leagues, and their record.
    pub fn who_has(&self) -> Result<WhoHasResponse, Error> {
        self.get("/api/v1/who-has", &[])
    }

    /// Answer a Who Has? encounter (`team_id` None passes). `account` scope; `key` is the
    /// action's Idempotency-Key, made once so a retry is the same answer.
    pub fn answer_who_has(&self, key: &str, id: &str, team_id: Option<i64>) -> Result<WhoHasAnswer, ActionError> {
        let body = serde_json::json!({ "teamId": team_id });
        let v = super::actions::post(self, &format!("/api/v1/who-has/{id}/answer"), key, &body)?;
        let v = v.ok_or_else(|| ActionError::Uncertain("empty answer".into()))?;
        serde_json::from_value(v).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}")))
    }

    /// Run one extras read (on the worker).
    pub fn extra(&self, r: ExtraRequest) -> ExtraResponse {
        match r {
            ExtraRequest::Race(id) => {
                let r = self.fantasy_race(&id);
                ExtraResponse::Race(id, r)
            }
            ExtraRequest::Day { league_id, team_id, scoring_period } => {
                let result = self.fantasy_day(&league_id, scoring_period, team_id);
                ExtraResponse::Day { league_id, team_id, scoring_period, result }
            }
            ExtraRequest::Schedule(id) => {
                let r = self.fantasy_schedule(&id);
                ExtraResponse::Schedule(id, r)
            }
            ExtraRequest::Other { league_id, team_id } => {
                let result = self.fantasy_other_matchup(&league_id, team_id);
                ExtraResponse::Other { league_id, team_id, result }
            }
            ExtraRequest::Activity(id) => {
                let r = self.fantasy_activity(&id);
                ExtraResponse::Activity(id, r)
            }
            ExtraRequest::WhatIf(id) => {
                let r = self.fantasy_what_if(&id);
                ExtraResponse::WhatIf(id, r)
            }
            ExtraRequest::History(id) => {
                let r = self.fantasy_history(&id);
                ExtraResponse::History(id, r)
            }
            ExtraRequest::WhoHas => ExtraResponse::WhoHas(self.who_has()),
        }
    }

    /// Run one extras action (on its own thread, as every action).
    pub fn extra_act(&self, a: ExtraAct) -> ExtraResponse {
        match a {
            ExtraAct::AnswerWhoHas { key, id, team_id } => {
                let result = self.answer_who_has(&key, &id, team_id);
                ExtraResponse::WhoHasAnswered { id, team_id, result }
            }
        }
    }
}

// ---------------------------------------------------------------- Requests and answers

/// The extras' reads, one `backend::Request::Extra` between them.
#[derive(Clone, Debug, PartialEq)]
pub enum ExtraRequest {
    Race(String),
    /// A category Matchup's day: the Viewer's (`team_id` None) or another's by its left team.
    Day {
        league_id: String,
        team_id: Option<i64>,
        scoring_period: i64,
    },
    Schedule(String),
    Other {
        league_id: String,
        team_id: i64,
    },
    Activity(String),
    WhatIf(String),
    History(String),
    WhoHas,
}

/// The extras' actions (`account` scope), one `backend::Act::Extra` between them.
#[derive(Clone, Debug, PartialEq)]
pub enum ExtraAct {
    AnswerWhoHas { key: String, id: String, team_id: Option<i64> },
}

pub type Read<T> = Result<T, Error>;

#[derive(Debug)]
pub enum ExtraResponse {
    Race(String, Read<Vec<RacePoint>>),
    Day { league_id: String, team_id: Option<i64>, scoring_period: i64, result: Read<Option<MatchupDay>> },
    Schedule(String, Read<MatchupSchedule>),
    Other { league_id: String, team_id: i64, result: Read<MatchupView> },
    Activity(String, Read<LeagueActivity>),
    WhatIf(String, Read<Option<LeagueWhatIf>>),
    History(String, Read<Option<LeagueHistory>>),
    WhoHas(Read<WhoHasResponse>),
    WhoHasAnswered { id: String, team_id: Option<i64>, result: Result<WhoHasAnswer, ActionError> },
}
