//! Named states of the demo's Lineups, for screenshots and tests (`--scene`, with
//! `SPORTSLINE_OPEN=lineup:ID`). Nothing here sends anything.

use super::board::demo;
use super::quick::Went;
use super::record::{Kept, MINUTE, now};
use super::{Board, Change, Held, Man, Pick, Row, Stage, Tab, quick};
use crate::app::{Load, State};
use serde_json::json;

const NFL: &str = "fl_espn_nfl";
const NBA: &str = "fl_espn_nba_points";

const BANCHERO: i64 = 4433218;
/// The slot no one's in.
const FORWARD: i64 = 6;
const WADDLE: i64 = 4372016;
const ST_BROWN: i64 = 4374302;
const MAXEY: i64 = 4431678;
const GILGEOUS: i64 = 4278073;

#[allow(clippy::type_complexity)] // as Rune takes them
pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("roster", |s| {
        put(s, NBA, |_| {});
        put(s, NFL, |_| {});
    }),
    ("roster-picked", |s| {
        put(s, NFL, |t| t.pick = Some(Pick::Man(WADDLE)));
        put(s, NBA, |t| t.pick = Some(Pick::Man(GILGEOUS)));
        bring(s, GILGEOUS);
    }),
    ("roster-saving", |s| {
        put(s, NFL, |_| {});
        put(s, NBA, |_| {});
        sent(s, NFL, WADDLE, ST_BROWN, Stage::Saving);
        sent(s, NBA, GILGEOUS, MAXEY, Stage::Saving);
        bring(s, GILGEOUS);
    }),
    ("roster-checking", |s| {
        put(s, NFL, |_| {});
        put(s, NBA, |_| {});
        sent(s, NFL, WADDLE, ST_BROWN, Stage::Checking);
        sent(s, NBA, GILGEOUS, MAXEY, Stage::Checking);
        bring(s, GILGEOUS);
    }),
    ("roster-refused", |s| {
        put(s, NFL, |t| t.refused = Some((WADDLE, "That slot is full.".into())));
        put(s, NBA, |t| t.refused = Some((GILGEOUS, "That slot is full.".into())));
        bring(s, GILGEOUS);
    }),
    // Quick lineup: the day, what's left of the Matchup, and how that came out when a day was refused.
    ("roster-quick", |s| {
        put(s, NBA, |_| {});
        quick::open(s, NBA);
    }),
    ("roster-quick-nfl", |s| {
        put(s, NFL, |_| {});
        quick::open(s, NFL);
    }),
    ("roster-quick-week", |s| {
        put(s, NBA, |_| {});
        quick::open(s, NBA);
        quick::span(s, true);
    }),
    ("roster-quick-part", |s| {
        put(s, NBA, |_| {});
        quick::open(s, NBA);
        quick::span(s, true);
        if let Some(q) = &mut s.phone.lineups.quick {
            let went = [Went::Set, Went::Not("That slot is full.".into()), Went::Set];
            q.went = q.days().into_iter().zip(went).collect();
        }
    }),
    // Lineup guard, as an Alert opens it: one out; several; no one to take the place; and set.
    ("guard", |s| guarded(s, 'o')),
    ("guard-several", |s| guarded(s, 's')),
    ("guard-none", |s| guarded(s, 'n')),
    ("guard-set", |s| {
        guarded(s, 'o');
        if let Some(q) = &mut s.phone.lineups.quick {
            q.went = [(q.day, Went::Set)].into();
        }
    }),
    // And on the Fantasy tab.
    ("guard-card", |s| card(s)),
    // Someone off IR once Games have started: tomorrow, with them picked up, then waiting.
    ("roster-tomorrow", |s| {
        put(s, NBA, |t| tomorrow(t, |t| (t.pick, t.taken) = (Some(Pick::Man(BANCHERO)), true)));
        super::reveal(s, NBA);
    }),
    ("roster-waits", |s| {
        put(s, NBA, |t| {
            tomorrow(t, |t| {
                t.waits = t.board().and_then(|b| b.change(&Pick::Man(BANCHERO), &Pick::Empty(FORWARD)));
                t.taken = true;
            });
        });
        super::reveal(s, NBA);
    }),
    // It was sent for today, and the day's first Game had started.
    ("roster-day-changed", |s| {
        put(s, NBA, |t| {
            tomorrow(t, |t| {
                t.waits = t.board().and_then(|b| b.change(&Pick::Man(BANCHERO), &Pick::Empty(FORWARD)));
                t.taken = true;
                t.moved = t.board().and_then(|b| b.lands(t.waits.as_ref()?)).cloned();
            });
        });
        super::reveal(s, NBA);
    }),
    // Tipped off with them picked up: they're back, and locked.
    ("roster-tipped", |s| {
        put(s, NBA, |t| {
            if let Some(Load::Ready(b)) = t.boards.get_mut(&t.period) {
                lock(b, GILGEOUS);
            }
        });
        bring(s, GILGEOUS);
    }),
    ("roster-off", |s| {
        put(s, NFL, |_| {});
        put(s, NBA, |_| {});
        for id in [NFL, NBA] {
            s.moves.insert(id.into(), Load::Locked(crate::api::actions::Scope::Roster));
            s.phone.moves.just_read(id);
        }
    }),
    ("roster-look-only", |s| {
        put(s, NFL, |t| t.absent = true);
        put(s, NBA, |t| t.absent = true);
    }),
    ("roster-error", |s| {
        put(s, NFL, failed);
        put(s, NBA, failed);
    }),
];

/// The demo's Lineup with someone out, 41 minutes before the first of them locks.
pub fn hurt(kind: char) -> Board {
    let mut b = demo(NBA, 0);
    let t = now();
    let man = |id: i64, name: &str, game: &str, to: &[i64], avg: f64, mins: i64, out: bool| {
        let (team, other) = game.split_once(' ').unwrap_or((game, ""));
        let (home, opponent) = (!other.starts_with('@'), other.trim_start_matches('@'));
        let at = t + mins * MINUTE - 1_000;
        let games = if other.is_empty() { json!([]) } else { json!([{ "startsAt": at, "opponent": opponent, "home": home }]) };
        let lands = json!({ "period": b.period.id, "date": b.period.date.map(|d| d.to_string()), "isNow": true });
        let at = chrono::DateTime::from_timestamp_millis(at).map(|x| x.to_rfc3339());
        serde_json::from_value::<Man>(json!({
            "espnId": id, "name": name, "slot": "", "starter": true, "points": null, "projected": null, "average": avg,
            "injury": if out { Some("OUT") } else { None }, "teamAbbrev": team, "lock": { "locked": false, "reason": null, "at": at },
            "games": games, "moves": to.iter().map(|to| json!({ "slotId": to, "landsOn": lands })).collect::<Vec<_>>(),
        }))
        .expect("a Player")
    };
    let several = kind == 's';
    let mut places = vec![
        (0, man(3934672, "Jalen Brunson", "NYK BOS", &[12], 42.1, 41, false)),
        (1, man(3136193, "Devin Booker", "PHX @CHI", &[12], 40.2, 71, true)),
        (5, man(3078576, "Derrick White", "BOS @NYK", &[12], 34.1, 41, false)),
        (2, man(4566434, "Franz Wagner", "ORL MIA", &[12], 36.4, 71, false)),
        (3, man(4432158, "Evan Mobley", "CLE @PHI", &[4, 12], 38.7, 41, false)),
        (6, man(4431680, "Jaden McDaniels", "MIN @DEN", &[12], 28.4, 131, several)),
        (4, man(3136195, "Karl-Anthony Towns", "NYK BOS", &[12], 44.9, 41, several)),
        (11, man(4871144, "Alperen Sengun", "HOU LAL", &[12], 41.0, 131, false)),
        (11, man(4278073, "Shai Gilgeous-Alexander", "OKC SA", &[12], 52.6, 71, false)),
        (11, man(4395651, "Coby White", "CHI PHX", &[12], 37.9, 71, false)),
    ];
    match kind {
        'n' => places.extend([
            (12, man(4066457, "Austin Reaves", "LAL", &[1], 33.5, 0, false)),
            (12, man(4433134, "Scottie Barnes", "TOR @MIA", &[3], 36.0, 41, false)),
            (12, man(3133628, "Myles Turner", "MIL IND", &[4], 28.0, 41, false)),
        ]),
        _ => places.push((12, man(MAXEY, "Tyrese Maxey", "PHI CLE", &[1], 43.3, 41, false))),
    }
    if several {
        places.push((12, man(4433134, "Scottie Barnes", "TOR @MIA", &[3], 36.0, 71, false)));
    }
    b.rows = places
        .into_iter()
        .map(|(slot_id, m)| {
            let s = b.slots.iter().find(|s| s.slot_id == slot_id).expect("a slot");
            Row { slot_id, slot: s.slot.clone(), kind: s.kind, player: Some(m) }
        })
        .collect();
    let first = if kind == 'n' { 41 } else { 600 };
    b.adds = Some(super::board::Adds {
        open: true,
        until: chrono::DateTime::from_timestamp_millis(t + first * MINUTE - 1_000).map(|x| x.to_rfc3339()),
    });
    b
}

fn guarded(s: &mut State, kind: char) {
    put(s, NBA, |t| {
        let b = hurt(kind);
        t.boards = [(b.period.id, Load::Ready(b))].into();
    });
    quick::open(s, NBA);
    if let Some(q) = &mut s.phone.lineups.quick {
        q.guarded = true;
    }
}

/// The league's guard, as the server gives it.
pub fn card(s: &mut State) {
    s.select_scope("fantasy");
    s.setup = None;
    if s.fantasy.ready().is_none() {
        s.load_fantasy();
    }
    // Only this league: it's the one with a Lineup to set.
    let league = crate::api::fantasy_extras::demo::fixture_league(NBA);
    if let Load::Ready(all) = &mut s.fantasy {
        all.leagues = league.into_iter().collect();
    }
    put(s, NBA, |t| {
        let b = hurt('o');
        t.boards = [(b.period.id, Load::Ready(b))].into();
    });
    let at = chrono::DateTime::from_timestamp_millis(now() + 41 * MINUTE - 1_000).map(|x| x.to_rfc3339());
    let guard = json!({ "period": 66, "locksAt": at, "out": [{ "espnId": 3136193, "name": "Devin Booker" }] });
    if let Load::Ready(all) = &mut s.fantasy {
        all.leagues.iter_mut().filter(|l| l.id == NBA).for_each(|l| l.guard = serde_json::from_value(guard.clone()).ok());
    }
}

/// Scrolled to him, as whoever tapped him had.
fn bring(s: &mut State, man: i64) {
    s.phone.lineups.row = Some(format!("man-{man}"));
}

fn put(s: &mut State, id: &str, to: impl FnOnce(&mut Tab)) {
    let b = demo(id, 0);
    let mut t = Tab { period: b.period.id, ..Tab::default() };
    t.boards.insert(b.period.id, Load::Ready(b));
    to(&mut t);
    if let Some(id) = t.boards.keys().next().copied().filter(|_| t.boards.len() == 1) {
        t.period = id;
    }
    s.phone.lineups.leagues.insert(id.to_string(), t);
}

fn tomorrow(t: &mut Tab, to: impl FnOnce(&mut Tab)) {
    let b = demo(NBA, 1);
    t.period = b.period.id;
    t.boards.insert(b.period.id, Load::Ready(b));
    to(t);
}

fn change(t: &Tab, who: i64, other: i64) -> Option<Change> {
    t.board()?.change(&Pick::Man(who), &Pick::Man(other))
}

fn sent(s: &mut State, id: &str, who: i64, other: i64, stage: Stage) {
    s.phone.moves.viewer = Some("demo".into());
    let t = &s.phone.lineups.leagues[id];
    let (Some(c), Some(b)) = (change(t, who, other), t.board()) else { return };
    let kept = Kept {
        viewer: "demo".into(),
        league_id: id.into(),
        league: "League".into(),
        id: format!("change-{id}"),
        key: "key".into(),
        period: t.period,
        revision: "r1".into(),
        lands: b.lands(&c).cloned().expect("it lands"),
        moves: c.moves,
        who: b.man(who).map_or_else(String::new, |m| m.p.name.clone()),
        sent_at: now(),
        quick: false,
    };
    s.phone.lineups.held.push(Held::new(kept, stage));
}

fn failed(t: &mut Tab) {
    t.boards.insert(t.period, Load::Failed("No connection.".into()));
    t.read.insert(t.period, now() + MINUTE);
}

fn lock(b: &mut Board, who: i64) {
    for m in b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == who) {
        m.lock.locked = true;
        m.moves.clear();
    }
}
