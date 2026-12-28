//! A League's Standings in the pane (the web's StandingsScreen): by conference, with where the
//! playoffs cut off, by division and overall; a college League's conferences one at a time, and
//! its Top 25. A Team's own place is on its page.

use rune::tok::TextStyle;
use rune::{Align, Color, El, col, el, row, text};

use super::actions::chip_key_owned;
use super::entity::*;
use super::record::segmented;
use super::theme::*;
use super::{Ui, loading_or_error};
use crate::api::League;
use crate::api::standings::{Place, Row, Standing, Standings, Table, View};
use crate::app::entity::Open;
use crate::app::{Load, State};

fn ordinal(n: u32) -> String {
    let end = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// "7th in West · 2nd in Northwest · 11th overall".
fn place(t: &Standing) -> String {
    let within = |p: &Option<Place>| p.as_ref().map(|p| format!("{} in {}", ordinal(p.rank), p.name));
    [within(&t.conference), within(&t.division), t.overall_rank.map(|n| format!("{} overall", ordinal(n)))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Where a Team stands, on its page: the way to the rest. Nothing until it's known.
pub fn line(s: &State, id: &str, league: League, k: Sig) -> Option<El> {
    let said = place(s.standings.of(league)?.ready()?.of(id)?);
    if said.is_empty() {
        return None;
    }
    let r = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .center_y()
        .radius(14.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(wrapping(said.clone()).font(SMALL).color(k.fg).w(0.0).grow(1.0))
        .child(chevron(k));
    Some(opens(r, "team-standing", format!("Standings: {said}"), Open::Standings(league, Some(id.to_string()))))
}

pub fn view(s: &State, league: League, team: Option<&str>, ui: Ui) -> El {
    let k = ui.k;
    let body = match s.standings.of(league) {
        Some(Load::Ready(st)) => tables(s, st, league, team, k),
        Some(l @ Load::Failed(_)) => col()
            .gap(12.0)
            .children(loading_or_error(l, k))
            .child(row().child(button("standings-again", "Try again", false, k).on_press(move |s: &mut State| s.read_standings(league)))),
        _ => col().children(loading_or_error::<()>(&Load::Loading, k)),
    };
    pane(s, "standings-pane", format!("{} standings", league.label()), None, body, ui)
}

fn tables(s: &State, st: &Standings, league: League, team: Option<&str>, k: Sig) -> El {
    let mut body = col().w_full().min_w(0.0).gap(16.0);
    let now = s.standings.view(league).min(st.views.len().saturating_sub(1));
    let Some(v) = st.views.get(now) else {
        return body.child(text("No standings yet.").key("no-standings").font(SMALL).color(k.muted).padding(20.0));
    };
    if st.views.len() > 1 {
        let options: Vec<((League, usize), &str)> = st.views.iter().enumerate().map(|(i, v)| ((league, i), v.label.as_str())).collect();
        let pick = |s: &mut State, (league, i): (League, usize)| s.choose_standings_view(league, i);
        body = body.child(segmented("standings-view", "Standings", &options, (league, now), pick, k));
    }
    let theirs = team.and_then(|id| st.of(id));
    let mut shown: Vec<&Table> = v.tables.iter().collect();
    if league.is_college() && v.id == "conference" && !shown.is_empty() {
        // Too many to read down: one at a time, a Team's own or a followed one's at first.
        let first = theirs.or_else(|| st.teams.iter().find(|t| s.follows_standing(t)));
        let at = s.standings.conference(league).cloned().or_else(|| first?.conference.as_ref().map(|c| c.name.clone()));
        let at = at.filter(|n| shown.iter().any(|t| t.name == *n)).unwrap_or_else(|| shown[0].name.clone());
        body = body.child(conferences(&shown, &at, league, k));
        shown.retain(|t| t.name == at);
    } else if let Some(home) = theirs.and_then(|t| t.conference.as_ref()) {
        // The Team they came from is in the first of them.
        let same = |t: &Table| t.rows.first().and_then(|r| st.by_key(&r.key)?.conference.as_ref()).is_some_and(|c| c.name == home.name);
        let division = |t: &Table| v.id == "division" && t.rows.iter().any(|r| theirs.is_some_and(|x| x.key == r.key));
        shown.sort_by_key(|t| (!division(t), !same(t)));
    }
    for t in shown {
        body = body.child(table(s, st, v, t, league, team, k));
    }
    body.children(st.season.as_ref().map(|y| text(y.replace('-', "–")).font(LABEL_LIGHT).color(k.muted)))
}

fn conferences(all: &[&Table], at: &str, league: League, k: Sig) -> El {
    let mut r = row().key("conference-row").w_full().min_w(0.0).gap(6.0).flex_wrap().role("tablist").label("Conference").focus_group();
    for t in all {
        let name = t.name.clone();
        r = r.child(
            chip_key_owned(format!("conference-{}", slug(&name)), &name.to_uppercase(), name == at, k)
                .label(name.clone())
                .on_press(move |s: &mut State| s.choose_conference(league, name.clone())),
        );
    }
    r
}

fn slug(name: &str) -> String {
    name.to_lowercase().replace([' ', '.'], "-")
}

/// What a League counts: games back, the NHL's points, college's record in the conference.
fn columns(league: League, v: &View) -> Vec<(&'static str, f32)> {
    match league {
        League::Nhl => vec![("PTS", 30.0), ("W-L-OTL", 64.0), ("STRK", 34.0)],
        League::Cfb | League::Cbb if v.id == "conference" => vec![("CONF", 44.0), ("W-L", 44.0), ("STRK", 34.0)],
        League::Cfb | League::Cbb => vec![("W-L", 44.0), ("STRK", 34.0)],
        League::Mlb => vec![("W-L", 54.0), ("GB", 36.0), ("STRK", 34.0)],
        _ => vec![("W-L", 50.0), ("GB", 36.0), ("STRK", 34.0)],
    }
}

fn table(s: &State, st: &Standings, v: &View, t: &Table, league: League, team: Option<&str>, k: Sig) -> El {
    let cols = columns(league, v);
    let mut c = col()
        .key(format!("table-{}", slug(&t.name)))
        .role("list")
        .label(t.name.clone())
        .focus_group()
        .w_full()
        .min_w(0.0)
        .py(4.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .min_h(30.0)
                .px(12.0)
                .gap(6.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(text(t.name.to_uppercase()).font(LABEL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                .children(cols.iter().map(|(t, w)| text(*t).font(LABEL_LIGHT).color(k.muted).w(*w).align(Align::End))),
        );
    for (i, r) in t.rows.iter().enumerate() {
        let Some(x) = st.by_key(&r.key) else { continue };
        let cut = t.cuts.iter().find(|c| c.after == i + 1);
        let e = team_row(s, x, r, &cols, team, k);
        let ruled = cut.is_none() && i + 1 < t.rows.len();
        c = c.child(if ruled { e.border_sides([0.0, 0.0, 1.0, 0.0], k.border) } else { e });
        if let Some(cut) = cut {
            let rule = || el().h(2.0).w(0.0).grow(1.0).fill(k.muted);
            let name = text(cut.label.to_uppercase()).font(LABEL).color(k.muted);
            c = c.child(row().w_full().min_w(0.0).px(12.0).py(3.0).gap(8.0).center_y().child(rule()).child(name).child(rule()));
        }
    }
    c
}

fn num(t: impl Into<String>, w: f32, bold: bool, ink: Color) -> El {
    text(t.into())
        .font(TextStyle::new(13.0, if bold { 700.0 } else { 400.0 }).lh(18.0).features("\"tnum\""))
        .color(ink)
        .w(w)
        .align(Align::End)
}

fn team_row(s: &State, t: &Standing, r: &Row, cols: &[(&'static str, f32)], team: Option<&str>, k: Sig) -> El {
    let here = team.is_some() && t.team_id.as_deref() == team;
    let bold = here || s.follows_standing(t);
    let ink = if t.clinched.as_deref() == Some("out") { k.muted } else { k.fg };
    let mut said = format!("{}. {}, {}", r.rank, t.name, t.record);
    match t.clinched.as_deref() {
        Some("in") => said.push_str(", clinched"),
        Some("out") => said.push_str(", eliminated"),
        _ => {}
    }
    let mut name = row().w(0.0).grow(1.0).min_w(0.0).gap(5.0).center_y().child(
        text(t.short_name.clone())
            .font(TextStyle::new(13.5, if bold { 700.0 } else { 500.0 }).lh(18.0))
            .color(ink)
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if t.clinched.as_deref() == Some("in") {
        name = name.child(text("✓").font(LABEL).color(k.muted));
    }
    let mut e = row()
        .w_full()
        .min_w(0.0)
        .min_h(34.0)
        .px(12.0)
        .gap(6.0)
        .center_y()
        .child(num(r.rank.to_string(), 18.0, bold, k.muted))
        .child(super::images::team_logo(&t.team(), 20.0).ml(2.0))
        .child(name);
    if here {
        e = e.fill(k.well);
    }
    let dash = || "–".to_string();
    for (c, w) in cols {
        let (what, ink) = match *c {
            "PTS" => (t.points.map_or_else(dash, |n| n.to_string()), ink),
            "GB" => (r.games_back.clone().unwrap_or_else(dash), k.muted),
            "CONF" => (t.conference_record.clone().unwrap_or_else(dash), ink),
            "STRK" => {
                let streak = t.streak.clone().unwrap_or_else(dash);
                let won = streak.starts_with('W');
                (streak, if won { ink } else { k.muted })
            }
            _ => (t.record.clone(), ink),
        };
        e = e.child(num(what, *w, bold && !matches!(*c, "GB" | "STRK"), ink));
    }
    let key = format!("standing-{}", t.key);
    match &t.team_id {
        Some(id) => opens(e.focus_fill(k.well), key, said, Open::Team(id.clone())),
        None => e.key(key).role("listitem").label(said),
    }
}
