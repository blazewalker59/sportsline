//! Decode tests: each fixture carries every field its schema in `api/schema/` requires (and the
//! optional ones where they matter), so a rename or a missing `rename_all` fails here.

use super::*;

fn lineup_player(espn: i64, name: &str) -> serde_json::Value {
    serde_json::json!({
        "espnId": espn, "sourcePlayerId": "4881", "headshot": null, "playerId": "pl_x", "name": name, "slot": "PG", "slotId": 0,
        "positionId": 1, "starter": true, "points": 31.5, "projected": 28.0, "proTeamId": 2, "injury": null, "owned": 99.6,
        "breakdown": [{ "statId": 0, "value": 24, "points": 24 }, { "statId": 99, "label": "Bonus", "value": 1, "points": 7.5 }],
        "dayLine": [{ "label": "PTS", "value": "24" }], "dayStats": { "0": 24, "6": 9 },
        "teamId": "tm_bos", "teamLogo": "https://x/bos.png", "teamAbbrev": "BOS"
    })
}

fn category(stat: i64, label: &str, leader: Option<&str>) -> serde_json::Value {
    serde_json::json!({ "statId": stat, "label": label, "reverse": stat == 11, "mine": "112", "opponent": "98",
                        "mineValue": 112, "opponentValue": 98, "leader": leader })
}

fn side(team: i64, name: &str) -> serde_json::Value {
    serde_json::json!({ "teamId": team, "name": name, "abbrev": "ABC", "logo": null, "record": "7-5", "score": 5,
                        "projected": null, "lineup": [lineup_player(1, "Jayson Tatum")], "summary": [lineup_player(1, "Jayson Tatum")] })
}

#[test]
fn race_reads() {
    let race: Vec<RacePoint> = serde_json::from_str(r#"[{"at":"2026-12-05T18:00:00.000Z","mine":12.5,"opponent":8}]"#).unwrap();
    assert_eq!(race, vec![RacePoint { at: "2026-12-05T18:00:00.000Z".into(), mine: 12.5, opponent: 8.0 }]);
    assert!(serde_json::from_str::<Vec<RacePoint>>("[]").unwrap().is_empty());
}

#[test]
fn a_category_day_reads_with_its_lineups_and_categories() {
    let v = serde_json::json!({ "scoringPeriod": 41, "categories": [category(0, "PTS", Some("mine")), category(11, "TO", Some("tie"))],
                                "mine": [lineup_player(1, "Jayson Tatum")], "opponent": null });
    let day: Option<MatchupDay> = serde_json::from_value(v).unwrap();
    let day = day.unwrap();
    assert_eq!(day.scoring_period, 41);
    assert_eq!(day.categories[1].stat_id, Some(11));
    assert!(day.categories[1].reverse);
    assert_eq!(day.categories[0].mine_value, Some(112.0));
    let p = &day.mine[0];
    assert_eq!((p.espn_id, p.player_id.as_deref(), p.team_id.as_deref()), (Some(1), Some("pl_x"), Some("tm_bos")));
    assert_eq!(p.day_stats.as_ref().unwrap()["6"], 9.0);
    assert!(day.opponent.is_none());
    assert!(serde_json::from_str::<Option<MatchupDay>>("null").unwrap().is_none());
}

#[test]
fn another_matchup_reads_as_a_matchup_with_every_field() {
    let v = serde_json::json!({
        "sport": "basketball", "leagueName": "Hoops", "scoringType": "H2H_CATEGORY", "matchupPeriod": 7, "scoringPeriod": 41,
        "mine": side(3, "Waddle"), "opponent": side(4, "Puka"),
        "categories": [category(0, "PTS", Some("opponent"))], "ties": 2, "today": [category(0, "PTS", None)], "days": [39, 40, 41],
        "others": [{ "left": { "teamId": 1, "name": "A", "abbrev": "A", "logo": null, "record": null, "score": 6 },
                     "right": null, "ties": 1 }],
        "asOf": "2026-12-05T18:00:00.000Z"
    });
    let m: MatchupView = serde_json::from_value(v).unwrap();
    assert_eq!(m.league_name.as_deref(), Some("Hoops"));
    assert_eq!((m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id)), (Some(3), Some(4)));
    assert_eq!(m.mine.summary.as_ref().map(Vec::len), Some(1));
    assert_eq!((m.scoring_period, m.ties), (Some(41), Some(2)));
    assert_eq!(m.days.as_deref(), Some(&[39, 40, 41][..]));
    assert_eq!(m.today.as_ref().unwrap()[0].leader, None);
    let o = &m.others.as_ref().unwrap()[0];
    assert_eq!((o.left.team_id, o.right.is_none(), o.ties), (Some(1), true, Some(1)));
}

#[test]
fn activity_reads_every_kind_with_bids_and_claims() {
    let player = serde_json::json!({ "espnId": 5, "name": "Rico Dowdle", "positionId": 2, "proTeamId": 6,
                                     "sourcePlayerId": "x", "headshot": null, "playerId": null, "teamId": null,
                                     "teamAbbrev": "DAL", "teamLogo": null });
    let v = serde_json::json!({
        "teams": [{ "teamId": 1, "name": "Tua Legit", "abbrev": "TUA" }, { "teamId": 2, "name": "Bijan", "abbrev": "BIJ" }],
        "entries": [
            { "id": "e1", "kind": "waiver", "at": "2026-12-05T09:00:00.000Z", "teamIds": [1],
              "items": [{ "action": "add", "player": player, "fromTeamId": null, "toTeamId": 1 }], "bid": 12,
              "claims": [{ "teamId": 1, "bid": 12, "won": true }, { "teamId": 2, "bid": null, "won": false }] },
            { "id": "e2", "kind": "trade", "at": "2026-12-04T09:00:00.000Z", "teamIds": [1, 2],
              "items": [{ "action": "add", "player": player, "fromTeamId": 2, "toTeamId": 1 }], "bid": null },
            { "id": "e3", "kind": "add_drop", "at": "2026-12-04T08:00:00.000Z", "teamIds": [2],
              "items": [{ "action": "drop", "player": player, "fromTeamId": 2, "toTeamId": null }], "bid": null }
        ]
    });
    let a: LeagueActivity = serde_json::from_value(v).unwrap();
    assert_eq!(a.teams[1].abbrev, "BIJ");
    let e = &a.entries[0];
    assert_eq!((e.kind.as_str(), e.bid, e.team_ids.as_slice()), ("waiver", Some(12), &[1][..]));
    let claims = e.claims.as_ref().unwrap();
    assert_eq!((claims[0].won, claims[1].bid), (true, None));
    assert_eq!(e.items[0].player.team_abbrev.as_deref(), Some("DAL"));
    assert!(a.entries[1].claims.is_none(), "claims is optional");
    assert_eq!(a.entries[2].items[0].from_team_id, Some(2));
}

#[test]
fn what_if_reads_and_is_null_outside_football_points() {
    let v = serde_json::json!({ "rows": [{ "teamId": 1, "name": "A", "abbrev": "A", "wins": 5, "losses": 2, "ties": 0,
        "whatIfWins": 7, "whatIfLosses": 0, "whatIfTies": 0, "benchLeft": 112.4, "flips": 2, "oneMoveFlips": 1, "weeks": 7 }], "weeks": 7 });
    let w: Option<LeagueWhatIf> = serde_json::from_value(v).unwrap();
    let w = w.unwrap();
    assert_eq!((w.weeks, w.rows[0].what_if_wins, w.rows[0].one_move_flips), (7, 7, 1));
    assert!(serde_json::from_str::<Option<LeagueWhatIf>>("null").unwrap().is_none());
}

#[test]
fn history_reads_in_full() {
    let rec = |score: f64| {
        serde_json::json!({ "season": 2024, "period": 3, "bracket": "regular", "team": "A", "manager": "Ann", "score": score,
                            "opponent": "B", "opponentManager": "Bo", "opponentScore": 61.2 })
    };
    let v = serde_json::json!({
        "seasons": [2025, 2024],
        "champions": [{ "season": 2025, "complete": false, "champion": null, "runnerUp": null, "mine": false },
                      { "season": 2024, "complete": true, "champion": { "team": "A", "manager": "Ann" },
                        "runnerUp": { "team": "B", "manager": "Bo" }, "mine": true }],
        "managers": [{ "id": "m1", "name": "Ann", "seasons": 2, "wins": 20, "losses": 6, "ties": 0, "playoffWins": 3,
                       "playoffLosses": 1, "playoffs": 2, "titles": 1, "finals": 0, "mine": true }],
        "rivals": [{ "id": "m2", "name": "Bo", "wins": 3, "losses": 1, "ties": 0, "playoffWins": 1, "playoffLosses": 0,
                     "last": { "season": 2024, "period": 16, "bracket": "playoff", "points": true, "mine": 120.5, "theirs": 99 } }],
        "records": { "highest": rec(181.2), "lowest": rec(44.0), "blowout": rec(170.0), "closest": rec(61.3) },
        "missing": [2019]
    });
    let h: Option<LeagueHistory> = serde_json::from_value(v).unwrap();
    let h = h.unwrap();
    assert_eq!(h.seasons, vec![2025, 2024]);
    assert!(h.champions[0].champion.is_none() && !h.champions[0].complete);
    assert_eq!(h.champions[1].runner_up.as_ref().unwrap().manager, "Bo");
    assert_eq!((h.managers[0].playoff_wins, h.managers[0].titles), (3, 1));
    assert_eq!((h.rivals[0].last.bracket.as_str(), h.rivals[0].last.theirs), ("playoff", 99.0));
    assert_eq!(h.records.as_ref().unwrap().highest.opponent_manager, "Bo");
    assert_eq!(h.missing, vec![2019]);
    let none: Option<LeagueHistory> =
        serde_json::from_str(r#"{"seasons":[],"champions":[],"managers":[],"rivals":[],"records":null,"missing":[]}"#).unwrap();
    assert!(none.unwrap().records.is_none());
}

#[test]
fn who_has_reads_its_encounter_record_and_answer() {
    let v = serde_json::json!({
        "encounter": { "id": "wh_1", "sport": "football", "leagueName": "Sunday Scaries",
            "player": { "espnId": 3916387, "name": "Lamar Jackson", "positionId": 1, "proTeamId": 33, "teamAbbrev": "BAL" },
            "status": "OUT", "options": [{ "teamId": 1, "name": "A" }, { "teamId": 2, "name": "B" }, { "teamId": 3, "name": "C" }, { "teamId": 4, "name": "D" }] },
        "record": { "right": 3, "answered": 5 }
    });
    let w: WhoHasResponse = serde_json::from_value(v).unwrap();
    let e = w.encounter.unwrap();
    assert_eq!((e.id.as_str(), e.player.espn_id, e.options.len()), ("wh_1", 3916387, 4));
    assert_eq!((w.record.right, w.record.answered), (3, 5));
    let none: WhoHasResponse = serde_json::from_str(r#"{"encounter":null,"record":{"right":0,"answered":0}}"#).unwrap();
    assert!(none.encounter.is_none());
    let a: WhoHasAnswer = serde_json::from_str(r#"{"ownerTeamId":3,"record":{"right":4,"answered":6}}"#).unwrap();
    assert_eq!((a.owner_team_id, a.record.right), (3, 4));
}

#[test]
fn demo_answers_decode() {
    for r in [
        ExtraRequest::Race("fl_mock_1".into()),
        ExtraRequest::Day { league_id: "fl_mock_1".into(), team_id: None, scoring_period: 13 },
        ExtraRequest::Other { league_id: "fl_mock_1".into(), team_id: 3 },
        ExtraRequest::Activity("fl_mock_1".into()),
        ExtraRequest::WhatIf("fl_mock_1".into()),
        ExtraRequest::History("fl_mock_1".into()),
        ExtraRequest::WhoHas,
        ExtraRequest::AlertLevels,
    ] {
        let ok = match demo::respond(r.clone()) {
            ExtraResponse::Race(_, r) => r.map(|_| ()),
            ExtraResponse::Day { result, .. } => result.map(|_| ()),
            ExtraResponse::Other { result, .. } => result.map(|_| ()),
            ExtraResponse::Activity(_, r) => r.map(|_| ()),
            ExtraResponse::WhatIf(_, r) => r.map(|_| ()),
            ExtraResponse::History(_, r) => r.map(|_| ()),
            ExtraResponse::WhoHas(r) => r.map(|_| ()),
            ExtraResponse::AlertLevels(r) => r.map(|_| ()),
            other => panic!("{other:?}"),
        };
        assert!(ok.is_ok(), "{r:?}: {ok:?}");
    }
}
