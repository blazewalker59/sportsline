//! Typed League payloads: a Play's `item.detail` and a live Game's `situation.detail`, each
//! tagged by `league`, and a box score's team totals. They mirror `playDetailSchema`,
//! `situationDetailSchema` and `teamStatSchema` (src/lib/api/schemas.ts; api/schema/*.json).
//!
//! The one home of these types (re-exported from `api`): `TimelineItem.detail` and
//! `Situation.detail` decode into them leniently (a payload this build can't read is None and
//! the item still shows), and a Situation from a server before the `league` tag (3fda26d) is
//! read by the fields it carries. Screens read them through `play_detail` and
//! `situation_detail`. Every field is optional as the schema has it (rows stored by an older
//! adapter may lack ones added since) and unknown fields are ignored.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{GameSummary, TimelineItem};

/// Players credited by a Play without being named in it (Sportsline ids).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub id: String,
    pub credit: String,
}

/// Who's on each base (names), before or after a plate appearance.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Bases {
    pub first: Option<String>,
    pub second: Option<String>,
    pub third: Option<String>,
}

impl Bases {
    pub fn any(&self) -> bool {
        self.first.is_some() || self.second.is_some() || self.third.is_some()
    }

    /// "1B Duran, 2B Story", or "Bases empty".
    pub fn names(&self) -> String {
        let names: Vec<String> = [("1B", &self.first), ("2B", &self.second), ("3B", &self.third)]
            .into_iter()
            .filter_map(|(b, n)| n.as_ref().map(|n| format!("{b} {n}")))
            .collect();
        if names.is_empty() { "Bases empty".into() } else { names.join(", ") }
    }
}

/// One pitch of a plate appearance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pitch {
    pub number: Option<f64>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub type_code: Option<String>,
    pub mph: Option<f64>,
    pub call: Option<String>,
    #[serde(default)]
    pub is_strike: bool,
    #[serde(default)]
    pub is_ball: bool,
    #[serde(default)]
    pub is_in_play: bool,
    /// Where it crossed the plate (feet from the middle; height in feet).
    pub px: Option<f64>,
    pub pz: Option<f64>,
    pub zone: Option<f64>,
    pub zone_top: Option<f64>,
    pub zone_bottom: Option<f64>,
    /// The count after it.
    pub balls: Option<f64>,
    pub strikes: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub exit_velocity: Option<f64>,
    pub launch_angle: Option<f64>,
    pub distance: Option<f64>,
    pub trajectory: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MlbPlay {
    /// MLB's event name ("Home Run", "Stolen Base 2B").
    pub event: Option<String>,
    pub rbi: Option<f64>,
    pub outs: Option<f64>,
    pub bat_side: Option<String>,
    pub pitch_hand: Option<String>,
    pub men_on_base: Option<String>,
    #[serde(default)]
    pub reviewed: bool,
    pub bases_before: Option<Bases>,
    pub bases_after: Option<Bases>,
    #[serde(default)]
    pub pitches: Vec<Pitch>,
    pub hit: Option<Hit>,
    #[serde(default)]
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct BasketballPlay {
    /// ESPN's play type ("Jump Shot", "Free Throw - 1 of 2").
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub points: Option<f64>,
    pub shot: Option<bool>,
    /// Where on the court (ESPN's coordinates), when given.
    pub x: Option<f64>,
    pub y: Option<f64>,
    #[serde(default)]
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drive {
    pub number: f64,
    pub description: Option<String>,
    pub result: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FootballPlay {
    /// ESPN's play type ("Pass Reception", "Rushing Touchdown").
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub yards: Option<f64>,
    /// Down and distance before and after ("1st & 10 at KC 25").
    pub before: Option<String>,
    pub after: Option<String>,
    pub down: Option<f64>,
    pub distance: Option<f64>,
    #[serde(default)]
    pub is_penalty: bool,
    #[serde(default)]
    pub is_turnover: bool,
    pub drive: Option<Drive>,
    #[serde(default)]
    pub credits: Vec<Credit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Penalty {
    pub infraction: String,
    pub minutes: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shots {
    pub away: f64,
    pub home: f64,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HockeyPlay {
    pub shot_type: Option<String>,
    /// "power play", "shorthanded", "empty net", or null at even strength.
    pub strength: Option<String>,
    pub zone: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub reason: Option<String>,
    pub penalty: Option<Penalty>,
    pub shots_on_goal: Option<Shots>,
    #[serde(default)]
    pub credits: Vec<Credit>,
}

/// A Play's League-specific detail (`PlayDetail` in the schema), by `league`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "league", rename_all = "lowercase")]
pub enum PlayDetail {
    Mlb(MlbPlay),
    Nba(BasketballPlay),
    Cbb(BasketballPlay),
    Nfl(FootballPlay),
    Cfb(FootballPlay),
    Nhl(HockeyPlay),
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MlbSituation {
    pub outs: Option<f64>,
    pub balls: Option<f64>,
    pub strikes: Option<f64>,
    #[serde(default)]
    pub on_first: bool,
    #[serde(default)]
    pub on_second: bool,
    #[serde(default)]
    pub on_third: bool,
    pub batter: Option<String>,
    pub pitcher: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourtSituation {
    /// The Players on the court (Sportsline ids); absent (empty) at halftime.
    #[serde(default)]
    pub on_court: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FootballSituation {
    /// "3rd & 4 at KC 38".
    pub down_distance: Option<String>,
    /// The abbreviation of the team with the ball.
    pub possession: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct HockeySituation {
    /// "BOS power play (5 on 4)", "TOR goalie pulled", "5 on 5".
    pub strength: Option<String>,
    #[serde(default)]
    pub intermission: bool,
}

/// A live Game's League-specific Situation (`SituationDetail`), by `league`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "league", rename_all = "lowercase")]
pub enum SituationDetail {
    Mlb(MlbSituation),
    Nba(CourtSituation),
    Cbb(CourtSituation),
    Nfl(FootballSituation),
    Cfb(FootballSituation),
    Nhl(HockeySituation),
}

/// How two team totals compare (`teamStatSchema.compare`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compare {
    /// Made of attempted ("9-18" → 50%).
    Rate,
    /// By the first figure ("8-78" penalties → 8).
    First,
    /// A clock ("31:20" possession).
    Clock,
}

/// One team total in a box score's Teams view (`TeamStat`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeamStat {
    pub label: String,
    pub away: String,
    pub home: String,
    #[serde(default)]
    pub compare: Option<Compare>,
    /// Fewer is better (turnovers, penalties).
    #[serde(default)]
    pub lower: bool,
}

/// Decode a tagged payload, or `None` for null / an untagged legacy object. A payload that has a
/// `league` but doesn't decode is logged (it's a server bug) and treated as absent.
#[cfg(test)]
fn tagged<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Option<T> {
    v.get("league").and_then(Value::as_str)?;
    match T::deserialize(v) {
        Ok(d) => Some(d),
        Err(e) => {
            crate::log::warn("detail", format!("{what} didn't decode: {e}"));
            None
        }
    }
}

/// A Play's typed detail (None for Milestones and payloads this build can't read).
pub fn play_detail(item: &TimelineItem) -> Option<PlayDetail> {
    item.detail.clone()
}

/// A live Game's typed Situation (tagged, or an older server's read by its fields).
pub fn situation_detail(game: &GameSummary) -> Option<SituationDetail> {
    game.situation.as_ref()?.detail.as_deref().cloned()
}

/// A Situation's detail: tagged by League (servers since 3fda26d), or on an older server
/// untagged, read by the fields it carries (football's and basketball's read alike for either
/// League). None for a shape this build can't read.
pub(super) fn situation_or_legacy<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<SituationDetail>>, D::Error> {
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

/// A box score's own team totals (`box.teamStats`), when the Source gave them.
pub fn team_stats(v: &Option<Value>) -> Vec<TeamStat> {
    v.as_ref().and_then(|v| Vec::<TeamStat>::deserialize(v).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mlb_play_detail_decodes_from_the_recorded_play() {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/play-detail.json")).unwrap();
        let item: TimelineItem = serde_json::from_value(v["item"].clone()).unwrap();
        let Some(PlayDetail::Mlb(d)) = play_detail(&item) else { panic!("mlb detail") };
        assert_eq!(d.rbi, Some(2.0));
        assert_eq!(d.pitches.len(), 3);
        assert!(d.pitches[2].is_in_play);
        assert_eq!(d.bases_before.as_ref().map(Bases::names).as_deref(), Some("1B Duran, 2B Story"));
        assert_eq!(d.hit.and_then(|h| h.distance), Some(398.0));
    }

    #[test]
    fn every_league_tag_decodes_and_missing_fields_are_absent() {
        for (v, ok) in [
            (json!({"league":"nba","type":"Jump Shot","points":2,"shot":true,"x":3.0,"y":12.5}), true),
            (json!({"league":"cbb"}), true),
            (json!({"league":"nfl","yards":9,"before":"2nd & 7 at BUF 43","drive":{"number":7,"description":null,"result":null}}), true),
            (json!({"league":"cfb","isTurnover":true}), true),
            (json!({"league":"nhl","x":-62.0,"y":10.0,"strength":"power play","penalty":{"infraction":"tripping","minutes":2}}), true),
            (json!({"league":"mlb","pitches":[]}), true),
            (json!({"league":"xfl"}), false),
            (json!(null), false),
        ] {
            let d: Option<PlayDetail> = tagged(&v, "test");
            assert_eq!(d.is_some(), ok, "{v}");
        }
    }

    #[test]
    fn situations_decode_by_league() {
        let s: SituationDetail =
            serde_json::from_value(json!({"league":"nfl","downDistance":"3rd & 4 at KC 38","possession":"KC"})).unwrap();
        assert_eq!(
            s,
            SituationDetail::Nfl(FootballSituation { down_distance: Some("3rd & 4 at KC 38".into()), possession: Some("KC".into()) })
        );
        let s: SituationDetail = serde_json::from_value(json!({"league":"mlb","outs":1,"onSecond":true})).unwrap();
        let SituationDetail::Mlb(m) = s else { panic!() };
        assert!(m.on_second && !m.on_first);
        let s: SituationDetail = serde_json::from_value(json!({"league":"nhl","strength":"5 on 5","intermission":false})).unwrap();
        assert!(matches!(s, SituationDetail::Nhl(HockeySituation { intermission: false, .. })));
    }

    #[test]
    fn team_stats_decode_with_their_comparison() {
        let v = Some(json!([
            {"label":"3rd down","away":"5-11","home":"7-12","compare":"rate"},
            {"label":"Turnovers","away":"1","home":"2","lower":true}
        ]));
        let t = team_stats(&v);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].compare, Some(Compare::Rate));
        assert!(t[1].lower);
        assert!(team_stats(&None).is_empty());
    }
}
