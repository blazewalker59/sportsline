//! Big night, available (CONTEXT.md, "Big night"; the web's BigNights.tsx): under the Matchups, an
//! Available player having one, with what they've done over their normal, and + to add or claim
//! them. That opens the roster move sheet, which sends nothing until it's confirmed.

use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::ask::{self, PhoneAsk};
use super::moves::record::Kind;
use super::moves::{self, Sheet};
use super::nav::{self, Page};
use super::{Frame, TOUCH, icons};
use crate::api::accounts::BigNight;
use crate::api::actions::{ActionError, new_key};
use crate::app::{Load, State};
use crate::media::source::fantasy_headshot;
use crate::ui::format::{game_status, num};
use crate::ui::images;
use crate::ui::matchup::position;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The cards up now: what was last read, without any hidden here since. A read that failed says
/// nothing about who's still there, so none.
fn up(s: &State) -> impl Iterator<Item = &BigNight> {
    let all = s.fantasy.ready().map(|f| f.big_nights.as_slice()).unwrap_or_default();
    all.iter().filter(|n| !s.phone.fantasy.hidden_nights.contains(&n.id))
}

/// The leagues whose moves the cards need, while they're on screen.
pub(super) fn leagues(s: &State) -> Vec<String> {
    if s.scope != "fantasy" {
        return vec![];
    }
    let mut ids: Vec<String> = up(s).map(|n| n.league_id.clone()).collect();
    ids.dedup();
    ids
}

/// The card a sheet was opened from has gone: someone has them, or ESPN no longer says who's free.
pub(super) fn taken(s: &State, x: &Sheet) -> bool {
    x.night.as_ref().is_some_and(|id| s.fantasy.ready().is_some_and(|f| !f.big_nights.iter().any(|n| n.id == *id)))
}

fn hide(s: &mut State, id: &str) {
    s.phone.fantasy.hidden_nights.insert(id.into());
    ask::ask(s, PhoneAsk::HideBigNight { key: new_key(), id: id.into() });
}

/// Hidden, or it couldn't be: then it's back.
pub(super) fn hidden(s: &mut State, id: &str, result: Result<(), ActionError>) {
    if let Err(e) = result {
        s.phone.fantasy.hidden_nights.remove(id);
        s.fail(&e);
    }
}

/// For screenshots, on the demo: the card, or the sheet its + opens.
pub(super) fn scene(s: &mut State, claim: bool) {
    s.select_scope("fantasy");
    s.setup = None;
    if s.fantasy.ready().is_none() {
        s.load_fantasy();
    }
    let Some(n) = up(s).next().cloned().filter(|_| claim) else { return };
    moves::start(s, &n.league_id, Kind::Claim, Some(moves::Face::from(&n.player)));
    if let Some(x) = &mut s.phone.moves.sheet {
        x.night = Some(n.id);
    }
}

pub fn cards(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let mut nights = up(s).peekable();
    nights.peek()?;
    let name_league = s.fantasy.ready().is_some_and(|f| f.leagues.iter().filter(|l| l.enabled).count() > 1);
    let list = col().key("big-nights").w_full().min_w(0.0).gap(8.0).role("list").label("Big night, available");
    let list = list.children(nights.map(|n| card(s, n, name_league, k)));
    Some(col().w_full().min_w(0.0).gap(6.0).child(section_label("Big night, available", None, None, k)).child(list))
}

fn card(s: &State, n: &BigNight, name_league: bool, k: Sig) -> El {
    let p = &n.player;
    let g = &n.game;
    let live = matches!(g.status.as_str(), "live" | "delayed");
    let url = fantasy_headshot(&n.sport, Some(p.espn_id), p.source_player_id.as_deref(), p.headshot.as_deref(), p.team_logo.as_deref());
    let score = format!("{} {}–{} {}", g.away_team.abbreviation, num(g.score.away), num(g.score.home), g.home_team.abbreviation);
    let at = position(&n.sport, p.position_id).map_or(score.clone(), |pos| format!("{pos} · {score}"));
    let clock = if live { game_status(g) } else { "Final".into() };
    let said = format!("{at}  ");
    let line = format!("{said}{clock}");
    let ink = rune::Span { color: Some(if live { k.live } else { k.muted }), ..rune::Span::new(said.len(), line.len()) };
    let about: Vec<&str> = [name_league.then_some(n.league_name.as_str()), p.waivers.then_some("Waivers")].into_iter().flatten().collect();
    let mut words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(wrapping(p.name.clone()).font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.fg))
        .child(wrapping(line).font(TEXT_XS).color(k.muted).spans(vec![ink]));
    if !about.is_empty() {
        words = words.child(wrapping(about.join(" · ")).font(TEXT_XS).color(k.muted));
    }
    let mut who = row()
        .key(format!("night-{}", n.id))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .min_h(TOUCH)
        .gap(12.0)
        .center_y()
        .child(images::player_avatar(&p.name, url.as_deref(), None, 36.0, k))
        .child(words);
    if let Some(id) = p.player_id.clone() {
        who = who
            .role("button")
            .label(format!("{}, {}", p.name, about.join(", ")))
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx));
    }
    let id = n.id.clone();
    let shut = el()
        .key(format!("night-hide-{}", n.id))
        .role("button")
        .label(format!("Hide {} for a week", p.name))
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(move |s: &mut State| hide(s, &id));
    let head = row().w_full().min_w(0.0).pl(14.0).pr(10.0).py(10.0).gap(4.0).center_y().child(who).child(shut).children(add_key(s, n, k));
    let mut figures = well(row(), k).key(format!("night-figures-{}", n.id)).w_full().min_w(0.0).px(14.0).py(10.0).gap(8.0).items_start();
    for x in &n.figures {
        figures = figures.child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .role("text")
                .label(format!("{} {}, {}", x.label, x.value, x.normal))
                .child(label(x.label.clone(), k).truncate())
                .child(text(x.value.clone()).font(TextStyle::new(18.0, 700.0).lh(24.0)).color(k.fg))
                .children(beyond(&x.value, &x.normal).map(|of| slim_bar(1.0, Some(of), 4.0, k).mt(3.0).mb(4.0)))
                .child(text(x.normal.clone()).font(TEXT_XS).color(k.muted).truncate()),
        );
    }
    panel(k).key(format!("big-night-{}", n.id)).clip_rounded(18.0).child(head).child(figures)
}

/// How much of the night their normal is: "118" on "41.2 avg" is a third. None when it's no more than usual, or not a count.
fn beyond(value: &str, normal: &str) -> Option<f64> {
    let v: f64 = value.parse().ok()?;
    let n: f64 = normal.split(' ').next()?.parse().ok()?;
    (v > n && n >= 0.0).then(|| n / v)
}

/// The + is there once the league's moves are read, and not where they can't be made from here:
/// the name still opens the Player.
fn add_key(s: &State, n: &BigNight, k: Sig) -> Option<El> {
    let can = moves::options(s, &n.league_id).is_some();
    if !can && !matches!(s.moves.get(&n.league_id), None | Some(Load::Idle | Load::Loading)) {
        return None;
    }
    let (kind, verb) = if n.player.waivers { (Kind::Claim, "Claim") } else { (Kind::Add, "Add") };
    let cap = row().size(38.0, 38.0).radius(19.0).center().fill(plus(k).alpha(0.16)).child(icon(&icons::PLUS, 20.0).color(plus(k)));
    let e = row()
        .key(format!("night-add-{}", n.id))
        .role("button")
        .label(format!("{verb} {}", n.player.name))
        .size(TOUCH, TOUCH)
        .center()
        .child(cap);
    if !can {
        return Some(e.disabled(true).opacity(0.4));
    }
    let (id, league, who) = (n.id.clone(), n.league_id.clone(), moves::Face::from(&n.player));
    let locked = s.phone.moves.lock(&n.league_id).is_some();
    Some(e.focusable(true).opacity(if locked { 0.4 } else { 1.0 }).on_press(move |s: &mut State| {
        moves::start(s, &league, kind, Some(who.clone()));
        if let Some(x) = &mut s.phone.moves.sheet {
            x.night = Some(id.clone());
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::beyond;

    /// The bar has a mark only where there's a count that's past its normal.
    #[test]
    fn a_figures_bar_marks_its_normal() {
        assert_eq!(beyond("20", "10 avg"), Some(0.5));
        assert_eq!(beyond("2", "0 avg"), Some(0.0));
        assert_eq!([beyond("9", "10 avg"), beyond("10", "10 avg"), beyond("—", "10 avg"), beyond("9", "")], [None; 4]);
    }
}
