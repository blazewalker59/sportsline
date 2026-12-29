//! What Quick lineup looks like: the sheet that says who moves on which day, before and after it's sent.

use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, row, text};

use super::super::nav::{small_key, trouble, waiting};
use super::super::player::ruled;
use super::super::{Frame, TOUCH, wide_key};
use super::quick::{Plan, Quick, Went, close, confirm, moves, offered, open, retry, span, summary};
use super::{Board, sent};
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
    let which = spans(s, q, k).filter(|_| before);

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
            q.changes().then_some(go)
        };
        (days(q, k), foot, q.effect().filter(|_| before))
    };
    let said = q.over().then(|| {
        let (said, bad) = summary(q);
        wrapping(said).key("quick-over").role("status").font(TEXT_SM_SEMI).color(if bad { k.negative } else { k.fg })
    });
    let effect = effect.map(|t| wrapping(t).key("quick-effect").font(TEXT_SM_SEMI).color(k.fg));
    // The keys stay put; the days scroll over them.
    let taken = 118.0 + if which.is_some() { 64.0 } else { 0.0 } + if foot.is_some() { 62.0 } else { 0.0 };
    let line = if effect.is_some() || said.is_some() { 32.0 } else { 0.0 };
    let room = (f.height - f.top - f.bottom - taken - line).max(80.0);
    let feed = col().key("quick-scroll").w_full().max_h(room).min_h(0.0).child(body).scroll(ScrollSpec::default());
    let all = col().w_full().min_w(0.0).gap(12.0).child(head).children(which).child(feed).children(effect).children(said).children(foot);
    Some(super::super::sheet("quick-sheet", "Quick lineup", f, all, close))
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

fn days(q: &Quick, k: Sig) -> El {
    let page = col().w_full().min_w(0.0).gap(14.0);
    let plans: Vec<(i64, &Plan)> = q.days().into_iter().filter_map(|d| Some((d, q.plan(d)?))).collect();
    let unread = plans.iter().any(|(_, p)| p.steps.is_none());
    if !q.changes() && !unread && !q.over() {
        return page.child(wrapping("Already set").key("quick-same").role("status").font(TextStyle::new(16.0, 600.0)).color(k.fg));
    }
    page.children(plans.into_iter().map(|(d, p)| day(q, d, p, k)).collect::<Vec<_>>())
}

fn day(q: &Quick, d: i64, p: &Plan, k: Sig) -> El {
    let b = &p.board;
    let name = b.periods.name(&b.period);
    let lines = moves(p);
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
        let r = row()
            .key(format!("quick-{d}-{}", m.id()))
            .role("listitem")
            .label(format!("{}, {} to {}", m.p.name, spoken(&from), spoken(&to)))
            .w_full()
            .min_w(0.0)
            .min_h(TOUCH)
            .gap(10.0)
            .px(12.0)
            .py(6.0)
            .center_y()
            .child(lineup_avatar(&q.sport, &m.p, 28.0, k))
            .child(wrapping(m.p.name.clone()).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
            .child(small(way, if comes_in { plus(k) } else { k.muted }).shrink_by(0.0));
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
