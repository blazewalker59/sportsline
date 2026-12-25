//! Named states of the demo's Lineups, for screenshots and tests (`--scene`, with
//! `SPORTSLINE_OPEN=lineup:ID`). Nothing here sends anything.

use super::board::{demo, look_only};
use super::{Board, Change, Pick, Sent, Stage, Tab};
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

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("roster", |s| {
        put(s, NBA, |_| {});
        put(s, NFL, |_| {});
    }),
    ("roster-picked", |s| {
        put(s, NFL, |t| t.pick = Some(Pick::Man(WADDLE)));
        put(s, NBA, |t| t.pick = Some(Pick::Man(GILGEOUS)));
    }),
    ("roster-saving", |s| {
        put(s, NFL, |t| sent(t, WADDLE, ST_BROWN, Stage::Saving));
        put(s, NBA, |t| sent(t, GILGEOUS, MAXEY, Stage::Saving));
    }),
    ("roster-checking", |s| {
        put(s, NFL, |t| sent(t, WADDLE, ST_BROWN, Stage::Checking));
        put(s, NBA, |t| sent(t, GILGEOUS, MAXEY, Stage::Checking));
    }),
    ("roster-refused", |s| {
        put(s, NFL, |t| t.refused = Some((WADDLE, "ESPN: That slot is full.".into())));
        put(s, NBA, |t| t.refused = Some((GILGEOUS, "ESPN: That slot is full.".into())));
    }),
    // Someone off IR once Games have started: tomorrow, with them picked up, then waiting.
    ("roster-tomorrow", |s| put(s, NBA, |t| tomorrow(t, |t| (t.pick, t.taken) = (Some(Pick::Man(BANCHERO)), true)))),
    ("roster-waits", |s| {
        put(s, NBA, |t| {
            tomorrow(t, |t| {
                t.waits = t.board().and_then(|b| b.change(&Pick::Man(BANCHERO), &Pick::Empty(FORWARD)));
                t.taken = true;
            });
        });
    }),
    // Tipped off with them picked up: they're back, and locked.
    ("roster-tipped", |s| {
        put(s, NBA, |t| {
            if let Some(Load::Ready(b)) = t.boards.get_mut(&t.period) {
                lock(b, GILGEOUS);
            }
        });
    }),
    ("roster-look-only", |s| {
        if let Load::Ready(f) = &mut s.fantasy {
            f.leagues.iter_mut().for_each(|l| l.provider = "sleeper".into());
        }
        for l in s.fantasy.ready().map(|f| f.leagues.clone()).unwrap_or_default() {
            if let Some(b) = look_only(&l) {
                put(s, &l.id, |t| t.boards = [(b.period.id, Load::Ready(b))].into());
            }
        }
    }),
];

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

fn sent(t: &mut Tab, who: i64, other: i64, stage: Stage) {
    t.sent = change(t, who, other).map(|change| Sent { change, period: t.period, stage });
}

fn lock(b: &mut Board, who: i64) {
    for m in b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == who) {
        m.lock.locked = true;
        m.moves.clear();
    }
}
