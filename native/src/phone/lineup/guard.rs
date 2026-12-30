//! Lineup guard (docs/adr/0019) on the phone: the Starters who are out with a Game still to come, who
//! takes each one's place, and by when. The server says so on the Fantasy tab and in the Alert; Quick
//! lineup works it out again from the roster it has just read, by the same rules (fantasy/guard.ts).

use std::collections::HashMap;

use rune::{El, Tx, col, row, text};

use super::super::nav::{Page, open, small_key};
use super::super::{fantasy, league};
use super::board::{Board, Kind, Man, Step};
use super::record::{MINUTE, now};
use super::{NOW, again, on_screen, quick, shown, tab};
use crate::api::accounts::FantasyLeague;
use crate::app::State;
use crate::live::Conn;
use crate::ui::matchup::lineup_avatar;
use crate::ui::signal::*;
use crate::ui::theme::*;

pub const HOUR: i64 = 60 * MINUTE;
/// Someone is worth saying this long before they lock.
const SHOWN_FOR: i64 = 24 * HOUR;

#[derive(Clone, Debug, PartialEq)]
pub struct Hurt {
    pub man: i64,
    pub slot_id: i64,
    /// Someone on the bench comes in for them, at the end of the chain that starts there.
    pub covered: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Guard {
    /// Epoch milliseconds: when it's too late.
    pub locks_at: i64,
    pub out: Vec<Hurt>,
}

fn millis(at: &str) -> Option<i64> {
    crate::ui::format::parse_instant(at).map(|x| x.timestamp_millis())
}

/// Who takes each Starter's place, by a set of moves: arrivals by leavers.
pub fn takers(b: &Board, steps: &[Step]) -> HashMap<i64, i64> {
    let row = |man: i64| b.rows.iter().find(|r| r.player.as_ref().is_some_and(|m| m.id() == man));
    let mut by = HashMap::new();
    for slot in b.slots.iter().filter(|s| s.kind == Kind::Starter) {
        let mut leaving: Vec<&Man> =
            steps.iter().filter_map(|s| row(s.man)).filter(|r| r.slot_id == slot.slot_id).filter_map(|r| r.player.as_ref()).collect();
        // Whoever's out is replaced from the bench first.
        leaving.sort_by_key(|m| !m.out());
        let coming = steps.iter().filter(|s| s.to == slot.slot_id);
        by.extend(leaving.into_iter().zip(coming).map(|(m, s)| (m.id(), s.man)));
    }
    by
}

/// None when every Starter who can still be moved will play, or there's nothing to be done about it.
pub fn guard(b: &Board, steps: &[Step], t: i64) -> Option<Guard> {
    if b.period.id != b.periods.current.id || !b.editable {
        return None;
    }
    let lock = |m: &Man| m.lock.at.as_deref().and_then(millis);
    let begun = |m: &Man| m.games.iter().flatten().any(|g| !g.tbd && g.starts_at <= t);
    let by = takers(b, steps);
    let bench: Vec<i64> = b.of(Kind::Bench).iter().filter_map(|r| r.player.as_ref()).map(Man::id).collect();
    let covered = |man: i64| {
        let mut taker = by.get(&man);
        for _ in 0..40 {
            match taker {
                Some(m) if !bench.contains(m) => taker = by.get(m),
                _ => break,
            }
        }
        taker.is_some()
    };
    // Every move is one change: it's gone with the first of them to lock.
    let moved = steps.iter().filter_map(|s| lock(b.man(s.man)?)).min();
    // By the day, an add counts only until the day's first Game.
    let until = b.adds.as_ref().and_then(|a| a.until.as_deref()).and_then(millis);
    let can_add = b.adds.as_ref().is_some_and(|a| a.open) && until.is_none_or(|u| u > t);
    let hurt = |r: &&super::Row| {
        let m = r.player.as_ref().filter(|m| m.out() && !m.locked() && !begun(m))?;
        m.games.as_ref().filter(|g| !g.is_empty())?;
        let at = lock(m).filter(|at| *at > t)?;
        let covered = covered(m.id());
        let at = match covered {
            true => moved.map_or(at, |x| x.min(at)),
            false if can_add => until.map_or(at, |x| x.min(at)),
            false => return None,
        };
        Some((at, Hurt { man: m.id(), slot_id: r.slot_id, covered }))
    };
    let all: Vec<(i64, Hurt)> = b.of(Kind::Starter).iter().filter_map(hurt).collect();
    // A set Lineup comes first: what's still open can wait for it.
    let fixed = all.iter().any(|(_, h)| h.covered);
    let locks_at = all.iter().filter(|(_, h)| h.covered == fixed).map(|(at, _)| *at).min()?;
    (locks_at > t && locks_at - t <= SHOWN_FOR).then(|| Guard { locks_at, out: all.into_iter().map(|(_, h)| h).collect() })
}

/// Why each of the bench can't take this place.
pub fn bench_whys(b: &Board, slot: i64, t: i64) -> Vec<(Man, String)> {
    let why = |m: &Man| {
        if m.out() {
            "Out".to_string()
        } else if m.off() {
            "No game".to_string()
        } else if m.locked() || m.games.iter().flatten().any(|g| !g.tbd && g.starts_at <= t) {
            "Locked".to_string()
        } else {
            format!("Not {}", b.slot_name(slot))
        }
    };
    b.of(Kind::Bench).into_iter().filter_map(|r| r.player.as_ref()).map(|m| (m.clone(), why(m))).collect()
}

/// "Find an SG", "Find a C".
pub fn find_a(slot: &str) -> String {
    let an = slot.starts_with(['A', 'E', 'F', 'H', 'I', 'L', 'M', 'N', 'O', 'R', 'S', 'X']) && !slot.starts_with("FLEX") && slot != "LF";
    format!("Find {} {slot}", if an { "an" } else { "a" })
}

/// "41 min", "1 hr 5 min": how long is left.
pub fn left(ms: i64) -> String {
    let m = minutes(ms);
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

/// Minutes left, the one that's running counted.
pub fn minutes(ms: i64) -> i64 {
    ((ms + MINUTE - 1) / MINUTE).max(1)
}

/// "7:30 PM", where the phone is.
pub fn clock(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .map_or_else(String::new, |t| t.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
}

/// The last name, as an Alert has it (liveCard/legs.ts).
pub fn surname(name: &str) -> String {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    let suffix = |w: &str| matches!(w.trim_end_matches('.').to_uppercase().as_str(), "JR" | "SR" | "II" | "III" | "IV" | "V");
    while words.len() > 1 && suffix(words[words.len() - 1]) {
        words.pop();
    }
    let part = |w: &str| {
        let w = w.trim_end_matches('.').to_lowercase();
        ["st", "van", "von", "de", "del", "della", "der", "den", "da", "di", "la", "le", "el"].contains(&w.as_str())
    };
    let mut from = words.len().saturating_sub(1);
    while from > 1 && part(words[from - 1]) {
        from -= 1;
    }
    words[from.min(words.len())..].join(" ")
}

// ---------------------------------------------------------------- Opening it

/// What an Alert or the card asked for: this league's Quick lineup, once its roster is read.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    league: String,
    /// The period it was about: any other's is only shown.
    period: Option<i64>,
}

/// To a league's ROSTER, read again there, and Quick lineup over it if it can be set.
pub fn go(s: &mut State, id: &str, period: Option<i64>, tx: &mut Tx) {
    if s.phone.lineups.quick.as_ref().is_some_and(|q| q.running()) {
        return; // it's setting one: that comes first
    }
    s.phone.lineups.quick = None;
    if *s.phone.nav.top() != Page::League(id.into()) {
        open(s, Page::League(id.into()), tx);
    }
    league::change(s, id, |l| l.tab = league::Tab::Roster);
    if let Some(t) = tab(s, id) {
        t.put_back();
        t.period = t.current().unwrap_or(NOW);
    }
    again(s, id);
    s.phone.lineups.wish = Some(Wish { league: id.into(), period });
    tx.animated();
}

/// Once it's read. Off, locked, settled since, or another day's: the roster is what there is to see.
pub fn grant(s: &mut State) -> bool {
    let Some(w) = s.phone.lineups.wish.clone() else { return false };
    let id = w.league.as_str();
    if on_screen(s, id) {
        let Some(l) = fantasy::find(s, id) else { return false };
        let offered = quick::offered(l);
        let Some(t) = tab(s, id) else { return false };
        if offered && !t.absent && !t.read.contains_key(&t.period) {
            return false;
        }
        let now = |b: &Board| b.period.id == b.periods.current.id && w.period.is_none_or(|p| p == b.period.id);
        if offered && shown(s, id).is_some_and(|b| b.editable && now(&b)) {
            quick::open(s, id);
            if let Some(q) = &mut s.phone.lineups.quick {
                q.guarded = true;
            }
        }
    }
    s.phone.lineups.wish = None;
    true
}

/// It's been seen to, or there's nothing to see to: its Alert goes.
pub fn clear(s: &State, id: &str) {
    if !s.is_demo() {
        rune_notify::remove(&[&format!("lineup-{id}")]);
    }
}

/// The leagues have just been read.
pub fn was_read(s: &State) {
    let all = s.fantasy.ready().into_iter().flat_map(|f| &f.leagues);
    all.filter(|l| l.guard.is_none()).for_each(|l| clear(s, &l.id));
}

// ---------------------------------------------------------------- On the Fantasy tab

fn guarded(s: &State) -> Vec<(&FantasyLeague, &crate::api::accounts::LineupGuard, i64)> {
    // What was so when the phone was last connected may not be now.
    let stale = matches!(s.conn, Conn::Offline(_));
    let all = s.fantasy.ready().into_iter().flat_map(|f| &f.leagues).filter(|l| l.enabled && !stale);
    all.filter_map(|l| {
        let g = l.guard.as_ref().filter(|g| !g.out.is_empty())?;
        Some((l, g, millis(&g.locks_at)?))
    })
    .collect()
}

/// The minutes the cards show; whether any changed.
pub fn tick(s: &mut State, t: i64, tx: &mut Tx) -> bool {
    if *s.phone.nav.top() != Page::Home || s.scope != "fantasy" {
        return false;
    }
    let left: Vec<i64> = guarded(s).iter().map(|(.., at)| at - t).filter(|l| *l > 0).collect();
    if let Some(l) = left.iter().map(|l| if *l > HOUR { l - HOUR } else { l % MINUTE }).min() {
        super::wake(tx, t + if l == 0 { MINUTE } else { l }, t);
    }
    let shown = left.iter().map(|l| minutes(*l).min(61)).collect();
    std::mem::replace(&mut s.phone.lineups.cards, shown) != s.phone.lineups.cards
}

/// Under the Matchups: each league with a Starter who's out, whether or not its Alert came.
pub fn cards(s: &State, k: Sig) -> Option<El> {
    let t = now();
    let several = s.fantasy.ready()?.leagues.iter().filter(|l| l.enabled).count() > 1;
    let one = |(l, g, at): (&FantasyLeague, &crate::api::accounts::LineupGuard, i64)| {
        let first = &g.out[0];
        let who = if g.out.len() > 1 { format!("{} starters", g.out.len()) } else { first.name.clone() };
        let when = if at - t < HOUR { format!("Locks in {}", left(at - t)) } else { format!("Locks {}", clock(at)) };
        let under = if several { format!("{} · {when}", l.name) } else { when };
        let face = l.matchup.as_ref().and_then(|m| m.mine.lineup.iter().find(|p| p.espn_id == Some(first.espn_id)));
        let name = row()
            .w_full()
            .min_w(0.0)
            .gap(5.0)
            .flex_wrap()
            .child(wrapping(who.clone()).font(TEXT_SM_SEMI).color(k.fg).shrink().min_w(0.0))
            .child(text("Out").font(TEXT_SM_SEMI).color(k.negative));
        let words = col()
            .role("group")
            .label(format!("{who}, Out. {under}"))
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(name)
            .child(wrapping(under.clone()).font(TEXT_XS).color(k.muted));
        let (id, period) = (l.id.clone(), g.period);
        let key = small_key("guard-open", if quick::offered(l) { "Quick lineup" } else { "Roster" }, k)
            .key(format!("guard-open-{}", l.id))
            .shrink_by(0.0)
            .on_press(move |s: &mut State, tx: &mut Tx| go(s, &id, Some(period), tx));
        // The last hour, going.
        let going = (at - t < HOUR).then(|| row().w_full().px(12.0).pb(10.0).child(slim_bar((at - t) as f64 / HOUR as f64, None, 4.0, k)));
        panel(k)
            .key(format!("guard-{}", l.id))
            .role("listitem")
            .border(1.0, k.fg)
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(10.0)
                    .px(12.0)
                    .py(8.0)
                    .center_y()
                    .children(face.map(|p| lineup_avatar(&l.sport, p, 36.0, k)))
                    .child(words)
                    .child(key),
            )
            .children(going)
    };
    let all: Vec<El> = guarded(s).into_iter().filter(|(.., at)| *at > t).map(one).collect();
    (!all.is_empty()).then(|| col().key("guards").role("list").label("Out").w_full().min_w(0.0).gap(8.0).mt(4.0).children(all))
}

#[cfg(test)]
mod tests {
    use super::super::best::best;
    use super::super::scenes::hurt;
    use super::*;

    fn look(b: &Board) -> Option<(Vec<(i64, bool)>, i64)> {
        let t = now();
        let g = guard(b, &best(b, &HashMap::new(), t).unwrap(), t)?;
        Some((g.out.iter().map(|h| (h.man, h.covered)).collect(), minutes(g.locks_at - t)))
    }

    const BOOKER: i64 = 3136193;
    const TOWNS: i64 = 3136195;
    const MCDANIELS: i64 = 4431680;

    #[test]
    fn it_says_who_is_out_and_by_when() {
        // Booker's own Game is at 71: Maxey, who comes in for him, locks at 41.
        assert_eq!(look(&hurt('o')), Some((vec![(BOOKER, true)], 41)));
        assert_eq!(look(&hurt('s')), Some((vec![(BOOKER, true), (MCDANIELS, false), (TOWNS, true)], 41)));
        assert_eq!(look(&hurt('n')), Some((vec![(BOOKER, false)], 41)));
        let b = hurt('n');
        let whys: Vec<String> = bench_whys(&b, 1, now()).into_iter().map(|(_, w)| w).collect();
        assert_eq!(whys, ["No game", "Not SG", "Not SG"]);
    }

    #[test]
    fn it_is_quiet_when_nothing_can_be_done() {
        let with = |kind, f: &dyn Fn(&mut Board)| {
            let mut b = hurt(kind);
            f(&mut b);
            look(&b)
        };
        let booker = |b: &mut Board, f: &dyn Fn(&mut Man)| {
            b.rows.iter_mut().filter_map(|r| r.player.as_mut()).filter(|m| m.id() == BOOKER).for_each(f);
        };
        assert_eq!(with('o', &|b| booker(b, &|m| m.p.injury = Some("DOUBTFUL".into()))), None);
        assert_eq!(with('o', &|b| booker(b, &|m| m.lock.locked = true)), None);
        assert_eq!(with('o', &|b| booker(b, &|m| m.games = Some(vec![]))), None);
        assert_eq!(with('o', &|b| b.editable = false), None);
        assert_eq!(with('o', &|b| b.period.id += 1), None);
        assert_eq!(with('n', &|b| b.adds = None), None, "no one can be added either");
        assert!(with('o', &|b| booker(b, &|m| m.p.injury = Some("FIFTEEN_DAY_DL".into()))).is_some());
    }

    #[test]
    fn it_has_its_words() {
        assert_eq!(
            ["SG", "C", "F", "FLEX", "UTIL", "QB", "RB"].map(find_a).join(" "),
            "Find an SG Find a C Find an F Find a FLEX Find a UTIL Find a QB Find an RB"
        );
        assert_eq!([1, 41 * MINUTE, HOUR, 65 * MINUTE].map(left), ["1 min", "41 min", "1 hr", "1 hr 5 min"]);
        let names = ["Devin Booker", "Amon-Ra St. Brown", "Kenneth Walker III", "Nene", "Shai Gilgeous-Alexander"];
        assert_eq!(names.map(surname), ["Booker", "St. Brown", "Walker", "Nene", "Gilgeous-Alexander"]);
    }
}
