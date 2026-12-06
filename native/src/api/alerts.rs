//! The Viewer's settings that live on the server: Alert levels (`GET`/`POST /api/v1/alerts`,
//! the web's getAlertLevels / setAlertLevels; api/schema/alerts.*.json), the price display
//! (`/viewer`'s `priceDisplay`; written with `POST /api/v1/price-display`, price-display.*.json), and
//! the Teams to follow (`/follows/teams`, `/follows/search`; followables.response.json) for
//! college opt-ins. Writes are actions: a fresh Idempotency-Key each, through `actions::post`.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::actions::{ActionError, Transport, post};
use super::sharp::PriceDisplay;
use super::{Client, Error, League, MeFollow};

/// Following: scores, overturns and finals; finals only; or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FollowingLevel {
    Scores,
    Finals,
    Off,
}

/// Predictions: key moments; plus every score; or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PredictionLevel {
    Key,
    Scores,
    Off,
}

/// Fantasy: key events for both sides' starters; the Viewer's own only; or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FantasyLevel {
    Key,
    Mine,
    Off,
}

/// src/lib/push/alerts.ts `AlertLevels`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertLevels {
    pub following: FollowingLevel,
    pub predictions: PredictionLevel,
    pub fantasy: FantasyLevel,
}

impl Default for AlertLevels {
    /// DEFAULT_LEVELS: what a Viewer who never chose gets.
    fn default() -> Self {
        AlertLevels { following: FollowingLevel::Scores, predictions: PredictionLevel::Key, fantasy: FantasyLevel::Key }
    }
}

/// One choice on a source's switch: its value, the key's word, its name and what it sends.
pub struct Choice<T> {
    pub value: T,
    pub short: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

/// The web's CHOICES, word for word.
pub const FOLLOWING: [Choice<FollowingLevel>; 3] = [
    Choice {
        value: FollowingLevel::Scores,
        short: "Scores",
        label: "Scores & finals",
        hint: "Every score, overturned score and final in your Teams’ and Players’ games; NBA lead changes only in close fourth quarters and overtime.",
    },
    Choice { value: FollowingLevel::Finals, short: "Finals", label: "Finals only", hint: "Just how each game ended." },
    Choice { value: FollowingLevel::Off, short: "Off", label: "Off", hint: "" },
];

pub const PREDICTIONS: [Choice<PredictionLevel>; 3] = [
    Choice {
        value: PredictionLevel::Key,
        short: "Key",
        label: "Key moments",
        hint: "Your odds swinging 20+ points, a combo leg hitting or missing, and the result.",
    },
    Choice {
        value: PredictionLevel::Scores,
        short: "+Scores",
        label: "Key moments + every score",
        hint: "Also every scoring play in your Predictions’ games; NBA lead changes only in close fourth quarters and overtime.",
    },
    Choice { value: PredictionLevel::Off, short: "Off", label: "Off", hint: "" },
];

pub const FANTASY: [Choice<FantasyLevel>; 3] = [
    Choice {
        value: FantasyLevel::Key,
        short: "Both",
        label: "Key events, both teams",
        hint: "Scores by any starter; NBA point thresholds, double-doubles and standout stat lines; plus your starters’ big plays.",
    },
    Choice {
        value: FantasyLevel::Mine,
        short: "Mine",
        label: "Key events, my starters",
        hint: "Only your own starters’ scores, milestones and big plays.",
    },
    Choice { value: FantasyLevel::Off, short: "Off", label: "Off", hint: "" },
];

/// Where the price display is saved (`{priceDisplay}` in, the saved `{priceDisplay}` back). A
/// server older than the route answers 404: the choice then stays on this Mac for the session.
pub const PRICE_DISPLAY_PATH: &str = "/api/v1/price-display";

impl Client {
    pub fn alert_levels(&self) -> Result<AlertLevels, Error> {
        self.get("/api/v1/alerts", &[])
    }

    /// Every Team in `leagues` (the first-run picker's list), by name, as Follow entries.
    pub fn followable_teams(&self, leagues: &[League]) -> Result<Vec<MeFollow>, Error> {
        let list = leagues.iter().map(|l| l.slug()).collect::<Vec<_>>().join(",");
        self.get("/api/v1/follows/teams", &[("leagues", &list)])
    }

    /// The Follows search: Teams then Players whose name contains `q` (2–60 characters).
    pub fn search_followables(&self, q: &str) -> Result<Vec<MeFollow>, Error> {
        self.get("/api/v1/follows/search", &[("q", q)])
    }

    /// Save all three levels; the answer is what was saved.
    pub fn set_alert_levels(&self, key: &str, levels: &AlertLevels) -> Result<AlertLevels, ActionError> {
        let body = serde_json::to_value(levels).unwrap_or_default();
        decode(post(self, "/api/v1/alerts", key, &body)?)
    }

    pub fn set_price_display(&self, key: &str, display: PriceDisplay) -> Result<PriceDisplay, ActionError> {
        save_price_display(self, key, display)
    }
}

fn save_price_display<T: Transport + ?Sized>(t: &T, key: &str, display: PriceDisplay) -> Result<PriceDisplay, ActionError> {
    let v = post(t, PRICE_DISPLAY_PATH, key, &json!({ "priceDisplay": display }))?;
    // The saved `{priceDisplay}` back (or, from a proxy, nothing): either way it's what was sent.
    Ok(v.and_then(|v| serde_json::from_value(v["priceDisplay"].clone()).ok()).unwrap_or(display))
}

fn decode<T: serde::de::DeserializeOwned>(v: Option<serde_json::Value>) -> Result<T, ActionError> {
    v.ok_or_else(|| ActionError::Uncertain("empty answer".into()))
        .and_then(|v| serde_json::from_value(v).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::actions::Raw;
    use std::cell::RefCell;

    #[test]
    fn levels_read_and_write_the_webs_words() {
        let l: AlertLevels = serde_json::from_str(r#"{"following":"finals","predictions":"scores","fantasy":"mine"}"#).unwrap();
        assert_eq!(l.following, FollowingLevel::Finals);
        assert_eq!(
            serde_json::to_value(AlertLevels::default()).unwrap(),
            json!({"following":"scores","predictions":"key","fantasy":"key"})
        );
        assert!(serde_json::from_str::<AlertLevels>(r#"{"following":"loud","predictions":"key","fantasy":"key"}"#).is_err());
        assert_eq!(FOLLOWING.iter().map(|c| c.short).collect::<Vec<_>>(), ["Scores", "Finals", "Off"]);
    }

    fn schema(name: &str) -> serde_json::Value {
        let p = format!("{}/../api/schema/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    /// Each level's words are the schema's, in its order; input and answer are the same shape.
    #[test]
    fn levels_match_the_alerts_schemas() {
        for name in ["alerts.response", "alerts.input"] {
            let s = schema(name);
            let p = &s["$defs"]["AlertLevels"]["properties"];
            let words =
                |f: &str| -> Vec<String> { p[f]["enum"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(String::from)).collect() };
            let ours = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
            assert_eq!(words("following"), FOLLOWING.iter().map(|c| ours(json!(c.value))).collect::<Vec<_>>(), "{name}");
            assert_eq!(words("predictions"), PREDICTIONS.iter().map(|c| ours(json!(c.value))).collect::<Vec<_>>(), "{name}");
            assert_eq!(words("fantasy"), FANTASY.iter().map(|c| ours(json!(c.value))).collect::<Vec<_>>(), "{name}");
        }
    }

    /// Followables are FollowEntry's, which `MeFollow` reads (the fields it needs are required).
    #[test]
    fn followables_decode_as_follow_entries() {
        let s = schema("followables.response");
        let req: Vec<&str> = s["$defs"]["FollowEntry"]["required"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        for f in ["follow", "label", "detail", "league"] {
            assert!(req.contains(&f), "{f}");
        }
        let list: Vec<MeFollow> = serde_json::from_value(json!([
            { "follow": { "kind": "team", "teamId": "tm_cfb_ind" }, "label": "Indiana Hoosiers", "detail": "Big Ten", "league": "cfb", "logoUrl": null, "headshotUrl": null }
        ]))
        .unwrap();
        assert_eq!(list[0].league, League::Cfb);
        let teams_in = schema("follows-teams.input");
        assert!(teams_in["properties"]["leagues"].is_object());
    }

    struct Fake(RefCell<Vec<(String, String, serde_json::Value)>>, Raw);
    impl Transport for Fake {
        fn post(&self, path: &str, key: &str, body: &serde_json::Value) -> Result<Raw, String> {
            self.0.borrow_mut().push((path.into(), key.into(), body.clone()));
            Ok(self.1.clone())
        }
        fn sleep(&self, _: std::time::Duration) {}
    }

    #[test]
    fn a_save_posts_the_levels_once_with_its_key() {
        let f = Fake(
            RefCell::new(vec![]),
            Raw { status: 200, retry_after: None, body: r#"{"following":"off","predictions":"key","fantasy":"key"}"#.into() },
        );
        let levels = AlertLevels { following: FollowingLevel::Off, ..AlertLevels::default() };
        let body = serde_json::to_value(levels).unwrap();
        let saved: AlertLevels = decode(post(&f, "/api/v1/alerts", "k1", &body).unwrap()).unwrap();
        assert_eq!(saved, levels);
        let sent = f.0.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), ("/api/v1/alerts", "k1"));
    }

    /// The price display's input and answer are `{priceDisplay}`, in the schema's words.
    #[test]
    fn the_price_display_matches_its_schemas_and_saves_once_with_its_key() {
        for name in ["price-display.input", "price-display.response"] {
            let s = schema(name);
            let def = s["$ref"].as_str().and_then(|r| r.strip_prefix("#/$defs/")).unwrap();
            let obj = &s["$defs"][def];
            let words: Vec<&str> =
                obj["properties"]["priceDisplay"]["enum"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(words, ["cents", "multiplier"], "{name}");
            assert_eq!(obj["required"], json!(["priceDisplay"]), "{name}");
        }
        let f = Fake(RefCell::new(vec![]), Raw { status: 200, retry_after: None, body: r#"{"priceDisplay":"multiplier"}"#.into() });
        assert!(matches!(save_price_display(&f, "k2", PriceDisplay::Multiplier), Ok(PriceDisplay::Multiplier)));
        let sent = f.0.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0], (PRICE_DISPLAY_PATH.into(), "k2".into(), json!({ "priceDisplay": "multiplier" })));
    }
}
