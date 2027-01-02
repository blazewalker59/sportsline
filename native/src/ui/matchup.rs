//! A Fantasy Matchup in full, as the web's MatchupDetail lays it out (src/components/fantasy/
//! MatchupSheet.tsx, MatchupHero.tsx's MatchupScoreboard, MatchupDays, CategoryBars, Lineup.tsx's
//! LineupRows and PlayerCell, CategoryLineup's box score, Breakdown): the score pinned under the
//! league's name, then a category Matchup's days and categories or a points Matchup's race, then
//! both Lineups: a points league mirrored slot by slot (Starters, then Bench), a category league
//! as a box score one side at a time. The league's other Matchups follow, then where it's from.
//!
//! The pane sits beside the list (wider when the window has room) or, in a narrow window, takes
//! the window with its content kept to the web sheet's measure.

use std::collections::HashMap;

use rune::{Color, El, ScrollSpec, Spring, Transition, col, el, row, text};

use super::ahead::{self, Ahead};
use super::fantasy_extras as fx;
use super::format::*;
use super::images::{player_avatar, team_logo};
use super::signal::*;
use super::theme::*;
use super::{LIST_MIN_W, PANE_W, Ui, loading_or_error};
use crate::api::GameSummary;
use crate::api::League;
use crate::api::accounts::{CategoryResult, FantasyLeague, LineupPlayer, Matchup};
use crate::api::fantasy_stats::stat_name;
use crate::app::fantasy_extras::LeagueExtras;
use crate::app::{Load, State};
use crate::media::source::fantasy_headshot;

/// The Matchup pane's width beside a list when there's room for it (the web sheet's measure,
/// less its padding); else `PANE_W`.
pub const MATCHUP_PANE_W: f32 = 500.0;
/// The widest the Matchup's content gets when the pane takes the window.
pub const MATCHUP_MAX_W: f32 = 600.0;

/// How wide the Matchup's content sets: the pane less its hairline and padding beside the list,
/// the window's less its padding (up to the sheet's measure) alone.
pub fn content_width(ui: Ui) -> f32 {
    if ui.wide() { pane_width(ui) - 1.0 - 32.0 } else { (ui.width - 32.0).min(MATCHUP_MAX_W) }
}

/// How wide the Matchup pane is beside the list in this window.
pub fn pane_width(ui: Ui) -> f32 {
    if ui.width >= LIST_MIN_W + MATCHUP_PANE_W { MATCHUP_PANE_W } else { PANE_W }
}

// ---------------------------------------------------------------- Reading a Matchup

/// A side's score as the web shows it: categories as whole numbers, points to one place.
pub fn score_text(m: &Matchup, n: f64) -> String {
    if m.categories.is_some() { format!("{}", n.round() as i64) } else { one_place(n) }
}

/// To one place as JavaScript's `toFixed(1)` does: the nearest of the exact value, an exact
/// half rounded up (83.25 → 83.3, where Rust rounds ties to even), 114.35 (stored a hair under)
/// down.
fn one_place(n: f64) -> String {
    let exact = format!("{:.40}", n.abs());
    let tie = exact.split_once('.').is_some_and(|(_, f)| f.len() > 2 && &f[1..2] == "5" && f[2..].bytes().all(|b| b == b'0'));
    if tie { format!("{:.1}", n + 0.05f64.copysign(n)) } else { format!("{n:.1}") }
}

/// Points to one place, or "—" (format.ts `pts`).
pub fn pts(n: Option<f64>) -> String {
    n.map(one_place).unwrap_or_else(|| "—".into())
}

/// "Week 12" in football, else "Matchup 6".
pub fn period_label(m: &Matchup) -> String {
    format!("{} {}", if m.sport == "football" { "Week" } else { "Matchup" }, num(m.matchup_period))
}

/// "J. Smith-Njigba"; team defenses as they are (format.ts `shortName`).
pub fn short_name(p: &LineupPlayer) -> String {
    if p.espn_id.is_some_and(|i| i < 0) || p.name.ends_with("D/ST") {
        return p.name.clone();
    }
    let mut words = p.name.split_whitespace();
    match (words.next(), words.clone().next()) {
        (Some(first), Some(_)) => {
            format!("{}. {}", first.chars().next().unwrap_or(' '), words.collect::<Vec<_>>().join(" "))
        }
        _ => p.name.clone(),
    }
}

/// ESPN's default position ids, per sport (lib/fantasy/positions.ts).
pub fn position(sport: &str, id: Option<i64>) -> Option<&'static str> {
    Some(match (sport, id?) {
        ("football", 1) => "QB",
        ("football", 2) => "RB",
        ("football", 3) => "WR",
        ("football", 4) => "TE",
        ("football", 5) => "K",
        ("football", 16) => "D/ST",
        ("basketball", 1) => "PG",
        ("basketball", 2) => "SG",
        ("basketball", 3) => "SF",
        ("basketball", 4) => "PF",
        ("basketball", 5) => "C",
        ("baseball", 1) => "SP",
        ("baseball", 2) => "C",
        ("baseball", 3) => "1B",
        ("baseball", 4) => "2B",
        ("baseball", 5) => "3B",
        ("baseball", 6) => "SS",
        ("baseball", 7..=9) => "OF",
        ("baseball", 10) => "DH",
        ("baseball", 11) => "RP",
        _ => return None,
    })
}

/// Injury statuses as Sleeper's letters: Q, D, O, IR (format.ts `INJURY_ABBREV`).
pub fn injury_abbrev(status: &str) -> String {
    match status {
        "QUESTIONABLE" => "Q".into(),
        "DOUBTFUL" => "D".into(),
        "OUT" => "O".into(),
        "INJURY_RESERVE" => "IR".into(),
        "SUSPENSION" => "SUSP".into(),
        "DAY_TO_DAY" => "DTD".into(),
        "PROBABLE" => "P".into(),
        s => s.chars().take(4).collect(),
    }
}

/// "Questionable", "Day-to-day", "Ir" → the web's `injuryLabel`.
pub fn injury_label(status: &str) -> String {
    let s = status.replace("INJURY_RESERVE", "IR").replace("DAY_TO_DAY", "Day-to-day").to_lowercase().replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Maybe (yellow) or out (red).
pub fn injury_color(status: &str, k: Sig) -> Color {
    if ["QUESTIONABLE", "DAY_TO_DAY", "PROBABLE"].iter().any(|q| status.contains(q)) { k.warning } else { k.negative }
}

/// A Player's figure: points, or in a category league their day's headline (PTS, H/AB, IP).
pub fn player_figure(p: &LineupPlayer) -> String {
    match &p.day_line {
        None => pts(p.points),
        Some(line) => line
            .iter()
            .find(|l| l.label == "PTS")
            .or_else(|| line.iter().find(|l| l.label == "H/AB" || l.label == "IP"))
            .map(|l| l.value.clone())
            .unwrap_or_else(|| "—".into()),
    }
}

pub fn sport_league(sport: &str) -> Option<League> {
    match sport {
        "football" => Some(League::Nfl),
        "basketball" => Some(League::Nba),
        "baseball" => Some(League::Mlb),
        _ => None,
    }
}

/// A Lineup Player's avatar (the web's PlayerAvatar with `headshotOf`): their headshot (a
/// D/ST's team logo), else their initials in the same circle.
pub fn lineup_avatar(sport: &str, p: &LineupPlayer, size: f32, k: Sig) -> El {
    let url = fantasy_headshot(sport, p.espn_id, p.source_player_id.as_deref(), p.headshot.as_deref(), p.team_logo.as_deref());
    player_avatar(&p.name, url.as_deref(), None, size, k)
}

/// A Fantasy Player's Team as the avatar's badge wants it: its abbreviation and logo.
pub fn badge_team(abbrev: Option<&str>, logo: Option<&str>) -> Option<crate::api::TeamRef> {
    Some(crate::api::TeamRef {
        id: String::new(),
        abbreviation: abbrev?.to_string(),
        logo_url: logo.map(str::to_string),
        colors: None,
        rank: None,
        conference: None,
        name: None,
    })
}

/// A Lineup Player's Game today, and how it stands (gameState.ts).
pub struct GameState<'a> {
    pub game: &'a GameSummary,
    /// The Player's team is at home.
    pub home: bool,
    pub live: bool,
    pub upcoming: bool,
    /// Their unit on the field (football: the ball's, or the defense without it), or the
    /// Player on the court (basketball).
    pub on_field: bool,
    /// On the field inside the opponent's 20.
    pub red_zone: bool,
    /// Put off: it isn't one of this day's after all.
    pub off: bool,
    /// The schedule's, and it has started: how it stands isn't here yet.
    pub begun: bool,
    /// Its day is known, its time isn't.
    pub tbd: bool,
    /// Their Team's others that day, still to come (a doubleheader's).
    pub more: Vec<&'a GameSummary>,
}

impl GameState<'_> {
    /// The Player themselves is on the court (football knows only whose ball it is).
    pub fn on_court(&self) -> bool {
        self.on_field && matches!(self.game.league, League::Nba | League::Cbb)
    }

    /// "Q2 0:03" while live, "Final", else when it starts ("Sun 4:25 PM").
    pub fn status(&self) -> String {
        let g = self.game;
        if self.live {
            return g.situation.as_ref().map(|s| s.segment_label.clone()).unwrap_or_else(|| "Live".into());
        }
        if g.status == "final" {
            return "Final".into();
        }
        if self.off {
            return "Postponed".into();
        }
        parse_instant(&g.starts_at)
            .map(|t| t.with_timezone(&chrono::Local).format("%a %-I:%M %p").to_string())
            .unwrap_or_else(|| game_status(g))
    }

    /// When it starts, beside a day that's already named: "7:30 PM", "1:05 & 7:05 PM", and in
    /// football's week "Sun 1:00 PM".
    pub fn starts(&self) -> String {
        let weekly = self.game.league == League::Nfl;
        let clock = |g: &GameSummary| parse_instant(&g.starts_at).map(|t| t.with_timezone(&chrono::Local));
        let Some(at) = clock(self.game) else { return game_status(self.game) };
        if self.tbd {
            // A time that isn't set is written as the small hours after: the Sports Day is the one meant.
            let day = chrono::NaiveDate::parse_from_str(&self.game.sports_day, "%Y-%m-%d").unwrap_or(at.date_naive());
            return if weekly { format!("{} TBD", day.format("%a")) } else { "Time TBD".into() };
        }
        let mut times: Vec<_> = self.more.iter().filter_map(|g| clock(g)).chain([at]).collect();
        times.sort_unstable();
        let last = times.pop().unwrap_or(at);
        let half = last.format(" %p").to_string();
        let mut said: Vec<String> =
            times.iter().map(|t| t.format("%-I:%M %p").to_string()).map(|t| t.trim_end_matches(&half).to_string()).collect();
        said.push(last.format(if weekly { "%a %-I:%M %p" } else { "%-I:%M %p" }).to_string());
        said.join(" & ")
    }

    /// "vs BOS", "@ BOS", "vs BOS ×2".
    fn against(&self) -> String {
        let them = if self.home { &self.game.away_team } else { &self.game.home_team };
        let twice = if self.more.is_empty() { "" } else { " ×2" };
        format!("{} {}{twice}", if self.home { "vs" } else { "@" }, them.abbreviation)
    }
}

/// The Sports Days a Lineup's Games on `day` can be on (src/lib/fantasy/matchupWindow.ts): in
/// football the NFL week around it, Tuesday to Monday, as ESPN's matchup is; elsewhere scoring
/// is daily, so `day` alone.
pub fn matchup_window(league: League, day: chrono::NaiveDate) -> (chrono::NaiveDate, chrono::NaiveDate) {
    use chrono::Datelike;
    if league != League::Nfl {
        return (day, day);
    }
    let since_tuesday = (day.weekday().num_days_from_sunday() + 5) % 7;
    let from = day - chrono::Duration::days(i64::from(since_tuesday));
    (from, from + chrono::Duration::days(6))
}

/// A Game in the window (`countsInMatchupWindow`): by its Sports Day, or its kickoff's (a Monday
/// night kickoff stored on its UTC date, Tuesday, is still Monday's).
pub fn in_window(g: &GameSummary, (from, to): (chrono::NaiveDate, chrono::NaiveDate)) -> bool {
    let within = |d: chrono::NaiveDate| d >= from && d <= to;
    chrono::NaiveDate::parse_from_str(&g.sports_day, "%Y-%m-%d").is_ok_and(within)
        || parse_instant(&g.starts_at).map(crate::timeline::sports_day_of).is_some_and(within)
}

/// The Player's Game on `day` (a Sports Day; None, the summary: none), by their Team (or its
/// abbreviation) in the Matchup's sport, among the Games held. Those are the Sports Day the
/// Timeline shows, which can be a past one: only a Game in the Matchup's window around `day` is
/// theirs, so a Team's Final from last week never reads as this week's Game, or as in play.
pub fn game_state<'a>(s: &'a State, sport: &str, p: &LineupPlayer, day: Option<chrono::NaiveDate>) -> Option<GameState<'a>> {
    game_with(s, sport, p, day, None)
}

/// Two listings of one Game, the schedule's and the Timeline's, give its start this close.
const SAME_GAME: chrono::TimeDelta = chrono::TimeDelta::minutes(90);

/// `game_state`, and where none is held the schedule's in this scoring period (`ahead`). One held is
/// the truer: it's live, over or postponed by now.
pub fn game_with<'a>(
    s: &'a State,
    sport: &str,
    p: &LineupPlayer,
    day: Option<chrono::NaiveDate>,
    ahead: Option<(&'a Ahead, i64)>,
) -> Option<GameState<'a>> {
    let league = sport_league(sport)?;
    let window = matchup_window(league, day?);
    let theirs = ahead.and_then(|(a, _)| a.team_of(p));
    let is = |t: &crate::api::TeamRef| theirs.or(p.team_id.as_deref()).is_some_and(|id| id == t.id);
    let named = |t: &crate::api::TeamRef| p.team_abbrev.as_deref() == Some(t.abbreviation.as_str());
    let by_id = |g: &&GameSummary| is(&g.home_team) || is(&g.away_team);
    let by_abbr = |g: &&GameSummary| named(&g.home_team) || named(&g.away_team);
    let held = s.tl.games.values();
    // The phone also reads the rest of the Lineup's days; the Timeline's copy is the live one.
    #[cfg(feature = "phone")]
    let held = held.chain(s.phone.fantasy.held());
    let held = held.filter(|g| g.league == league && in_window(g, window));
    let mut all: Vec<&GameSummary> = held.clone().filter(by_id).collect();
    if all.is_empty() {
        all = held.filter(by_abbr).collect();
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|g| seen.insert(g.id.as_str()));
    if let Some((a, period)) = ahead {
        let games = a.games(period);
        let mut listed: Vec<&GameSummary> = games.iter().filter(by_id).collect();
        if listed.is_empty() {
            listed = games.iter().filter(by_abbr).collect();
        }
        let at = |g: &GameSummary| parse_instant(&g.starts_at);
        let here = all.len();
        for g in listed {
            let same = |h: &&GameSummary| at(h).zip(at(g)).is_some_and(|(x, y)| (x - y).abs() < SAME_GAME);
            // A football Team plays once a week.
            if !all[..here].iter().any(same) && (here == 0 || league != League::Nfl) {
                all.push(g);
            }
        }
    }
    // The one that's on, else the next to come, else the last one played.
    let order = |g: &GameSummary| match g.status.as_str() {
        "live" | "delayed" => 0,
        "final" => 2,
        "postponed" => 3,
        _ => 1,
    };
    all.sort_by(|a, b| {
        let (x, y) = (order(a), order(b));
        let by_time = parse_instant(&a.starts_at).cmp(&parse_instant(&b.starts_at));
        x.cmp(&y).then(if x == 2 { by_time.reverse() } else { by_time }).then_with(|| a.id.cmp(&b.id))
    });
    let g = *all.first()?;
    let home = if by_id(&g) { is(&g.home_team) } else { named(&g.home_team) };
    let live = matches!(g.status.as_str(), "live" | "delayed");
    let (mut on_field, mut red_zone) = (false, false);
    // Nobody plays in a delay, and who was on when `/live` dropped may have sat down since.
    if g.status == "live" && s.boards_are_current() {
        use crate::api::detail::SituationDetail as D;
        match g.situation.as_ref().and_then(|s| s.detail.as_deref()) {
            Some(D::Nba(c) | D::Cbb(c)) => on_field = p.player_id.as_ref().is_some_and(|id| c.on_court.contains(id)),
            Some(D::Nfl(f) | D::Cfb(f)) => {
                if let Some(ball) = &f.possession {
                    let ours = if home { &g.home_team.abbreviation } else { &g.away_team.abbreviation };
                    let has_ball = ball == p.team_abbrev.as_ref().unwrap_or(ours);
                    // The defense is on the field when the other team has the ball.
                    on_field = if p.position_id == Some(16) { !has_ball } else { has_ball };
                    // "2nd & 7 at BUF 14": inside the 20 on the defending team's side.
                    let spot = f.down_distance.as_deref().and_then(|d| d.rsplit_once(" at ")).and_then(|(_, at)| at.split_once(' '));
                    red_zone =
                        on_field && spot.is_some_and(|(side, yard)| side != ball && yard.trim().parse::<u32>().is_ok_and(|y| y <= 20));
                }
            }
            _ => {}
        }
    }
    let off = g.status == "postponed";
    // The demo's Games are all to come.
    let now = if s.is_demo() { sports_today(s).and_hms_opt(16, 0, 0).unwrap_or_default().and_utc() } else { chrono::Utc::now() };
    let tbd = ahead.is_some_and(|(a, _)| a.is_tbd(&g.id));
    let listed = ahead.is_some_and(|(a, period)| a.games(period).iter().any(|x| std::ptr::eq(x, g)));
    let begun = listed && !tbd && parse_instant(&g.starts_at).is_some_and(|t| t <= now);
    let upcoming = !live && !off && !begun && g.status != "final";
    let more = if upcoming { all[1..].iter().copied().filter(|g| order(g) == 1).collect() } else { vec![] };
    Some(GameState { game: g, home, live, upcoming, on_field, red_zone, off, begun, tbd, more })
}

/// The Viewer's Starters whose Game is on now, and those still to come.
pub fn starters_in_play(s: &State, m: &Matchup) -> (usize, usize) {
    starters_with(s, m, None)
}

/// `starters_in_play`, by a schedule that has Games the Timeline doesn't yet (football's Sunday).
pub fn starters_with(s: &State, m: &Matchup, ahead: Option<&Ahead>) -> (usize, usize) {
    let ahead = ahead.zip(m.scoring_period);
    let mut live = 0;
    let mut to_go = 0;
    let today = Some(sports_today(s));
    for p in m.mine.lineup.iter().filter(|p| p.starter) {
        match game_with(s, &m.sport, p, today, ahead) {
            Some(g) if g.live => live += 1,
            Some(g) if g.upcoming => to_go += 1,
            _ => {}
        }
    }
    (live, to_go)
}

/// Who plays on a day that isn't over, of each side's Starters: the Viewer's, and the other's. None
/// where its Games aren't all known.
pub(crate) fn playing_on(s: &State, id: &str, m: &Matchup, period: i64) -> Option<(usize, Option<usize>)> {
    let date = ahead::date_of(s, id, m, period);
    let all = ahead::of(s, id).filter(|a| a.knows(period) && date >= sports_today(s))?;
    let read = s.fx.leagues.get(id).and_then(|e| e.day_load(period)).and_then(Load::ready).and_then(Option::as_ref);
    let (mine, theirs) = match read {
        Some(d) => (d.mine.as_slice(), d.opponent.as_deref()),
        None => (m.mine.lineup.as_slice(), m.opponent.as_ref().map(|o| o.lineup.as_slice())),
    };
    let plays = |p: &&LineupPlayer| game_with(s, &m.sport, p, Some(date), Some((all, period))).is_some_and(|g| !g.off);
    let count = |side: &[LineupPlayer]| side.iter().filter(|p| p.starter).filter(plays).count();
    Some((count(mine), theirs.map(count)))
}

/// "8 v 6".
pub(crate) fn versus((mine, theirs): (usize, Option<usize>)) -> String {
    theirs.map_or_else(|| mine.to_string(), |t| format!("{mine} v {t}"))
}

/// Categories won, lost and tied, from the Viewer's side.
pub fn tally(cats: &[CategoryResult]) -> (usize, usize, usize) {
    let count = |w: &str| cats.iter().filter(|c| c.leader.as_deref() == Some(w)).count();
    (count("mine"), count("opponent"), count("tie"))
}

/// "6–2–1" (ties only when there are any).
pub fn record_text(w: usize, l: usize, t: usize) -> String {
    if t > 0 { format!("{w}–{l}–{t}") } else { format!("{w}–{l}") }
}

/// How far a category leans toward its leader (categories.ts `categoryLean`): 1 the Viewer's
/// all the way, −1 the opponent's, at least a sliver either way once someone leads.
pub fn category_lean(c: &CategoryResult) -> f64 {
    let sign = match c.leader.as_deref() {
        Some("mine") => 1.0,
        Some("opponent") => -1.0,
        _ => return 0.0,
    };
    let size = match (c.mine_value, c.opponent_value) {
        (Some(a), Some(b)) => {
            let scale = a.abs().max(b.abs());
            if scale == 0.0 { 0.0 } else { (a - b).abs() / scale }
        }
        _ => 1.0,
    };
    sign * size.sqrt().clamp(0.12, 1.0)
}

/// Today's Sports Day (rolling over at 6am Eastern): the server's, or the clock's once that's
/// later (the Mac slept through days, and nothing has told the Timeline yet). The demo keeps its
/// own day.
pub fn sports_today(s: &State) -> chrono::NaiveDate {
    let told = chrono::NaiveDate::parse_from_str(&s.view.today, "%Y-%m-%d").ok();
    if s.is_demo() {
        return told.unwrap_or_else(|| chrono::Local::now().date_naive());
    }
    let clock = crate::timeline::sports_day_of(chrono::Utc::now());
    told.map_or(clock, |t| t.max(clock))
}

/// A Matchup day's Sports Day: today's, shifted by how far the day is from the Matchup's
/// current one (format.ts `daySportsDay`).
pub(crate) fn day_date(m: &Matchup, day: i64, today: chrono::NaiveDate) -> chrono::NaiveDate {
    today + chrono::Duration::days(day - m.scoring_period.unwrap_or(day))
}

/// "Today", "Yesterday", "Tomorrow", else "Sat, Oct 11" (format.ts `dayLabel`).
pub fn day_label(m: &Matchup, day: i64, today: chrono::NaiveDate) -> String {
    match day - m.scoring_period.unwrap_or(day) {
        0 => "Today".into(),
        -1 => "Yesterday".into(),
        1 => "Tomorrow".into(),
        _ => day_date(m, day, today).format("%a, %b %-d").to_string(),
    }
}

// ---------------------------------------------------------------- The scoreboard

/// Both sides' names, records and scores facing each other, and the meter with its label row
/// under them (MatchupScoreboard): the Viewer's points against their projection, else their
/// share of the points or categories. `in_play`: the Viewer's Starters live and to go.
pub fn scoreboard(m: &Matchup, own: bool, in_play: Option<(usize, usize)>, compact: bool, colors: Option<(Color, Color)>, k: Sig) -> El {
    let theirs = m.opponent.as_ref();
    let leading = theirs.is_some_and(|o| m.mine.score > o.score);
    let big = if compact { NUM_COMPACT } else { NUM_HERO };
    let record = rune::tok::TextStyle::new(11.0, 400.0).features("\"tnum\"");
    // "You" stays whole beside a name too long for its half.
    let side = |name: &str, you: bool, rec: Option<&String>, score: String, ink: Color, lit: bool, right: bool| {
        let mut c = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0);
        if right {
            c = c.items_end();
        }
        let name = text(name.to_uppercase()).font(LABEL_3XS).color(ink).truncate().shrink().min_w(0.0);
        c = c.child(if you { row().max_w_full().min_w(0.0).child(name).child(text(" · YOU").font(LABEL_3XS).color(ink)) } else { name });
        if let Some(r) = rec {
            c = c.child(text(r.clone()).font(record).color(k.muted));
        }
        c.child(text(score).font(big).color(if lit { k.live } else { k.fg }).mt(6.0))
    };
    let (mine_ink, their_ink) = colors.unwrap_or((k.muted, k.muted));
    let mut top = row().w_full().items_end().child(side(
        &m.mine.name,
        own,
        m.mine.record.as_ref(),
        score_text(m, m.mine.score),
        mine_ink,
        // The phone's is orange only while it's being played.
        own && leading && (k.glass.is_none() || in_play.is_some_and(|(live, _)| live > 0)),
        false,
    ));
    top = top.child(label("vs", k).px(6.0).pb(8.0));
    top = match theirs {
        Some(o) => top.child(side(&o.name, false, o.record.as_ref(), score_text(m, o.score), their_ink, false, true)),
        None => top.child(col().w(0.0).grow(1.0).items_end().child(label("Bye week", k).pb(8.0))),
    };
    let mut c = col()
        .key("scoreboard")
        .role("group")
        .label(match theirs {
            Some(o) => format!("{} {}, {} {}", m.mine.name, score_text(m, m.mine.score), o.name, score_text(m, o.score)),
            None => format!("{}, bye week", m.mine.name),
        })
        .w_full()
        .child(top);
    let Some(o) = theirs else { return c };
    // On a small phone every figure is whole: a shorter word, and a second line if it takes one.
    let whole = compact && k.glass.is_some();
    // The meter and what its ends say (MatchupHero.tsx `meterReading`).
    let (value, left, right) = match (m.categories.is_some(), m.mine.projected) {
        (false, Some(p)) if p > 0.0 => (
            m.mine.score / p,
            format!("{} {}", if whole { "Proj" } else { "Projected" }, pts(Some(p))),
            o.projected.map(|p| pts(Some(p))).unwrap_or_default(),
        ),
        _ => {
            let total = m.mine.score + o.score + if m.categories.is_some() { m.ties.unwrap_or(0) as f64 } else { 0.0 };
            (if total > 0.0 { m.mine.score / total } else { 0.5 }, m.mine.abbrev.clone(), o.abbrev.clone())
        }
    };
    let middle = if m.categories.is_some() {
        format!("{} categories", record_text(m.mine.score as usize, o.score as usize, m.ties.unwrap_or(0) as usize))
    } else {
        match in_play {
            Some((live, to_go)) if live + to_go > 0 => {
                let mut parts = vec![];
                if live > 0 {
                    parts.push(format!("{live} in play"));
                }
                if to_go > 0 {
                    parts.push(format!("{to_go} to go"));
                }
                parts.join(" · ")
            }
            _ => String::new(),
        }
    };
    c = c.child(segmented_meter(value, 24, compact || k.glass.is_some(), k).mt(if compact { 10.0 } else { 14.0 }));
    let fit = |e: El| if whole { e.shrink_by(0.0) } else { e.truncate().shrink().min_w(0.0) };
    let labels = row().w_full().gap(8.0).justify_between().mt(6.0);
    let mut labels = if whole { labels.flex_wrap() } else { labels }.child(fit(label(left, k)));
    if !middle.is_empty() {
        labels = labels.child(fit(label(middle, k).key("in-play-count")));
    }
    c.child(labels.child(fit(label(right, k))))
}

/// The pinned header: a light while the Viewer has Starters in play, the provider, the period,
/// then the scoreboard.
/// `marks`: what the phone puts at its sides: the way back to the Viewer's own, and which of the league's this is.
pub(crate) fn pinned_header(
    s: &State,
    l: &FantasyLeague,
    m: &Matchup,
    own: bool,
    colors: (Color, Color),
    marks: (Option<El>, Option<El>),
    k: Sig,
) -> El {
    let in_play = own.then(|| starters_in_play(s, m));
    let source = if l.provider == "sleeper" { "Sleeper" } else { "ESPN Fantasy" };
    let mut lead = row().gap(8.0).center_y().min_w(0.0);
    if in_play.is_some_and(|(live, _)| live > 0) {
        lead = lead.child(led_lit(8.0).key("in-play-led").role("img").label("Starters in play"));
    }
    lead = match marks.0 {
        Some(back) => lead.child(back),
        None => lead.child(label(source, k).truncate()),
    };
    let period = label(period_label(m), k);
    let head = match marks.1 {
        // The mark in the middle, whatever's at its sides.
        Some(mark) => row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(lead.w(0.0).grow(1.0))
            .child(mark)
            .child(row().w(0.0).grow(1.0).min_w(0.0).justify_end().child(period.truncate())),
        None => row().w_full().justify_between().center_y().child(lead).child(period),
    };
    col().key("matchup-score").w_full().gap(8.0).child(head).child(scoreboard(m, own, in_play, true, Some(colors), k))
}

// ---------------------------------------------------------------- Categories

/// One category's figures either side of its name, and the lean under them (CategoryBars).
fn category_row(c: &CategoryResult, shown: Option<&CategoryResult>, loading: bool, mine: Color, theirs: Color, k: Sig) -> El {
    let leader = shown.and_then(|r| r.leader.as_deref());
    let figure = |side_mine: bool| -> El {
        let v = if loading {
            "…".to_string()
        } else {
            shown.map(|r| if side_mine { r.mine.clone() } else { r.opponent.clone() }).unwrap_or_else(|| "—".into())
        };
        let leads = leader == Some(if side_mine { "mine" } else { "opponent" });
        let trails = leader == Some(if side_mine { "opponent" } else { "mine" });
        let ink = if leads {
            if side_mine { mine } else { theirs }
        } else if trails {
            k.fg.alpha(0.55)
        } else {
            k.fg
        };
        text(v).font(if leads { FIGURE_BOLD } else { FIGURE }).color(ink)
    };
    let lean = shown.map(category_lean).unwrap_or(0.0);
    let who = match leader {
        Some("mine") => "you lead",
        Some("opponent") => "they lead",
        Some("tie") => "tied",
        _ => "no stats yet",
    };
    let fig = |s: bool| shown.map(|r| if s { r.mine.clone() } else { r.opponent.clone() }).unwrap_or_default();
    col()
        .key(format!("category-{}", c.label))
        .role("listitem")
        .label(format!("{}{}: {} to {}, {who}", c.label, if c.reverse { " (lower is better)" } else { "" }, fig(true), fig(false)))
        .w_full()
        .gap(6.0)
        .px(6.0)
        .py(6.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(row().w(0.0).grow(1.0).justify_end().child(figure(true)))
                .child(label(c.label.clone(), k).w(48.0).center().pb(2.0))
                .child(row().w(0.0).grow(1.0).child(figure(false))),
        )
        .child(lean_meter(lean, mine, theirs, k))
}

/// The categories in a panel: a legend, the Matchup's record (or the toggle between the
/// Matchup's totals and the day's), a row per category.
/// `phone`: keys a finger can hit, and nothing the score over it has said.
pub(crate) fn category_bars(
    s: &State,
    id: &str,
    m: &Matchup,
    e: Option<&LeagueExtras>,
    colors: (Color, Color),
    phone: bool,
    k: Sig,
) -> Option<El> {
    let cats = m.categories.as_ref().filter(|c| !c.is_empty())?;
    let summary = e.is_some_and(|e| e.summary);
    let day = e.and_then(|e| e.day);
    // The day the toggle can show: today's (from the Matchup), or the day in view once read.
    let day_cats: Option<(String, Option<&Vec<CategoryResult>>)> = if summary {
        None
    } else {
        match day {
            None => m.today.as_ref().map(|t| ("Today".to_string(), Some(t))),
            Some(d) => Some((
                ahead::name_of(s, id, m, d),
                match e.and_then(|e| e.day_load(d)) {
                    Some(Load::Ready(Some(r))) => Some(&r.categories),
                    _ => None,
                },
            )),
        }
    };
    let show_day = day_cats.is_some() && e.is_some_and(|e| e.day_view);
    let (w, l, t) = tally(cats);
    let headline: El = match &day_cats {
        Some((name, cats_day)) => {
            let opt = |key: &'static str, on: bool, title: String, rec: String, to_day: bool| {
                let id = id.to_string();
                let e = segment(
                    row()
                        .key(key)
                        .role("radio")
                        .label(format!("{title} {rec}"))
                        .focusable(true)
                        .press_on_return()
                        .gap(5.0)
                        .child(label(title, k).color(segment_ink(on, k)))
                        // The phone has the Matchup's own as its score, just above.
                        .children((!phone || to_day).then(|| text(rec).font(LABEL_3XS_BOLD).color(segment_ink(on, k))))
                        .on_press(move |s: &mut State| s.set_day_view(&id, to_day)),
                    on,
                    k,
                );
                // At large text a long day's name goes over its record.
                if phone { e.min_h(38.0).radius(19.0).px(7.0).flex_wrap().justify_center().w(0.0).grow(1.0).min_w(0.0) } else { e }
            };
            let day_rec = cats_day.map(|c| {
                let (w, l, t) = tally(c);
                record_text(w, l, t)
            });
            let tray = well(
                row().key("category-view").role("radiogroup").label("Show categories for").focus_group().gap(2.0).padding(3.0).radius(10.0),
                k,
            )
            .child(opt("category-view-matchup", !show_day, "Matchup".into(), record_text(w, l, t), false))
            .child(opt("category-view-day", show_day, name.clone(), day_rec.unwrap_or_else(|| "…".into()), true));
            if phone { tray.w_full().min_w(0.0).radius(22.0) } else { tray }
        }
        None => text(record_text(w, l, t)).font(TEXT_XS_SEMI).color(k.fg),
    };
    let swatch =
        |c: Color, name: &str| row().gap(5.0).center_y().child(el().size(8.0, 8.0).radius(2.0).fill(c)).child(label(name.to_string(), k));
    let mut legend = row().gap(10.0).center_y().child(swatch(colors.0, &m.mine.abbrev));
    if let Some(o) = &m.opponent {
        legend = legend.child(swatch(colors.1, &o.abbrev));
    }
    let mut list = col().key("categories").role("list").label("Categories").w_full().gap(4.0).pt(4.0);
    let loading = show_day && day_cats.as_ref().is_some_and(|(_, c)| c.is_none());
    for c in cats {
        let shown = if show_day {
            day_cats
                .as_ref()
                .and_then(|(_, d)| d.and_then(|d| d.iter().find(|x| x.stat_id.is_some() && x.stat_id == c.stat_id || x.label == c.label)))
        } else {
            Some(c)
        };
        list = list.child(category_row(c, shown, loading, colors.0, colors.1, k));
    }
    Some(
        col().key("category-bars").w_full().child(section_label("Categories", None, None, k)).child(
            panel(k)
                .px(12.0)
                .py(12.0)
                .gap(6.0)
                .children(match (phone, &day_cats) {
                    // Whose each color is, and the record, are the score's to say on the phone.
                    (true, None) => None,
                    (true, Some(_)) => Some(headline),
                    _ => Some(row().w_full().justify_between().center_y().gap(8.0).child(legend).child(headline)),
                })
                .child(list),
        ),
    )
}

// ---------------------------------------------------------------- Days

/// Which part of a category Matchup is in view, stepped with ‹ › ([ and ]) or picked from
/// every day at once (MatchupDays).
pub(crate) fn day_nav(s: &State, id: &str, m: &Matchup, e: Option<&LeagueExtras>, phone: bool, k: Sig) -> Option<El> {
    m.categories.as_ref()?;
    let mut days: Vec<i64> = m.days.clone().unwrap_or_default();
    days.extend(m.scoring_period);
    days.sort_unstable();
    days.dedup();
    if days.is_empty() {
        return None;
    }
    let today = m.scoring_period;
    let summary = e.is_some_and(|e| e.summary);
    let cur = e.and_then(|e| e.day).or(today);
    let at = if summary { None } else { cur.and_then(|d| days.iter().position(|x| *x == d)) };
    let name = if summary { "Summary".to_string() } else { cur.map(|d| ahead::name_of(s, id, m, d)).unwrap_or_else(|| "Today".into()) };
    let detail = if summary {
        if phone { "All days" } else { "The whole matchup so far" }.to_string()
    } else {
        match (cur, m.days.as_ref()) {
            (Some(d), Some(ds)) if ds.contains(&d) => format!("Day {} of {}", ds.iter().position(|x| *x == d).unwrap_or(0) + 1, ds.len()),
            _ => "Before the matchup".into(),
        }
    };
    let playing = |d: i64| if phone { playing_on(s, id, m, d) } else { None };
    // How many play says more than how far along it is.
    let detail = match cur.filter(|_| !summary).and_then(playing) {
        Some(n) => format!("{} playing", versus(n)),
        None => detail,
    };
    let open = e.is_some_and(|e| e.days_open);
    let arrow = |key: &'static str, glyph: &str, cmd: &'static str, on: bool| {
        let name = fx::command(cmd).map(|c| c.name).unwrap_or(glyph);
        let side = if phone { 44.0 } else { 36.0 };
        let b = row()
            .key(key)
            .role("button")
            .label(name.to_string())
            .focusable(on)
            .disabled(!on)
            .press_on_return()
            .size(side, side)
            .radius(10.0)
            .center()
            .opacity(if on { 1.0 } else { 0.3 })
            .child(text(glyph.to_string()).font(rune::tok::TextStyle::new(20.0, 600.0)).color(k.fg))
            .on_press({
                let (id, days) = (id.to_string(), days.clone());
                move |s: &mut State, tx: &mut rune::Tx| {
                    if phone {
                        s.step_day(&id, &days, cmd == "fantasy.day.next");
                    } else {
                        crate::keys::run(s, cmd, tx);
                    }
                }
            });
        if phone { key_cap(b, false, k) } else { super::keys::shortcut(key_cap(b.child(super::keys::hint(cmd, k)), false, k), cmd) }
    };
    let toggle_id = id.to_string();
    let middle = col()
        .key("day-label")
        .role("button")
        .label(format!("{name}: choose a day or the summary"))
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .w(0.0)
        .grow(1.0)
        .items_center()
        .gap(1.0)
        .py(if phone { 5.0 } else { 2.0 })
        .radius(10.0)
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(text(name.clone()).key("day-name").role("status").label(name.clone()).font(TEXT_SM_SEMI).color(k.fg))
                .child(text(if open { "▴" } else { "▾" }).font(LABEL_3XS).color(k.muted)),
        )
        .child(label(detail, k))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            s.toggle_days(&toggle_id);
            // The one in view among them, where they're more than fit.
            if phone {
                let key = if summary { "day-pill-summary".into() } else { format!("day-pill-{}", cur.unwrap_or(0)) };
                tx.scroll_into_view_in("day-pills", key);
            }
        });
    let nav = well(row().key("day-stepper").role("toolbar").label("Matchup day").w_full().gap(6.0).padding(6.0).radius(14.0).center_y(), k)
        .child(arrow("day-prev", "‹", "fantasy.day.previous", at.is_some_and(|i| i > 0)))
        .child(middle)
        .child(arrow("day-next", "›", "fantasy.day.next", at.is_some_and(|i| i + 1 < days.len())));
    let mut c = col().key("days").w_full().gap(6.0).child(nav);
    if open {
        let has_summary = m.mine.summary.is_some();
        let mut pills = row().key("day-pills").role("listbox").label("Matchup days").focus_group().gap(6.0).padding(6.0).pb(8.0);
        let pill =
            |key: String, top: String, bottom: String, playing: Option<String>, selected: bool, is_today: bool| {
                key_cap(
                    col()
                        .key(key)
                        .role("option")
                        .label(match &playing {
                            Some(n) => format!("{top} {bottom}, {n} playing"),
                            None => format!("{top} {bottom}"),
                        })
                        .checked(selected)
                        .focusable(true)
                        .focus_selected(selected)
                        .press_on_return()
                        .items_center()
                        .px(10.0)
                        .py(if phone { 9.0 } else { 4.0 })
                        .radius(10.0)
                        .child(
                            text(top.to_uppercase())
                                .font(if selected { LABEL_3XS_BOLD } else { LABEL_3XS })
                                .color(if selected || is_today { k.fg } else { k.muted }),
                        )
                        .child(text(bottom).font(LABEL_3XS).color(k.muted))
                        .children(playing.map(|n| text(n).font(LABEL_3XS_BOLD).color(k.fg))),
                    selected,
                    k,
                )
            };
        if has_summary {
            let id = id.to_string();
            pills = pills.child(
                pill("day-pill-summary".into(), "Summary".into(), "All days".into(), None, summary, false)
                    .on_press(move |s: &mut State| s.show_summary(&id)),
            );
        }
        for d in &days {
            let date = ahead::date_of(s, id, m, *d);
            let is_today = date == sports_today(s);
            let top = if is_today { "Today".to_string() } else { date.format("%a").to_string() };
            let (id, d) = (id.to_string(), *d);
            pills = pills.child(
                pill(
                    format!("day-pill-{d}"),
                    top,
                    date.format("%b %-d").to_string(),
                    playing(d).map(versus),
                    !summary && cur == Some(d),
                    is_today,
                )
                .on_press(move |s: &mut State| s.set_day(&id, Some(d))),
            );
        }
        c = c.child(well(col().w_full().radius(14.0), k).child(pills.scroll_x()));
    }
    Some(c)
}

// ---------------------------------------------------------------- Points Lineups

/// Everything a Lineup row needs to know about where it sits.
pub(crate) struct Rows<'a> {
    pub(crate) s: &'a State,
    pub(crate) id: &'a str,
    pub(crate) sport: &'a str,
    /// The league, when the left side is the Viewer's own (⌫ on it asks to drop the Player).
    pub(crate) owner: Option<&'a str>,
    pub(crate) open: Option<&'a str>,
    /// The Sports Day the Lineups are for, whose Games they show (None: the summary's, none).
    pub(crate) day: Option<chrono::NaiveDate>,
    /// How wide the pane's content sets (`content_width`).
    pub(crate) width: f32,
    /// On the phone: a name opens its Player, the figure its breakdown, each as tall as a finger.
    pub(crate) phone: bool,
    /// Every Game of the Lineup's days is held, so a Player without one has none.
    pub(crate) knows_games: bool,
    /// The day's Games by the schedule, and its scoring period.
    pub(crate) ahead: Option<(&'a Ahead, i64)>,
    /// A day that isn't over, on the phone: who plays is what there is to see.
    pub(crate) to_come: bool,
    pub(crate) k: Sig,
}

impl<'a> Rows<'a> {
    fn game(&self, p: &LineupPlayer) -> Option<GameState<'a>> {
        game_with(self.s, self.sport, p, self.day, self.ahead)
    }
}

/// On the phone, a tap opens the Player, when they're one of ours.
fn opens_player(e: El, player: Option<&str>) -> El {
    #[cfg(feature = "phone")]
    if let Some(id) = player {
        use crate::phone::nav;
        let id = id.to_string();
        return e.on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, nav::Page::Player(id.clone()), tx));
    }
    let _ = player;
    e
}

/// The Player's Game across the bottom of their cell: their team and score, the opponent's,
/// and its state; quieter before kickoff, warm while live (Lineup.tsx `GameStrip`).
fn game_strip(p: &LineupPlayer, g: &GameState, phone: bool, k: Sig) -> El {
    let game = g.game;
    let (ours, theirs) = if g.home { (&game.home_team, &game.away_team) } else { (&game.away_team, &game.home_team) };
    let (our_score, their_score) = if g.home { (game.score.home, game.score.away) } else { (game.score.away, game.score.home) };
    let started = !g.upcoming && !g.off && !g.begun;
    let strip = rune::tok::TextStyle::new(11.0, 600.0).features("\"tnum\"");
    let mut left = row().gap(4.0).center_y().w(0.0).grow(1.0).min_w(0.0).child(team_logo(ours, 13.0)).child(
        text(p.team_abbrev.clone().unwrap_or_else(|| ours.abbreviation.clone())).font(strip).color(k.fg).truncate().shrink().min_w(0.0),
    );
    let mut right = row().gap(4.0).center_y().w(0.0).grow(1.0).min_w(0.0).justify_end();
    if started {
        left = left.child(text(num(our_score)).font(strip).color(k.fg));
        right = right.child(text(num(their_score)).font(strip).color(k.fg));
    }
    right = right
        .child(text(theirs.abbreviation.clone()).font(strip).color(k.fg).truncate().shrink().min_w(0.0))
        .child(team_logo(theirs, 13.0));
    let mid = if started {
        "-"
    } else if g.home {
        "vs"
    } else {
        "@"
    };
    let mut status = row().gap(4.0).center_y().justify_center().w_full();
    if g.live {
        status = status.child(led_lit(6.0));
    }
    status = status.child(
        text(if phone && (g.upcoming || g.begun) { g.starts() } else { g.status() }.to_uppercase()).font(LABEL_3XS).color(if g.live {
            k.live
        } else {
            k.muted
        }),
    );
    well(col().key("game-strip").w_full().gap(4.0).px(6.0).py(4.0).radius(10.0), k)
        .opacity(if g.upcoming { 0.8 } else { 1.0 })
        .child(row().w_full().gap(4.0).center_y().child(left).child(text(mid).font(strip).color(k.muted)).child(right))
        .child(status)
}

/// A Starter's cell while their unit is on the field: its color, and how strong at the edge.
fn field_wash(red_zone: bool, k: Sig) -> (Color, f32) {
    let c = match (red_zone, k.dark) {
        (true, _) => k.live,
        (_, true) => rgb(0xf5c451),
        _ => rgb(0xd99a06),
    };
    (c, if k.dark { 0.26 } else { 0.18 })
}

/// One side of a Lineup row (PlayerCell): avatar, name and figure abreast; position · team ·
/// injury under the name, the projection under the figure; the Game as a strip.
fn player_cell(r: &Rows, p: Option<&LineupPlayer>, right: bool, cell_key: String, open_key: String, owner: Option<&str>) -> El {
    let k = r.k;
    let mut cell = col().key(cell_key).w(0.0).grow(1.0).min_w(0.0).gap(4.0).px(4.0).py(6.0).radius(10.0);
    let Some(p) = p else { return cell.min_h(56.0) };
    let state = r.game(p);
    let unplayed = if p.day_line.is_none() {
        state.as_ref().is_some_and(|g| g.upcoming) || (state.is_none() && p.points.unwrap_or(0.0) == 0.0)
    } else {
        state.as_ref().is_some_and(|g| g.upcoming)
    };
    let pos = position(r.sport, p.position_id);
    let open = r.open == Some(open_key.as_str());
    // The web gives a basketball Lineup's names in full.
    let whole = r.phone && r.sport == "basketball";
    let short = if whole { p.name.clone() } else { short_name(p) };
    let name_font = if short.chars().count() > 14 {
        NAME_XS
    } else if short.chars().count() > 11 {
        NAME_SM
    } else {
        NAME
    };
    // Their own team's ink, from their Game.
    let ink = state.as_ref().filter(|_| k.glass.is_none()).and_then(|g| {
        let team = if g.home { &g.game.home_team } else { &g.game.away_team };
        // On the wash where it's strongest, when their unit is on the field.
        let on = if k.glass.is_some() && g.on_field {
            srgb_mix(k.surface, k.fg, 0.07)
        } else if g.on_court() {
            srgb_mix(k.surface, signal(), floor_share(k))
        } else if g.on_field {
            let (c, a) = field_wash(g.red_zone, k);
            srgb_mix(k.surface, c, a)
        } else {
            k.surface
        };
        team_ink(team.colors.as_ref(), k).map(|c| readable(c, on))
    });
    let name = text(short.clone()).font(name_font).color(ink.unwrap_or(k.fg));
    // A phone's half is narrow: a long name takes a second line, not "P. Maho…".
    let name = if r.phone { name.wrap().max_lines(3).shrink().min_w(0.0) } else { name.truncate().shrink().min_w(0.0) };
    let mut meta = row().gap(4.0).center_y().min_w(0.0);
    if right {
        meta = meta.justify_end();
    }
    if let Some(pos) = pos {
        meta = meta.child(text(pos).font(META_BOLD).color(position_color(pos, k).unwrap_or(k.muted)));
    }
    if pos.is_some() && p.team_abbrev.is_some() {
        meta = meta.child(text("·").font(META).color(k.muted.alpha(0.6)));
    }
    if let Some(t) = &p.team_abbrev {
        let pip = state.as_ref().map(|g| team_color(if g.home { &g.game.home_team } else { &g.game.away_team }));
        meta = meta.child(row().gap(3.0).center_y().child(team_pip(pip, 6.0, k)).child(text(t.clone()).font(META).color(k.muted)));
    }
    if let Some(i) = &p.injury {
        meta = meta.child(text(injury_abbrev(i)).font(META_BOLD).color(injury_color(i, k)).help(injury_label(i)));
    }
    let mut who = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(name).child(meta);
    if right {
        who = who.items_end();
    }
    let figure = text(player_figure(p)).font(NUM_CELL).color(if unplayed { k.muted.alpha(0.6) } else { k.fg });
    let mut fig = col().gap(4.0).px(2.0).py(2.0).radius(10.0).fill(if open { k.well } else { Color::TRANSPARENT }).child(figure);
    fig = if right { fig.items_start() } else { fig.items_end() };
    if p.day_line.is_none()
        && let Some(pr) = p.projected
    {
        fig = fig.child(text(pts(Some(pr))).font(rune::tok::TextStyle::new(11.0, 400.0).features("\"tnum\"")).color(k.muted));
    }
    let avatar = lineup_avatar(r.sport, p, 22.0, k);
    if r.phone {
        return phone_cell(r, p, right, state.as_ref(), Halves { who, fig, avatar }, open_key, cell);
    }
    let top = if right {
        row().w_full().gap(4.0).items_start().child(fig).child(who).child(avatar)
    } else {
        row().w_full().gap(4.0).items_start().child(avatar).child(who).child(fig)
    };
    let label = format!(
        "{}, {}{}, {}{}{}. {}",
        p.name,
        if p.slot == "Bench" { "bench".to_string() } else { p.slot.clone() },
        p.team_abbrev.as_deref().map(|t| format!(", {t}")).unwrap_or_default(),
        if p.day_line.is_none() { format!("{} points", pts(p.points)) } else { format!("today {}", player_figure(p)) },
        p.projected.filter(|_| p.day_line.is_none()).map(|x| format!(", projected {}", pts(Some(x)))).unwrap_or_default(),
        p.injury.as_deref().map(|i| format!(", {}", injury_label(i))).unwrap_or_default(),
        if open { "Hide breakdown" } else { "Show breakdown" }
    );
    let id = r.id.to_string();
    let toggle = open_key.clone();
    cell = on_field(cell, state.as_ref(), right, k);
    let field = match &state {
        Some(g) if g.red_zone => ", in the red zone",
        Some(g) if g.on_court() => ON_COURT,
        Some(g) if g.on_field => ", on the field",
        _ => "",
    };
    let mut cell = cell
        .role("listitem")
        .label(format!("{label}{field}"))
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .focus_fill(k.well)
        .child(top)
        .on_press(move |s: &mut State| s.toggle_cell(&id, &toggle));
    if let Some(g) = &state {
        cell = cell.child(game_strip(p, g, false, k));
    }
    if let Some(league) = owner {
        let (league, player) =
            (league.to_string(), crate::api::actions::MovePlayer { espn_id: p.espn_id.unwrap_or(0), name: p.name.clone() });
        cell = cell
            .on_focus_change(move |s: &mut State, on, _| {
                if on {
                    s.fx.focused = Some((league.clone(), player.clone()));
                } else if s.fx.focused.as_ref().is_some_and(|(_, f)| f.name == player.name) {
                    s.fx.focused = None;
                }
            })
            // ⌫ drops (the keymap's fantasy.drop-player), before the Lineup's roving focus.
            .on_key(crate::keys::plain);
    }
    cell
}

/// What VoiceOver adds for a Player on the court.
pub(crate) const ON_COURT: &str = ", on the court";

/// How much of the light is in the row of a Player on the court.
fn floor_share(k: Sig) -> f32 {
    if k.dark { 0.12 } else { 0.08 }
}

/// A Player on the court: their row lit, flat across so a table's two halves meet unseen.
pub(crate) fn floor_tint(e: El, k: Sig) -> El {
    if k.glass.is_some() {
        return e.fill(k.fg.alpha(0.07));
    }
    e.fill(signal().alpha(floor_share(k)))
}

/// And its outer edge, solid.
pub(crate) fn floor_bar(e: El, right: bool) -> El {
    e.box_shadow(edge(signal(), right))
}

fn edge(color: Color, right: bool) -> rune::Shadow {
    rune::Shadow { x: if right { -3.0 } else { 3.0 }, y: 0.0, blur: 0.0, spread: 0.0, color, inset: true }
}

/// A Player on the court, lit as in a box score; or their unit on the field: the side's edge lit, a
/// wash fading in from it (styles.css `.field-state`).
fn on_field(cell: El, state: Option<&GameState>, right: bool, k: Sig) -> El {
    let Some(g) = state.filter(|g| g.on_field) else { return cell };
    if g.on_court() {
        return floor_bar(floor_tint(cell, k), right);
    }
    if k.glass.is_some() {
        // Flat, as on a court: an edge, and no glow.
        let c = if g.red_zone { signal() } else { k.fg };
        return cell.fill(k.fg.alpha(0.07)).box_shadow(edge(c, right));
    }
    let (c, a) = field_wash(g.red_zone, k);
    let angle = if right { 3.0 * std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
    cell.linear_gradient(angle, [(0.0, c.alpha(a)), (0.85, c.alpha(0.0)), (1.0, c.alpha(0.0))]).box_shadow(edge(c, right))
}

/// A cell's parts: who they are, their figure, their face.
struct Halves {
    who: El,
    fig: El,
    avatar: El,
}

/// The narrowest a phone's Lineup sets a name beside its figure; under it, one over the other.
const PHONE_ABREAST: f32 = 300.0;

/// `player_cell` for a finger: the name opens the Player, the figure their breakdown.
fn phone_cell(r: &Rows, p: &LineupPlayer, right: bool, state: Option<&GameState>, parts: Halves, open_key: String, cell: El) -> El {
    let k = r.k;
    let Halves { who, fig, avatar } = parts;
    let abreast = r.width >= PHONE_ABREAST;
    let open = r.open == Some(open_key.as_str());
    let doing = match state {
        Some(g) if g.red_zone => ", in the red zone",
        Some(g) if g.on_court() => ON_COURT,
        Some(g) if g.on_field => ", on the field",
        _ => "",
    };
    let side = if right { "r" } else { "l" };
    let mut name = row().key(format!("who-{open_key}")).min_h(44.0).min_w(0.0).gap(4.0).items_start();
    if p.player_id.is_some() {
        name = name.role("button").focusable(true);
    }
    let name = name.label(format!("{}{doing}", p.name));
    let name = opens_player(if right { name.child(who).child(avatar) } else { name.child(avatar).child(who) }, p.player_id.as_deref());
    let id = r.id.to_string();
    let said = if p.day_line.is_none() { format!("{} points", pts(p.points)) } else { format!("today {}", player_figure(p)) };
    let projected = p.projected.filter(|_| p.day_line.is_none()).map(|x| format!(", projected {}", pts(Some(x)))).unwrap_or_default();
    let fig = fig
        .key(format!("fig-{open_key}-{side}"))
        .role("button")
        .label(format!("{}: {said}{projected}. {} breakdown", short_name(p), if open { "Hide" } else { "Show" }))
        .expanded(open)
        .focusable(true)
        .min_h(44.0)
        .min_w(44.0)
        .on_press(move |s: &mut State| s.toggle_cell(&id, &open_key));
    let top = match (abreast, right) {
        (true, true) => row().w_full().gap(4.0).items_start().child(fig).child(name.w(0.0).grow(1.0)),
        (true, false) => row().w_full().gap(4.0).items_start().child(name.w(0.0).grow(1.0)).child(fig),
        (false, _) => {
            let c = col().w_full().gap(2.0).child(name.w_full()).child(fig);
            if right { c.items_end() } else { c }
        }
    };
    let cell = on_field(cell, state, right, k).child(top);
    match state {
        Some(g) => cell.child(game_strip(p, g, true, k)),
        // Points or a projection mean a Game we don't have, not a week off.
        None if r.knows_games
            && r.sport == "football"
            && r.day.is_some()
            && p.points.unwrap_or(0.0) == 0.0
            && p.projected.unwrap_or(0.0) == 0.0
            && (p.team_id.is_some() || p.team_abbrev.is_some()) =>
        {
            cell.child(well(row().w_full().center().px(6.0).py(4.0).radius(10.0), k).child(label("Bye week", k)))
        }
        // Points mean a Game we don't have.
        None if r.to_come
            && r.knows_games
            && r.sport != "football"
            && p.points.unwrap_or(0.0) == 0.0
            && (p.team_id.is_some() || p.team_abbrev.is_some()) =>
        {
            cell.child(well(row().w_full().center().px(6.0).py(4.0).radius(10.0), k).child(label("No game", k)))
        }
        None => cell,
    }
}

/// A Lineup Player's breakdown under their row (Breakdown.tsx): a points league's stats and
/// points as a table, or a category league's day as values over labels.
pub fn breakdown(sport: &str, p: &LineupPlayer, k: Sig) -> El {
    let mut head = row().gap(8.0).items_end().child(text(p.name.clone()).font(TEXT_XS_SEMI).color(k.fg));
    if let Some(i) = &p.injury {
        head = head.child(text(injury_label(i)).font(TEXT_XS_SEMI).color(injury_color(i, k)));
    }
    let mut c = col()
        .key("breakdown")
        .role("group")
        .label(format!("{}'s breakdown", p.name))
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(10.0)
        .fill(k.well)
        .child(head);
    let tnum = rune::tok::TextStyle::new(12.0, 400.0).features("\"tnum\"");
    let tnum_semi = rune::tok::TextStyle::new(12.0, 600.0).features("\"tnum\"");
    let tnum_bold = rune::tok::TextStyle::new(12.0, 700.0).features("\"tnum\"");
    match &p.day_line {
        Some(line) if line.is_empty() => c = c.child(text("No stats today.").font(TEXT_XS).color(k.muted)),
        Some(line) => {
            let mut grid = row().w_full().gap(8.0).flex_wrap();
            for l in line {
                grid = grid.child(
                    col()
                        .w(48.0)
                        .items_center()
                        .child(text(l.value.clone()).font(TEXT_SM_BOLD).color(k.fg))
                        .child(label(l.label.clone(), k)),
                );
            }
            c = c.child(grid);
        }
        None if p.breakdown.is_empty() => {
            c = c.child(
                text(format!("No points yet{}", p.projected.map(|x| format!(" · projected {}", pts(Some(x)))).unwrap_or_default()))
                    .font(TEXT_XS)
                    .color(k.muted),
            )
        }
        None => {
            let line = |a: El, b: El, cc: El| {
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(a.w(0.0).grow(1.0).min_w(0.0))
                    .child(b.w(56.0).items_end())
                    .child(cc.w(56.0).items_end())
            };
            let right = |t: El| row().justify_end().child(t);
            c = c.child(line(label("Stat", k), right(label("Value", k)), right(label("Pts", k))));
            for b in &p.breakdown {
                let name = b.label.clone().or_else(|| Some(stat_name(sport, b.stat_id?))).unwrap_or_else(|| "Stat".into());
                c = c.child(line(
                    text(name).font(TEXT_XS).color(k.fg.alpha(0.8)).truncate(),
                    right(text(if b.value == 0.0 { "—".into() } else { num(b.value) }).font(tnum).color(k.muted)),
                    right(
                        text(format!("{}{}", if b.points > 0.0 { "+" } else { "" }, pts(Some(b.points))))
                            .font(tnum_semi)
                            .color(if b.points < 0.0 { k.negative } else { k.fg }),
                    ),
                ));
            }
            c = c.child(
                line(text("Total").font(TEXT_XS_SEMI).color(k.fg), el(), right(text(pts(p.points)).font(tnum_bold).color(k.fg))).mt(4.0),
            );
            if let Some(pr) = p.projected {
                c = c.child(line(
                    text("Projected").font(TEXT_XS).color(k.muted),
                    el(),
                    right(text(pts(Some(pr))).font(tnum).color(k.muted)),
                ));
            }
        }
    }
    c
}

/// Both Lineups slot by slot (LineupRows): the Viewer's Player left, the opponent's right, the
/// slot's chip between them; a cell opens its breakdown under the row. `section`: "starters" |
/// "bench", for keys.
pub(crate) fn lineup_rows(r: &Rows, section: &str, mine: &[&LineupPlayer], theirs: &[&LineupPlayer]) -> El {
    let k = r.k;
    let mut list = col()
        .key(format!("lineup-{section}"))
        .role("list")
        .label(if section == "bench" { "Bench" } else { "Starters" })
        .directional_focus()
        .w_full()
        .px(4.0)
        .gap(0.0);
    let n = mine.len().max(theirs.len());
    for i in 0..n {
        let slot = mine.get(i).or(theirs.get(i)).map(|p| p.slot.clone()).unwrap_or_default();
        // Keys keep the slot so a row's focus survives a refresh.
        let row_key = if section == "bench" { format!("bench-{i}-{slot}") } else { format!("lineup-{i}-{slot}") };
        let cell_key =
            |side: &str| if section == "bench" { format!("bench-cell-{i}-{slot}-{side}") } else { format!("cell-{i}-{slot}-{side}") };
        let (ml, tl) = (format!("{section}-m{i}"), format!("{section}-t{i}"));
        let mut item = col().key(row_key).w_full().border_sides([0.0, 0.0, if i + 1 < n { 1.0 } else { 0.0 }, 0.0], k.border).child(
            row()
                .w_full()
                .gap(2.0)
                .px(2.0)
                .py(4.0)
                .items_start()
                .child(player_cell(r, mine.get(i).copied(), false, cell_key("l"), ml.clone(), r.owner))
                .child(col().w(40.0).pt(8.0).child(slot_chip(&slot, k)))
                .child(player_cell(r, theirs.get(i).copied(), true, cell_key("r"), tl.clone(), None)),
        );
        let expanded = if r.open == Some(ml.as_str()) {
            mine.get(i)
        } else if r.open == Some(tl.as_str()) {
            theirs.get(i)
        } else {
            None
        };
        if let Some(p) = expanded {
            item = item.child(col().w_full().px(8.0).pb(8.0).child(breakdown(r.sport, p, k)));
        }
        list = list.child(item);
    }
    panel(k).child(list)
}

// ---------------------------------------------------------------- Category box score

/// A box-score column: a shooting category as makes/attempts, else the category's own figure.
struct BoxCol {
    stat: i64,
    label: String,
    reverse: bool,
    made: Option<(&'static str, &'static str)>,
}

/// `minutes`: a basketball box score opens with them, as the web's does.
fn box_columns(sport: &str, cats: &[CategoryResult], minutes: bool) -> Vec<BoxCol> {
    let min = (minutes && sport == "basketball" && !cats.iter().any(|c| c.stat_id == Some(40))).then(|| BoxCol {
        stat: 40,
        label: "MIN".into(),
        reverse: false,
        made: None,
    });
    let cats = cats.iter().map(|c| {
        let stat = c.stat_id.unwrap_or(-1);
        let made = match (sport, stat) {
            ("basketball", 19) => Some(("FG", ("13", "14"))),
            ("basketball", 20) => Some(("FT", ("15", "16"))),
            ("basketball", 21) => Some(("3P", ("17", "18"))),
            ("baseball", 2) => Some(("H/AB", ("1", "0"))),
            _ => None,
        };
        BoxCol {
            stat,
            label: made.map(|m| m.0.to_string()).unwrap_or_else(|| c.label.clone()),
            reverse: c.reverse,
            made: made.map(|m| m.1),
        }
    });
    min.into_iter().chain(cats).collect()
}

type Stats = HashMap<String, f64>;

fn played(s: Option<&Stats>) -> bool {
    s.is_some_and(|s| s.values().any(|v| *v > 0.0))
}

fn box_value(col: &BoxCol, s: &Stats) -> Option<f64> {
    match col.made {
        Some((m, a)) => {
            let att = s.get(a).copied().unwrap_or(0.0);
            (att > 0.0).then(|| s.get(m).copied().unwrap_or(0.0) / att)
        }
        None => Some(s.get(&col.stat.to_string()).copied().unwrap_or(0.0)),
    }
}

fn box_cell(col: &BoxCol, s: Option<&Stats>) -> String {
    let Some(s) = s.filter(|s| played(Some(s))) else { return "–".into() };
    match col.made {
        Some((m, a)) => format!("{}/{}", num(s.get(m).copied().unwrap_or(0.0)), num(s.get(a).copied().unwrap_or(0.0))),
        None => box_value(col, s).map(num).unwrap_or_else(|| "—".into()),
    }
}

/// A season average in a column: a tenth, or how often they make it.
fn mean_cell(col: &BoxCol, s: &Stats) -> String {
    match (col.made, box_value(col, s)) {
        (_, None) => "–".into(),
        (Some(_), Some(v)) => format!("{v:.3}").trim_start_matches('0').to_string(),
        (None, Some(v)) => format!("{v:.1}"),
    }
}

/// Who leads a column among the Starters who played (shared on a tie; nobody when all agree).
fn box_leaders(col: &BoxCol, rows: &[(usize, Option<&Stats>)]) -> Vec<usize> {
    let values: Vec<(usize, f64)> = rows
        .iter()
        .filter(|(_, s)| played(*s))
        .filter_map(|(i, s)| box_value(col, s.unwrap()).filter(|v| v.is_finite()).map(|v| (*i, v)))
        .collect();
    if values.len() < 2 {
        return vec![];
    }
    let best = if col.reverse {
        values.iter().map(|v| v.1).fold(f64::INFINITY, f64::min)
    } else {
        values.iter().map(|v| v.1).fold(f64::NEG_INFINITY, f64::max)
    };
    let leaders: Vec<usize> = values.iter().filter(|v| v.1 == best).map(|v| v.0).collect();
    if leaders.len() == values.len() { vec![] } else { leaders }
}

/// The box score's Player column at its widest (the web's 9.5rem plus its padding), the
/// narrowest it gets before the stats scroll instead, and the width it needs for the avatar.
const BOX_NAME_W: f32 = 158.0;
const BOX_NAME_MIN: f32 = 72.0;
const BOX_NAME_AVATAR: f32 = 132.0;
/// A stat column's narrowest, comfortable and closed up, and a cell's padding inside its ring.
const BOX_COL_MIN: f32 = 24.0;
const BOX_COL_TIGHT: f32 = 18.0;
const BOX_CELL_PX: f32 = 3.0;

/// About how wide a figure sets in `TEXT_XS` (1 and the separators narrower than the other
/// digits), or a header in `LABEL_3XS`. Errs a little wide.
fn box_text_w(s: &str, header: bool) -> f32 {
    if header {
        return s.chars().count() as f32 * 7.0;
    }
    s.chars()
        .map(|c| match c {
            '1' => 5.2,
            '/' => 5.4,
            '.' | ',' | ':' => 3.5,
            '0'..='9' | '–' | '—' => 7.0,
            _ => 7.6,
        })
        .sum::<f32>()
        * 1.04
}

/// The widths a box score sets its columns at.
#[derive(Debug, PartialEq)]
pub struct BoxLayout {
    pub name_w: f32,
    pub col_w: Vec<f32>,
    /// Room for the Player's avatar beside their name.
    pub avatar: bool,
    /// Every column shows without scrolling.
    pub fits: bool,
}

/// Fit a box score into `inner` points. Each stat column has a comfortable width (its widest
/// figure padded, or its label) and a tight one (the figure or label bare). Comfortable, the
/// Player column takes what's left up to its widest, spare room shared among the stats (the
/// web's `w-max min-w-full` table); short of its narrowest, the columns close up toward tight
/// so every category still shows. Only when even that leaves too little do the columns keep
/// their tight widths and scroll sideways under a fade, as the web's do.
pub fn box_layout(inner: f32, cols: &[(f32, f32)]) -> BoxLayout {
    let natural: f32 = cols.iter().map(|c| c.0).sum();
    let tight: f32 = cols.iter().map(|c| c.1.min(c.0)).sum();
    let spare = inner - natural;
    let at = |t: f32| cols.iter().map(|&(n, m)| (m.min(n) + (n - m.min(n)) * t).floor()).collect::<Vec<f32>>();
    let (name_w, col_w, fits) = if spare >= BOX_NAME_W {
        let extra = (spare - BOX_NAME_W) / cols.len().max(1) as f32;
        (BOX_NAME_W, cols.iter().map(|c| (c.0 + extra).floor()).collect(), true)
    } else if spare >= BOX_NAME_MIN {
        (spare.floor(), at(1.0), true)
    } else if inner - tight >= BOX_NAME_MIN {
        let t = (inner - BOX_NAME_MIN - tight) / (natural - tight).max(1.0);
        (BOX_NAME_MIN, at(t.clamp(0.0, 1.0)), true)
    } else {
        (BOX_NAME_MIN, at(0.0), false)
    };
    BoxLayout { name_w, col_w, avatar: name_w >= BOX_NAME_AVATAR, fits }
}

/// A category league's Lineup as a box score (CategoryLineup): one side at a time, a row per
/// Player and a column per category, each column's leader among the Starters ringed in the
/// side's color, the Starters' totals under them, the bench dimmed. The Player column stays put
/// while the stats scroll sideways.
pub(crate) fn box_score(
    r: &Rows,
    m: &Matchup,
    mine: &[LineupPlayer],
    theirs: &[LineupPlayer],
    summary: bool,
    opponent: bool,
    colors: (Color, Color),
) -> El {
    let k = r.k;
    let cats = m.categories.as_deref().unwrap_or_default();
    let cols = box_columns(r.sport, cats, r.phone);
    let showing_opponent = opponent && m.opponent.is_some();
    let shown = if showing_opponent { theirs } else { mine };
    let color = if showing_opponent { colors.1 } else { colors.0 };
    let starters: Vec<&LineupPlayer> = shown.iter().filter(|p| p.starter).collect();
    let bench: Vec<&LineupPlayer> = shown.iter().filter(|p| !p.starter).collect();
    let starter_stats: Vec<(usize, Option<&Stats>)> = starters.iter().enumerate().map(|(i, p)| (i, p.day_stats.as_ref())).collect();
    let ranked = |c: &BoxCol| cats.iter().any(|x| x.stat_id.unwrap_or(-1) == c.stat);
    let leaders: Vec<Vec<usize>> = cols.iter().map(|c| if ranked(c) { box_leaders(c, &starter_stats) } else { vec![] }).collect();
    let sum = |all: &mut dyn Iterator<Item = &Stats>| {
        let mut totals: Stats = HashMap::new();
        for (stat, v) in all.flatten() {
            *totals.entry(stat.clone()).or_default() += v;
        }
        totals
    };
    let totals = sum(&mut starter_stats.iter().filter_map(|(_, s)| s.filter(|s| played(Some(s)))));
    // A day still to come has no figures: who plays in it, and what they do in a game.
    let knows = r.to_come && r.knows_games;
    let games: Vec<Option<GameState>> = shown.iter().map(|p| r.game(p)).collect();
    let game_of = |p: &LineupPlayer| shown.iter().position(|x| std::ptr::eq(x, p)).and_then(|i| games[i].as_ref());
    let mean = |p: &LineupPlayer| {
        let (all, _) = r.ahead.filter(|_| r.to_come && !played(p.day_stats.as_ref()))?;
        game_of(p).filter(|g| g.upcoming).and(all.average(p))
    };
    let expected = sum(&mut starters.iter().filter_map(|p| mean(p)));
    // Not beside what's been done: the two don't add up.
    let hoped = totals.is_empty() && !expected.is_empty();
    let total_cell = |c: &BoxCol| if hoped { mean_cell(c, &expected) } else { box_cell(c, Some(&totals)) };
    let idle_starter = |p: &LineupPlayer| knows && p.starter && !played(p.day_stats.as_ref()) && game_of(p).is_none_or(|g| g.off);
    let short = starters.iter().any(|p| idle_starter(p));
    // On the bench with a Game, while a Starter has none.
    let could = |p: &LineupPlayer| {
        let out = p.injury.as_deref().is_some_and(|i| matches!(i, "OUT" | "INJURY_RESERVE" | "SUSPENSION"));
        short && !p.starter && p.slot == "Bench" && !out && game_of(p).is_some_and(|g| g.upcoming)
    };
    // The toggle: whose Lineup.
    let id = r.id.to_string();
    let tab = |key: &'static str, on: bool, abbrev: &str, c: Color, to_opp: bool| {
        let id = id.clone();
        let e = segment(
            row()
                .key(key)
                .role("tab")
                .label(format!("{abbrev}'s lineup"))
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .gap(6.0)
                .w(0.0)
                .grow(1.0)
                .child(el().size(8.0, 8.0).radius(2.0).fill(if on && c == k.fg { segment_ink(on, k) } else { c }))
                .child(text(abbrev.to_uppercase()).font(if on { LABEL_3XS_BOLD } else { LABEL_3XS }).color(segment_ink(on, k)).truncate())
                .on_press(move |s: &mut State| s.set_box_side(&id, to_opp)),
            on,
            k,
        );
        if r.phone { e.h(38.0) } else { e }
    };
    let mut head = row().w_full().justify_between().center_y().gap(12.0).child(
        text(if hoped { "LINEUP · AVG" } else { "LINEUP" })
            .label(if hoped { "Lineup, season averages" } else { "Lineup" })
            .font(LABEL_3XS_BOLD)
            .color(k.fg.alpha(0.8)),
    );
    if let Some(o) = &m.opponent {
        head = head.child(
            well(
                row()
                    .key("box-side")
                    .role("tablist")
                    .label("Whose lineup")
                    .focus_group()
                    .focus_follows()
                    .w(176.0)
                    .gap(2.0)
                    .padding(3.0)
                    .radius(10.0),
                k,
            )
            .child(tab("box-side-mine", !showing_opponent, &m.mine.abbrev, colors.0, false))
            .child(tab("box-side-opponent", showing_opponent, &o.abbrev, colors.1, true)),
        );
    }
    if r.phone {
        head = head.flex_wrap();
    }
    // The phone's rows give the Game a line of its own.
    let row_h: f32 = if r.phone { 58.0 } else { 44.0 };
    // The smallest phones, and large text.
    let narrow = r.phone && r.width < 336.0;
    // The Roster's, smaller where there's less room.
    let face = match r.phone {
        true if r.width >= 350.0 => 32.0,
        true if !narrow => 28.0,
        _ => 24.0,
    };
    const HEAD_H: f32 = 30.0;
    // Each column as wide as its widest figure (the header, every row, the totals), then fitted
    // to the panel inside its hairline.
    let widths: Vec<(f32, f32)> = cols
        .iter()
        .map(|c| {
            let cells = shown
                .iter()
                .map(|p| box_text_w(&mean(p).map_or_else(|| box_cell(c, p.day_stats.as_ref()), |s| mean_cell(c, s)), false))
                .chain([box_text_w(&total_cell(c), false)]);
            let figure = cells.fold(0.0, f32::max);
            let header = box_text_w(&c.label, true);
            let comfortable = (figure + 2.0 * BOX_CELL_PX + 2.0).max(header + 4.0).max(BOX_COL_MIN).ceil();
            let tight = (figure + 2.0).max(header).max(BOX_COL_TIGHT).ceil();
            (comfortable, tight)
        })
        .collect();
    let lay = if r.phone {
        // The web's: columns with room to read, scrolling sideways past the names.
        let name_w = (r.width * 0.42).clamp(if narrow { 134.0 } else { 145.0 }, 160.0);
        let mut col_w: Vec<f32> = widths.iter().map(|w| w.0.max(40.0)).collect();
        super::boxscore::cut_columns(&mut col_w, r.width - name_w);
        BoxLayout { name_w, col_w, avatar: true, fits: false }
    } else {
        box_layout(r.width, &widths)
    };
    // Closed up, the ring hugs its figure.
    let cell_px = if lay.col_w.iter().zip(&widths).any(|(w, c)| *w < c.0) { 1.0 } else { BOX_CELL_PX };
    let side_name = if showing_opponent { m.opponent.as_ref().map(|o| o.name.clone()).unwrap_or_default() } else { m.mine.name.clone() };
    // On the phone the names close up as the figures scroll.
    let held = r.phone.then(|| {
        let last = shown.iter().map(|p| super::wide::last_w(&short_name(p), 12.0)).fold(0.0, f32::max);
        let narrow = face + 18.0 + last.clamp(62.0, 74.0);
        super::wide::Names::new(format!("{}/{:?}/{showing_opponent}", r.id, m.mine.team_id), lay.name_w, narrow)
    });
    // And their heads stay in sight.
    let stay = |e: El| if r.phone { e.fill(k.surface).sticky_top(0.0) } else { e };
    let mut names = col().key("box-names").w(lay.name_w).shrink_by(0.0).border_sides([0.0, 1.0, 0.0, 0.0], k.border).child(stay(
        row()
            .h(HEAD_H)
            .px(8.0)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(label(side_name, k).truncate().shrink().min_w(0.0)),
    ));
    let mut stats = col().key("box-stats");
    let mut header = row().h(HEAD_H).center_y().border_sides([0.0, 0.0, 1.0, 0.0], k.border);
    for (ci, c) in cols.iter().enumerate() {
        header = header.child(row().key(format!("box-col-{}", c.stat)).w(lay.col_w[ci]).center().child(label(c.label.clone(), k)));
    }
    stats = stats.child(stay(header));
    let player_row = |p: &LineupPlayer, idx: Option<usize>| -> (El, El) {
        let state = game_of(p);
        let none = r.knows_games && state.is_none_or(|g| r.phone && g.off) && !played(p.day_stats.as_ref());
        let to_play = knows && state.is_some_and(|g| g.upcoming);
        // One on injured reserve isn't a choice for the day.
        let idle = none || (!p.starter && (!to_play || p.slot == "IR"));
        let on_floor = state.is_some_and(GameState::on_court);
        let name = match &held {
            Some(h) => h.name(&short_name(p), f32::MAX, TEXT_XS_SEMI, k.fg),
            None => vec![text(short_name(p)).font(TEXT_XS_SEMI).color(k.fg).truncate().shrink().min_w(0.0)],
        };
        // What closes up brings its own space with it.
        let after = |e: El| if r.phone { row().shrink_by(0.0).pl(4.0).child(e) } else { e };
        let mut name_line = row().gap(if r.phone { 0.0 } else { 4.0 }).center_y().min_w(0.0).children(name);
        if !summary && !p.starter {
            let slot = text(if p.slot == "Bench" { "BN".to_string() } else { p.slot.clone() })
                .font(LABEL_3XS_BOLD)
                .color(if could(p) { k.surface } else { k.muted })
                .px(4.0)
                .radius(6.0)
                .fill(if could(p) { k.fg } else { k.well });
            name_line = name_line.child(match &held {
                Some(h) => h.goes(after(slot)),
                None => slot,
            });
        }
        if let Some(i) = &p.injury {
            name_line = name_line.child(after(text(injury_abbrev(i)).font(META_BOLD).color(injury_color(i, k)).help(injury_label(i))));
        }
        name_line = name_line.children(held.as_ref().map(|h| h.press()));
        let mut meta = vec![];
        if let Some(pos) = position(r.sport, p.position_id)
            && !(narrow && state.is_some())
        {
            meta.push(pos.to_string());
        }
        let mut meta_line = row().gap(0.0).center_y().min_w(0.0);
        match (&p.team_abbrev, &held) {
            (Some(t), Some(h)) => {
                let before = meta.pop().map(|pos| h.goes(text(format!("{pos} · ")).font(META).color(k.muted)));
                meta_line = meta_line.children(before).child(text(t.clone()).font(META).color(k.muted));
            }
            (t, _) => {
                meta.extend(t.clone());
                meta_line = meta_line.child(text(meta.join(" · ")).font(META).color(k.muted));
            }
        }
        let mut under = None;
        if let Some(g) = state {
            let them = if g.home { &g.game.away_team } else { &g.game.home_team };
            let (ours, theirs) = if g.home { (g.game.score.home, g.game.score.away) } else { (g.game.score.away, g.game.score.home) };
            let at = if g.home { "vs" } else { "@" };
            let status = match g.upcoming || g.begun {
                true if r.phone => text(g.starts()).font(META).color(k.fg.alpha(0.8)),
                _ => text(g.status()).font(META).color(if g.live { k.live } else { k.muted }),
            };
            // Beside a photo there's room for who they play, then how it stands under that.
            let mut game = if r.phone {
                meta_line = meta_line.child(text(format!(" {}", g.against())).key("box-against").font(META).color(k.fg.alpha(0.8)));
                // The score is what stays.
                let status = match &held {
                    Some(h) if !g.upcoming => h.goes(status.pr(4.0)),
                    _ => status,
                };
                row().key("box-standing").gap(0.0).center_y().min_w(0.0).child(status)
            } else {
                std::mem::replace(&mut meta_line, el())
                    .child(text(format!(" · {at}{} ", them.abbreviation)).font(META).color(k.fg.alpha(0.8)))
                    .child(status)
            };
            if !g.upcoming && !g.begun && !(r.phone && g.off) {
                game = game
                    .child(text(format!("{}{}-{}", if r.phone { "" } else { " " }, num(ours), num(theirs))).font(META_BOLD).color(k.fg));
            }
            if r.phone {
                under = Some(game);
            } else {
                meta_line = game;
            }
        }
        if none && knows && state.is_none() {
            let ink = if p.starter { readable(srgb_mix(k.muted, k.negative, 0.5), k.surface) } else { k.muted };
            under = Some(row().key("box-standing").center_y().min_w(0.0).child(text("No game").font(META).color(ink)));
        }
        if let Some(h) = &held {
            meta_line = meta_line.child(h.press());
            under = under.map(|u: El| u.child(h.press()));
        }
        let label_text = format!(
            "{}{}{}: {}",
            p.name,
            if p.starter { String::new() } else { format!(" ({})", if p.slot == "Bench" { "bench" } else { p.slot.as_str() }) },
            if on_floor { ON_COURT } else { "" },
            match (state, mean(p)) {
                _ if none && knows => if state.is_some() { "Postponed" } else { "No game" }.to_string(),
                (Some(g), mean) if to_play => {
                    let all = |s: &Stats| cols.iter().map(|c| format!("{} {}", mean_cell(c, s), c.label)).collect::<Vec<_>>().join(", ");
                    format!("{}, {}{}", g.against(), g.starts(), mean.map(|s| format!(". Averages {}", all(s))).unwrap_or_default())
                }
                _ => cols.iter().map(|c| format!("{} {}", box_cell(c, p.day_stats.as_ref()), c.label)).collect::<Vec<_>>().join(", "),
            }
        );
        let quiet = |e: El| if idle && knows { e.opacity(0.5) } else { e };
        let left = row()
            .key(format!("box-row-{}", p.espn_id.unwrap_or(0)))
            .role(if r.phone && p.player_id.is_some() { "button" } else { "listitem" })
            .label(label_text)
            .focusable(true)
            .focus_fill(k.well)
            .h(row_h)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            // A bench Player on the court is lit as a Starter is; only what's written steps back.
            .child(
                row()
                    .key(format!("box-who-{}", p.espn_id.unwrap_or(0)))
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .pl(8.0)
                    .pr(if r.phone { 4.0 } else { 8.0 })
                    .gap(6.0)
                    .center_y()
                    // Why they're dimmed isn't.
                    .opacity(if idle && !knows { 0.5 } else { 1.0 })
                    .child(quiet(if lay.avatar { lineup_avatar(r.sport, p, face, k) } else { el() }))
                    .child(
                        col()
                            .w(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(quiet(name_line))
                            .child(quiet(meta_line.clip_rounded(0.0)))
                            .children(under),
                    ),
            );
        let left = if on_floor { floor_bar(floor_tint(left, k), false) } else { left };
        let left = if r.phone { opens_player(left, p.player_id.as_deref()) } else { left };
        let mut cells = row().h_full().opacity(if idle { 0.5 } else { 1.0 });
        for (ci, c) in cols.iter().enumerate() {
            let mean = mean(p);
            let v = match mean {
                Some(s) => mean_cell(c, s),
                None if none && knows => String::new(),
                None => box_cell(c, p.day_stats.as_ref()),
            };
            let leads = p.starter && idx.is_some_and(|i| leaders[ci].contains(&i));
            let t = text(v.clone())
                .font(if leads { TEXT_XS_BOLD } else { TEXT_XS })
                .color(if v == "–" {
                    k.muted.alpha(0.5)
                } else if mean.is_some() {
                    k.muted
                } else if leads {
                    color
                } else {
                    k.fg.alpha(0.8)
                })
                .px(cell_px)
                .py(2.0)
                .radius(8.0);
            cells = cells.child(row().w(lay.col_w[ci]).center().child(if leads { t.border(1.0, color) } else { t }));
        }
        let line = row().key(format!("box-line-{}", p.espn_id.unwrap_or(0))).w_full().h(row_h).border_sides([0.0, 0.0, 1.0, 0.0], k.border);
        (left, if on_floor { floor_tint(line, k) } else { line }.child(cells))
    };
    for (i, p) in starters.iter().enumerate() {
        let (l, c) = player_row(p, Some(i));
        names = names.child(l);
        stats = stats.child(c);
    }
    names = names.child(
        row()
            .key("box-totals")
            .h(32.0)
            .px(8.0)
            .center_y()
            .fill(k.well)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(if summary { "MATCHUP" } else { "STARTERS" }).font(LABEL_3XS_BOLD).color(k.fg)),
    );
    let mut total_cells = row().h(32.0).fill(k.well.alpha(0.6)).border_sides([0.0, 0.0, 1.0, 0.0], k.border);
    for (ci, c) in cols.iter().enumerate() {
        total_cells =
            total_cells.child(row().w(lay.col_w[ci]).h_full().center().child(text(total_cell(c)).font(TEXT_XS_SEMI).color(if hoped {
                k.muted
            } else {
                k.fg
            })));
    }
    stats = stats.child(total_cells);
    for p in &bench {
        let (l, c) = player_row(p, None);
        names = names.child(l);
        stats = stats.child(c);
    }
    col().key("box-score").w_full().gap(8.0).child(head).child(panel(k).clip_rounded(18.0).child(match held {
        Some(h) => row().w_full().min_w(0.0).child(h.table("box-stats-view", names, stats, k)),
        None => row().w_full().items_start().child(names).child({
            let view = col().key("box-stats-view").w(0.0).grow(1.0).min_w(0.0).child(stats).scroll_x();
            if lay.fits { view } else { view.scroll_edge_fade(24.0) }
        }),
    }))
}

// ---------------------------------------------------------------- League matchups

/// What pressing a League Matchups row does.
type OpenOther = Box<dyn Fn(&mut State, &mut rune::Tx)>;

/// The league's Matchups this period, the Viewer's first: each opens in this one's place; the
/// one showing is marked (LeagueMatchupList).
/// `top`: the scroller to take back to its top when one opens (the phone's).
pub(crate) fn league_matchups(id: &str, own: &Matchup, current: Option<i64>, top: Option<&'static str>, k: Sig) -> Option<El> {
    let others = own.others.as_ref().filter(|o| !o.is_empty())?;
    let row_of = |key: String, here: bool, left: (&str, f64), right: Option<(&str, f64)>, open: Option<OpenOther>| {
        let lead = match right {
            Some((_, r)) if left.1 > r => Some(true),
            Some((_, r)) if left.1 < r => Some(false),
            _ => None,
        };
        let tnum = rune::tok::TextStyle::new(14.0, 400.0).features("\"tnum\"");
        let tbold = rune::tok::TextStyle::new(14.0, 700.0).features("\"tnum\"");
        let mut r = row()
            .key(key)
            .role("listitem")
            .label(match right {
                Some((n, s)) => format!("{} {}, {n} {}", left.0, score_text(own, left.1), score_text(own, s)),
                None => format!("{}, bye week", left.0),
            })
            .checked(here)
            .w_full()
            .gap(8.0)
            .px(12.0)
            .py(if top.is_some() { 13.0 } else { 10.0 })
            .center_y()
            .fill(if here { k.well } else { Color::TRANSPARENT })
            .child(
                text(left.0.to_string())
                    .font(if lead == Some(true) { TEXT_SM_BOLD } else { TEXT_SM })
                    .color(if lead == Some(true) { k.fg } else { k.fg.alpha(0.75) })
                    .truncate()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(text(score_text(own, left.1)).font(if lead == Some(true) { tbold } else { tnum }).color(k.fg))
            .child(text("–").font(tnum).color(k.muted));
        r = match right {
            Some((n, s)) => r.child(text(score_text(own, s)).font(if lead == Some(false) { tbold } else { tnum }).color(k.fg)).child(
                row().w(0.0).grow(1.0).min_w(0.0).justify_end().child(
                    text(n.to_string())
                        .font(if lead == Some(false) { TEXT_SM_BOLD } else { TEXT_SM })
                        .color(if lead == Some(false) { k.fg } else { k.fg.alpha(0.75) })
                        .truncate(),
                ),
            ),
            None => r.child(row().w(0.0).grow(1.0).justify_end().child(text("Bye").font(TEXT_SM).color(k.muted))),
        };
        if let (Some(f), false) = (open, here) {
            r = r.focusable(true).press_on_return().focus_fill(k.well).hover_fill(k.well).on_press(
                move |s: &mut State, tx: &mut rune::Tx| {
                    f(s, tx);
                    if let Some(scroller) = top {
                        tx.scroll_to_instant(scroller, 0.0, 0.0);
                    }
                },
            );
        }
        r
    };
    let mut list = col().key("others").role("list").label("League matchups").focus_group().w_full();
    let back: OpenOther = Box::new(|s: &mut State, _| {
        s.close_other_matchup();
    });
    list = list.child(row_of(
        "other-own".into(),
        current.is_none(),
        (&own.mine.name, own.mine.score),
        own.opponent.as_ref().map(|o| (o.name.as_str(), o.score)),
        Some(back),
    ));
    for (i, o) in others.iter().enumerate() {
        let here = current.is_some() && current == o.left.team_id;
        let open: Option<OpenOther> = o.left.team_id.map(|team| {
            let id = id.to_string();
            Box::new(move |s: &mut State, _: &mut rune::Tx| s.open_other(&id, team)) as OpenOther
        });
        list = list.child(
            row_of(format!("other-{i}"), here, (&o.left.name, o.left.score), o.right.as_ref().map(|r| (r.name.as_str(), r.score)), open)
                .border_sides([1.0, 0.0, 0.0, 0.0], k.border),
        );
    }
    Some(col().w_full().child(section_label("League matchups", None, None, k)).child(panel(k).clip_rounded(18.0).child(list)))
}

// ---------------------------------------------------------------- The pane

fn find_league<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    if let Some(l) = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == id)) {
        return Some(l);
    }
    match &s.league {
        Some((_, Load::Ready(pg))) if pg.league.id == id => Some(&pg.league),
        _ => None,
    }
}

/// The pane's frame (the web's Sheet, as a pane): the matchup's two colors as a crown fading
/// into the page, the league's name with LEAGUE › and DONE, what's pinned, then the content
/// scrolling on its own.
fn frame(ui: Ui, title: &str, action: Option<El>, pinned: Option<El>, body: El, colors: (Color, Color), k: Sig) -> El {
    let close = key("close-pane", "Done", k).label("Close").child(super::keys::hint("app.dismiss", k)).on_press(|s: &mut State| {
        s.close_pane();
    });
    let close = super::keys::shortcut(close, "app.dismiss");
    let mut head =
        row().w_full().gap(12.0).center_y().child(
            text(title.to_string()).key("pane-title").role("heading").font(TITLE).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0),
        );
    if let Some(a) = action {
        head = head.child(a);
    }
    head = head.child(close);
    let alone = !ui.wide();
    let measure = |e: El| if alone { col().w_full().items_center().child(e.max_w(MATCHUP_MAX_W)) } else { e };
    let measure_body = |e: El| if alone { e.max_w(MATCHUP_MAX_W) } else { e };
    // The crown: both colors across the top (the Viewer's left), fading into the page by the
    // end of what's pinned (styles.css `.subject-crown--split`).
    let a = if k.dark { 0.26 } else { 0.16 };
    let mut top = col()
        .key("crown-fade")
        .w_full()
        .gap(14.0)
        .px(16.0)
        .pt(10.0)
        .pb(4.0)
        .linear_gradient(std::f32::consts::PI, [(0.0, k.bg.alpha(0.0)), (0.3, k.bg.alpha(0.0)), (1.0, k.bg)]);
    top = top.child(measure(head.w_full()));
    if let Some(p) = pinned {
        top = top.child(measure(p.w_full()));
    }
    let top = col()
        .key("crown")
        .w_full()
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, colors.0.alpha(a)), (0.38, colors.0.alpha(a)), (0.62, colors.1.alpha(a)), (1.0, colors.1.alpha(a))],
        )
        .fill(k.bg)
        .child(top);
    let width = pane_width(ui);
    let mut pane = col()
        .key("matchup-pane")
        // Beside the list, not modal: the landmark F6 reaches last.
        .role("complementary")
        .label(title.to_string())
        .h_full()
        .min_h(0.0)
        .gap(6.0)
        .fill(k.bg)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.border)
        .transition(Transition::offset(40.0, 0.0))
        .transition_motion(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0))
        .child(top);
    if !alone {
        pane = pane.w(width);
    }
    pane.child(
        col()
            .key("pane-scroll")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .child(col().w_full().px(16.0).pb(32.0).items_center().child(measure_body(body.w_full().min_w(0.0))))
            .scroll(ScrollSpec::default()),
    )
    // The pane hears its keymap keys ([ and ] for the days, ⌫ to drop) before its roving groups.
    .on_key(crate::keys::plain)
}

/// A Matchup in full, beside the list: the Viewer's own, or another in the league once read.
/// ⌘N adds a Player; [ and ] step a category Matchup's days; Esc goes back to the Viewer's.
pub fn pane(s: &State, ui: Ui) -> Option<El> {
    let k = ui.k;
    let id = s.matchup_sel.as_ref()?;
    let l = find_league(s, id)?;
    let own_m = l.matchup.as_ref()?;
    let e = s.fx.leagues.get(id);
    let on_league_page = s.league.as_ref().is_some_and(|(open, _)| open == id);
    let action = (!on_league_page).then(|| {
        let id = id.clone();
        text("LEAGUE ›")
            .key("pane-league")
            .role("button")
            .label("Open the league")
            .focusable(true)
            .press_on_return()
            .font(LABEL_3XS_BOLD)
            .color(k.muted)
            .px(6.0)
            .py(6.0)
            .on_press(move |s: &mut State| s.open_league(id.clone()))
    });
    let other = e.and_then(|e| e.other.as_ref());
    let own = other.is_none();
    let m = match other {
        Some((_, Load::Ready(m))) => m,
        _ => own_m,
    };
    let colors = matchup_colors(m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id), own, k);
    let title = m.league_name.clone().unwrap_or_else(|| l.name.clone());
    // Another Matchup on its way: the way back, and what's happening.
    if let Some((team, load)) = other
        && !matches!(load, Load::Ready(_))
    {
        let mut body = col().w_full().gap(20.0).child(fx::other_header(s, id, k).unwrap_or_else(el));
        if let Some(e) = loading_or_error(load, k) {
            body = body.child(e);
        }
        if let Some(list) = league_matchups(id, own_m, Some(*team), None, k) {
            body = body.child(list);
        }
        return Some(frame(ui, &title, action, None, body, colors, k));
    }
    let pinned = pinned_header(s, l, m, own, colors, (None, None), k);
    // Adding a Player: the Available players browser takes the pane's body.
    if own && let Some(panel) = s.players.as_ref().filter(|p| &p.league_id == id).and_then(|_| super::actions::players_panel(s, k)) {
        return Some(frame(ui, &title, action, Some(pinned), panel, colors, k));
    }
    let mut body = col().w_full().gap(20.0);
    if let Some(back) = fx::other_header(s, id, k) {
        body = body.child(back);
    }
    let summary = e.is_some_and(|e| e.summary);
    let day = e.and_then(|e| e.day);
    if let Some(days) = day_nav(s, id, m, e, false, k) {
        body = body.child(days);
    }
    if let Some(bars) = category_bars(s, id, m, e, colors, false, k) {
        body = body.child(bars);
    } else if own && let Some(race) = fx::race_card(s, id, m, colors, false, k) {
        body = body.child(race);
    }
    let today = sports_today(s);
    let rows = Rows {
        s,
        id,
        sport: &m.sport,
        owner: own.then_some(id.as_str()),
        open: e.and_then(|e| e.open_cell.as_deref()),
        day: (!summary).then(|| day.map_or(today, |d| day_date(m, d, today))),
        width: content_width(ui),
        phone: false,
        knows_games: true,
        ahead: None,
        to_come: false,
        k,
    };
    // The Lineups in view: the summary's, the day's once read, or today's.
    let day_read = day.and_then(|d| e.and_then(|e| e.day_load(d)));
    let lineups: Option<(Vec<LineupPlayer>, Vec<LineupPlayer>)> = if summary {
        Some((m.mine.summary.clone().unwrap_or_default(), m.opponent.as_ref().and_then(|o| o.summary.clone()).unwrap_or_default()))
    } else if day.is_some() {
        match day_read {
            Some(Load::Ready(Some(d))) => Some((d.mine.clone(), d.opponent.clone().unwrap_or_default())),
            Some(Load::Ready(None)) => {
                body = body.child(note("ESPN has nothing for this day.", k));
                None
            }
            Some(other) => {
                body = body.child(loading_or_error(other, k).unwrap_or_else(el));
                None
            }
            None => {
                body = body.child(loading_or_error::<()>(&Load::Loading, k).unwrap_or_else(el));
                None
            }
        }
    } else {
        Some((m.mine.lineup.clone(), m.opponent.as_ref().map(|o| o.lineup.clone()).unwrap_or_default()))
    };
    if let Some((mine, theirs)) = lineups {
        let mut lineup = col().key(day.map(|d| format!("day-{d}")).unwrap_or_else(|| "lineups".into())).w_full().gap(20.0);
        if m.categories.is_some() {
            lineup = lineup.child(box_score(&rows, m, &mine, &theirs, summary, e.is_some_and(|e| e.box_opponent), colors));
        } else {
            let (mine_on, mine_bench): (Vec<&LineupPlayer>, Vec<&LineupPlayer>) = mine.iter().partition(|p| p.starter);
            let (theirs_on, theirs_bench): (Vec<&LineupPlayer>, Vec<&LineupPlayer>) = theirs.iter().partition(|p| p.starter);
            lineup = lineup.child(
                col().w_full().child(section_label("Starters", None, None, k)).child(lineup_rows(&rows, "starters", &mine_on, &theirs_on)),
            );
            if !mine_bench.is_empty() || !theirs_bench.is_empty() {
                lineup = lineup.child(col().w_full().child(section_label("Bench", None, None, k)).child(lineup_rows(
                    &rows,
                    "bench",
                    &mine_bench,
                    &theirs_bench,
                )));
            }
        }
        body = body.child(lineup);
    }
    if own && let Some(roster) = super::actions::roster_section(s, id, k) {
        body = body.child(roster);
    }
    if let Some(list) = league_matchups(id, own_m, other.map(|(t, _)| *t), None, k) {
        body = body.child(list);
    }
    Some(frame(ui, &title, action, Some(pinned), body, colors, k))
}

fn note(t: &str, k: Sig) -> El {
    well(text(t.to_string()).key("extras-note").font(LABEL_3XS).color(k.muted).wrap().shrink().min_w(0.0).px(16.0).py(20.0).radius(18.0), k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Conn;

    fn player(name: &str) -> LineupPlayer {
        serde_json::from_value(serde_json::json!({ "name": name, "slot": "QB", "starter": true, "points": 1.0, "projected": null, "injury": null, "espnId": 7 })).unwrap()
    }

    #[test]
    fn names_shorten_like_the_web() {
        assert_eq!(short_name(&player("Jaxon Smith-Njigba")), "J. Smith-Njigba");
        assert_eq!(short_name(&player("Kenneth Walker III")), "K. Walker III");
        assert_eq!(short_name(&player("Eagles D/ST")), "Eagles D/ST");
        assert_eq!(short_name(&player("Prince")), "Prince");
    }

    #[test]
    fn halves_round_up_as_the_web_rounds_them() {
        assert_eq!(pts(Some(83.25)), "83.3");
        assert_eq!(pts(Some(114.35)), "114.3", "114.35 is stored a hair under");
        assert_eq!(pts(Some(0.05)), "0.1");
        assert_eq!(pts(Some(76.0)), "76.0");
        assert_eq!(pts(None), "—");
    }

    #[test]
    fn injuries_read_as_letters_and_words() {
        assert_eq!(injury_abbrev("QUESTIONABLE"), "Q");
        assert_eq!(injury_abbrev("INJURY_RESERVE"), "IR");
        assert_eq!(injury_label("DAY_TO_DAY"), "Day-to-day");
        assert_eq!(injury_label("INJURY_RESERVE"), "Ir");
        assert_eq!(injury_label("OUT"), "Out");
    }

    #[test]
    fn a_category_leans_as_far_as_its_lead_is_decisive() {
        let c = |leader: Option<&str>, a: f64, b: f64| -> CategoryResult {
            serde_json::from_value(
                serde_json::json!({ "label": "PTS", "mine": "", "opponent": "", "leader": leader, "mineValue": a, "opponentValue": b }),
            )
            .unwrap()
        };
        assert_eq!(category_lean(&c(None, 0.0, 0.0)), 0.0);
        assert_eq!(category_lean(&c(Some("tie"), 4.0, 4.0)), 0.0);
        assert!((category_lean(&c(Some("mine"), 100.0, 0.0)) - 1.0).abs() < 1e-9);
        assert!(category_lean(&c(Some("opponent"), 99.0, 100.0)) <= -0.12);
        assert!((category_lean(&c(Some("mine"), 100.0, 75.0)) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_box_score_fits_its_columns_before_it_scrolls() {
        let cols = vec![(50.0, 40.0), (30.0, 20.0), (30.0, 20.0)];
        // Roomy: the names at their widest, the rest shared among the stats.
        let l = box_layout(280.0, &cols);
        assert_eq!((l.name_w, l.col_w.clone(), l.avatar, l.fits), (158.0, vec![54.0, 34.0, 34.0], true, true));
        // Narrower: the names give way first, down to their narrowest, without the avatar.
        let l = box_layout(200.0, &cols);
        assert_eq!((l.name_w, l.col_w.clone(), l.avatar, l.fits), (90.0, vec![50.0, 30.0, 30.0], false, true));
        // Narrower still: the columns close up toward their figures.
        let l = box_layout(BOX_NAME_MIN + 95.0, &cols);
        assert_eq!((l.name_w, l.fits), (BOX_NAME_MIN, true));
        assert!(l.col_w.iter().sum::<f32>() <= 95.0 && l.col_w.iter().zip(&cols).all(|(w, c)| *w >= c.1));
        // Too many for the width: tight, and the stats scroll.
        let l = box_layout(BOX_NAME_MIN + 60.0, &cols);
        assert_eq!((l.name_w, l.col_w.clone(), l.fits), (BOX_NAME_MIN, vec![40.0, 20.0, 20.0], false));
    }

    fn date(d: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap()
    }

    /// A Game as `/games` sends it.
    fn game(id: &str, league: &str, away: &str, home: &str, day: &str, starts: &str, status: &str) -> GameSummary {
        let team = |a: &str| serde_json::json!({ "id": format!("tm_{}", a.to_lowercase()), "abbreviation": a, "logoUrl": null });
        serde_json::from_value(serde_json::json!({
            "id": id, "league": league, "sportsDay": day, "status": status, "startsAt": starts,
            "awayTeam": team(away), "homeTeam": team(home), "score": { "away": 10, "home": 9 }, "situation": null,
        }))
        .unwrap()
    }

    fn on(name: &str, abbrev: &str) -> LineupPlayer {
        serde_json::from_value(serde_json::json!({
            "name": name, "slot": "Bench", "starter": true, "points": 0.0, "projected": 7.8, "injury": null, "espnId": 7,
            "teamId": format!("tm_{}", abbrev.to_lowercase()), "teamAbbrev": abbrev,
        }))
        .unwrap()
    }

    /// The demo's state holding just these Games (the Timeline's Sports Day's, whichever it is).
    fn holding(games: Vec<GameSummary>) -> State {
        let mut s = State::demo(crate::config::Config { base: "http://localhost:3000".into(), token: None, dev: Default::default() });
        s.tl.games = games.into_iter().map(|g| (g.id.clone(), g)).collect();
        s
    }

    #[test]
    fn the_nfl_week_runs_tuesday_to_monday() {
        // Thursday 17 December 2026, Week 15.
        assert_eq!(matchup_window(League::Nfl, date("2026-12-17")), (date("2026-12-15"), date("2026-12-21")));
        assert_eq!(matchup_window(League::Nfl, date("2026-12-21")).0, date("2026-12-15"), "Monday is the week's last day");
        assert_eq!(matchup_window(League::Nfl, date("2026-12-22")).0, date("2026-12-22"), "Tuesday starts the next");
        assert_eq!(matchup_window(League::Nba, date("2026-12-17")), (date("2026-12-17"), date("2026-12-17")), "daily elsewhere");
    }

    #[test]
    fn a_monday_night_kickoff_stored_on_its_utc_date_is_still_this_week() {
        let week = matchup_window(League::Nfl, date("2026-12-17"));
        assert!(in_window(&game("kc_ne", "nfl", "KC", "NE", "2026-12-22", "2026-12-22T01:15:00Z", "scheduled"), week));
        assert!(!in_window(&game("min_ne", "nfl", "MIN", "NE", "2026-12-10", "2026-12-11T01:15:00Z", "final"), week));
        assert!(!in_window(&game("next", "nfl", "NYJ", "NE", "2026-12-27", "2026-12-27T18:00:00Z", "scheduled"), week));
    }

    /// Week 15 of 2026, Thursday night. New England played Minnesota last Thursday (Week 14) and
    /// host Kansas City on Monday night. The Timeline showing last Thursday (picked, or a today
    /// that never moved on) holds that Final: it isn't Romeo Doubs's Game this week.
    #[test]
    fn last_weeks_final_is_not_this_weeks_game() {
        let doubs = on("Romeo Doubs", "NE");
        let today = Some(date("2026-12-17"));
        let s = holding(vec![game("min_ne", "nfl", "MIN", "NE", "2026-12-10", "2026-12-11T01:15:00Z", "final")]);
        assert!(game_state(&s, "football", &doubs, today).is_none(), "no Game, and nothing to light");
        // Read on last week's own day, it was his Game.
        assert!(game_state(&s, "football", &doubs, Some(date("2026-12-10"))).is_some());
    }

    #[test]
    fn this_weeks_game_shows_upcoming_live_or_final() {
        let doubs = on("Romeo Doubs", "NE");
        let today = Some(date("2026-12-17"));
        let s = holding(vec![
            game("min_ne", "nfl", "MIN", "NE", "2026-12-10", "2026-12-11T01:15:00Z", "final"),
            game("kc_ne", "nfl", "KC", "NE", "2026-12-21", "2026-12-22T01:15:00Z", "scheduled"),
        ]);
        let g = game_state(&s, "football", &doubs, today).expect("Monday night");
        assert_eq!((g.game.id.as_str(), g.upcoming, g.live, g.home), ("kc_ne", true, false, true));
        let mut live = game("sf_lac", "nfl", "SF", "LAC", "2026-12-17", "2026-12-18T01:15:00Z", "live");
        live.score = crate::api::Score { away: 7.0, home: 3.0 };
        let s = holding(vec![live]);
        assert!(game_state(&s, "football", &on("Brock Purdy", "SF"), today).is_some_and(|g| g.live));
        // Sunday's Final, from Monday: still this week's.
        let s = holding(vec![game("pit_jax", "nfl", "PIT", "JAX", "2026-12-20", "2026-12-20T18:00:00Z", "final")]);
        let g = game_state(&s, "football", &on("Travis Etienne", "JAX"), Some(date("2026-12-21"))).expect("Sunday's");
        assert!(!g.live && !g.upcoming);
    }

    #[test]
    fn a_bye_week_has_no_game() {
        let s = holding(vec![game("kc_ne", "nfl", "KC", "NE", "2026-12-21", "2026-12-22T01:15:00Z", "scheduled")]);
        assert!(game_state(&s, "football", &on("Garrett Wilson", "NYJ"), Some(date("2026-12-17"))).is_none());
    }

    #[test]
    fn a_daily_lineup_shows_only_that_days_game() {
        let jokic = on("Nikola Jokic", "DEN");
        let s = holding(vec![
            game("y", "nba", "DEN", "LAL", "2026-12-16", "2026-12-17T03:00:00Z", "final"),
            game("t", "nba", "DEN", "PHX", "2026-12-17", "2026-12-18T02:00:00Z", "scheduled"),
        ]);
        assert_eq!(game_state(&s, "basketball", &jokic, Some(date("2026-12-17"))).map(|g| g.game.id.as_str()), Some("t"));
        assert_eq!(game_state(&s, "basketball", &jokic, Some(date("2026-12-16"))).map(|g| g.game.id.as_str()), Some("y"));
        let s = holding(vec![game("y", "nba", "DEN", "LAL", "2026-12-16", "2026-12-17T03:00:00Z", "final")]);
        assert!(game_state(&s, "basketball", &jokic, Some(date("2026-12-17"))).is_none(), "yesterday's Final isn't today's");
        assert!(game_state(&s, "basketball", &jokic, None).is_none(), "the summary shows none");
    }

    /// Game state for each of these, in a Game that stands so with Jokic one of those on the court.
    fn on_court(league: &str, status: &str, conn: Conn, who: &str) -> bool {
        let mut g = game("t", league, "DEN", "PHX", "2026-12-17", "2026-12-18T02:00:00Z", status);
        g.situation = serde_json::from_value(serde_json::json!({
            "segmentLabel": "Q3 4:10",
            "detail": { "league": league, "onCourt": ["pl_jokic", "pl_booker"], "possession": "DEN" },
        }))
        .unwrap();
        let mut p = on(who, "DEN");
        p.player_id = (who != "nobody").then(|| format!("pl_{who}"));
        let mut s = holding(vec![g]);
        s.conn = conn;
        s.follows = "league:nba,league:nfl".into();
        let sport = if league == "nba" { "basketball" } else { "football" };
        game_state(&s, sport, &p, Some(date("2026-12-17"))).expect("tonight's").on_court()
    }

    #[test]
    fn only_who_is_on_the_court_is_lit() {
        assert!(on_court("nba", "live", Conn::Live, "jokic"));
        assert!(!on_court("nba", "live", Conn::Live, "murray"), "live, but on the bench");
        assert!(!on_court("nba", "live", Conn::Live, "nobody"), "one who isn't matched to ours");
        for status in ["final", "scheduled", "delayed", "postponed"] {
            assert!(!on_court("nba", status, Conn::Live, "jokic"), "{status}");
        }
        assert!(!on_court("nba", "live", Conn::Reconnecting(1), "jokic"), "what was known may be old");
        assert!(!on_court("nfl", "live", Conn::Live, "jokic"), "football says whose ball it is, not who's on");
    }

    #[test]
    fn shooting_reads_as_makes_and_attempts() {
        let cats: Vec<CategoryResult> = serde_json::from_value(serde_json::json!([
            { "label": "FG%", "mine": "", "opponent": "", "leader": null, "statId": 19 },
            { "label": "TO", "mine": "", "opponent": "", "leader": null, "statId": 11, "reverse": true }
        ]))
        .unwrap();
        let cols = box_columns("basketball", &cats, false);
        assert_eq!(cols[0].label, "FG");
        let a: Stats = [("13".to_string(), 11.0), ("14".to_string(), 22.0), ("11".to_string(), 2.0)].into();
        let b: Stats = [("13".to_string(), 4.0), ("14".to_string(), 12.0), ("11".to_string(), 5.0)].into();
        assert_eq!(box_cell(&cols[0], Some(&a)), "11/22");
        assert_eq!(box_cell(&cols[0], None), "–");
        assert_eq!(box_leaders(&cols[0], &[(0, Some(&a)), (1, Some(&b))]), vec![0]);
        assert_eq!(box_leaders(&cols[1], &[(0, Some(&a)), (1, Some(&b))]), vec![0], "fewer turnovers lead");
        assert!(box_leaders(&cols[1], &[(0, Some(&a)), (1, Some(&a))]).is_empty(), "nobody leads when all agree");
    }
}
