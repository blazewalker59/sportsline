//! A league's Matchup tab (fantasy/MatchupSheet.tsx): the score, then a category Matchup's days and
//! categories or a points Matchup's race, and both Lineups with each Player's Game. The Viewer's own,
//! or another of the league's in its place. Drawn from the Mac's parts.

use rune::tok::TextStyle;
use rune::{Color, El, Tx, col, row, text};

use super::nav::{self, Page};
use super::{Frame, TOUCH, fantasy};
use crate::api::accounts::{FantasyLeague, LineupPlayer, Matchup};
use crate::app::{Load, State};
use crate::ui::fantasy_extras as fx;
use crate::ui::matchup::{
    Rows, box_score, category_bars, day_date, day_label, day_nav, lineup_rows, pinned_header, score_text, sports_today, starters_in_play,
};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The Matchup in view: the Viewer's own, or the other one opened in its place once it's read.
fn in_view<'a>(s: &'a State, id: &str, own: &'a Matchup) -> (Option<&'a Matchup>, bool) {
    match s.fx.leagues.get(id).and_then(|e| e.other.as_ref()) {
        None => (Some(own), true),
        Some((_, load)) => (load.ready(), false),
    }
}

fn colors(m: &Matchup, own: bool, k: Sig) -> (Color, Color) {
    matchup_colors(m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id), own, k)
}

/// Its two colors, for the top of the screen.
pub fn crown(s: &State, id: &str, own_m: &Matchup, f: Frame) -> Option<El> {
    let (m, own) = in_view(s, id, own_m);
    let (a, b) = colors(m?, own, f.k);
    nav::crown(Some(a), Some(b), f)
}

/// What stays under the tabs: the way back to the Viewer's own from another, and the score once its
/// card has scrolled away.
pub fn pinned(s: &State, id: &str, own_m: &Matchup, gone: bool, f: Frame) -> Option<El> {
    let k = f.k;
    let (m, own) = in_view(s, id, own_m);
    if own {
        return m.filter(|_| gone).map(|m| score_line(s, id, m, f));
    }
    let owned = id.to_string();
    let back = nav::small_key("own-matchup", "‹ Your Matchup", k)
        .on_press(move |s: &mut State, tx: &mut Tx| super::league::show_own(s, &owned, tx));
    let mut line = row().w_full().h(TOUCH).px(16.0).gap(12.0).center_y().justify_between().child(back);
    if let Some(m) = m.filter(|_| gone) {
        line = line.child(figures(m, k).key("score-line"));
    }
    Some(line)
}

/// "101.3 – 105.3", who's ahead in bold.
fn figures(m: &Matchup, k: Sig) -> El {
    let theirs = m.opponent.as_ref().map(|o| o.score);
    let figure = |v: f64, ahead: bool| {
        text(score_text(m, v))
            .font(TextStyle::new(15.0, if ahead { 700.0 } else { 500.0 }).features("\"tnum\""))
            .color(if ahead { k.fg } else { k.muted })
            .shrink_by(0.0)
    };
    let mut r = row().gap(6.0).center_y().shrink_by(0.0).child(figure(m.mine.score, theirs.is_none_or(|t| m.mine.score > t)));
    if let Some(t) = theirs {
        r = r.child(text("–").font(TEXT_XS).color(k.muted)).child(figure(t, t > m.mine.score));
    }
    r
}

/// The Viewer's Matchup in one line: a tap goes back up to it.
fn score_line(s: &State, id: &str, m: &Matchup, f: Frame) -> El {
    let k = f.k;
    let name = |t: &str| text(t.to_string()).font(TEXT_XS_SEMI).color(k.fg).truncate().shrink().min_w(0.0);
    let mut mine = row().w(0.0).grow(1.0).min_w(0.0).gap(6.0).center_y();
    if starters_in_play(s, m).0 > 0 {
        mine = mine.child(led_lit(6.0).role("img").label("Starters in play"));
    }
    let said = match &m.opponent {
        Some(o) => format!("{} {}, {} {}", m.mine.name, score_text(m, m.mine.score), o.name, score_text(m, o.score)),
        None => format!("{} {}, bye week", m.mine.name, score_text(m, m.mine.score)),
    };
    let other = m.opponent.as_ref().map_or("Bye", |o| &o.name);
    let id = id.to_string();
    row()
        .key("score-line")
        .role("button")
        .label(said)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .h(TOUCH)
        .px(16.0)
        .gap(10.0)
        .center_y()
        .child(mine.child(name(&m.mine.name)))
        .child(figures(m, k))
        .child(row().w(0.0).grow(1.0).min_w(0.0).justify_end().child(name(other)))
        .on_press(move |s: &mut State, tx: &mut Tx| super::league::select(s, &id, super::league::Tab::Matchup, tx))
}

pub fn view(s: &State, l: &FantasyLeague, own_m: &Matchup, body: El, f: Frame) -> El {
    let k = f.k;
    let id = l.id.as_str();
    let again: fn(&mut State) = |s| {
        nav::retry_failed(s);
    };
    let e = s.fx.leagues.get(id);
    let (m, own) = in_view(s, id, own_m);
    let Some(m) = m else {
        return body.child(match e.and_then(|e| e.other.as_ref()) {
            Some((_, Load::Failed(why))) => nav::trouble("other-error", "Couldn’t load this Matchup.", why, again, k),
            _ => nav::waiting("the Matchup", &[80.0, 420.0], k),
        });
    };
    let colors = colors(m, own, k);
    let of = id.to_string();
    let score = pinned_header(s, l, m, own, colors, k).on_visible(move |s: &mut State, on, _: &mut Tx| {
        // Under another screen, or another tab, nothing is visible.
        if *s.phone.nav.top() == Page::League(of.clone()) && super::league::tab(s, &of) == super::league::Tab::Matchup {
            s.phone.fantasy.leagues.entry(of.clone()).or_default().score_gone = !on;
        }
    });
    let mut body = body.child(score);
    let (summary, day) = e.map(|e| (e.summary, e.day)).unwrap_or_default();
    let today = sports_today(s);
    let shown = day.map_or(today, |d| day_date(m, d, today));
    let width = f.width - 34.0;

    body = body.children(day_nav(s, id, m, e, true, k));
    body = match category_bars(s, id, m, e, colors, true, k) {
        Some(bars) => body.child(bars),
        // Nothing to draw until the score has moved.
        None if own && e.is_some_and(|e| raced(&e.race, m)) => body.children(fx::race_card(s, id, m, colors, f.width < 350.0, k)),
        None => body,
    };
    let rows = Rows {
        s,
        id,
        sport: &m.sport,
        owner: None,
        open: e.and_then(|e| e.open_cell.as_deref()),
        day: (!summary).then_some(shown),
        width,
        phone: true,
        // What a day already played doesn't know, it can't dim (CategoryLineup's `knowsGames`).
        knows_games: !summary && shown >= today && fantasy::knows_games(s, m, shown),
        k,
    };
    let theirs = m.opponent.as_ref();
    let lineups: Result<(&[LineupPlayer], &[LineupPlayer]), El> = if summary {
        Ok((m.mine.summary.as_deref().unwrap_or_default(), theirs.and_then(|o| o.summary.as_deref()).unwrap_or_default()))
    } else if let Some(d) = day {
        match e.and_then(|e| e.day_load(d)) {
            Some(Load::Ready(Some(d))) => Ok((&d.mine, d.opponent.as_deref().unwrap_or_default())),
            Some(Load::Ready(None)) => Err(super::game::quiet("no-day", "No Lineups for this day.", k)),
            Some(Load::Failed(why)) => Err(nav::trouble("day-error", "Couldn’t load that day’s Lineups.", why, again, k)),
            _ => Err(nav::waiting(&format!("{}’s Lineups", day_label(m, d, today)), &[420.0], k)),
        }
    } else {
        Ok((&m.mine.lineup, theirs.map(|o| o.lineup.as_slice()).unwrap_or_default()))
    };
    body = match lineups {
        Err(instead) => body.child(instead),
        Ok((mine, theirs)) if m.categories.is_some() => {
            body.child(box_score(&rows, m, mine, theirs, summary, e.is_some_and(|e| e.box_opponent), colors))
        }
        Ok((mine, theirs)) if mine.is_empty() && theirs.is_empty() => body.child(super::game::quiet("no-lineups", "No Lineups yet.", k)),
        Ok((mine, theirs)) => {
            for (section, name, starter) in [("starters", "Starters", true), ("bench", "Bench", false)] {
                let side = |all: &'_ [LineupPlayer]| all.iter().filter(|p| p.starter == starter).cloned().collect::<Vec<_>>();
                let (a, b) = (side(mine), side(theirs));
                if a.is_empty() && b.is_empty() {
                    continue;
                }
                let list = lineup_rows(&rows, section, &a.iter().collect::<Vec<_>>(), &b.iter().collect::<Vec<_>>());
                body = body.child(col().w_full().min_w(0.0).child(section_label(name, None, None, k)).child(list));
            }
            body
        }
    };
    body
}

/// Whether the race has two scores to draw a line between (`race_card` adds the one shown now).
fn raced(race: &Load<Vec<crate::api::fantasy_extras::RacePoint>>, m: &crate::api::accounts::Matchup) -> bool {
    let Load::Ready(p) = race else { return false };
    let now = m.opponent.as_ref().map(|o| (m.mine.score, o.score));
    p.len() >= 2 || p.last().is_some_and(|l| Some((l.mine, l.opponent)) != now)
}
