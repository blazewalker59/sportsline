//! Demo data for the entity pane: full Games (every Play with its League detail and Players,
//! box scores with stat tables and team totals), Play detail, Players (screen, Source detail,
//! older Plays) and Teams (season, roster). Built from the demo slate in `demo.rs`, so ids line
//! up: a Play in the feed opens here, its Players and Teams open from it.

use serde_json::{Value, json};

use super::{GAMES, SPORTS_DAY, decode, games, items, not_found, predictions, team};
use crate::api::entity::{EntityAnswer, EntityRead};
use crate::api::players::{PlayerDetail, PlayerPage, PlayerScreen};
use crate::api::plays::PlayView;
use crate::api::teams::TeamPage;
use crate::api::*;

type R<T> = std::result::Result<T, Error>;

pub fn respond(r: EntityRead) -> EntityAnswer {
    match r {
        EntityRead::Play(id) => {
            let r = play(&id).map(Box::new);
            EntityAnswer::Play(id, r)
        }
        EntityRead::Player(id) => {
            let r = player_screen(&id);
            EntityAnswer::Player(id, r)
        }
        EntityRead::PlayerDetail(id) => {
            let r = player_detail(&id);
            EntityAnswer::PlayerDetail(id, r)
        }
        EntityRead::PlayerPlays { id, before } => {
            let r = player_plays(&id, &before);
            EntityAnswer::PlayerPlays(id, r)
        }
        EntityRead::Team(id) => {
            let r = team_page(&id);
            EntityAnswer::Team(id, r)
        }
        EntityRead::Standings(league) => EntityAnswer::Standings(league, standings(league).map(Box::new)),
        EntityRead::Game(id) => {
            let r = game(&id);
            EntityAnswer::Game(id, r)
        }
        EntityRead::OpenTeamGame { source_game_id, .. } => {
            EntityAnswer::OpenedTeamGame { result: Ok(Some(format!("gm_final_{source_game_id}"))), source_game_id }
        }
    }
}

// ---------------------------------------------------------------- People

/// (id, name, team abbreviation, position)
/// Every demo Player's id.
pub fn player_ids() -> Vec<&'static str> {
    PLAYERS.iter().map(|p| p.0).collect()
}

const PLAYERS: &[(&str, &str, &str, &str)] = &[
    ("pl_judge", "Aaron Judge", "NYY", "RF"),
    ("pl_soto", "Juan Soto", "NYY", "LF"),
    ("pl_stanton", "Giancarlo Stanton", "NYY", "DH"),
    ("pl_volpe", "Anthony Volpe", "NYY", "SS"),
    ("pl_cole", "Gerrit Cole", "NYY", "SP"),
    ("pl_devers", "Rafael Devers", "BOS", "3B"),
    ("pl_duran", "Jarren Duran", "BOS", "CF"),
    ("pl_story", "Trevor Story", "BOS", "SS"),
    ("pl_casas", "Triston Casas", "BOS", "1B"),
    ("pl_crochet", "Garrett Crochet", "BOS", "SP"),
    ("pl_mahomes", "Patrick Mahomes", "KC", "QB"),
    ("pl_pacheco", "Isiah Pacheco", "KC", "RB"),
    ("pl_kelce", "Travis Kelce", "KC", "TE"),
    ("pl_rice", "Rashee Rice", "KC", "WR"),
    ("pl_butker", "Harrison Butker", "KC", "K"),
    ("pl_jones", "Chris Jones", "KC", "DT"),
    ("pl_allen", "Josh Allen", "BUF", "QB"),
    ("pl_cook", "James Cook", "BUF", "RB"),
    ("pl_shakir", "Khalil Shakir", "BUF", "WR"),
    ("pl_kincaid", "Dalton Kincaid", "BUF", "TE"),
    ("pl_bass", "Tyler Bass", "BUF", "K"),
    ("pl_milano", "Matt Milano", "BUF", "LB"),
    ("pl_matthews", "Auston Matthews", "TOR", "C"),
    ("pl_marner", "Mitch Marner", "TOR", "RW"),
    ("pl_nylander", "William Nylander", "TOR", "RW"),
    ("pl_woll", "Joseph Woll", "TOR", "G"),
    ("pl_suzuki", "Nick Suzuki", "MTL", "C"),
    ("pl_caufield", "Cole Caufield", "MTL", "RW"),
    ("pl_slafkovsky", "Juraj Slafkovsky", "MTL", "LW"),
    ("pl_montembeault", "Sam Montembeault", "MTL", "G"),
    ("pl_tatum", "Jayson Tatum", "BOS-NBA", "SF"),
    ("pl_brown", "Jaylen Brown", "BOS-NBA", "SG"),
    ("pl_white", "Derrick White", "BOS-NBA", "PG"),
    ("pl_brunson", "Jalen Brunson", "NYK", "PG"),
    ("pl_hart", "Josh Hart", "NYK", "SG"),
    ("pl_towns", "Karl-Anthony Towns", "NYK", "C"),
    // Named on the Timeline's demo plays (demo.rs), so they open too.
    ("pl_ohtani", "Shohei Ohtani", "LAD", "DH"),
    ("pl_hurts", "Jalen Hurts", "PHI", "QB"),
    ("pl_lamb", "CeeDee Lamb", "DAL", "WR"),
];

fn person(id: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    PLAYERS.iter().copied().find(|p| p.0 == id)
}

fn tp(id: &str, role: &str) -> Player {
    let name = person(id).map_or("Unknown", |p| p.1);
    Player { id: id.into(), name: name.into(), role: role.into() }
}

/// The demo Game a team abbreviation plays in, and its TeamRef (the Celtics share BOS with the
/// Red Sox, so the NBA ones are `BOS-NBA` here).
fn team_of(abbr: &str) -> Option<(TeamRef, &'static str, League)> {
    let (abbr, nba) = match abbr.strip_suffix("-NBA") {
        Some(a) => (a, true),
        None => (abbr, false),
    };
    GAMES.iter().find_map(|g| {
        let side = if g.2.0 == abbr {
            Some(g.2)
        } else if g.3.0 == abbr {
            Some(g.3)
        } else {
            None
        }?;
        if nba != (g.1 == League::Nba) && abbr == "BOS" {
            return None;
        }
        let mut t = team(g.1, side.0, side.1);
        if g.1 == League::Nba && abbr == "BOS" {
            t.id = "tm_bos_nba".into();
        }
        t.name = Some(team_name(&t.id).to_string());
        Some((t, g.0, g.1))
    })
}

fn team_name(id: &str) -> &'static str {
    match id {
        "tm_nyy" => "New York Yankees",
        "tm_bos" => "Boston Red Sox",
        "tm_lad" => "Los Angeles Dodgers",
        "tm_sf" => "San Francisco Giants",
        "tm_bos_nba" => "Boston Celtics",
        "tm_nyk" => "New York Knicks",
        "tm_lal" => "Los Angeles Lakers",
        "tm_den" => "Denver Nuggets",
        "tm_kc" => "Kansas City Chiefs",
        "tm_buf" => "Buffalo Bills",
        "tm_phi" => "Philadelphia Eagles",
        "tm_dal" => "Dallas Cowboys",
        "tm_col" => "Colorado Avalanche",
        "tm_vgk" => "Vegas Golden Knights",
        "tm_tor" => "Toronto Maple Leafs",
        "tm_mtl" => "Montreal Canadiens",
        _ => "Team",
    }
}

fn abbr_of_team_id(id: &str) -> Option<&'static str> {
    if id == "tm_bos_nba" {
        return Some("BOS-NBA");
    }
    GAMES
        .iter()
        .find_map(|g| [g.2.0, g.3.0].into_iter().find(|a| format!("tm_{}", a.to_lowercase()) == id && !(g.1 == League::Nba && *a == "BOS")))
}

// ---------------------------------------------------------------- Games

/// One scripted Play: segment, home side, significance, type, text, score after, Players, detail.
struct P(&'static str, bool, Significance, &'static str, &'static str, (u32, u32), &'static [(&'static str, &'static str)], Value);

fn mlb_script() -> Vec<P> {
    use Significance::*;
    let pitch = |n: i64, t: &str, mph: f64, call: &str, s: bool, b: bool, ip: bool, px: f64, pz: f64, balls: i64, strikes: i64| {
        json!({ "number": n, "type": t, "typeCode": null, "mph": mph, "call": call, "isStrike": s, "isBall": b, "isInPlay": ip,
                "px": px, "pz": pz, "zone": null, "zoneTop": 3.45, "zoneBottom": 1.55, "balls": balls, "strikes": strikes })
    };
    let mlb = |extra: Value| {
        let mut d = json!({ "league": "mlb" });
        if let (Some(d), Some(e)) = (d.as_object_mut(), extra.as_object()) {
            d.extend(e.clone());
        }
        d
    };
    vec![
        P(
            "TOP 1",
            false,
            Scoring,
            "home-run",
            "Aaron Judge homers (41) on a fly ball to left center field. 412 ft.",
            (1, 0),
            &[("pl_judge", "batter"), ("pl_crochet", "pitcher")],
            mlb(json!({ "event": "Home Run", "rbi": 1, "outs": 1, "basesBefore": { "first": null, "second": null, "third": null },
                      "basesAfter": { "first": null, "second": null, "third": null },
                      "pitches": [pitch(1, "Sweeper", 84.2, "Ball", false, true, false, 1.1, 1.6, 1, 0), pitch(2, "Four-Seam Fastball", 97.0, "In play, run(s)", false, false, true, -0.2, 2.9, 1, 0)],
                      "hit": { "exitVelocity": 109.8, "launchAngle": 27.0, "distance": 412, "trajectory": "fly_ball" } })),
        ),
        P(
            "BOT 2",
            true,
            Scoring,
            "single",
            "Trevor Story singles on a line drive to center. Casas scores.",
            (1, 1),
            &[("pl_story", "batter"), ("pl_cole", "pitcher"), ("pl_casas", "runner")],
            mlb(json!({ "event": "Single", "rbi": 1, "outs": 2, "basesBefore": { "first": null, "second": "Casas", "third": null },
                      "basesAfter": { "first": "Story", "second": null, "third": null } })),
        ),
        P(
            "TOP 3",
            false,
            Routine,
            "",
            "Anthony Volpe grounds out, second baseman to first.",
            (1, 1),
            &[("pl_volpe", "batter")],
            mlb(json!({ "event": "Groundout", "outs": 1 })),
        ),
        P(
            "TOP 4",
            false,
            Scoring,
            "home-run",
            "Giancarlo Stanton homers (22) to left. Soto scores.",
            (3, 1),
            &[("pl_stanton", "batter"), ("pl_crochet", "pitcher"), ("pl_soto", "runner")],
            mlb(json!({ "event": "Home Run", "rbi": 2, "outs": 0, "basesBefore": { "first": "Soto", "second": null, "third": null },
                      "basesAfter": { "first": null, "second": null, "third": null },
                      "hit": { "exitVelocity": 114.1, "launchAngle": 24.0, "distance": 441, "trajectory": "fly_ball" } })),
        ),
        P(
            "BOT 5",
            true,
            Scoring,
            "sac-fly",
            "Rafael Devers out on a sacrifice fly to right. Duran scores.",
            (3, 2),
            &[("pl_devers", "batter"), ("pl_duran", "runner")],
            mlb(json!({ "event": "Sac Fly", "rbi": 1, "outs": 2 })),
        ),
        P(
            "BOT 6",
            true,
            Scoring,
            "home-run",
            "Jarren Duran homers (17) on a line drive to right. 389 ft.",
            (3, 3),
            &[("pl_duran", "batter"), ("pl_cole", "pitcher")],
            mlb(
                json!({ "event": "Home Run", "rbi": 1, "outs": 1, "hit": { "exitVelocity": 104.0, "launchAngle": 19.0, "distance": 389, "trajectory": "line_drive" } }),
            ),
        ),
        P(
            "TOP 7",
            false,
            Scoring,
            "single",
            "Juan Soto singles to right. Judge scores.",
            (4, 3),
            &[("pl_soto", "batter"), ("pl_judge", "runner")],
            mlb(json!({ "event": "Single", "rbi": 1, "outs": 1 })),
        ),
        // The feed's Devers double (mock-3), with its pitches.
        P(
            "mock-3",
            true,
            Scoring,
            "double",
            "",
            (4, 5),
            &[("pl_devers", "batter"), ("pl_cole", "pitcher")],
            mlb(json!({ "event": "Double", "rbi": 2, "outs": 1, "basesBefore": { "first": "Duran", "second": "Story", "third": null },
                      "basesAfter": { "first": null, "second": "Devers", "third": null },
                      "pitches": [pitch(1, "Four-Seam Fastball", 95.1, "Ball", false, true, false, -1.05, 2.3, 1, 0),
                                  pitch(2, "Slider", 87.9, "Called Strike", true, false, false, 0.12, 2.6, 1, 1),
                                  pitch(3, "Slider", 88.4, "Foul", true, false, false, 0.62, 1.7, 1, 2),
                                  pitch(4, "Knuckle Curve", 82.0, "Ball", false, true, false, 0.3, 0.9, 2, 2),
                                  pitch(5, "Four-Seam Fastball", 96.4, "In play, run(s)", false, false, true, 0.31, 2.1, 2, 2)],
                      "hit": { "exitVelocity": 102.4, "launchAngle": 18.0, "distance": 398, "trajectory": "line_drive" } })),
        ),
        P(
            "mock-9",
            false,
            Routine,
            "",
            "",
            (4, 5),
            &[("pl_judge", "batter"), ("pl_crochet", "pitcher")],
            mlb(json!({ "event": "Strikeout", "outs": 1 })),
        ),
        P(
            "mock-17",
            true,
            Notable,
            "",
            "",
            (4, 5),
            &[("pl_duran", "runner")],
            mlb(json!({ "event": "Stolen Base 2B", "outs": 1, "reviewed": true })),
        ),
    ]
}

fn nfl_script() -> Vec<P> {
    use Significance::*;
    let nfl = |yards: i64, before: &str, after: &str, drive: i64, result: Option<&str>| {
        json!({ "league": "nfl", "yards": yards, "before": before, "after": after,
                "drive": { "number": drive, "description": null, "result": result } })
    };
    vec![
        P(
            "Q1 11:20",
            true,
            Scoring,
            "field-goal",
            "Tyler Bass 46 yard field goal is GOOD.",
            (0, 3),
            &[("pl_bass", "kicker")],
            nfl(0, "4th & 6 at KC 28", "Kickoff", 1, Some("Field goal")),
        ),
        P(
            "Q1 4:02",
            false,
            Scoring,
            "touchdown",
            "P. Mahomes pass deep middle to T. Kelce for 24 yards, TOUCHDOWN.",
            (7, 3),
            &[("pl_mahomes", "passer"), ("pl_kelce", "receiver"), ("pl_milano", "tackler")],
            nfl(24, "2nd & 8 at BUF 24", "Touchdown", 2, Some("Touchdown")),
        ),
        P(
            "Q2 9:45",
            true,
            Scoring,
            "touchdown",
            "J. Allen up the middle for 2 yards, TOUCHDOWN.",
            (7, 10),
            &[("pl_allen", "rusher")],
            nfl(2, "1st & Goal at KC 2", "Touchdown", 3, Some("Touchdown")),
        ),
        P(
            "Q2 0:04",
            false,
            Scoring,
            "field-goal",
            "Harrison Butker 52 yard field goal is GOOD.",
            (10, 10),
            &[("pl_butker", "kicker")],
            nfl(0, "4th & 3 at BUF 34", "Kickoff", 4, Some("Field goal")),
        ),
        P(
            "Q3 13:10",
            true,
            Scoring,
            "touchdown",
            "J. Allen pass short right to K. Shakir for 31 yards, TOUCHDOWN.",
            (10, 17),
            &[("pl_allen", "passer"), ("pl_shakir", "receiver")],
            nfl(31, "3rd & 4 at KC 31", "Touchdown", 5, Some("Touchdown")),
        ),
        P(
            "mock-1",
            false,
            Routine,
            "",
            "",
            (10, 17),
            &[("pl_pacheco", "rusher"), ("pl_milano", "tackler")],
            nfl(4, "1st & 10 at KC 37", "2nd & 6 at KC 41", 6, None),
        ),
        P(
            "Q3 10:15",
            false,
            Scoring,
            "touchdown",
            "I. Pacheco left tackle for 7 yards, TOUCHDOWN.",
            (17, 17),
            &[("pl_pacheco", "rusher")],
            nfl(7, "1st & Goal at BUF 7", "Touchdown", 6, Some("Touchdown")),
        ),
        P(
            "mock-10",
            true,
            Notable,
            "",
            "",
            (17, 17),
            &[("pl_allen", "passer"), ("pl_jones", "tackler")],
            json!({ "league": "nfl", "yards": -6, "before": "2nd & 7 at BUF 34", "after": "3rd & 13 at BUF 28", "isTurnover": false,
                  "drive": { "number": 7, "description": null, "result": null } }),
        ),
        P(
            "Q3 9:02",
            true,
            Scoring,
            "field-goal",
            "Tyler Bass 49 yard field goal is GOOD.",
            (17, 20),
            &[("pl_bass", "kicker")],
            nfl(0, "4th & 13 at KC 31", "Kickoff", 7, Some("Field goal")),
        ),
        P(
            "mock-18",
            false,
            Routine,
            "",
            "",
            (17, 20),
            &[("pl_mahomes", "passer"), ("pl_kelce", "receiver"), ("pl_milano", "tackler")],
            nfl(9, "2nd & 7 at BUF 43", "1st & 10 at BUF 34", 8, None),
        ),
    ]
}

fn nhl_script() -> Vec<P> {
    use Significance::*;
    let nhl = |shot: &str, strength: Option<&str>, x: f64, y: f64| json!({ "league": "nhl", "shotType": shot, "strength": strength, "x": x, "y": y, "zone": "O" });
    vec![
        P(
            "1st 14:31",
            false,
            Scoring,
            "goal",
            "Mitch Marner wrist shot (9), assists Matthews, Rielly.",
            (1, 0),
            &[("pl_marner", "scorer"), ("pl_matthews", "assist"), ("pl_montembeault", "goalie")],
            nhl("wrist", None, 74.0, -9.0),
        ),
        P(
            "1st 6:12",
            true,
            Scoring,
            "goal",
            "Cole Caufield snap shot (12), assist Suzuki.",
            (1, 1),
            &[("pl_caufield", "scorer"), ("pl_suzuki", "assist"), ("pl_woll", "goalie")],
            nhl("snap", None, -78.0, 14.0),
        ),
        P(
            "2nd 12:40",
            false,
            Routine,
            "",
            "Nick Suzuki won faceoff against Auston Matthews.",
            (1, 1),
            &[("pl_suzuki", "winner"), ("pl_matthews", "loser")],
            json!({ "league": "nhl", "zone": "N", "x": 0.0, "y": 0.0 }),
        ),
        P(
            "2nd 3:05",
            false,
            Scoring,
            "goal",
            "William Nylander backhand (17), assist Marner.",
            (2, 1),
            &[("pl_nylander", "scorer"), ("pl_marner", "assist"), ("pl_montembeault", "goalie")],
            nhl("backhand", None, 82.0, 4.0),
        ),
        P(
            "mock-16",
            false,
            Notable,
            "",
            "",
            (2, 1),
            &[("pl_slafkovsky", "penalized"), ("pl_marner", "drew penalty")],
            json!({ "league": "nhl", "penalty": { "infraction": "Tripping", "minutes": 2 }, "zone": "D", "x": 60.0, "y": 30.0 }),
        ),
        P(
            "mock-8",
            false,
            Scoring,
            "goal",
            "",
            (3, 1),
            &[("pl_matthews", "scorer"), ("pl_nylander", "assist"), ("pl_montembeault", "goalie")],
            json!({ "league": "nhl", "shotType": "wrist", "strength": "power play", "x": 69.0, "y": -12.0, "zone": "O",
                  "shotsOnGoal": { "away": 31, "home": 22 } }),
        ),
    ]
}

fn nba_script() -> Vec<P> {
    use Significance::*;
    let shot = |pts: i64, kind: &str, x: f64, y: f64| json!({ "league": "nba", "type": kind, "points": pts, "shot": true, "x": x, "y": y });
    let mut v = vec![];
    // A quarter-by-quarter run of baskets for the flow chart (no dots in basketball).
    let mut a = 0u32;
    let mut h = 0u32;
    for (q, (da, dh)) in [(1, (24u32, 27u32)), (2, (28, 25)), (3, (26, 24))] {
        for step in 0..6u32 {
            a += da / 6 + u32::from(step < da % 6);
            h += dh / 6 + u32::from(step < dh % 6);
            let seg: &'static str = Box::leak(format!("Q{q} {}:{:02}", 11 - step * 2, 24 + step).into_boxed_str());
            v.push(P(
                seg,
                step % 2 == 1,
                Routine,
                "",
                if step % 2 == 1 { "Jalen Brunson pull-up jumper." } else { "Jayson Tatum step-back jumper." },
                (a, h),
                if step % 2 == 1 { &[("pl_brunson", "shooter")] } else { &[("pl_tatum", "shooter")] },
                shot(2, "Jump Shot", 10.0, 14.0),
            ));
        }
    }
    v.push(P(
        "mock-6",
        true,
        Routine,
        "",
        "",
        (96, 98),
        &[("pl_hart", "rebounder")],
        json!({ "league": "nba", "type": "Offensive Rebound" }),
    ));
    v.push(P("mock-13", false, Notable, "", "", (101, 100), &[("pl_tatum", "shooter")], shot(2, "Driving Layup", 1.0, 2.0)));
    v.push(P(
        "mock-19",
        true,
        Scoring,
        "",
        "",
        (101, 103),
        &[("pl_brunson", "shooter"), ("pl_hart", "assist")],
        shot(3, "Pull-up Jump Shot", -18.0, 20.0),
    ));
    v
}

fn script(game_id: &str) -> Option<Vec<P>> {
    match game_id {
        "gm_nyy_bos" => Some(mlb_script()),
        "gm_kc_buf" => Some(nfl_script()),
        "gm_tor_mtl" => Some(nhl_script()),
        "gm_bos_nyk" => Some(nba_script()),
        _ => None,
    }
}

fn iso_ago(mins: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(mins)).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// A demo Game's every Play, in order: its script (the feed's Plays slotted in by id, with their
/// Players and detail), else just the feed's.
pub fn game_items(g: &GameSummary) -> Vec<TimelineItem> {
    let feed: Vec<TimelineItem> = items().into_iter().filter(|i| i.game_id == g.id).collect();
    let Some(script) = script(&g.id) else {
        let mut v = feed;
        v.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
        return v;
    };
    let n = script.len() as i64;
    let mut out = vec![];
    for (i, P(seg, home, sig, kind, desc, (a, h), players, detail)) in script.into_iter().enumerate() {
        let players: Vec<Player> = players.iter().map(|(id, role)| tp(id, role)).collect();
        let mut it = match feed.iter().find(|f| f.id == seg) {
            Some(f) => f.clone(),
            None => TimelineItem {
                id: format!("{}~{i}", g.id),
                game_id: g.id.clone(),
                league: g.league,
                sports_day: SPORTS_DAY.into(),
                kind: ItemKind::Play,
                side: Some(if home { Side::Home } else { Side::Away }),
                sequence: 0.0,
                occurred_at: iso_ago(20 + (n - i as i64) * 9),
                segment_label: seg.into(),
                score: Score { away: a as f64, home: h as f64 },
                away_team: g.away_team.clone(),
                home_team: g.home_team.clone(),
                description: desc.into(),
                play_type: (!kind.is_empty()).then(|| kind.into()),
                significance: Some(sig),
                milestone: None,
                status: ItemStatus::Active,
                revised_at: None,
                revised_facts: vec![],
                overturn_of: None,
                players: vec![],
                headline: None,
                summary: None,
                detail: None,
                reactions: None,
                stakes: None,
            },
        };
        it.sequence = i as f64 + 1.0;
        it.players = players;
        it.detail = serde_json::from_value(detail).ok();
        out.push(it);
    }
    // Feed Plays the script leaves out (overturned goals) keep their place at the end.
    for f in feed {
        if !out.iter().any(|o| o.id == f.id) {
            let mut f = f;
            f.sequence = out.len() as f64 + 1.0;
            out.push(f);
        }
    }
    out
}

fn row(id: &str, note: Option<&str>, values: Value) -> Value {
    let name = person(id).map(|p| p.1).unwrap_or(id);
    json!({ "player": { "id": id, "name": name }, "note": note, "sub": false, "values": values })
}

/// A demo Game's box score: linescore, stat tables and (where the Source gives them) team totals.
fn box_score(g: &GameSummary) -> Option<Value> {
    let (a, h) = (&g.away_team.abbreviation, &g.home_team.abbreviation);
    Some(match g.id.as_str() {
        "gm_nyy_bos" => json!({
            "linescore": { "segments": ["1","2","3","4","5","6","7","8","9"],
                "away": [1,0,0,2,0,0,1,0,null], "home": [0,1,0,0,1,1,2,null,null],
                "totalColumns": ["R","H","E"], "awayTotals": [4,8,0], "homeTotals": [5,9,1] },
            "tables": [
                { "side": "away", "title": format!("{a} Batting"), "columns": ["AB","R","H","RBI","BB","K","AVG"], "rows": [
                    row("pl_volpe", Some("SS"), json!([4,0,1,0,0,1,".251"])), row("pl_soto", Some("LF"), json!([3,1,2,1,1,0,".288"])),
                    row("pl_judge", Some("RF"), json!([4,2,2,1,0,2,".322"])), row("pl_stanton", Some("DH"), json!([4,1,1,2,0,1,".247"])) ] },
                { "side": "away", "title": format!("{a} Pitching"), "columns": ["IP","H","R","ER","BB","K"], "rows": [
                    row("pl_cole", None, json!(["6.1",7,4,4,2,7])) ] },
                { "side": "home", "title": format!("{h} Batting"), "columns": ["AB","R","H","RBI","BB","K","AVG"], "rows": [
                    row("pl_duran", Some("CF"), json!([4,2,2,1,0,1,".285"])), row("pl_story", Some("SS"), json!([3,2,1,1,1,1,".262"])),
                    row("pl_devers", Some("3B"), json!([3,0,2,3,1,0,".279"])), row("pl_casas", Some("1B"), json!([4,1,1,0,0,2,".240"])) ] },
                { "side": "home", "title": format!("{h} Pitching"), "columns": ["IP","H","R","ER","BB","K"], "rows": [
                    row("pl_crochet", None, json!(["7.0",6,4,4,1,9])) ] }
            ] }),
        "gm_kc_buf" => json!({
            "linescore": { "segments": ["1","2","3","4"], "away": [7,3,7,null], "home": [3,7,10,null],
                "totalColumns": ["T"], "awayTotals": [17], "homeTotals": [20] },
            "tables": [
                { "side": "away", "title": format!("{a} Passing"), "columns": ["C/ATT","YDS","TD","INT"], "rows": [row("pl_mahomes", None, json!(["18/27",214,1,0]))] },
                { "side": "away", "title": format!("{a} Rushing"), "columns": ["CAR","YDS","TD","LONG"], "rows": [
                    row("pl_pacheco", None, json!([14,61,1,12])), row("pl_mahomes", None, json!([4,22,0,11])) ] },
                { "side": "away", "title": format!("{a} Receiving"), "columns": ["REC","YDS","TD","LONG"], "rows": [
                    row("pl_kelce", None, json!([7,88,1,24])), row("pl_rice", None, json!([5,71,0,19])) ] },
                { "side": "home", "title": format!("{h} Passing"), "columns": ["C/ATT","YDS","TD","INT"], "rows": [row("pl_allen", None, json!(["20/30",241,1,0]))] },
                { "side": "home", "title": format!("{h} Rushing"), "columns": ["CAR","YDS","TD","LONG"], "rows": [
                    row("pl_cook", None, json!([15,72,0,18])), row("pl_allen", None, json!([6,39,1,14])) ] },
                { "side": "home", "title": format!("{h} Receiving"), "columns": ["REC","YDS","TD","LONG"], "rows": [
                    row("pl_shakir", None, json!([6,92,1,31])), row("pl_kincaid", None, json!([4,40,0,15])) ] }
            ],
            "teamStats": [
                { "label": "Total yards", "away": "297", "home": "352" }, { "label": "Passing yards", "away": "214", "home": "241" },
                { "label": "Rushing yards", "away": "83", "home": "111" }, { "label": "1st downs", "away": "17", "home": "20" },
                { "label": "3rd down", "away": "5-11", "home": "6-12", "compare": "rate" },
                { "label": "Turnovers", "away": "0", "home": "1", "lower": true },
                { "label": "Penalties", "away": "4-35", "home": "6-50", "compare": "first", "lower": true },
                { "label": "Possession", "away": "19:42", "home": "18:16", "compare": "clock" }
            ] }),
        "gm_tor_mtl" => json!({
            "linescore": { "segments": ["1","2","3"], "away": [1,1,1], "home": [1,0,0],
                "totalColumns": ["G","SOG"], "awayTotals": [3,31], "homeTotals": [1,22] },
            "tables": [
                { "side": "away", "title": format!("{a} Skaters"), "columns": ["G","A","P","+/-","SOG","HIT","PIM","TOI"], "rows": [
                    row("pl_matthews", Some("C"), json!([1,1,2,1,6,1,0,"19:42"])), row("pl_marner", Some("RW"), json!([1,2,3,2,4,0,0,"20:11"])),
                    row("pl_nylander", Some("RW"), json!([1,1,2,1,5,2,0,"18:30"])) ] },
                { "side": "away", "title": format!("{a} Goalies"), "columns": ["SA","SV","GA","SV%"], "rows": [row("pl_woll", None, json!([22,21,1,".955"]))] },
                { "side": "home", "title": format!("{h} Skaters"), "columns": ["G","A","P","+/-","SOG","HIT","PIM","TOI"], "rows": [
                    row("pl_suzuki", Some("C"), json!([0,1,1,0,3,1,0,"19:55"])), row("pl_caufield", Some("RW"), json!([1,0,1,-1,5,0,0,"17:20"])),
                    row("pl_slafkovsky", Some("LW"), json!([0,0,0,-2,2,4,2,"16:48"])) ] },
                { "side": "home", "title": format!("{h} Goalies"), "columns": ["SA","SV","GA","SV%"], "rows": [row("pl_montembeault", None, json!([31,28,3,".903"]))] }
            ] }),
        "gm_bos_nyk" => json!({
            "linescore": { "segments": ["1","2","3","4"], "away": [24,28,26,23], "home": [27,25,24,27],
                "totalColumns": ["T"], "awayTotals": [101], "homeTotals": [103] },
            "tables": [
                { "side": "away", "title": format!("{a} Players"), "columns": ["MIN","PTS","REB","AST","FG","3PT"], "rows": [
                    row("pl_tatum", Some("SF"), json!(["38",29,8,5,"11-22","3-8"])), row("pl_brown", Some("SG"), json!(["36",24,6,3,"9-19","2-6"])),
                    row("pl_white", Some("PG"), json!(["33",14,4,7,"5-11","4-8"])) ] },
                { "side": "home", "title": format!("{h} Players"), "columns": ["MIN","PTS","REB","AST","FG","3PT"], "rows": [
                    row("pl_brunson", Some("PG"), json!(["39",31,3,9,"11-23","4-9"])), row("pl_hart", Some("SG"), json!(["37",12,13,6,"5-9","1-3"])),
                    row("pl_towns", Some("C"), json!(["35",22,11,2,"8-15","3-6"])) ] }
            ],
            "teamStats": [
                { "label": "Field goals", "away": "38-84", "home": "39-81", "compare": "rate" },
                { "label": "3-pointers", "away": "12-33", "home": "13-31", "compare": "rate" },
                { "label": "Rebounds", "away": "41", "home": "46" }, { "label": "Assists", "away": "22", "home": "25" },
                { "label": "Turnovers", "away": "11", "home": "9", "lower": true }
            ] }),
        _ => return None,
    })
}

/// A demo Game's typed Situation (the slate's `text` stays for the Timeline's words).
fn situation(g: &mut GameSummary) {
    let Some(sit) = g.situation.as_mut() else { return };
    let typed = match g.id.as_str() {
        "gm_nyy_bos" => json!({ "league": "mlb", "outs": 1, "balls": 2, "strikes": 1, "onFirst": false, "onSecond": true, "onThird": false,
                                "batter": "Rafael Devers", "pitcher": "Gerrit Cole" }),
        "gm_lad_sf" => json!({ "league": "mlb", "outs": 0, "balls": 0, "strikes": 0 }),
        "gm_bos_nyk" => json!({ "league": "nba", "onCourt": ["pl_tatum", "pl_brown", "pl_white", "pl_brunson", "pl_hart", "pl_towns"] }),
        "gm_lal_den" => json!({ "league": "nba" }),
        "gm_kc_buf" => json!({ "league": "nfl", "downDistance": "2nd & 7 at BUF 34", "possession": "KC" }),
        "gm_phi_dal" => json!({ "league": "nfl", "downDistance": "3rd & 2 at DAL 41", "possession": "DAL" }),
        "gm_col_vgk" => json!({ "league": "nhl", "strength": "5 on 5", "intermission": false }),
        "gm_tor_mtl" => json!({ "league": "nhl", "strength": "TOR power play (5 on 4)", "intermission": false }),
        _ => return,
    };
    sit.detail = serde_json::from_value(typed).ok().map(Box::new);
}

/// What a demo Game costs on Kalshi.
fn kalshi() -> R<crate::api::GameKalshi> {
    decode(json!({
        "url": "https://kalshi.com/markets/kxnbagame/boston-vs-new-york/KXNBAGAME-26DEC28BOSNYK",
        "winner": { "away": 0.41, "home": 0.6 },
        "spread": { "away": { "line": 3.5, "price": 0.51 }, "home": { "line": -3.5, "price": 0.5 } },
        "total": { "line": 224.5, "over": 0.49, "under": 0.52 },
    }))
}

/// A demo Game that hasn't started, with its preview: `gm_next_bos_nyk` is `gm_bos_nyk`, to come.
fn next_game(id: &str, source: &str) -> R<GameDetail> {
    let mut g = games().into_iter().find(|g| g.id.strip_prefix("gm_") == Some(source)).ok_or_else(|| not_found("Game"))?;
    (g.id, g.status, g.starts_at) = (id.into(), "scheduled".into(), "2026-12-29T00:30:00Z".into());
    (g.score, g.situation, g.stakes) = (Score { away: 0.0, home: 0.0 }, None, None);
    let form = |s: &str| s.chars().map(|c| json!({ "result": c.to_string(), "text": "" })).collect::<Vec<_>>();
    let who =
        |id: &str, name: &str, value: &str| json!({ "playerId": id, "name": name, "headshotUrl": super::headshot_url(id), "value": value });
    let preview = decode(json!({
        "venue": "Madison Square Garden, New York", "channels": ["ESPN", "NBA League Pass"], "line": "NYK −3.5", "overUnder": 224.5,
        "homeChance": 0.62, "series": "BOS leads series 1–0",
        "away": { "record": "21–9", "venueRecord": "9–6", "form": form("WWLWW"),
                  "injuries": [{ "name": "Derrick White", "position": "G", "status": "Questionable" }] },
        "home": { "record": "19–12", "venueRecord": "12–4", "form": form("LWLLW"),
                  "injuries": [{ "name": "Josh Hart", "position": "G", "status": "Day to day" },
                               { "name": "Karl-Anthony Towns", "position": "C", "status": "Out" }] },
        "leaders": [
            { "label": "Points", "away": who("pl_tatum", "Jayson Tatum", "27.4"), "home": who("pl_brunson", "Jalen Brunson", "28.1") },
            { "label": "Assists", "away": who("pl_white", "Derrick White", "5.2"), "home": who("pl_brunson", "Jalen Brunson", "7.0") },
            { "label": "Rebounds", "away": who("pl_tatum", "Jayson Tatum", "8.6"), "home": who("pl_towns", "Karl-Anthony Towns", "12.3") },
        ],
    }))?;
    Ok(GameDetail { game: g, box_score: None, items: vec![], preview: Some(preview), kalshi: Some(kalshi()?) })
}

/// A demo Game in full, as `/games/{id}` answers it (and Finals opened from a Team's schedule).
pub fn game(id: &str) -> R<GameDetail> {
    if let Some(source) = id.strip_prefix("gm_final_") {
        return final_game(source);
    }
    if let Some(source) = id.strip_prefix("gm_next_") {
        return next_game(id, source);
    }
    let mut g = games().into_iter().find(|g| g.id == id).ok_or_else(|| not_found("Game"))?;
    situation(&mut g);
    let items = game_items(&g);
    let box_score = match box_score(&g) {
        Some(b) => Some(decode(b)?),
        None => None,
    };
    Ok(GameDetail { game: g, box_score, items, preview: None, kalshi: Some(kalshi()?) })
}

/// A past Final from a Team's schedule (`gm_final_<sourceGameId>`).
fn final_game(source: &str) -> R<GameDetail> {
    let (team_id, n) = source.rsplit_once('-').ok_or_else(|| not_found("Game"))?;
    let page = team_page(team_id)?;
    let tg = page.games.iter().find(|g| g.source_game_id == source).ok_or_else(|| not_found("Game"))?;
    let me = TeamRef {
        id: page.team.id.clone(),
        abbreviation: page.team.abbreviation.clone(),
        logo_url: page.team.logo_url.clone(),
        colors: page.team.colors.clone(),
        rank: None,
        conference: None,
        name: Some(page.team.name.clone()),
    };
    let them = TeamRef {
        id: tg.opponent.id.clone().unwrap_or_else(|| format!("tm_x{n}")),
        abbreviation: tg.opponent.abbreviation.clone(),
        logo_url: tg.opponent.logo_url.clone(),
        colors: None,
        rank: None,
        conference: None,
        name: Some(tg.opponent.name.clone()),
    };
    let (away, home) = if tg.home { (them, me) } else { (me, them) };
    let (sa, sh) = if tg.home { (tg.score.opponent, tg.score.team) } else { (tg.score.team, tg.score.opponent) };
    let game = GameSummary {
        id: format!("gm_final_{source}"),
        league: page.team.league,
        sports_day: tg.sports_day.clone(),
        status: "final".into(),
        starts_at: tg.starts_at.clone(),
        away_team: away.clone(),
        home_team: home.clone(),
        score: Score { away: sa as f64, home: sh as f64 },
        situation: None,
        stakes: None,
    };
    let quarters = |t: i64| {
        let q = t / 4;
        json!([q, q + t % 4, q, q])
    };
    let mut steps = vec![];
    let (mut a, mut h) = (0i64, 0i64);
    for (q, (da, dh)) in [(1, (sa / 4, sh / 4)), (2, (sa / 4 + sa % 4, sh / 4 + sh % 4)), (3, (sa / 4, sh / 4)), (4, (sa / 4, sh / 4))] {
        if da > 0 {
            a += da;
            steps.push((q, Side::Away, a, h));
        }
        if dh > 0 {
            h += dh;
            steps.push((q, Side::Home, a, h));
        }
    }
    let items = steps
        .into_iter()
        .enumerate()
        .map(|(i, (q, side, a, h))| TimelineItem {
            id: format!("{}~{i}", game.id),
            game_id: game.id.clone(),
            league: game.league,
            sports_day: game.sports_day.clone(),
            kind: ItemKind::Play,
            side: Some(side),
            sequence: i as f64 + 1.0,
            occurred_at: game.starts_at.clone(),
            segment_label: format!("Q{q} {}:00", 12 - i % 10),
            score: Score { away: a as f64, home: h as f64 },
            away_team: away.clone(),
            home_team: home.clone(),
            description: format!("{} score.", if side == Side::Away { &away.abbreviation } else { &home.abbreviation }),
            play_type: Some("touchdown".into()),
            significance: Some(Significance::Scoring),
            milestone: None,
            status: ItemStatus::Active,
            revised_at: None,
            revised_facts: vec![],
            overturn_of: None,
            players: vec![],
            headline: None,
            summary: None,
            detail: None,
            reactions: None,
            stakes: None,
        })
        .collect();
    let b = json!({ "linescore": { "segments": ["1","2","3","4"], "away": quarters(sa), "home": quarters(sh),
                    "totalColumns": ["T"], "awayTotals": [sa], "homeTotals": [sh] }, "tables": [] });
    Ok(GameDetail { game, box_score: Some(decode(b)?), items, preview: None, kalshi: None })
}

// ---------------------------------------------------------------- Play

pub fn play(id: &str) -> R<PlayView> {
    let game_id = items()
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| i.game_id)
        .or_else(|| id.split_once('~').map(|(g, _)| g.to_string()))
        .ok_or_else(|| not_found("Play"))?;
    let detail = game(&game_id)?;
    let item = detail.items.iter().find(|i| i.id == id).cloned().ok_or_else(|| not_found("Play"))?;
    let players = item
        .players
        .iter()
        .map(|p| {
            let team = person(&p.id).and_then(|(_, _, t, _)| team_of(t)).map(|t| t.0);
            let lines = if item.league == League::Mlb { mlb_line(&p.id, &p.role) } else { vec![] };
            crate::api::plays::PlayPlayer { player: p.clone(), lines, headshot_url: super::headshot_url(&p.id), team }
        })
        .collect();
    Ok(PlayView { item, game: detail.game, players })
}

fn mlb_line(id: &str, role: &str) -> Vec<String> {
    if role == "pitcher" {
        return vec![
            match id {
                "pl_cole" => "5.1 IP, 6 H, 3 R, 2 BB, 7 K, 92 P",
                _ => "6.0 IP, 5 H, 4 R, 1 BB, 8 K, 98 P",
            }
            .into(),
        ];
    }
    vec![
        match id {
            "pl_devers" => "2-3, 2B, 3 RBI, BB",
            "pl_judge" => "2-4, HR, RBI, 2 K",
            "pl_duran" => "2-3, HR, SB",
            _ => "1-3",
        }
        .into(),
    ]
}

// ---------------------------------------------------------------- Player

fn profile(id: &str) -> R<Value> {
    let (_, name, abbr, pos) = person(id).ok_or_else(|| not_found("Player"))?;
    let (team, _, league) = team_of(abbr).ok_or_else(|| not_found("Player"))?;
    Ok(json!({ "id": id, "name": name, "league": league, "position": pos, "headshotUrl": super::headshot_url(id), "team": team }))
}

fn plays_of(id: &str) -> Vec<TimelineItem> {
    let Some((_, _, abbr, _)) = person(id) else { return vec![] };
    let Some((_, game_id, _)) = team_of(abbr) else { return vec![] };
    let mut v: Vec<TimelineItem> =
        game(game_id).map(|d| d.items).unwrap_or_default().into_iter().filter(|i| i.players.iter().any(|p| p.id == id)).collect();
    v.reverse();
    v
}

pub fn player_screen(id: &str) -> R<PlayerScreen> {
    let p = profile(id)?;
    let name = p["name"].as_str().unwrap_or_default().to_string();
    let last = name.split(' ').next_back().unwrap_or_default().to_string();
    let preds: Vec<crate::api::accounts::Prediction> = predictions()
        .map(|(p, _)| p.predictions)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.status == "open" && p.legs.iter().any(|l| l.player_name.as_deref() == Some(name.as_str()) || l.title.contains(&last)))
        .collect();
    let league = super::league_json();
    let mut fantasy = vec![];
    for side in ["mine", "opponent"] {
        let team = &league["matchup"][side];
        for pl in team["lineup"].as_array().into_iter().flatten().filter(|pl| pl["name"].as_str() == Some(name.as_str())) {
            fantasy.push(json!({
                "league": { "id": league["id"], "sport": league["sport"], "provider": league["provider"], "name": league["name"], "teamName": league["teamName"] },
                "side": side, "team": team["name"], "player": pl
            }));
        }
    }
    let rosters: Vec<Value> =
        fantasy.iter().map(|e| json!({ "league": e["league"], "team": e["team"], "mine": e["side"] == "mine" })).collect();
    let items = plays_of(id);
    let next = items.last().map(|i| i.occurred_at.clone());
    let mut screen: PlayerScreen = decode(json!({ "player": p, "items": items, "nextBefore": next, "predictions": [], "fantasy": fantasy,
            "rosters": { "teams": rosters, "unread": [] } }))?;
    screen.predictions = preds;
    Ok(screen)
}

/// The next page: yesterday's Plays, then the end.
pub fn player_plays(id: &str, before: &str) -> R<PlayerPage> {
    let p = profile(id)?;
    let mut items = plays_of(id);
    let Some(template) = items.pop() else {
        return decode(json!({ "player": p, "items": [], "nextBefore": null }));
    };
    let yesterday =
        chrono::NaiveDate::parse_from_str(SPORTS_DAY, "%Y-%m-%d").map(|d| (d - chrono::Duration::days(1)).to_string()).unwrap_or_default();
    let earlier: Vec<TimelineItem> = (0..2)
        .map(|i| {
            let mut it = template.clone();
            it.id = format!("{id}~prev{i}");
            it.sports_day = yesterday.clone();
            it.occurred_at = format!("{yesterday}T2{}:15:00.000Z", 2 - i);
            it.description =
                format!("{} {}", p["name"].as_str().unwrap_or_default(), if i == 0 { "scores late." } else { "with the opener." });
            it.significance = Some(Significance::Scoring);
            it
        })
        .filter(|it| it.occurred_at.as_str() < before)
        .collect();
    decode(json!({ "player": p, "items": earlier, "nextBefore": null }))
}

pub fn player_detail(id: &str) -> R<PlayerDetail> {
    let (_, name, abbr, _) = person(id).ok_or_else(|| not_found("Player"))?;
    let (_, game_id, league) = team_of(abbr).ok_or_else(|| not_found("Player"))?;
    let g = game(game_id)?;
    let (season, form_label, avg, values, lines): (Value, &str, f64, [f64; 5], [&str; 5]) = match league {
        League::Mlb => (
            json!({ "title": "2026 Batting", "stats": [{"label":"AVG","value":".279"},{"label":"HR","value":"31"},{"label":"RBI","value":"104"},{"label":"OPS","value":".871"}] }),
            "TB",
            1.9,
            [3.0, 0.0, 4.0, 1.0, 2.0],
            [
                "4 AB · 1 R · 2 H · 1 2B · 0 HR",
                "3 AB · 0 R · 0 H · 0 2B · 0 HR",
                "4 AB · 2 R · 2 H · 0 2B · 1 HR",
                "4 AB · 0 R · 1 H · 0 2B · 0 HR",
                "3 AB · 1 R · 1 H · 1 2B · 0 HR",
            ],
        ),
        League::Nfl => (
            json!({ "title": "2026 Passing", "stats": [{"label":"YDS","value":"3,412","group":"Passing"},{"label":"TD","value":"24","group":"Passing"},{"label":"INT","value":"8","group":"Passing"},{"label":"YDS","value":"301","group":"Rushing"},{"label":"TD","value":"3","group":"Rushing"}] }),
            "Pass yds",
            268.0,
            [312.0, 198.0, 287.0, 244.0, 331.0],
            [
                "24 CMP · 35 ATT · 312 YDS · 3 TD · 0 INT",
                "17 CMP · 30 ATT · 198 YDS · 0 TD · 1 INT",
                "26 CMP · 38 ATT · 287 YDS · 2 TD · 0 INT",
                "21 CMP · 31 ATT · 244 YDS · 1 TD · 0 INT",
                "28 CMP · 39 ATT · 331 YDS · 3 TD · 1 INT",
            ],
        ),
        League::Nhl => (
            json!({ "title": "2026–27 Season", "stats": [{"label":"G","value":"23"},{"label":"A","value":"19"},{"label":"P","value":"42"},{"label":"+/-","value":"+11"}] }),
            "P",
            1.3,
            [2.0, 0.0, 1.0, 3.0, 1.0],
            ["1 G · 1 A · 2 P · 5 S", "0 G · 0 A · 0 P · 3 S", "0 G · 1 A · 1 P · 2 S", "2 G · 1 A · 3 P · 7 S", "1 G · 0 A · 1 P · 4 S"],
        ),
        _ => (
            json!({ "title": "2026–27 Season", "stats": [{"label":"GP","value":"21"},{"label":"MIN","value":"36.4"},{"label":"FG%","value":"46.1"},{"label":"3P%","value":"33.1"},{"label":"FT%","value":"82.4"},{"label":"REB","value":"8.4"},{"label":"AST","value":"5.1"},{"label":"BLK","value":"0.6"},{"label":"STL","value":"1.1"},{"label":"PF","value":"2.0"},{"label":"TO","value":"2.9"},{"label":"PTS","value":"27.9"}] }),
            "PTS",
            27.9,
            [31.0, 22.0, 34.0, 29.0, 25.0],
            [
                "36 MIN · 9 REB · 5 AST · 1 BLK · 1 STL · 11/21 FG · 5/6 FT",
                "38 MIN · 7 REB · 4 AST · 0 BLK · 2 STL · 8/19 FG · 4/4 FT",
                "35 MIN · 11 REB · 6 AST · 1 BLK · 0 STL · 12/20 FG · 6/7 FT",
                "39 MIN · 8 REB · 7 AST · 0 BLK · 1 STL · 10/22 FG · 5/5 FT",
                "34 MIN · 10 REB · 3 AST · 2 BLK · 1 STL · 9/18 FG · 4/6 FT",
            ],
        ),
    };
    let opponents = ["MIA", "CLE", "DEN", "LAC", "PIT"];
    let recent: Vec<Value> = (0..5)
        .map(|i| {
            let won = i % 3 != 1;
            json!({ "date": format!("2026-11-{:02}", 30 - i * 3), "opponent": opponents[i], "home": i % 2 == 0,
                    "result": if won { "W" } else { "L" }, "score": if won { "27-20" } else { "17-24" }, "line": lines[i], "value": values[i] })
        })
        .collect();
    let line: Vec<Value> = box_score(&g.game)
        .and_then(|b| b["tables"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|t| {
            let r = t["rows"].as_array()?.iter().find(|r| r["player"]["id"].as_str() == Some(id))?.clone();
            let title = t["title"].as_str()?.split_once(' ').map(|(_, rest)| rest.to_string())?;
            Some(json!({ "title": title, "columns": t["columns"], "values": r["values"] }))
        })
        .collect();
    decode(json!({
        "overview": {
            "season": season, "recent": recent,
            "form": { "label": form_label, "average": avg, "averageLabel": "Season avg" },
            "next": { "date": "2026-12-08", "opponent": "DEN", "home": true },
            "news": [
                { "headline": format!("{name} shines in a big win"), "published": iso_ago(60 * 20), "url": null },
                { "headline": format!("{name} listed as a full participant in practice"), "published": iso_ago(60 * 70), "url": null }
            ],
            "note": { "headline": format!("{name} is trending up"), "story": "A strong recent run: start with confidence this week." },
            "fantasy": if league == League::Nfl { Value::from("QB3 · 99% owned") } else { Value::Null }
        },
        "game": serde_json::to_value(&g.game).unwrap_or(Value::Null),
        "line": line
    }))
}

// ---------------------------------------------------------------- Standings

/// As they stood on December 27, 2026; the demo's own Teams can be opened.
fn standings(league: League) -> R<crate::api::standings::Standings> {
    let json = match league {
        League::Nba => include_str!("standings-nba.json"),
        League::Nfl => include_str!("standings-nfl.json"),
        League::Nhl => include_str!("standings-nhl.json"),
        League::Mlb => include_str!("standings-mlb.json"),
        League::Cfb => include_str!("standings-cfb.json"),
        League::Cbb => return Err(not_found("League")),
    };
    let mut st: crate::api::standings::Standings = serde_json::from_str(json).expect("the demo's own");
    for t in &mut st.teams {
        let abbr = if league == League::Nba && t.abbreviation == "BOS" { "BOS-NBA" } else { &t.abbreviation };
        t.team_id = team_of(abbr).filter(|x| x.2 == league).map(|x| x.0.id);
    }
    Ok(st)
}

// ---------------------------------------------------------------- Team

pub fn team_page(id: &str) -> R<TeamPage> {
    let abbr = abbr_of_team_id(id).ok_or_else(|| not_found("Team"))?;
    let (t, game_id, league) = team_of(abbr).ok_or_else(|| not_found("Team"))?;
    let today = games().into_iter().find(|g| g.id == game_id).ok_or_else(|| not_found("Team"))?;
    let home = today.home_team.id == t.id;
    let opp = if home { &today.away_team } else { &today.home_team };
    let (mine, theirs) = if home { (today.score.home, today.score.away) } else { (today.score.away, today.score.home) };
    let (mine, theirs) = (mine as i64, theirs as i64);
    // A season of Finals against the slate's other teams of the League (some opened, some not).
    let others: Vec<TeamRef> = games()
        .into_iter()
        .filter(|g| g.league == league)
        .flat_map(|g| [g.away_team, g.home_team])
        .filter(|o| o.abbreviation != t.abbreviation)
        .collect();
    let scale = match league {
        League::Mlb => 1,
        League::Nhl => 1,
        League::Nfl | League::Cfb => 7,
        _ => 20,
    };
    let base = match league {
        League::Nba | League::Cbb => 100,
        League::Nfl | League::Cfb => 10,
        _ => 2,
    };
    let mut games_v = vec![];
    let finals = 12;
    for i in 0..finals {
        let o = &others[i % others.len()];
        let won = !matches!(i % 5, 1 | 3);
        let m = base + (i as i64 * 3) % (2 * scale + 3);
        let (us, them) = if won { (m + 1 + (i as i64 % 3) * scale / 3, m) } else { (m, m + 2 + (i as i64 % 2) * scale / 3) };
        let day = chrono::NaiveDate::parse_from_str(SPORTS_DAY, "%Y-%m-%d").unwrap_or_default()
            - chrono::Duration::days(((finals - i) * 7) as i64);
        games_v.push(json!({
            "sourceGameId": format!("{id}-{i}"), "gameId": null, "sportsDay": day.to_string(), "startsAt": format!("{day}T23:00:00Z"),
            "status": "final", "home": i % 2 == 0,
            "opponent": { "id": if i % 4 == 2 { Value::Null } else { Value::from(o.id.clone()) }, "name": team_name(&o.id), "abbreviation": o.abbreviation, "logoUrl": o.logo_url, "rank": null },
            "score": { "team": us, "opponent": them }, "result": if won { "W" } else { "L" }
        }));
    }
    games_v.push(json!({
        "sourceGameId": format!("{id}-live"), "gameId": game_id, "sportsDay": SPORTS_DAY, "startsAt": today.starts_at,
        "status": "live", "home": home,
        "opponent": { "id": opp.id, "name": team_name(&opp.id), "abbreviation": opp.abbreviation, "logoUrl": opp.logo_url, "rank": null },
        "score": { "team": mine, "opponent": theirs }, "result": null
    }));
    for i in 0..4 {
        let o = &others[(i + 1) % others.len()];
        let day =
            chrono::NaiveDate::parse_from_str(SPORTS_DAY, "%Y-%m-%d").unwrap_or_default() + chrono::Duration::days(7 * (i as i64 + 1));
        games_v.push(json!({
            "sourceGameId": format!("{id}-next{i}"), "gameId": null, "sportsDay": day.to_string(), "startsAt": format!("{day}T18:00:00Z"),
            "status": "scheduled", "home": i % 2 == 1,
            "opponent": { "id": o.id, "name": team_name(&o.id), "abbreviation": o.abbreviation, "logoUrl": o.logo_url, "rank": null },
            "score": { "team": 0, "opponent": 0 }, "result": null
        }));
    }
    let roster: Vec<Value> = PLAYERS
        .iter()
        .filter(|p| p.2 == abbr)
        .map(|p| json!({ "id": p.0, "name": p.1, "position": p.3, "headshotUrl": super::headshot_url(p.0) }))
        .collect();
    let city = team_name(&t.id).split(' ').next_back().unwrap_or_default().to_string();
    let preds: Vec<crate::api::accounts::Prediction> = predictions()
        .map(|(p, _)| p.predictions)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.status == "open" && (p.title.contains(&city) || p.legs.iter().any(|l| l.title.contains(&city_of(&t.id)))))
        .collect();
    let wins = games_v.iter().filter(|g| g["result"] == "W").count();
    let losses = games_v.iter().filter(|g| g["result"] == "L").count();
    let mut page: TeamPage = decode(json!({
        "team": { "id": t.id, "name": team_name(&t.id), "abbreviation": t.abbreviation, "logoUrl": t.logo_url, "league": league,
                  "colors": t.colors, "rank": null, "conference": null, "record": format!("{wins}–{losses}") },
        "games": games_v, "roster": roster, "scheduleError": false, "predictions": []
    }))?;
    page.predictions = preds;
    Ok(page)
}

/// "Kansas City" for the Chiefs: how a Prediction's Leg names a team.
fn city_of(id: &str) -> String {
    let name = team_name(id);
    name.rsplit_once(' ').map(|(c, _)| c.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_demo_game_play_player_and_team_loads() {
        for g in games() {
            let d = game(&g.id).expect("game");
            assert!(!d.items.is_empty(), "{}", g.id);
            for it in &d.items {
                play(&it.id).unwrap_or_else(|e| panic!("play {}: {e}", it.id));
                for p in &it.players {
                    player_screen(&p.id).unwrap_or_else(|e| panic!("player {}: {e}", p.id));
                    player_detail(&p.id).unwrap_or_else(|e| panic!("detail {}: {e}", p.id));
                }
            }
            for t in [&g.away_team, &g.home_team] {
                let id = if g.league == League::Nba && t.abbreviation == "BOS" { "tm_bos_nba" } else { t.id.as_str() };
                let page = team_page(id).unwrap_or_else(|e| panic!("team {id}: {e}"));
                assert!(page.games.iter().any(|tg| tg.game_id.as_deref() == Some(g.id.as_str())));
                for tg in page.games.iter().filter(|tg| tg.status == "final") {
                    game(&format!("gm_final_{}", tg.source_game_id)).unwrap_or_else(|e| panic!("final {}: {e}", tg.source_game_id));
                }
            }
        }
    }

    #[test]
    fn scripted_items_carry_typed_detail() {
        let d = game("gm_nyy_bos").unwrap();
        let double = d.items.iter().find(|i| i.id == "mock-3").unwrap();
        assert!(matches!(detail::play_detail(double), Some(detail::PlayDetail::Mlb(m)) if m.pitches.len() == 5));
        assert!(matches!(detail::situation_detail(&d.game), Some(detail::SituationDetail::Mlb(_))));
    }
}
