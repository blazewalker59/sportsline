//! Mock mode (no SPORTSLINE_TOKEN): the spike's hard-coded slate, now expressed as the real API
//! types so mock and server data share one render path.

use serde_json::{Value, json};

use crate::api::*;

pub const SPORTS_DAY: &str = "2026-12-05";

fn team(abbr: &str, color: &str) -> TeamRef {
    TeamRef {
        id: format!("tm_{}", abbr.to_lowercase()),
        abbreviation: abbr.into(),
        logo_url: None,
        colors: Some(Colors { primary: color.into(), secondary: "#ffffff".into() }),
        rank: None,
        conference: None,
        name: Some(abbr.into()),
    }
}

type G = (&'static str, League, (&'static str, &'static str), (&'static str, &'static str), (f64, f64), &'static str, &'static str);

const GAMES: [G; 8] = [
    ("gm_nyy_bos", League::Mlb, ("NYY", "#0c2340"), ("BOS", "#bd3039"), (4.0, 5.0), "BOT 8", "1 out · runner on 2nd · 2-1 count"),
    ("gm_lad_sf", League::Mlb, ("LAD", "#005a9c"), ("SF", "#fd5a1e"), (2.0, 1.0), "TOP 6", "0 out · bases empty"),
    ("gm_bos_nyk", League::Nba, ("BOS", "#007a33"), ("NYK", "#f58426"), (101.0, 103.0), "Q4 2:31", "NYK ball"),
    ("gm_lal_den", League::Nba, ("LAL", "#552583"), ("DEN", "#0e2240"), (78.0, 84.0), "Q3 5:12", "LAL ball"),
    ("gm_kc_buf", League::Nfl, ("KC", "#e31837"), ("BUF", "#00338d"), (17.0, 20.0), "Q3 8:04", "KC 2nd & 7 at BUF 34"),
    ("gm_phi_dal", League::Nfl, ("PHI", "#004c54"), ("DAL", "#041e42"), (14.0, 7.0), "Q2 1:10", "DAL 3rd & 2 at DAL 41"),
    ("gm_col_vgk", League::Nhl, ("COL", "#6f263d"), ("VGK", "#b4975a"), (2.0, 2.0), "P2 11:40", "Even strength"),
    ("gm_tor_mtl", League::Nhl, ("TOR", "#00205b"), ("MTL", "#af1e2d"), (3.0, 1.0), "P3 4:22", "TOR power play 1:12"),
];

pub fn games() -> Vec<GameSummary> {
    GAMES.iter().map(|&(id, league, a, h, (sa, sh), seg, sit)| GameSummary {
        id: id.into(),
        league,
        sports_day: SPORTS_DAY.into(),
        status: "live".into(),
        starts_at: "2026-12-05T23:00:00Z".into(),
        away_team: team(a.0, a.1),
        home_team: team(h.0, h.1),
        score: Score { away: sa, home: sh },
        situation: Some(Situation { segment_label: seg.into(), detail: json!({ "text": sit }) }),
    }).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum K { N, Revised, Overturned, Overturn }
use K::*;
use Significance::*;

fn iso_ago(mins: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(mins)).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[allow(clippy::too_many_arguments)]
fn item(id: u32, game: &str, home: bool, seg: &str, mins: i64, sig: Significance, k: K, play_type: &str, desc: &str, score: (u32, u32)) -> TimelineItem {
    let g = GAMES.iter().find(|g| g.0 == game).unwrap();
    TimelineItem {
        id: format!("mock-{id}"),
        game_id: game.into(),
        league: g.1,
        sports_day: SPORTS_DAY.into(),
        kind: if k == Overturn { ItemKind::Overturn } else { ItemKind::Play },
        side: Some(if home { Side::Home } else { Side::Away }),
        sequence: id as f64,
        occurred_at: iso_ago(mins),
        segment_label: seg.into(),
        score: Score { away: score.0 as f64, home: score.1 as f64 },
        away_team: team(g.2.0, g.2.1),
        home_team: team(g.3.0, g.3.1),
        description: desc.into(),
        play_type: (!play_type.is_empty()).then(|| play_type.into()),
        significance: Some(sig),
        milestone: None,
        status: if k == Overturned { ItemStatus::Overturned } else { ItemStatus::Active },
        revised_at: (k == Revised).then(|| iso_ago(0)),
        overturn_of: (k == Overturn).then(|| "mock-15".into()),
        players: vec![],
        detail: Value::Null,
    }
}

pub fn items() -> Vec<TimelineItem> {
    vec![
        item(20, "gm_col_vgk", false, "P2 11:40", 0, Scoring, Overturn, "goal", "Goaltender interference on review: Eichel's goal is taken off the board.", (2, 2)),
        item(19, "gm_bos_nyk", true, "Q4 2:31", 1, Scoring, N, "three-pointer", "Jalen Brunson 27' pull-up three pointer (31 PTS), assist Hart.", (101, 103)),
        item(18, "gm_kc_buf", false, "Q3 8:04", 1, Routine, N, "", "P. Mahomes pass short right to T. Kelce to BUF 34 for 9 yards (T. Bernard).", (17, 20)),
        item(17, "gm_nyy_bos", true, "BOT 8", 2, Notable, N, "stolen-base", "Jarren Duran steals 2nd base. Throw by Wells is late.", (4, 5)),
        item(16, "gm_tor_mtl", false, "P3 4:22", 3, Notable, N, "penalty", "Juraj Slafkovsky 2 min tripping on Mitch Marner. TOR power play.", (3, 1)),
        item(15, "gm_col_vgk", true, "P2 12:02", 3, Scoring, Overturned, "goal", "Jack Eichel wrist shot from the slot (14), assists Marchessault, Theodore.", (2, 3)),
        item(14, "gm_lal_den", true, "Q3 5:12", 4, Routine, Revised, "", "Nikola Jokic 3' hook shot (22 PTS). Rescored from a two-point jumper.", (78, 84)),
        item(13, "gm_bos_nyk", false, "Q4 3:05", 4, Notable, N, "lead-change", "Jayson Tatum driving layup (29 PTS). BOS lead 101-100.", (101, 100)),
        item(12, "gm_phi_dal", false, "Q2 1:10", 5, Scoring, N, "touchdown", "Jalen Hurts right end for 12 yards, TOUCHDOWN. J. Elliott kick is good.", (14, 7)),
        item(11, "gm_lad_sf", false, "TOP 6", 6, Scoring, N, "home-run", "Shohei Ohtani homers (38) on a fly ball to right center field. 431 ft.", (2, 1)),
        item(10, "gm_kc_buf", true, "Q3 9:30", 7, Notable, N, "sack", "J. Allen sacked at BUF 28 for -6 yards (C. Jones). Fumble recovered by BUF.", (17, 20)),
        item(9, "gm_nyy_bos", false, "TOP 8", 8, Routine, N, "", "Aaron Judge strikes out swinging. 3-2 count, 98 mph four-seam.", (4, 5)),
        item(8, "gm_tor_mtl", false, "P3 6:48", 9, Scoring, N, "goal", "Auston Matthews wrist shot (41), assist Nylander. Power-play goal.", (3, 1)),
        item(7, "gm_lal_den", false, "Q3 6:01", 10, Routine, N, "", "LeBron James defensive rebound.", (76, 82)),
        item(6, "gm_bos_nyk", true, "Q4 4:40", 11, Routine, Revised, "", "Josh Hart offensive rebound. Previously credited to Mitchell Robinson.", (96, 98)),
        item(5, "gm_phi_dal", true, "Q2 3:22", 12, Notable, N, "interception", "D. Prescott pass deep left intended for C. Lamb INTERCEPTED by D. Slay at PHI 8.", (7, 7)),
        item(4, "gm_col_vgk", false, "P2 15:10", 13, Routine, N, "", "Cale Makar shot blocked by Shea Theodore.", (2, 2)),
        item(3, "gm_nyy_bos", true, "BOT 7", 15, Scoring, N, "double", "Rafael Devers doubles to deep left. Duran and Story score.", (4, 5)),
        item(2, "gm_lad_sf", true, "BOT 5", 17, Routine, N, "", "Matt Chapman grounds out, shortstop Betts to first baseman Freeman.", (1, 1)),
        item(1, "gm_kc_buf", false, "Q3 11:02", 19, Routine, N, "", "I. Pacheco up the middle to KC 41 for 4 yards (M. Milano).", (17, 17)),
    ]
}

/// What the mock ticker posts, round-robin, as `/live` upserts would arrive.
pub fn live_pool(n: u32) -> TimelineItem {
    let pool = [
        item(0, "gm_tor_mtl", true, "P3 4:01", 0, Routine, N, "", "Nick Suzuki faceoff win in the TOR zone.", (3, 1)),
        item(0, "gm_bos_nyk", false, "Q4 2:09", 0, Scoring, N, "three-pointer", "Jayson Tatum 24' three point jumper (32 PTS), assist White.", (104, 103)),
        item(0, "gm_kc_buf", false, "Q3 7:20", 0, Notable, N, "turnover-on-downs", "P. Mahomes pass incomplete short left to X. Worthy. Turnover on downs.", (17, 20)),
        item(0, "gm_nyy_bos", true, "BOT 8", 0, Routine, N, "", "Trevor Story flies out to center fielder Bellinger.", (4, 5)),
        item(0, "gm_lad_sf", false, "TOP 6", 0, Scoring, N, "home-run", "Freddie Freeman homers (24) on a line drive to right field.", (3, 1)),
    ];
    let mut it = pool[n as usize % pool.len()].clone();
    it.id = format!("mock-live-{n}");
    it.sequence = 100.0 + n as f64;
    it
}

pub fn detail(game_id: &str, items: &[&TimelineItem]) -> Option<GameDetail> {
    let game = games().into_iter().find(|g| g.id == game_id)?;
    let mut items: Vec<TimelineItem> = items.iter().filter(|i| i.game_id == game_id).map(|i| (*i).clone()).collect();
    items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
    Some(GameDetail { game, box_score: None, items })
}
