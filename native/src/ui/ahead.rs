//! The pro Games on each day of a league's Matchup, those to come included (`MatchupSchedule`): what
//! a day's Lineup goes by where the Timeline holds no Games yet. Each is under the scoring period ESPN
//! counts it in, so a late one is still that night's wherever it's read.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use super::format::parse_instant;
use super::matchup::{day_date, sport_league, sports_today};
use crate::api::accounts::{LineupPlayer, Matchup};
use crate::api::fantasy_extras::{MatchupSchedule, ScheduleGame};
use crate::api::{GameSummary, Score, TeamRef};
use crate::app::State;
use crate::timeline::sports_day_of;

pub type Stats = HashMap<String, f64>;

#[derive(Debug, Default)]
pub struct Ahead {
    days: HashMap<i64, Day>,
    /// Our Team's id for ESPN's.
    teams: HashMap<i64, String>,
    /// Games with a day and no time yet.
    tbd: HashSet<String>,
    averages: HashMap<String, Stats>,
}

#[derive(Debug, Default)]
struct Day {
    /// None for a football week.
    date: Option<NaiveDate>,
    games: Vec<GameSummary>,
}

impl Ahead {
    pub fn new(sport: &str, read: MatchupSchedule) -> Ahead {
        let Some(league) = sport_league(sport) else { return Ahead::default() };
        let refs: HashMap<i64, TeamRef> = read
            .teams
            .into_iter()
            .map(|t| {
                let (pro, abbreviation) = (t.pro_team_id, t.abbreviation);
                let team = t.team.unwrap_or_else(|| TeamRef {
                    id: format!("espn:{pro}"),
                    abbreviation,
                    logo_url: None,
                    colors: None,
                    rank: None,
                    conference: None,
                    name: None,
                });
                (pro, team)
            })
            .collect();
        let mut tbd = HashSet::new();
        let days = read.days.into_iter().map(|d| {
            let date = d.sports_day.as_deref().and_then(|t| t.parse::<NaiveDate>().ok());
            let games = d.games.into_iter().filter_map(|g: ScheduleGame| {
                if g.tbd {
                    tbd.insert(g.id.clone());
                }
                let kickoff = parse_instant(&g.starts_at).map(sports_day_of);
                Some(GameSummary {
                    sports_day: date.or(kickoff)?.to_string(),
                    away_team: refs.get(&g.away)?.clone(),
                    home_team: refs.get(&g.home)?.clone(),
                    id: g.id,
                    league,
                    status: "scheduled".into(),
                    starts_at: g.starts_at,
                    score: Score { away: 0.0, home: 0.0 },
                    situation: None,
                    stakes: None,
                })
            });
            (d.scoring_period, Day { date, games: games.collect() })
        });
        let days = days.collect();
        Ahead { days, teams: refs.into_iter().map(|(pro, t)| (pro, t.id)).collect(), tbd, averages: read.averages.unwrap_or_default() }
    }

    /// Every Game of this scoring period is here.
    pub fn knows(&self, period: i64) -> bool {
        self.days.contains_key(&period)
    }

    pub fn games(&self, period: i64) -> &[GameSummary] {
        self.days.get(&period).map_or(&[], |d| &d.games)
    }

    pub fn is_tbd(&self, game: &str) -> bool {
        self.tbd.contains(game)
    }

    /// The Player's Team, as these Games have it.
    pub fn team_of(&self, p: &LineupPlayer) -> Option<&str> {
        self.teams.get(&p.pro_team_id?).map(String::as_str)
    }

    /// What they do in a game this season.
    pub fn average(&self, p: &LineupPlayer) -> Option<&Stats> {
        self.averages.get(&p.espn_id?.to_string())
    }
}

/// A league's, once it's read.
pub fn of<'a>(s: &'a State, id: &str) -> Option<&'a Ahead> {
    s.fx.leagues.get(id)?.ahead.ready()
}

/// The Sports Day a scoring period is: the schedule's word, which holds while ESPN has moved on to
/// tomorrow and the day here hasn't turned over; else counted from today.
pub fn date_of(s: &State, id: &str, m: &Matchup, day: i64) -> NaiveDate {
    let told = of(s, id).and_then(|a| a.days.get(&day)).and_then(|d| d.date);
    told.unwrap_or_else(|| day_date(m, day, sports_today(s)))
}

/// "Today", "Tomorrow", else "Sat, Oct 11".
pub fn name_of(s: &State, id: &str, m: &Matchup, day: i64) -> String {
    let date = date_of(s, id, m, day);
    match (date - sports_today(s)).num_days() {
        0 => "Today".into(),
        -1 => "Yesterday".into(),
        1 => "Tomorrow".into(),
        _ => date.format("%a, %b %-d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::config::{Config, Dev};
    use crate::ui::matchup::{game_state, game_with};

    fn state() -> State {
        let mut s = State::demo(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() });
        s.view.today = "2027-01-02".into();
        s.tl.games.clear();
        s
    }

    /// On the 2nd (75) a late one in the west; on the 3rd (76) two for Boston, and one with no time.
    fn read(sport: &str) -> Ahead {
        let g = |id: &str, at: &str, tbd: bool, away: i64, home: i64| json!({ "id": id, "startsAt": at, "tbd": tbd, "away": away, "home": home });
        let t = |id: i64, abbr: &str, ours: bool| {
            let team = ours.then(|| json!({ "id": format!("tm_{id}"), "abbreviation": abbr, "logoUrl": null }));
            json!({ "proTeamId": id, "team": team, "abbreviation": abbr })
        };
        let v = json!({
            "teams": [t(2, "BOS", true), t(9, "GS", true), t(18, "NYK", true), t(28, "TOR", false)],
            "days": [
                { "scoringPeriod": 75, "sportsDay": "2027-01-02", "games": [g("a", "2027-01-03T03:30:00Z", false, 2, 9)] },
                { "scoringPeriod": 76, "sportsDay": "2027-01-03", "games": [
                    g("b", "2027-01-03T18:05:00Z", false, 18, 2), g("c", "2027-01-04T00:05:00Z", false, 18, 2),
                    g("d", "2027-01-04T08:01:00Z", true, 9, 28)] },
                { "scoringPeriod": 77, "sportsDay": "2027-01-04", "games": [] }
            ],
            "averages": { "7": { "0": 22.5 } }
        });
        Ahead::new(sport, serde_json::from_value(v).unwrap())
    }

    fn man(team_id: Option<&str>, pro: i64) -> LineupPlayer {
        let v = json!({ "espnId": 7, "name": "A B", "slot": "PG", "starter": true, "points": null, "projected": null, "injury": null,
            "teamId": team_id, "proTeamId": pro });
        serde_json::from_value(v).unwrap()
    }

    fn on(day: &str) -> Option<NaiveDate> {
        Some(day.parse().unwrap())
    }

    #[test]
    fn a_days_games_are_its_scoring_periods() {
        let (s, a) = (state(), read("basketball"));
        let bos = man(Some("tm_2"), 2);
        // Ten-thirty at night in the east, and after midnight in London: still the 2nd's.
        let g = game_with(&s, "basketball", &bos, on("2027-01-02"), Some((&a, 75))).unwrap();
        assert_eq!((g.game.id.as_str(), g.home, g.upcoming, g.more.len()), ("a", false, true, 0));
        // Two in a day: the first, and that there's another.
        let g = game_with(&s, "basketball", &bos, on("2027-01-03"), Some((&a, 76))).unwrap();
        assert_eq!((g.game.id.as_str(), g.home, g.more.len()), ("b", true, 1));
        assert!(g.starts().contains(" & "), "{}", g.starts());
        // A Team we haven't matched, known by ESPN's id, whose Game has no time.
        let g = game_with(&s, "basketball", &man(None, 28), on("2027-01-03"), Some((&a, 76))).unwrap();
        assert_eq!((g.home, g.starts().as_str()), (true, "Time TBD"));
        assert!(a.knows(77) && !a.knows(78), "a day of none is known, one past the end isn't");
        assert!(game_with(&s, "basketball", &bos, on("2027-01-04"), Some((&a, 77))).is_none());
        assert_eq!(a.average(&bos).and_then(|s| s.get("0")), Some(&22.5));
    }

    /// The Timeline's copy of a Game is the one that's live, over or put off.
    #[test]
    fn a_game_held_is_truer_than_the_schedule() {
        let (mut s, a) = (state(), read("basketball"));
        let bos = man(Some("tm_2"), 2);
        let mut g = a.games(75)[0].clone();
        (g.id, g.starts_at, g.status) = ("held".into(), "2027-01-03T03:40:00Z".into(), "postponed".into());
        s.tl.games.insert(g.id.clone(), g.clone());
        let now = game_with(&s, "basketball", &bos, on("2027-01-02"), Some((&a, 75))).unwrap();
        assert_eq!((now.game.id.as_str(), now.off, now.upcoming, now.status().as_str()), ("held", true, false, "Postponed"));
        g.status = "live".into();
        s.tl.games.insert(g.id.clone(), g);
        assert!(game_with(&s, "basketball", &bos, on("2027-01-02"), Some((&a, 75))).unwrap().live);
        // Without the schedule, as on the Mac.
        assert!(game_state(&s, "basketball", &bos, on("2027-01-02")).unwrap().live);
    }

    /// One the schedule says has started, and nothing else is known of: not to come, and no score.
    #[test]
    fn a_game_that_has_started_is_not_to_come() {
        let (mut s, a) = (state(), read("basketball"));
        s.view.today = "2027-01-04".into();
        let g = game_with(&s, "basketball", &man(Some("tm_2"), 2), on("2027-01-02"), Some((&a, 75))).unwrap();
        assert_eq!((g.begun, g.upcoming, g.off, g.live), (true, false, false, false));
    }

    /// After a first one's over, the second is what's to come.
    #[test]
    fn a_doubleheader_moves_on() {
        let (mut s, a) = (state(), read("baseball"));
        let bos = man(Some("tm_2"), 2);
        for (i, status) in [(0, "final"), (1, "scheduled")] {
            let mut g = a.games(76)[i].clone();
            g.status = status.into();
            s.tl.games.insert(g.id.clone(), g);
        }
        let g = game_with(&s, "baseball", &bos, on("2027-01-03"), Some((&a, 76))).unwrap();
        assert_eq!((g.game.id.as_str(), g.upcoming, g.more.len()), ("c", true, 0));
        s.tl.games.get_mut("b").unwrap().status = "live".into();
        assert_eq!(game_with(&s, "baseball", &bos, on("2027-01-03"), Some((&a, 76))).unwrap().game.id, "b");
    }

    /// ESPN goes on to tomorrow before the day turns over here.
    #[test]
    fn a_day_is_named_by_its_date() {
        let mut s = state();
        let id = crate::api::fantasy_extras::demo::HOOPS;
        let mut m = crate::api::fantasy_extras::demo::hoops_league().matchup.unwrap();
        m.scoring_period = Some(76);
        assert_eq!(name_of(&s, id, &m, 76), "Today", "nothing says otherwise");
        s.league_extras(id).ahead = crate::app::Load::Ready(read("basketball"));
        assert_eq!((name_of(&s, id, &m, 75), name_of(&s, id, &m, 76)), ("Today".to_string(), "Tomorrow".to_string()));
        assert_eq!(name_of(&s, id, &m, 77), "Mon, Jan 4");
    }
}
