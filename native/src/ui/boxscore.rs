//! A Game's box score, as the web's GameView / BoxScore draw it: the linescore, then one card
//! with a team switch (away · team stats · home). A team shows each of its stat tables (Passing,
//! Rushing…); team stats shows each total with a meter leaning toward whoever's ahead
//! (src/lib/games/teamStats.ts, ported here).
//!
//! Tables are keyboard grids: one Tab stop each, arrow keys move cell focus in two dimensions,
//! Return on a column header sorts by it (again flips, a third time restores the Source's
//! order), Return on a name opens the Player.

use rune::{Align, Color, El, Key, KeyEvent, Tx, col, row, text};

use super::charts::lean_meter;
use super::entity::{cmd_tab, control, label, tab_well};
use super::format::*;
use super::theme::*;
use crate::api::detail::{Compare, TeamStat, team_stats};
use crate::api::{BoxTable, GameBox, GameSummary, Side, TeamRef};
use crate::app::State;
use crate::app::entity::{BoxView, GameUi, Open};

/// The away team's colour in the totals (the web's subject line A) and the home team's.
fn away_ink(k: Sig) -> Color {
    k.muted
}

/// Score by segment; extra segments scroll sideways rather than widen the pane.
pub fn linescore(b: &GameBox, g: &GameSummary, k: Sig) -> Option<El> {
    let ls = &b.linescore;
    if ls.segments.is_empty() {
        return None;
    }
    let cell =
        |t: String, w: f32, c: Color, bold: bool| text(t).font(if bold { BODY_BOLD } else { SMALL }).color(c).w(w).align(Align::Center);
    let head_cell = |t: String, w: f32| text(t).font(LABEL_LIGHT).color(k.muted).w(w).align(Align::Center);
    let seg_w = 24.0;
    let tot_w = 30.0;
    let mut head = row().center_y().h(24.0).child(text("").w(52.0));
    let mut segs_head = row();
    for s in &ls.segments {
        segs_head = segs_head.child(head_cell(s.clone(), seg_w));
    }
    let mut tots_head = row().pl(8.0).border_sides([1.0, 0.0, 0.0, 0.0], k.border);
    for t in &ls.total_columns {
        tots_head = tots_head.child(head_cell(t.clone(), tot_w));
    }
    head = head.child(segs_head.w(0.0).grow(1.0).min_w(0.0).scroll_x()).child(tots_head);
    let line = |team: &TeamRef, by: &[Option<f64>], tot: &[f64]| {
        let mut segs = row();
        for v in by {
            segs = segs.child(cell(v.map(num).unwrap_or_else(|| "–".into()), seg_w, k.fg.alpha(0.75), false));
        }
        let mut tots = row().pl(8.0).border_sides([1.0, 0.0, 0.0, 0.0], k.border);
        for (i, v) in tot.iter().enumerate() {
            tots = tots.child(cell(num(*v), tot_w, if i == 0 { k.fg } else { k.fg.alpha(0.75) }, i == 0));
        }
        row()
            .center_y()
            .h(30.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
            .child(super::entity::team_mark(team, k).w(52.0))
            .child(segs.w(0.0).grow(1.0).min_w(0.0).scroll_x())
            .child(tots)
    };
    let label = format!(
        "Linescore: {} {}, {} {}",
        g.away_team.abbreviation,
        ls.away_totals.first().copied().map(num).unwrap_or_default(),
        g.home_team.abbreviation,
        ls.home_totals.first().copied().map(num).unwrap_or_default()
    );
    Some(
        col()
            .key("linescore")
            .role("table")
            .label(label)
            .w_full()
            .min_w(0.0)
            .px(12.0)
            .py(4.0)
            .radius(18.0)
            .fill(k.surface)
            .border(1.0, k.border)
            .child(head)
            .child(line(&g.away_team, &ls.away, &ls.away_totals))
            .child(line(&g.home_team, &ls.home, &ls.home_totals)),
    )
}

/// A table's name without its team ("KC Passing" → "Passing").
pub fn category_name(title: &str, g: &GameSummary) -> String {
    match title.split_once(' ') {
        Some((first, rest)) if [&g.away_team.abbreviation, &g.home_team.abbreviation].iter().any(|a| a.eq_ignore_ascii_case(first)) => {
            rest.to_string()
        }
        _ => title.to_string(),
    }
}

/// The box score card: the team switch and the chosen team's tables, or the teams' totals.
pub fn box_card(b: &GameBox, g: &GameSummary, ui: &GameUi, k: Sig) -> El {
    let totals = team_stats_of(b, g);
    let has = |side: Side| b.tables.iter().any(|t| t.side == side);
    let view = ui.box_view.unwrap_or(if !totals.is_empty() {
        BoxView::Teams
    } else if !has(Side::Away) && has(Side::Home) {
        BoxView::Home
    } else {
        BoxView::Away
    });
    let mut tabs = vec![cmd_tab("box.away", g.away_team.abbreviation.clone(), view == BoxView::Away, k)];
    if !totals.is_empty() {
        tabs.push(cmd_tab("box.teams", "TEAM STATS", view == BoxView::Teams, k));
    }
    tabs.push(cmd_tab("box.home", g.home_team.abbreviation.clone(), view == BoxView::Home, k));
    let body = match view {
        BoxView::Teams if !totals.is_empty() => {
            team_totals(&totals, b.team_stats.as_ref().is_none_or(|v| v.as_array().is_none_or(|a| a.is_empty())), g, k)
        }
        BoxView::Home => team_tables(b, g, Side::Home, ui, k),
        _ => team_tables(b, g, Side::Away, ui, k),
    };
    col()
        .key("box-score")
        .role("group")
        .label("Box score")
        .w_full()
        .min_w(0.0)
        .padding(10.0)
        .gap(10.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(tab_well("box-tabs", "Show", tabs, k))
        .child(body)
}

fn team_tables(b: &GameBox, g: &GameSummary, side: Side, ui: &GameUi, k: Sig) -> El {
    let team = if side == Side::Away { &g.away_team } else { &g.home_team };
    let tables: Vec<(usize, &BoxTable)> = b.tables.iter().filter(|t| t.side == side).enumerate().collect();
    if tables.is_empty() {
        return text(format!("No stats for {} yet.", team.abbreviation)).font(SMALL).color(k.muted).padding(16.0);
    }
    let mut c = col().w_full().min_w(0.0).gap(12.0);
    for (i, t) in tables {
        let tkey = format!("{}-{i}", if side == Side::Away { "away" } else { "home" });
        let name = category_name(&t.title, g);
        c = c.child(col().w_full().min_w(0.0).gap(2.0).child(label(&name, None, k)).child(stat_table(t, &tkey, &name, team, &g.id, ui, k)));
    }
    c
}

/// A cell's text as the box has it (strings as they are, numbers without ".0").
fn cell_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.as_f64().map(num).unwrap_or_default(),
        serde_json::Value::Null => "–".into(),
        other => other.to_string(),
    }
}

/// What a cell sorts by: a number where it reads as one ("18/27" by its first figure, "36:12" as
/// minutes, ".279"), else nothing (it sorts last).
fn sort_value(v: &serde_json::Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let s = v.as_str()?.trim();
    if let Some((m, sec)) = s.split_once(':') {
        return Some(m.parse::<f64>().ok()? + sec.parse::<f64>().ok()? / 60.0);
    }
    let first = s.split(['/', '-']).next().unwrap_or(s);
    first.trim_end_matches('%').parse().ok()
}

/// The table's rows in the order shown: the Source's, or by the sorted column (best first).
pub fn sorted_rows(t: &BoxTable, sort: Option<(usize, bool)>) -> Vec<&crate::api::BoxRow> {
    let mut rows: Vec<&crate::api::BoxRow> = t.rows.iter().collect();
    if let Some((c, flipped)) = sort {
        rows.sort_by(|a, b| {
            let (x, y) = (a.values.get(c).and_then(sort_value), b.values.get(c).and_then(sort_value));
            let o = match (x, y) {
                (Some(x), Some(y)) => y.total_cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            if flipped { o.reverse() } else { o }
        });
    }
    rows
}

const NAME_MIN: f32 = 96.0;
const COL_W: f32 = 38.0;

/// The key of a table's cell (row 0 is the header, column 0 the names).
fn cell_key(tkey: &str, r: usize, c: usize) -> String {
    format!("box-{tkey}-{r}-{c}")
}

/// Arrow keys between a table's cells, from the focused cell's key.
fn grid_keys(tkey: String, rows: usize, cols: usize) -> impl Fn(&mut State, &KeyEvent, &mut Tx) -> bool + 'static {
    move |_: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        let Some(focused) = tx.focused().map(str::to_string) else { return false };
        let Some(rest) = focused.strip_prefix(&format!("box-{tkey}-")) else { return false };
        let Some((r, c)) = rest.split_once('-').and_then(|(r, c)| Some((r.parse::<usize>().ok()?, c.parse::<usize>().ok()?))) else {
            return false;
        };
        let (r, c) = match ev.key {
            Key::Up => (r.saturating_sub(1), c),
            Key::Down => ((r + 1).min(rows), c),
            Key::Left => (r, c.saturating_sub(1)),
            Key::Right => (r, (c + 1).min(cols)),
            Key::Home if ev.mods.cmd => (0, 0),
            Key::End if ev.mods.cmd => (rows, cols),
            Key::Home => (r, 0),
            Key::End => (r, cols),
            _ => return false,
        };
        tx.focus(cell_key(&tkey, r, c), true);
        true
    }
}

fn stat_table(t: &BoxTable, tkey: &str, name: &str, team: &TeamRef, game_id: &str, ui: &GameUi, k: Sig) -> El {
    let sort = ui.box_sort.as_ref().filter(|(key, ..)| key == tkey).map(|(_, c, f)| (*c, *f));
    let rows = sorted_rows(t, sort);
    let cols = t.columns.len();
    let mut head = row().h(28.0).center_y().border_sides([0.0, 0.0, 1.0, 0.0], k.border);
    head = head.child(
        control(text("PLAYER").font(LABEL_LIGHT).color(k.muted).w(0.0).grow(1.0).min_w(NAME_MIN).px(4.0), "columnheader", "Player")
            .key(cell_key(tkey, 0, 0))
            .focus_selected(true),
    );
    for (c, title) in t.columns.iter().enumerate() {
        let sorted = sort.filter(|(sc, _)| *sc == c);
        let arrow = match sorted {
            Some((_, false)) => " ↓",
            Some((_, true)) => " ↑",
            None => "",
        };
        let (gid, tk) = (game_id.to_string(), tkey.to_string());
        let how = match sorted {
            Some((_, false)) => ", sorted best first",
            Some((_, true)) => ", sorted the other way",
            None => "",
        };
        head = head.child(
            control(
                text(format!("{title}{arrow}"))
                    .font(LABEL_LIGHT)
                    .color(if sorted.is_some() { k.fg } else { k.muted })
                    .w(COL_W)
                    .align(Align::End)
                    .pr(2.0),
                "columnheader",
                format!("{title}{how}"),
            )
            .key(cell_key(tkey, 0, c + 1))
            .description("Return sorts by this column")
            .on_press(move |s: &mut State| s.sort_box(&gid, &tk, c)),
        );
    }
    let mut body = col().w_full().min_w(0.0).child(head);
    for (r, br) in rows.iter().enumerate() {
        let r = r + 1;
        let mut name_cell = row().w(0.0).grow(1.0).min_w(NAME_MIN).gap(5.0).center_y().px(4.0).pl(if br.sub { 16.0 } else { 4.0 });
        name_cell = name_cell.child(text(br.player.name.clone()).font(SMALL).color(k.fg).truncate().shrink().min_w(0.0));
        if let Some(n) = &br.note {
            name_cell = name_cell.child(text(n.clone()).font(LABEL_LIGHT).color(k.muted));
        }
        let mut name_cell = control(name_cell, "rowheader", br.player.name.clone()).key(cell_key(tkey, r, 0));
        if let Some(id) = br.player.id.clone() {
            name_cell = name_cell
                .role("button")
                .description("Return opens the player")
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_entity(Open::Player(id.clone()), Some(tx)));
        }
        let mut line = row().h(28.0).center_y().w_full().min_w(0.0).child(name_cell);
        for c in 0..cols {
            let v = br.values.get(c).map(cell_text).unwrap_or_default();
            let col_name = t.columns.get(c).cloned().unwrap_or_default();
            line = line.child(
                control(
                    text(v.clone()).font(SMALL).color(k.fg.alpha(0.85)).w(COL_W).align(Align::End).pr(2.0),
                    "gridcell",
                    format!("{col_name} {v}"),
                )
                .key(cell_key(tkey, r, c + 1)),
            );
        }
        if r < rows.len() {
            line = line.border_sides([0.0, 0.0, 1.0, 0.0], k.border.alpha(0.5));
        }
        body = body.child(line);
    }
    body.key(format!("box-table-{tkey}")).role("grid").label(format!("{} {name}", team.abbreviation)).focus_group().on_key(grid_keys(
        tkey.to_string(),
        rows.len(),
        cols,
    ))
}

// ---------------------------------------------------------------- Team totals

/// A total as the number it compares by.
pub fn stat_value(shown: &str, compare: Option<Compare>) -> Option<f64> {
    let s = shown.trim();
    match compare {
        Some(Compare::Clock) => {
            let (m, sec) = s.split_once(':')?;
            (sec.len() == 2).then_some(())?;
            Some(m.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?)
        }
        Some(c @ (Compare::Rate | Compare::First)) => {
            let (a, b) = s.split_once(['-', '/'])?;
            let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
            if c == Compare::First { Some(a) } else { (b != 0.0).then(|| a / b) }
        }
        None => s.trim_end_matches('%').parse().ok().filter(|_| !s.is_empty()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leader {
    Away,
    Home,
    Tie,
}

/// Who's ahead in a total: more, or fewer where fewer is better.
pub fn stat_leader(s: &TeamStat) -> Option<Leader> {
    let (a, h) = (stat_value(&s.away, s.compare)?, stat_value(&s.home, s.compare)?);
    Some(if a == h {
        Leader::Tie
    } else if (a > h) != s.lower {
        Leader::Away
    } else {
        Leader::Home
    })
}

/// How far a total leans and which way: 1 (all the away team's) through 0 to −1 (the home's).
pub fn stat_lean(s: &TeamStat) -> f64 {
    const MIN_LEAN: f64 = 0.12;
    let sign = match stat_leader(s) {
        Some(Leader::Away) => 1.0,
        Some(Leader::Home) => -1.0,
        _ => return 0.0,
    };
    let size = match (stat_value(&s.away, s.compare), stat_value(&s.home, s.compare)) {
        (Some(a), Some(b)) => {
            let scale = a.abs().max(b.abs());
            if scale == 0.0 { 0.0 } else { (a - b).abs() / scale }
        }
        _ => 1.0,
    };
    sign * size.sqrt().clamp(MIN_LEAN, 1.0)
}

const UNSUMMED: [&str; 10] = ["LONG", "AVG", "RTG", "QBR", "+/-", "TOI", "MIN", "SV%", "IP", "NP"];
const FEWER: [&str; 5] = ["INT", "TO", "PIM", "FUM", "LOST"];

/// Totals summed from the tables, for a box stored before its Source gave team totals.
pub fn table_team_stats(b: &GameBox, g: &GameSummary) -> Vec<TeamStat> {
    let mut stats = vec![];
    for away in b.tables.iter().filter(|t| t.side == Side::Away) {
        let name = category_name(&away.title, g);
        let lower_name = name.to_lowercase();
        if ["pitching", "goalies", "goaltending", "receiving"].iter().any(|w| lower_name.contains(w)) {
            continue;
        }
        let Some(home) = b.tables.iter().find(|t| t.side == Side::Home && category_name(&t.title, g) == name && t.columns == away.columns)
        else {
            continue;
        };
        for (i, column) in away.columns.iter().enumerate() {
            let upper = column.to_uppercase();
            if UNSUMMED.contains(&upper.as_str()) {
                continue;
            }
            let sum = |t: &BoxTable| -> Option<(String, bool)> {
                let values: Vec<String> =
                    t.rows.iter().map(|r| r.values.get(i).map(cell_text).unwrap_or_default().trim().to_string()).collect();
                if values.iter().all(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit())) {
                    return Some((values.iter().map(|v| v.parse::<u64>().unwrap_or(0)).sum::<u64>().to_string(), false));
                }
                let parts: Vec<(u64, char, u64)> = values
                    .iter()
                    .filter_map(|v| {
                        let sep = v.find(['-', '/'])?;
                        let (a, b) = (&v[..sep], &v[sep + 1..]);
                        Some((a.parse().ok()?, v[sep..].chars().next()?, b.parse().ok()?))
                    })
                    .collect();
                if !parts.is_empty() && parts.len() == values.len() {
                    let (made, of): (u64, u64) = parts.iter().fold((0, 0), |(m, o), p| (m + p.0, o + p.2));
                    return Some((format!("{made}{}{of}", parts[0].1), true));
                }
                None
            };
            let (Some((a, made)), Some((h, _))) = (sum(away), sum(home)) else { continue };
            let label = if name == "Players" { column.clone() } else { format!("{name} {column}") };
            let compare = match (made, upper == "SACKS") {
                (true, false) => Some(Compare::Rate),
                (true, true) => Some(Compare::First),
                _ => None,
            };
            let lower = FEWER.contains(&upper.as_str()) || (upper == "SACKS" && name == "Passing");
            stats.push(TeamStat { label, away: a, home: h, compare, lower });
        }
    }
    stats
}

/// The totals the Teams view shows: the Source's, else summed from the tables.
pub fn team_stats_of(b: &GameBox, g: &GameSummary) -> Vec<TeamStat> {
    let own = team_stats(&b.team_stats);
    if own.is_empty() { table_team_stats(b, g) } else { own }
}

fn team_totals(stats: &[TeamStat], summed: bool, g: &GameSummary, k: Sig) -> El {
    let mut rows = vec![];
    for (i, s) in stats.iter().enumerate() {
        let leader = stat_leader(s);
        let figure = |t: &str, leading: bool, trailing: bool, ink: Color| {
            text(t.to_string()).font(if leading { NUM_SM } else { BODY }).color(if leading {
                ink
            } else if trailing {
                k.fg.alpha(0.55)
            } else {
                k.fg
            })
        };
        let (a_lead, h_lead) = (leader == Some(Leader::Away), leader == Some(Leader::Home));
        let ahead = match leader {
            Some(Leader::Away) => format!(", {} ahead", g.away_team.abbreviation),
            Some(Leader::Home) => format!(", {} ahead", g.home_team.abbreviation),
            Some(Leader::Tie) => ", even".into(),
            None => String::new(),
        };
        let label = format!(
            "{}: {} {}, {} {}{ahead}{}",
            s.label,
            g.away_team.abbreviation,
            s.away,
            g.home_team.abbreviation,
            s.home,
            if s.lower { " (fewer is better)" } else { "" }
        );
        rows.push(
            control(
                col()
                    .key(format!("total-{i}"))
                    .w_full()
                    .gap(5.0)
                    .py(6.0)
                    .px(6.0)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.0)
                            .center_y()
                            .child(figure(&s.away, a_lead, h_lead, away_ink(k)).w(0.0).grow(1.0).min_w(0.0).align(Align::End))
                            .child(text(s.label.to_uppercase()).font(LABEL_LIGHT).color(k.muted).w(120.0).align(Align::Center))
                            .child(figure(&s.home, h_lead, a_lead, k.fg).w(0.0).grow(1.0).min_w(0.0)),
                    )
                    .child(lean_meter(stat_lean(s), away_ink(k), k.fg, k)),
                "listitem",
                label,
            )
            .focus_fill(k.well),
        );
    }
    let mut c = col().key("team-totals").role("list").label("Team stats").focus_group().w_full().min_w(0.0).gap(2.0).children(rows);
    if summed {
        c = c.child(text("Added up from the players’ lines.").font(LABEL_LIGHT).color(k.muted).px(6.0).pt(4.0));
    }
    c
}

/// A wide table's columns in the `room` its names leave on a phone. When they all fit, the spare
/// room is shared out. When they don't, they widen just enough that the last one showing is cut
/// near its middle: columns that end flush with the edge look like all there are.
pub(crate) fn cut_columns(widths: &mut [f32], room: f32) {
    let all: f32 = widths.iter().sum();
    if widths.is_empty() || room <= 0.0 {
        return;
    }
    if all <= room {
        let spare = (room - all) / widths.len() as f32;
        return widths.iter_mut().for_each(|w| *w += spare);
    }
    let (mut before, mut cut) = (0.0, 0.0);
    for w in widths.iter() {
        if before + w / 2.0 > room {
            break;
        }
        cut = before + w / 2.0;
        before += w;
    }
    // Not when hardly one column shows: they'd only get wider.
    if cut > widths[0] {
        widths.iter_mut().for_each(|w| *w *= room / cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ts(away: &str, home: &str, compare: Option<Compare>, lower: bool) -> TeamStat {
        TeamStat { label: "x".into(), away: away.into(), home: home.into(), compare, lower }
    }

    #[test]
    fn totals_compare_as_numbers_rates_firsts_and_clocks() {
        assert_eq!(stat_value("31:20", Some(Compare::Clock)), Some(1880.0));
        assert_eq!(stat_value("9-18", Some(Compare::Rate)), Some(0.5));
        assert_eq!(stat_value("8-78", Some(Compare::First)), Some(8.0));
        assert_eq!(stat_value("0-0", Some(Compare::Rate)), None);
        assert_eq!(stat_value("45%", None), Some(45.0));
        assert_eq!(stat_value("", None), None);
        assert_eq!(stat_leader(&ts("2", "1", None, true)), Some(Leader::Home));
        assert_eq!(stat_leader(&ts("5-11", "6-12", Some(Compare::Rate), false)), Some(Leader::Home));
        assert_eq!(stat_leader(&ts("3", "3", None, false)), Some(Leader::Tie));
        assert_eq!(stat_lean(&ts("3", "3", None, false)), 0.0);
        assert!(stat_lean(&ts("400", "100", None, false)) > 0.8);
        assert!((stat_lean(&ts("100", "99", None, false)) - 0.12).abs() < 1e-9, "a near tie still shows");
    }

    fn game_box() -> (GameBox, GameSummary) {
        let d = crate::demo::detail("gm_tor_mtl").unwrap();
        (d.box_score.unwrap(), d.game)
    }

    #[test]
    fn totals_are_summed_from_tables_without_their_own() {
        let (b, g) = game_box();
        let t = team_stats_of(&b, &g);
        let goals = t.iter().find(|s| s.label == "Skaters G").expect("goals summed");
        assert_eq!((goals.away.as_str(), goals.home.as_str()), ("3", "1"));
        assert!(t.iter().all(|s| !s.label.contains("TOI") && !s.label.contains("Goalies")));
        assert!(t.iter().find(|s| s.label == "Skaters PIM").is_some_and(|s| s.lower));
    }

    #[test]
    fn made_of_attempted_columns_sum_both_ways() {
        let (_, g) = game_box();
        let table = |side: &str, a: &str, b: &str| {
            json!({ "side": side, "title": "Players", "columns": ["FG"], "rows": [
                { "player": {"id": null, "name": "A"}, "note": null, "sub": false, "values": [a] },
                { "player": {"id": null, "name": "B"}, "note": null, "sub": false, "values": [b] } ] })
        };
        let b: GameBox = serde_json::from_value(json!({
            "linescore": { "segments": [], "away": [], "home": [], "totalColumns": [], "awayTotals": [], "homeTotals": [] },
            "tables": [table("away", "3-7", "2-5"), table("home", "4-9", "1-1")]
        }))
        .unwrap();
        let t = table_team_stats(&b, &g);
        assert_eq!((t[0].away.as_str(), t[0].home.as_str(), t[0].compare), ("5-12", "5-10", Some(Compare::Rate)));
    }

    #[test]
    fn rows_sort_best_first_then_flip() {
        let (b, _) = game_box();
        let t = &b.tables[0];
        let toi = t.columns.iter().position(|c| c == "TOI").unwrap();
        let names = |sort| sorted_rows(t, sort).iter().map(|r| r.player.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(Some((toi, false)))[0], "Mitch Marner");
        assert_eq!(names(Some((toi, true)))[0], "William Nylander");
        assert_eq!(names(None)[0], t.rows[0].player.name);
    }

    #[test]
    fn categories_drop_their_team() {
        let (_, g) = game_box();
        assert_eq!(category_name("TOR Skaters", &g), "Skaters");
        assert_eq!(category_name("Players", &g), "Players");
        assert_eq!(category_name("Top Shelf", &g), "Top Shelf");
    }

    #[test]
    fn a_table_too_wide_shows_part_of_a_column() {
        // Four of these filled the room exactly, and looked like all twelve.
        for (n, w, room) in [(12, 54.0, 216.0), (12, 44.0, 187.0), (14, 40.0, 233.0), (9, 61.0, 150.0), (13, 48.0, 402.0)] {
            let mut widths = vec![w; n];
            super::cut_columns(&mut widths, room);
            let part = (room / widths[0]).fract();
            assert!((0.3..0.7).contains(&part) && widths[0] >= w, "{n} of {w} in {room}: {} wide, {part} of one shows", widths[0]);
        }
        let mut few = vec![40.0; 3];
        super::cut_columns(&mut few, 150.0);
        assert_eq!(few, [50.0; 3], "they fit: the spare room is shared");
    }
}
