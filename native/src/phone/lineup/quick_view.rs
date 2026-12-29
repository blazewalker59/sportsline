//! What Quick lineup looks like: the sheet that says who moves on which day, before and after it's sent.

use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, row, text};

use super::super::nav::{small_key, trouble, waiting};
use super::super::player::ruled;
use super::super::{Frame, TOUCH, league, wide_key};
use super::guard::{self, Guard, bench_whys, find_a, surname, takers};
use super::quick::{Plan, Quick, Went, close, confirm, moves, offered, open, retry, span, summary};
use super::record::now;
use super::{Board, Man, sent};
use crate::api::accounts::FantasyLeague;
use crate::app::State;
use crate::ui::matchup::{lineup_avatar, pts};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// "Quick lineup", over the roster it's for.
pub fn key(s: &State, l: &FantasyLeague, b: &Board, k: Sig) -> Option<El> {
    if !b.editable || !offered(l) {
        return None;
    }
    let id = l.id.clone();
    let busy = sent(s, &l.id).is_some();
    Some(
        small_key("roster-quick", "Quick lineup", k)
            .shrink_by(0.0)
            .opacity(if busy { 0.4 } else { 1.0 })
            .on_press(move |s: &mut State| open(s, &id)),
    )
}

pub fn sheet(s: &State, f: Frame) -> Option<El> {
    let q = s.phone.lineups.quick.as_ref()?;
    let k = f.k;
    let shut = el()
        .key("quick-close")
        .role("button")
        .label(if q.running() { "Stop" } else { "Close" })
        .focusable(true)
        .size(TOUCH, TOUCH)
        .mr(-10.0)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(close);
    let names = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text("Quick lineup").font(TITLE).color(k.fg))
        .child(wrapping(q.league.clone()).font(TEXT_SM).color(k.muted).max_lines(2));
    let head = row().w_full().min_w(0.0).items_start().child(names).child(shut);
    let before = !q.running() && !q.over();
    let guard = q.guard(now()).filter(|_| before);
    let alone = guard.as_ref().and_then(|g| alone(q, g));
    // Several to see to, or no one to see to it: only that.
    let only = q.guarded && guard.as_ref().is_some_and(|g| g.out.len() > 1 || alone.is_some());
    let which = spans(s, q, k).filter(|_| before && !only);
    let clock = guard.as_ref().map(|g| clock(g, k));

    let (body, foot, effect) = if let Some(why) = q.trouble().filter(|_| before) {
        (trouble("quick-error", "Couldn’t load your roster.", why, retry, k), None, None)
    } else if q.loading() {
        (waiting("your roster", &[150.0], k), None, None)
    } else {
        let go = wide_key("quick-set", "Set lineup", true, k).on_press(|s: &mut State, tx: &mut Tx| confirm(s, tx));
        let foot = if q.over() {
            Some(wide_key("quick-done", "Done", true, k).on_press(close))
        } else if q.running() {
            let name = if q.stopping() { "Stopping…" } else { "Stop" };
            Some(wide_key("quick-stop", name, false, k).opacity(if q.stopping() { 0.4 } else { 1.0 }).on_press(close))
        } else {
            let find = alone.as_ref().map(|slot| {
                let (id, slot) = (q.league_id.clone(), slot.clone());
                wide_key("quick-find", &find_a(&slot), true, k).on_press(move |s: &mut State, tx: &mut Tx| find(s, &id, &slot, tx))
            });
            q.changes().then_some(go).or(find)
        };
        (days(q, guard.as_ref(), k), foot, q.effect().filter(|_| before))
    };
    let said = q.over().then(|| {
        let (said, bad) = summary(q);
        wrapping(said).key("quick-over").role("status").font(TEXT_SM_SEMI).color(if bad { k.negative } else { k.fg })
    });
    let effect = effect.map(|t| wrapping(t).key("quick-effect").font(TEXT_SM_SEMI).color(k.fg));
    // The keys stay put; the days scroll over them.
    let taken = 118.0
        + if which.is_some() { 64.0 } else { 0.0 }
        + if clock.is_some() { 76.0 } else { 0.0 }
        + if foot.is_some() { 62.0 } else { 0.0 };
    let line = if effect.is_some() || said.is_some() { 32.0 } else { 0.0 };
    let room = (f.height - f.top - f.bottom - taken - line).max(80.0);
    let feed = col().key("quick-scroll").w_full().max_h(room).min_h(0.0).child(body).scroll(ScrollSpec::default());
    let all = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(head)
        .children(clock)
        .children(which)
        .child(feed)
        .children(effect)
        .children(said)
        .children(foot);
    Some(super::super::sheet("quick-sheet", "Quick lineup", f, all, close))
}

fn find(s: &mut State, id: &str, slot: &str, tx: &mut Tx) {
    close(s);
    league::find_for(s, id, slot, tx);
}

/// The place that's open, when that's all there is to it.
fn alone(q: &Quick, g: &Guard) -> Option<String> {
    let p = q.plan(q.day)?;
    match g.out.as_slice() {
        [h] if !h.covered && p.steps.as_ref().is_some_and(|s| s.is_empty()) => Some(p.board.slot_name(h.slot_id).to_string()),
        _ => None,
    }
}

/// When it locks, and how much of the last hour is left.
fn clock(g: &Guard, k: Sig) -> El {
    let ms = g.locks_at - now();
    let (at, left) = (guard::clock(g.locks_at), guard::left(ms));
    let share = (ms as f64 / guard::HOUR as f64).clamp(0.0, 1.0);
    let head = row()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .child(label(format!("Locks {at}"), k).shrink().min_w(0.0))
        .child(text(left.clone()).font(TextStyle::new(20.0, 700.0).features("\"tnum\"")).color(k.fg).shrink_by(0.0));
    well(col(), k)
        .key("quick-clock")
        .role("group")
        .label(format!("Locks {at}, {left} left"))
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(18.0)
        .child(head)
        .child(ink_meter(share, 30, k))
}

/// The day it was opened on, or what's left of the Matchup.
fn spans(s: &State, q: &Quick, k: Sig) -> Option<El> {
    if q.rest.is_empty() || q.rest == [q.day] {
        return None;
    }
    let b = s.phone.lineups.leagues.get(&q.league_id)?.boards.get(&q.day)?.ready()?;
    let day = b.periods.short(&b.period);
    let mut keys = row().w_full().role("tablist").label("Days").gap(2.0).padding(4.0);
    for (week, name) in [(false, day), (true, "Rest of matchup".to_string())] {
        let on = q.week == week;
        keys = keys.child(
            segment(row(), on, k)
                .key(if week { "quick-week" } else { "quick-day" })
                .role("tab")
                .label(name.clone())
                .focusable(true)
                .h(TOUCH)
                .w(0.0)
                .grow(1.0)
                .radius(10.0)
                .child(text(name).font(TEXT_SM_SEMI).color(if on { k.fg } else { k.muted }))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    span(s, week);
                    tx.haptic(rune::Haptic::Selection);
                }),
        );
    }
    Some(well(row().w_full().min_w(0.0), k).radius(13.0).child(keys))
}

fn days(q: &Quick, g: Option<&Guard>, k: Sig) -> El {
    let page = col().w_full().min_w(0.0).gap(14.0);
    let plans: Vec<(i64, &Plan)> = q.days().into_iter().filter_map(|d| Some((d, q.plan(d)?))).collect();
    let unread = plans.iter().any(|(_, p)| p.steps.is_none());
    if let Some(slot) = g.and_then(|g| alone(q, g)) {
        return page.children(none(q, g.expect("it's there"), &slot, k));
    }
    if !q.changes() && !unread && !q.over() {
        return page.child(wrapping("Already set").key("quick-same").role("status").font(TextStyle::new(16.0, 600.0)).color(k.fg));
    }
    page.children(plans.into_iter().map(|(d, p)| day(q, d, p, k)).collect::<Vec<_>>()).children(g.and_then(|g| still_open(q, g, k)))
}

/// Who's out with no one to replace them, beside those who have someone.
fn still_open(q: &Quick, g: &Guard, k: Sig) -> Option<El> {
    let b = &q.plan(q.day)?.board;
    let open: Vec<(&Man, &str)> =
        g.out.iter().filter(|h| !h.covered).filter_map(|h| Some((b.man(h.man)?, b.slot_name(h.slot_id)))).collect();
    let n = open.len();
    let rows = open.into_iter().enumerate().map(|(i, (m, slot))| {
        let (id, place) = (q.league_id.clone(), slot.to_string());
        let key = small_key("quick-find", &find_a(slot), k)
            .key(format!("quick-find-{}", m.id()))
            .shrink_by(0.0)
            .on_press(move |s: &mut State, tx: &mut Tx| find(s, &id, &place, tx));
        ruled(line(q, m, format!("quick-open-{}", m.id()), format!("{}, Out", m.p.name), under(b, m, k), key, k), i + 1 == n, k)
    });
    let rows: Vec<El> = rows.collect();
    (n > 0).then(|| {
        let list = panel(k).role("list").label("Still open").clip_rounded(18.0).children(rows);
        col().key("quick-open").w_full().min_w(0.0).gap(6.0).child(section_label("Still open", None, None, k)).child(list)
    })
}

/// One Starter out, and why no one on the bench can take the place.
fn none(q: &Quick, g: &Guard, slot: &str, k: Sig) -> Vec<El> {
    let Some(b) = q.plan(q.day).map(|p| &p.board) else { return vec![] };
    let Some(m) = b.man(g.out[0].man) else { return vec![] };
    let small = |t: String, ink| text(t).font(TextStyle::new(13.0, 600.0)).color(ink).shrink_by(0.0);
    let who = line(q, m, "quick-hurt".into(), format!("{}, {slot}, Out", m.p.name), under(b, m, k), small(slot.into(), k.muted), k);
    let bench = bench_whys(b, g.out[0].slot_id, now());
    let n = bench.len();
    let rows = bench.into_iter().enumerate().map(|(i, (m, why))| {
        let r = row()
            .key(format!("quick-bench-{}", m.id()))
            .role("listitem")
            .label(format!("{}, {why}", m.p.name))
            .w_full()
            .min_w(0.0)
            .min_h(TOUCH)
            .gap(10.0)
            .px(12.0)
            .py(6.0)
            .center_y()
            .child(lineup_avatar(&q.sport, &m.p, 28.0, k))
            .child(wrapping(m.p.name.clone()).font(TEXT_SM_SEMI).color(k.muted).w(0.0).grow(1.0))
            .child(small(why.clone(), if why == "Out" { k.negative } else { k.muted }));
        ruled(r, i + 1 == n, k)
    });
    let rows: Vec<El> = rows.collect();
    let mut all = vec![panel(k).role("list").label("Out").child(who)];
    all.push(wrapping("No one on your bench can start").key("quick-none").role("status").font(TextStyle::new(15.0, 650.0)).color(k.fg));
    if n > 0 {
        all.push(panel(k).role("list").label("Bench").clip_rounded(18.0).children(rows));
    }
    all
}

/// "Out PHX @ CHI 8:00 PM", or their Game and what they're good for.
fn under(b: &Board, m: &Man, k: Sig) -> El {
    let small = |t: String, ink| wrapping(t).font(TextStyle::new(12.0, 500.0).features("\"tnum\"")).color(ink).shrink().min_w(0.0);
    let mut r = row().w_full().min_w(0.0).gap(4.0).flex_wrap();
    if m.out() {
        r = r.child(small("Out".into(), k.negative));
    }
    let worth = m.p.projected.map(|x| (x, "proj")).or(m.average.map(|x| (x, "avg"))).filter(|_| !m.out());
    let worth = worth.map(|(x, what)| format!("{} {what}", pts(Some(x))));
    let all: Vec<String> = Some(game(b, m)).filter(|g| !g.is_empty()).into_iter().chain(worth).collect();
    r.child(small(all.join(" · "), k.muted))
}

/// "PHI vs CLE 7:30 PM".
fn game(b: &Board, m: &Man) -> String {
    let team = m.p.team_abbrev.clone().unwrap_or_default();
    let Some(g) = m.games.iter().flatten().next() else {
        return if m.off() { format!("{team} {}", if b.weekly() { "Bye" } else { "No game" }).trim().to_string() } else { team };
    };
    let at = chrono::DateTime::from_timestamp_millis(g.starts_at).map(|t| t.with_timezone(&chrono::Local));
    let when = match at {
        Some(t) if !g.tbd => t.format(if b.weekly() { "%a %-I:%M %p" } else { "%-I:%M %p" }).to_string(),
        _ => "TBD".into(),
    };
    let who = g.opponent.as_ref().map(|o| format!("{} {o}", if g.home { "vs" } else { "@" }));
    let words: Vec<String> = [Some(team), who, Some(when)].into_iter().flatten().filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

/// Someone, what there is to say of them, and what's to happen.
fn line(q: &Quick, m: &Man, key: String, said: String, under: El, end: El, k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(wrapping(m.p.name.clone()).font(TextStyle::new(15.0, 600.0)).color(k.fg))
        .child(under);
    row()
        .key(key)
        .role("listitem")
        .label(said)
        .w_full()
        .min_w(0.0)
        .min_h(60.0)
        .gap(10.0)
        .px(12.0)
        .py(7.0)
        .center_y()
        .child(lineup_avatar(&q.sport, &m.p, 36.0, k))
        .child(words)
        .child(end)
}

fn day(q: &Quick, d: i64, p: &Plan, k: Sig) -> El {
    let b = &p.board;
    let name = b.periods.name(&b.period);
    let all = moves(p);
    // Several are out: each is named by who takes their place, and isn't listed again.
    let by = takers(b, p.steps.as_deref().unwrap_or_default());
    let hurt = |id: i64| b.man(id).is_some_and(Man::out);
    let several = by.keys().filter(|m| hurt(**m)).count() > 1;
    let takes = |id: i64| by.iter().find(|(_, taker)| **taker == id).and_then(|(m, _)| b.man(*m)).filter(|_| several);
    let lines: Vec<_> = all.into_iter().filter(|(m, _, to, _)| !(several && to == "BN" && by.contains_key(&m.id()))).collect();
    let went = q.went.get(&d);
    let now = q.at() == Some(d);
    let (state, ink) = match went {
        Some(Went::Set) => ("Set".to_string(), plus(k)),
        Some(Went::Not(_)) => ("Not set".to_string(), k.negative),
        Some(Went::Same) => ("No changes".to_string(), k.muted),
        None if now => ("Setting…".to_string(), k.muted),
        None if p.steps.is_none() => ("No schedule".to_string(), k.muted),
        None if lines.is_empty() => ("No changes".to_string(), k.muted),
        None => (gain(p), k.muted),
    };
    let small = |t: String, ink| text(t).font(TextStyle::new(13.0, 600.0).features("\"tnum\"")).color(ink);
    let title = wrapping(name.clone()).font(TextStyle::new(15.0, 650.0)).color(k.fg).w(0.0).grow(1.0);
    let head = row()
        .key(format!("quick-head-{d}"))
        .role("heading")
        .label(format!("{name}, {}", state.replace('→', "to")))
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .center_y()
        .child(title)
        .child(small(state, ink).shrink_by(0.0));
    let why = match went {
        Some(Went::Not(why)) => Some(wrapping(why.clone()).key(format!("quick-why-{d}")).font(TEXT_XS).color(k.negative)),
        _ => None,
    };
    let n = lines.len();
    let rows = lines.into_iter().enumerate().map(|(i, (m, from, to, comes_in))| {
        let way = format!("{from} → {to}");
        let said = format!("{}, {} to {}", m.p.name, spoken(&from), spoken(&to));
        let (said, sub) = match takes(m.id()) {
            Some(x) => {
                let who = surname(&x.p.name);
                let tiny = |t: String, ink| wrapping(t).font(TextStyle::new(12.0, 500.0)).color(ink).shrink().min_w(0.0);
                let r = row().w_full().min_w(0.0).gap(4.0).flex_wrap();
                let r = r.child(tiny(if x.out() { format!("for {who},") } else { format!("for {who}") }, k.muted));
                let r = if x.out() { r.child(tiny("Out".into(), k.negative)) } else { r };
                (format!("{said}, for {who}{}", if x.out() { ", Out" } else { "" }), r)
            }
            None => (format!("{said}{}", if m.out() { ", Out" } else { "" }), under(b, &m, k)),
        };
        let end = small(way, if comes_in { plus(k) } else { k.muted }).shrink_by(0.0);
        let r = line(q, &m, format!("quick-{d}-{}", m.id()), said, sub, end, k);
        ruled(r, i + 1 == n, k)
    });
    let list = (n > 0).then(|| panel(k).role("list").label(name).clip_rounded(18.0).children(rows.collect::<Vec<_>>()));
    col().key(format!("quick-on-{d}")).w_full().min_w(0.0).gap(6.0).child(head).children(why).children(list)
}

fn spoken(slot: &str) -> &str {
    if slot == "BN" { "Bench" } else { slot }
}

/// What it's worth: starters who play, or, where that's no more, what they're projected to score.
fn gain(p: &Plan) -> String {
    let (was, will) = (&p.board, p.after());
    if will.playing() != was.playing() {
        return format!("{} → {} playing", was.playing(), will.playing());
    }
    match (was.totals().1, will.totals().1) {
        (Some(a), Some(b)) if a != b => format!("{} → {} proj", pts(Some(a)), pts(Some(b))),
        _ => format!("{} playing", will.playing()),
    }
}
