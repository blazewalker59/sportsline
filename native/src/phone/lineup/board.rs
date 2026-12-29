//! A Lineup as ESPN has it for one period (a day, or a football week): its places, who's in them, and
//! which changes would be taken. Sportsline's API gives all of it, the locks and dates too.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::Pick;
use crate::api::accounts::{FantasyLeague, LineupPlayer};
use crate::api::actions::{Counts, LandsOn, day};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Starter,
    Bench,
    Ir,
}

impl Kind {
    /// Its list's, on the screen.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Starter => "starters",
            Kind::Bench => "bench",
            Kind::Ir => "ir",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Period {
    #[serde(rename = "period")]
    pub id: i64,
    /// The day it is; None for a week.
    #[serde(default, with = "day")]
    pub date: Option<NaiveDate>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Periods {
    /// day | week
    pub unit: String,
    pub current: Period,
    pub last: Period,
}

impl Periods {
    pub fn counts(&self) -> Counts {
        Counts { weeks: self.unit == "week", now: Some(self.current.id) }
    }

    /// "Saturday, December 26", or "Week 17"; "Tomorrow" or "Later" for a day whose date isn't known.
    pub fn name(&self, p: &Period) -> String {
        match (p.date, p.id - self.current.id) {
            (Some(d), _) => d.format("%A, %B %-d").to_string(),
            _ if self.unit == "week" => format!("Week {}", p.id),
            (_, 0) => "Today".into(),
            (_, 1) => "Tomorrow".into(),
            _ => "Later".into(),
        }
    }

    /// The same for a key in the strip: "Today", "Sat", "Week 17".
    pub fn short(&self, p: &Period) -> String {
        match p.date {
            Some(d) if p.id != self.current.id => d.format("%a").to_string(),
            _ => self.name(&Period { date: None, ..p.clone() }),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub slot_id: i64,
    pub slot: String,
    pub kind: Kind,
    pub count: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// Epoch milliseconds.
    pub starts_at: i64,
    /// Its Team's letters, when they're known.
    #[serde(default)]
    pub opponent: Option<String>,
    pub home: bool,
    #[serde(default)]
    pub tbd: bool,
}

/// ESPN's own word on whether they can still be moved in this period; never worked out from a clock.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Lock {
    pub locked: bool,
    /// game_started | first_game | period_over
    #[serde(default)]
    pub reason: Option<String>,
    /// When that's expected, by the schedule: how often to look, and nothing else.
    #[serde(default)]
    pub at: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Way {
    pub slot_id: i64,
    /// The period it would land in.
    pub lands_on: LandsOn,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Man {
    #[serde(flatten)]
    pub p: LineupPlayer,
    pub lock: Lock,
    /// Everywhere they can go, and from when.
    pub moves: Vec<Way>,
    /// Their Games in this period; None when ESPN's schedule couldn't be read, which says nothing of them.
    pub games: Option<Vec<Game>>,
    #[serde(default)]
    pub average: Option<f64>,
}

/// One place in the Lineup, and who's in it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub slot_id: i64,
    pub slot: String,
    pub kind: Kind,
    pub player: Option<Man>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub period: Period,
    pub periods: Periods,
    pub revision: String,
    pub editable: bool,
    /// moves_off | period_over | season_over | team_locked, or one that isn't known here.
    pub read_only_reason: Option<String>,
    pub slots: Vec<Slot>,
    pub rows: Vec<Row>,
    /// Whether someone added now could still play in it.
    #[serde(default)]
    pub adds: Option<Adds>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Adds {
    pub open: bool,
    #[serde(default)]
    pub until: Option<String>,
}

/// One Player to one slot, as it's kept and sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(rename = "espnId")]
    pub man: i64,
    #[serde(rename = "toSlotId")]
    pub to: i64,
}

/// One change: a Player moved, or two swapped, together.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub moves: Vec<Step>,
}

impl Man {
    pub fn id(&self) -> i64 {
        self.p.espn_id.unwrap_or_default()
    }

    pub fn locked(&self) -> bool {
        self.lock.locked
    }

    fn way(&self, to: i64) -> Option<&Way> {
        self.moves.iter().find(|w| w.slot_id == to)
    }

    /// The soonest anything can be done with them.
    pub fn soonest(&self) -> Option<i64> {
        self.moves.iter().map(|w| w.lands_on.period).min()
    }

    /// They have no Game in this period.
    pub fn off(&self) -> bool {
        self.games.as_ref().is_some_and(|g| g.is_empty())
    }

    /// They have a Game that hasn't begun, and could start in it.
    pub fn could_start(&self) -> bool {
        !self.locked() && self.games.as_ref().is_some_and(|g| !g.is_empty()) && !self.out()
    }

    /// They won't play, whatever the schedule says.
    pub fn out(&self) -> bool {
        self.p.injury.as_deref().is_some_and(out)
    }

    /// Why a Starter won't score, if they won't.
    pub fn problem(&self, weekly: bool) -> Option<&'static str> {
        match self.p.injury.as_deref() {
            Some("SUSPENSION") => Some("Suspended"),
            Some(x) if out(x) => Some("Out"),
            _ if self.off() => Some(if weekly { "Bye week" } else { "No game" }),
            _ => None,
        }
    }
}

/// ESPN's statuses for someone who won't play, baseball's lists too ("FIFTEEN_DAY_DL"): as best.ts has it.
fn out(injury: &str) -> bool {
    matches!(injury, "OUT" | "SUSPENSION" | "INJURY_RESERVE" | "PATERNITY" | "BEREAVEMENT")
        || injury.strip_suffix("_DL").or(injury.strip_suffix("_IL")).is_some_and(|x| !x.is_empty())
}

impl Row {
    pub fn pick(&self) -> Pick {
        self.player.as_ref().map_or(Pick::Empty(self.slot_id), |m| Pick::Man(m.id()))
    }
}

impl Board {
    pub fn weekly(&self) -> bool {
        self.periods.unit == "week"
    }

    pub fn man(&self, id: i64) -> Option<&Man> {
        self.rows.iter().filter_map(|r| r.player.as_ref()).find(|m| m.id() == id)
    }

    fn row_of(&self, id: i64) -> Option<usize> {
        self.rows.iter().position(|r| r.player.as_ref().is_some_and(|m| m.id() == id))
    }

    fn kind(&self, slot: i64) -> Option<Kind> {
        self.slots.iter().find(|s| s.slot_id == slot).map(|s| s.kind)
    }

    pub fn slot_name(&self, slot: i64) -> &str {
        self.slots.iter().find(|s| s.slot_id == slot).map_or("", |s| s.slot.as_str())
    }

    pub fn of(&self, kind: Kind) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.kind == kind).collect()
    }

    /// A place for one more on the bench, when it has the room.
    pub fn open_bench(&self) -> Option<Row> {
        let s = self.slots.iter().find(|s| s.kind == Kind::Bench)?;
        let bench = self.of(Kind::Bench);
        let free = bench.len() < s.count && bench.iter().all(|r| r.player.is_some());
        free.then(|| Row { slot_id: s.slot_id, slot: s.slot.clone(), kind: Kind::Bench, player: None })
    }

    /// Who the Lineup can use and has a Game in this period, starting or not; None when the schedule
    /// couldn't be read. IR can't be used.
    pub fn with_a_game(&self) -> Option<usize> {
        let men = || self.rows.iter().filter(|r| r.kind != Kind::Ir).filter_map(|r| r.player.as_ref());
        men().all(|m| m.games.is_some()).then(|| men().filter(|m| !m.off()).count())
    }

    /// Starting places with someone in them who plays.
    pub fn playing(&self) -> usize {
        self.of(Kind::Starter).iter().filter(|r| r.player.as_ref().is_some_and(|m| m.problem(self.weekly()).is_none())).count()
    }

    pub fn can_pick(&self, pick: &Pick) -> bool {
        self.editable
            && match pick {
                Pick::Man(m) => self.man(*m).is_some_and(|m| !m.locked()),
                Pick::Empty(_) => true,
            }
    }

    /// The change that puts what's picked here, if ESPN would take it.
    pub fn change(&self, pick: &Pick, here: &Pick) -> Option<Change> {
        let slot = |m: i64| self.row_of(m).map(|i| self.rows[i].slot_id);
        let (who, from, to, other) = match (pick, here) {
            (Pick::Man(a), Pick::Man(b)) => (self.man(*a)?, slot(*a)?, slot(*b)?, Some(self.man(*b)?)),
            (Pick::Man(a), Pick::Empty(to)) | (Pick::Empty(to), Pick::Man(a)) => (self.man(*a)?, slot(*a)?, *to, None),
            _ => return None,
        };
        let fits = |m: &Man, to: i64| !m.locked() && m.way(to).is_some();
        let ok = self.editable && from != to && fits(who, to) && other.is_none_or(|o| fits(o, from));
        let mut moves = vec![Step { man: who.id(), to }];
        moves.extend(other.map(|o| Step { man: o.id(), to: from }));
        ok.then_some(Change { moves })
    }

    /// When a change lands: the latest of its moves.
    pub fn lands(&self, c: &Change) -> Option<&LandsOn> {
        let ways = c.moves.iter().filter_map(|m| self.man(m.man)?.way(m.to));
        ways.map(|w| &w.lands_on).max_by_key(|l| l.period)
    }

    /// The change means here what it meant where it was made: the same Players, still free to go, to
    /// places still theirs to take.
    pub fn takes(&self, c: &Change) -> bool {
        let at = |m: i64| self.row_of(m).map(|i| self.rows[i].slot_id);
        let free = |to: i64| self.kind(to) == Some(Kind::Bench) || self.rows.iter().any(|r| r.slot_id == to && r.player.is_none());
        let goes = |s: &Step| at(s.man) != Some(s.to) && self.man(s.man).is_some_and(|m| !m.locked() && m.way(s.to).is_some());
        self.editable
            && c.moves.iter().all(goes)
            && match c.moves.as_slice() {
                [a] => free(a.to),
                [a, b] => at(a.man) == Some(b.to) && at(b.man) == Some(a.to),
                _ => false,
            }
    }

    /// Whoever isn't there yet goes: a Lineup read since may have some or all of it.
    pub fn make(&mut self, c: &Change) {
        // Everyone's lifted before anyone's put down, so a swap or a chain finds its places.
        let mut going = vec![];
        for m in &c.moves {
            let Some(i) = self.row_of(m.man).filter(|i| self.rows[*i].slot_id != m.to) else { continue };
            going.push((m.to, i, self.rows[i].player.take()));
        }
        let left: Vec<i64> = going.iter().map(|(_, i, _)| *i as i64).collect();
        let mut added = vec![];
        for (to, _, who) in going {
            // A place someone just left, before one that was empty.
            let free = |i: &usize| self.rows[*i].slot_id == to && self.rows[*i].player.is_none();
            let at = (0..self.rows.len()).filter(free).min_by_key(|i| !left.contains(&(*i as i64)));
            match at {
                Some(j) => self.rows[j].player = who,
                None => added.push((to, who)),
            }
        }
        for (to, who) in added {
            let Some(kind) = self.kind(to) else { continue };
            let at = self.rows.iter().rposition(|r| r.slot_id == to).map_or(self.rows.len(), |j| j + 1);
            self.rows.insert(at, Row { slot_id: to, slot: self.slot_name(to).to_string(), kind, player: who });
        }
        // A bench has no empty places to show.
        if !left.is_empty() {
            self.rows.retain(|r| r.kind != Kind::Bench || r.player.is_some());
        }
    }

    /// What the Starters have, and are projected to score.
    pub fn totals(&self) -> (f64, Option<f64>) {
        let men = || self.of(Kind::Starter).into_iter().filter_map(|r| r.player.as_ref());
        let should: Vec<f64> = men().filter_map(|m| m.p.projected).collect();
        (men().filter_map(|m| m.p.points).sum::<f64>() + 0.0, (!should.is_empty()).then(|| should.iter().sum()))
    }
}

/// A Lineup that can't be changed from here: the Matchup's, as it is.
pub fn look_only(l: &FantasyLeague) -> Option<Board> {
    let m = l.matchup.as_ref()?;
    let period = Period { id: m.scoring_period.unwrap_or(m.matchup_period as i64), date: None };
    let rows = m.mine.lineup.iter().map(|p| Row {
        slot_id: -1,
        slot: p.slot.clone(),
        kind: match p.slot.as_str() {
            _ if p.starter => Kind::Starter,
            "IR" | "IL" | "Taxi" => Kind::Ir,
            _ => Kind::Bench,
        },
        player: Some(Man { p: p.clone(), lock: Lock::default(), moves: vec![], games: None, average: None }),
    });
    Some(Board {
        rows: rows.collect(),
        periods: Periods { unit: "week".into(), current: period.clone(), last: period.clone() },
        period,
        revision: String::new(),
        editable: false,
        read_only_reason: None,
        slots: vec![],
        adds: None,
    })
}

/// Invented Lineups with something of everything in them, for a period `on` days or weeks from now's.
pub fn demo(league: &str, on: i64) -> Board {
    let nba = league.contains("nba") || league.contains("basketball");
    let text = if nba { include_str!("demo-nba.json") } else { include_str!("demo-nfl.json") };
    let mut b: Board = serde_json::from_str(text).expect("the demo's Lineup");
    b.period.id += on;
    b.period.date = b.period.date.map(|d| d + chrono::Duration::days(on));
    if on > 0 {
        // Nothing has started on a later day.
        let slots = b.slots.clone();
        let lands = LandsOn { period: b.period.id, date: b.period.date, is_now: false };
        for r in &mut b.rows {
            let from = r.slot_id;
            let Some(m) = &mut r.player else { continue };
            (m.lock, m.p.points, m.p.day_line) = (Lock::default(), None, None);
            if let Some(games) = m.games.as_mut().filter(|_| nba) {
                // Two days in three.
                let who = m.p.espn_id.unwrap_or_default() + on;
                let opponent = ["MIA", "CHI", "ATL", "DEN", "UTA"][(who % 5) as usize].to_string();
                let starts_at = (b.period.date.and_then(|d| d.and_hms_opt(24 - (who % 2) as u32, 30, 0)))
                    .or_else(|| b.period.date?.and_hms_opt(23, 30, 0))
                    .map_or(0, |t| t.and_utc().timestamp_millis());
                *games =
                    if who % 3 == 0 { vec![] } else { vec![Game { starts_at, opponent: Some(opponent), home: who % 2 == 0, tbd: false }] };
            }
            if m.moves.is_empty() && from != slots.last().map_or(-1, |s| s.slot_id) {
                // The bench, at least.
                m.moves.extend(
                    slots
                        .iter()
                        .filter(|s| s.kind == Kind::Bench && s.slot_id != from)
                        .map(|s| Way { slot_id: s.slot_id, lands_on: lands.clone() }),
                );
            }
            for w in &mut m.moves {
                w.lands_on = lands.clone();
            }
        }
    }
    b
}
