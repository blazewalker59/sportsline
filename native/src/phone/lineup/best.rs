//! The best Lineup for one period, from the roster as it is (docs/design/iphone.md, "Quick lineup").
//! Pure. In this order: the most starting places with someone who plays; the fewest who are doubtful;
//! the most points, projected or else averaged; and the fewest moves. Without points (a category
//! league) whoever starts and plays stays, and the most rostered come in. No one is added, dropped, or
//! moved to or from IR, and no one who's locked or whose Game has begun is touched.

use std::collections::HashMap;

use super::board::{Board, Kind, Man, Step};

/// Each outweighs everything under it, over a whole Lineup.
const PLAYS: i64 = 1_000_000_000_000;
const NOT_DOUBTFUL: i64 = 10_000_000_000;
const STAYS: i64 = 100_000_000;
/// For each hundredth of a point.
const POINT: i64 = 100;
const MOVE: i64 = 1;
const NEVER: i64 = 1_000_000_000_000_000;

fn plays(m: &Man) -> bool {
    !m.out() && !m.off()
}

/// Who changes place, those coming in first; None when the schedule couldn't be read. `owned`: how many
/// leagues have each Player, in percent.
pub fn best(b: &Board, owned: &HashMap<i64, f64>, now: i64) -> Option<Vec<Step>> {
    b.with_a_game()?;
    let begun = |m: &Man| m.games.iter().flatten().any(|g| !g.tbd && g.starts_at <= now);
    let free = |m: &Man| !m.locked() && !begun(m);
    let rows = || b.rows.iter().filter(|r| r.kind != Kind::Ir);
    let men: Vec<(&Man, i64, Kind)> =
        rows().filter_map(|r| Some((r.player.as_ref()?, r.slot_id, r.kind))).filter(|(m, ..)| free(m)).collect();
    let places: Vec<i64> = rows().filter(|r| r.kind == Kind::Starter && r.player.as_ref().is_none_or(free)).map(|r| r.slot_id).collect();
    let bench = b.slots.iter().find(|s| s.kind == Kind::Bench)?.slot_id;
    if !b.editable || men.is_empty() {
        return Some(vec![]);
    }
    let (projected, averaged) = (men.iter().any(|(m, ..)| m.p.projected.is_some()), men.iter().any(|(m, ..)| m.average.is_some()));
    let points = |m: &Man| {
        let x = if projected {
            m.p.projected
        } else if averaged {
            m.average
        } else {
            owned.get(&m.id()).copied()
        };
        (x.unwrap_or(0.0).clamp(0.0, 1000.0) * 100.0).round() as i64 * POINT
    };
    let goes = |m: &Man, to: i64| m.moves.iter().any(|w| w.slot_id == to && w.lands_on.period == b.period.id);
    // A place on the bench for each of them, after the starting ones.
    let cost: Vec<Vec<i64>> = men
        .iter()
        .map(|(m, from, kind)| {
            let start = places.iter().map(|to| match (from == to, plays(m)) {
                (false, true) if !goes(m, *to) => NEVER,
                // No one who doesn't play is put in, or passed from place to place.
                (false, false) => NEVER,
                (true, false) => 0,
                (stays, true) => {
                    let sure = if m.p.injury.as_deref() == Some("DOUBTFUL") { 0 } else { NOT_DOUBTFUL };
                    let keep = if !projected && !averaged && *kind == Kind::Starter { STAYS } else { 0 };
                    (if stays { 0 } else { MOVE }) - PLAYS - sure - keep - points(m)
                }
            });
            let sit = match kind {
                Kind::Bench => 0,
                _ if goes(m, bench) => MOVE,
                _ => NEVER,
            };
            start.chain(std::iter::repeat_n(sit, men.len())).collect()
        })
        .collect();
    let to = |at: usize| places.get(at).copied().unwrap_or(bench);
    let mut steps: Vec<(u8, Step)> = assign(&cost)
        .into_iter()
        .zip(&men)
        .filter(|(at, (_, from, _))| to(*at) != *from)
        .map(|(at, (m, _, kind))| {
            let order = match (kind, at < places.len()) {
                (Kind::Bench, _) => 0,
                (_, true) => 1,
                _ => 2,
            };
            (order, Step { man: m.id(), to: to(at) })
        })
        .collect();
    steps.sort_by_key(|(order, _)| *order);
    Some(steps.into_iter().map(|(_, s)| s).collect())
}

/// The column for each row that costs the least in all (the Hungarian method). At least as many columns
/// as rows.
fn assign(cost: &[Vec<i64>]) -> Vec<usize> {
    let (n, m) = (cost.len(), cost[0].len());
    let (mut u, mut v) = (vec![0i64; n + 1], vec![0i64; m + 1]);
    // Which row each column has, both from 1; 0 is none.
    let mut has = vec![0usize; m + 1];
    for i in 1..=n {
        has[0] = i;
        let mut at = 0;
        let (mut least, mut from, mut used) = (vec![i64::MAX; m + 1], vec![0usize; m + 1], vec![false; m + 1]);
        while has[at] != 0 {
            used[at] = true;
            let (row, mut delta, mut next) = (has[at], i64::MAX, 0);
            for j in 1..=m {
                if used[j] {
                    continue;
                }
                let c = cost[row - 1][j - 1] - u[row] - v[j];
                if c < least[j] {
                    (least[j], from[j]) = (c, at);
                }
                if least[j] < delta {
                    (delta, next) = (least[j], j);
                }
            }
            for j in 0..=m {
                if used[j] {
                    u[has[j]] += delta;
                    v[j] -= delta;
                } else if j > 0 {
                    least[j] -= delta;
                }
            }
            at = next;
        }
        while at != 0 {
            has[at] = has[from[at]];
            at = from[at];
        }
    }
    let mut out = vec![0; n];
    (1..=m).filter(|j| has[*j] != 0).for_each(|j| out[has[j] - 1] = j - 1);
    out
}

#[cfg(test)]
mod tests {
    use super::super::board::{Game, Lock, Way, demo};
    use super::*;
    use crate::api::actions::LandsOn;

    const NBA: &str = "nba";

    fn none() -> HashMap<i64, f64> {
        HashMap::new()
    }

    fn man(b: &mut Board, id: i64) -> &mut Man {
        b.rows.iter_mut().filter_map(|r| r.player.as_mut()).find(|m| m.id() == id).unwrap()
    }

    /// The server names who can start by the same choice (src/lib/fantasy/best.ts): both are held to these.
    #[test]
    fn it_chooses_as_the_server_does() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../../tests/fixtures/lineup-best.json")).unwrap();
        assert!(cases.len() > 100);
        for (n, c) in cases.iter().enumerate() {
            let mut b = demo(NBA, 0);
            let lands = serde_json::json!({ "period": b.period.id, "date": null, "isNow": true });
            b.rows = c["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    let slot = r["slot"].as_i64().unwrap();
                    let s = b.slots.iter().find(|s| s.slot_id == slot);
                    let kind = s.map_or(if slot == 12 { Kind::Bench } else { Kind::Starter }, |s| s.kind);
                    let player = r["id"].as_i64().map(|id| {
                        let to = r["to"].as_array().unwrap().iter().filter(|_| r["locked"] != true);
                        let games: Vec<_> = r["games"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|g| serde_json::json!({ "startsAt": g["startsAt"], "tbd": g["tbd"], "home": true }))
                            .collect();
                        serde_json::from_value(serde_json::json!({
                            "espnId": id, "name": "P", "slot": "", "starter": true, "points": null, "projected": r["projected"],
                            "average": r["average"], "injury": r["injury"], "lock": { "locked": r["locked"] }, "games": games,
                            "moves": to.map(|t| serde_json::json!({ "slotId": t, "landsOn": lands })).collect::<Vec<_>>(),
                        }))
                        .unwrap()
                    });
                    super::super::board::Row { slot_id: slot, slot: String::new(), kind, player }
                })
                .collect();
            let owned = c["owned"].as_array().unwrap().iter().map(|x| (x[0].as_i64().unwrap(), x[1].as_f64().unwrap())).collect();
            let steps: Vec<Vec<i64>> = best(&b, &owned, c["now"].as_i64().unwrap()).unwrap().iter().map(|s| vec![s.man, s.to]).collect();
            let wanted: Vec<Vec<i64>> = serde_json::from_value(c["steps"].clone()).unwrap();
            assert_eq!(steps, wanted, "case {n}");
        }
    }

    fn slot(b: &Board, id: i64) -> i64 {
        b.rows.iter().find(|r| r.player.as_ref().is_some_and(|m| m.id() == id)).unwrap().slot_id
    }

    fn made(b: &Board, steps: Vec<Step>) -> Board {
        let mut b = b.clone();
        b.make(&super::super::Change { moves: steps });
        b
    }

    /// Everyone's kept, each in a place they can have, with no more in it than there's room for.
    fn sound(before: &Board, steps: &[Step]) {
        let after = made(before, steps.to_vec());
        let ids = |b: &Board| {
            let mut v: Vec<i64> = b.rows.iter().filter_map(|r| r.player.as_ref()).map(|m| m.id()).collect();
            v.sort();
            v
        };
        assert_eq!(ids(before), ids(&after));
        for s in steps {
            let m = before.man(s.man).unwrap();
            assert!(!m.locked() && m.moves.iter().any(|w| w.slot_id == s.to), "{}", m.p.name);
            assert_ne!(slot(before, s.man), s.to);
            assert_eq!(slot(&after, s.man), s.to);
        }
        let count = |b: &Board, slot: i64| b.rows.iter().filter(|r| r.slot_id == slot && r.player.is_some()).count();
        for s in &before.slots {
            assert!(count(&after, s.slot_id) <= s.count.max(count(before, s.slot_id)), "{}", s.slot);
        }
        assert_eq!(count(before, 13), count(&after, 13), "IR");
        assert!(after.playing() >= before.playing());
    }

    /// Booker is out at UTIL, F is empty, and Gilgeous-Alexander has a Game on the bench.
    #[test]
    fn who_plays_goes_in_for_who_doesnt_in_the_fewest_moves() {
        let b = demo(NBA, 0);
        let steps = best(&b, &none(), 0).unwrap();
        sound(&b, &steps);
        assert_eq!((steps.len(), &steps[0]), (2, &Step { man: 4278073, to: 11 }));
        assert_eq!((b.playing(), made(&b, steps.clone()).playing()), (7, 8));
        assert_eq!(best(&made(&b, steps), &none(), 0), Some(vec![]), "and then it's set");
    }

    /// Only a chain makes room: the one place he can have is taken by someone who can go elsewhere.
    #[test]
    fn a_chain_makes_room() {
        let mut b = demo(NBA, 0);
        // He can only be a guard; Maxey (G) can go to PG, SG or UTIL, where Booker is out.
        man(&mut b, 4278073).moves.retain(|w| w.slot_id == 5);
        let steps = best(&b, &none(), 0).unwrap();
        sound(&b, &steps);
        assert_eq!(steps[0], Step { man: 4278073, to: 5 });
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert_eq!(made(&b, steps).playing(), 8);
    }

    #[test]
    fn no_one_locked_begun_out_or_on_ir_is_moved() {
        let b = demo(NBA, 0);
        let sits = |f: &dyn Fn(&mut Man)| {
            let mut b = b.clone();
            f(man(&mut b, 4278073));
            assert_eq!(best(&b, &none(), 1), Some(vec![]));
        };
        sits(&|m| m.lock = Lock { locked: true, ..Lock::default() });
        sits(&|m| m.p.injury = Some("OUT".into()));
        sits(&|m| m.p.injury = Some("SUSPENSION".into()));
        sits(&|m| m.games = Some(vec![]));
        sits(&|m| m.games.as_mut().unwrap()[0].starts_at = 1);
        // Banchero, on IR, gets a Game: he still isn't activated.
        let mut ir = b.clone();
        man(&mut ir, 4433218).games = Some(vec![Game { starts_at: 9, opponent: None, home: true, tbd: false }]);
        assert!(best(&ir, &none(), 1).unwrap().iter().all(|s| s.man != 4433218));
        let mut read_only = b.clone();
        read_only.editable = false;
        assert_eq!(best(&read_only, &none(), 0), Some(vec![]));
        let mut unread = b;
        man(&mut unread, 4278073).games = None;
        assert_eq!(best(&unread, &none(), 0), None, "nothing's known of who plays");
    }

    /// Two could take the one place: by their average, or, in a category league, who most have.
    #[test]
    fn the_better_of_two_goes_in() {
        let mut b = demo(NBA, 0);
        // Booker's is the only place for either: F needs a forward, and no one can pass on theirs.
        man(&mut b, 4395651).games = Some(vec![Game { starts_at: 9, opponent: None, home: true, tbd: false }]);
        for r in b.rows.iter_mut().filter(|r| r.kind == Kind::Starter && r.slot_id != 11) {
            r.player.iter_mut().for_each(|m| m.lock.locked = true);
        }
        b.rows.retain(|r| r.slot_id != 6);
        for id in [4278073, 4395651] {
            man(&mut b, id).moves.retain(|w| w.slot_id == 11);
        }
        for id in [4871144, 4066457] {
            man(&mut b, id).average = Some(60.0);
        }
        assert_eq!(best(&b, &none(), 1).unwrap()[0].man, 4278073);
        man(&mut b, 4395651).average = Some(55.0);
        assert_eq!(best(&b, &none(), 1).unwrap()[0].man, 4395651);
        man(&mut b, 4395651).p.injury = Some("DOUBTFUL".into());
        assert_eq!(best(&b, &none(), 1).unwrap()[0].man, 4278073, "who's likely to play first");
        man(&mut b, 4395651).p.injury = None;
        // No points: whoever starts and plays stays, however few have them.
        b.rows.iter_mut().filter_map(|r| r.player.as_mut()).for_each(|m| (m.average, m.p.projected) = (None, None));
        let owned = HashMap::from([(4278073, 99.0), (4395651, 40.0), (4871144, 1.0), (4066457, 1.0)]);
        let steps = best(&b, &owned, 1).unwrap();
        assert_eq!(steps, [Step { man: 4278073, to: 11 }, Step { man: 3136193, to: 12 }]);
    }

    #[test]
    fn football_goes_by_whats_projected() {
        let b = demo("nfl", 0);
        let steps = best(&b, &none(), 0).unwrap();
        sound(&b, &steps);
        let after = made(&b, steps);
        // Smith-Njigba, 15.6, and Waddle, 13.8, over a bye and St. Brown, who is out.
        let names: Vec<&str> = after.of(Kind::Starter).iter().filter_map(|r| r.player.as_ref()).map(|m| m.p.name.as_str()).collect();
        assert!(names.contains(&"Jaxon Smith-Njigba") && names.contains(&"Jaylen Waddle"), "{names:?}");
        assert!(names.contains(&"CeeDee Lamb"), "locked, though he's out");
        assert!(after.totals().1 > b.totals().1);
    }

    /// Against every Lineup there is, on small rosters: none has more who play, or more points with as
    /// many, or as good in fewer moves.
    #[test]
    fn nothing_beats_it() {
        let mut x: u64 = 7;
        let mut roll = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for round in 0..400 {
            let mut b = demo(NBA, 0);
            let lands = LandsOn { period: b.period.id, date: None, is_now: true };
            b.rows.retain(|r| matches!(r.slot_id, 0 | 1 | 2 | 12) && r.player.is_some());
            b.rows.push(super::super::Row { slot_id: 6, slot: "F".into(), kind: Kind::Starter, player: None });
            for r in &mut b.rows {
                let Some(m) = &mut r.player else { continue };
                m.lock.locked = roll(6) == 0;
                m.p.injury = (roll(5) == 0).then(|| "OUT".into());
                m.games = Some(if roll(3) == 0 { vec![] } else { vec![Game { starts_at: 9, opponent: None, home: true, tbd: false }] });
                m.average = Some(roll(4) as f64 * 10.0);
                m.moves = [0, 1, 2, 6, 12]
                    .into_iter()
                    .filter(|to| *to != r.slot_id && (*to == 12 || roll(2) == 0))
                    .map(|slot_id| Way { slot_id, lands_on: lands.clone() })
                    .collect();
            }
            let worth = |at: &[i64]| {
                let men: Vec<(&Man, i64)> = b.rows.iter().filter_map(|r| Some((r.player.as_ref()?, r.slot_id))).collect();
                let on = || men.iter().zip(at).filter(|((m, _), to)| **to != 12 && plays(m));
                let points: f64 = on().map(|((m, _), _)| m.average.unwrap()).sum();
                let moves = men.iter().zip(at).filter(|((_, from), to)| from != *to).count() as i64;
                (on().count(), points as i64, -moves)
            };
            let men: Vec<(&Man, i64)> = b.rows.iter().filter_map(|r| Some((r.player.as_ref()?, r.slot_id))).collect();
            let mut all: Vec<Vec<i64>> = vec![vec![]];
            for (m, from) in &men {
                let mut next = vec![];
                for at in &all {
                    for to in [0, 1, 2, 6, 12] {
                        let ok = to == *from || (!m.locked() && m.moves.iter().any(|w| w.slot_id == to));
                        if ok && (to == 12 || !at.contains(&to)) {
                            next.push(at.iter().copied().chain([to]).collect());
                        }
                    }
                }
                all = next;
            }
            let steps = best(&b, &none(), 1).unwrap();
            sound(&b, &steps);
            let ours: Vec<i64> = men.iter().map(|(m, from)| steps.iter().find(|s| s.man == m.id()).map_or(*from, |s| s.to)).collect();
            assert_eq!(worth(&ours), all.iter().map(|a| worth(a)).max().unwrap(), "round {round}");
        }
    }
}
