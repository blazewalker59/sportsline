//! Named states of the demo's Lineups, for screenshots and tests (`--scene`, with
//! `SPORTSLINE_OPEN=lineup:ID`). Nothing here sends anything.

use super::board::demo;
use super::quick::Went;
use super::record::{Kept, MINUTE, now};
use super::{Board, Change, Held, Pick, Stage, Tab, quick};
use crate::app::{Load, State};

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
