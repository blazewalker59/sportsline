//! The Timeline's narrowing cards: under Fantasy one per league's Matchup, under Predictions one
//! per open Prediction (the web's LiveBoard tiles, given the Mac's width). Each says what it is
//! in full: a Matchup's league (marked as a league: its sport's mark, its provider), both teams
//! with their avatars, the live score with the leader in ink, the meter or the categories won,
//! and the Viewer's Starters in play and to go; a Prediction's title or legs, its odds and how
//! far they moved since entry, what it's worth and pays, its progress and its Games' state.
//!
//! The cards wrap onto as many rows as the hero's width needs (a rail that scrolls sideways
//! past eight). They're one roving group: ← → (and Home End) move, ↑ ↓ move a row, Return or
//! Space narrows the feed (again: widens it), Esc widens it. ⇧] ⇧[ step from anywhere on the
//! Timeline and ⌘⌫ widens (`app::timeline::COMMANDS`).

use chrono::Utc;
use rune::{El, KeyEvent, Tx, col, el, row, text};

use super::format::*;
use super::images;
use super::matchup::{record_text, score_text, sport_league, starters_in_play, tally};
use super::signal::*;
use super::theme::*;
use crate::api::GameSummary;
use crate::api::accounts::{FantasyLeague, Leg, Matchup, MatchupSide, Prediction};
use crate::app::State;
use crate::app::timeline::narrow_key;
use crate::timeline::Narrow;

/// A card's width: four across a 1440-point window, six across 2000, two on a narrow one.
pub const CARD_W: f32 = 304.0;
const GAP: f32 = 10.0;
/// Past this many cards, one rail that scrolls sideways rather than rows of them.
const RAIL_AFTER: usize = 8;

/// How many cards a row of `width` holds.
pub fn columns(width: f32) -> usize {
    (((width + GAP) / (CARD_W + GAP)).floor() as usize).max(1)
}

/// The cards, with their head: what they are, ‹ › to step and SHOW ALL while narrowed.
pub fn section(s: &State, k: Sig) -> Option<El> {
    let options = s.narrow_options();
    if options.len() < 2 && s.view.narrow.is_none() {
        return None; // one Prediction or Matchup is the whole Scope already
    }
    let predictions = s.scope == "predictions";
    let cards: Vec<El> = options.iter().filter_map(|n| card(s, n, k)).collect();
    let keys: Vec<String> = options.iter().map(narrow_key).collect();
    let rail = options.len() > RAIL_AFTER;
    let what = if predictions { "Your Predictions" } else { "Your Matchups" };
    let mut head = row()
        .key("narrow-head")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(format!("{} · {}", what.to_uppercase(), options.len())).font(LABEL_3XS_BOLD).color(k.muted))
        .child(el().h(1.0).min_w(16.0).w(0.0).grow(1.0).fill(k.border));
    let step = |key: &'static str, label: &str, id: &'static str| {
        super::keys::hinted_pill(key, label, id, super::keys::At::Corner, k).on_press(move |s: &mut State, tx: &mut Tx| {
            crate::keys::run(s, id, tx);
        })
    };
    head = head.child(step("narrow-previous", "‹", "timeline.previous-narrowing").label("Previous"));
    head = head.child(step("narrow-next", "›", "timeline.next-narrowing").label("Next"));
    if s.view.narrow.is_some() {
        head = head.child(step("narrow-clear", "SHOW ALL ×", "timeline.clear-narrowing").label("Show all"));
    }
    let mut group = row()
        .key("narrow-row")
        .gap(GAP)
        .role("toolbar")
        .label(if predictions { "Narrow to a Prediction" } else { "Narrow to a Matchup" })
        .focus_group()
        .items_start()
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if (s.view.narrow_w - r[2]).abs() > 0.5 {
                s.view.narrow_w = r[2];
            }
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| card_keys(s, ev, tx, &keys, rail));
    group = if rail { group } else { group.w_full().flex_wrap() };
    for c in cards {
        group = group.child(c.focus_ring(2.0, 2.0, signal()).focus_ring_radius(18.0));
    }
    let group = if rail { group.scroll_x() } else { group };
    Some(col().key("narrow-section").w_full().min_w(0.0).gap(8.0).child(head).child(group))
}

/// One card, `width` across, for the phone's rail.
#[cfg(feature = "phone")]
pub(crate) fn phone_card(s: &State, n: &Narrow, width: f32, k: Sig) -> Option<El> {
    let on = s.view.narrow.as_ref() == Some(n);
    let (said, body) = match n {
        Narrow::Prediction(id) => {
            let p = s.preds.ready()?.0.predictions.iter().find(|p| &p.id == id)?;
            // Side by side they're one height: with a long title among them, a short one's line has the room.
            let long = s.narrow_options().iter().any(|n| {
                let Narrow::Prediction(id) = n else { return false };
                let p = s.preds.ready().and_then(|(all, _)| all.predictions.iter().find(|p| &p.id == id));
                p.is_some_and(|p| crate::phone::wraps(p, width))
            });
            let body = crate::phone::prediction_card(p, width, long, k);
            return Some(phone_panel(card_key(narrow_key(n), prediction_label(p), on, body).w(width), on, k));
        }
        Narrow::Matchup(id) => {
            let l = s.fantasy.ready()?.leagues.iter().find(|l| &l.id == id)?;
            let m = l.matchup.as_ref()?;
            let in_play = starters_in_play(s, m);
            (matchup_label(l, m, in_play), phone_matchup(l, m, in_play, k))
        }
    };
    Some(phone_panel(card_key(narrow_key(n), said, on, body).w(width), on, k))
}

/// An open Prediction as its card reads, `width` across, on a Player's or Team's screen.
#[cfg(feature = "phone")]
pub(crate) fn prediction_card(p: &Prediction, width: f32, k: Sig) -> El {
    let c = col().key(format!("prediction-{}", p.id)).role("listitem").label(prediction_label(p));
    phone_panel(c.w(width).min_w(0.0).padding(14.0), false, k).child(crate::phone::prediction_card(
        p,
        width,
        crate::phone::wraps(p, width),
        k,
    ))
}

/// A card in the phone's glass, ringed when it's what the feed shows.
#[cfg(feature = "phone")]
fn phone_panel(e: El, on: bool, k: Sig) -> El {
    let Some(g) = k.glass else { return panel_look(e, k) };
    let e = e.radius(18.0).fill(g.top).gradient(g.top, g.bottom).clip_rounded(18.0);
    if on { e.border(2.0, k.fg) } else { e.border_gradient(1.0, g.rim_top, g.rim_bottom) }
}

/// The cards' own keys: ↑ ↓ a row up or down (the group's arrows move one card), Esc widens.
fn card_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx, keys: &[String], rail: bool) -> bool {
    use rune::Key;
    let plain = !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift);
    if !plain {
        return false;
    }
    match ev.key {
        Key::Escape => s.clear_narrowing(),
        Key::Up | Key::Down => {
            let Some(at) = tx.focused().and_then(|f| keys.iter().position(|k| k == f)) else { return false };
            let cols = if rail { 1 } else { columns(s.view.narrow_w) };
            let next = if ev.key == Key::Down { at.checked_add(cols) } else { at.checked_sub(cols) };
            // Past the first or last row: stay (as a grid does).
            if let Some(n) = next.filter(|n| *n < keys.len()) {
                tx.focus(keys[n].clone(), true);
                tx.scroll_into_view(keys[n].clone());
            }
            true
        }
        _ => false,
    }
}

fn card(s: &State, n: &Narrow, k: Sig) -> Option<El> {
    let on = s.view.narrow.as_ref() == Some(n);
    match n {
        Narrow::Prediction(id) => {
            let p = s.preds.ready()?.0.predictions.iter().find(|p| &p.id == id)?;
            Some(shell(narrow_key(n), prediction_label(p), on, k, prediction_body(p, false, k)).on_press({
                let n = n.clone();
                move |s: &mut State| s.narrow(Some(n.clone()))
            }))
        }
        Narrow::Matchup(id) => {
            let l = s.fantasy.ready()?.leagues.iter().find(|l| &l.id == id)?;
            let m = l.matchup.as_ref()?;
            let in_play = starters_in_play(s, m);
            Some(shell(narrow_key(n), matchup_label(l, m, in_play), on, k, matchup_body(l, m, in_play, false, k)).on_press({
                let n = n.clone();
                move |s: &mut State| s.narrow(Some(n.clone()))
            }))
        }
    }
}

/// A card: recessed in the hero, raised and ringed in ink when it's what the feed shows.
fn shell(key: String, label: String, on: bool, k: Sig, body: El) -> El {
    let c = card_key(key, label, on, body);
    if on { panel_look(c, k).border(2.0, k.fg) } else { well(c, k).border(1.0, k.border).hover_fill(k.well.mix(k.fg, 0.04)) }
}

fn card_key(key: String, label: String, on: bool, body: El) -> El {
    col()
        .key(key)
        .role("button")
        .label(label)
        .checked(on)
        .focusable(true)
        .focus_selected(on)
        .press_on_return()
        .w(CARD_W)
        .min_w(0.0)
        .padding(14.0)
        .gap(10.0)
        .radius(16.0)
        .press_scale(0.98)
        .child(body)
}

fn panel_look(e: El, k: Sig) -> El {
    e.fill(k.surface).shadow(1.0, 0.0, k.highlight).shadow(10.0, 4.0, rune::Color::BLACK.alpha(if k.dark { 0.5 } else { 0.12 }))
}

// ---------------------------------------------------------------- Matchups

/// The Viewer's Starters in play and to go, as the scoreboard says it ("2 in play · 3 to go").
fn in_play_text((live, to_go): (usize, usize)) -> String {
    let mut parts = vec![];
    if live > 0 {
        parts.push(format!("{live} in play"));
    }
    if to_go > 0 {
        parts.push(format!("{to_go} to go"));
    }
    parts.join(" · ")
}

fn league_name(l: &FantasyLeague, m: &Matchup) -> String {
    m.league_name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| l.name.clone())
}

fn provider(l: &FantasyLeague) -> &'static str {
    if l.provider == "sleeper" { "Sleeper" } else { "ESPN" }
}

/// What VoiceOver reads for a Matchup card.
fn matchup_label(l: &FantasyLeague, m: &Matchup, in_play: (usize, usize)) -> String {
    let mut t = format!("{} league ({}). ", league_name(l, m), provider(l));
    match &m.opponent {
        Some(o) => {
            let standing = if m.mine.score > o.score {
                "leading"
            } else if m.mine.score < o.score {
                "trailing"
            } else {
                "tied"
            };
            t.push_str(&format!(
                "Your team {} {}, {} {}: {standing}",
                m.mine.name.trim(),
                score_text(m, m.mine.score),
                o.name.trim(),
                score_text(m, o.score)
            ));
        }
        None => t.push_str(&format!("Your team {}: bye week", m.mine.name.trim())),
    }
    let ip = in_play_text(in_play);
    if !ip.is_empty() {
        t.push_str(&format!(". {ip}"));
    }
    t
}

/// A fantasy team's avatar: its logo in a circle once it loads, else its initials on its
/// manager's colour.
fn team_avatar(side: &MatchupSide, mine: bool, size: f32, k: Sig) -> El {
    let circle = el().size(size, size).radius(size / 2.0).border(1.0, k.border).center();
    match crate::media::logo(side.logo.as_deref(), size) {
        Some(p) => circle.fill(k.surface).pixels_fit(&p, rune::SurfaceFit::Fill).test_id(images::IMAGE),
        None => {
            let fill = manager_color(side.team_id, mine, k);
            circle
                .fill(fill)
                .child(text(initials(side.name.trim())).font(rune::tok::TextStyle::new((size * 0.36).round(), 800.0)).color(if mine {
                    k.bg
                } else {
                    rune::Color::WHITE
                }))
                .test_id(images::FALLBACK)
        }
    }
    .role("img")
    .label(side.name.trim().to_string())
}

/// The phone's: the league, both sides and where it stands, the same rows for every kind.
#[cfg(feature = "phone")]
fn phone_matchup(l: &FantasyLeague, m: &Matchup, in_play: (usize, usize), k: Sig) -> El {
    let mut head = row().w_full().min_w(0.0).h(18.0).gap(7.0).center_y();
    if in_play.0 > 0 {
        head = head.child(led_lit(8.0).key(format!("narrow-led-{}", l.id)).role("img").label("Starters in play"));
    }
    if let Some(lg) = sport_league(&m.sport) {
        head = head.child(images::league_logo(lg, 16.0));
    }
    head = head
        .child(label(league_name(l, m), k).key(format!("narrow-league-{}", l.id)).truncate().w(0.0).grow(1.0).min_w(0.0))
        .child(label(super::matchup::period_label(m), k).shrink_by(0.0));
    let theirs = m.opponent.as_ref();
    let side = |s: &MatchupSide, mine: bool| {
        let behind = theirs.is_some_and(|o| if mine { m.mine.score < o.score } else { o.score < m.mine.score });
        let ink = if behind { k.muted } else { k.fg };
        row()
            .key(format!("narrow-{}-{}", l.id, if mine { "mine" } else { "theirs" }))
            .w_full()
            .min_w(0.0)
            .h(32.0)
            .gap(10.0)
            .center_y()
            .child(text(s.name.trim().to_string()).font(TEXT_SM_SEMI).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0))
            .child(text(score_text(m, s.score)).font(num_style(26.0)).color(ink).shrink_by(0.0))
    };
    let c = col().w_full().min_w(0.0).child(head).child(side(&m.mine, true).mt(8.0));
    let foot = |said: String, bar: El| {
        row()
            .key(format!("narrow-meta-{}", l.id))
            .w_full()
            .min_w(0.0)
            .h(15.0)
            .mt(8.0)
            .gap(10.0)
            .center_y()
            .child(label(said, k).shrink_by(0.0))
            .child(bar)
    };
    let Some(o) = theirs else {
        return c
            .child(row().h(32.0).center_y().child(text("Bye week").font(TEXT_SM).color(k.muted)))
            .child(foot(in_play_text(in_play), el()));
    };
    let c = c.child(side(o, false));
    let across = |e: El| e.w(0.0).grow(1.0).min_w(0.0);
    match m.categories.as_ref().filter(|c| !c.is_empty()) {
        Some(cats) => {
            let (w, lo, t) = tally(cats);
            let mut strip = row().gap(3.0).role("img").label(format!("{} categories", record_text(w, lo, t)));
            // Won first, then level, then lost: how it stands reads as one bar.
            let rank = |c: &str| ["mine", "tie", "opponent"].iter().position(|x| *x == c).unwrap_or(1);
            let mut all: Vec<&str> = cats.iter().map(|c| c.leader.as_deref().unwrap_or("")).collect();
            all.sort_by_key(|c| rank(c));
            for leader in all {
                let cell = el().h(6.0).w(0.0).grow(1.0).min_w(0.0).radius(2.0);
                strip = strip.child(match leader {
                    "mine" => cell.fill(k.fg),
                    "opponent" => cell.fill(k.muted.alpha(0.3)),
                    _ => cell.fill(k.muted.alpha(0.65)),
                });
            }
            c.child(foot(in_play_text(in_play), across(strip)))
        }
        None => {
            let total = m.mine.score + o.score;
            let share = if total > 0.0 { m.mine.score / total } else { 0.5 };
            let bar = |w: f64, ink| el().h(6.0).w(0.0).grow(w.max(0.02) as f32).min_w(0.0).radius(2.0).fill(ink);
            let both = row()
                .gap(3.0)
                .role("img")
                .label(format!("{} of the points are yours", crate::ui::format::pct(share)))
                .child(bar(share, k.fg))
                .child(bar(1.0 - share, k.muted.alpha(0.3)));
            c.child(foot(in_play_text(in_play), across(both)))
        }
    }
}

/// `phone`: as the web's are on one, names without their avatars.
fn matchup_body(l: &FantasyLeague, m: &Matchup, in_play: (usize, usize), phone: bool, k: Sig) -> El {
    let name = league_name(l, m);
    // The league: its sport's mark and provider, in the label face, apart from the teams.
    let mut league = row().w_full().gap(8.0).center_y().min_w(0.0);
    if let Some(lg) = sport_league(&m.sport) {
        league = league.child(images::league_logo(lg, 18.0));
    }
    let mut meta = row().gap(6.0).center_y().min_w(0.0);
    if in_play.0 > 0 {
        meta = meta.child(led_lit(6.0).key(format!("narrow-led-{}", l.id)).role("img").label("Starters in play"));
    }
    meta = meta.child(label(format!("{} league · {}", provider(l), super::matchup::period_label(m)), k));
    league = league.child(
        col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(name.to_uppercase())
                    .key(format!("narrow-league-{}", l.id))
                    .font(LABEL_3XS_BOLD)
                    .color(k.fg.alpha(0.85))
                    .wrap()
                    .max_lines(2)
                    .help_when_truncated(name.clone())
                    .min_w(0.0),
            )
            .child(meta),
    );
    let theirs = m.opponent.as_ref();
    let lead = theirs.map(|o| m.mine.score.partial_cmp(&o.score)).unwrap_or(None);
    let side = |s: &MatchupSide, mine: bool| {
        let leads = match lead {
            Some(std::cmp::Ordering::Greater) => mine,
            Some(std::cmp::Ordering::Less) => !mine,
            _ => true,
        };
        let ink = if leads { k.fg } else { k.muted };
        let mut meta = vec![];
        if mine {
            meta.push("You".to_string());
        }
        if let Some(r) = &s.record {
            meta.push(r.clone());
        }
        let n = s.name.trim().to_string();
        row()
            .key(format!("narrow-{}-{}", l.id, if mine { "mine" } else { "theirs" }))
            .w_full()
            .gap(8.0)
            .center_y()
            .min_w(0.0)
            .children((!phone).then(|| team_avatar(s, mine, 28.0, k)))
            .child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(n.clone()).font(TEXT_SM_SEMI).color(ink).wrap().max_lines(2).help_when_truncated(n).min_w(0.0))
                    .child(label(meta.join(" · "), k)),
            )
            .child(text(score_text(m, s.score)).font(num_style(26.0)).color(ink))
    };
    let mut c = col().w_full().min_w(0.0).gap(8.0).child(league).child(el().h(1.0).w_full().fill(k.border)).child(side(&m.mine, true));
    let Some(o) = theirs else {
        return c.child(label("Bye week", k));
    };
    c = c.child(side(o, false));
    // The meter: categories one cell each, or the Viewer's points against their projection.
    let (left, right) = match &m.categories {
        Some(cats) if !cats.is_empty() => {
            let (w, lo, t) = tally(cats);
            let theirs_c = matchup_colors(m.mine.team_id, o.team_id, true, k).1;
            let mut strip = row().w_full().gap(3.0).role("img").label(format!("{} categories", record_text(w, lo, t)));
            for cat in cats {
                let cell = el().h(6.0).w(0.0).grow(1.0).min_w(0.0).radius(2.0);
                strip = strip.child(match cat.leader.as_deref() {
                    Some("mine") => cell.fill(k.fg),
                    Some("opponent") => cell.fill(theirs_c),
                    Some("tie") => cell.fill(k.muted.alpha(0.5)),
                    _ => well(cell, k),
                });
            }
            c = c.child(strip);
            (format!("{} categories", record_text(w, lo, t)), in_play_text(in_play))
        }
        _ => {
            let value = match m.mine.projected {
                Some(p) if p > 0.0 => m.mine.score / p,
                _ => {
                    let total = m.mine.score + o.score;
                    if total > 0.0 { m.mine.score / total } else { 0.5 }
                }
            };
            c = c.child(segmented_meter(value, 20, true, k));
            let proj = match (m.mine.projected, o.projected) {
                (Some(a), Some(b)) => format!("Proj {}–{}", score_text(m, a), score_text(m, b)),
                (Some(a), None) => format!("Proj {}", score_text(m, a)),
                _ => String::new(),
            };
            (in_play_text(in_play), proj)
        }
    };
    c.child(
        row()
            .key(format!("narrow-meta-{}", l.id))
            .w_full()
            .gap(8.0)
            .justify_between()
            .child(label(left, k).truncate().shrink().min_w(0.0))
            .child(label(right, k).truncate().shrink().min_w(0.0)),
    )
}

// ---------------------------------------------------------------- Predictions

fn title_of(p: &Prediction) -> String {
    format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)
}

fn leg_games(p: &Prediction) -> Vec<&GameSummary> {
    let mut v: Vec<&GameSummary> = vec![];
    for g in p.legs.iter().filter_map(|l| l.game.as_ref()) {
        if !v.iter().any(|x| x.id == g.id) {
            v.push(g);
        }
    }
    v
}

fn is_live(g: &GameSummary) -> bool {
    matches!(g.status.as_str(), "live" | "delayed")
}

/// Its Games' state in a few words: "2 LIVE · 3 TO GO · NEXT SUN 1:00 PM", or one Game's.
fn games_text(p: &Prediction) -> String {
    let games = leg_games(p);
    if let [g] = games.as_slice() {
        return format!("{} @ {} · {}", g.away_team.abbreviation, g.home_team.abbreviation, game_status(g));
    }
    let live = games.iter().filter(|g| is_live(g)).count();
    let mut upcoming: Vec<&&GameSummary> = games.iter().filter(|g| !is_live(g) && g.status != "final").collect();
    upcoming.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    let fin = games.iter().filter(|g| g.status == "final").count();
    let mut parts = vec![];
    if live > 0 {
        parts.push(format!("{live} live"));
    }
    if let Some(next) = upcoming.first() {
        parts.push(format!("{} to go", upcoming.len()));
        if live == 0 {
            parts.push(format!("next {}", game_status(next)));
        }
    }
    if fin > 0 && parts.len() < 2 {
        parts.push(format!("{fin} final"));
    }
    parts.join(" · ").to_uppercase()
}

/// "180/225 yds" from a Leg's progress.
fn progress_text(l: &Leg) -> Option<String> {
    l.progress.as_ref().map(|pr| format!("{}/{} {}", num(pr.current), num(pr.target), pr.label.to_lowercase()))
}

/// What VoiceOver reads for a Prediction card.
fn prediction_label(p: &Prediction) -> String {
    let hit = p.legs.iter().filter(|l| l.status == "won").count();
    let mut t = if p.kind == "combo" {
        format!(
            "{}-leg combo, {hit} of {} hit: {}",
            p.legs.len(),
            p.legs.len(),
            p.legs.iter().map(|l| l.title.as_str()).collect::<Vec<_>>().join(", ")
        )
    } else {
        title_of(p)
    };
    if let Some(c) = p.chance {
        t.push_str(&format!(". {} chance", pct(c)));
        if let Some(e) = p.entry_chance {
            t.push_str(&format!(", from {} at entry", pct(e)));
        }
    }
    let age = p.price_age(Utc::now());
    if let Some(v) = p.value {
        t.push_str(&format!(". Worth {} {}, of a possible {}", money(v), age.as_deref().unwrap_or("now"), money(p.most())));
    }
    if let Some(pr) = p.legs.iter().find_map(progress_text) {
        t.push_str(&format!(". {pr}"));
    }
    t.push_str(&format!(". {}", games_text(p).to_lowercase()));
    t
}

fn leg_glyph(status: &str, k: Sig) -> (&'static str, rune::Color) {
    match status {
        "won" => ("●", k.gain),
        "lost" => ("×", k.live),
        "between" => ("–", k.muted),
        _ => ("○", k.muted),
    }
}

/// A Leg's Team in its Game (a Player's, or the side it backs).
fn leg_team(l: &Leg) -> Option<&crate::api::TeamRef> {
    let g = l.game.as_ref()?;
    let id = l.team_id.as_deref()?;
    [&g.away_team, &g.home_team].into_iter().find(|t| t.id == id)
}

/// Legs shown on a combo's card before "+N more".
const LEGS_SHOWN: usize = 5;

/// `phone`: as the web's cards are on one (three Legs, a line each; what it pays is on its own
/// screen; the figures at the foot, so cards of a height line up).
fn prediction_body(p: &Prediction, phone: bool, k: Sig) -> El {
    let tone = |d: f64, k: Sig| if phone && d < 0.0 { k.negative } else { tone(d, k) };
    let legs_shown = if phone { 3 } else { LEGS_SHOWN };
    let games = leg_games(p);
    let live = games.iter().any(|g| is_live(g));
    let hit = p.legs.iter().filter(|l| l.status == "won").count();
    let combo = p.kind == "combo";
    // What it is and its Games: a combo's legs and hits, or a single's Game with its marks.
    let mut head = row().w_full().gap(6.0).center_y().min_w(0.0).child(led(live));
    if !combo && let Some(g) = games.first() {
        // A phone's card has room for the Game's clock or the league's mark.
        if !phone {
            head = head.child(images::league_logo(g.league, 14.0));
        }
        head = head.child(images::team_logo(&g.away_team, 16.0)).child(images::team_logo(&g.home_team, 16.0));
    }
    if combo {
        head = head.child(label(format!("{} legs · {hit} hit", p.legs.len()), k));
    }
    head = head.child(el().w(0.0).grow(1.0)).child(
        text(games_text(p))
            .key(format!("narrow-games-{}", p.id))
            .font(LABEL_3XS)
            .color(if live { k.live } else { k.muted })
            .truncate()
            .help_when_truncated(games_text(p))
            .shrink()
            .min_w(0.0),
    );
    let mut c = col().w_full().min_w(0.0).gap(8.0).child(head);
    if combo {
        let mut legs = col().key(format!("narrow-legs-{}", p.id)).w_full().min_w(0.0).gap(4.0);
        for (i, l) in p.legs.iter().take(legs_shown).enumerate() {
            let (g, gc) = leg_glyph(l.state(), k);
            let right = match l.state() {
                "won" => "HIT".into(),
                "lost" => "MISS".into(),
                "between" => l.chance.map_or("SETTLED".into(), |c| format!("SETTLED {}", pct(c))),
                _ => l.chance.map(pct).unwrap_or_default(),
            };
            let mut r = row().key(format!("narrow-leg-{}-{i}", p.id)).w_full().min_w(0.0).gap(6.0).items_start();
            r = r.child(text(g).font(TEXT_XS).color(gc).w(10.0)).child(match leg_team(l) {
                Some(t) => images::team_logo(t, 14.0),
                None => el().size(14.0, 14.0),
            });
            // The leg in full (two lines before it trails off), and a stat's progress under it.
            let mut words = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(
                text(l.title.clone())
                    .font(TEXT_XS_SEMI)
                    .color(k.fg)
                    .wrap()
                    .max_lines(if phone { 1 } else { 2 })
                    .help_when_truncated(l.title.clone())
                    .min_w(0.0),
            );
            if let (Some(pr), Some(t)) = (l.progress.as_ref().filter(|_| !phone), progress_text(l)) {
                let share = if pr.target > 0.0 { pr.current / pr.target } else { 0.0 };
                words = words.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(label(t, k))
                        .child(col().w(0.0).grow(1.0).max_w(90.0).child(segmented_meter(share, 10, true, k))),
                );
            }
            legs = legs.child(r.child(words).child(text(right).font(LABEL_3XS).color(k.muted)));
        }
        if p.legs.len() > legs_shown {
            legs = legs.child(label(format!("+{} more legs", p.legs.len() - legs_shown), k).pl(16.0));
        }
        c = c.child(legs);
    } else {
        let t = title_of(p);
        c = c.child(
            text(t.clone())
                .key(format!("narrow-title-{}", p.id))
                .font(TEXT_SM_SEMI)
                .color(k.fg)
                .wrap()
                .max_lines(2)
                .help_when_truncated(t)
                .min_w(0.0),
        );
    }
    // The odds now, how far they moved since entry, and the money.
    let mut odds = row().w_full().gap(8.0).items_end().min_w(0.0).child(
        text(p.chance.map(pct).unwrap_or_else(|| "—".into())).key(format!("narrow-odds-{}", p.id)).font(num_style(28.0)).color(k.fg),
    );
    if let (Some(now), Some(e)) = (p.chance, p.entry_chance) {
        let mv = ((now - e) * 100.0).round();
        let arrow = if mv > 0.0 {
            "▲"
        } else if mv < 0.0 {
            "▼"
        } else {
            "·"
        };
        odds = odds.child(
            col()
                .pb(4.0)
                .child(text(format!("{arrow} {}", mv.abs())).font(TEXT_XS_BOLD).color(tone(mv, k)))
                .child(label(p.price_age(Utc::now()).unwrap_or_else(|| format!("from {}", pct(e))), k)),
        );
    }
    let mut money_col = col().gap(1.0).items_end().pb(2.0);
    if let Some(v) = p.value {
        let d = v - p.cost;
        money_col = money_col
            .child(text(money(v)).key(format!("narrow-worth-{}", p.id)).font(TEXT_XS_BOLD).color(k.fg))
            .child(text(format!("of {}", money(p.most()))).key(format!("narrow-most-{}", p.id)).font(TEXT_XS).color(k.muted))
            .child(text(signed(d)).font(TEXT_XS_SEMI).color(tone(d, k)));
    } else {
        money_col = money_col.child(label(format!("Pays {}", money(p.most())), k));
    }
    if phone {
        c = c.grow(1.0).child(el().h(0.0).grow(1.0));
    }
    c = c.child(odds.child(el().w(0.0).grow(1.0)).child(money_col));
    if let Some(ch) = p.chance {
        c = c.child(segmented_meter(ch, 20, true, k));
    }
    // A single's stat: how far along it is.
    if !combo && let Some(pr) = p.legs.first().and_then(|l| l.progress.as_ref()) {
        let share = if pr.target > 0.0 { pr.current / pr.target } else { 0.0 };
        c = c.child(
            row()
                .key(format!("narrow-progress-{}", p.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(format!("{} / {} {}", num(pr.current), num(pr.target), pr.label.to_lowercase())).font(TEXT_XS_BOLD).color(k.fg))
                .child(col().w(0.0).grow(1.0).child(segmented_meter(share, 12, true, k))),
        );
    }
    c
}

// ---------------------------------------------------------------- The bar over the feed

/// What the "ONLY …" bar says while the feed is narrowed: short enough to read whole.
pub fn summary(s: &State, n: &Narrow) -> Option<String> {
    match n {
        Narrow::Prediction(id) => {
            let p = s.preds.ready()?.0.predictions.iter().find(|p| &p.id == id)?;
            let mut t = if p.kind == "combo" {
                let hit = p.legs.iter().filter(|l| l.status == "won").count();
                let first = p.legs.first().map(|l| format!("{} + {} more · ", l.title, p.legs.len() - 1)).unwrap_or_default();
                format!("{first}{hit}/{} legs hit", p.legs.len())
            } else {
                title_of(p)
            };
            if let Some(pr) = p.legs.iter().find_map(progress_text).filter(|_| p.kind != "combo") {
                t.push_str(&format!(" · {pr}"));
            }
            if let Some(c) = p.chance {
                t.push_str(&format!(" · {}", pct(c)));
            }
            if let Some(v) = p.value {
                t.push_str(&format!(" · worth {}", money(v)));
            }
            Some(t)
        }
        Narrow::Matchup(id) => {
            let l = s.fantasy.ready()?.leagues.iter().find(|l| &l.id == id)?;
            let m = l.matchup.as_ref()?;
            Some(match &m.opponent {
                Some(o) => format!(
                    "{} {} – {} {} · {}",
                    m.mine.name.trim(),
                    score_text(m, m.mine.score),
                    score_text(m, o.score),
                    o.name.trim(),
                    league_name(l, m)
                ),
                None => format!("{} · bye week · {}", m.mine.name.trim(), league_name(l, m)),
            })
        }
    }
}
