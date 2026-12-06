//! A Play's detail (`GET /api/v1/plays/{id}`, `PlayDetailView`): the Play, its Game, and each
//! Involved Player with their in-Game stat lines as of the Play (src/lib/api/entitySchemas.ts).

use serde::Deserialize;

use crate::api::{Client, Error, GameSummary, Player, TeamRef, TimelineItem};

/// One Involved Player, in the Play's order.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayPlayer {
    pub player: Player,
    /// Their in-Game stat lines as of this Play ("2-3, HR, 2 RBI"): MLB only, else empty.
    pub lines: Vec<String>,
    pub headshot_url: Option<String>,
    /// Their current Team (for the photo's badge), when known.
    pub team: Option<TeamRef>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlayView {
    pub item: TimelineItem,
    pub game: GameSummary,
    pub players: Vec<PlayPlayer>,
}

impl Client {
    pub fn play(&self, id: &str) -> Result<PlayView, Error> {
        self.get(&format!("/api/v1/plays/{id}"), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/play-detail.json");

    #[test]
    fn recorded_play_decodes() {
        let d: PlayView = serde_json::from_str(FIXTURE).expect("decode");
        assert_eq!(d.item.league, crate::api::League::Mlb);
        assert_eq!(d.game.id, d.item.game_id);
        assert_eq!(d.players.len(), 2);
        assert_eq!(d.players[0].lines, vec!["2-4, 2B, 2 RBI".to_string()]);
        assert_eq!(d.players[0].team.as_ref().map(|t| t.abbreviation.as_str()), Some("BOS"));
    }

    /// Fields the server may add later are ignored; nullable ones may be null.
    #[test]
    fn unknown_fields_and_nulls_decode() {
        let mut v: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
        v["someFutureField"] = serde_json::Value::Bool(true);
        v["players"][1]["team"] = serde_json::Value::Null;
        v["item"]["detail"] = serde_json::Value::Null;
        let d: PlayView = serde_json::from_value(v).expect("decode");
        assert!(d.players[1].team.is_none());
    }
}
