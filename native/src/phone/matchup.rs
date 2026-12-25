//! A Fantasy Matchup in full (fantasy/MatchupSheet.tsx): the score pinned, then a category
//! Matchup's days and categories or a points Matchup's race, both Lineups with each Player's Game,
//! and the league's other Matchups, each opening in this one's place. Drawn from the Mac's parts.

use rune::{El, Tx, col, row, text};

use super::nav::{self, Page};
use super::{Frame, fantasy, timeline};
use crate::api::accounts::LineupPlayer;
use crate::app::{Load, State};
use crate::ui::fantasy_extras as fx;
use crate::ui::matchup::{
    Rows, box_score, category_bars, day_date, day_label, day_nav, league_matchups, lineup_rows, pinned_header, sports_today,
};
use crate::ui::signal::*;

const SCROLL: &str = "matchup-scroll";

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let k = f.k;
    let shell = |title: String, crown, pinned, body: El| {
        let title = text(title).font(TITLE).color(k.fg).truncate().shrink().min_w(0.0);
        nav::screen("matchup", crown, title, pinned, body, f, |e| e.on_scroll_offset(timeline::on_pull))
    };
    let again: fn(&mut State) = |s| {
        nav::retry_failed(s);
    };
    let Some((l, own_m)) = fantasy::find(s, id).and_then(|l| Some((l, l.matchup.as_ref()?))) else {
        let name = fantasy::find(s, id).map_or("Matchup".to_string(), |l| l.name.clone());
        let body = match &s.fantasy {
            Load::Failed(why) => nav::trouble("fantasy-error", "Couldn’t load your leagues.", why, again, k),
            Load::Ready(_) => super::game::quiet("no-matchup", "No Matchup this week.", k),
            _ => nav::waiting("the Matchup", &[80.0, 160.0, 420.0], k),
        };
        return shell(name, None, None, body);
    };
    let e = s.fx.leagues.get(id);
    let other = e.and_then(|e| e.other.as_ref());
    let own = other.is_none();
    let title = own_m.league_name.clone().unwrap_or_else(|| l.name.clone());
    let mut body = col().key("matchup-body").w_full().min_w(0.0).gap(20.0).children(fantasy::reading_again(s, k));
    if !own {
        let back = nav::small_key("own-matchup", "‹ Your Matchup", k).on_press(|s: &mut State, tx: &mut Tx| {
            s.close_other_matchup();
            tx.scroll_to_instant(SCROLL, 0.0, 0.0);
        });
        body = body.child(row().child(back));
    }
    let m = match other {
        None => own_m,
        Some((_, Load::Ready(m))) => m,
        Some((team, load)) => {
            body = body.child(match load {
                Load::Failed(why) => nav::trouble("other-error", "Couldn’t load this Matchup.", why, again, k),
                _ => nav::waiting("the Matchup", &[80.0, 420.0], k),
            });
            return shell(title, None, None, body.children(league_matchups(id, own_m, Some(*team), Some(SCROLL), k)));
        }
    };
    let colors = matchup_colors(m.mine.team_id, m.opponent.as_ref().and_then(|o| o.team_id), own, k);
    let pinned = col().w_full().px(16.0).pb(10.0).child(pinned_header(s, l, m, own, colors, k));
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
    body = body.children(league_matchups(id, own_m, other.map(|(t, _)| *t), Some(SCROLL), k));
    // From the league's own screen, Back is the way there.
    if s.phone.nav.previous() != Some(&Page::League(id.to_string())) {
        let id = id.to_string();
        let open = super::wide_key("matchup-league", "League page", false, k);
        body = body.child(open.on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::League(id.clone()), tx)));
    }
    shell(title, nav::crown(Some(colors.0), Some(colors.1), f), Some(pinned), body)
}

/// Whether the race has two scores to draw a line between (`race_card` adds the one shown now).
fn raced(race: &Load<Vec<crate::api::fantasy_extras::RacePoint>>, m: &crate::api::accounts::Matchup) -> bool {
    let Load::Ready(p) = race else { return false };
    let now = m.opponent.as_ref().map(|o| (m.mine.score, o.score));
    p.len() >= 2 || p.last().is_some_and(|l| Some((l.mine, l.opponent)) != now)
}
