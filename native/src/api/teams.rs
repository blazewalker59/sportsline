//! A Team over `/api/v1` (src/lib/api/entitySchemas.ts): `GET /teams/{id}` → `TeamPage` (the
//! Team, its season from the Source, its roster, the Viewer's open Predictions on it), and
//! `GET /teams/{id}/games/{sourceGameId}?sportsDay=` → `{gameId}`, which stores a Game from the
//! schedule so it can be opened with `/games/{gameId}`.

use serde::Deserialize;

use crate::api::accounts::Prediction;
use crate::api::{Client, Colors, Error, League};

/// `TeamProfile`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamProfile {
    pub id: String,
    pub name: String,
    pub abbreviation: String,
    pub logo_url: Option<String>,
    pub league: League,
    pub colors: Option<Colors>,
    /// College football: this week's AP rank, if ranked.
    pub rank: Option<i64>,
    /// `sec` | `big10` | `big12` | `acc`.
    pub conference: Option<String>,
    /// From the season's Finals: "10–7", or "6–2–1" in the NHL (OT losses).
    pub record: Option<String>,
}

/// `TeamGame`: one Game of the season.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamGame {
    pub source_game_id: String,
    /// Sportsline's id when the Game is stored; null until it's opened.
    pub game_id: Option<String>,
    pub sports_day: String,
    pub starts_at: String,
    /// scheduled | live | delayed | final | postponed
    pub status: String,
    /// The Team is at home.
    pub home: bool,
    pub opponent: TeamOpponent,
    pub score: TeamScore,
    /// Finals only: W | L | T | OTL (an overtime loss).
    pub result: Option<String>,
}

impl TeamGame {
    pub fn live(&self) -> bool {
        self.status == "live" || self.status == "delayed"
    }

    /// Whether it can be opened, as the web offers it: stored already, or played (fetched first).
    pub fn playable(&self) -> bool {
        self.game_id.is_some() || self.status == "final" || self.status == "live"
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamOpponent {
    /// Sportsline's id, when the opponent is known (for its page).
    pub id: Option<String>,
    pub name: String,
    pub abbreviation: String,
    pub logo_url: Option<String>,
    pub rank: Option<i64>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct TeamScore {
    pub team: i64,
    pub opponent: i64,
}

/// `TeamRosterPlayer`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterPlayer {
    pub id: String,
    pub name: String,
    pub position: Option<String>,
    pub headshot_url: Option<String>,
}

/// `GET /teams/{id}`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamPage {
    pub team: TeamProfile,
    /// By start time.
    pub games: Vec<TeamGame>,
    /// By position, then name.
    pub roster: Vec<RosterPlayer>,
    /// The Source couldn't be reached: `games` is empty, the rest stands.
    pub schedule_error: bool,
    /// The Viewer's open Predictions with a Leg on this Team.
    pub predictions: Vec<Prediction>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenedGame {
    game_id: String,
}

impl Client {
    pub fn team(&self, id: &str) -> Result<TeamPage, Error> {
        self.get(&format!("/api/v1/teams/{id}"), &[])
    }

    /// Store one of a Team's `games` so it can be opened; `None` when the Source doesn't list it
    /// or its day is out of reach (the endpoint's 404).
    pub fn open_team_game(&self, team_id: &str, source_game_id: &str, sports_day: &str) -> Result<Option<String>, Error> {
        let path = format!("/api/v1/teams/{team_id}/games/{source_game_id}");
        match self.get::<OpenedGame>(&path, &[("sportsDay", sports_day)]) {
            Ok(o) => Ok(Some(o.game_id)),
            Err(Error::Api { status: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_team_page_decodes() {
        let t: TeamPage = serde_json::from_str(include_str!("../../tests/fixtures/team-page.json")).expect("decode");
        assert_eq!(t.team.league, League::Nfl);
        assert_eq!(t.team.record.as_deref(), Some("10–2"));
        assert_eq!(t.games.len(), 4);
        assert!(t.games[0].live() && t.games[0].playable());
        assert_eq!(t.games[1].result.as_deref(), Some("W"));
        assert_eq!(t.roster.len(), 3);
        assert!(!t.schedule_error);
        assert_eq!(t.predictions.len(), 1);
    }

    #[test]
    fn a_game_to_come_that_isnt_stored_cant_be_opened() {
        let g: TeamGame = serde_json::from_value(serde_json::json!({
            "sourceGameId": "1", "gameId": null, "sportsDay": "2026-12-12", "startsAt": "2026-12-13T18:00:00Z",
            "status": "scheduled", "home": true,
            "opponent": {"id": null, "name": "Denver Broncos", "abbreviation": "DEN", "logoUrl": null, "rank": null},
            "score": {"team": 0, "opponent": 0}, "result": null
        }))
        .unwrap();
        assert!(!g.playable());
    }

    #[test]
    fn opened_game_decodes() {
        let o: OpenedGame = serde_json::from_str(r#"{"gameId":"gm_kc_buf"}"#).expect("decode");
        assert_eq!(o.game_id, "gm_kc_buf");
    }
}
