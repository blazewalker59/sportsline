//! A Fantasy league, all of it on one screen: the Viewer's Matchup (`matchup`), the league's other
//! Matchups and Scoring leaders, its Standings (and what they'd be with everyone's best Lineup), who's
//! available, its Activity, and its History. Without a Matchup it opens on the league.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::tok::TextStyle;
use rune::{Align, Color, El, Tx, col, el, icon, row, text};

use super::ask::{self, Service};
use super::fantasy::{find, hero, league_mark, source};
use super::kalshi::switch;
use super::kalshi::{choice, figure};
use super::nav::{self, Page};
use super::next_game::{Days, Next};
use super::{FADE, Frame, TOUCH, icons, timeline};
use crate::api::accounts::{FantasyLeague, FantasyLeaguePage, LeaderPlayer, Matchup, OtherSide, ScoringLeaders, Standings, TeamPlace};
use crate::api::actions::{AvailablePlayer, FantasyPlayers, PlayerTable, PlayersQuery, RosteredBy};
use crate::api::fantasy_extras::{ActivityEntry, ActivityItem, LeagueActivity, LeagueHistory, LeagueWhatIf, ScoreRecord};
use crate::app::act::Players;
use crate::app::fantasy_extras::LeagueTab;
use crate::app::{Load, State};
use crate::backend::Request;
use crate::media::source::fantasy_headshot;
use crate::ui::boxscore::cut_columns;
use crate::ui::fantasy_extras as fx;
use crate::ui::format::*;
use crate::ui::images;
use crate::ui::matchup::{injury_abbrev, injury_color, injury_label, period_label, position, pts, score_text};
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::wide::{Names, last_w};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Matchup,
    #[cfg(feature = "lineup")]
    Roster,
    League,
    Standings,
    Players,
    Activity,
    History,
}

#[cfg(not(feature = "lineup"))]
const TABS: [(Tab, &str); 6] = [
    (Tab::Matchup, "Matchup"),
    (Tab::League, "League"),
    (Tab::Standings, "Standings"),
    (Tab::Players, "Players"),
    (Tab::Activity, "Activity"),
    (Tab::History, "History"),
];

/// What's looked at most first: the strip shows five and a half of them on a small phone.
#[cfg(feature = "lineup")]
const TABS: [(Tab, &str); 7] = [
    (Tab::Matchup, "Matchup"),
    (Tab::Roster, "Roster"),
    (Tab::Players, "Players"),
    (Tab::League, "League"),
    (Tab::Standings, "Standings"),
    (Tab::Activity, "Activity"),
    (Tab::History, "History"),
];

/// A section read longer ago than this is read again when it's come back to, under what's shown.
const STALE: Duration = Duration::from_secs(60);

/// A league's screen, as it was left.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub tab: Tab,
    /// The Matchup's score has scrolled away: it's pinned in one line.
    pub score_gone: bool,
    /// It's being swapped for the one beside it.
    pub turning: super::matchup::Turning,
    pub ring: super::matchup::Ring,
    /// The search is open over the filters.
    pub searching: bool,
    /// The Standings as they'd be with every team's best Lineup.
    pub what_if: bool,
    /// The leaders among teams rather than Players, and over the Matchup rather than today.
    pub teams: bool,
    pub whole: bool,
    pub position: Option<String>,
    /// The Category opened to its whole list.
    pub category: Option<i64>,
    /// The other tabs' first reads have been asked for, and when each section last was.
    ahead: bool,
    asked: HashMap<Tab, Instant>,
}

/// What was read of a league while another was on screen.
#[derive(Default)]
pub struct Kept {
    page: Option<FantasyLeaguePage>,
    players: Option<(Players, rune::TextEdit)>,
}

thread_local! {
    /// How far down each tab of the league on screen is.
    static DOWN: RefCell<HashMap<(String, Tab), f32>> = RefCell::default();
}

/// How far down a tab was last seen.
pub(super) fn down(id: &str, tab: Tab) -> f32 {
    DOWN.with_borrow(|d| d.get(&(id.to_string(), tab)).copied()).unwrap_or(0.0)
}

fn scroller(tab: Tab) -> String {
    format!("league-{tab:?}-scroll").to_lowercase()
}

/// The tab shown: no Matchup, no Matchup tab.
pub fn tab(s: &State, id: &str) -> Tab {
    match s.phone.fantasy.leagues.get(id).map(|l| l.tab).unwrap_or_default() {
        Tab::Matchup if known(s, id).is_some_and(|l| l.matchup.is_none()) => Tab::League,
        t => t,
    }
}

/// The league as the list has it (which is where a change shows at once), or as its own page does.
fn known<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    let page = || s.league.as_ref().filter(|(open, _)| open == id).and_then(|(_, l)| l.ready());
    find(s, id).or_else(|| page().map(|p| &p.league))
}

/// Its screen is being opened: on the Viewer's own Matchup, from the top.
pub fn opened(s: &mut State, id: &str) {
    let look = s.phone.fantasy.leagues.entry(id.to_string()).or_default();
    (look.tab, look.score_gone, look.ahead) = (Tab::Matchup, false, false);
    DOWN.with_borrow_mut(HashMap::clear);
    super::fantasy::open_matchup(s, id);
}

/// Go to a tab as it was left; the one shown goes to its top.
pub fn select(s: &mut State, id: &str, to: Tab, tx: &mut Tx) {
    if tab(s, id) == to {
        tx.scroll_to(scroller(to), 0.0, 0.0);
        return;
    }
    change(s, id, |l| l.tab = to);
    #[cfg(feature = "lineup")]
    if to == Tab::Roster {
        super::lineup::again(s, id);
    }
    let y = down(id, to);
    tx.scroll_to_instant(scroller(to), 0.0, y);
    tx.scroll_into_view_in("league-tabs", format!("league-tab-{to:?}").to_lowercase());
}

/// The Viewer's own Matchup, from wherever its league is shown.
pub fn show_own(s: &mut State, id: &str, tx: &mut Tx) {
    super::matchup::still(s, id);
    if *s.phone.nav.top() != Page::League(id.to_string()) {
        return nav::open(s, Page::League(id.to_string()), tx);
    }
    let other = s.close_other_matchup();
    show_matchup(s, id, other, tx);
}

fn show_matchup(s: &mut State, id: &str, top: bool, tx: &mut Tx) {
    if top {
        DOWN.with_borrow_mut(|d| d.remove(&(id.to_string(), Tab::Matchup)));
        s.phone.fantasy.leagues.entry(id.to_string()).or_default().score_gone = false;
        if tab(s, id) == Tab::Matchup {
            return tx.scroll_to_instant(scroller(Tab::Matchup), 0.0, 0.0);
        }
    }
    select(s, id, Tab::Matchup, tx);
}

fn look(s: &mut State) -> Option<&mut Look> {
    let id = s.league.as_ref()?.0.clone();
    Some(s.phone.fantasy.leagues.entry(id).or_default())
}

// ---------------------------------------------------------------- Reading

/// What the open tab reads beyond the league itself.
fn section(l: &Look) -> Option<LeagueTab> {
    match l.tab {
        Tab::Standings if l.what_if => Some(LeagueTab::WhatIf),
        Tab::Activity => Some(LeagueTab::Activity),
        Tab::History => Some(LeagueTab::History),
        _ => None,
    }
}

/// Change the screen, reading what it now shows the first time.
pub fn change(s: &mut State, id: &str, to: impl FnOnce(&mut Look)) {
    let look = s.phone.fantasy.leagues.entry(id.to_string()).or_default();
    to(look);
    let look = look.clone();
    let tab = look.tab;
    if let Some(section) = section(&look) {
        s.select_league_tab(id, section);
        if old(s, id, tab) {
            s.reread_league_tab(id, section);
        }
    }
    if tab == Tab::Players && !browse(s, id) && old(s, id, tab) {
        ask(s, |_| {});
    }
}

/// Whether what a tab shows was asked for a while ago; it's then being asked for now.
fn old(s: &mut State, id: &str, tab: Tab) -> bool {
    let asked = &mut s.phone.fantasy.leagues.entry(id.to_string()).or_default().asked;
    let old = asked.get(&tab).is_some_and(|at| at.elapsed() >= STALE);
    if old || !asked.contains_key(&tab) {
        asked.insert(tab, Instant::now());
    }
    old
}

/// Read who's available, unless this league's already are.
fn browse(s: &mut State, id: &str) -> bool {
    if s.players.as_ref().is_some_and(|p| p.league_id == id) {
        return false;
    }
    let search = std::mem::take(&mut s.players_search);
    if let Some(p) = s.players.take() {
        let was = p.league_id.clone();
        s.phone.fantasy.kept.entry(was).or_default().players = Some((p, search));
    }
    match s.phone.fantasy.kept.get_mut(id).and_then(|k| k.players.take()) {
        Some((p, search)) => {
            (s.players, s.players_search) = (Some(p), search);
            ask(s, |_| {});
        }
        None => {
            // Everyone, to begin with: a rostered Player is found too, and marked.
            let query = PlayersQuery { everyone: true, ..PlayersQuery::default() };
            s.players = Some(Players { league_id: id.to_string(), query, load: Load::Loading, drop: None });
            s.browse_players(id);
        }
    }
    true
}

/// Read a league for its screen: over what was last read of it, when it was.
pub fn swap(s: &mut State, id: &str) {
    if let Some((was, Load::Ready(p))) = s.league.take() {
        s.phone.fantasy.kept.entry(was).or_default().page = Some(p);
    }
    match s.phone.fantasy.kept.get_mut(id).and_then(|k| k.page.take()) {
        Some(p) => {
            s.league = Some((id.to_string(), Load::Ready(p)));
            s.request(Request::League(id.to_string()));
        }
        None => s.open_league(id.to_string()),
    }
}

/// Once the league itself is in, read what the tabs looked at most show, so they open filled.
pub fn read_ahead(s: &mut State, id: &str) -> bool {
    let ready = s.league.as_ref().is_some_and(|(open, l)| open == id && l.ready().is_some());
    let look = s.phone.fantasy.leagues.entry(id.to_string()).or_default();
    if !ready || std::mem::replace(&mut look.ahead, true) {
        return false;
    }
    s.select_league_tab(id, LeagueTab::Activity);
    browse(s, id);
    for t in [Tab::Activity, Tab::Players] {
        old(s, id, t);
    }
    true
}

pub fn reread(s: &mut State, id: &str) {
    let Some(look) = s.phone.fantasy.leagues.get(id).cloned() else { return };
    if let Some(tab) = section(&look) {
        s.reread_league_tab(id, tab);
    }
    if look.tab == Tab::Players {
        ask(s, |_| {});
    }
    if look.tab == Tab::Matchup {
        s.reread_matchup(id);
    }
}

/// The open tab's own read couldn't be.
fn section_failed(s: &State, id: &str) -> Option<LeagueTab> {
    let (look, e) = (s.phone.fantasy.leagues.get(id)?, s.fx.leagues.get(id)?);
    section(look).filter(|t| match t {
        LeagueTab::WhatIf => matches!(e.what_if, Load::Failed(_)),
        LeagueTab::Activity => matches!(e.activity, Load::Failed(_)),
        LeagueTab::History => matches!(e.history, Load::Failed(_)),
        LeagueTab::Overview => false,
    })
}

fn players_failed(s: &State, id: &str) -> bool {
    s.players.as_ref().is_some_and(|p| p.league_id == id && matches!(p.load, Load::Failed(_)))
}

pub fn failed(s: &State, id: &str) -> bool {
    section_failed(s, id).is_some() || players_failed(s, id)
}

pub fn retry(s: &mut State, id: &str) {
    if let Some(tab) = section_failed(s, id) {
        s.select_league_tab(id, tab);
    }
    if players_failed(s, id) {
        s.query_players(|_| {});
    }
}

fn again(s: &mut State) {
    nav::retry_failed(s);
}

// ---------------------------------------------------------------- The screen

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let k = f.k;
    let load = s.league.as_ref().filter(|(open, _)| open == id).map(|(_, l)| l);
    let l = known(s, id);
    let title = match l {
        Some(l) => {
            // On the Matchup the Viewer's own name is by the score, and what isn't said there is which week.
            let more = match (&l.matchup, tab(s, id)) {
                (Some(m), Tab::Matchup) => Some(period_label(m)),
                _ => l.team_name.clone(),
            };
            // Whose league it is gives way first.
            let from = (f.width >= 320.0 || more.is_none()).then(|| source(l).to_string());
            let under = [from, more].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            row().min_w(0.0).shrink().gap(8.0).center_y().child(league_mark(&l.sport, 22.0)).child(
                col()
                    .min_w(0.0)
                    .shrink()
                    .gap(1.0)
                    .child(text(l.name.clone()).font(TextStyle::new(16.0, 700.0).lh(19.0)).color(k.fg).truncate().shrink().min_w(0.0))
                    .child(label(under, k).truncate().shrink().min_w(0.0)),
            )
        }
        None => text("League").font(TITLE).color(k.fg),
    };
    let look = s.phone.fantasy.leagues.get(id).cloned().unwrap_or_default();
    let now = tab(s, id);
    let shell = |pinned, body: El| {
        let at = (id.to_string(), now);
        nav::screen("league", title, pinned, body, f, |e| {
            // What's brought into view stops clear of the dock.
            let e = e.scroll_margin(f.bottom + 104.0);
            e.key(scroller(now)).on_scroll_offset(move |p| {
                DOWN.with_borrow_mut(|d| d.insert(at.clone(), p.offset[1].max(0.0)));
                timeline::on_pull(p);
            })
        })
    };
    let mut body = col().key(format!("league-{now:?}")).gap(20.0).children(super::fantasy::reading_again(s, k));
    let Some(l) = l else {
        // Neither the list nor its own page has it yet.
        return match (load, &s.fantasy) {
            (Some(Load::Failed(why)), _) if why == GONE => shell(None, col().child(nav::problem("league", why, k))),
            (Some(Load::Failed(why)), _) | (_, Load::Failed(why)) => {
                shell(None, body.child(nav::trouble("league-error", "Couldn’t load this league.", why, again, k)))
            }
            _ => shell(None, body.child(nav::waiting("the league", &[80.0, 160.0, 420.0], k))),
        };
    };
    if let Some(e) = &l.last_error {
        body = body.child(
            well(col(), k)
                .key("league-sync-error")
                .role("alert")
                .w_full()
                .padding(14.0)
                .gap(3.0)
                .radius(18.0)
                .child(wrapping("Last sync failed").font(TEXT_SM_SEMI).color(k.fg))
                .child(wrapping(e.clone()).font(TEXT_XS).color(k.muted)),
        );
    }
    let own = l.matchup.as_ref();
    let under = own.filter(|_| now == Tab::Matchup).and_then(|m| super::matchup::pinned(s, id, m, look.score_gone, f));
    // On Players they go up with the list, whose own heads stay.
    let away = now == Tab::Players;
    let strip = tabs(id, now, own.is_some(), f);
    let (pinned, body) = if away {
        (None, body.gap(0.0).child(strip.w(f.width).ml(-16.0).mt(-12.0)))
    } else {
        (Some(col().w_full().child(strip).children(under)), body)
    };
    // These need the league's own page.
    let page = |body: El, show: &dyn Fn(&FantasyLeaguePage, El) -> El| match load {
        Some(Load::Ready(p)) => show(p, body),
        Some(Load::Failed(why)) if why == GONE => body.child(nav::problem("league", why, k)),
        Some(Load::Failed(why)) => body.child(nav::trouble("league-error", "Couldn’t load this league.", why, again, k)),
        _ => body.child(nav::waiting("the league", &[190.0, 70.0, 260.0], k)),
    };
    let body = match (now, own) {
        (Tab::Matchup, Some(m)) => super::matchup::view(s, l, m, body, f),
        (Tab::Matchup | Tab::League, _) => page(body, &|p, body| overview(s, p, &look, body, f)),
        #[cfg(feature = "lineup")]
        (Tab::Roster, _) => super::lineup::view(s, l, body, f),
        (Tab::Standings, _) => page(body, &|p, body| body.child(standings(s, p, &look, f))),
        (Tab::Players, _) => body.child(players(s, l, &look, f)),
        (Tab::Activity, _) => body.child(activity(s, l, k)),
        (Tab::History, _) => body.child(history(s, l, f)),
    };
    shell(pinned, body)
}

const GONE: &str = "That's no longer there.";

fn tabs(id: &str, now: Tab, matchup: bool, f: Frame) -> El {
    /// A letter of the label face, and the least room at a name's sides.
    const LETTER: f32 = 6.7;
    const PAD: f32 = 7.0;
    let k = f.k;
    let shown = || TABS.into_iter().filter(|(t, _)| matchup || *t != Tab::Matchup);
    let room = f.width - 32.0 - 8.0;
    // All of them where they fit; else as many as do with half of the next, so the tray plainly goes on.
    let widths: Vec<f32> = shown().map(|(_, n)| n.len() as f32 * LETTER).collect();
    let all = widths.iter().sum::<f32>() + widths.len() as f32 * (2.0 * PAD + 1.0);
    let fits = all <= room;
    let pad = (1..widths.len())
        .rev()
        .map(|n| {
            let (whole, half) = (widths[..n].iter().sum::<f32>(), widths[n] / 2.0);
            (room - whole - half - n as f32) / (2 * n + 1) as f32
        })
        .find(|p| *p >= PAD)
        .unwrap_or(PAD);
    let mut keys = row().key("league-tabs").role("tablist").label("League").gap(1.0).padding(4.0);
    if fits {
        keys = keys.w_full();
    }
    for (tab, name) in shown() {
        let on = tab == now;
        let id = id.to_string();
        let mut cap = segment(row(), on, k)
            .key(format!("league-tab-{}", name.to_lowercase()))
            .role("tab")
            .label(name)
            .checked(on)
            .focusable(true)
            .shrink_by(0.0)
            .h(TOUCH - 4.0)
            .center()
            .radius(20.0)
            .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD.tracking(0.0)).color(segment_ink(on, k)));
        cap = if fits { cap.grow(1.0).px(3.0) } else { cap.px(pad) };
        keys = keys.child(cap.on_press(move |s: &mut State, tx: &mut Tx| {
            select(s, &id, tab, tx);
            tx.haptic(rune::Haptic::Selection);
        }));
    }
    let tray = well(row().w_full().min_w(0.0), k).radius(24.0);
    let tray = if fits {
        tray.child(keys)
    } else {
        tray.clip_rounded(24.0).child(keys.scroll_x().scroll_edge_fade(FADE).scroll_margin(28.0).w(0.0).grow(1.0))
    };
    // Clear of the header, and nearer to it than to what's under them.
    row().w_full().px(16.0).pt(8.0).pb(8.0).child(tray)
}

fn list(key: &'static str, name: &str, k: Sig) -> El {
    panel(k).key(key).role("list").label(name.to_string()).clip_rounded(18.0)
}

/// Rows with hairlines between them.
fn rows(list: El, all: Vec<El>, k: Sig) -> El {
    let n = all.len();
    list.children(all.into_iter().enumerate().map(|(i, e)| super::player::ruled(e, i + 1 == n, k)))
}

/// A tap opens the Player, when they're one of ours.
fn player_key(e: El, key: String, name: &str, id: Option<&String>) -> El {
    let e = e.key(key).label(name.to_string());
    let Some(id) = id.cloned() else { return e };
    e.role("button").focusable(true).on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx))
}

// ---------------------------------------------------------------- Overview

fn overview(s: &State, page: &FantasyLeaguePage, look: &Look, mut body: El, f: Frame) -> El {
    let k = f.k;
    let l = &page.league;
    match &l.matchup {
        Some(m) => {
            let others = m.others.as_deref().unwrap_or_default();
            let count = (!others.is_empty()).then(|| label((others.len() + 1).to_string(), k));
            let mut c = col()
                .key("slate")
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(section_label(if others.is_empty() { "This Matchup" } else { "Matchups" }, None, count, k))
                .child(hero(s, l, m, false, f));
            let across = if f.width < 300.0 { 1 } else { 2 };
            for run in others.chunks(across) {
                let mut r = row().w_full().gap(8.0);
                for o in run {
                    r = r.child(other(&l.id, m, &o.left, o.right.as_ref(), o.ties.unwrap_or(0), k));
                }
                if run.len() < across {
                    r = r.child(el().w(0.0).grow(1.0).px(12.0)); // as wide as a card
                }
                c = c.child(r);
            }
            body = body.child(c);
        }
        None => body = body.child(super::game::quiet("no-matchup", "No Matchup this week.", k)),
    }
    body = body.children(page.leaders.as_ref().map(|x| leaders(l, x, look, f)));
    // As the list has it, which is where a change shows at once.
    let known = find(s, &l.id).filter(|_| s.phone.ask.can_save(Service::Fantasy));
    body.children(known.map(|l| {
        let (id, on) = (l.id.clone(), l.who_has_enabled);
        panel(k).child(switch("who-has-switch", "Who Has?", on, move |s| ask::set_league(s, &id, None, Some(!on)), k))
    }))
}

/// Another Matchup in the league, small: it opens in full.
fn other(id: &str, own: &Matchup, left: &OtherSide, right: Option<&OtherSide>, ties: i64, k: Sig) -> El {
    let side = |t: &OtherSide, leads: bool| {
        row()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .center_y()
            .child(
                text(t.name.clone())
                    .font(TextStyle::new(13.0, if leads { 700.0 } else { 600.0 }).lh(18.0))
                    .color(if leads { k.fg } else { k.muted })
                    .truncate()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(score_text(own, t.score))
                    .font(TextStyle::new(15.0, if leads { 700.0 } else { 400.0 }).features("\"tnum\""))
                    .color(if leads { k.fg } else { k.muted }),
            )
    };
    let theirs = right.map_or(f64::NAN, |r| r.score);
    let mut c = panel(k)
        .key(format!("other-{}", left.team_id.unwrap_or(0)))
        .role("button")
        .label(match right {
            Some(r) => format!("{} {}, {} {}", left.name, score_text(own, left.score), r.name, score_text(own, r.score)),
            None => format!("{}, bye week", left.name),
        })
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .px(12.0)
        .py(10.0)
        .gap(4.0)
        .child(side(left, left.score > theirs))
        .child(match right {
            Some(r) => side(r, r.score > left.score),
            None => label("Bye week", k),
        });
    if let Some(r) = right.filter(|r| left.score + r.score > 0.0) {
        // As the Fantasy tab's cards have it: how much of the points are whose.
        let share = left.score / (left.score + r.score);
        let level = left.score == r.score;
        let ink = |leads: bool| if leads { k.fg } else { k.muted.alpha(if level { 0.65 } else { 0.3 }) };
        let bar = |w: f64, ink| el().h(4.0).w(0.0).grow(w.max(0.02) as f32).min_w(0.0).radius(1.5).fill(ink);
        let bars = row().w_full().gap(2.0).mt(4.0).a11y_hidden();
        c = c.child(bars.child(bar(share, ink(left.score > r.score))).child(bar(1.0 - share, ink(r.score > left.score))));
    }
    if ties > 0 {
        c = c.child(label(format!("{ties} tied"), k));
    }
    let Some(team) = left.team_id else { return c };
    let id = id.to_string();
    c.focusable(true).press_scale(0.98).on_press(move |s: &mut State, tx: &mut Tx| {
        s.open_other(&id, team);
        show_matchup(s, &id, true, tx);
    })
}

fn leaders(l: &FantasyLeague, x: &ScoringLeaders, look: &Look, f: Frame) -> El {
    let k = f.k;
    let whole = x.matchup_categories.as_ref();
    if x.categories.is_empty() && whole.is_none_or(Vec::is_empty) {
        return points_leaders(l, x, look, k);
    }
    let mut c = col().key("leaders").w_full().min_w(0.0).gap(8.0).child(section_label("Category leaders", None, None, k));
    let mut trays = if f.width < 340.0 { col() } else { row() }.w_full().min_w(0.0).gap(8.0);
    let half = |e: El| if f.width < 340.0 { e } else { e.w(0.0).grow(1.0) };
    if x.team_categories.is_some() {
        trays =
            trays.child(half(choice("leaders-among", "Leaders among", &[(false, "Players"), (true, "Teams")], look.teams, set_teams, k)));
    }
    if whole.is_some() {
        trays = trays.child(half(choice("leaders-over", "Leaders over", &[(false, "Today"), (true, "Matchup")], look.whole, set_whole, k)));
    }
    c = c.child(trays);
    let when = if look.whole { "this Matchup" } else { "today" };
    let mut all: Vec<El> = vec![];
    if look.teams {
        let lists = if look.whole { &x.matchup_team_categories } else { &x.team_categories };
        for g in lists.iter().flatten().filter(|g| !g.teams.is_empty()) {
            let open = look.category == Some(g.stat_id);
            let team = |t: &TeamPlace| {
                let bold = TEXT_SM_BOLD.features("\"tnum\"");
                row()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(10.0)
                    .center_y()
                    .child(text(t.name.clone()).font(TEXT_SM_SEMI).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                    .child(text(t.value.clone().unwrap_or_default()).font(bold).color(k.fg))
            };
            let rest = g.teams.iter().skip(1).map(|t| (team(t), t.mine)).collect();
            all.push(category(g.stat_id, &g.label, g.reverse.then_some("fewest"), (team(&g.teams[0]), g.teams[0].mine), rest, open, k));
        }
    } else {
        for g in if look.whole { whole.unwrap_or(&x.categories) } else { &x.categories } {
            let Some(first) = g.players.first() else { continue };
            let open = look.category == Some(g.stat_id);
            let one = |p: &LeaderPlayer| leader(&l.sport, p, k).w(0.0).grow(1.0);
            let order = match &g.minimum {
                Some(_) => g.reverse.then_some("lowest"),
                None => g.reverse.then_some("most"),
            };
            let rest = g.players.iter().skip(1).map(|p| (one(p), p.mine)).collect();
            all.push(category(g.stat_id, &g.label, order, (one(first), first.mine), rest, open, k));
        }
    }
    if all.is_empty() {
        return c.child(super::game::quiet("no-leaders", &format!("No stats yet {when}."), k));
    }
    c.child(rows(list("leader-list", "Category leaders", k), all, k))
}

fn set_teams(s: &mut State, on: bool) {
    if let Some(l) = look(s) {
        (l.teams, l.category) = (on, None);
    }
}

fn set_whole(s: &mut State, on: bool) {
    if let Some(l) = look(s) {
        l.whole = on;
    }
}

/// A Category's leader, opening to its whole list.
#[allow(clippy::too_many_arguments)]
fn category(stat: i64, name: &str, order: Option<&str>, first: (El, bool), rest: Vec<(El, bool)>, open: bool, k: Sig) -> El {
    let toggle = move |s: &mut State| {
        if let Some(l) = look(s) {
            l.category = if l.category == Some(stat) { None } else { Some(stat) };
        }
    };
    let mut words = col().child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(k.muted));
    if let Some(o) = order {
        words = words.child(label(o, k));
    }
    let key = |key: String| el().key(key).role("button").expanded(open).focusable(true).min_h(TOUCH).on_press(toggle);
    let more = !rest.is_empty();
    let mut head =
        row().w_full().min_w(0.0).min_h(56.0).pl(12.0).gap(8.0).center_y().fill(if first.1 && !open { k.well } else { Color::TRANSPARENT });
    head = head
        .child(key(format!("category-{stat}")).label(format!("{name}: top {}", rest.len() + 1)).w(44.0).center_y().child(words))
        .child(first.0);
    head = head.child(if more {
        key(format!("category-more-{stat}"))
            .label(if open { "Close".to_string() } else { format!("All of {name}") })
            .w(38.0)
            .center()
            .child(icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 14.0).color(k.muted))
    } else {
        el().w(38.0)
    });
    let mut c = col().w_full().min_w(0.0).child(head);
    if open {
        let mut inside = col().key(format!("category-list-{stat}")).w_full().fill(k.well).py(4.0);
        for (i, (e, mine)) in rest.into_iter().enumerate() {
            inside = inside.child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .min_h(48.0)
                    .pl(12.0)
                    .pr(38.0)
                    .gap(8.0)
                    .center_y()
                    .fill(if mine { k.surface } else { Color::TRANSPARENT })
                    .child(text((i + 2).to_string()).font(LABEL_3XS).color(k.muted).w(44.0))
                    .child(e),
            );
        }
        c = c.child(inside);
    }
    c
}

/// A leader: who, whose, and their figure.
fn leader(sport: &str, p: &LeaderPlayer, k: Sig) -> El {
    let url = fantasy_headshot(sport, p.espn_id, p.source_player_id.as_deref(), p.headshot.as_deref(), p.team_logo.as_deref());
    let bench = (p.starter == Some(false)).then(|| "bench".to_string());
    let under = [p.team_abbrev.clone(), Some(p.fantasy_team.clone()), bench].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let figure = p.value.clone().unwrap_or_else(|| pts(Some(p.points)));
    let who =
        row().min_h(TOUCH).min_w(0.0).gap(10.0).center_y().child(images::player_avatar(&p.name, url.as_deref(), None, 28.0, k)).child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(p.name.clone()).font(TEXT_SM_SEMI).color(k.fg).truncate().min_w(0.0))
                .child(text(under).font(TEXT_XS).color(k.muted).truncate().min_w(0.0)),
        );
    let key = format!("leader-{}-{}", p.fantasy_team, p.espn_id.unwrap_or(0));
    let who = player_key(who, key, &p.name, p.player_id.as_ref()).w(0.0).grow(1.0);
    row().min_w(0.0).gap(10.0).center_y().child(who).child(
        col()
            .items_end()
            .child(text(figure).font(TEXT_SM_BOLD.features("\"tnum\"")).color(k.fg))
            .children(p.parts.as_ref().map(|t| text(t.clone()).font(TEXT_XS).color(k.muted))),
    )
}

fn points_leaders(l: &FantasyLeague, x: &ScoringLeaders, look: &Look, k: Sig) -> El {
    let when = if l.sport == "football" { "this week" } else { "today" };
    if x.players.is_empty() && x.teams.is_empty() {
        return super::game::quiet("no-leaders", &format!("No points scored yet {when}."), k);
    }
    let title = format!("Scoring leaders {when}");
    let mut c = col().key("leaders").w_full().min_w(0.0).gap(8.0).child(section_label(title.clone(), None, None, k));
    if !x.teams.is_empty() {
        c = c.child(choice("leaders-among", "Leaders among", &[(false, "Players"), (true, "Teams")], look.teams, set_teams, k));
    }
    // Each as far along as their points are of the best.
    let ranked = |i: usize, mine: bool, of: f64, e: El| {
        let line = row()
            .w_full()
            .min_w(0.0)
            .min_h(56.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .child(text(format!("{:02}", i + 1)).font(LABEL_3XS).color(k.muted).w(20.0))
            .child(e.w(0.0).grow(1.0));
        let fill = if mine { k.well } else { Color::TRANSPARENT };
        col().w_full().min_w(0.0).fill(fill).child(line).child(row().w_full().px(12.0).pb(7.0).child(slim_bar(of, None, 3.0, k)))
    };
    if look.teams && !x.teams.is_empty() {
        let best = x.teams.iter().filter_map(|t| t.score).fold(1.0, f64::max);
        let all = x.teams.iter().enumerate().map(|(i, t)| {
            let e = row()
                .min_w(0.0)
                .gap(10.0)
                .child(
                    text(t.name.clone())
                        .font(if t.mine { TEXT_SM_SEMI } else { TEXT_SM })
                        .color(k.fg)
                        .truncate()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(text(pts(t.score)).font(TEXT_SM_BOLD.features("\"tnum\"")).color(k.fg));
            ranked(i, t.mine, t.score.unwrap_or(0.0) / best, e)
        });
        return c.child(rows(list("leader-list", &title, k), all.collect(), k));
    }
    // Positions that share a name read as one (LeadersView.tsx `positionGroups`).
    let mut groups: Vec<(String, Vec<&LeaderPlayer>)> = vec![];
    for p in x.positions.iter().flatten() {
        let name = position(&l.sport, Some(p.position_id)).map_or_else(|| format!("Pos {}", p.position_id), str::to_string);
        match groups.iter_mut().find(|g| g.0 == name) {
            Some(g) => g.1.extend(&p.players),
            None => groups.push((name, p.players.iter().collect())),
        }
    }
    if groups.len() > 1 {
        let mut chips = row().key("positions").px(16.0).gap(6.0).role("tablist").label("Position");
        for name in std::iter::once(None).chain(groups.iter().map(|g| Some(g.0.clone()))) {
            let on = look.position == name;
            let said = name.clone().unwrap_or_else(|| "All positions".into());
            chips = chips.child(timeline::chip(format!("position-{said}"), said, on, None, k).on_press(move |s: &mut State| {
                if let Some(l) = self::look(s) {
                    l.position = name.clone();
                }
            }));
        }
        c = c.child(row().mx(-16.0).child(chips.scroll_x().w(0.0).grow(1.0)));
    }
    let mut shown: Vec<&LeaderPlayer> = match groups.into_iter().find(|g| look.position.as_ref() == Some(&g.0)) {
        Some(g) => g.1,
        None => x.players.iter().collect(),
    };
    shown.sort_by(|a, b| b.points.total_cmp(&a.points));
    let best = shown.first().map_or(1.0, |p| p.points.max(1.0));
    let all = shown.iter().enumerate().map(|(i, p)| ranked(i, p.mine, p.points / best, leader(&l.sport, p, k)));
    c.child(rows(list("leader-list", &title, k), all.collect(), k))
}

// ---------------------------------------------------------------- Tables

/// A table's columns: each heading and its width, right-aligned after a name that takes the rest.
fn table_head(first: &str, cols: &[(&str, f32)], k: Sig) -> El {
    let head = |t: &str| text(t.to_uppercase()).font(LABEL_3XS.tracking(0.0)).color(k.muted);
    row()
        .w_full()
        .min_h(32.0)
        .gap(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
        .child(head(first).truncate().w(0.0).grow(1.0).min_w(0.0))
        .children(cols.iter().map(|(t, w)| head(t).w(*w).align(Align::End)))
}

fn cell(t: String, w: f32, bold: bool, ink: Color) -> El {
    text(t).font(TextStyle::new(13.0, if bold { 700.0 } else { 400.0 }).lh(18.0).features("\"tnum\"")).color(ink).w(w).align(Align::End)
}

/// A row's name, whole, with a place before it and more under it.
fn named(place: Option<String>, name: &str, bold: bool, under: Option<String>, k: Sig) -> El {
    let mut r = row().w(0.0).grow(1.0).min_w(0.0).gap(8.0).items_start();
    if let Some(p) = place {
        r = r.child(text(p).font(TextStyle::new(13.0, 400.0).lh(18.0).features("\"tnum\"")).color(k.muted).w(16.0));
    }
    r.child(
        col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(
                wrapping(name.to_string()).font(TextStyle::new(13.0, if bold { 700.0 } else { 500.0 }).lh(18.0)).color(k.fg).max_lines(2),
            )
            .children(under.map(|t| wrapping(t).font(TEXT_XS).color(k.muted))),
    )
}

fn line(e: El) -> El {
    e.w_full().min_w(0.0).min_h(TOUCH).py(8.0).gap(6.0).center_y()
}

fn record(w: i64, l: i64, t: i64) -> String {
    if t > 0 { format!("{w}-{l}-{t}") } else { format!("{w}-{l}") }
}

fn standings(s: &State, page: &FantasyLeaguePage, look: &Look, f: Frame) -> El {
    let k = f.k;
    let l = &page.league;
    let mut c = col().key("standings").w_full().min_w(0.0).gap(8.0);
    if fx::what_if_applies(l) {
        c = c.child(choice(
            "standings-view",
            "Standings",
            &[(false, "Actual"), (true, "What if")],
            look.what_if,
            |s, on| {
                if let Some(id) = s.league.as_ref().map(|(id, _)| id.clone()) {
                    change(s, &id, |l| l.what_if = on);
                }
            },
            k,
        ));
        if look.what_if {
            let mine = l.matchup.as_ref().and_then(|m| m.mine.team_id);
            return c.child(match s.fx.leagues.get(&l.id).map(|e| &e.what_if) {
                Some(Load::Ready(Some(w))) => what_if(w, mine, f),
                Some(Load::Ready(None)) => super::game::quiet("no-what-if", "No What-if standings here.", k),
                Some(Load::Failed(why)) => nav::trouble("what-if-error", "Couldn’t load the What-if standings.", why, again, k),
                _ => nav::waiting("past weeks", &[360.0], k),
            });
        }
    }
    c.child(match &page.standings {
        Some(st) if !st.rows.is_empty() => actual(st, f),
        _ => super::game::quiet("no-standings", "No standings yet.", k),
    })
}

fn actual(st: &Standings, f: Frame) -> El {
    let k = f.k;
    let points = st.rows.iter().any(|r| r.points_for.is_some());
    let ties = st.rows.iter().any(|r| r.ties > 0.0);
    // Points for and against stand in columns where there's room, else under the name.
    let apart = points && f.width >= 360.0;
    let won = if ties { 62.0 } else { 40.0 };
    let mut cols = vec![(if ties { "W-L-T" } else { "W-L" }, won)];
    if apart {
        cols.extend([("PF", 50.0), ("PA", 50.0)]);
    }
    cols.push(("Strk", 32.0));
    let one = |n: Option<f64>| n.map_or("—".to_string(), |n| pts(Some(n)));
    let mut t = panel(k).key("standings-table").role("list").label("Standings").px(12.0).py(4.0).child(table_head("Team", &cols, k));
    let n = st.rows.len();
    let cut = st.playoff_teams.unwrap_or(0.0);
    for (i, r) in st.rows.iter().enumerate() {
        let under = (points && !apart).then(|| format!("{} for · {} against", one(r.points_for), one(r.points_against)));
        let wl = format!("{}-{}{}", num(r.wins), num(r.losses), if ties { format!("-{}", num(r.ties)) } else { String::new() });
        let streak = r.streak.clone().unwrap_or_else(|| "—".into());
        let mut e = line(row())
            .role("listitem")
            .label(format!("{}. {}, {wl}, streak {streak}", num(r.rank), r.name))
            .child(named(Some(num(r.rank)), &r.name, r.mine, under, k))
            .child(cell(wl, won, r.mine, k.fg));
        if apart {
            e = e.child(cell(one(r.points_for), 50.0, r.mine, k.fg)).child(cell(one(r.points_against), 50.0, false, k.muted));
        }
        let up = streak.starts_with('W');
        e = e.child(cell(streak, 32.0, r.mine, if up { k.fg } else { k.muted }));
        // Under the last playoff place, a heavier line.
        let last = r.rank == cut && i + 1 < n;
        t = t.child(if last { e } else { super::player::ruled(e, i + 1 == n, k) });
        if last {
            let rule = || el().h(2.0).w(0.0).grow(1.0).fill(k.muted);
            let name = label("Playoff line", k);
            t = t.child(row().key("playoff-line").w_full().min_w(0.0).gap(8.0).center_y().child(rule()).child(name).child(rule()));
        }
    }
    t
}

fn what_if(w: &LeagueWhatIf, mine: Option<i64>, f: Frame) -> El {
    let k = f.k;
    if w.rows.is_empty() {
        return super::game::quiet("no-what-if", "No finished weeks yet.", k);
    }
    let bench = f.width >= 360.0;
    // Their real record too stands under the name where there's no room for it.
    let actual = f.width >= 310.0;
    let mut cols = vec![("What if", 62.0)];
    if actual {
        cols.push(("Actual", 48.0));
    }
    if bench {
        cols.push(("Bench", 46.0));
    }
    cols.push(("Flips", 38.0));
    let mut t = panel(k).key("what-if-table").role("list").label("What-if standings").px(12.0).py(4.0).child(table_head("Team", &cols, k));
    for (i, r) in w.rows.iter().enumerate() {
        let me = mine == Some(r.team_id);
        let gained = r.what_if_wins - r.wins;
        let mut under = vec![];
        if !actual {
            under.push(format!("{} actual", record(r.wins, r.losses, r.ties)));
        }
        if gained > 0 {
            under.push(format!("+{gained} {}", plural(gained as f64, "win", "wins")));
        }
        if !bench {
            under.push(format!("{:.1} on the bench", r.bench_left));
        }
        if r.one_move_flips > 0 {
            under.push(format!("{} by one swap", r.one_move_flips));
        }
        let mut e = line(row())
            .role("listitem")
            .child(named(Some((i + 1).to_string()), &r.name, me, (!under.is_empty()).then(|| under.join("\n")), k))
            .child(cell(record(r.what_if_wins, r.what_if_losses, r.what_if_ties), 62.0, true, k.fg))
            .children(actual.then(|| cell(record(r.wins, r.losses, r.ties), 48.0, false, k.muted)));
        if bench {
            e = e.child(cell(format!("{:.1}", r.bench_left), 46.0, me, k.fg));
        }
        t = t.child(super::player::ruled(e.child(cell(r.flips.to_string(), 38.0, me, k.fg)), i + 1 == w.rows.len(), k));
    }
    let how = "Each team’s record with its best Lineup every week, against its opponents’ real scores. Bench: points those Lineups \
               would have added. Flips: losses they would have won.";
    col().w_full().min_w(0.0).gap(8.0).child(t).child(wrapping(how).font(TEXT_XS).color(k.muted))
}

// ---------------------------------------------------------------- Who's available

/// Who's available: the Player's own moves that wait for something, then the search and the filters,
/// which stay as the list goes up under them, and the list.
fn players(s: &State, l: &FantasyLeague, look: &Look, f: Frame) -> El {
    let k = f.k;
    let espn = l.provider == "espn";
    let c = col().key("available").w_full().min_w(0.0);
    let c = c.children(espn.then(|| super::moves::waiting(s, l, k)).flatten().map(|e| e.mb(10.0)));
    let Some(p) = s.players.as_ref().filter(|p| p.league_id == l.id) else {
        return c.child(nav::waiting("available Players", &[420.0], k));
    };
    let d = p.load.ready();
    let bar = col().key("players-bar").w(f.width).ml(-16.0).fill(k.bg).pb(BAR_GAP).sticky_top(0.0).child(bar(s, l, d, &p.query, look, k));
    let c = c.child(bar);
    let d = match &p.load {
        Load::Ready(d) => d,
        Load::Failed(why) => return c.child(nav::trouble("players-error", "Couldn’t load available Players.", why, again, k)),
        _ => return c.child(nav::waiting("available Players", &[420.0], k)),
    };
    let done = espn.then(|| super::moves::finished(s, l, k)).flatten().map(|e| e.mt(20.0));
    let everyone = d.who.as_deref() == Some("all");
    let missing = (everyone && d.rostered_missing).then(|| {
        wrapping("Couldn’t read who’s rostered, so only available Players are here.")
            .key("rostered-missing")
            .role("status")
            .font(TEXT_XS)
            .color(k.muted)
            .mb(8.0)
    });
    let c = c.children(missing);
    if d.found == 0.0 {
        let none = if everyone && !d.rostered_missing { "No Player matches that." } else { "No available Player matches that." };
        return c.child(super::game::quiet("no-players", none, k)).children(done);
    }
    let mut c = c;
    // What's asked for isn't here yet: the rows stay, dimmed, so the columns keep their place.
    let old = d.who.as_deref().is_some_and(|w| (w == "all") != p.query.everyone)
        || d.position != p.query.position
        || d.offset as u32 != p.query.offset
        || (d.span == "recent") != p.query.recent;
    let found = format!("{} {}", num(d.found), plural(d.found, "Player", "Players"));
    let days = Days::new(s, &l.id, &l.sport);
    for (i, t) in d.tables.iter().filter(|t| !t.players.is_empty()).enumerate() {
        let moves = super::moves::options(s, &l.id).is_some().then_some(|p: &AvailablePlayer| super::moves::table_key(s, &l.id, p, k));
        let t = table(l, (i, t), &found, p.query.flipped, moves, &days, f).opacity(if old { 0.5 } else { 1.0 });
        c = c.child(if i > 0 { t.mt(12.0) } else { t });
    }
    if d.offset > 0.0 || d.more {
        let page = |key: &'static str, name: &str, on: bool, by: i64| {
            let e = super::wide_key(key, name, false, k).w(0.0).grow(1.0);
            if !on {
                return e.disabled(true).focusable(false).opacity(0.4);
            }
            e.on_press(move |s: &mut State, tx: &mut Tx| {
                ask(s, |q| q.offset = (i64::from(q.offset) + by).max(0) as u32);
                tx.scroll_to_instant(scroller(Tab::Players), 0.0, 0.0);
            })
        };
        let by = i64::from(PlayersQuery::PAGE);
        c = c.child(row().w_full().mt(12.0).gap(8.0).child(page("players-back", "Previous", d.offset > 0.0, -by)).child(page(
            "players-on",
            "Next",
            d.more,
            by,
        )));
    }
    c.children(done)
}

/// Under the search and the filters.
const BAR_GAP: f32 = 6.0;

/// The search and the filters in one line; the search has all of it while it's being typed in.
fn bar(s: &State, l: &FantasyLeague, d: Option<&FantasyPlayers>, q: &PlayersQuery, look: &Look, k: Sig) -> El {
    let line = row().w_full().min_w(0.0).h(TOUCH).center_y();
    if look.searching {
        let field = rune::text_input(&s.players_search, TextStyle::new(16.0, 400.0))
            .key("players-search")
            .label("Search Players")
            .single_line()
            .placeholder("Search Players or Teams", k.muted)
            .color(k.fg)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .h(TOUCH)
            .px(14.0)
            .py(11.0)
            .radius(22.0)
            .fill(k.well)
            .border(1.0, k.border)
            .on_edit(|s: &mut State| &mut s.players_search)
            .on_submit(|s: &mut State, tx: &mut Tx| {
                let q = s.players_search.text.trim().to_string();
                search_shown(s, false);
                query(s, move |p| p.q = q);
                tx.blur();
            });
        return line.pl(16.0).pr(4.0).child(field).child(shut("players-search-close", "Close search", k));
    }
    let open = |e: El| {
        e.on_press(|s: &mut State, tx: &mut Tx| {
            search_shown(s, true);
            tx.focus_when_shown("players-search", false);
        })
    };
    let mut r = row().key("positions").pr(10.0).gap(6.0).center_y().role("group").label("Which Players");
    // What's searched for stands first, with the way out of it.
    if !q.q.is_empty() {
        let cap = row().h(34.0).pl(11.0).gap(6.0).center_y().radius(20.0).fill(k.fg).max_w(150.0);
        let word = text(q.q.clone()).font(TEXT_XS_SEMI).color(k.bg).truncate().shrink().min_w(0.0);
        let name = format!("Searching for {}", q.q);
        r = r.child(
            row()
                .h(TOUCH)
                .center_y()
                .child(open(cap.pr(11.0).child(word).key("players-searched").role("button").label(name).focusable(true)))
                .child(shut("players-search-clear", "Clear search", k)),
        );
    }
    let r = match d {
        Some(d) => filters(r, d, q, k),
        None => r,
    };
    let key = el()
        .key("players-search-open")
        .role("button")
        .label("Search Players")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .ml(6.0)
        .shrink_by(0.0)
        .center()
        .child(icon(&icons::SEARCH, 20.0).color(k.fg));
    line.child(open(key))
        .child(r.scroll_x().scroll_edge_fade(FADE).w(0.0).grow(1.0).min_w(0.0))
        .children((l.provider == "espn").then(|| super::moves::drop_any(s, l, k)).flatten().map(|e| e.pl(8.0).pr(16.0).shrink_by(0.0)))
}

/// ✕: nothing is searched for any more.
fn shut(key: &'static str, name: &str, k: Sig) -> El {
    el().key(key)
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .size(TOUCH, TOUCH)
        .shrink_by(0.0)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(|s: &mut State, tx: &mut Tx| {
            search_shown(s, false);
            s.players_search = rune::TextEdit::new("");
            if s.players.as_ref().is_some_and(|p| !p.query.q.is_empty()) {
                query(s, |q| q.q.clear());
            }
            tx.blur();
        })
}

/// When someone plays next: bold on a plate on the day an add takes effect, quiet when it's later.
fn game(n: &Next, k: Sig) -> El {
    let (font, ink) = if n.counts { (META_BOLD, k.fg) } else { (META, k.muted) };
    let r = row().key("next-game").h(15.0).center_y().shrink_by(0.0).child(text(words(n)).font(font.features("\"tnum\"")).color(ink));
    if n.counts { r.px(PLATE).radius(4.0).fill(k.fg.alpha(0.14)) } else { r }
}

/// A plate's margin beside the words on it.
const PLATE: f32 = 4.0;

fn words(n: &Next) -> String {
    format!("{} {}", n.when, n.against).trim_end().into()
}

/// About how wide `game` sets.
fn game_w(n: &Next) -> f32 {
    let wide = |c| match c {
        ' ' | ':' => 3.2,
        'M' | 'W' => 10.6,
        _ => 7.4,
    };
    words(n).chars().map(wide).sum::<f32>() + if n.counts { 2.0 * PLATE } else { 0.0 }
}

/// About how wide "Rostered · Rim Reapers" sets.
fn owner_w(r: &RosteredBy) -> f32 {
    (r.word().len() + r.team.as_ref().map_or(0, |t| t.chars().count() + 3)) as f32 * 6.2
}

fn search_shown(s: &mut State, on: bool) {
    if let Some(l) = look(s) {
        l.searching = on;
    }
}

/// A stat table of them, as the web's (AvailableTable.tsx): the Player stays put, closing up to a
/// photo and a last name, while every stat the league counts scrolls sideways under its heading,
/// which sorts by it. `end` is what stands at the end of each row, past what scrolls.
fn table(
    l: &FantasyLeague,
    (i, t): (usize, &PlayerTable),
    found: &str,
    flipped: bool,
    end: Option<impl Fn(&AvailablePlayer) -> El>,
    days: &Days,
    f: Frame,
) -> El {
    const END: f32 = 50.0;
    const ROW: f32 = 46.0;
    const FACE: f32 = 28.0;
    /// The line under them with the Fantasy team that has them.
    const OWNER: f32 = 14.0;
    /// Around a name: the row's sides, its photo and what's between.
    const ROUND: f32 = 10.0 + FACE + 7.0 + 5.0;
    let k = f.k;
    let room = f.width - 32.0 - 2.0 - if end.is_some() { END } else { 0.0 };
    let next: Vec<Option<Next>> = t.players.iter().map(|x| days.next(x)).collect();
    // A Game is never cut: the names have at least its room, opened out or closed up.
    let game_room = ROUND + next.iter().flatten().map(game_w).fold(0.0, f32::max);
    // Its Team stands before it on a phone that has the room.
    let with_team = game_room + 30.0 <= room * 0.56;
    let wide = (room * 0.48).clamp(118.0, 170.0).max(game_room + if with_team { 30.0 } else { 0.0 }).floor();
    // Whose they are has a line of its own, and its room.
    let owner = t.players.iter().filter_map(|x| x.rostered_by.as_ref()).map(owner_w).fold(0.0, f32::max);
    let wide = wide.max((ROUND + owner).min(room * 0.6)).floor();
    let everyone = t.players.iter().any(|x| x.rostered_by.is_some());
    // One that doesn't fit after the word goes under it, whole or nearly.
    let stacked = |r: &RosteredBy| r.team.is_some() && ROUND + owner_w(r) > wide;
    let height = |x: &AvailablePlayer| match &x.rostered_by {
        None => ROW,
        Some(r) if stacked(r) => ROW + 2.0 * OWNER,
        Some(_) => ROW + OWNER,
    };
    let last = t.players.iter().map(|x| last_w(&x.name, 13.0)).fold(0.0, f32::max);
    let narrow = (ROUND + last.clamp(58.0, 76.0)).max(game_room).floor();
    let held = Names::new(format!("available/{}/{i}", l.id), wide, narrow);
    // The heads stop under the search and the filters.
    let stay = |e: El| super::player::ruled(e, false, k).h(TOUCH).fill(k.surface).sticky_top(TOUCH + BAR_GAP);
    let shown = |x: &AvailablePlayer, key: &str| x.cells.get(key).cloned().unwrap_or_else(|| "–".into());
    let mut widths: Vec<f32> = t
        .columns
        .iter()
        .map(|c| {
            let longest = t.players.iter().map(|x| shown(x, &c.key).chars().count()).max().unwrap_or(0) as f32 * 7.6;
            // Its heading, with an arrow while it's sorted by.
            let arrow = if t.sort.as_deref() == Some(&c.key) { 2 } else { 0 };
            longest.max((c.label.chars().count() + arrow) as f32 * 7.0).max(24.0) + 10.0
        })
        .collect();
    cut_columns(&mut widths, room - wide - 8.0);
    let mut heads = stay(row()).pr(8.0);
    for (x, w) in t.columns.iter().zip(&widths) {
        let on = t.sort.as_deref() == Some(&x.key);
        let way = match (on, flipped) {
            (false, _) => "",
            (_, true) => " ↑",
            _ => " ↓",
        };
        let by = x.key.clone();
        heads = heads.child(
            row()
                .key(format!("sort-{}", x.key))
                .role("button")
                .label(format!("Sort by {}", x.label))
                .checked(on)
                .focusable(true)
                .w(*w)
                .h(TOUCH)
                .center()
                .child(text(format!("{}{way}", x.label.to_uppercase())).font(LABEL_3XS.tracking(0.0)).color(if on {
                    k.fg
                } else {
                    k.muted
                }))
                .on_press(move |s: &mut State| {
                    let by = by.clone();
                    query(s, move |q| {
                        q.flipped = q.sort.as_deref() == Some(&by) && !q.flipped;
                        q.sort = Some(by);
                    });
                }),
        );
    }
    let title = t.title.clone().unwrap_or_else(|| found.to_string());
    let mut people = col().child(stay(row()).w_full().pl(12.0).center_y().child(label(title, k).truncate().min_w(0.0)));
    let mut figures = col().child(heads);
    for (n, (x, next)) in t.players.iter().zip(&next).enumerate() {
        let last = n + 1 == t.players.len();
        let url = fantasy_headshot(&l.sport, Some(x.espn_id), x.source_player_id.as_deref(), x.headshot.as_deref(), x.team_logo.as_deref());
        let team = x.team_abbrev.clone().unwrap_or_else(|| "—".into());
        let mut said = vec![x.name.clone()];
        said.extend(x.team_abbrev.clone());
        said.extend(x.injury.as_deref().map(|i| injury_label(i).to_string()));
        said.extend(x.waivers.then(|| "on waivers".to_string()));
        said.extend(x.rostered_by.as_ref().map(|r| match &r.team {
            Some(t) if r.mine => format!("on your team, {t}"),
            Some(t) => format!("rostered by {t}"),
            None => "rostered".into(),
        }));
        said.extend((everyone && x.rostered_by.is_none() && !x.waivers).then(|| "available".to_string()));
        said.extend(next.as_ref().map(|n| n.said.clone()));
        // The Team goes as the names close up; the Game never does.
        let under = row().w_full().min_w(0.0).h(15.0).center_y();
        let under = match next {
            None => under.child(label(team, k)),
            Some(n) => under.children(with_team.then(|| held.goes(label(team, k).pr(5.0)))).child(game(n, k)).child(held.press()),
        };
        // Where there's a key beside them, its clock says so.
        let free = match () {
            _ if end.is_some() || x.rostered_by.is_some() => None,
            _ if x.waivers => Some("Waivers"),
            _ => everyone.then_some("Available"),
        };
        let under = under.children(free.map(|t| held.goes(label(t, k).pl(5.0))));
        // The team stays as the names close up.
        let owner = x.rostered_by.as_ref().map(|r| {
            let ink = if r.mine { k.fg } else { k.muted };
            let line = || row().w_full().min_w(0.0).h(OWNER).center_y();
            let word = || text(r.word()).font(META).color(ink);
            let c = col().key("rostered-by").w_full().min_w(0.0);
            let Some(team) = &r.team else { return c.child(line().child(word().font(META_BOLD))) };
            let team = text(team.clone()).font(META_BOLD).color(ink).truncate().shrink().min_w(0.0);
            if stacked(r) {
                return c.child(line().child(word())).child(line().child(team));
            }
            let word = held.goes(text(format!("{} · ", r.word())).font(META).color(ink));
            c.child(line().child(word).child(team).child(held.press()))
        });
        // What closes up brings its own space with it.
        let hurt = x.injury.as_deref().map(|i| text(injury_abbrev(i)).font(META_BOLD).color(injury_color(i, k)).pl(4.0).shrink_by(0.0));
        let name = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .children(held.name(
                        &x.name,
                        wide - ROUND - if hurt.is_some() { 24.0 } else { 0.0 },
                        TextStyle::new(13.0, 600.0).lh(17.0),
                        k.fg,
                    ))
                    .children(hurt)
                    .child(held.press()),
            )
            .child(under)
            .children(owner);
        let who = super::player::ruled(row(), last, k)
            .w_full()
            .min_w(0.0)
            .h(height(x))
            .pl(10.0)
            .pr(4.0)
            .gap(7.0)
            .center_y()
            .child(images::player_avatar(&x.name, url.as_deref(), None, FACE, k))
            .child(name);
        let who = player_key(who, format!("available-{}", x.espn_id), &said.join(", "), x.player_id.as_ref());
        people = people.child(if x.player_id.is_some() { who.press_fill(k.well) } else { who });
        let mut line = super::player::ruled(row(), last, k).h(height(x)).pr(8.0).center_y();
        for (c, w) in t.columns.iter().zip(&widths) {
            let v = shown(x, &c.key);
            let on = t.sort.as_deref() == Some(&c.key);
            let ink = if matches!(v.as_str(), "–" | "—") { k.muted } else { k.fg.alpha(if on { 1.0 } else { 0.85 }) };
            line = line.child(row().w(*w).center().child(cell(v, *w, on, ink).align(Align::Center)));
        }
        figures = figures.child(line);
    }
    let ends = end.as_ref().map(|end| {
        let mut c = col().w(END).shrink_by(0.0).border_sides([0.0, 0.0, 0.0, 1.0], k.border);
        c = c.child(stay(row()).w_full());
        c.children(
            t.players
                .iter()
                .enumerate()
                .map(|(n, x)| super::player::ruled(row(), n + 1 == t.players.len(), k).w_full().h(height(x)).center().child(end(x))),
        )
    });
    panel(k)
        .key(format!("available-table-{i}"))
        .role("table")
        .label(if everyone { "Players" } else { "Available Players" })
        .clip_rounded(18.0)
        .child(row().w_full().min_w(0.0).items_start().child(held.table("figures", people, figures, k)).children(ends))
}

/// Ask for another list, from its start.
/// Players who could fill a slot, from an empty one in the Lineup.
#[cfg(feature = "lineup")]
pub fn find_for(s: &mut State, id: &str, slot: &str, tx: &mut Tx) {
    select(s, id, Tab::Players, tx);
    let known = s.players.as_ref().and_then(|p| p.load.ready()).is_some_and(|d| d.positions.iter().any(|p| p.label == slot));
    query(s, |q| {
        // Only who can be picked up.
        q.everyone = false;
        q.position = known.then(|| slot.to_string());
    });
}

fn query(s: &mut State, to: impl FnOnce(&mut PlayersQuery)) {
    ask(s, |q| {
        to(q);
        q.offset = 0;
    });
}

/// The rows shown stay until the ones asked for come.
fn ask(s: &mut State, to: impl FnOnce(&mut PlayersQuery)) {
    let shown = s.players.as_mut().map(|p| std::mem::replace(&mut p.load, Load::Loading));
    s.query_players(to);
    if let (Some(p), Some(shown @ Load::Ready(_))) = (&mut s.players, shown)
        && matches!(p.load, Load::Loading)
    {
        p.load = shown;
    }
}

fn filters(mut chips: El, d: &FantasyPlayers, q: &PlayersQuery, k: Sig) -> El {
    // An older server has only the available ones.
    if d.who.is_some() {
        let on = !q.everyone;
        chips = chips.child(
            timeline::chip("only-available".into(), "Available".into(), on, None, k)
                .on_press(move |s: &mut State| query(s, move |q| q.everyone = on)),
        );
    }
    if let Some(recent) = &d.recent_label {
        let on = q.recent;
        chips = chips.child(
            timeline::chip("span-recent".into(), recent.clone(), on, None, k)
                .on_press(move |s: &mut State| query(s, move |q| q.recent = !on)),
        );
    }
    for name in std::iter::once(None).chain(d.positions.iter().map(|p| Some(p.label.clone()))) {
        let said = name.clone().unwrap_or_else(|| "All positions".into());
        chips =
            chips.child(timeline::chip(format!("position-{said}"), said, q.position == name, None, k).on_press(move |s: &mut State| {
                let name = name.clone();
                query(s, move |q| q.position = name);
            }));
    }
    chips
}

// ---------------------------------------------------------------- Activity

fn activity(s: &State, l: &FantasyLeague, k: Sig) -> El {
    let a = match s.fx.leagues.get(&l.id).map(|e| &e.activity) {
        Some(Load::Ready(a)) => a,
        Some(Load::Failed(why)) => return nav::trouble("activity-error", "Couldn’t load the league’s Activity.", why, again, k),
        _ => return nav::waiting("Activity", &[96.0, 96.0, 96.0, 96.0], k),
    };
    if a.entries.is_empty() {
        return super::game::quiet("no-activity", "No moves in this league yet.", k);
    }
    let mine = l.matchup.as_ref().and_then(|m| m.mine.team_id);
    let when = |e: &ActivityEntry| parse_instant(&e.at).map(|t| t.with_timezone(&chrono::Local));
    let mut c = col().key("activity").w_full().min_w(0.0).gap(16.0);
    let mut days: Vec<(String, Vec<El>)> = vec![];
    for e in &a.entries {
        let day = when(e).map(|t| t.format("%a, %b %-d").to_string()).unwrap_or_default();
        let row = entry(s, a, e, &l.sport, mine, when(e).map(|t| t.format("%-I:%M %p").to_string()), k);
        match days.last_mut().filter(|d| d.0 == day) {
            Some(d) => d.1.push(row),
            None => days.push((day, vec![row])),
        }
    }
    for (day, all) in days {
        c = c.child(col().w_full().min_w(0.0).child(section_label(day, None, None, k)).child(rows(
            list("activity-day", "Moves", k),
            all,
            k,
        )));
    }
    c
}

fn entry(s: &State, a: &LeagueActivity, e: &ActivityEntry, sport: &str, mine: Option<i64>, at: Option<String>, k: Sig) -> El {
    let team = |id: Option<i64>| match id {
        None => "Free agency".to_string(),
        Some(i) => a.teams.iter().find(|t| t.team_id == i).map_or_else(|| format!("Team {i}"), |t| t.name.clone()),
    };
    let trade = e.kind == "trade";
    let who =
        if trade { e.team_ids.iter().map(|t| team(Some(*t))).collect::<Vec<_>>().join(" ⇄ ") } else { team(e.team_ids.first().copied()) };
    let bid = e.bid.filter(|b| *b > 0).map(|b| format!("${b}"));
    let what = [Some(fx::kind_label(&e.kind).to_string()), bid, at].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let mut c = col()
        .key(format!("activity-{}", e.id))
        .role("listitem")
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(10.0)
        .gap(6.0)
        .fill(if mine.is_some_and(|m| e.team_ids.contains(&m)) { k.well } else { Color::TRANSPARENT })
        .child(wrapping(who).font(TEXT_SM_SEMI).color(k.fg))
        .child(wrapping(what.to_uppercase()).font(LABEL_3XS).color(k.muted));
    if trade {
        for (to, items) in fx::trade_sides(e) {
            c = c
                .child(label(format!("To {}", team(to)), k).truncate().min_w(0.0))
                .children(items.into_iter().map(|i| moved(sport, i, false, k)));
        }
    } else {
        c = c.children(e.items.iter().map(|i| moved(sport, i, true, k)));
    }
    let Some(claims) = e.claims.as_ref().filter(|c| c.len() > 1) else { return c };
    let open = s.phone.fantasy.claims.contains(&e.id);
    let name = match (open, claims.len() - 1) {
        (true, _) => "Hide the claims".to_string(),
        (_, 1) => "1 other claim ›".into(),
        (_, n) => format!("{n} other claims ›"),
    };
    let id = e.id.clone();
    c = c.child(
        row()
            .key(format!("claims-{}", e.id))
            .role("button")
            .label(name.clone())
            .expanded(open)
            .focusable(true)
            .h(TOUCH)
            .center_y()
            .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)))
            .on_press(move |s: &mut State| {
                let open = &mut s.phone.fantasy.claims;
                if !open.remove(&id) {
                    open.insert(id.clone());
                }
            }),
    );
    if open {
        let mut all = well(col(), k).w_full().px(10.0).py(8.0).gap(4.0).radius(10.0);
        for x in claims {
            let (font, ink) = if x.won { (TEXT_SM_SEMI, k.fg) } else { (TEXT_SM, k.muted) };
            all = all.child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(8.0)
                    .child(text(team(Some(x.team_id))).font(font).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0))
                    .children(x.bid.map(|b| text(format!("${b}")).font(font).color(ink)))
                    .child(text(if x.won { "● WON" } else { "○ LOST" }).font(LABEL_3XS).color(ink).w(52.0).align(Align::End)),
            );
        }
        c = c.child(all);
    }
    c
}

fn moved(sport: &str, i: &ActivityItem, marked: bool, k: Sig) -> El {
    let add = i.action == "add";
    let mut r = row().w_full().min_w(0.0).min_h(TOUCH).gap(8.0).center_y();
    if marked {
        r = r.child(move_sign(add, TEXT_SM_BOLD, k));
    }
    let team = i.player.team_abbrev.clone().map(|t| text(t).font(TEXT_XS).color(k.muted));
    let r = r
        .child(fx::fantasy_avatar(sport, &i.player, false, 24.0, k))
        .child(text(i.player.name.clone()).font(TEXT_SM).color(k.fg).truncate().shrink().min_w(0.0))
        .children(team);
    let said = if add { "Added" } else { "Dropped" };
    player_key(r, format!("moved-{}-{}", i.action, i.player.espn_id), &format!("{said} {}", i.player.name), i.player.player_id.as_ref())
}

// ---------------------------------------------------------------- History

fn when(sport: &str, season: i64, period: i64, bracket: &str) -> String {
    let week = if sport == "football" { "Week" } else { "Matchup" };
    format!("{season} · {week} {period}{}", if bracket == "playoff" { " · Playoffs" } else { "" })
}

fn history(s: &State, l: &FantasyLeague, f: Frame) -> El {
    let k = f.k;
    let h = match s.fx.leagues.get(&l.id).map(|e| &e.history) {
        Some(Load::Ready(Some(h))) if !h.seasons.is_empty() => h,
        Some(Load::Ready(_)) => return super::game::quiet("no-history", "No seasons to look back on yet.", k),
        Some(Load::Failed(why)) => return nav::trouble("history-error", "Couldn’t load the league’s History.", why, again, k),
        _ => return nav::waiting("past seasons", &[200.0, 260.0, 160.0], k),
    };
    let mut c = col().key("history").w_full().min_w(0.0).gap(20.0).child(champions(h, k)).child(managers(h, k));
    if !h.rivals.is_empty() {
        c = c.child(rivals(&l.sport, h, k));
    }
    c = c.children(h.records.as_ref().map(|r| {
        let by = |r: &ScoreRecord| r.score - r.opponent_score;
        let one = |n: f64| pts(Some(n));
        let all = [
            ("Highest score", &r.highest, one(r.highest.score), false),
            ("Lowest score", &r.lowest, one(r.lowest.score), false),
            ("Biggest win", &r.blowout, one(by(&r.blowout)), true),
            ("Closest win", &r.closest, format!("{:.2}", by(&r.closest)), true),
        ];
        let across = if f.width < 340.0 { 1 } else { 2 };
        let mut p = panel(k).key("records").padding(16.0).gap(20.0);
        for run in all.chunks(across) {
            let mut line = row().w_full().gap(16.0).items_start();
            for (name, r, value, margin) in run {
                let mut num = row().gap(6.0).items_end();
                if *margin {
                    num = num.child(label("by", k).mb(3.0));
                }
                line = line.child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(num.child(figure(value.clone(), 30.0, 130.0).color(k.fg)))
                        .child(label(*name, k).mt(4.0))
                        .child(wrapping(r.manager.clone()).font(TEXT_SM_SEMI).color(k.fg))
                        .child(
                            wrapping(format!(
                                "{}–{} vs {} · {}",
                                one(r.score),
                                one(r.opponent_score),
                                r.opponent_manager,
                                when(&l.sport, r.season, r.period, &r.bracket)
                            ))
                            .font(TEXT_XS)
                            .color(k.muted),
                        ),
                );
            }
            p = p.child(line);
        }
        col().w_full().min_w(0.0).child(section_label("Records", None, None, k)).child(p)
    }));
    let missing = h.missing.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
    c.children((!missing.is_empty()).then(|| wrapping(format!("Couldn’t read {missing}.")).font(TEXT_XS).color(k.muted).role("alert")))
}

fn champions(h: &LeagueHistory, k: Sig) -> El {
    let n = h.champions.len();
    let count = label(format!("{n} {}", plural(n as f64, "season", "seasons")), k);
    let all = h.champions.iter().map(|c| {
        let r = row().role("listitem").w_full().min_w(0.0).min_h(56.0).py(8.0).gap(12.0).center_y();
        let r = r.child(text(c.season.to_string()).font(num_style(20.0)).color(k.fg).w(48.0));
        let Some(w) = &c.champion else {
            return r.child(label(if c.complete { "No champion recorded" } else { "In progress" }, k));
        };
        let beat = c.runner_up.as_ref().map(|r| format!(" · beat {}", r.manager)).unwrap_or_default();
        let mut name = row().gap(8.0).center_y().min_w(0.0).child(wrapping(w.manager.clone()).font(TEXT_SM_SEMI).color(k.fg));
        if c.mine {
            name = name.child(label("You", k).color(k.fg));
        }
        r.child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(name)
                .child(wrapping(format!("{}{beat}", w.team)).font(TEXT_XS).color(k.muted)),
        )
    });
    let p = rows(panel(k).key("champions").role("list").label("Champions").px(16.0).py(4.0), all.collect(), k);
    col().w_full().min_w(0.0).child(section_label("Champions", None, Some(count), k)).child(p)
}

fn managers(h: &LeagueHistory, k: Sig) -> El {
    let ties = h.managers.iter().any(|m| m.ties > 0);
    let won = if ties { 66.0 } else { 50.0 };
    let cols = [("Yrs", 26.0), (if ties { "W-L-T" } else { "W-L" }, won), ("Playoffs", 62.0)];
    let mut t = panel(k).key("managers").role("list").label("All-time").px(12.0).py(4.0).child(table_head("Manager", &cols, k));
    for (i, m) in h.managers.iter().enumerate() {
        let trips = m.playoff_wins + m.playoff_losses > 0;
        let playoffs = if trips { format!("{} ({}-{})", m.playoffs, m.playoff_wins, m.playoff_losses) } else { m.playoffs.to_string() };
        let count = |n: i64, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", plural(n as f64, one, many)));
        let won_lost = [count(m.titles, "title", "titles"), count(m.finals, "lost final", "lost finals")];
        let honors = won_lost.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let honors = (!honors.is_empty()).then_some(honors);
        let e = line(row())
            .role("listitem")
            .label(format!("{}: {}, {} titles, {} lost finals", m.name, record(m.wins, m.losses, m.ties), m.titles, m.finals))
            .child(named(None, &m.name, m.mine, honors, k))
            .child(cell(m.seasons.to_string(), 26.0, false, k.muted))
            .child(cell(record(m.wins, m.losses, m.ties), won, m.mine, k.fg))
            .child(cell(playoffs, 62.0, m.mine, k.fg));
        t = t.child(super::player::ruled(e, i + 1 == h.managers.len(), k));
    }
    col().w_full().min_w(0.0).child(section_label("All-time", None, None, k)).child(t)
}

fn rivals(sport: &str, h: &LeagueHistory, k: Sig) -> El {
    let all = h.rivals.iter().map(|r| {
        let x = &r.last;
        let how = match x.mine.total_cmp(&x.theirs) {
            std::cmp::Ordering::Greater => "W",
            std::cmp::Ordering::Less => "L",
            _ => "T",
        };
        let n = |v: f64| if x.points { pts(Some(v)) } else { num(v) };
        let last = format!("Last: {how} {}–{} · {}", n(x.mine), n(x.theirs), when(sport, x.season, x.period, &x.bracket));
        let mut right = col().items_end().gap(2.0).child(text(record(r.wins, r.losses, r.ties)).font(num_style(24.0)).color(k.fg));
        if r.playoff_wins + r.playoff_losses > 0 {
            right = right.child(label(format!("{}-{} playoffs", r.playoff_wins, r.playoff_losses), k));
        }
        let words = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(wrapping(r.name.clone()).font(TEXT_SM_SEMI).color(k.fg))
            .child(wrapping(last).font(TEXT_XS).color(k.muted));
        row().role("listitem").w_full().min_w(0.0).min_h(60.0).py(10.0).gap(12.0).center_y().child(words).child(right)
    });
    let p = rows(panel(k).key("rivals").role("list").label("Your head-to-head").px(16.0).py(4.0), all.collect(), k);
    col().w_full().min_w(0.0).child(section_label("Your head-to-head", None, None, k)).child(p)
}
