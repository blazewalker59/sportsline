//! The contract's own JSON Schemas (`api/schema/*.response.json` from the `integration` branch,
//! vendored beside this file) decode into our types. From each schema we build three answers:
//! every property present, only the required ones, and the required ones with every nullable
//! field null. A misspelt rename, a field we require that the server may leave out, or a
//! non-optional field the server may send as null fails here.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::*;
use crate::api::accounts::Matchup;

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Full,
    Required,
    Nulls,
}

struct Gen<'a> {
    root: &'a Value,
    shape: Shape,
}

impl Gen<'_> {
    fn resolve<'b>(&'b self, s: &'b Value) -> &'b Value {
        match s.get("$ref").and_then(Value::as_str) {
            Some(r) => {
                let path = r.trim_start_matches("#/");
                path.split('/').fold(self.root, |v, p| &v[p])
            }
            None => s,
        }
    }

    fn nullable(s: &Value) -> bool {
        s.get("anyOf").and_then(Value::as_array).is_some_and(|a| a.iter().any(|v| v["type"] == "null"))
            || s.get("type").and_then(Value::as_array).is_some_and(|a| a.iter().any(|v| v == "null"))
    }

    fn value(&self, s: &Value, depth: usize) -> Value {
        let s = self.resolve(s);
        assert!(depth < 40, "schema recursion");
        if self.shape == Shape::Nulls && depth > 0 && Self::nullable(s) {
            return Value::Null;
        }
        if let Some(alts) = s.get("anyOf").and_then(Value::as_array) {
            let alt = alts.iter().find(|a| a["type"] != "null").expect("a non-null alternative");
            return self.value(alt, depth + 1);
        }
        if let Some(e) = s.get("enum").and_then(Value::as_array) {
            return e[0].clone();
        }
        let ty = match &s["type"] {
            Value::String(t) => t.clone(),
            Value::Array(a) => a.iter().filter_map(Value::as_str).find(|t| *t != "null").unwrap_or("null").to_string(),
            _ => "object".into(),
        };
        match ty.as_str() {
            "integer" => json!(3),
            "number" => json!(2.5),
            "string" => json!("2026-12-05T18:00:00.000Z"),
            "boolean" => json!(true),
            "null" => Value::Null,
            "array" => json!([self.value(&s["items"], depth + 1)]),
            _ => {
                let mut out = Map::new();
                let required: Vec<&str> =
                    s["required"].as_array().map(|r| r.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                if let Some(props) = s["properties"].as_object() {
                    for (k, v) in props {
                        if self.shape == Shape::Full || required.contains(&k.as_str()) {
                            out.insert(k.clone(), self.value(v, depth + 1));
                        }
                    }
                } else if let Some(extra) = s.get("additionalProperties").filter(|v| v.is_object()) {
                    out.insert("0".into(), self.value(extra, depth + 1));
                }
                Value::Object(out)
            }
        }
    }
}

fn answers(name: &str, raw: &str) -> Vec<(String, Value)> {
    let root: Value = serde_json::from_str(raw).unwrap_or_else(|e| panic!("{name}: {e}"));
    [(Shape::Full, "full"), (Shape::Required, "required"), (Shape::Nulls, "nulls")]
        .into_iter()
        .map(|(shape, label)| (format!("{name} ({label})"), Gen { root: &root, shape }.value(&root, 0)))
        .collect()
}

fn decodes<T: DeserializeOwned>(name: &str, raw: &str) {
    for (what, v) in answers(name, raw) {
        if let Err(e) = serde_json::from_value::<T>(v.clone()) {
            panic!("{what} doesn't decode: {e}\n{}", serde_json::to_string_pretty(&v).unwrap());
        }
    }
}

macro_rules! schema {
    ($f:literal) => {
        ($f, include_str!(concat!("../../../../api/schema/", $f, ".json")))
    };
}

#[test]
fn every_extras_schema_decodes_into_our_types() {
    let (n, s) = schema!("fantasy-race.response");
    decodes::<Vec<RacePoint>>(n, s);
    let (n, s) = schema!("fantasy-day.response");
    decodes::<Option<MatchupDay>>(n, s);
    let (n, s) = schema!("fantasy-schedule.response");
    decodes::<MatchupSchedule>(n, s);
    let (n, s) = schema!("fantasy-matchup.response");
    decodes::<Matchup>(n, s);
    let (n, s) = schema!("fantasy-activity.response");
    decodes::<LeagueActivity>(n, s);
    let (n, s) = schema!("fantasy-what-if.response");
    decodes::<Option<LeagueWhatIf>>(n, s);
    let (n, s) = schema!("fantasy-history.response");
    decodes::<Option<LeagueHistory>>(n, s);
    let (n, s) = schema!("who-has.response");
    decodes::<WhoHasResponse>(n, s);
    let (n, s) = schema!("who-has-answer.response");
    decodes::<WhoHasAnswer>(n, s);
    let (n, s) = schema!("alerts.response");
    decodes::<crate::api::alerts::AlertLevels>(n, s);
}

/// The generator itself: a full answer has every property, a required one only those.
#[test]
fn the_generator_follows_required_and_nullable() {
    let (n, s) = schema!("who-has.response");
    let a = answers(n, s);
    assert!(a[0].1["encounter"]["player"].get("headshot").is_some(), "full has optional fields");
    assert!(a[1].1["encounter"]["player"].get("headshot").is_none(), "required leaves them out");
    assert!(a[2].1["encounter"].is_null(), "nulls nulls the nullable");
}
