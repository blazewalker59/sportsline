//! Demo answers for the Fantasy extras: the demo league's race, its other Matchups, Activity,
//! What-if and History, a category league for day-by-day, and Who Has? (offered only when a
//! scene asks, so the demo's other screens stay as they were).

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;
use crate::api::accounts::FantasyLeague;

const LEAGUE: &str = "fl_mock_1";
/// The demo's category league (basketball), for day-by-day.
pub const HOOPS: &str = "fl_mock_hoops";

/// Leagues read from the web's own ESPN test fixtures by the web's own `readMatchup`
/// (scripts/fantasy-demo-data.ts): a football points league on a Sunday afternoon, a
/// basketball category league, and the same basketball league scored for points.
pub const NFL: &str = "fl_espn_nfl";
pub const NBA: &str = "fl_espn_nba";
pub const NBA_POINTS: &str = "fl_espn_nba_points";

fn fixture(id: &str) -> Option<Value> {
    let raw = match id {
        NFL => include_str!("../../demo/fantasy/nfl.json"),
        NBA => include_str!("../../demo/fantasy/nba.json"),
        NBA_POINTS => include_str!("../../demo/fantasy/nba-points.json"),
        _ => return None,
    };
    serde_json::from_str(raw).ok()
}

/// A fixture league as the server lists it, stamped now. Its other Matchups aren't in the
/// fixtures, so they're listed but don't open.
pub fn fixture_league(id: &str) -> Option<FantasyLeague> {
    let f = fixture(id)?;
    let mut matchup = f["matchup"].clone();
    matchup["asOf"] = json!(ago(1));
    // A D/ST's headshot is its Team's logo, which the server fills in.
    for side in ["mine", "opponent"] {
        if let Some(lineup) = matchup[side]["lineup"].as_array_mut() {
            for p in lineup.iter_mut().filter(|p| p["espnId"].as_i64().is_some_and(|id| id < 0)) {
                let abbr = p["teamAbbrev"].as_str().unwrap_or_default().to_string();
                p["teamLogo"] = json!(crate::demo::logo_url(crate::api::League::Nfl, &abbr));
            }
        }
    }
    if let Some(others) = matchup["others"].as_array_mut() {
        for o in others {
            o["left"]["teamId"] = Value::Null;
        }
    }
    let sport = matchup["sport"].clone();
    decode(json!({
        "id": id, "sport": sport, "provider": "espn", "name": f["name"], "teamName": f["teamName"],
        "enabled": true, "whoHasEnabled": false, "lastError": null, "updatedAt": ago(1), "matchup": matchup
    }))
    .ok()
}

/// Every fixture league, in the order the demo lists them.
pub fn fixture_leagues() -> Vec<FantasyLeague> {
    [NFL, NBA, NBA_POINTS].iter().filter_map(|id| fixture_league(id)).collect()
}

fn fixture_race(id: &str) -> Option<Vec<RacePoint>> {
    let f = fixture(id)?;
    let points = f["race"].as_array()?;
    Some(
        points
            .iter()
            .map(|p| RacePoint {
                at: ago(p["ago"].as_i64().unwrap_or(0)),
                mine: p["mine"].as_f64().unwrap_or(0.0),
                opponent: p["opponent"].as_f64().unwrap_or(0.0),
            })
            .collect(),
    )
}

fn fixture_day(id: &str, scoring_period: i64) -> Result<Option<MatchupDay>, Error> {
    let day = fixture(id).map(|f| f["days"][scoring_period.to_string()].clone()).unwrap_or(Value::Null);
    decode(day)
}

fn decode<T: DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|e| Error::Transport(format!("demo data: {e}")))
}

fn not_found() -> Error {
    Error::Api { status: 404, code: "not_found".into(), message: "No such Fantasy league".into() }
}

fn ago(mins: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(mins)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn respond(r: ExtraRequest) -> ExtraResponse {
    match r {
        ExtraRequest::Race(id) => {
            let r = if id == LEAGUE { Ok(race()) } else { fixture_race(&id).ok_or_else(not_found) };
            ExtraResponse::Race(id, r)
        }
        ExtraRequest::Day { league_id, team_id, scoring_period } => {
            let result = if league_id == HOOPS {
                decode(day(scoring_period))
            } else if team_id.is_none() && fixture(&league_id).is_some() {
                fixture_day(&league_id, scoring_period)
            } else {
                Ok(None)
            };
            ExtraResponse::Day { league_id, team_id, scoring_period, result }
        }
        ExtraRequest::Schedule(id) => {
            let r = schedule(&id).ok_or_else(not_found).and_then(decode);
            ExtraResponse::Schedule(id, r)
        }
        ExtraRequest::Other { league_id, team_id } => {
            let result = if league_id == LEAGUE { other(team_id) } else { Err(not_found()) };
            ExtraResponse::Other { league_id, team_id, result }
        }
        ExtraRequest::Activity(id) => {
            let r = if id == LEAGUE || id == HOOPS { decode(activity()) } else { Err(not_found()) };
            ExtraResponse::Activity(id, r)
        }
        ExtraRequest::WhatIf(id) => {
            let r = if id == LEAGUE { decode(what_if()) } else { Ok(None) };
            ExtraResponse::WhatIf(id, r)
        }
        ExtraRequest::History(id) => {
            let r = if id == LEAGUE { decode(history()) } else { Ok(None) };
            ExtraResponse::History(id, r)
        }
        ExtraRequest::WhoHas => ExtraResponse::WhoHas(decode(json!({ "encounter": null, "record": { "right": 3, "answered": 5 } }))),
    }
}

pub fn act(a: ExtraAct) -> ExtraResponse {
    match a {
        ExtraAct::AnswerWhoHas { id, team_id, .. } => {
            let right = team_id == Some(3);
            let result = decode(json!({ "ownerTeamId": 3, "record": { "right": 3 + right as i64, "answered": 6 } }))
                .map_err(|e| ActionError::Uncertain(e.to_string()));
            ExtraResponse::WhoHasAnswered { id, team_id, result }
        }
    }
}

/// A Who Has? encounter from the demo league (scenes offer it).
pub fn who_has() -> WhoHasResponse {
    decode(json!({
        "encounter": { "id": "wh_demo", "sport": "football", "leagueName": "Sunday Scaries",
            "player": { "espnId": 4241478, "name": "Puka Nacua", "positionId": 3, "proTeamId": 14, "teamAbbrev": "LAR" },
            "status": "OUT",
            "options": [{ "teamId": 2, "name": "Bijan Mustard" }, { "teamId": 3, "name": "Waddle Waddle" },
                        { "teamId": 5, "name": "Kittle Me This" }, { "teamId": 6, "name": "Hurts Donut" }] },
        "record": { "right": 3, "answered": 5 }
    }))
    .expect("demo Who Has?")
}

/// The race: Thursday night, then Sunday's early and late windows, ending at the stored score.
fn race() -> Vec<RacePoint> {
    let steps: [(i64, f64, f64); 14] = [
        (4 * 24 * 60 + 200, 0.0, 0.0),
        (4 * 24 * 60 + 150, 0.0, 6.2),
        (4 * 24 * 60 + 100, 0.0, 14.0),
        (4 * 24 * 60 + 60, 0.0, 14.0),
        (5 * 60, 6.4, 14.0),
        (4 * 60 + 30, 12.8, 20.1),
        (4 * 60, 24.1, 26.4),
        (3 * 60 + 30, 31.0, 38.9),
        (3 * 60, 44.6, 43.0),
        (2 * 60, 58.2, 52.7),
        (90, 66.9, 61.0),
        (60, 71.5, 70.2),
        (30, 80.2, 72.9),
        (2, 87.4, 76.0),
    ];
    steps.iter().map(|(m, mine, opp)| RacePoint { at: ago(*m), mine: *mine, opponent: *opp }).collect()
}

fn player(espn: i64, name: &str, slot: &str, team: &str, pts: f64, proj: f64) -> Value {
    json!({ "espnId": espn, "name": name, "slot": slot, "slotId": 0, "positionId": null, "starter": slot != "BE",
            "points": pts, "projected": proj, "proTeamId": null, "injury": null, "breakdown": [], "teamAbbrev": team })
}

/// Another Matchup in the demo league, in full.
fn other(left: i64) -> Result<MatchupView, Error> {
    let (l, r) = match left {
        3 => (
            json!({ "teamId": 3, "name": "Waddle Waddle", "abbrev": "WAD", "logo": null, "record": "9-3", "score": 101.3, "projected": 121.0,
                    "lineup": [player(31, "Lamar Jackson", "QB", "BAL", 30.2, 24.0), player(32, "Saquon Barkley", "RB", "PHI", 17.5, 16.1),
                               player(33, "Ja'Marr Chase", "WR", "CIN", 28.4, 18.2), player(34, "Sam LaPorta", "TE", "DET", 25.2, 10.4),
                               player(35, "Tyjae Spears", "BE", "TEN", 3.1, 4.0)] }),
            json!({ "teamId": 4, "name": "Puka Shells", "abbrev": "PUK", "logo": null, "record": "7-5", "score": 64.9, "projected": 98.5,
                    "lineup": [player(41, "Joe Burrow", "QB", "CIN", 21.6, 22.3), player(42, "Bijan Robinson", "RB", "ATL", 11.0, 18.9),
                               player(43, "Puka Nacua", "WR", "LAR", 0.0, 0.0), player(44, "George Kittle", "TE", "SF", 32.3, 11.0)] }),
        ),
        5 => (
            json!({ "teamId": 5, "name": "Kittle Me This", "abbrev": "KIT", "logo": null, "record": "5-7", "score": 70.2, "projected": 92.0,
                    "lineup": [player(51, "Brock Purdy", "QB", "SF", 19.4, 19.0), player(52, "Kyren Williams", "RB", "LAR", 22.8, 15.2),
                               player(53, "Garrett Wilson", "WR", "NYJ", 12.0, 14.4), player(54, "Trey McBride", "TE", "ARI", 16.0, 11.8)] }),
            json!({ "teamId": 6, "name": "Hurts Donut", "abbrev": "HUR", "logo": null, "record": "4-8", "score": 88.0, "projected": 101.6,
                    "lineup": [player(61, "Josh Allen", "QB", "BUF", 33.0, 25.0), player(62, "Derrick Henry", "RB", "BAL", 21.2, 17.0),
                               player(63, "Nico Collins", "WR", "HOU", 22.1, 15.5), player(64, "Mark Andrews", "TE", "BAL", 11.7, 8.0)] }),
        ),
        _ => return Err(Error::Api { status: 404, code: "not_found".into(), message: "Not one of this week's Matchups".into() }),
    };
    decode(json!({ "sport": "football", "leagueName": "Sunday Scaries", "scoringType": "H2H_POINTS", "matchupPeriod": 13,
                   "scoringPeriod": 13, "asOf": ago(2), "mine": l, "opponent": r, "categories": null }))
}

fn activity() -> Value {
    let p = |espn: i64, name: &str, team: &str| json!({ "espnId": espn, "name": name, "positionId": null, "proTeamId": null, "teamAbbrev": team });
    json!({
        "teams": [{ "teamId": 1, "name": "Tua Legit", "abbrev": "TUA" }, { "teamId": 2, "name": "Bijan Mustard", "abbrev": "BIJ" },
                  { "teamId": 3, "name": "Waddle Waddle", "abbrev": "WAD" }, { "teamId": 4, "name": "Puka Shells", "abbrev": "PUK" },
                  { "teamId": 5, "name": "Kittle Me This", "abbrev": "KIT" }, { "teamId": 6, "name": "Hurts Donut", "abbrev": "HUR" }],
        "entries": [
            { "id": "a1", "kind": "waiver", "at": ago(9 * 60), "teamIds": [3], "bid": 23,
              "items": [{ "action": "add", "player": p(5001, "Rico Dowdle", "DAL"), "fromTeamId": null, "toTeamId": 3 },
                        { "action": "drop", "player": p(35, "Tyjae Spears", "TEN"), "fromTeamId": 3, "toTeamId": null }],
              "claims": [{ "teamId": 3, "bid": 23, "won": true }, { "teamId": 1, "bid": 17, "won": false }, { "teamId": 6, "bid": 4, "won": false }] },
            { "id": "a2", "kind": "add_drop", "at": ago(10 * 60), "teamIds": [1], "bid": null,
              "items": [{ "action": "add", "player": p(1004, "Josh Allen", "BUF"), "fromTeamId": null, "toTeamId": 1 },
                        { "action": "drop", "player": p(5005, "Jalen McMillan", "TB"), "fromTeamId": 1, "toTeamId": null }] },
            { "id": "a3", "kind": "trade", "at": ago(30 * 60), "teamIds": [2, 5], "bid": null,
              "items": [{ "action": "add", "player": p(52, "Kyren Williams", "LAR"), "fromTeamId": 2, "toTeamId": 5 },
                        { "action": "add", "player": p(22, "James Cook", "BUF"), "fromTeamId": 5, "toTeamId": 2 },
                        { "action": "add", "player": p(23, "Dallas Goedert", "PHI"), "fromTeamId": 5, "toTeamId": 2 }] },
            { "id": "a4", "kind": "drop", "at": ago(50 * 60), "teamIds": [4], "bid": null,
              "items": [{ "action": "drop", "player": p(5006, "Tyler Lockett", "SEA"), "fromTeamId": 4, "toTeamId": null }] },
            { "id": "a5", "kind": "add", "at": ago(52 * 60), "teamIds": [6], "bid": null,
              "items": [{ "action": "add", "player": p(5007, "Bo Nix", "DEN"), "fromTeamId": null, "toTeamId": 6 }] }
        ]
    })
}

fn what_if() -> Value {
    let row = |id: i64, name: &str, w: i64, l: i64, ww: i64, wl: i64, bench: f64, flips: i64, one: i64| {
        json!({ "teamId": id, "name": name, "abbrev": "X", "wins": w, "losses": l, "ties": 0, "whatIfWins": ww, "whatIfLosses": wl,
                "whatIfTies": 0, "benchLeft": bench, "flips": flips, "oneMoveFlips": one, "weeks": 12 })
    };
    json!({ "weeks": 12, "rows": [
        row(1, "Tua Legit", 8, 4, 10, 2, 141.6, 2, 1), row(3, "Waddle Waddle", 9, 3, 10, 2, 88.2, 1, 1),
        row(2, "Bijan Mustard", 7, 5, 9, 3, 176.9, 3, 2), row(4, "Puka Shells", 7, 5, 8, 4, 120.4, 1, 0),
        row(6, "Hurts Donut", 4, 8, 7, 5, 211.0, 4, 3), row(5, "Kittle Me This", 5, 7, 6, 6, 99.5, 1, 0) ] })
}

fn history() -> Value {
    let side = |team: &str, manager: &str| json!({ "team": team, "manager": manager });
    let mgr = |id: &str, name: &str, s: i64, w: i64, l: i64, pw: i64, pl: i64, po: i64, t: i64, f: i64, mine: bool| {
        json!({ "id": id, "name": name, "seasons": s, "wins": w, "losses": l, "ties": 0, "playoffWins": pw, "playoffLosses": pl,
                "playoffs": po, "titles": t, "finals": f, "mine": mine })
    };
    let rec = |season: i64, period: i64, team: &str, manager: &str, score: f64, opp: &str, om: &str, os: f64| {
        json!({ "season": season, "period": period, "bracket": "regular", "team": team, "manager": manager, "score": score,
                "opponent": opp, "opponentManager": om, "opponentScore": os })
    };
    json!({
        "seasons": [2026, 2025, 2024, 2023],
        "champions": [
            { "season": 2026, "complete": false, "champion": null, "runnerUp": null, "mine": false },
            { "season": 2025, "complete": true, "champion": side("Tua Legit", "You"), "runnerUp": side("Waddle Waddle", "Sam R."), "mine": true },
            { "season": 2024, "complete": true, "champion": side("Puka Shells", "Dee M."), "runnerUp": side("Tua Legit", "You"), "mine": false },
            { "season": 2023, "complete": true, "champion": side("Hurts Donut", "Kai L."), "runnerUp": side("Bijan Mustard", "Ash P."), "mine": false }
        ],
        "managers": [
            mgr("m1", "You", 4, 37, 15, 5, 2, 3, 1, 1, true), mgr("m2", "Sam R.", 4, 35, 17, 3, 3, 3, 0, 1, false),
            mgr("m3", "Dee M.", 4, 29, 23, 3, 1, 2, 1, 0, false), mgr("m4", "Ash P.", 4, 26, 26, 1, 2, 2, 0, 1, false),
            mgr("m5", "Kai L.", 4, 24, 28, 2, 0, 1, 1, 0, false), mgr("m6", "Jo T.", 3, 15, 24, 0, 1, 1, 0, 0, false)
        ],
        "rivals": [
            { "id": "m2", "name": "Sam R.", "wins": 4, "losses": 3, "ties": 0, "playoffWins": 1, "playoffLosses": 0,
              "last": { "season": 2025, "period": 17, "bracket": "playoff", "points": true, "mine": 131.2, "theirs": 118.4 } },
            { "id": "m3", "name": "Dee M.", "wins": 2, "losses": 4, "ties": 0, "playoffWins": 0, "playoffLosses": 1,
              "last": { "season": 2026, "period": 9, "bracket": "regular", "points": true, "mine": 97.0, "theirs": 104.6 } }
        ],
        "records": {
            "highest": rec(2025, 6, "Tua Legit", "You", 187.4, "Hurts Donut", "Kai L.", 92.1),
            "lowest": rec(2023, 11, "Bijan Mustard", "Ash P.", 48.2, "Puka Shells", "Dee M.", 101.0),
            "blowout": rec(2025, 6, "Tua Legit", "You", 187.4, "Hurts Donut", "Kai L.", 92.1),
            "closest": rec(2024, 3, "Waddle Waddle", "Sam R.", 110.42, "Puka Shells", "Dee M.", 110.38)
        },
        "missing": []
    })
}

// ---------------------------------------------------------------- A category league

fn hoops_player(espn: i64, name: &str, slot: &str, team: &str, line: &str, starter: bool) -> Value {
    let day_line: Vec<Value> = line
        .split(" · ")
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.split_once(' ').map(|(v, l)| json!({ "label": l, "value": v })))
        .collect();
    json!({ "espnId": espn, "name": name, "slot": slot, "slotId": 0, "positionId": null, "starter": starter, "points": null,
            "projected": null, "proTeamId": null, "injury": null, "breakdown": [], "dayLine": day_line, "teamAbbrev": team })
}

fn cat(stat: i64, label: &str, mine: &str, opp: &str, leader: &str) -> Value {
    json!({ "statId": stat, "label": label, "reverse": label == "TO", "mine": mine, "opponent": opp, "leader": leader })
}

/// The categories, shifted a little by day so stepping shows a change.
fn categories(day: i64) -> Value {
    let d = (day % 3) as usize;
    let pts = [("112", "98", "mine"), ("87", "104", "opponent"), ("121", "121", "tie")][d];
    json!([
        cat(0, "PTS", pts.0, pts.1, pts.2),
        cat(6, "REB", "44", "39", "mine"),
        cat(3, "AST", "27", "31", "opponent"),
        cat(2, "STL", "9", "6", "mine"),
        cat(1, "BLK", "4", "4", "tie"),
        cat(17, "3PM", "14", "11", "mine"),
        cat(19, "FG%", ".486", ".471", "mine"),
        cat(20, "FT%", ".812", ".844", "opponent"),
        cat(11, "TO", "13", "16", "mine")
    ])
}

fn hoops_lineups(day: i64) -> (Value, Value) {
    let off = day % 2 == 0;
    (
        json!([
            hoops_player(1, "Jayson Tatum", "SF", "BOS", if off { "31 PTS · 9 REB · 5 AST" } else { "24 PTS · 11 REB · 3 AST" }, true),
            hoops_player(2, "Tyrese Haliburton", "PG", "IND", "18 PTS · 12 AST · 2 STL", true),
            hoops_player(3, "Bam Adebayo", "C", "MIA", if off { "" } else { "16 PTS · 13 REB · 2 BLK" }, true),
            hoops_player(4, "Derrick White", "SG", "BOS", "12 PTS · 4 3PM", true),
            hoops_player(5, "Jalen Duren", "BE", "DET", "8 PTS · 10 REB", false)
        ]),
        json!([
            hoops_player(11, "Luka Dončić", "PG", "LAL", "34 PTS · 8 REB · 9 AST", true),
            hoops_player(12, "Anthony Edwards", "SG", "MIN", if off { "29 PTS · 5 3PM" } else { "22 PTS · 3 3PM" }, true),
            hoops_player(13, "Paolo Banchero", "PF", "ORL", "21 PTS · 7 REB", true),
            hoops_player(14, "Rudy Gobert", "C", "MIN", "9 PTS · 14 REB · 3 BLK", true)
        ]),
    )
}

fn day(scoring_period: i64) -> Value {
    if !(39..=45).contains(&scoring_period) {
        return Value::Null;
    }
    let (mine, opp) = hoops_lineups(scoring_period);
    json!({ "scoringPeriod": scoring_period, "categories": categories(scoring_period), "mine": mine, "opponent": opp })
}

/// Every NBA Team by ESPN's pro team id.
const PROS: [(i64, &str); 30] = [
    (1, "ATL"),
    (2, "BOS"),
    (3, "NOP"),
    (4, "CHI"),
    (5, "CLE"),
    (6, "DAL"),
    (7, "DEN"),
    (8, "DET"),
    (9, "GSW"),
    (10, "HOU"),
    (11, "IND"),
    (12, "LAC"),
    (13, "LAL"),
    (14, "MIA"),
    (15, "MIL"),
    (16, "MIN"),
    (17, "BKN"),
    (18, "NYK"),
    (19, "ORL"),
    (20, "PHI"),
    (21, "PHX"),
    (22, "POR"),
    (23, "SAC"),
    (24, "SAS"),
    (25, "OKC"),
    (26, "UTA"),
    (27, "WSH"),
    (28, "TOR"),
    (29, "MEM"),
    (30, "CHA"),
];

/// The two category leagues' days: none on the one they're on (the Timeline has those), then eight or so
/// a day, one of them without a time and one Team's twice.
fn schedule(id: &str) -> Option<Value> {
    let (now, all, lineups) = match id {
        HOOPS => (43, 39..=45, hoops_lineups(43)),
        NBA => {
            let m = fixture(id)?["matchup"].clone();
            (85, 80..=86, (m["mine"]["lineup"].clone(), m["opponent"]["lineup"].clone()))
        }
        _ => return None,
    };
    let today = chrono::Utc::now().date_naive();
    let days: Vec<Value> = all
        .map(|period| {
            let on = today + chrono::Duration::days(period - now);
            let at =
                |i: i64| (on.and_hms_opt(23, 0, 0).unwrap_or_default() + chrono::Duration::minutes(30 * (i % 7))).and_utc().to_rfc3339();
            let game = |i: i64, tbd: bool| {
                let (a, b) = ((i * 2 + period) % 30, (i * 2 + 1 + period) % 30);
                json!({ "id": format!("{period}-{i}{}", if tbd { "t" } else { "" }), "startsAt": at(i), "tbd": tbd,
                        "away": PROS[a as usize].0, "home": PROS[b as usize].0 })
            };
            let games: Vec<Value> = if period > now { (0..9).map(|i| game(i, i == 8)).collect() } else { vec![] };
            json!({ "scoringPeriod": period, "sportsDay": null, "games": games })
        })
        .collect();
    let (mine, theirs) = lineups;
    let men = mine.as_array()?.iter().chain(theirs.as_array()?);
    let averages: serde_json::Map<String, Value> = men
        .filter_map(|p| {
            let (id, n) = (p["espnId"].as_i64()?, (p["espnId"].as_i64()? % 9) as f64);
            let line = json!({ "0": 12.4 + n * 2.0, "1": 0.3 + n / 10.0, "2": 0.8 + n / 10.0, "3": 2.1 + n / 2.0, "6": 3.7 + n, "11": 1.2 + n / 5.0,
                "13": 5.1 + n / 2.0, "14": 11.0 + n, "15": 2.2 + n / 4.0, "16": 2.9 + n / 4.0, "17": 1.1 + n / 4.0, "18": 3.9 + n / 2.0, "40": 24.0 + n });
            Some((id.to_string(), line))
        })
        .collect();
    let teams: Vec<Value> = PROS.iter().map(|(id, abbr)| json!({ "proTeamId": id, "team": null, "abbreviation": abbr })).collect();
    Some(json!({ "teams": teams, "days": days, "averages": averages }))
}

/// The demo's category league (scenes add it beside the points one).
pub fn hoops_league() -> FantasyLeague {
    let (mine, opp) = hoops_lineups(43);
    decode(json!({
        "id": HOOPS, "sport": "basketball", "provider": "espn", "name": "Hoop Dreams", "teamName": "Tatum Tots",
        "enabled": true, "whoHasEnabled": false, "lastError": null, "updatedAt": ago(3),
        "matchup": {
            "sport": "basketball", "leagueName": "Hoop Dreams", "scoringType": "H2H_CATEGORY", "matchupPeriod": 7, "scoringPeriod": 43,
            "asOf": ago(3), "ties": 1, "days": [39, 40, 41, 42, 43, 44, 45],
            "mine": { "teamId": 1, "name": "Tatum Tots", "abbrev": "TAT", "logo": null, "record": "31-20-3", "score": 6, "projected": null, "lineup": mine },
            "opponent": { "teamId": 2, "name": "Luka at Me Now", "abbrev": "LUK", "logo": null, "record": "28-24-2", "score": 2, "projected": null, "lineup": opp },
            "categories": categories(40), "today": categories(43),
            "others": [{ "left": { "teamId": 3, "name": "Wemby Wonders", "abbrev": "WEM", "logo": null, "record": "30-22-2", "score": 5 },
                         "right": { "teamId": 4, "name": "Brunson Burner", "abbrev": "BRU", "logo": null, "record": "22-30-2", "score": 3 }, "ties": 1 }]
        }
    }))
    .expect("demo category league")
}

/// The fixture teams' Games (finals, live ones with the ball and the red zone, those still to
/// come), for the Matchup scenes: the same slate the web's references are drawn with.
pub fn fixture_games(sports_day: &str) -> Vec<crate::api::GameSummary> {
    let raw: Vec<Value> = serde_json::from_str(include_str!("../../demo/fantasy/games.json")).unwrap_or_default();
    let team = |t: &Value, league: crate::api::League| {
        let abbr = t[0].as_str().unwrap_or_default();
        json!({ "id": format!("tm_{}", abbr.to_lowercase()), "abbreviation": abbr, "name": abbr,
                "logoUrl": crate::demo::logo_url(league, abbr), "colors": { "primary": t[1], "secondary": "#ffffff" } })
    };
    raw.iter()
        .filter_map(|g| {
            let league = if g["league"] == "nba" { crate::api::League::Nba } else { crate::api::League::Nfl };
            let situation = g.get("segment").map(|s| json!({ "segmentLabel": s, "detail": g["detail"] }));
            decode(json!({
                "id": g["id"], "league": g["league"], "sportsDay": sports_day, "status": g["status"], "startsAt": g["startsAt"],
                "awayTeam": team(&g["away"], league), "homeTeam": team(&g["home"], league),
                "score": { "away": g["score"][0], "home": g["score"][1] }, "situation": situation
            }))
            .ok()
        })
        .collect()
}
