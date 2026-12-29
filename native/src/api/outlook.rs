//! `GET /api/v1/outlook`: what the Viewer still needs from each live Game (CONTEXT.md, "Need"). The
//! server works out every figure and word (src/lib/outlook/outlook.ts); nothing here does sums.

use serde::{Deserialize, Serialize};

use super::{Client, Error};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    /// When this was worked out.
    pub as_of: String,
    /// What the Games below are for, each as it stands overall.
    pub stakes: Vec<OutlookStake>,
    pub games: Vec<OutlookGame>,
    /// What's still to start today, soonest first.
    pub next: Vec<OutlookNext>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookStake {
    /// `prediction` or `matchup`.
    pub kind: String,
    pub id: String,
    pub label: String,
    pub value: Option<String>,
    pub stale_since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookGame {
    pub game_id: String,
    pub lines: Vec<OutlookLine>,
    pub predictions: Vec<OutlookPrediction>,
    pub matchups: Vec<OutlookMatchup>,
    pub conflicts: Vec<OutlookConflict>,
    pub stale_since: Option<String>,
}

/// What a line is about, for its mark: a `player`, a `team` or the `game`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookSubject {
    pub kind: String,
    pub player_id: Option<String>,
    pub team_id: Option<String>,
    pub name: Option<String>,
    pub headshot_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookLine {
    pub id: String,
    pub subject: OutlookSubject,
    pub title: String,
    pub note: String,
    /// "6 more"; None when it can't be counted.
    pub figure: Option<String>,
    pub detail: Option<String>,
    /// Its conflict's id.
    pub conflict: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookPrediction {
    pub id: String,
    pub label: String,
    pub title: String,
    pub chance: Option<String>,
    pub pays: f64,
    pub stale_since: Option<String>,
    pub legs: Vec<OutlookLeg>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookLeg {
    pub id: String,
    pub subject: OutlookSubject,
    pub title: String,
    pub note: Option<String>,
    pub figure: Option<String>,
    pub detail: Option<String>,
    /// How far along a count is, 0 to 1.
    pub share: Option<f64>,
    pub conflict: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookMatchup {
    pub league_id: String,
    pub name: String,
    /// `points` or `categories`.
    pub scoring: String,
    pub mine: String,
    pub opponent: Option<String>,
    pub my_starters: Vec<OutlookStarter>,
    pub their_starters: Vec<OutlookStarter>,
    pub categories: Vec<OutlookCategory>,
    pub stale_since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookStarter {
    pub player_id: Option<String>,
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlookCategory {
    pub label: String,
    pub score: String,
    pub figure: String,
    pub detail: String,
}

/// A Leg pulling one way on a Player and a Matchup the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookConflict {
    pub id: String,
    pub player_id: String,
    pub name: String,
    pub need: ConflictNeed,
    pub starter: ConflictStarter,
    pub predictions: Vec<ConflictPrediction>,
    pub matchups: Vec<ConflictMatchup>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConflictNeed {
    pub label: String,
    pub figure: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConflictStarter {
    pub side: super::FantasySide,
    pub label: String,
    pub value: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConflictPrediction {
    pub id: String,
    pub title: String,
    pub cost: f64,
    pub chance: Option<String>,
    pub pays: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictMatchup {
    pub league_id: String,
    pub name: String,
    pub mine: String,
    pub opponent: Option<String>,
    pub my_playing: u32,
    pub their_playing: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookNext {
    pub game_id: String,
    pub subject: OutlookSubject,
    pub title: String,
    pub note: String,
    pub starts_at: String,
}

impl Client {
    /// `scope`: what the Games tab stands for (`all`, `following`, `league:nba`).
    pub fn outlook(&self, scope: &str) -> Result<Outlook, Error> {
        self.get("/api/v1/outlook", &[("scope", scope)])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::Value;

    fn keys(v: &Value) -> BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }

    /// The demo's answer has exactly the properties the server's schema does, all the way down, so
    /// no field is misspelt here and none the server sends goes unread.
    #[test]
    fn outlook_types_match_json_schema() {
        let path = format!("{}/../api/schema/outlook.response.json", env!("CARGO_MANIFEST_DIR"));
        let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        fn check(schema: &Value, root: &Value, v: &Value, at: &str, seen: &mut BTreeSet<String>) {
            if v.is_null() {
                return;
            }
            if let Some(name) = schema["$ref"].as_str() {
                let name = name.rsplit('/').next().unwrap();
                return check(&root["$defs"][name], root, v, at, seen);
            }
            if let Some(any) = schema["anyOf"].as_array() {
                let real = any.iter().find(|s| s["type"] != "null").unwrap();
                return check(real, root, v, at, seen);
            }
            match v {
                Value::Array(all) => all.iter().for_each(|x| check(&schema["items"], root, x, &format!("{at}[]"), seen)),
                Value::Object(all) => {
                    assert_eq!(keys(v), keys(&schema["properties"]), "{at}");
                    seen.insert(at.to_string());
                    all.iter().for_each(|(k, x)| check(&schema["properties"][k], root, x, &format!("{at}.{k}"), seen));
                }
                _ => {}
            }
        }
        let demo = serde_json::to_value(crate::demo::outlook("all")).unwrap();
        let mut seen = BTreeSet::new();
        check(&schema, &schema, &demo, "outlook", &mut seen);
        for part in ["stakes[]", "games[].lines[]", "games[].predictions[].legs[]", "games[].matchups[].myStarters[]"] {
            assert!(seen.contains(&format!("outlook.{part}")), "the demo has no {part}");
        }
        assert!(seen.contains("outlook.games[].conflicts[].matchups[]") && seen.contains("outlook.next[]"));
    }
}
