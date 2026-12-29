//! Last night (docs/api-v1.md): what the last finished Sports Day came to, and putting its card away. Its words are
//! the server's own, as the web has them.

use serde::Deserialize;
use serde_json::json;

use super::actions::{ActionError, post};
use super::{Client, Error};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastNight {
    pub sports_day: String,
    pub eventful: bool,
    pub dismissed: bool,
    pub card_until: String,
    /// None: no Kalshi link.
    pub predictions: Option<NightPredictions>,
    /// None: no Fantasy league.
    pub matchups: Option<Vec<NightMatchup>>,
    pub moments: Vec<Moment>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NightPredictions {
    /// None: one sold isn't priced yet.
    pub total: Option<f64>,
    pub won: u32,
    pub lost: u32,
    pub staked: f64,
    pub rows: Vec<NightRow>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NightRow {
    pub id: String,
    pub title: String,
    pub note: String,
    pub outcome: String,
    pub pnl: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NightMatchup {
    pub league_id: String,
    pub league: String,
    pub mine: NightSide,
    pub opponent: NightSide,
    pub was: Option<Was>,
    pub moved: Option<bool>,
    pub categories: Option<Vec<NightCategory>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NightSide {
    pub name: String,
    pub score: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Was {
    pub mine: f64,
    pub opponent: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NightCategory {
    pub label: String,
    pub mine: String,
    pub opponent: String,
    pub leader: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Moment {
    pub id: String,
    pub team: String,
    pub color: Option<String>,
    pub when: String,
    pub headline: String,
    pub line: String,
}

impl LastNight {
    /// Kalshi or a Fantasy league is linked: there's something to look back on.
    pub fn linked(&self) -> bool {
        self.predictions.is_some() || self.matchups.is_some()
    }

    /// Its card is still to go by itself.
    pub fn in_time(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.card_until).is_ok_and(|t| now < t)
    }
}

impl NightMatchup {
    /// Points to a tenth, or categories won.
    pub fn figure(&self, n: f64) -> String {
        if self.categories.is_some() { format!("{n:.0}") } else { format!("{n:.1}") }
    }
}

impl Client {
    pub fn last_night(&self) -> Result<LastNight, Error> {
        self.get("/api/v1/last-night", &[])
    }

    pub fn dismiss_last_night(&self, key: &str, sports_day: &str) -> Result<(), ActionError> {
        post(self, "/api/v1/last-night/dismiss", key, &json!({ "sportsDay": sports_day })).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_match_the_schema() {
        let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../api/schema/last-night.response.json")).unwrap();
        for field in
            "sportsDay eventful dismissed cardUntil predictions matchups moments total won lost staked rows note outcome pnl leagueId league mine opponent was moved categories leader team color when headline line"
                .split(' ')
        {
            assert!(raw.contains(&format!("\"{field}\"")), "{field}");
        }
    }

    #[test]
    fn a_new_link_and_a_quiet_night_read() {
        let n: LastNight = serde_json::from_str(
            r#"{"sportsDay":"2026-12-04","eventful":false,"dismissed":false,"cardUntil":"2026-12-05T17:00:00.000Z","predictions":null,"matchups":null,"moments":[]}"#,
        )
        .unwrap();
        assert!(!n.linked());
        let at = |t: &str| t.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
        assert!(n.in_time(at("2026-12-05T16:59:00Z")) && !n.in_time(at("2026-12-05T17:00:00Z")));
    }
}
