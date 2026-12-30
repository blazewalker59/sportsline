//! A Game as one line (docs/design/iphone.md, "The Lead"): who leads and by how much, over game time. Made only from
//! what the Plays say, and it's theirs exactly: a score stands at the moment its Play has, one that was taken back never
//! was, and where the Plays skip some of the Game the line has a gap rather than a guess. Pure.

use crate::api::{GameSummary, ItemKind, ItemStatus, League, Score, TimelineItem};
use crate::timeline::is_live;
use crate::ui::format::num;

/// The score, as something read at a moment said it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub label: String,
    pub away: f64,
    pub home: f64,
    /// Its place among the others.
    pub order: f64,
    /// How many Plays it stands for: itself, and those straight after that say the same.
    pub plays: usize,
}

/// Where a segment's label puts a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// In a segment (from 0), with this much of it left, in its own units; None when it has no clock.
    In(usize, Option<f32>),
    /// Once that many segments have been played.
    After(usize),
}

/// Segments in regulation, and how long one is: minutes, or a half-inning as one.
fn regulation(league: League) -> (usize, f32) {
    match league {
        League::Nba => (4, 12.0),
        League::Cbb => (2, 20.0),
        League::Nfl | League::Cfb => (4, 15.0),
        League::Nhl => (3, 20.0),
        League::Mlb => (18, 1.0),
    }
}

fn overtime(league: League) -> f32 {
    match league {
        League::Nba | League::Cbb | League::Nhl => 5.0,
        League::Nfl => 10.0,
        League::Cfb => 4.0,
        League::Mlb => 1.0,
    }
}

/// The most one Play adds. More at once, and Plays are missing.
fn most(league: League) -> f64 {
    match league {
        League::Nba | League::Cbb | League::Mlb => 4.0,
        League::Nfl | League::Cfb => 8.0,
        League::Nhl => 1.0,
    }
}

/// "4:31", "57.3" (seconds), "05:18".
fn clock(s: &str) -> Option<f32> {
    match s.split_once(':') {
        Some((m, s)) => Some(m.parse::<f32>().ok()? + s.parse::<f32>().ok()? / 60.0),
        None => Some(s.parse::<f32>().ok()? / 60.0),
    }
}

/// "Q3", "H2", "P2", "2nd", "OT", "2OT", "SO": the segment, from 0.
fn segment(word: &str, league: League) -> Option<usize> {
    let (regular, _) = regulation(league);
    let w = word.to_ascii_uppercase();
    if w == "OT" {
        return Some(regular);
    }
    if w == "SO" {
        return Some(regular + 1);
    }
    let digits: String = w.chars().filter(char::is_ascii_digit).collect();
    let n = digits.parse::<usize>().ok().filter(|n| (1..=40).contains(n))?;
    let rest: String = w.chars().filter(|c| !c.is_ascii_digit()).collect();
    match rest.as_str() {
        "OT" => Some(regular + n - 1),
        "Q" | "H" | "P" | "ST" | "ND" | "RD" | "TH" => Some(n - 1),
        _ => None,
    }
}

fn place(label: &str, league: League) -> Option<Place> {
    let words: Vec<&str> = label.split_whitespace().collect();
    let first = words.first()?.to_ascii_lowercase();
    if league == League::Mlb {
        let inning: usize = words.get(1)?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok().filter(|n| *n >= 1)?;
        let top = (inning - 1) * 2;
        return match first.get(..3)? {
            "top" => Some(Place::In(top, None)),
            "mid" => Some(Place::After(top + 1)),
            "bot" => Some(Place::In(top + 1, None)),
            "end" => Some(Place::After(top + 2)),
            _ => None,
        };
    }
    if first.starts_with("half") {
        return Some(Place::After(regulation(league).0 / 2));
    }
    if first == "end" {
        let of = words.iter().skip(1).find(|w| !w.eq_ignore_ascii_case("of"))?;
        return segment(of, league).map(|s| Place::After(s + 1));
    }
    let seg = segment(words[0], league)?;
    Some(Place::In(seg, words.get(1).and_then(|c| clock(c))))
}

/// Regulation's length.
pub fn regular(league: League) -> f32 {
    let (n, l) = regulation(league);
    n as f32 * l
}

/// When a label is, in regulation.
pub fn moment(label: &str, league: League) -> Option<f32> {
    let l = regulation(league).1;
    Some(match place(label, league)? {
        Place::After(n) => n as f32 * l,
        Place::In(s, Some(left)) => s as f32 * l + (l - left).clamp(0.0, l),
        Place::In(s, None) => s as f32 * l + l * 0.5,
    })
}

/// A moment's label, in regulation.
pub fn tell(t: f32, league: League) -> String {
    let (n, l) = regulation(league);
    Axis { league, lengths: vec![l; n] }.label(t)
}

/// Where the Game's segments begin and end on the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    league: League,
    /// Each segment's length: regulation's, then any overtimes played.
    lengths: Vec<f32>,
}

impl Axis {
    fn new(league: League, places: impl Iterator<Item = Place> + Clone) -> Axis {
        let (regular, length) = regulation(league);
        let played = places
            .clone()
            .map(|p| match p {
                Place::In(s, _) => s + 1,
                Place::After(n) => n,
            })
            .max()
            .unwrap_or(0);
        let mut lengths = vec![length; regular];
        for s in regular..played.max(regular) {
            // A playoff overtime is a whole period: its clock says so.
            let left = places.clone().filter_map(|p| if let Place::In(at, Some(left)) = p { (at == s).then_some(left) } else { None });
            let longest = left.fold(0.0f32, f32::max);
            let own = if league == League::Nhl && s > regular { overtime(league).min(2.0) } else { overtime(league) };
            lengths.push(if longest > own + 0.01 { length.max(longest) } else { own });
        }
        Axis { league, lengths }
    }

    pub fn end(&self) -> f32 {
        self.lengths.iter().sum()
    }

    fn start(&self, seg: usize) -> f32 {
        self.lengths.iter().take(seg).sum()
    }

    fn length(&self, seg: usize) -> f32 {
        self.lengths.get(seg).copied().unwrap_or(0.0)
    }

    /// Where each segment worth a tick starts, and its name: quarters, periods, every third inning, each overtime.
    pub fn ticks(&self) -> Vec<(f32, String)> {
        let (regular, _) = regulation(self.league);
        let mut out = vec![];
        for s in 0..self.lengths.len() {
            let name = match self.league {
                League::Mlb if s % 6 == 0 || (s >= regular && s % 2 == 0) => format!("{}", s / 2 + 1),
                League::Mlb => continue,
                _ if s == regular => "OT".into(),
                League::Nhl if s > regular && self.length(s) < 3.0 => "SO".into(),
                _ if s > regular => format!("{}OT", s - regular + 1),
                League::Cbb => format!("H{}", s + 1),
                League::Nhl => format!("P{}", s + 1),
                _ => format!("Q{}", s + 1),
            };
            out.push((self.start(s), name));
        }
        out
    }

    /// The clock at `t`, for a finger on the line: "Q4 2:31", "Bot 8th", "Q4 0:00".
    pub fn label(&self, t: f32) -> String {
        let mut seg = 0;
        while seg + 1 < self.lengths.len() && t >= self.start(seg + 1) {
            seg += 1;
        }
        if self.league == League::Mlb {
            let n = seg / 2 + 1;
            let th = match (n % 10, n % 100) {
                (_, 11..=13) => "th",
                (1, _) => "st",
                (2, _) => "nd",
                (3, _) => "rd",
                _ => "th",
            };
            return format!("{} {n}{th}", if seg % 2 == 0 { "Top" } else { "Bot" });
        }
        let name = match regulation(self.league).0 {
            r if seg == r => "OT".to_string(),
            r if self.league == League::Nhl && seg > r && self.length(seg) < 3.0 => return "SO".into(),
            r if seg > r => format!("{}OT", seg - r + 1),
            _ if self.league == League::Cbb => format!("H{}", seg + 1),
            _ if self.league == League::Nhl => format!("P{}", seg + 1),
            _ => format!("Q{}", seg + 1),
        };
        if self.league == League::Cfb && seg >= 4 {
            return name; // no clock
        }
        let left = (self.length(seg) - (t - self.start(seg))).max(0.0) * 60.0 + 0.01;
        format!("{name} {}:{:02}", left as u32 / 60, left as u32 % 60)
    }
}

/// The score from this moment on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub t: f32,
    pub away: f64,
    pub home: f64,
    /// Plays between the last mark and this one are missing: how it got here isn't known.
    pub gap: bool,
}

impl Mark {
    /// The away Team's lead; the home Team's is below nothing.
    pub fn lead(&self) -> f32 {
        (self.away - self.home) as f32
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub axis: Axis,
    /// The first is where what's known begins: the start of the Game, or partway.
    pub marks: Vec<Mark>,
    /// The Game's own moment; its end once it's over.
    pub now: f32,
    pub live: bool,
}

/// Each reading keeps its place only if it agrees with the rest: neither Team's score ever falls. What a Source gets
/// wrong for a moment, high or low, is outvoted by the readings round it, and nothing beats the Game's own score.
fn agreeing(all: Vec<(f32, f64, f64, usize)>, now: Score) -> Vec<(f32, f64, f64)> {
    // Runs of one score, so a whole Game is a couple of hundred.
    let mut runs: Vec<(f64, f64, usize, usize)> = vec![];
    for (i, (_, a, h, _)) in all.iter().enumerate() {
        if *a > now.away || *h > now.home {
            continue;
        }
        match runs.last_mut() {
            Some(r) if (r.0, r.1) == (*a, *h) && r.3 == i => r.3 = i + 1,
            _ => runs.push((*a, *h, i, i + 1)),
        }
    }
    let mut best: Vec<(usize, Option<usize>)> = Vec::with_capacity(runs.len());
    for (i, r) in runs.iter().enumerate() {
        let from = (0..i).filter(|j| runs[*j].0 <= r.0 && runs[*j].1 <= r.1).max_by_key(|j| best[*j].0);
        let plays: usize = all[r.2..r.3].iter().map(|x| x.3).sum();
        best.push((plays + from.map_or(0, |j| best[j].0), from));
    }
    let mut at = (0..runs.len()).max_by_key(|i| best[*i].0);
    let mut kept = vec![];
    while let Some(i) = at {
        kept.push(i);
        at = best[i].1;
    }
    kept.into_iter().rev().flat_map(|i| all[runs[i].2..runs[i].3].iter().map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>()).collect()
}

impl Series {
    /// The line of a Game from what's been read of it; None before it starts, or when nothing says where it stands.
    pub fn new(g: &GameSummary, readings: &[Reading]) -> Option<Series> {
        let live = is_live(g);
        if !live && g.status != "final" {
            return None;
        }
        let mut readings: Vec<&Reading> = readings.iter().collect();
        readings.sort_by(|a, b| a.order.total_cmp(&b.order));
        let placed: Vec<(Place, &Reading)> = readings.iter().filter_map(|r| place(&r.label, g.league).map(|p| (p, *r))).collect();
        let stands = g.situation.as_ref().filter(|_| live).and_then(|s| place(&s.segment_label, g.league));
        let axis = Axis::new(g.league, placed.iter().map(|p| p.0).chain(stands));
        let outs = g.situation.as_ref().and_then(|s| s.detail.as_deref()).and_then(|d| match d {
            crate::api::SituationDetail::Mlb(m) => m.outs,
            _ => None,
        });
        // The moment it stands at: the Game's own clock, never before the last Play.
        let at = |p: Place| match p {
            Place::After(n) => axis.start(n),
            Place::In(s, Some(left)) => axis.start(s) + (axis.length(s) - left).clamp(0.0, axis.length(s)),
            Place::In(s, None) => axis.start(s),
        };
        let mut now = stands.map(|p| match p {
            Place::In(s, None) if g.league == League::Mlb => axis.start(s) + (0.15 + outs.unwrap_or(0.0) as f32 * 0.28).min(0.95),
            p => at(p),
        });
        // Without a clock (an inning, college overtime), a segment's readings share it out in the order they came, up
        // to now in the one being played.
        let mut all: Vec<(f32, f64, f64, usize)> = Vec::with_capacity(placed.len());
        let mut i = 0;
        while i < placed.len() {
            let untimed = |p: Place| match (g.league, p) {
                (League::Mlb, Place::In(..)) => true,
                (League::Cfb, Place::In(s, _)) => s >= 4,
                // A shootout. Any other segment without its clock is one starting.
                (League::Nhl, Place::In(s, None)) => s >= 4,
                _ => false,
            };
            if let (Place::In(seg, _), true) = (placed[i].0, untimed(placed[i].0)) {
                let n = placed[i..].iter().take_while(|p| matches!(p.0, Place::In(s, _) if s == seg) && untimed(p.0)).count();
                let to = match now {
                    Some(t) if t >= axis.start(seg) && t < axis.start(seg) + axis.length(seg) => t - axis.start(seg),
                    _ => axis.length(seg),
                };
                let plays: usize = placed[i..i + n].iter().map(|p| p.1.plays).sum();
                let mut k = 0;
                for (_, r) in &placed[i..i + n] {
                    all.push((axis.start(seg) + to * (k as f32 + 0.5) / plays as f32, r.away, r.home, r.plays));
                    k += r.plays;
                }
                i += n;
            } else {
                all.push((at(placed[i].0), placed[i].1.away, placed[i].1.home, placed[i].1.plays));
                i += 1;
            }
        }
        // A Play put in late has its own time; ones at the same time keep their order.
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let last = all.last().map(|r| r.0);
        let t = match (live, now, last) {
            (false, ..) => axis.end(),
            (true, Some(n), Some(l)) => n.max(l),
            (true, Some(n), None) => n,
            (true, None, Some(l)) => l,
            (true, None, None) => return None,
        };
        now = Some(t);
        let t = now.unwrap_or(t);
        let kept = agreeing(all, g.score);
        let mut marks: Vec<Mark> = vec![];
        let mut seen: Option<(f32, f64, f64)> = None;
        // Basketball doesn't go this long without a basket. A drive or a scoreless period can.
        let basketball = matches!(g.league, League::Nba | League::Cbb);
        let lapse = if basketball { regulation(g.league).1 * 0.16 } else { f32::MAX };
        for r in kept.into_iter().chain([(t, g.score.away, g.score.home)]) {
            match seen {
                None => {
                    // The Game started level: from there if it's all here, else from what's first known.
                    let begun = r.0 <= regulation(g.league).1 * 0.1 && r.1 + r.2 <= most(g.league);
                    if begun || r.1 + r.2 == 0.0 {
                        marks.push(Mark { t: 0.0, away: 0.0, home: 0.0, gap: false });
                        if r.1 + r.2 > 0.0 {
                            marks.push(Mark { t: r.0, away: r.1, home: r.2, gap: false });
                        }
                    } else {
                        marks.push(Mark { t: r.0, away: r.1, home: r.2, gap: false });
                    }
                }
                Some((was, a, h)) if (a, h) != (r.1, r.2) => {
                    let (da, dh) = (r.1 - a, r.2 - h);
                    // The Game's own score comes a moment before the Play that made it, so one Play's worth isn't a gap.
                    let gap = da.max(dh) > most(g.league) || (da > 0.0 && dh > 0.0) || r.0 - was > lapse;
                    // Football's feeds can give a whole drive the clock it began at: a second score there isn't the
                    // extra point, it's another drive's, so it stands a little after.
                    let football = matches!(g.league, League::Nfl | League::Cfb);
                    let last = marks.last().copied().filter(|m| m.t > 0.0);
                    let t = match last {
                        Some(m) if football && m.t >= r.0 && da.max(dh) >= 3.0 => (m.t + regulation(g.league).1 * 0.06).min(t).max(m.t),
                        Some(m) if football => r.0.max(m.t),
                        _ => r.0,
                    };
                    let one = last.is_some_and(|m| m.t == t && marks_len_ok(&m, a, h));
                    match marks.last_mut().filter(|_| one) {
                        Some(m) => (m.away, m.home) = (r.1, r.2),
                        None => marks.push(Mark { t, away: r.1, home: r.2, gap }),
                    }
                }
                _ => {}
            }
            seen = Some(r);
        }
        Some(Series { axis, marks, now: t, live })
    }

    /// The same line for a Prediction: its Odds over time, with what they got in at as level. In points of a percent;
    /// `points` are (when, chance), in order.
    pub fn of_odds(points: &[(f64, f64)], entry: f64, live: bool) -> Option<Series> {
        const LONG: f32 = 48.0;
        let (first, last) = (points.first()?, points.last()?);
        if last.0 <= first.0 {
            return None;
        }
        let at = |t: f64| ((t - first.0) / (last.0 - first.0)) as f32 * LONG;
        let mark = |(t, c): &(f64, f64)| {
            let d = (c - entry) * 100.0;
            Mark { t: at(*t), away: d.max(0.0), home: (-d).max(0.0), gap: false }
        };
        Some(Series { axis: Axis { league: League::Nba, lengths: vec![LONG] }, marks: points.iter().map(mark).collect(), now: LONG, live })
    }

    /// The same line for a Matchup: the Viewer's score less the other's, `points` as (how far along from 0 to 1, theirs, the
    /// other's), in order.
    pub fn of_race(points: &[(f64, f64, f64)], live: bool) -> Option<Series> {
        const LONG: f32 = 48.0;
        if points.len() < 2 {
            return None;
        }
        let marks = points.iter().map(|(x, mine, other)| Mark { t: *x as f32 * LONG, away: *mine, home: *other, gap: false }).collect();
        Some(Series { axis: Axis { league: League::Nba, lengths: vec![LONG] }, marks, now: LONG, live })
    }

    /// Where what's known begins.
    pub fn from(&self) -> f32 {
        self.marks.first().map_or(0.0, |m| m.t)
    }

    /// The mark standing at `t`.
    fn standing(&self, t: f32) -> usize {
        self.marks.partition_point(|m| m.t <= t + 1e-4).saturating_sub(1)
    }

    pub fn score(&self, t: f32) -> (f64, f64) {
        self.marks.get(self.standing(t)).map_or((0.0, 0.0), |m| (m.away, m.home))
    }

    /// How long the climb to a mark takes to draw: `win`, or what there is since the one before.
    fn climb(&self, i: usize, win: f32) -> f32 {
        if i == 0 { 0.0 } else { win.min((self.marks[i].t - self.marks[i - 1].t) * 0.96).max(1e-4) }
    }

    /// The lead as the line draws it: each score's own from its moment on, climbed to over the `win` before it.
    pub fn lead(&self, t: f32, win: f32) -> f32 {
        let i = self.standing(t);
        let Some(m) = self.marks.get(i) else { return 0.0 };
        let Some(next) = self.marks.get(i + 1) else { return m.lead() };
        let w = self.climb(i + 1, win);
        let k = ((t - (next.t - w)) / w).clamp(0.0, 1.0);
        m.lead() + (next.lead() - m.lead()) * (k * k * (3.0 - 2.0 * k))
    }

    /// The stretches nothing is known of, inside what is: from when to when.
    pub fn gaps(&self) -> Vec<(f32, f32)> {
        self.marks.windows(2).filter(|w| w[1].gap).map(|w| (w[0].t, w[1].t)).collect()
    }

    /// When the score became this; None if it's not on the line.
    pub fn when(&self, away: f64, home: f64) -> Option<f32> {
        self.marks.iter().find(|m| (m.away, m.home) == (away, home)).map(|m| m.t)
    }

    /// The most either Team has led by over `a..b`: up, and down.
    pub fn reach(&self, a: f32, b: f32) -> (f32, f32) {
        let mut out = (0.0f32, 0.0f32);
        let first = self.standing(a);
        for m in self.marks.iter().skip(first).take_while(|m| m.t <= b + 1e-4) {
            out = (out.0.max(m.lead()), out.1.max(-m.lead()));
        }
        out
    }

    /// Each time one Team took the lead from the other: when, and whether it's now the home Team's.
    pub fn changes(&self) -> Vec<(f32, bool)> {
        let mut had: Option<bool> = None;
        let mut out = vec![];
        for m in &self.marks {
            let l = m.lead();
            if l == 0.0 {
                continue;
            }
            let home = l < 0.0;
            if had.is_some_and(|h| h != home) {
                out.push((m.t, home));
            }
            had = Some(home);
        }
        out
    }

    /// A Team's run in a basketball Game, up to now: its points and the other's ("14–2"), and whether it's the home
    /// Team's. Only one worth saying, and only while it's going.
    pub fn run(&self) -> Option<(f64, f64, bool)> {
        if !matches!(self.axis.league, League::Nba | League::Cbb) {
            return None;
        }
        let last = self.marks.last()?;
        let mut best: Option<(f64, f64, bool)> = None;
        for m in self.marks.iter().rev().skip(1).take_while(|m| self.now - m.t <= 6.0) {
            let (a, h) = (last.away - m.away, last.home - m.home);
            for (us, them, home) in [(a, h, false), (h, a, true)] {
                if us >= 8.0 && them * 4.0 <= us && us - them > best.map_or(7.0, |b| b.0 - b.1) {
                    best = Some((us, them, home));
                }
            }
            if self.marks.iter().any(|x| x.gap && x.t > m.t) {
                break;
            }
        }
        best
    }

    /// What the line shows, said: "Knicks lead by 2. 14 lead changes, the last at Q4 3:05."
    pub fn words(&self, away: &str, home: &str) -> String {
        let Some(m) = self.marks.last() else { return String::new() };
        let l = m.lead() as f64;
        let mut said = match (l == 0.0, self.live) {
            (true, true) => "Tied".to_string(),
            (true, false) => "Ended tied".into(),
            (false, live) => {
                let who = if l > 0.0 { away } else { home };
                format!("{who} {} by {}", if live { "lead" } else { "won" }, num(l.abs()))
            }
        };
        let changes = self.changes();
        let known = self.from() == 0.0 && self.gaps().is_empty();
        match (changes.last(), known) {
            (None, true) if m.away + m.home > 0.0 => said.push_str(". No lead changes"),
            (Some((t, _)), true) => {
                let n = changes.len();
                said.push_str(&format!(". {n} lead change{}, the last at {}", if n == 1 { "" } else { "s" }, self.axis.label(*t)));
            }
            (Some((t, _)), false) => said.push_str(&format!(". Lead last changed at {}", self.axis.label(*t))),
            _ => {}
        }
        said
    }
}

/// Two scores at one moment (a touchdown and its kick) are one mark, unless it's where the line starts.
fn marks_len_ok(m: &Mark, a: f64, h: f64) -> bool {
    m.t > 0.0 && (m.away, m.home) == (a, h)
}

/// What a Game's items say of its score. Ones taken back say nothing, nor do the notes that they were.
pub fn readings<'a>(items: impl IntoIterator<Item = &'a TimelineItem>) -> Vec<Reading> {
    items
        .into_iter()
        .filter(|i| i.kind != ItemKind::Overturn && i.status == ItemStatus::Active)
        .filter(|i| !matches!(i.milestone.as_deref(), Some("final" | "postponed" | "delay")))
        .map(|i| Reading {
            // A segment's end is at its end, not at its start.
            label: if i.milestone.as_deref() == Some("segment_end") && i.league != League::Mlb {
                format!("End of {}", i.segment_label.split_whitespace().next().unwrap_or_default())
            } else {
                i.segment_label.clone()
            },
            away: i.score.away,
            home: i.score.home,
            order: i.sequence,
            plays: 1,
        })
        .collect()
}

#[cfg(test)]
#[path = "series_tests.rs"]
mod tests;
