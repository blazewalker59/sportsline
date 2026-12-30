//! The demo's Games, whole: a few of each one's Plays are written, and this makes up the scores between them, the same
//! ones each time. Never for a real Game: a line with something missing says so.

use super::series::{Reading, moment, tell};
use crate::api::{GameSummary, League};
use crate::timeline::is_live;

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `points` as the scores a Team gets them in.
fn split(league: League, points: f64, dice: &mut Dice) -> Vec<f64> {
    let mut left = points;
    let mut out = vec![];
    while left > 0.0 {
        let one = match league {
            League::Nba | League::Cbb => {
                if left >= 5.0 && dice.roll() < 0.35 || left == 3.0 {
                    3.0
                } else {
                    left.min(2.0)
                }
            }
            League::Nfl | League::Cfb => [7.0, 3.0].into_iter().find(|p| left == *p || left - p >= 3.0).unwrap_or(left.min(7.0)),
            League::Nhl | League::Mlb => 1.0,
        };
        out.push(one);
        left -= one;
    }
    out
}

/// What led up to where the Game stands, through every score in `known`.
pub fn history(g: &GameSummary, known: &[Reading]) -> Vec<Reading> {
    let end = match (&g.situation, is_live(g)) {
        (Some(s), true) => moment(&s.segment_label, g.league),
        _ => Some(super::series::regular(g.league)),
    };
    let Some(end) = end else { return vec![] };
    let mut at: Vec<(f32, f64, f64)> = known.iter().filter_map(|r| Some((moment(&r.label, g.league)?, r.away, r.home))).collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stops = vec![(0.0f32, 0.0f64, 0.0f64)];
    for r in at.into_iter().chain([(end, g.score.away, g.score.home)]) {
        let last = stops[stops.len() - 1];
        if r.0 <= end && r.0 > last.0 + 0.2 && r.1 >= last.1 && r.2 >= last.2 && r.1 <= g.score.away && r.2 <= g.score.home {
            stops.push(r);
        }
    }
    if let Some(l) = stops.last_mut() {
        (l.1, l.2) = (g.score.away, g.score.home);
    }
    let mut dice = Dice(g.id.bytes().fold(0x9e37_79b9_7f4a_7c15, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)));
    let mut out = vec![];
    let mut say = |t: f32, a: f64, h: f64| {
        let order = f64::from(t) / 1000.0 - 1.0 + out.len() as f64 * 1e-6;
        out.push(Reading { label: tell(t, g.league), away: a, home: h, order, plays: 1 });
    };
    for w in stops.windows(2) {
        let ((t0, mut a, mut h), (t1, a1, h1)) = (w[0], w[1]);
        let mut away = split(g.league, a1 - a, &mut dice);
        let mut home = split(g.league, h1 - h, &mut dice);
        let n = away.len() + home.len();
        let mut hot = dice.roll() < 0.5;
        say(t0, a, h);
        for i in 0..n {
            // One Team's turn tends to go on for a while: that's what makes a line's hills.
            if dice.roll() < 0.42 {
                hot = !hot;
            }
            if (hot && !away.is_empty()) || home.is_empty() {
                a += away.pop().unwrap_or(0.0);
            } else {
                h += home.pop().unwrap_or(0.0);
            }
            say(t0 + (t1 - t0) * (i as f32 + 0.4 + 0.5 * dice.roll() as f32) / n as f32, a, h);
        }
    }
    // Quiet Plays in between.
    let scored = out.clone();
    let mut t = 0.0;
    while t < end {
        let last = scored.iter().rev().find(|r| moment(&r.label, g.league).is_some_and(|x| x <= t));
        let (a, h) = last.map_or((0.0, 0.0), |r| (r.away, r.home));
        out.push(Reading { label: tell(t, g.league), away: a, home: h, order: f64::from(t) / 1000.0 - 1.0, plays: 1 });
        t += 0.5;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::line::series::{Series, readings};

    #[test]
    fn every_demo_game_has_a_whole_line() {
        for past in [false, true] {
            for mut g in crate::demo::games() {
                let known = crate::demo::entities::game(&g.id).map(|d| readings(d.items.iter())).unwrap_or_default();
                if past {
                    g.status = "final".into();
                    g.situation = None;
                }
                let all = history(&g, &known);
                let s = Series::new(&g, &all).unwrap_or_else(|| panic!("{}", g.id));
                assert_eq!(s.from(), 0.0, "{}", g.id);
                assert!(s.gaps().is_empty(), "{}: {:?}", g.id, s.gaps());
                assert_eq!(s.score(s.now), (g.score.away, g.score.home));
                let both: Vec<Reading> = all.into_iter().chain(known).collect();
                let s = Series::new(&g, &both).unwrap();
                assert!(s.gaps().is_empty() && s.from() == 0.0, "{}: with its Plays", g.id);
            }
        }
    }
}
