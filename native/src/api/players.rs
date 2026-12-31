//! A Player over `/api/v1` (src/lib/api/entitySchemas.ts):
//! - `GET /players/{id}` → `PlayerScreen`: who they are, their latest Plays, and the Viewer's
//!   open Predictions and Fantasy matchups with them,
//! - `GET /players/{id}/plays?before=` → `PlayerPage`, the next page of Plays,
//! - `GET /players/{id}/detail` → `PlayerDetail`: their season, recent games and news from the
//!   Source (slow, so read apart; re-read every 30 s while their Game is live, as the web does).

use serde::Deserialize;
use serde_json::Value;

use crate::api::accounts::{LineupPlayer, Prediction};
use crate::api::{Client, Error, GameSummary, League, TeamRef, TimelineItem};

/// `PlayerProfile`: who a Player is.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerProfile {
    pub id: String,
    pub name: String,
    pub league: League,
    pub position: Option<String>,
    pub headshot_url: Option<String>,
    /// Their current Team, when known (with its `name`).
    pub team: Option<TeamRef>,
}

/// `PlayerPage` (`GET /players/{id}/plays`): Plays naming the Player, newest first.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPage {
    pub player: PlayerProfile,
    pub items: Vec<TimelineItem>,
    /// Pass as `before` for the next page; null at the end.
    pub next_before: Option<String>,
}

/// `PlayerScreen` (`GET /players/{id}`): the Player screen's first load.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerScreen {
    pub player: PlayerProfile,
    pub items: Vec<TimelineItem>,
    pub next_before: Option<String>,
    /// The Viewer's open Predictions with a Leg on this Player.
    pub predictions: Vec<Prediction>,
    /// The Viewer's Matchups this week with this Player on either side.
    pub fantasy: Vec<PlayerFantasyEntry>,
    /// Who has them in every league of the Viewer's; nothing from an older server.
    #[serde(default)]
    pub rosters: PlayerRosters,
}

/// `PlayerRosters`: the Viewer's own Fantasy leagues where a team has the Player.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PlayerRosters {
    pub teams: Vec<PlayerRoster>,
    /// Leagues that couldn't be checked, by name.
    pub unread: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlayerRoster {
    pub league: RosterLeague,
    /// The Fantasy team that has them.
    pub team: String,
    pub mine: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RosterLeague {
    pub id: String,
    pub sport: String,
    pub name: String,
}

/// `PlayerFantasyEntry`: the Viewer's Fantasy team the Player is on, or the one facing it.
#[derive(Clone, Debug, Deserialize)]
pub struct PlayerFantasyEntry {
    pub league: PlayerFantasyLeague,
    /// `mine`: on the Viewer's team; `opponent`: facing them this week.
    pub side: String,
    /// That Fantasy team's name.
    pub team: String,
    pub player: LineupPlayer,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerFantasyLeague {
    pub id: String,
    pub sport: String,
    pub provider: String,
    pub name: String,
    pub team_name: Option<String>,
}

/// `PlayerLine`: one box-score table's row for the Player ("Passing", C/ATT 18/27 …).
#[derive(Clone, Debug, Deserialize)]
pub struct PlayerLine {
    pub title: String,
    pub columns: Vec<String>,
    /// Strings or numbers, as the box score has them.
    pub values: Vec<Value>,
}

/// `PlayerOverview`: a Player at a glance, from their Source.
#[derive(Clone, Debug, Deserialize)]
pub struct PlayerOverview {
    pub season: Option<SeasonStats>,
    /// Recent Games, newest first.
    pub recent: Vec<RecentGame>,
    pub form: Option<Form>,
    pub next: Option<NextGame>,
    pub news: Vec<NewsItem>,
    pub note: Option<Note>,
    /// Fantasy standing, e.g. "QB15 · 90% owned".
    pub fantasy: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SeasonStats {
    pub title: String,
    pub stats: Vec<SeasonStat>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SeasonStat {
    pub label: String,
    pub value: String,
    /// Splits a mixed line: Passing, then Rushing.
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RecentGame {
    pub date: String,
    /// The opponent's abbreviation.
    pub opponent: String,
    pub home: bool,
    pub result: Option<String>,
    pub score: Option<String>,
    pub line: String,
    /// The game's headline stat (`form.label`), for the form chart.
    pub value: Option<f64>,
}

/// What the form chart shows: the headline stat and its per-game average.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub label: String,
    pub average: Option<f64>,
    /// "Season avg" or "5-game avg".
    pub average_label: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NextGame {
    pub date: String,
    pub opponent: String,
    pub home: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NewsItem {
    pub headline: String,
    pub published: Option<String>,
    pub url: Option<String>,
}

/// The latest fantasy note (e.g. Rotowire's).
#[derive(Clone, Debug, Deserialize)]
pub struct Note {
    pub headline: String,
    pub story: Option<String>,
}

/// `PlayerDetail` (`GET /players/{id}/detail`).
#[derive(Clone, Debug, Deserialize)]
pub struct PlayerDetail {
    /// Null when the Source has none or can't be reached.
    pub overview: Option<PlayerOverview>,
    /// Their Team's Game: live now, else the next one, else today's Final.
    pub game: Option<GameSummary>,
    /// Their rows in that Game's box score.
    pub line: Vec<PlayerLine>,
}

impl PlayerDetail {
    /// Their Game is on now: the pane re-reads the detail while it is.
    pub fn live(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.status == "live" || g.status == "delayed")
    }
}

impl Client {
    pub fn player(&self, id: &str) -> Result<PlayerScreen, Error> {
        self.get(&format!("/api/v1/players/{id}"), &[])
    }

    pub fn player_plays(&self, id: &str, before: &str) -> Result<PlayerPage, Error> {
        self.get(&format!("/api/v1/players/{id}/plays"), &[("before", before)])
    }

    pub fn player_detail(&self, id: &str) -> Result<PlayerDetail, Error> {
        self.get(&format!("/api/v1/players/{id}/detail"), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_player_screen_decodes() {
        let p: PlayerScreen = serde_json::from_str(include_str!("../../tests/fixtures/player-screen.json")).expect("decode");
        assert_eq!(p.player.league, League::Nba);
        assert_eq!(p.player.team.as_ref().and_then(|t| t.name.as_deref()), Some("Boston Celtics"));
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.next_before.as_deref(), Some("2026-12-06T00:44:00.000Z"));
        assert_eq!(p.predictions.len(), 1);
        assert_eq!(p.fantasy[0].side, "mine");
        assert!(p.fantasy[0].player.starter);
    }

    #[test]
    fn recorded_player_plays_decodes() {
        let p: PlayerPage = serde_json::from_str(include_str!("../../tests/fixtures/player-plays.json")).expect("decode");
        assert_eq!(p.items.len(), 1);
        assert!(p.next_before.is_none());
    }

    #[test]
    fn recorded_player_detail_decodes() {
        let d: PlayerDetail = serde_json::from_str(include_str!("../../tests/fixtures/player-detail.json")).expect("decode");
        assert!(d.live());
        let o = d.overview.expect("overview");
        assert_eq!(o.season.map(|s| s.stats.len()), Some(4));
        assert_eq!(o.recent.len(), 4);
        assert_eq!(o.form.map(|f| f.average_label).as_deref(), Some("Season avg"));
        assert_eq!(d.line[0].values.len(), d.line[0].columns.len());
    }

    /// The Source unreachable: no overview, no Game, no line.
    #[test]
    fn an_empty_detail_decodes() {
        let d: PlayerDetail = serde_json::from_str(r#"{"overview":null,"game":null,"line":[]}"#).expect("decode");
        assert!(!d.live());
    }
}
