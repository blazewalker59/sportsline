//! A Player's next Game, for whoever is about to add them: whether there's one on the day the add takes
//! effect, by the same word of ESPN's the add/drop sheet shows (`LandsOn`), or only later.

use chrono::{DateTime, Local, NaiveDate, TimeDelta, Utc};

use super::moves;
use crate::api::League;
use crate::api::actions::{AvailablePlayer, LandsOn, ProGame};
use crate::app::State;
use crate::timeline::sports_day_of;
use crate::ui::matchup::{matchup_window, sport_league, sports_today};

/// When an add made now would count, and what's known of the Games.
pub struct Days<'a> {
    s: &'a State,
    league: Option<League>,
    now: DateTime<Utc>,
    today: NaiveDate,
    /// ESPN's period it takes effect in, and its days: one, or a football week. None when that isn't known.
    lands: Option<(i64, NaiveDate, NaiveDate)>,
}

/// A Game as a row says it.
#[derive(Debug, PartialEq)]
pub struct Next {
    /// "7:00" today (a Game is after noon unless it says "AM"), else "SUN", or "JAN 3" a week on.
    pub when: String,
    /// "vs BOS", "@ BOS"; more than one that day is "vs BOS ×2".
    pub against: String,
    /// On the day an add takes effect.
    pub counts: bool,
    /// "Today, 7:00 PM".
    pub day: String,
    /// "Next game today, 7:00 PM, against BOS".
    pub said: String,
}

impl<'a> Days<'a> {
    /// For adds in this league. What the sheet would say now is what counts here.
    pub fn new(s: &'a State, league_id: &str, sport: &str) -> Days<'a> {
        let lands = moves::options(s, league_id).and_then(|m| m.lands_on.as_ref());
        Days::landing(s, league_id, sport, lands)
    }

    pub fn landing(s: &'a State, league_id: &str, sport: &str, lands: Option<&LandsOn>) -> Days<'a> {
        let (league, today) = (sport_league(sport), sports_today(s));
        // The demo's Games are all to come.
        let now = if s.is_demo() { today.and_hms_opt(16, 0, 0).unwrap_or_default().and_utc() } else { Utc::now() };
        let lands = lands.zip(league).and_then(|(l, league)| {
            let (from, to) = matchup_window(league, l.day(s.counts(league_id), today)?);
            Some((l.period, from, to))
        });
        Days { s, league, now, today, lands }
    }

    /// The first one an add would be in time for. A Player on waivers has no such day: the first to come.
    pub fn next(&self, p: &AvailablePlayer) -> Option<Next> {
        let lands = self.lands.filter(|_| !p.waivers);
        let all: Vec<&ProGame> = match p.upcoming.as_deref() {
            Some(all) => all.iter().collect(),
            None => p.next_game.iter().collect(),
        };
        // Whether it's before (-1), on or after the day an add takes effect.
        let side = |g: &ProGame| -> Option<i64> {
            let (period, from, to) = lands?;
            if let Some(p) = g.period {
                return Some((p - period).signum());
            }
            let day = sports_day_of(g.at()?);
            Some(if day < from { -1 } else { i64::from(day > to) })
        };
        let open = |g: &&&ProGame| g.at().is_some_and(|t| t > self.now) && !self.off(p, g);
        let mut to_come: Vec<&ProGame> = all.iter().filter(open).filter(|g| side(g) != Some(-1)).copied().collect();
        to_come.sort_by_key(|g| g.starts_at);
        let g = *to_come.first()?;
        let (at, counts) = (g.at()?, side(g) == Some(0));
        let day = sports_day_of(at);
        let known = to_come.iter().filter(|g| g.at().is_some_and(|t| sports_day_of(t) == day)).count();
        let twice = known.max(self.on(p, day)) > 1;

        let clock = (!g.tbd).then(|| at.with_timezone(&Local).format("%-I:%M %p").to_string());
        let away = (day - self.today).num_days();
        let when = match (away, &clock) {
            (..=0, Some(t)) => t.trim_end_matches(" PM").into(),
            (..=0, None) => "TODAY".into(),
            (1..=6, _) => day.format("%a").to_string().to_uppercase(),
            _ => day.format("%b %-d").to_string().to_uppercase(),
        };
        let named = match away {
            ..=0 => "Today".to_string(),
            1..=6 => day.format("%A").to_string(),
            _ => day.format("%B %-d").to_string(),
        };
        let named = clock.map_or(named.clone(), |t| format!("{named}, {t}"));
        let other = g.opponent.as_deref();
        let mut against = other.map(|o| format!("{} {o}", if g.home { "vs" } else { "@" })).unwrap_or_default();
        if twice {
            against = format!("{against} ×2").trim_start().into();
        }
        let mut said = format!("Next game {}", named.replacen("Today", "today", 1));
        if let Some(o) = other {
            said += &format!(", {} {o}", if g.home { "against" } else { "at" });
        }
        if twice {
            said += ", doubleheader";
        }
        if counts && away > 0 {
            said += ", the day an add takes effect";
        }
        Some(Next { when, against, counts, day: named, said })
    }

    /// Their Team's Games held here for a day: only today's are all known.
    fn held(&self, p: &AvailablePlayer) -> impl Iterator<Item = &'a crate::api::GameSummary> {
        let (league, team) = (self.league, p.team_abbrev.clone());
        let mut seen = std::collections::HashSet::new();
        self.s.tl.games.values().chain(self.s.phone.fantasy.held()).filter(move |g| {
            let theirs = |t: &str| team.as_deref() == Some(t);
            Some(g.league) == league && (theirs(&g.home_team.abbreviation) || theirs(&g.away_team.abbreviation)) && seen.insert(&g.id)
        })
    }

    /// Put off, already on, or over, whatever the schedule says.
    fn off(&self, p: &AvailablePlayer, g: &ProGame) -> bool {
        let Some(at) = g.at() else { return true };
        let near = |t: &str| crate::ui::format::parse_instant(t).is_some_and(|t| (t - at).abs() < TimeDelta::minutes(90));
        self.held(p).any(|h| h.status != "scheduled" && near(&h.starts_at))
    }

    fn on(&self, p: &AvailablePlayer, day: NaiveDate) -> usize {
        let day = day.to_string();
        self.held(p).filter(|h| h.status == "scheduled" && h.sports_day == day).count()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app::Load;
    use crate::config::{Config, Dev};

    const LEAGUE: &str = "l";

    /// Noon Eastern on Saturday, December 5, 2026, in a league of this sport where an add lands so.
    fn state(sport: &str, lands: Value) -> State {
        let mut s = State::demo(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() });
        s.view.today = "2026-12-05".into();
        s.tl.games.clear();
        let mut all = s.fantasy.ready().cloned().unwrap_or_else(|| crate::demo::fantasy().unwrap());
        let mut l = all.leagues[0].clone();
        (l.id, l.sport) = (LEAGUE.into(), sport.into());
        l.matchup.as_mut().unwrap().scoring_period = Some(40);
        all.leagues = vec![l];
        s.fantasy = Load::Ready(all);
        let m = json!({ "enabled": true, "roster": [], "budget": null, "landsOn": lands, "moves": [] });
        s.moves.insert(LEAGUE.into(), Load::Ready(serde_json::from_value(m).unwrap()));
        s
    }

    /// Eastern, in December.
    fn at(day: &str, hour: i64) -> i64 {
        (day.parse::<NaiveDate>().unwrap().and_hms_opt(5, 0, 0).unwrap().and_utc() + TimeDelta::hours(hour)).timestamp_millis()
    }

    fn game(day: &str, hour: i64, period: Option<i64>) -> Value {
        json!({ "startsAt": at(day, hour), "opponent": "BOS", "home": true, "tbd": false, "period": period })
    }

    fn man(next: Value, upcoming: Value, waivers: bool) -> AvailablePlayer {
        let p = json!({ "espnId": 1, "name": "A B", "teamAbbrev": "ATL", "injury": null, "owned": 1.0, "waivers": waivers, "nextGame": next, "upcoming": upcoming });
        serde_json::from_value(p).unwrap()
    }

    fn says(s: &State, sport: &str, p: &AvailablePlayer) -> Option<(String, bool)> {
        Days::new(s, LEAGUE, sport).next(p).map(|n| (n.when, n.counts))
    }

    fn clock(day: &str, hour: i64) -> String {
        let t = DateTime::from_timestamp_millis(at(day, hour)).unwrap().with_timezone(&Local);
        t.format("%-I:%M %p").to_string().replace(" PM", "")
    }

    fn put(s: &mut State, day: &str, hour: i64, id: &str, status: &str) {
        let mut g = crate::api::fantasy_extras::demo::fixture_games(day).remove(0);
        g.id = id.into();
        g.league = League::Nba;
        g.sports_day = day.into();
        g.status = status.into();
        g.starts_at = DateTime::from_timestamp_millis(at(day, hour)).unwrap().to_rfc3339();
        g.home_team.abbreviation = "ATL".into();
        s.tl.games.insert(g.id.clone(), g);
    }

    const TODAY: &str = "2026-12-05";
    const TOMORROW: &str = "2026-12-06";

    #[test]
    fn a_game_counts_on_the_day_an_add_lands() {
        let (tonight, sunday) = (man(game(TODAY, 19, None), Value::Null, false), man(game(TOMORROW, 19, None), Value::Null, false));
        let monday = man(game("2026-12-07", 19, None), Value::Null, false);
        // Before the day's first Game.
        let now = state("basketball", json!({ "period": 40, "date": TODAY, "isNow": true }));
        assert_eq!(says(&now, "basketball", &tonight), Some((clock(TODAY, 19), true)));
        assert_eq!(says(&now, "basketball", &sunday), Some(("SUN".into(), false)));
        // Once it's started, tonight's is no use to an add, and tomorrow's is. A day with no date is the sheet's "tomorrow".
        for date in [json!(TOMORROW), Value::Null] {
            let later = state("basketball", json!({ "period": 41, "date": date, "isNow": false }));
            assert_eq!(says(&later, "basketball", &tonight), None);
            assert_eq!(says(&later, "basketball", &sunday), Some(("SUN".into(), true)));
            assert_eq!(says(&later, "basketball", &monday), Some(("MON".into(), false)));
        }
        // Nothing says when: a Game, and no claim about it. As for a claim, which waits for waivers.
        for lands in [Value::Null, json!({ "period": 45, "date": null, "isNow": false })] {
            assert_eq!(says(&state("basketball", lands), "basketball", &tonight), Some((clock(TODAY, 19), false)));
        }
        assert_eq!(says(&now, "basketball", &man(game(TODAY, 19, None), Value::Null, true)), Some((clock(TODAY, 19), false)));
        assert_eq!(says(&now, "basketball", &man(Value::Null, Value::Null, false)), None);
        // Past midnight in the East is still that evening's.
        assert!(says(&now, "basketball", &man(game(TODAY, 25, None), Value::Null, false)).unwrap().1);
    }

    #[test]
    fn a_game_thats_begun_or_is_off_isnt_next() {
        let mut s = state("basketball", json!({ "period": 40, "date": TODAY, "isNow": true }));
        assert_eq!(says(&s, "basketball", &man(game(TODAY, 10, None), Value::Null, false)), None, "on since ten");
        let tonight = man(game(TODAY, 19, None), Value::Null, false);
        for status in ["postponed", "live", "delayed", "final"] {
            put(&mut s, TODAY, 19, "g", status);
            assert_eq!(says(&s, "basketball", &tonight), None, "{status}");
        }
        put(&mut s, TODAY, 19, "g", "scheduled");
        assert!(says(&s, "basketball", &tonight).unwrap().1);
        // With what's after it known, that's next.
        put(&mut s, TODAY, 19, "g", "postponed");
        let more = man(game(TODAY, 19, None), json!([game(TODAY, 19, Some(40)), game("2026-12-08", 19, Some(43))]), false);
        assert_eq!(says(&s, "basketball", &more), Some(("TUE".into(), false)));
    }

    #[test]
    fn two_in_a_day_and_a_time_not_set() {
        let mut s = state("basketball", json!({ "period": 40, "date": TODAY, "isNow": true }));
        put(&mut s, TODAY, 13, "a", "scheduled");
        put(&mut s, TODAY, 19, "b", "scheduled");
        let n = Days::new(&s, LEAGUE, "basketball").next(&man(game(TODAY, 13, None), Value::Null, false)).unwrap();
        assert_eq!((n.against.as_str(), n.counts), ("vs BOS ×2", true));
        assert!(n.said.starts_with("Next game today, ") && n.said.ends_with("against BOS, doubleheader"), "{}", n.said);
        let mut g = game("2026-12-20", 12, None);
        (g["tbd"], g["home"]) = (json!(true), json!(false));
        let n = Days::new(&s, LEAGUE, "basketball").next(&man(g, Value::Null, false)).unwrap();
        assert_eq!((n.when.as_str(), n.against.as_str(), n.day.as_str()), ("DEC 20", "@ BOS", "December 20"));
    }

    #[test]
    fn football_counts_the_week() {
        let s = state("football", json!({ "period": 40, "date": null, "isNow": true }));
        // Tuesday to Monday; a bye's next one is another week's.
        for (day, when, counts) in [(TOMORROW, "SUN", true), ("2026-12-07", "MON", true), ("2026-12-13", "DEC 13", false)] {
            assert_eq!(says(&s, "football", &man(game(day, 13, None), Value::Null, false)), Some((when.into(), counts)), "{day}");
        }
        let next = state("football", json!({ "period": 41, "date": null, "isNow": false }));
        assert_eq!(says(&next, "football", &man(game(TOMORROW, 13, None), Value::Null, false)), None);
        assert!(says(&next, "football", &man(game("2026-12-13", 13, None), Value::Null, false)).unwrap().1);
    }

    /// Where the server gives the next few, tomorrow's shows behind the one tonight, by ESPN's own count of days.
    #[test]
    fn the_next_few_say_whats_after_tonight() {
        let p = man(
            game(TODAY, 19, None),
            json!([game(TODAY, 19, Some(40)), game(TOMORROW, 19, Some(41)), game("2026-12-08", 19, Some(43))]),
            false,
        );
        let later = state("basketball", json!({ "period": 41, "date": TOMORROW, "isNow": false }));
        assert_eq!(says(&later, "basketball", &p), Some(("SUN".into(), true)));
        let n = Days::new(&later, LEAGUE, "basketball").next(&p).unwrap();
        assert!(n.said.ends_with("against BOS, the day an add takes effect"), "{}", n.said);
    }
}
