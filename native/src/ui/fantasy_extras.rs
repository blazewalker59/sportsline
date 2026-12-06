//! Fantasy extras (the web's MatchupSheet race and days, LeagueScreen's Activity, What-if and
//! History tabs, WhoHas, MoveSheet's bid, AlertsScreen's levels), and the commands they bind
//! to. Every control here is reachable from the keyboard: a role and label, a keyboard-only
//! ring, arrows inside groups and tables, Return/Space to act, Esc to close.
//!
//! Buttons run named commands (`COMMANDS`): the coming keymap, menu bar and shortcut help read
//! the same table, and `badge_slot` is where a keycap badge will sit.

use std::collections::HashMap;

use rune::{Color, El, Key, KeyEvent, LineCap, Shape, canvas_with, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error};
use crate::api::accounts::{CategoryResult, FantasyLeague, Matchup};
use crate::api::actions::MoveDraft;
use crate::api::fantasy_extras::{
    ActivityEntry, ActivityItem, LeagueActivity, LeagueHistory, LeagueWhatIf, ManagerRow, RacePoint, ScoreRecord, WhoHasView,
};
use crate::app::act::MoveSheet;
use crate::app::extras::{LeagueExtras, LeagueTab, Sort, WhoHasState, points_league};
use crate::app::{Load, State};
use crate::notify::{AlertLevels, FantasyLevel, FollowingLevel, Permission, PredictionLevel};

// ---------------------------------------------------------------- Commands

/// A command a control runs: its stable id, its name (menus, help), the key the keymap should
/// give it, and what it does (false: it doesn't apply right now).
pub struct Command {
    pub id: &'static str,
    pub name: &'static str,
    pub key: Option<&'static str>,
    pub run: fn(&mut State) -> bool,
}

/// The Fantasy extras' commands. Keys are suggestions for the shared keymap; the ones the
/// screens handle themselves today (⌘N and [ ] in the pane, ⌫ on a Player, arrows on the bid,
/// Esc) are marked in `name`'s docs below.
pub const COMMANDS: &[Command] = &[
    Command { id: "fantasy.add-player", name: "Add Player", key: Some("⌘N"), run: |s| s.add_player_here() },
    Command { id: "fantasy.drop-player", name: "Drop Player", key: Some("⌫"), run: |s| s.drop_focused() },
    Command { id: "fantasy.matchup.back", name: "Back to Your Matchup", key: Some("Esc"), run: |s| s.close_other_matchup() },
    Command { id: "fantasy.matchup.refresh", name: "Refresh Matchup", key: Some("⌘R"), run: refresh_matchup },
    Command { id: "fantasy.day.previous", name: "Previous Day", key: Some("["), run: |s| step_day(s, false) },
    Command { id: "fantasy.day.next", name: "Next Day", key: Some("]"), run: |s| step_day(s, true) },
    Command { id: "fantasy.league.overview", name: "League Overview", key: Some("⌥1"), run: |s| league_tab(s, LeagueTab::Overview) },
    Command { id: "fantasy.league.activity", name: "League Activity", key: Some("⌥2"), run: |s| league_tab(s, LeagueTab::Activity) },
    Command { id: "fantasy.league.what-if", name: "What-if Standings", key: Some("⌥3"), run: |s| league_tab(s, LeagueTab::WhatIf) },
    Command { id: "fantasy.league.history", name: "League History", key: Some("⌥4"), run: |s| league_tab(s, LeagueTab::History) },
    Command { id: "fantasy.league.refresh", name: "Refresh League", key: Some("⌘R"), run: refresh_league },
    Command { id: "fantasy.bid.raise", name: "Raise Bid", key: Some("↑"), run: |s| bid(s, 1) },
    Command { id: "fantasy.bid.lower", name: "Lower Bid", key: Some("↓"), run: |s| bid(s, -1) },
    Command { id: "who-has.pass", name: "Pass on Who Has?", key: Some("Esc"), run: close_who_has },
    Command { id: "who-has.done", name: "Close Who Has?", key: Some("Return"), run: close_who_has },
];

pub fn command(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// Run a command by id. Whether it applied.
pub fn run(s: &mut State, id: &str) -> bool {
    command(id).is_some_and(|c| (c.run)(s))
}

/// Where a command's keycap badge goes once the shared keymap draws them (nothing yet). Fixed
/// to the trailing edge so a badge never moves the label.
pub fn badge_slot(_id: &str) -> Option<El> {
    None
}

/// A key bound to a command: its name as the label, the badge slot after it.
fn command_key(key: impl Into<String>, id: &'static str, label: &str, k: Sig) -> El {
    command_key_on(key, id, label, true, k)
}

/// `command_key` that's off (dimmed, out of the Tab order) when `on` is false.
fn command_key_on(key: impl Into<String>, id: &'static str, label: &str, on: bool, k: Sig) -> El {
    let name = command(id).map(|c| c.name).unwrap_or(label);
    let mut r = row()
        .key(key.into())
        .role("button")
        .label(name.to_string())
        .focusable(on)
        .disabled(!on)
        .press_on_return()
        .gap(6.0)
        .center_y()
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(text(label.to_string()).font(LABEL).color(if on { k.fg } else { k.muted }))
        .on_press(move |s: &mut State| {
            run(s, id);
        });
    if let Some(b) = badge_slot(id) {
        r = r.child(b);
    }
    r
}

fn refresh_matchup(s: &mut State) -> bool {
    let Some(id) = s.matchup_sel.clone() else { return false };
    s.refresh_matchup(&id);
    true
}

fn refresh_league(s: &mut State) -> bool {
    let Some(id) = s.league.as_ref().map(|(id, _)| id.clone()) else { return false };
    s.refresh_league_tab(&id);
    true
}

fn league_tab(s: &mut State, tab: LeagueTab) -> bool {
    let Some(id) = s.league.as_ref().map(|(id, _)| id.clone()) else { return false };
    if tab == LeagueTab::WhatIf && !s.league.as_ref().and_then(|(_, l)| l.ready()).is_some_and(|pg| what_if_applies(&pg.league)) {
        return false;
    }
    s.select_league_tab(&id, tab);
    true
}

fn bid(s: &mut State, by: i64) -> bool {
    if !matches!(s.move_sheet.as_ref().map(|m| &m.draft), Some(MoveDraft::Claim { .. })) {
        return false;
    }
    s.step_bid(by);
    true
}

fn close_who_has(s: &mut State) -> bool {
    if !s.fx.who_has.showing() {
        return false;
    }
    s.close_who_has();
    true
}

/// The days of the Matchup in the pane, and step through them.
fn step_day(s: &mut State, forward: bool) -> bool {
    let Some(id) = s.matchup_sel.clone() else { return false };
    let days = matchup_in_view(s, &id).and_then(|m| m.days.clone()).unwrap_or_default();
    if days.is_empty() || !matchup_in_view(s, &id).is_some_and(|m| m.categories.is_some()) {
        return false;
    }
    s.step_day(&id, &days, forward)
}

// ---------------------------------------------------------------- Shared bits

fn find_league<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    if let Some(l) = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == id)) {
        return Some(l);
    }
    match &s.league {
        Some((_, Load::Ready(pg))) if pg.league.id == id => Some(&pg.league),
        _ => None,
    }
}

/// The Matchup the pane shows: another one when open and read, else the Viewer's.
pub fn matchup_in_view<'a>(s: &'a State, id: &str) -> Option<&'a Matchup> {
    match s.fx.leagues.get(id).and_then(|e| e.other.as_ref()) {
        Some((_, Load::Ready(m))) => Some(m),
        Some(_) => None,
        None => find_league(s, id)?.matchup.as_ref(),
    }
}

pub fn what_if_applies(l: &FantasyLeague) -> bool {
    l.sport == "football" && l.matchup.as_ref().is_none_or(|m| m.categories.is_none())
}

fn record(w: i64, l: i64, t: i64) -> String {
    if t > 0 { format!("{w}-{l}-{t}") } else { format!("{w}-{l}") }
}

fn local(iso: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|t| t.with_timezone(&chrono::Local))
}

/// A focusable row in a list: Return or Space presses it; arrows move along the list.
fn list_row(key: String, label: String, k: Sig) -> El {
    col().key(key).role("listitem").label(label).focusable(true).w_full().min_w(0.0).gap(4.0).px(12.0).py(10.0).focus_fill(k.well)
}

/// A table's column header: Return (or a click) sorts by it, again flips.
fn header_cell(key: String, label: &str, sort: Option<Sort>, col: usize, width: Option<f32>, k: Sig) -> El {
    let arrow = match sort {
        Some(s) if s.col == col => {
            if s.desc {
                " ↓"
            } else {
                " ↑"
            }
        }
        _ => "",
    };
    let state = match sort {
        Some(s) if s.col == col => {
            if s.desc {
                ", sorted descending"
            } else {
                ", sorted ascending"
            }
        }
        _ => "",
    };
    let t = text(format!("{label}{arrow}"))
        .key(key)
        .role("columnheader")
        .label(format!("{label}{state}"))
        .focusable(true)
        .press_on_return()
        .font(LABEL_LIGHT)
        .color(if arrow.is_empty() { k.muted } else { k.fg })
        .py(6.0);
    match width {
        Some(w) => t.w(w),
        None => t.w(0.0).grow(1.0).min_w(0.0),
    }
}

fn cell(t: String, w: f32, font: rune::TextStyle, color: Color) -> El {
    text(t).font(font).color(color).w(w).truncate()
}

// ---------------------------------------------------------------- League page tabs

/// The league page's tabs: Overview, Activity, What-if (football points), History.
pub fn league_tabs(s: &State, l: &FantasyLeague, k: Sig) -> El {
    let cur = s.fx.leagues.get(&l.id).map(|e| e.tab).unwrap_or_default();
    let mut tabs = row().key("league-tabs").role("tablist").label("League sections").focus_group().focus_follows().gap(4.0).w_full();
    for tab in LeagueTab::ALL {
        if tab == LeagueTab::WhatIf && !what_if_applies(l) {
            continue;
        }
        let on = tab == cur;
        let id = command_id(tab);
        let mut t = row()
            .key(format!("league-tab-{}", tab.slug()))
            .role("tab")
            .label(command(id).map(|c| c.name).unwrap_or(tab.label()).to_string())
            .checked(on)
            .focus_selected(on)
            .focusable(true)
            .press_on_return()
            .gap(6.0)
            .center_y()
            .px(10.0)
            .py(7.0)
            .radius(9.0)
            .fill(if on { k.well } else { k.bg })
            .child(text(tab.label()).font(LABEL).color(if on { k.fg } else { k.muted }))
            .on_press(move |s: &mut State| {
                run(s, id);
            });
        if let Some(b) = badge_slot(id) {
            t = t.child(b);
        }
        tabs = tabs.child(t);
    }
    tabs
}

fn command_id(tab: LeagueTab) -> &'static str {
    match tab {
        LeagueTab::Overview => "fantasy.league.overview",
        LeagueTab::Activity => "fantasy.league.activity",
        LeagueTab::WhatIf => "fantasy.league.what-if",
        LeagueTab::History => "fantasy.league.history",
    }
}

/// The open tab's body (None: Overview, which the league page draws itself).
pub fn league_tab_body(s: &State, l: &FantasyLeague, k: Sig) -> Option<El> {
    let e = s.fx.leagues.get(&l.id)?;
    let mine = l.matchup.as_ref().and_then(|m| m.mine.team_id);
    let refresh = command_key("league-refresh", "fantasy.league.refresh", "REFRESH", k);
    let (title, body) = match e.tab {
        LeagueTab::Overview => return None,
        LeagueTab::Activity => ("ACTIVITY", load_then(&e.activity, k, |a| activity(a, mine, k))),
        LeagueTab::WhatIf => (
            "WHAT-IF STANDINGS",
            load_then(&e.what_if, k, |w| match w {
                Some(w) => what_if(&l.id, w, e, mine, k),
                None => note("What-if standings are for football points leagues.", k),
            }),
        ),
        LeagueTab::History => (
            "HISTORY",
            load_then(&e.history, k, |h| match h {
                Some(h) if !h.seasons.is_empty() => history(&l.id, h, e, k),
                _ => note("No seasons to look back on yet.", k),
            }),
        ),
    };
    Some(
        col()
            .key(format!("league-{}", e.tab.slug()))
            .w_full()
            .gap(10.0)
            .child(row().w_full().center_y().justify_between().child(section(title.into(), k).mt(0.0)).child(refresh))
            .child(body),
    )
}

fn load_then<T>(load: &Load<T>, k: Sig, f: impl FnOnce(&T) -> El) -> El {
    match load {
        Load::Ready(v) => f(v),
        other => loading_or_error(other, k).unwrap_or_else(|| text("")),
    }
}

fn note(t: &str, k: Sig) -> El {
    wrapping(t.to_string()).key("extras-note").font(SMALL).color(k.muted).padding(16.0).radius(12.0).fill(k.well)
}

// ---------------------------------------------------------------- Activity

const KIND: [(&str, &str); 5] =
    [("add", "Added"), ("drop", "Dropped"), ("add_drop", "Added & dropped"), ("waiver", "Waiver claim"), ("trade", "Trade")];

fn kind_label(kind: &str) -> &str {
    KIND.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v).unwrap_or(kind)
}

/// A trade by who it sends Players to (the web's `tradeSides`): each team with its haul.
pub fn trade_sides(e: &ActivityEntry) -> Vec<(Option<i64>, Vec<&ActivityItem>)> {
    let mut order: Vec<i64> = e.team_ids.clone();
    for i in &e.items {
        if let Some(t) = i.to_team_id
            && !order.contains(&t)
        {
            order.push(t);
        }
    }
    let mut out: Vec<(Option<i64>, Vec<&ActivityItem>)> = order
        .into_iter()
        .map(|t| (Some(t), e.items.iter().filter(|i| i.to_team_id == Some(t)).collect::<Vec<_>>()))
        .filter(|(_, items)| !items.is_empty())
        .collect();
    let nowhere: Vec<&ActivityItem> = e.items.iter().filter(|i| i.to_team_id.is_none()).collect();
    if !nowhere.is_empty() {
        out.push((None, nowhere));
    }
    out
}

fn activity(a: &LeagueActivity, mine: Option<i64>, k: Sig) -> El {
    if a.entries.is_empty() {
        return note("No moves yet this season.", k);
    }
    let names: HashMap<i64, &str> = a.teams.iter().map(|t| (t.team_id, t.name.as_str())).collect();
    let team = |id: Option<i64>| match id {
        None => "Free agency".to_string(),
        Some(i) => names.get(&i).map(|n| n.to_string()).unwrap_or_else(|| format!("Team {i}")),
    };
    let mut out = col().key("activity").role("list").label("League activity").focus_group().w_full().gap(6.0);
    let mut last_day = String::new();
    for e in &a.entries {
        let when = local(&e.at);
        let day = when.map(|t| t.format("%a, %b %-d").to_string()).unwrap_or_default();
        if day != last_day {
            out = out.child(text(day.to_uppercase()).font(LABEL_LIGHT).color(k.muted).mt(6.0));
            last_day = day;
        }
        let who = if e.kind == "trade" {
            e.team_ids.iter().map(|t| team(Some(*t))).collect::<Vec<_>>().join(" ⇄ ")
        } else {
            team(e.team_ids.first().copied())
        };
        let meta = format!(
            "{}{}{}",
            kind_label(&e.kind).to_uppercase(),
            e.bid.filter(|b| *b > 0).map(|b| format!(" · ${b}")).unwrap_or_default(),
            when.map(|t| format!(" · {}", t.format("%-I:%M %p"))).unwrap_or_default()
        );
        let players: Vec<String> =
            e.items.iter().map(|i| format!("{} {}", if i.action == "add" { "added" } else { "dropped" }, i.player.name)).collect();
        let mut r = list_row(format!("activity-{}", e.id), format!("{who}: {}, {}", kind_label(&e.kind), players.join(", ")), k)
            .radius(12.0)
            .fill(if mine.is_some_and(|m| e.team_ids.contains(&m)) { k.well } else { k.surface })
            .border(1.0, k.border)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(text(who).font(BODY_BOLD).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                    .child(text(meta).font(LABEL_LIGHT).color(k.muted)),
            );
        if e.kind == "trade" {
            for (to, items) in trade_sides(e) {
                let mut side = col().gap(2.0).child(text(format!("TO {}", team(to).to_uppercase())).font(LABEL_LIGHT).color(k.muted));
                for i in items {
                    side = side.child(item_line(i, false, k));
                }
                r = r.child(side);
            }
        } else {
            for i in &e.items {
                r = r.child(item_line(i, true, k));
            }
        }
        if let Some(claims) = e.claims.as_ref().filter(|c| c.len() > 1) {
            let mut c = col().gap(2.0).pt(2.0).child(
                text(format!("{} OTHER {}", claims.len() - 1, if claims.len() == 2 { "CLAIM" } else { "CLAIMS" }))
                    .font(LABEL_LIGHT)
                    .color(k.muted),
            );
            for cl in claims {
                c = c.child(
                    row()
                        .gap(8.0)
                        .child(
                            text(team(Some(cl.team_id)))
                                .font(if cl.won { BODY_BOLD } else { SMALL })
                                .color(if cl.won { k.fg } else { k.muted })
                                .w(0.0)
                                .grow(1.0)
                                .truncate(),
                        )
                        .child(text(cl.bid.map(|b| format!("${b}")).unwrap_or_default()).font(LABEL).color(k.fg).w(44.0))
                        .child(
                            text(if cl.won { "● WON" } else { "○ LOST" })
                                .font(LABEL_LIGHT)
                                .color(if cl.won { k.fg } else { k.muted })
                                .w(56.0),
                        ),
                );
            }
            r = r.child(c);
        }
        out = out.child(r);
    }
    out
}

fn item_line(i: &ActivityItem, marked: bool, k: Sig) -> El {
    let add = i.action == "add";
    let mut r = row().gap(8.0).center_y().min_w(0.0);
    if marked {
        r = r.child(text(if add { "+" } else { "−" }).font(BODY_BOLD).color(if add { k.fg } else { k.muted }).w(12.0));
    }
    r.child(text(i.player.name.clone()).font(SMALL).color(k.fg).truncate().shrink().min_w(0.0))
        .child(text(i.player.team_abbrev.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
}

// ---------------------------------------------------------------- What-if

const WHAT_IF_COLS: [(&str, Option<f32>); 5] =
    [("TEAM", None), ("WHAT IF", Some(78.0)), ("ACTUAL", Some(58.0)), ("BENCH", Some(58.0)), ("FLIPS", Some(96.0))];

pub fn sorted_what_if(w: &LeagueWhatIf, sort: Option<Sort>) -> Vec<&crate::api::fantasy_extras::WhatIfRow> {
    let mut rows: Vec<_> = w.rows.iter().collect();
    if let Some(s) = sort {
        rows.sort_by(|a, b| {
            let o = match s.col {
                0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                1 => (a.what_if_wins, -a.what_if_losses).cmp(&(b.what_if_wins, -b.what_if_losses)),
                2 => (a.wins, -a.losses).cmp(&(b.wins, -b.losses)),
                3 => a.bench_left.total_cmp(&b.bench_left),
                _ => (a.flips, a.one_move_flips).cmp(&(b.flips, b.one_move_flips)),
            };
            if s.desc { o.reverse() } else { o }
        });
    }
    rows
}

fn what_if(id: &str, w: &LeagueWhatIf, e: &LeagueExtras, mine: Option<i64>, k: Sig) -> El {
    if w.rows.is_empty() {
        return note("What-if standings show once a week of the season is finished.", k);
    }
    let mut head = row()
        .key("what-if-head")
        .role("row")
        .focus_group()
        .w_full()
        .gap(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
        .child(text("#").font(LABEL_LIGHT).color(k.muted).w(18.0));
    for (i, (label, width)) in WHAT_IF_COLS.iter().enumerate() {
        let id = id.to_string();
        head = head.child(
            header_cell(format!("what-if-col-{i}"), label, e.what_if_sort, i, *width, k)
                .on_press(move |s: &mut State| s.sort_what_if(&id, i)),
        );
    }
    let mut rows = col().key("what-if-rows").role("list").label("What-if standings").focus_group().w_full();
    for (i, r) in sorted_what_if(w, e.what_if_sort).into_iter().enumerate() {
        let me = Some(r.team_id) == mine;
        let gained = r.what_if_wins - r.wins;
        let label = format!(
            "{}: what if {}, actual {}, {:.1} bench points, {} flips",
            r.name,
            record(r.what_if_wins, r.what_if_losses, r.what_if_ties),
            record(r.wins, r.losses, r.ties),
            r.bench_left,
            r.flips
        );
        let ink = if me { k.fg } else { k.notable };
        rows = rows.child(
            row()
                .key(format!("what-if-{}", r.team_id))
                .role("listitem")
                .label(label)
                .focusable(true)
                .focus_fill(k.well)
                .w_full()
                .gap(6.0)
                .py(8.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(cell(format!("{}", i + 1), 18.0, LABEL, k.muted))
                .child(text(r.name.clone()).font(if me { BODY_BOLD } else { SMALL }).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0))
                .child(cell(
                    format!(
                        "{}{}",
                        record(r.what_if_wins, r.what_if_losses, r.what_if_ties),
                        if gained > 0 { format!(" +{gained}") } else { String::new() }
                    ),
                    78.0,
                    LABEL,
                    k.fg,
                ))
                .child(cell(record(r.wins, r.losses, r.ties), 58.0, LABEL_LIGHT, k.muted))
                .child(cell(format!("{:.1}", r.bench_left), 58.0, LABEL, ink))
                .child(cell(
                    format!(
                        "{}{}",
                        r.flips,
                        if r.one_move_flips > 0 { format!(" ({} BY 1 SWAP)", r.one_move_flips) } else { String::new() }
                    ),
                    96.0,
                    LABEL_LIGHT,
                    ink,
                )),
        );
    }
    col().w_full().gap(8.0).child(card(k).key("what-if").gap(0.0).py(8.0).child(head).child(rows)).child(
        wrapping(format!(
            "Each team’s record with its best lineup every week, against its opponents’ real scores ({} finished weeks). Bench: points those lineups would have added. Flips: losses they would have won.",
            w.weeks
        ))
        .font(LABEL_LIGHT)
        .color(k.muted),
    )
}

// ---------------------------------------------------------------- History

const MANAGER_COLS: [(&str, Option<f32>); 5] =
    [("MANAGER", None), ("YRS", Some(34.0)), ("RECORD", Some(64.0)), ("PLAYOFFS", Some(64.0)), ("TITLES", Some(48.0))];

pub fn sorted_managers(h: &LeagueHistory, sort: Option<Sort>) -> Vec<&ManagerRow> {
    let mut rows: Vec<&ManagerRow> = h.managers.iter().collect();
    if let Some(s) = sort {
        let pct = |m: &ManagerRow| {
            let games = (m.wins + m.losses + m.ties).max(1) as f64;
            (m.wins as f64 + m.ties as f64 / 2.0) / games
        };
        rows.sort_by(|a, b| {
            let o = match s.col {
                0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                1 => a.seasons.cmp(&b.seasons),
                2 => pct(a).total_cmp(&pct(b)),
                3 => (a.playoffs, a.playoff_wins).cmp(&(b.playoffs, b.playoff_wins)),
                _ => (a.titles, a.finals).cmp(&(b.titles, b.finals)),
            };
            if s.desc { o.reverse() } else { o }
        });
    }
    rows
}

fn history(id: &str, h: &LeagueHistory, e: &LeagueExtras, k: Sig) -> El {
    let span = match (h.seasons.last(), h.seasons.first()) {
        (Some(a), Some(b)) if a != b => format!("{a}–{b}"),
        (Some(a), _) => a.to_string(),
        _ => String::new(),
    };
    let mut head = format!("{} SEASONS · {span}", h.seasons.len());
    if !h.missing.is_empty() {
        head.push_str(&format!(
            " · COULDN’T READ {}; TRIED AGAIN NEXT TIME",
            h.missing.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(", ")
        ));
    }
    let mut c = col().key("history").w_full().gap(10.0).child(wrapping(head).font(LABEL_LIGHT).color(k.muted));

    // Champions.
    let mut champs = col().key("champions").role("list").label("Champions").focus_group().w_full();
    for ch in &h.champions {
        let (line, sub) = match &ch.champion {
            Some(w) => (
                format!("{} · {}", w.team, w.manager),
                ch.runner_up.as_ref().map(|r| format!("over {} · {}", r.team, r.manager)).unwrap_or_default(),
            ),
            None => ((if ch.complete { "No champion recorded" } else { "In progress" }).to_string(), String::new()),
        };
        champs = champs.child(
            row()
                .key(format!("champion-{}", ch.season))
                .role("listitem")
                .label(format!("{}: {line} {sub}", ch.season))
                .focusable(true)
                .focus_fill(k.well)
                .w_full()
                .gap(10.0)
                .py(7.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(cell(ch.season.to_string(), 40.0, LABEL, k.muted))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(line)
                                .font(if ch.mine { BODY_BOLD } else { SMALL })
                                .color(if ch.champion.is_some() { k.fg } else { k.muted })
                                .truncate(),
                        )
                        .child(text(sub).font(LABEL_LIGHT).color(k.muted).truncate()),
                )
                .child(text(if ch.mine { "★ YOU" } else { "" }).font(LABEL).color(signal())),
        );
    }
    c = c.child(section("CHAMPIONS".into(), k)).child(card(k).gap(0.0).py(6.0).child(champs));

    // All-time, sortable.
    let mut thead = row().key("managers-head").role("row").focus_group().w_full().gap(6.0).border_sides([0.0, 0.0, 1.0, 0.0], k.border);
    for (i, (label, width)) in MANAGER_COLS.iter().enumerate() {
        let id = id.to_string();
        thead = thead.child(
            header_cell(format!("managers-col-{i}"), label, e.managers_sort, i, *width, k)
                .on_press(move |s: &mut State| s.sort_managers(&id, i)),
        );
    }
    let mut rows = col().key("managers").role("list").label("All-time records").focus_group().w_full();
    for m in sorted_managers(h, e.managers_sort) {
        let ink = if m.mine { k.fg } else { k.notable };
        rows = rows.child(
            row()
                .key(format!("manager-{}", m.id))
                .role("listitem")
                .label(format!(
                    "{}: {} seasons, {}, playoffs {} times ({}), {} titles",
                    m.name,
                    m.seasons,
                    record(m.wins, m.losses, m.ties),
                    m.playoffs,
                    record(m.playoff_wins, m.playoff_losses, 0),
                    m.titles
                ))
                .focusable(true)
                .focus_fill(k.well)
                .w_full()
                .gap(6.0)
                .py(7.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(text(m.name.clone()).font(if m.mine { BODY_BOLD } else { SMALL }).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0))
                .child(cell(m.seasons.to_string(), 34.0, LABEL_LIGHT, k.muted))
                .child(cell(record(m.wins, m.losses, m.ties), 64.0, LABEL, ink))
                .child(cell(format!("{} ({})", m.playoffs, record(m.playoff_wins, m.playoff_losses, 0)), 64.0, LABEL_LIGHT, ink))
                .child(cell(
                    if m.titles > 0 { "★".repeat(m.titles.clamp(0, 5) as usize) } else { "—".into() },
                    48.0,
                    LABEL,
                    if m.titles > 0 { signal() } else { k.muted },
                )),
        );
    }
    c = c.child(section("ALL-TIME".into(), k)).child(card(k).gap(0.0).py(6.0).child(thead).child(rows));

    // Head-to-head.
    if !h.rivals.is_empty() {
        let mut rivals = col().key("rivals").role("list").label("Your head-to-head").focus_group().w_full();
        for r in &h.rivals {
            let won = r.last.mine > r.last.theirs;
            let last = format!(
                "LAST: {} {} {} {}–{}",
                r.last.season,
                if r.last.bracket == "regular" { format!("WK {}", r.last.period) } else { r.last.bracket.to_uppercase() },
                if won {
                    "W"
                } else if r.last.mine < r.last.theirs {
                    "L"
                } else {
                    "T"
                },
                if r.last.points { format!("{:.1}", r.last.mine) } else { num(r.last.mine) },
                if r.last.points { format!("{:.1}", r.last.theirs) } else { num(r.last.theirs) },
            );
            let playoffs = if r.playoff_wins + r.playoff_losses > 0 {
                format!(" · PLAYOFFS {}", record(r.playoff_wins, r.playoff_losses, 0))
            } else {
                String::new()
            };
            rivals = rivals.child(
                row()
                    .key(format!("rival-{}", r.id))
                    .role("listitem")
                    .label(format!("{}: you're {}{}. {}", r.name, record(r.wins, r.losses, r.ties), playoffs, last))
                    .focusable(true)
                    .focus_fill(k.well)
                    .w_full()
                    .gap(10.0)
                    .py(7.0)
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                    .child(
                        col()
                            .w(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(r.name.clone()).font(SMALL).color(k.fg).truncate())
                            .child(text(last).font(LABEL_LIGHT).color(k.muted).truncate()),
                    )
                    .child(text(format!("{}{playoffs}", record(r.wins, r.losses, r.ties))).font(LABEL).color(k.fg)),
            );
        }
        c = c.child(section("YOUR HEAD-TO-HEAD".into(), k)).child(card(k).gap(0.0).py(6.0).child(rivals));
    }

    // Records.
    if let Some(rec) = &h.records {
        let one = |key: &'static str, title: &str, r: &ScoreRecord, k: Sig| {
            let margin = (r.score - r.opponent_score).abs();
            let line = match key {
                "record-blowout" | "record-closest" => format!("BY {:.2}", margin).trim_end_matches('0').trim_end_matches('.').to_string(),
                _ => format!("{:.1}", r.score),
            };
            card(k)
                .key(key)
                .role("group")
                .label(format!(
                    "{title}: {} ({}), {:.1} to {:.1} against {}, {} week {}",
                    r.team, r.manager, r.score, r.opponent_score, r.opponent, r.season, r.period
                ))
                .focusable(true)
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title.to_uppercase()).font(LABEL_LIGHT).color(k.muted))
                .child(text(line).font(NUM_SM).color(k.fg))
                .child(text(format!("{} · {}", r.team, r.manager)).font(SMALL).color(k.fg).truncate())
                .child(
                    text(format!("{:.1}–{:.1} VS {} · {} WK {}", r.score, r.opponent_score, r.opponent.to_uppercase(), r.season, r.period))
                        .font(LABEL_LIGHT)
                        .color(k.muted)
                        .truncate(),
                )
        };
        c = c
            .child(section("RECORDS".into(), k))
            .child(row().w_full().gap(10.0).child(one("record-highest", "Highest score", &rec.highest, k)).child(one(
                "record-lowest",
                "Lowest score",
                &rec.lowest,
                k,
            )))
            .child(row().w_full().gap(10.0).child(one("record-blowout", "Biggest blowout", &rec.blowout, k)).child(one(
                "record-closest",
                "Closest game",
                &rec.closest,
                k,
            )));
    }
    c
}

// ---------------------------------------------------------------- Race

/// One side's score as steps: flat until it changes (the web's `raceSteps`).
pub fn race_steps(points: &[RacePoint], mine: bool) -> Vec<(i64, f64)> {
    let mut out: Vec<(i64, f64)> = vec![];
    for p in points {
        let t = crate::notify::epoch_ms(&p.at);
        let y = if mine { p.mine } else { p.opponent };
        if let Some(&(_, prev)) = out.last()
            && prev != y
        {
            out.push((t, prev));
        }
        out.push((t, y));
    }
    out
}

/// Times the lead changed hands (ties don't count as a change).
pub fn lead_changes(points: &[RacePoint]) -> usize {
    let mut leader = 0i8;
    let mut n = 0;
    for p in points {
        let now = if p.mine > p.opponent {
            1
        } else if p.mine < p.opponent {
            -1
        } else {
            0
        };
        if now != 0 {
            if leader != 0 && now != leader {
                n += 1;
            }
            leader = now;
        }
    }
    n
}

/// The race's time axis: real time while games are on, each quiet stretch longer than three
/// hours (overnight, between a Thursday game and Sunday) squeezed to a sliver. Maps each time in
/// `times` to 0…1, and gives the breaks' positions.
pub fn race_axis(times: &[i64]) -> (Vec<(i64, f64)>, Vec<f64>) {
    const GAP_MS: i64 = 3 * 3_600_000;
    let mut ts: Vec<i64> = times.to_vec();
    ts.sort_unstable();
    ts.dedup();
    if ts.len() < 2 {
        return (ts.into_iter().map(|t| (t, 0.0)).collect(), vec![]);
    }
    let active: i64 = ts.windows(2).map(|w| w[1] - w[0]).filter(|d| *d <= GAP_MS).sum();
    let sliver = (active.max(GAP_MS) as f64 * 0.04).max(1.0);
    let mut at = vec![(ts[0], 0.0)];
    let mut breaks = vec![];
    let mut x = 0.0;
    for w in ts.windows(2) {
        let d = w[1] - w[0];
        if d > GAP_MS {
            breaks.push(x + sliver / 2.0);
            x += sliver;
        } else {
            x += d as f64;
        }
        at.push((w[1], x));
    }
    let total = x.max(1.0);
    (at.into_iter().map(|(t, x)| (t, x / total)).collect(), breaks.into_iter().map(|b| b / total).collect())
}

/// The race chart (points leagues): both sides' score over the period as step lines, each
/// side's projection a faint dashed rule, the Viewer's in signal orange.
pub fn race_card(s: &State, id: &str, m: &Matchup, k: Sig) -> Option<El> {
    let o = m.opponent.as_ref()?;
    if !points_league(&m.scoring_type) {
        return None;
    }
    let load = &s.fx.leagues.get(id)?.race;
    let mut points: Vec<RacePoint> = match load {
        Load::Ready(p) => p.clone(),
        Load::Loading => return Some(card(k).key("race").child(text("RACE · LOADING…").font(LABEL_LIGHT).color(k.muted))),
        _ => return None,
    };
    // The race so far ends at the score the sheet shows now.
    if points.last().is_none_or(|l| l.mine != m.mine.score || l.opponent != o.score) {
        points.push(RacePoint { at: chrono::Utc::now().to_rfc3339(), mine: m.mine.score, opponent: o.score });
    }
    if points.len() < 2 {
        return None;
    }
    let mine = race_steps(&points, true);
    let theirs = race_steps(&points, false);
    let times: Vec<i64> = mine.iter().chain(theirs.iter()).map(|p| p.0).collect();
    let (axis, breaks) = race_axis(&times);
    let axis: HashMap<i64, f64> = axis.into_iter().collect();
    let top = [m.mine.score, o.score, m.mine.projected.unwrap_or(0.0), o.projected.unwrap_or(0.0)].into_iter().fold(1.0, f64::max) * 1.08;
    let (me_c, them_c, rule) = (signal(), k.muted, k.border);
    let (proj_me, proj_them) = (m.mine.projected, o.projected);
    let chart = canvas_with(move |[w, h], _| {
        let x = |t: i64| (axis.get(&t).copied().unwrap_or(1.0) * w as f64) as f32;
        let y = |v: f64| (h as f64 - v / top * h as f64) as f32;
        let mut shape = Shape::new().line([0.0, h - 0.5], [w, h - 0.5], 1.0, LineCap::Butt, rule);
        // A quiet stretch squeezed out of the axis: a faint break.
        for b in &breaks {
            let bx = (*b * w as f64) as f32;
            let mut yy = 0.0;
            while yy < h {
                shape = shape.line([bx, yy], [bx, (yy + 3.0).min(h)], 1.0, LineCap::Butt, rule);
                yy += 6.0;
            }
        }
        for (p, c) in [(proj_me, me_c), (proj_them, them_c)] {
            if let Some(v) = p {
                let yy = y(v);
                let mut xx = 0.0;
                while xx < w {
                    shape = shape.line([xx, yy], [(xx + 4.0).min(w), yy], 1.0, LineCap::Butt, c.alpha(0.45));
                    xx += 8.0;
                }
            }
        }
        let line = |v: &[(i64, f64)]| v.iter().map(|(t, s)| [x(*t), y(*s)]).collect::<Vec<[f32; 2]>>();
        shape = shape.stroke(line(&theirs), 2.0, them_c).stroke(line(&mine), 2.5, me_c);
        if let Some(&(t, v)) = mine.last() {
            shape = shape.rounded_rect([x(t) - 3.5, y(v) - 3.5, 7.0, 7.0], 3.5, me_c);
        }
        shape
    });
    let lead = m.mine.score - o.score;
    let changes = lead_changes(&points);
    let summary = if lead > 0.0 {
        format!("You lead by {}", num((lead * 10.0).round() / 10.0))
    } else if lead < 0.0 {
        format!("{} leads by {}", o.name, num((-lead * 10.0).round() / 10.0))
    } else {
        "All square".into()
    };
    let changes_text = match changes {
        0 => "no lead changes".to_string(),
        1 => "1 lead change".to_string(),
        n => format!("{n} lead changes"),
    };
    let span = match (local(&points[0].at), local(&points[points.len() - 1].at)) {
        (Some(a), Some(b)) => format!("{} – {}", a.format("%a %-I:%M %p"), b.format("%a %-I:%M %p")),
        _ => String::new(),
    };
    let legend = |c: Color, name: &str, score: f64| {
        row()
            .gap(6.0)
            .center_y()
            .child(el().size(10.0, 3.0).radius(1.5).fill(c))
            .child(text(format!("{} {}", name.to_uppercase(), num(score))).font(LABEL_LIGHT).color(k.fg))
    };
    Some(
        card(k)
            .key("race")
            .role("img")
            .label(format!("Race: {summary}, {changes_text}. You {}, {} {}.", num(m.mine.score), o.name, num(o.score)))
            .focusable(true)
            .child(row().w_full().justify_between().center_y().child(text("RACE").font(LABEL).color(k.muted)).child(
                text(format!("{summary} · {changes_text}").to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate().shrink().min_w(0.0),
            ))
            .child(chart.w_full().h(96.0))
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(legend(me_c, "You", m.mine.score))
                    .child(legend(them_c, &o.abbrev, o.score))
                    .child(row().grow(1.0))
                    .child(text(span).font(LABEL_LIGHT).color(k.muted)),
            ),
    )
}

// ---------------------------------------------------------------- Category day-by-day

/// ‹ WHOLE MATCHUP › / ‹ DAY 3 OF 7 ›: a category Matchup's days, stepped with [ and ].
pub fn day_stepper(s: &State, id: &str, m: &Matchup, k: Sig) -> Option<El> {
    m.categories.as_ref()?;
    let days = m.days.as_ref().filter(|d| !d.is_empty())?;
    let cur = s.fx.leagues.get(id).and_then(|e| e.day);
    let idx = cur.and_then(|d| days.iter().position(|x| *x == d));
    let label = match idx {
        Some(i) => format!("DAY {} OF {}{}", i + 1, days.len(), if Some(&days[i]) == m.scoring_period.as_ref() { " · TODAY" } else { "" }),
        None => "WHOLE MATCHUP".into(),
    };
    let can_back = cur.is_some();
    let can_fwd = idx.is_none_or(|i| i + 1 < days.len());
    let arrow = |key: &'static str, glyph: &str, id: &'static str, on: bool| command_key_on(key, id, glyph, on, k);
    Some(
        row()
            .key("day-stepper")
            .role("toolbar")
            .label("Matchup days")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(arrow("day-prev", "‹", "fantasy.day.previous", can_back))
            .child(text(label.clone()).key("day-label").role("status").label(label).font(LABEL).color(k.fg).w(0.0).grow(1.0).center())
            .child(arrow("day-next", "›", "fantasy.day.next", can_fwd)),
    )
}

/// One category's line: mine, the label, theirs (the leader's side in ink).
pub fn category_rows(cats: &[CategoryResult], k: Sig) -> El {
    let mut c = col().key("categories").role("list").label("Categories").w_full().gap(4.0);
    for cat in cats {
        let lead = cat.leader.as_deref();
        let who = match lead {
            Some("mine") => "you lead",
            Some("opponent") => "they lead",
            Some("tie") => "tied",
            _ => "no stats yet",
        };
        c = c.child(
            row()
                .role("listitem")
                .label(format!("{}: {} to {}, {who}", cat.label, cat.mine, cat.opponent))
                .w_full()
                .justify_between()
                .child(text(cat.mine.clone()).font(LABEL).color(if lead == Some("mine") { k.fg } else { k.muted }).w(64.0))
                .child(text(cat.label.clone()).font(LABEL_LIGHT).color(k.muted))
                .child(
                    text(cat.opponent.clone()).font(LABEL).color(if lead == Some("opponent") { k.fg } else { k.muted }).w(64.0).items_end(),
                ),
        );
    }
    c
}

/// A day's categories and lineups, or what's loading.
pub fn day_body(s: &State, id: &str, sport: &str, k: Sig) -> Option<El> {
    let e = s.fx.leagues.get(id)?;
    let d = e.day?;
    let body = match e.day_load(d) {
        Some(Load::Ready(Some(day))) => {
            let mine: Vec<_> = day.mine.iter().collect();
            let theirs: Vec<_> = day.opponent.iter().flatten().collect();
            let (mine_on, mine_bench): (Vec<_>, Vec<_>) = mine.into_iter().partition(|p| p.starter);
            let (theirs_on, theirs_bench): (Vec<_>, Vec<_>) = theirs.into_iter().partition(|p| p.starter);
            let mut c = col()
                .w_full()
                .gap(12.0)
                .child(category_rows(&day.categories, k))
                .child(section("STARTERS".into(), k))
                .child(super::fantasy::mirrored(s, sport, &mine_on, &theirs_on, k));
            if !mine_bench.is_empty() || !theirs_bench.is_empty() {
                c = c.child(section("BENCH".into(), k)).child(super::fantasy::mirrored(s, sport, &mine_bench, &theirs_bench, k));
            }
            c
        }
        Some(Load::Ready(None)) => note("ESPN has nothing for this day.", k),
        Some(other) => loading_or_error(other, k).unwrap_or_else(|| text("")),
        None => loading_or_error::<()>(&Load::Loading, k).unwrap_or_else(|| text("")),
    };
    Some(col().key(format!("day-{d}")).w_full().child(body))
}

// ---------------------------------------------------------------- Other Matchups

/// The league's other Matchups: each opens in full in the pane (by its left team).
pub fn other_matchups(id: &str, m: &Matchup, k: Sig) -> Option<El> {
    let others = m.others.as_ref().filter(|o| !o.is_empty())?;
    let mut t = col().key("others").role("list").label("League Matchups").focus_group().w_full();
    for (i, o) in others.iter().enumerate() {
        let right = o.right.as_ref();
        let label = format!(
            "{} {} vs {} {}",
            o.left.name,
            num(o.left.score),
            right.map(|r| r.name.as_str()).unwrap_or("bye"),
            right.map(|r| num(r.score)).unwrap_or_default()
        );
        let mut r = row()
            .key(format!("other-{i}"))
            .role("listitem")
            .label(label)
            .w_full()
            .gap(8.0)
            .py(8.0)
            .px(6.0)
            .radius(8.0)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(o.left.name.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
            .child(
                text(format!("{} – {}", num(o.left.score), right.map(|r| num(r.score)).unwrap_or_else(|| "BYE".into())))
                    .font(LABEL)
                    .color(k.fg),
            )
            .child(
                text(right.map(|r| r.name.clone()).unwrap_or_default())
                    .font(SMALL)
                    .color(k.fg)
                    .truncate()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .items_end(),
            );
        if let Some(team) = o.left.team_id {
            let id = id.to_string();
            r = r
                .focusable(true)
                .focus_fill(k.well)
                .child(text("›").font(LABEL).color(k.muted))
                .on_press(move |s: &mut State| s.open_other(&id, team));
        }
        t = t.child(r);
    }
    Some(col().w_full().gap(4.0).child(section("LEAGUE MATCHUPS".into(), k)).child(t))
}

/// Above another Matchup in the pane: the way back to the Viewer's.
pub fn other_header(s: &State, id: &str, k: Sig) -> Option<El> {
    let (_, load) = s.fx.leagues.get(id)?.other.as_ref()?;
    let mut r = row()
        .key("other-head")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(command_key("other-back", "fantasy.matchup.back", "‹ YOUR MATCHUP", k).autofocus());
    if let Some(e) = loading_or_error(load, k) {
        r = r.child(e.w(0.0).grow(1.0));
    } else {
        r = r.child(row().grow(1.0)).child(command_key("other-refresh", "fantasy.matchup.refresh", "REFRESH", k));
    }
    Some(r)
}

/// The pane's keys: ⌘N adds a Player; [ and ] step a category Matchup's days.
pub fn pane_keys(s: &mut State, ev: &KeyEvent) -> bool {
    if ev.is_command('n') && !ev.mods.shift {
        return run(s, "fantasy.add-player");
    }
    match &ev.key {
        Key::Text(t) if t == "[" && !ev.mods.cmd => run(s, "fantasy.day.previous"),
        Key::Text(t) if t == "]" && !ev.mods.cmd => run(s, "fantasy.day.next"),
        _ => false,
    }
}

/// ⌫ (or Delete) on a Lineup Player of the Viewer's: the drop sheet, which asks first.
pub fn player_keys(s: &mut State, ev: &KeyEvent) -> bool {
    matches!(ev.key, Key::Backspace | Key::Delete) && !ev.mods.cmd && run(s, "fantasy.drop-player")
}

// ---------------------------------------------------------------- Who Has?

/// "Placed on injured reserve" / "Ruled out" / "Doubtful": the web's `injuryNews`.
pub fn injury_news(status: &str) -> &'static str {
    let listed = status.ends_with("_DL") || status.ends_with("_IL");
    if listed {
        "Placed on the injured list"
    } else if status.contains("INJURY_RESERVE") {
        "Placed on injured reserve"
    } else if status == "OUT" {
        "Ruled out"
    } else {
        "Doubtful"
    }
}

/// The Who Has? sheet: the Player, four teams; then who it was and the record. Modal: focus
/// stays inside, Esc (or Close) passes.
pub fn who_has_sheet(s: &State, ui: Ui) -> Option<El> {
    let w = &s.fx.who_has;
    if !w.showing() {
        return None;
    }
    let e: &WhoHasView = w.load.ready()?.encounter.as_ref()?;
    let k = ui.k;
    let (pick, owner) = match &w.state {
        WhoHasState::Answered { pick, answer } => (Some(*pick), Some(answer.owner_team_id)),
        WhoHasState::Sending { pick } => (Some(*pick), None),
        _ => (None, None),
    };
    let answered = owner.is_some();
    let busy = matches!(w.state, WhoHasState::Sending { .. });
    let mut grid = col().key("who-has-options").role("group").label("Teams").focus_group().w_full().gap(8.0);
    for pair in e.options.chunks(2) {
        let mut r = row().w_full().gap(8.0);
        for o in pair {
            let is_owner = owner == Some(o.team_id);
            let wrong = answered && pick == Some(o.team_id) && !is_owner;
            let glyph = if is_owner {
                "● "
            } else if wrong {
                "○ "
            } else {
                ""
            };
            let team = o.team_id;
            let first = e.options.first().is_some_and(|f| f.team_id == team);
            let mut b = row()
                .key(format!("who-has-{team}"))
                .role("button")
                .label(format!(
                    "{}{}",
                    o.name,
                    if is_owner {
                        ", has them"
                    } else if wrong {
                        ", your guess"
                    } else {
                        ""
                    }
                ))
                .focusable(!answered && !busy)
                .disabled(answered || busy)
                .press_on_return()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .min_h(56.0)
                .px(12.0)
                .radius(12.0)
                .center()
                .fill(if is_owner { k.fg } else { k.surface })
                .border(1.0, if is_owner { k.fg } else { k.border })
                .press_scale(0.98)
                .child(
                    wrapping(format!("{glyph}{}", o.name))
                        .font(BODY_BOLD)
                        .color(if is_owner {
                            k.bg
                        } else if answered || busy && pick != Some(team) {
                            k.muted
                        } else {
                            k.fg
                        })
                        .center(),
                )
                .on_press(move |s: &mut State| s.pick_who_has(team));
            if first && !answered {
                b = b.autofocus();
            }
            r = r.child(b);
        }
        grid = grid.child(r);
    }
    let mut body = col()
        .w_full()
        .gap(14.0)
        .items_center()
        .child(text(e.player.name.clone()).font(HEADLINE).color(k.fg))
        .child(text(injury_news(&e.status).to_uppercase()).font(LABEL).color(k.live))
        .child(wrapping(format!("Which team in {} has {}?", e.league_name, e.player.name)).font(SMALL).color(k.muted).center())
        .child(grid);
    match &w.state {
        WhoHasState::Asking { error: Some(err) } => {
            body = body.child(wrapping(err.clone()).key("who-has-error").role("alert").font(SMALL).color(k.live))
        }
        WhoHasState::Sending { .. } => {
            body = body.child(text("Checking…").key("who-has-sending").role("status").font(SMALL).color(k.muted))
        }
        WhoHasState::Answered { pick, answer } => {
            let right = *pick == answer.owner_team_id;
            let owner = e.options.iter().find(|o| o.team_id == answer.owner_team_id).map(|o| o.name.as_str()).unwrap_or("Another team");
            let verdict = if right { "Right!".to_string() } else { format!("Not quite. {owner} has them.") };
            body = body
                .child(
                    wrapping(format!("{verdict} You’re {} for {}.", answer.record.right, answer.record.answered))
                        .key("who-has-result")
                        .role("status")
                        .font(BODY_BOLD)
                        .color(k.fg)
                        .center(),
                )
                .child(super::theme::button("who-has-done", "Done", true, k).autofocus().press_on_return().on_press(|s: &mut State| {
                    run(s, "who-has.done");
                }));
        }
        _ => {}
    }
    let card = col()
        .key("who-has-sheet")
        .role("dialog")
        .label("Who has?")
        .w(440.0)
        .max_w(ui.width - 32.0)
        .min_w(0.0)
        .padding(20.0)
        .gap(14.0)
        .radius(22.0)
        .fill(k.bg)
        .border(1.0, k.border)
        .shadow(18.0, 40.0, Color::BLACK.alpha(0.45))
        .modal(false, |s: &mut State| {
            run(s, "who-has.pass");
        })
        .child(row().w_full().center_y().child(text("WHO HAS?").font(LABEL).color(k.fg).w(0.0).grow(1.0)).child(command_key(
            "who-has-close",
            if answered { "who-has.done" } else { "who-has.pass" },
            "CLOSE ×",
            k,
        )))
        .child(body);
    Some(col().key("who-has-layer").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45)).center().child(card))
}

// ---------------------------------------------------------------- FAAB bid

/// A claim's FAAB bid in a budget league (the web's MoveSheet Bid): a spin button from
/// `budget.minimum` to `budget.left`; arrows step 1, Page Up/Down 10, Home/End the ends.
pub fn bid_control(s: &State, sheet: &MoveSheet, k: Sig) -> Option<El> {
    let MoveDraft::Claim { bid, .. } = &sheet.draft else { return None };
    if !matches!(sheet.state, crate::app::act::MoveState::Confirm) {
        return None;
    }
    let budget = s.moves.get(&sheet.league_id)?.ready()?.budget.as_ref()?;
    let (lo, hi) = s.bid_range(&sheet.league_id)?;
    let cur = bid.unwrap_or(lo);
    // The amount takes the keyboard; − and + are for the pointer (and assistive tech).
    let step = |key: &'static str, glyph: &str, id: &'static str, on: bool| command_key_on(key, id, glyph, on, k).tab_index(-1);
    Some(
        col().key("bid").w_full().gap(6.0).child(text("BID").font(LABEL_LIGHT).color(k.muted)).child(
            row()
                .gap(8.0)
                .center_y()
                .child(step("bid-down", "−", "fantasy.bid.lower", cur > lo))
                .child(
                    row()
                        .key("bid-amount")
                        .role("spinbutton")
                        .label("FAAB bid in dollars")
                        .range_value(cur as f64, lo as f64, hi.max(lo) as f64)
                        .focusable(true)
                        .child(text(format!("${cur}")).font(NUM_SM).color(k.fg))
                        .w(96.0)
                        .py(6.0)
                        .radius(10.0)
                        .fill(k.well)
                        .center()
                        .on_step(|s: &mut State, delta, _| s.step_bid(delta as i64))
                        .on_step_limit(move |s: &mut State, max, _| s.set_bid(if max { hi } else { lo })),
                )
                .child(step("bid-up", "+", "fantasy.bid.raise", cur < hi))
                .child(
                    text(format!("${} OF ${} LEFT · MIN ${}", num(budget.left), num(budget.total), num(budget.minimum)))
                        .font(LABEL_LIGHT)
                        .color(k.muted)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                ),
        ),
    )
}

// ---------------------------------------------------------------- Alert levels

type Choice<T> = (T, &'static str, &'static str, &'static str);

fn choice_row<T: Copy + PartialEq + 'static>(
    key: &'static str,
    title: &str,
    cur: T,
    choices: &[Choice<T>],
    set: fn(AlertLevels, T) -> AlertLevels,
    busy: bool,
    k: Sig,
) -> El {
    let mut chips =
        row().key(format!("{key}-choices")).role("radiogroup").label(format!("{title} Alerts")).focus_group().focus_follows().gap(6.0);
    let mut hint = "";
    for (value, short, label, h) in choices {
        let on = *value == cur;
        if on {
            hint = h;
        }
        let v = *value;
        chips = chips.child(
            text(short.to_uppercase())
                .key(format!("{key}-{}", short.to_lowercase().replace('+', "plus-")))
                .role("radio")
                .label(label.to_string())
                .checked(on)
                .focus_selected(on)
                .focusable(!busy)
                .disabled(busy)
                .press_on_return()
                .font(LABEL)
                .color(if on { k.bg } else { k.fg })
                .px(10.0)
                .py(6.0)
                .radius(10.0)
                .fill(if on { k.fg } else { k.surface })
                .border(1.0, if on { k.fg } else { k.border })
                .on_press(move |s: &mut State| {
                    let l = set(s.fx.notify.levels(), v);
                    if l != s.fx.notify.levels() {
                        s.set_alert_levels(l);
                    }
                }),
        );
    }
    let mut c =
        col().key(key).w_full().gap(6.0).py(8.0).border_sides([0.0, 0.0, 1.0, 0.0], k.border).child(
            row().w_full().gap(10.0).center_y().child(text(title.to_uppercase()).font(LABEL).color(k.fg).w(0.0).grow(1.0)).child(chips),
        );
    if !hint.is_empty() {
        c = c.child(wrapping(hint.to_string()).font(LABEL_LIGHT).color(k.muted));
    }
    c
}

/// Settings → Alerts: each source's level (saved to the account, as the web's Alerts screen),
/// and whether macOS will show them on this Mac.
pub fn alerts_section(s: &State, k: Sig) -> El {
    let n = &s.fx.notify;
    let levels = n.levels();
    let busy = n.saving;
    let mac = match n.permission {
        Permission::Allowed => "ON THIS MAC: SHOWN WHILE SPORTSLINE RUNS",
        Permission::NotDetermined => "ON THIS MAC: MACOS ASKS THE FIRST TIME THERE’S AN ALERT",
        Permission::Asking => "ON THIS MAC: WAITING FOR YOUR ANSWER TO MACOS",
        Permission::Denied => "ON THIS MAC: TURNED OFF IN SYSTEM SETTINGS › NOTIFICATIONS",
        Permission::Unavailable => "ON THIS MAC: ONLY THE INSTALLED APP CAN SHOW ALERTS",
    };
    let mut c = col().key("alerts").w_full().gap(4.0).child(section("ALERTS".into(), k)).child(
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(wrapping(mac).key("alerts-permission").role("status").font(LABEL_LIGHT).color(k.muted))
            .child(
                pill("alerts-open-settings", "OPEN SETTINGS", k)
                    .label("Open Notifications in System Settings")
                    .press_on_return()
                    .on_press_tx(|_: &mut State, tx| {
                        let url = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
                        if let Err(e) = tx.open_url(url) {
                            crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
                        }
                    }),
            ),
    );
    if let Some(e) = &n.levels_error {
        c = c.child(wrapping(e.clone()).key("alerts-error").role("alert").font(SMALL).color(k.live));
    }
    c.child(choice_row(
        "alerts-following",
        "Following",
        levels.following,
        &[
            (FollowingLevel::Scores, "Scores", "Scores & finals", "Every score, overturned score and final in your Teams’ and Players’ games; NBA lead changes only in close fourth quarters and overtime."),
            (FollowingLevel::Finals, "Finals", "Finals only", "Just how each game ended."),
            (FollowingLevel::Off, "Off", "Off", ""),
        ],
        |l, v| AlertLevels { following: v, ..l },
        busy,
        k,
    ))
    .child(choice_row(
        "alerts-predictions",
        "Predictions",
        levels.predictions,
        &[
            (PredictionLevel::Key, "Key", "Key moments", "Your odds swinging 20+ points, a combo leg hitting or missing, and the result."),
            (PredictionLevel::Scores, "+Scores", "Key moments + every score", "Also every scoring play in your Predictions’ games; NBA lead changes only in close fourth quarters and overtime."),
            (PredictionLevel::Off, "Off", "Off", ""),
        ],
        |l, v| AlertLevels { predictions: v, ..l },
        busy,
        k,
    ))
    .child(choice_row(
        "alerts-fantasy",
        "Fantasy",
        levels.fantasy,
        &[
            (FantasyLevel::Key, "Both", "Key events, both teams", "Scores by any starter; NBA point thresholds, double-doubles and standout stat lines; plus your starters’ big plays."),
            (FantasyLevel::Mine, "Mine", "Key events, my starters", "Only your own starters’ scores, milestones and big plays."),
            (FantasyLevel::Off, "Off", "Off", ""),
        ],
        |l, v| AlertLevels { fantasy: v, ..l },
        busy,
        k,
    ))
    .child(wrapping("Prediction key moments (odds swings, Legs, results) reach this Mac with remote push, which the Mac app doesn’t have yet; scores and Fantasy events show while it runs.").font(LABEL_LIGHT).color(k.muted).pt(4.0))
}
