//! A League's Standings: by conference, with where the playoffs cut off, by division and overall;
//! a college League's conferences one at a time, and its Top 25. Reached from a League under Games
//! and from a Team, whose own place its page says.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::tok::TextStyle;
use rune::{Align, Color, El, Tx, col, el, icon, row, text};

use super::ask::{self, PhoneAsk};
use super::kalshi::choice;
use super::nav::{self, Page};
use super::player::ruled;
use super::{Frame, TOUCH, icons, timeline};
use crate::api::standings::{Row, Standing, Standings, Table, View};
use crate::api::{Error, League};
use crate::app::{Load, State};
use crate::log;
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The server reads them again only this often.
const FRESH: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Look {
    read: HashMap<League, (Load<Standings>, Instant)>,
    /// The view last chosen for each, and a college League's conference.
    view: HashMap<League, usize>,
    conference: HashMap<League, String>,
}

pub fn of(s: &State, league: League) -> Option<&Load<Standings>> {
    s.phone.standings.read.get(&league).map(|(l, _)| l)
}

/// Read them unless they just were; what's there stays up meanwhile.
pub fn want(s: &mut State, league: League) {
    if s.phone.standings.read.get(&league).is_none_or(|(_, at)| at.elapsed() >= FRESH) {
        read(s, league);
    }
}

pub fn read(s: &mut State, league: League) {
    let e = s.phone.standings.read.entry(league).or_insert((Load::Loading, Instant::now()));
    e.1 = Instant::now();
    if matches!(e.0, Load::Failed(_)) {
        e.0 = Load::Loading;
    }
    ask::ask(s, PhoneAsk::Standings(league));
}

pub fn answered(s: &mut State, league: League, r: Result<Box<Standings>, Error>) -> bool {
    let e = s.phone.standings.read.entry(league).or_insert((Load::Loading, Instant::now()));
    match r {
        Ok(st) => e.0 = Load::Ready(*st),
        Err(why) => {
            log::info("standings", format!("{}: {why}", league.slug()));
            if e.0.ready().is_none() {
                e.0 = Load::Failed(why.user_message());
            }
        }
    }
    true
}

/// An open Team says where it stands.
pub fn poll(s: &mut State) {
    let league = match s.phone.nav.top() {
        Page::Standings(league, _) => Some(*league),
        Page::Team(id) => nav::team(s, id).and_then(|t| t.load.ready()).map(|p| p.team.league),
        _ => None,
    };
    if let Some(league) = league {
        want(s, league);
    }
}

// ---------------------------------------------------------------- Ways in

/// From a League under Games.
pub fn way_in(league: League, k: Sig) -> El {
    nav::small_key("open-standings", "Standings", k)
        .label(format!("{} standings", league.label()))
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Standings(league, None), tx))
}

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
pub fn place(t: &Standing) -> String {
    let within = |p: &Option<crate::api::standings::Place>| p.as_ref().map(|p| format!("{} in {}", ordinal(p.rank), p.name));
    [within(&t.conference), within(&t.division), t.overall_rank.map(|n| format!("{} overall", ordinal(n)))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Where a Team stands, on its page: the way to the rest. Nothing until it's known.
pub fn line(s: &State, id: &str, league: League, k: Sig) -> Option<El> {
    let said = place(of(s, league)?.ready()?.of(id)?);
    let id = id.to_string();
    Some(
        panel(k).child(
            row()
                .key("team-standing")
                .role("button")
                .label(format!("Standings: {said}"))
                .focusable(true)
                .w_full()
                .min_w(0.0)
                .min_h(TOUCH)
                .px(16.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .child(wrapping(said).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted))
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Standings(league, Some(id.clone())), tx)),
        ),
    )
}

// ---------------------------------------------------------------- The page

pub fn view(s: &State, league: League, team: Option<&str>, f: Frame) -> El {
    let k = f.k;
    let title = row()
        .gap(8.0)
        .center_y()
        .child(images::league_logo(league, 20.0))
        .child(text(format!("{} standings", league.label())).font(TITLE).color(k.fg));
    let body = col().gap(18.0);
    let body = match of(s, league) {
        Some(Load::Ready(st)) => tables(s, st, league, team, f, body),
        Some(Load::Failed(why)) => body.child(nav::trouble("standings-error", "Couldn’t load the standings.", why, again, k)),
        _ => body.child(nav::waiting("standings", &[44.0, 480.0, 480.0], k)),
    };
    nav::screen("standings", None, title.into(), None, body, f, |e| e.on_scroll_offset(timeline::on_pull))
}

fn again(s: &mut State) {
    if let Page::Standings(league, _) = *s.phone.nav.top() {
        read(s, league);
    }
}

fn tables(s: &State, st: &Standings, league: League, team: Option<&str>, f: Frame, mut body: El) -> El {
    let k = f.k;
    let now = s.phone.standings.view.get(&league).copied().unwrap_or(0).min(st.views.len().saturating_sub(1));
    let Some(v) = st.views.get(now) else {
        return body.child(super::game::quiet("no-standings", "No standings yet.", k));
    };
    if st.views.len() > 1 {
        let options: Vec<((League, usize), &str)> = st.views.iter().enumerate().map(|(i, v)| ((league, i), v.label.as_str())).collect();
        let pick = |s: &mut State, (league, i): (League, usize)| {
            s.phone.standings.view.insert(league, i);
        };
        body = body.child(choice("standings-view", "Standings", &options, (league, now), pick, k));
    }
    let theirs = team.and_then(|id| st.of(id));
    let college = matches!(league, League::Cfb | League::Cbb);
    let mut shown: Vec<&Table> = v.tables.iter().collect();
    if college && v.id == "conference" {
        // Too many to read down: one at a time, a Team's own or a followed one's at first.
        let first = theirs.or_else(|| st.teams.iter().find(|t| followed(s, t)));
        let at = s.phone.standings.conference.get(&league).cloned().or_else(|| first?.conference.as_ref().map(|c| c.name.clone()));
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
        body = body.child(table(s, st, v, t, league, team, f));
    }
    body.children(st.season.as_ref().map(|y| label(y.replace('-', "–"), k)))
}

fn conferences(all: &[&Table], at: &str, league: League, k: Sig) -> El {
    let mut r = row().key("conference-row").px(16.0).gap(6.0).role("tablist").label("Conference");
    // The one that's open first, so it's in sight however many there are.
    let mut all = all.to_vec();
    all.sort_by_key(|t| t.name != at);
    for t in all {
        let name = t.name.clone();
        let key = format!("conference-{}", name.to_lowercase().replace([' ', '.'], "-"));
        r = r.child(timeline::chip(key, name.clone(), name == at, None, k).on_press(move |s: &mut State, tx: &mut Tx| {
            s.phone.standings.conference.insert(league, name.clone());
            tx.haptic(rune::Haptic::Selection);
        }));
    }
    row().mx(-16.0).my(-5.0).child(r.scroll_x().w(0.0).grow(1.0))
}

fn followed(s: &State, t: &Standing) -> bool {
    t.team_id.as_deref().is_some_and(|id| s.is_following("team", id))
}

fn num(t: impl Into<String>, w: f32, bold: bool, ink: Color) -> El {
    text(t.into())
        .font(TextStyle::new(13.0, if bold { 700.0 } else { 400.0 }).lh(18.0).features("\"tnum\""))
        .color(ink)
        .w(w)
        .align(Align::End)
}

/// What a League counts: games back, the NHL's points, college's record in the conference.
fn columns(league: League, v: &View) -> Vec<(&'static str, f32)> {
    match league {
        League::Nhl => vec![("Pts", 30.0), ("W-L-OTL", 62.0), ("Strk", 32.0)],
        League::Cfb | League::Cbb if v.id == "conference" => vec![("Conf", 42.0), ("W-L", 42.0), ("Strk", 32.0)],
        League::Cfb | League::Cbb => vec![("W-L", 42.0), ("Strk", 32.0)],
        League::Mlb => vec![("W-L", 52.0), ("GB", 34.0), ("Strk", 32.0)],
        _ => vec![("W-L", 48.0), ("GB", 34.0), ("Strk", 32.0)],
    }
}

fn table(s: &State, st: &Standings, v: &View, t: &Table, league: League, team: Option<&str>, f: Frame) -> El {
    let k = f.k;
    let cols = columns(league, v);
    let head = |t: &str| text(t.to_uppercase()).font(LABEL_3XS.tracking(0.0)).color(k.muted);
    let mut p = panel(k)
        .key(format!("table-{}", t.name.to_lowercase().replace(' ', "-")))
        .role("list")
        .label(t.name.clone())
        .px(1.0)
        .py(4.0)
        .child(
            row()
                .w_full()
                .min_h(32.0)
                .px(11.0)
                .gap(6.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(text(t.name.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                .children(cols.iter().map(|(t, w)| head(t).w(*w).align(Align::End))),
        );
    for (i, r) in t.rows.iter().enumerate() {
        let Some(x) = st.by_key(&r.key) else { continue };
        let cut = t.cuts.iter().find(|c| c.after == i + 1);
        let e = team_row(s, x, r, &cols, team, k);
        p = p.child(if cut.is_some() { e } else { ruled(e, i + 1 == t.rows.len(), k) });
        if let Some(c) = cut {
            let rule = || el().h(2.0).w(0.0).grow(1.0).fill(k.muted);
            let name = label(c.label.clone(), k);
            p = p.child(row().w_full().min_w(0.0).px(11.0).py(4.0).gap(8.0).center_y().child(rule()).child(name).child(rule()));
        }
    }
    p
}

fn team_row(s: &State, t: &Standing, r: &Row, cols: &[(&'static str, f32)], team: Option<&str>, k: Sig) -> El {
    let here = team.is_some() && t.team_id.as_deref() == team;
    let bold = here || followed(s, t);
    let out = t.clinched.as_deref() == Some("out");
    let ink = if out { k.muted } else { k.fg };
    let streak = t.streak.clone().unwrap_or_else(|| "–".into());
    let mut said = format!("{}. {}, {}", r.rank, t.name, t.record);
    match t.clinched.as_deref() {
        Some("in") => said.push_str(", clinched"),
        Some("out") => said.push_str(", eliminated"),
        _ => {}
    }
    let mut name = row().w(0.0).grow(1.0).min_w(0.0).gap(5.0).center_y().child(
        text(t.short_name.clone())
            .font(TextStyle::new(14.0, if bold { 700.0 } else { 500.0 }).lh(18.0))
            .color(ink)
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if t.clinched.as_deref() == Some("in") {
        name = name.child(icon(&icons::CHECK, 11.0).color(k.muted));
    }
    let mut e = row()
        .key(format!("standing-{}", t.key))
        .role("listitem")
        .label(said.clone())
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .px(11.0)
        .gap(6.0)
        .center_y()
        .child(num(r.rank.to_string(), 18.0, bold, k.muted))
        .child(images::team_logo(&t.team(), 22.0).ml(2.0))
        .child(name);
    if here {
        e = e.fill(k.well);
    }
    for (c, w) in cols {
        let (what, ink) = match *c {
            "Pts" => (t.points.map_or("–".into(), |n| n.to_string()), ink),
            "GB" => (r.games_back.clone().unwrap_or_else(|| "–".into()), k.muted),
            "Conf" => (t.conference_record.clone().unwrap_or_else(|| "–".into()), ink),
            "Strk" => (streak.clone(), if streak.starts_with('W') { ink } else { k.muted }),
            _ => (t.record.clone(), ink),
        };
        e = e.child(num(what, *w, bold && matches!(*c, "Pts" | "W-L" | "Conf"), ink));
    }
    match t.team_id.clone() {
        Some(id) => e.role("button").focusable(true).on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Team(id.clone()), tx)),
        None => e,
    }
}
