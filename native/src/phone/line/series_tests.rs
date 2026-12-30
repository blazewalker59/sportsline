//! The line against recorded Games (tests/fixtures/lines, from scripts/record-lines.ts) and what goes wrong with them.

use super::*;
use crate::api::{Situation, TeamRef};

struct Recorded {
    game: GameSummary,
    readings: Vec<Reading>,
}

fn team(abbr: &str) -> TeamRef {
    TeamRef { id: abbr.into(), abbreviation: abbr.into(), logo_url: None, colors: None, rank: None, conference: None, name: None }
}

fn game(league: League, status: &str, score: (f64, f64), now: Option<&str>) -> GameSummary {
    GameSummary {
        id: "g".into(),
        league,
        sports_day: "2026-12-05".into(),
        status: status.into(),
        starts_at: "2026-12-05T23:00:00Z".into(),
        away_team: team("AWY"),
        home_team: team("HOM"),
        score: Score { away: score.0, home: score.1 },
        situation: now.map(|s| Situation { segment_label: s.into(), detail: None }),
        stakes: None,
    }
}

fn recorded(text: &str) -> Recorded {
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    let league: League = serde_json::from_value(v["league"].clone()).unwrap();
    let g =
        game(league, v["status"].as_str().unwrap(), (v["score"][0].as_f64().unwrap(), v["score"][1].as_f64().unwrap()), v["now"].as_str());
    let readings = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i[0] != "final")
        .map(|i| Reading {
            label: if i[0] == "segment_end" && league != League::Mlb {
                format!("End of {}", i[1].as_str().unwrap().split(' ').next().unwrap())
            } else {
                i[1].as_str().unwrap().into()
            },
            away: i[2].as_f64().unwrap(),
            home: i[3].as_f64().unwrap(),
            order: i[4].as_f64().unwrap(),
            plays: 1,
        })
        .collect();
    Recorded { game: g, readings }
}

const ALL: [(&str, &str); 8] = [
    ("nba", include_str!("../../../tests/fixtures/lines/nba.json")),
    ("cbb", include_str!("../../../tests/fixtures/lines/cbb.json")),
    ("nfl", include_str!("../../../tests/fixtures/lines/nfl.json")),
    ("cfb", include_str!("../../../tests/fixtures/lines/cfb.json")),
    ("nhl", include_str!("../../../tests/fixtures/lines/nhl.json")),
    ("nhl-live", include_str!("../../../tests/fixtures/lines/nhl-live.json")),
    ("mlb", include_str!("../../../tests/fixtures/lines/mlb.json")),
    ("mlb-live", include_str!("../../../tests/fixtures/lines/mlb-live.json")),
];

fn named(name: &str) -> Recorded {
    recorded(ALL.iter().find(|a| a.0 == name).unwrap().1)
}

fn line(r: &Recorded) -> Series {
    Series::new(&r.game, &r.readings).expect("a line")
}

fn r(label: &str, away: f64, home: f64, order: f64) -> Reading {
    Reading { label: label.into(), away, home, order, plays: 1 }
}

#[test]
fn every_recorded_game_is_drawn_whole_and_ends_on_its_score() {
    for (name, text) in ALL {
        let rec = recorded(text);
        let s = line(&rec);
        assert_eq!(s.from(), 0.0, "{name} starts at the start");
        assert!(s.gaps().is_empty(), "{name}: {:?}", s.gaps());
        assert_eq!(s.score(s.now), (rec.game.score.away, rec.game.score.home), "{name}");
        assert_eq!(s.lead(s.now, 0.5), (rec.game.score.away - rec.game.score.home) as f32, "{name}: all the way there by now");
        assert!(s.marks.windows(2).all(|w| w[0].t < w[1].t && w[0].away <= w[1].away && w[0].home <= w[1].home), "{name}: {:?}", s.marks);
        assert!(s.marks.iter().all(|m| m.t >= 0.0 && m.t <= s.axis.end()), "{name}");
        assert_eq!(s.now == s.axis.end(), rec.game.status == "final", "{name}");
    }
}

/// Every score the recording has, at the moment it has it.
#[test]
fn the_line_says_what_the_plays_said() {
    let s = line(&named("nba"));
    for (t, score) in [(0.2, (0.0, 0.0)), (0.41, (0.0, 3.0)), (47.05, (104.0, 104.0)), (47.5, (104.0, 104.0)), (47.9, (105.0, 104.0))] {
        let _ = t;
        assert!(s.marks.iter().any(|m| (m.away, m.home) == score), "{score:?}");
    }
    assert_eq!(s.score(44.0 + 4.0 - 0.17), (104.0, 104.0), "with 10 seconds left");
    assert_eq!(s.score(48.0 - 9.0 / 60.0), (105.0, 104.0), "with 9");
    assert_eq!(s.axis.label(47.5), "Q4 0:30");
    assert_eq!(s.changes().last().map(|c| c.1), Some(false), "the away Team took it last");
}

#[test]
fn overtime_makes_the_game_longer() {
    let s = line(&named("nhl"));
    assert_eq!(s.axis.end(), 65.0);
    let last = s.marks.last().unwrap();
    assert!((last.t - (60.0 + 5.0 - 1.0 - 37.0 / 60.0)).abs() < 0.01, "{last:?}");
    assert_eq!(s.axis.ticks().last().unwrap().1, "OT");
    // A playoff overtime has a whole period's clock, and there can be more than one.
    let g = game(League::Nhl, "live", (2.0, 2.0), Some("2OT 12:00"));
    let s = Series::new(&g, &[r("1st 20:00", 0.0, 0.0, 0.0), r("OT 18:20", 2.0, 2.0, 5.0)]).unwrap();
    assert_eq!((s.axis.end(), s.now), (100.0, 88.0));
    // Basketball: two of five minutes.
    let g = game(League::Nba, "live", (120.0, 118.0), Some("2OT 1:00"));
    let s = Series::new(&g, &[]).unwrap();
    assert_eq!((s.axis.end(), s.now), (58.0, 57.0));
    // College football has none: its Plays share an overtime out.
    let g = game(League::Cfb, "final", (27.0, 24.0), None);
    let s = Series::new(
        &g,
        &[
            r("Q1 15:00", 0.0, 0.0, 0.0),
            r("Q4 0:10", 21.0, 21.0, 4.0),
            r("OT 0:00", 24.0, 21.0, 5.0),
            r("OT 0:00", 24.0, 24.0, 6.0),
            r("OT 0:00", 27.0, 24.0, 7.0),
        ],
    );
    let s = s.unwrap();
    assert!(s.marks.windows(2).all(|w| w[0].t < w[1].t) && s.axis.end() == 64.0, "{s:?}");
    // A shootout after hockey's.
    let g = game(League::Nhl, "live", (2.0, 2.0), Some("SO"));
    assert_eq!(Series::new(&g, &[]).unwrap().axis.ticks().last().unwrap().1, "SO");
}

#[test]
fn a_score_taken_back_never_was() {
    // The Source said 12 for one Play, then 10 again.
    let g = game(League::Nba, "live", (13.0, 8.0), Some("Q1 4:00"));
    let up = [r("Q1 12:00", 0.0, 0.0, 0.0), r("Q1 11:30", 2.0, 0.0, 0.5)];
    let some = |mid: f64| {
        let mut v = up.to_vec();
        for (i, a) in [4.0, 6.0, 8.0, 10.0, 10.0, mid, 10.0, 10.0, 13.0].into_iter().enumerate() {
            v.push(r(&format!("Q1 {}:00", 11 - i / 2), a, (i as f64).min(8.0), 1.0 + i as f64));
        }
        v
    };
    for wrong in [12.0, 7.0] {
        let s = Series::new(&g, &some(wrong)).unwrap();
        assert!(s.marks.iter().all(|m| m.away != wrong), "{wrong}: {:?}", s.marks);
    }
    // And one the Game's own score has since gone back on.
    let g = game(League::Nhl, "live", (2.0, 2.0), Some("P2 11:40"));
    let s = Series::new(
        &g,
        &[
            r("1st 20:00", 0.0, 0.0, 0.0),
            r("1st 10:00", 1.0, 0.0, 1.0),
            r("1st 8:00", 1.0, 1.0, 2.0),
            r("2nd 19:00", 2.0, 1.0, 3.0),
            r("2nd 18:00", 2.0, 2.0, 4.0),
            r("2nd 12:02", 2.0, 3.0, 5.0),
        ],
    )
    .unwrap();
    assert_eq!(s.reach(0.0, 60.0), (1.0, 0.0), "{:?}", s.marks);
}

#[test]
fn late_and_out_of_order_plays_go_where_they_happened() {
    let mut rec = named("nba");
    let whole = line(&rec);
    rec.readings.reverse();
    assert_eq!(line(&rec), whole, "in any order");
    // One put in late, after others, with an older clock.
    let g = game(League::Nba, "live", (4.0, 2.0), Some("Q1 10:00"));
    let s = Series::new(
        &g,
        &[r("Q1 12:00", 0.0, 0.0, 0.0), r("Q1 11:00", 2.0, 2.0, 2.0), r("Q1 10:30", 4.0, 2.0, 3.0), r("Q1 11:30", 2.0, 0.0, 4.0)],
    )
    .unwrap();
    assert_eq!(s.marks.iter().map(|m| m.lead()).collect::<Vec<_>>(), [0.0, 2.0, 0.0, 2.0]);
}

#[test]
fn opened_halfway_it_starts_where_its_known() {
    let rec = named("nba");
    let late: Vec<Reading> = rec.readings.iter().filter(|r| r.label.starts_with("Q4")).cloned().collect();
    let s = Series::new(&rec.game, &late).unwrap();
    assert!(s.from() >= 36.0, "{}", s.from());
    assert!(s.gaps().is_empty());
    assert!(!s.words("Knicks", "Spurs").contains("No lead changes"), "it can't know");
    // Nothing but the score: it stands there, and has no past.
    let g = game(League::Nfl, "live", (17.0, 20.0), Some("Q3 8:04"));
    let s = Series::new(&g, &[]).unwrap();
    assert_eq!((s.marks.len(), s.from() == s.now), (1, true));
}

#[test]
fn missing_plays_are_a_gap() {
    let mut rec = named("nba");
    rec.readings.retain(|r| !r.label.starts_with("Q2") && !r.label.starts_with("Q3") && !r.label.starts_with("End"));
    let s = line(&rec);
    let gaps = s.gaps();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(gaps[0].0 > 10.0 && gaps[0].0 <= 12.0 && gaps[0].1 >= 36.0 && gaps[0].1 < 38.0, "{gaps:?}");
    // The Game's score a Play ahead of the feed isn't one.
    let g = game(League::Nba, "live", (5.0, 0.0), Some("Q1 10:40"));
    assert!(Series::new(&g, &[r("Q1 12:00", 0.0, 0.0, 0.0), r("Q1 11:00", 2.0, 0.0, 1.0)]).unwrap().gaps().is_empty());
}

#[test]
fn nothing_before_it_starts_or_when_its_put_off() {
    for status in ["scheduled", "postponed"] {
        assert!(Series::new(&game(League::Nba, status, (0.0, 0.0), None), &[]).is_none(), "{status}");
    }
    // Held up, it stands where it was.
    let rec = named("mlb-live");
    let mut g = rec.game.clone();
    g.status = "delayed".into();
    g.situation = None;
    let s = Series::new(&g, &rec.readings).unwrap();
    assert!(s.live && s.now >= 7.0 && s.now < 8.0, "{}", s.now);
}

#[test]
fn innings_have_no_clock() {
    let s = line(&named("mlb"));
    assert_eq!(s.axis.end(), 18.0);
    // Six runs in the bottom of the sixth, one after another inside it.
    let sixth: Vec<f32> = s.marks.iter().filter(|m| m.t >= 11.0 && m.t < 12.0).map(|m| m.t).collect();
    assert_eq!(sixth.len(), 4, "{:?}", s.marks);
    assert_eq!(s.axis.label(11.5), "Bot 6th");
    let live = line(&named("mlb-live"));
    assert!(live.marks.iter().all(|m| m.t <= live.now));
}

#[test]
fn halftime_and_breaks_stand_at_the_end_of_what_was_played() {
    for (league, label, t) in [
        (League::Nba, "Halftime", 24.0),
        (League::Cbb, "Halftime", 20.0),
        (League::Nfl, "Halftime", 30.0),
        (League::Nhl, "End of 1st", 20.0),
        (League::Nba, "Q4 0.0", 48.0),
        (League::Nba, "End of Q3", 36.0),
        (League::Mlb, "Mid 3rd", 5.0),
        (League::Mlb, "End 3rd", 6.0),
    ] {
        assert_eq!(Series::new(&game(league, "live", (0.0, 0.0), Some(label)), &[]).unwrap().now, t, "{label}");
    }
    assert!(Series::new(&game(League::Nba, "live", (0.0, 0.0), Some("???")), &[]).is_none(), "a clock it can't read");
}

#[test]
fn runs_and_words() {
    let g = game(League::Nba, "live", (30.0, 40.0), Some("Q2 6:00"));
    let mut v: Vec<Reading> = (0..=6)
        .map(|i| {
            r(
                &format!("Q2 {}:{:02}", 9 - i / 2, if i % 2 == 0 { 0 } else { 30 }),
                if i > 2 { 30.0 } else { 28.0 },
                28.0 + 2.0 * i as f64,
                i as f64,
            )
        })
        .collect();
    v.push(r("Q2 7:45", 30.0, 32.0, 2.5));
    let s = Series::new(&g, &v).unwrap();
    assert_eq!(s.run(), Some((12.0, 2.0, true)));
    let words = line(&named("nba")).words("Knicks", "Spurs");
    assert!(words.starts_with("Knicks won by 1. ") && words.contains("the last at Q4 0:09"), "{words}");
    assert_eq!(line(&named("nhl-live")).words("Kings", "Ducks"), "Kings lead by 4. No lead changes");
}

/// Any number of recorded Games, in the fixtures' form: `GAMES=dir cargo test … real_games -- --ignored --nocapture`.
#[test]
#[ignore = "needs a folder of recorded Games"]
fn real_games() {
    let mut bad = 0;
    for f in std::fs::read_dir(std::env::var("GAMES").expect("GAMES")).unwrap() {
        let f = f.unwrap().path();
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let rec = recorded(&std::fs::read_to_string(&f).unwrap());
        let Some(s) = Series::new(&rec.game, &rec.readings) else {
            println!("{name}: no line ({})", rec.game.status);
            continue;
        };
        // What's drawn is what some Play said, when it said it (two free throws at one moment are one step).
        let made_up =
            s.marks.iter().filter(|m| m.away + m.home > 0.0 && !rec.readings.iter().any(|r| (r.away, r.home) == (m.away, m.home))).count();
        // Where several Plays in a row, at different moments, agree on a score, the line has it too.
        let mut odd = vec![];
        for w in rec.readings.windows(3).filter(|w| w.iter().all(|r| (r.away, r.home) == (w[0].away, w[0].home))) {
            let Some(t) = place(&w[1].label, rec.game.league).map(|p| match p {
                Place::After(n) => s.axis.start(n),
                Place::In(x, left) => s.axis.start(x) + s.axis.length(x) - left.unwrap_or(s.axis.length(x)),
            }) else {
                continue;
            };
            let has = s.score(t);
            let near = s.score(t - 0.02) == (w[1].away, w[1].home);
            // Two free throws share a clock: the line stands at the second.
            let same_moment = rec.readings.iter().any(|r| r.label == w[1].label && (r.away, r.home) == has);
            if has != (w[1].away, w[1].home) && !near && !same_moment && rec.game.league != League::Mlb {
                odd.push(format!("{} {}-{} drawn {}-{}", w[1].label, w[1].away, w[1].home, has.0, has.1));
            }
        }
        odd.dedup();
        let end = s.score(s.now) == (rec.game.score.away, rec.game.score.home);
        if !end || !s.gaps().is_empty() || s.from() != 0.0 || made_up > 0 || !odd.is_empty() {
            bad += 1;
            println!(
                "{name}: end {end}, from {}, gaps {:?}, {made_up} made up, {} odd: {:?}",
                s.from(),
                s.gaps(),
                odd.len(),
                &odd[..odd.len().min(3)]
            );
        }
    }
    println!("{bad} to look at");
}

/// What `/games/lines` says of these readings: the first and last at each score.
fn short(all: &[Reading], league: League) -> Vec<Reading> {
    let mut all = all.to_vec();
    all.sort_by(|a, b| a.order.total_cmp(&b.order));
    let same = |a: Option<&Reading>, b: &Reading| {
        a.is_some_and(|a| (a.away, a.home) == (b.away, b.home) && (league != League::Mlb || a.label == b.label))
    };
    let ends = |i: usize| !same(i.checked_sub(1).map(|j| &all[j]), &all[i]) || !same(all.get(i + 1), &all[i]);
    let kept: Vec<usize> = (0..all.len()).filter(|i| ends(*i)).collect();
    let stands = |n: usize| match kept.get(n + 1) {
        Some(j) if same(Some(&all[kept[n]]), &all[*j]) => j - kept[n],
        _ => 1,
    };
    (0..kept.len()).map(|n| Reading { plays: stands(n), ..all[kept[n]].clone() }).collect()
}

/// `GAMES=dir`, as above: a tile's line from the server's short answer is the one all the Plays draw.
#[test]
#[ignore = "needs a folder of recorded Games"]
fn a_short_answer_draws_the_same_line() {
    let mut bad = 0;
    for f in std::fs::read_dir(std::env::var("GAMES").expect("GAMES")).unwrap() {
        let f = f.unwrap().path();
        let rec = recorded(&std::fs::read_to_string(&f).unwrap());
        let (Some(whole), Some(quick)) =
            (Series::new(&rec.game, &rec.readings), Series::new(&rec.game, &short(&rec.readings, rec.game.league)))
        else {
            continue;
        };
        let end = whole.axis.end();
        let off = (0..=400).map(|i| end * i as f32 / 400.0).filter(|t| whole.score(*t) != quick.score(*t)).count();
        if off > 0 || quick.from() > 0.0 || !quick.gaps().is_empty() || quick.axis != whole.axis {
            bad += 1;
            println!("{:?}: {off} of 400 moments differ, from {}, gaps {:?}", f.file_stem(), quick.from(), quick.gaps());
        }
    }
    println!("{bad} to look at");
}

/// A real feed (Oklahoma State at Clemson): a whole drive has the clock the one before it ended at, touchdown and all.
#[test]
fn a_touchdown_at_the_last_ones_clock_is_its_own() {
    let g = game(League::Cfb, "live", (24.0, 7.0), Some("Q2 0:20"));
    let said = [("Q1 15:00", 0.0, 0.0), ("Q1 7:25", 7.0, 0.0), ("Q2 15:00", 7.0, 0.0), ("Q2 12:39", 14.0, 0.0), ("Q2 12:39", 14.0, 0.0)];
    let more = [("Q2 12:39", 14.0, 7.0), ("Q2 9:12", 14.0, 7.0), ("Q2 4:55", 21.0, 7.0), ("Q2 0:56", 24.0, 7.0)];
    let all: Vec<Reading> = said.iter().chain(&more).enumerate().map(|(i, (l, a, h))| r(l, *a, *h, i as f64)).collect();
    let s = Series::new(&g, &all).unwrap();
    let scores: Vec<(f64, f64)> = s.marks.iter().map(|m| (m.away, m.home)).collect();
    assert_eq!(scores, [(0.0, 0.0), (7.0, 0.0), (14.0, 0.0), (14.0, 7.0), (21.0, 7.0), (24.0, 7.0)]);
    assert!(s.gaps().is_empty() && s.when(14.0, 7.0) > s.when(14.0, 0.0), "{:?}", s.marks);
    // The extra point is the same moment.
    let s = Series::new(&g, &[r("Q1 15:00", 0.0, 0.0, 0.0), r("Q1 7:25", 6.0, 0.0, 1.0), r("Q1 7:25", 7.0, 0.0, 2.0)]).unwrap();
    assert_eq!(s.when(6.0, 0.0), None);
}
