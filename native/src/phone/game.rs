//! A Game, pushed over the Timeline: its score pinned (GamePane.tsx `PaneHeader`), what's going on
//! now, the linescore, then its Plays as the web's thread has them (the home Team from the
//! right) or its box score (GameView.tsx, BoxScore.tsx).

use rune::tok::TextStyle;
use rune::{Align, El, Tx, col, el, icon, row, text};

use super::line::stage;
use super::nav::{self, Page};
use super::outlook::{self, Tab};
use super::{FADE, Frame, TOUCH, icons, timeline};
use crate::api::detail::{SituationDetail, situation_detail};
use crate::api::{BoxTable, GameBox, GameDetail, GameSummary, Side, TeamRef, TimelineItem};
use crate::app::entity::{BoxView, scoring_plays};
use crate::app::{Load, State};
use crate::timeline::{game_stakes, is_live};
use crate::ui::boxscore::{Leader, category_name, cut_columns, stat_leader, stat_lean, team_stats_of};
use crate::ui::charts::{build_flow, flow_dots, flow_nearest, flow_plot};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::wide::{Names, last_w};
use crate::ui::{field, images};

/// Plays drawn at first, and how many more as the end comes near.
const PLAYS: usize = 80;
/// The line's height, its clock's ticks under it.
const LEAD_H: f32 = 236.0;

/// A Game's screen, as the Viewer left it.
#[derive(Clone, Copy)]
pub struct Look {
    /// None: not chosen, so where they came from decides.
    pub tab: Option<Tab>,
    pub plays: usize,
}

impl Default for Look {
    fn default() -> Self {
        Look { tab: None, plays: PLAYS }
    }
}

pub fn started(g: &GameSummary) -> bool {
    is_live(g) || g.status == "final"
}

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let k = f.k;
    let load = nav::game(s, id);
    let read = load.and_then(Load::ready).map(|d| &**d);
    let Some(g) = nav::fresh(s, id, read.map(|d| &d.game)) else {
        let body = match load {
            Some(Load::Failed(why)) => nav::problem("game", why, k),
            _ => nav::waiting("game", &[120.0, 56.0, 56.0], k),
        };
        return nav::screen("game", None, label("Game", k), None, col().child(body), f, |e| e);
    };
    let mut title = row().gap(8.0).center_y().min_w(0.0);
    if is_live(g) && stage::past(id).is_none() {
        title = title.child(led_lit(8.0).key("live-dot"));
    }
    // Under a finger on the line, the clock is the moment's.
    let past = stage::past(id);
    let clock = past.as_ref().map_or_else(|| game_status(g), |p| p.1.clone());
    title = title.child(label(format!("{} · {clock}", g.league.label()), k).key("clock").truncate().shrink().min_w(0.0));
    let mut body = col().gap(14.0).children(s.phone.refreshing.then(|| timeline::reading_again(k)));
    if started(g) {
        body = body.child(row().mx(-16.0).mt(-6.0).child(stage::hero(s, g, [f.width, LEAD_H], k)));
    }
    body = body.children(super::card::show(s, Some(g), k));
    if let Some(now) = situation(g, read, k) {
        body = body.child(now);
    }
    body = match load {
        Some(Load::Failed(why)) => body.child(nav::problem("game", why, k)),
        Some(Load::Ready(d)) if started(g) => {
            let look = s.phone.games.get(id).copied().unwrap_or_default();
            let need = outlook::of_game(s, id);
            // Opened from Need, it starts there; with nothing needed (any more), on the Plays.
            let start = if outlook::showing(s) { Tab::Need } else { Tab::Plays };
            let on = look.tab.unwrap_or(start);
            let on = if on == Tab::Need && need.is_none() { Tab::Plays } else { on };
            body = body.child(outlook::tabs(id, on, need.is_some(), k));
            match (on, need) {
                (Tab::Need, Some(o)) => outlook::detail(o, g, f, body).children(kalshi(s, g, d, k)),
                (Tab::Box, _) => {
                    let by = d.box_score.as_ref().and_then(|b| linescore(b, g, f));
                    box_score(s, d, g, f, body.children(by))
                }
                _ => plays(s, d, g, look, f, body.children(kalshi(s, g, d, k))),
            }
        }
        Some(Load::Ready(d)) => {
            let what = match g.status.as_str() {
                "postponed" => "This game was postponed.".to_string(),
                _ => match start_time(&g.starts_at) {
                    Some(at) => format!("Starts at {at}"),
                    None => "Not started".into(),
                },
            };
            let body = match &d.preview {
                Some(p) if g.status == "scheduled" => {
                    body.child(super::preview::view(g, p, d.kalshi.as_ref().map(|m| (m, s.more.price_display)), k))
                }
                _ => body.child(quiet("not-started", &what, k)).children(kalshi(s, g, d, k)),
            };
            // "Postponed", with why, comes as a Play does.
            if d.items.is_empty() { body } else { plays(s, d, g, Look::default(), f, body) }
        }
        _ => body.child(nav::waiting("plays", &[56.0, 84.0, 56.0, 56.0, 84.0], k)),
    };
    let more = id.to_string();
    let total = read.map_or(0, |d| d.items.len());
    nav::screen("game", None, title, Some(scoreboard(g, past.map(|p| p.0), f)), body, f, |feed| {
        feed.on_scroll_offset(timeline::on_pull).on_scroll_tail_gap_if(900.0, move |s: &mut State, far| {
            let look = s.phone.games.entry(more.clone()).or_default();
            if far || look.tab == Some(Tab::Box) || look.plays >= total {
                return false;
            }
            look.plays += PLAYS;
            true
        })
    })
}

/// The Game on Kalshi, until it's over: a Final's markets are closed.
fn kalshi(s: &State, g: &GameSummary, d: &GameDetail, k: Sig) -> Option<El> {
    let open = is_live(g) || g.status == "scheduled";
    d.kalshi.as_ref().filter(|_| open).map(|m| super::lines::view(g, m, s.more.price_display, k))
}

/// A sentence in a well, where there's nothing else to show.
pub fn quiet(key: &'static str, what: &str, k: Sig) -> El {
    well(wrapping(what.to_string()).key(key).role("status").font(TEXT_SM).color(k.muted).align(Align::Center), k)
        .w_full()
        .px(16.0)
        .py(28.0)
        .radius(18.0)
}

// ---------------------------------------------------------------- The score

/// The largest score, mark, abbreviation and gap that both sides have room for: a phone's width is
/// short of three figures each way at larger text.
fn score_sizes(g: &GameSummary, width: f32) -> (f32, f32, f32, f32) {
    const SIZES: [(f32, f32, f32, f32); 4] =
        [(42.0, 32.0, 17.0, 8.0), (34.0, 26.0, 15.0, 6.0), (27.0, 20.0, 13.0, 5.0), (22.0, 16.0, 12.0, 4.0)];
    let fits = |&(figure, mark, abbr, gap): &(f32, f32, f32, f32)| {
        let room = (width - 32.0 - 2.0 * (gap + 2.0) - 10.0) / 2.0;
        [(&g.away_team, g.score.away), (&g.home_team, g.score.home)].into_iter().all(|(t, score)| {
            let rank = if t.rank.is_some() { 17.0 } else { 0.0 };
            let digits = num(score).chars().count() as f32;
            mark + rank + t.abbreviation.chars().count() as f32 * abbr * 0.78 + digits * figure * 0.62 + 3.0 * gap <= room
        })
    };
    SIZES.into_iter().find(fits).unwrap_or(SIZES[3])
}

/// Each Team by its mark, abbreviation and score, its name under them, and the Viewer's Stakes.
fn scoreboard(g: &GameSummary, past: Option<(f64, f64)>, f: Frame) -> El {
    let k = f.k;
    let on = started(g);
    let (figure, mark_w, abbr, gap_w) = score_sizes(g, f.width);
    let side = |t: &TeamRef, mine: f64, theirs: f64, home: bool| {
        let ink = if on && mine < theirs { k.muted } else { k.fg };
        let mut name = row().gap(3.0).items_end();
        if let Some(r) = t.rank {
            name = name.child(text(num(r)).font(TextStyle::new(11.0, 700.0)).color(k.muted));
        }
        name = name.child(text(t.abbreviation.clone()).font(TextStyle::new(abbr, 700.0)).color(k.fg));
        let mark = images::team_logo(t, mark_w);
        let points = on.then(|| {
            let name = if home { "score-home" } else { "score-away" };
            // The score as it was isn't the score: it doesn't roll.
            if past.is_some() {
                text(num(mine)).key(name).font(num_style(figure)).color(ink)
            } else {
                stage::figure(name, num(mine), num_style(figure), ink, k)
            }
        });
        let gap = || el().w(0.0).grow(1.0);
        let mut top = row().w_full().h(44.0).gap(gap_w).center_y();
        top = if home {
            top.children(points).child(gap()).child(name).child(mark)
        } else {
            top.child(mark).child(name).child(gap()).children(points)
        };
        let full =
            text(t.name.clone().filter(|n| *n != t.abbreviation).unwrap_or_default()).font(TEXT_XS).color(k.muted).truncate().w_full();
        let id = t.id.clone();
        col()
            .key(if home { "team-home" } else { "team-away" })
            .role("button")
            .label(format!("{} team", t.name.clone().unwrap_or_else(|| t.abbreviation.clone())))
            .focusable(true)
            .press_scale(0.98)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .child(top)
            .child(if home { full.align(Align::End) } else { full })
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Team(id.clone()), tx))
    };
    let (a, h) = (&g.away_team, &g.home_team);
    let (away, home) = past.unwrap_or((g.score.away, g.score.home));
    let said = if on {
        format!("{} {}, {} {}", a.abbreviation, num(g.score.away), h.abbreviation, num(g.score.home))
    } else {
        format!("{} at {}", a.abbreviation, h.abbreviation)
    };
    let mut c = col().key("scoreboard").role("group").label(said).w_full().px(16.0).pb(10.0).gap(8.0).child(
        row()
            .w_full()
            .gap(gap_w + 2.0)
            .child(side(a, away, home, false))
            .child(row().h(44.0).center_y().child(text(if on { "–" } else { "@" }).font(LABEL_3XS).color(k.muted)))
            .child(side(h, home, away, true)),
    );
    if let Some(l) = timeline::stake_line(game_stakes(g), f.width - 32.0, k) {
        c = c.child(l.key("game-stakes"));
    }
    c
}

/// A reading: its label over its value, which wraps rather than being cut short.
pub fn reading(name: &str, value: El, k: Sig) -> El {
    col().w(0.0).grow(1.0).min_w(0.0).gap(5.0).items_center().child(label(name, k)).child(value)
}

pub fn words(t: impl Into<String>, k: Sig) -> El {
    wrapping(t).font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.fg).align(Align::Center)
}

/// Readings side by side in one well.
pub fn readings(key: &'static str, cells: Vec<El>, k: Sig) -> El {
    well(row(), k).key(key).w_full().min_w(0.0).gap(8.0).px(10.0).py(12.0).radius(18.0).children(cells)
}

/// What's going on in a live Game: the count, outs and bases; the down and who has the ball;
/// hockey's strength. Basketball's clock is in the title already.
fn situation(g: &GameSummary, read: Option<&GameDetail>, k: Sig) -> Option<El> {
    if g.status != "live" {
        return None;
    }
    let detail = situation_detail(g).or_else(|| read.and_then(|d| situation_detail(&d.game)))?;
    Some(match detail {
        SituationDetail::Mlb(m) => {
            let mut cells = vec![];
            if let (Some(b), Some(st)) = (m.balls, m.strikes) {
                cells.push(reading("Count", words(format!("{}-{}", num(b), num(st)), k), k));
            }
            if let Some(o) = m.outs {
                cells.push(reading("Outs", field::outs(o, k).h(20.0), k));
            }
            cells.push(reading("Bases", field::bases(m.on_first, m.on_second, m.on_third, 32.0, true, k), k));
            let who: Vec<String> =
                [m.batter.map(|b| format!("{b} batting")), m.pitcher.map(|p| format!("{p} pitching"))].into_iter().flatten().collect();
            let c = col().key("situation").w_full().gap(6.0).child(readings("situation-now", cells, k));
            if who.is_empty() { c } else { c.child(wrapping(who.join(" · ")).font(TEXT_XS).color(k.muted).px(4.0)) }
        }
        SituationDetail::Nfl(d) | SituationDetail::Cfb(d) => {
            let mut cells = vec![];
            if let Some(p) = d.possession {
                cells.push(reading("Ball", words(p, k), k));
            }
            cells.push(reading("Down", words(d.down_distance?, k).color(k.live), k));
            readings("situation", cells, k)
        }
        SituationDetail::Nhl(h) => {
            let strength = if h.intermission { "Intermission".to_string() } else { h.strength? };
            let low = strength.to_lowercase();
            let hot = low.contains("power play") || low.contains("pulled");
            readings("situation", vec![reading("Strength", words(strength, k).color(if hot { k.live } else { k.fg }), k)], k)
        }
        SituationDetail::Nba(_) | SituationDetail::Cbb(_) => return None,
    })
}

/// Score by segment: the Teams and the totals stay put, extra innings scroll between them.
pub fn linescore(b: &GameBox, g: &GameSummary, f: Frame) -> Option<El> {
    let (ls, k) = (&b.linescore, f.k);
    if ls.segments.is_empty() {
        return None;
    }
    const HEAD: f32 = 26.0;
    const ROW: f32 = 38.0;
    let figure = TextStyle::new(13.0, 400.0).features("\"tnum\"");
    let line = |e: El, w: f32| el().w(w).h(ROW).center().border_sides([1.0, 0.0, 0.0, 0.0], k.border).child(e);
    let head = |t: &str, w: f32| el().w(w).h(HEAD).center().child(text(t.to_string()).font(LABEL_3XS).color(k.muted));
    // Nine innings and R, H, E side by side on a phone.
    let (team_w, total_w) = if ls.segments.len() > 6 { (66.0, 24.0) } else { (70.0, 32.0) };
    let totals = ls.total_columns.len() as f32 * total_w + 8.0;
    let room = f.width - 32.0 - 2.0 - team_w - totals;
    let mut widths = vec![22.0f32; ls.segments.len()];
    cut_columns(&mut widths, room);
    let w = widths.first().copied().unwrap_or(22.0);
    let team = |t: &TeamRef| {
        row()
            .w(team_w)
            .h(ROW)
            .pl(10.0)
            .gap(5.0)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
            .child(images::team_logo(t, 18.0))
            .child(text(t.abbreviation.clone()).font(TextStyle::new(13.0, 600.0)).color(k.fg))
    };
    let by = |v: &[Option<f64>]| {
        let mut r = row();
        for i in 0..ls.segments.len() {
            let t = v.get(i).copied().flatten().map_or_else(|| "–".to_string(), num);
            r = r.child(line(text(t).font(figure).color(k.fg.alpha(0.75)), w));
        }
        r
    };
    let mut names = row();
    for seg in &ls.segments {
        names = names.child(head(seg, w));
    }
    let sums = |v: &[f64]| {
        let mut r = row().pr(8.0).h(ROW).border_sides([1.0, 0.0, 0.0, 0.0], k.border);
        for (i, t) in v.iter().enumerate() {
            let (font, ink) = if i == 0 { (TextStyle::new(13.0, 700.0).features("\"tnum\""), k.fg) } else { (figure, k.fg.alpha(0.75)) };
            r = r.child(el().w(total_w).h(ROW).center().child(text(num(*t)).font(font).color(ink)));
        }
        r
    };
    let mut total_names = row().pr(8.0);
    for t in &ls.total_columns {
        total_names = total_names.child(head(t, total_w));
    }
    let middle = col().child(names).child(by(&ls.away)).child(by(&ls.home));
    Some(
        panel(k).key("linescore").role("table").label("Score by segment").pt(2.0).child(
            row()
                .w_full()
                .min_w(0.0)
                .child(col().child(el().size(team_w, HEAD)).child(team(&g.away_team)).child(team(&g.home_team)))
                .child(
                    row()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(row().key("segments").w(0.0).grow(1.0).min_w(0.0).child(middle).scroll_x().scroll_edge_fade(FADE)),
                )
                .child(
                    col()
                        .border_sides([0.0, 0.0, 0.0, 1.0], k.border)
                        .child(total_names)
                        .child(sums(&ls.away_totals))
                        .child(sums(&ls.home_totals)),
                ),
        ),
    )
}

// ---------------------------------------------------------------- Plays

/// The Game's Plays, newest first, as chat: the away Team from the left, the home Team from the
/// right.
fn plays(s: &State, d: &GameDetail, g: &GameSummary, look: Look, f: Frame, body: El) -> El {
    if d.items.is_empty() && !is_live(g) {
        return body.child(quiet("no-plays", "No plays in this game.", f.k));
    }
    let shown: Vec<&TimelineItem> = d.items.iter().rev().take(look.plays).collect();
    let mut list = col().key("game-plays").w_full().min_w(0.0).gap(14.0).role("list").label("Plays");
    if let Some((side, said)) = timeline::typing(g) {
        list = list.child(timeline::typing_row(g, side, said, true, f.k));
    } else if shown.is_empty() {
        list = list.child(quiet("no-plays", "No plays in this game yet.", f.k));
    }
    for c in timeline::clusters(&shown) {
        list = list.child(timeline::cluster(s, &c, false, true, f));
    }
    body.child(list)
}

// ---------------------------------------------------------------- Box score

fn box_score(s: &State, d: &GameDetail, g: &GameSummary, f: Frame, mut body: El) -> El {
    let k = f.k;
    if let Some(c) = flow(s, d, g, f) {
        body = body.child(col().w_full().gap(4.0).child(section_label("Game flow", None, None, k)).child(c));
    }
    match &d.box_score {
        Some(b) if !b.tables.is_empty() => body.child(box_card(s, b, g, f)),
        _ => body.child(quiet("no-box", "No box score yet.", k)),
    }
}

/// Each Team's score over the Game; a tap finds the nearest scoring play, which reads under it
/// (GameFlow.tsx, KeyPlays.tsx).
fn flow(s: &State, d: &GameDetail, g: &GameSummary, f: Frame) -> Option<El> {
    let k = f.k;
    let flow = build_flow(&d.items, g.league);
    if flow.end < 2.0 {
        return None;
    }
    // The latest scoring play until another is picked.
    let latest = || scoring_plays(&d.items).last().map(|i| i.id.clone());
    let pick = s.game_ui(&g.id).flow_pick.or_else(latest);
    let w = f.width - 32.0 - 2.0 - 20.0;
    let (a, h) = (&g.away_team.abbreviation, &g.home_team.abbreviation);
    let key = |name: &str, dashed: bool| {
        let bar = |w: f32| el().size(w, 2.0).fill(if dashed { k.muted } else { k.fg });
        let mark = if dashed { row().gap(2.0).child(bar(5.0)).child(bar(5.0)) } else { bar(12.0) };
        row().gap(5.0).center_y().child(mark).child(text(name.to_string()).font(LABEL_3XS).color(k.muted))
    };
    let mut now = row().gap(6.0).center_y();
    if is_live(g) {
        now = now.child(led_lit(8.0));
    }
    let word = if is_live(g) { " · live" } else { " · Final" };
    now = now.child(text(format!("{a} {} – {} {h}{word}", num(g.score.away), num(g.score.home))).font(TEXT_XS_SEMI).color(k.fg));
    let mut plot = flow_plot(g, &flow, pick.as_deref(), w, k);
    let dots = flow_dots(g.league) && !flow.scores.is_empty();
    if dots {
        let id = g.id.clone();
        plot = plot.on_press(move |s: &mut State, tx: &mut Tx| {
            let Some(x) = tx.press_point().map(|p| p.x) else { return };
            let near = nav::game(s, &id)
                .and_then(Load::ready)
                .and_then(|d| flow_nearest(&build_flow(&d.items, d.game.league), x, w).map(|s| s.id.clone()));
            if near.is_some() {
                s.game_ui_mut(&id).flow_pick = near;
                tx.haptic(rune::Haptic::Selection);
            }
        });
    }
    let mut card = panel(k).key("flow").padding(10.0).gap(8.0).child(
        row()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .justify_between()
            .flex_wrap()
            .child(row().gap(12.0).child(key(a, true)).child(key(h, false)))
            .child(now),
    );
    card = card.child(plot);
    if dots {
        card = card.child(key_play(d, g, pick.as_deref(), k));
    }
    Some(card)
}

/// Under the flow: the scoring play picked, with a key either side to step through them.
fn key_play(d: &GameDetail, g: &GameSummary, pick: Option<&str>, k: Sig) -> El {
    let all = scoring_plays(&d.items);
    let at = pick.and_then(|p| all.iter().position(|i| i.id == p));
    let step = |key: &'static str, name: &'static str, glyph, to: Option<usize>| {
        let cap = key_cap(el().size(TOUCH, TOUCH).radius(22.0).center(), false, k).key(key).role("button").label(name);
        let cap = cap.child(icon(glyph, 18.0).color(k.fg));
        match to.and_then(|i| all.get(i)) {
            Some(it) => {
                let (game, id) = (g.id.clone(), it.id.clone());
                cap.focusable(true).on_press(move |s: &mut State| s.game_ui_mut(&game).flow_pick = Some(id.clone()))
            }
            None => cap.disabled(true).opacity(0.3),
        }
    };
    let last = all.len() - 1;
    let middle = match at {
        None => el(),
        Some(i) => {
            let it = all[i];
            let what = it.headline.clone().or_else(|| it.play_type.as_deref().map(humanize)).unwrap_or_else(|| "Score".into());
            let id = it.id.clone();
            col()
                .key("key-play")
                .role("button")
                .focusable(true)
                .label(it.description.clone())
                .w_full()
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(label(format!("{} of {}", i + 1, all.len()), k))
                        .child(label(it.segment_label.clone(), k)),
                )
                .child(wrapping(what).font(TEXT_XS_SEMI).color(k.fg))
                .child(wrapping(super::play_text::clean(&it.description, it.league)).font(TEXT_XS).color(k.muted).max_lines(2))
                .child(
                    text(format!(
                        "{} {} – {} {}",
                        g.away_team.abbreviation,
                        num(it.score.away),
                        num(it.score.home),
                        g.home_team.abbreviation
                    ))
                    .font(TEXT_XS_SEMI)
                    .color(k.fg),
                )
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Play(id.clone()), tx))
        }
    };
    well(row(), k)
        .key("key-plays")
        .w_full()
        .min_w(0.0)
        .min_h(76.0)
        .padding(6.0)
        .gap(8.0)
        .center_y()
        .radius(12.0)
        .child(step("flow-back", "Previous scoring play", &icons::CHEVRON_LEFT, at.map_or(Some(last), |i| i.checked_sub(1))))
        .child(row().w(0.0).grow(1.0).min_w(0.0).justify_center().child(middle))
        .child(step("flow-on", "Next scoring play", &icons::CHEVRON_RIGHT, at.map_or(Some(0), |i| Some(i + 1).filter(|i| *i <= last))))
}

fn box_card(s: &State, b: &GameBox, g: &GameSummary, f: Frame) -> El {
    let totals = team_stats_of(b, g);
    let has = |side: Side| b.tables.iter().any(|t| t.side == side);
    let view = s.game_ui(&g.id).box_view.unwrap_or(match () {
        _ if !totals.is_empty() => BoxView::Teams,
        _ if !has(Side::Away) && has(Side::Home) => BoxView::Home,
        _ => BoxView::Away,
    });
    // The card wears the Team it shows.
    let k = nav::tinted(
        match view {
            BoxView::Away => Some(&g.away_team),
            BoxView::Home => Some(&g.home_team),
            BoxView::Teams => None,
        },
        f.k,
    );
    let tab = |v: BoxView, key: &'static str, team: Option<&TeamRef>| {
        let on = v == view;
        let ink = segment_ink(on, k);
        let name = team.map_or_else(|| "Team stats".to_string(), |t| t.abbreviation.clone());
        let mut t = segment(row(), on, k)
            .key(key)
            .role("tab")
            .label(name.clone())
            .checked(on)
            .focusable(true)
            .h(40.0)
            .gap(6.0)
            .center()
            .radius(20.0);
        t = if team.is_some() { t.w(0.0).grow(1.0).min_w(0.0) } else { t.px(12.0) };
        // The marks are made for a dark ground, and a chosen tab is white.
        if let Some(team) = team.filter(|_| !on) {
            t = t.child(images::team_logo(team, 20.0));
        }
        let id = g.id.clone();
        t.child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(ink))
            .on_press(move |s: &mut State| s.game_ui_mut(&id).box_view = Some(v))
    };
    let mut tray = well(row(), k).key("box-tabs").role("tablist").label("Box score").w_full().padding(4.0).gap(4.0).radius(24.0);
    tray = tray.child(tab(BoxView::Away, "box-away", Some(&g.away_team)));
    if !totals.is_empty() {
        tray = tray.child(tab(BoxView::Teams, "box-teams", None));
    }
    tray = tray.child(tab(BoxView::Home, "box-home", Some(&g.home_team)));
    let card = panel(k).key("box-card").child(col().w_full().padding(12.0).pb(4.0).child(tray));
    match view {
        BoxView::Teams => card.child(team_totals(b, g, f)),
        _ => {
            let (side, team) = if view == BoxView::Home { (Side::Home, &g.home_team) } else { (Side::Away, &g.away_team) };
            let tables: Vec<&BoxTable> = b.tables.iter().filter(|t| t.side == side).collect();
            if tables.is_empty() {
                let none = format!("No stats for {} yet.", team.abbreviation);
                return card.child(wrapping(none).font(TEXT_SM).color(k.muted).align(Align::Center).w_full().px(12.0).py(24.0));
            }
            let mut c = card.pb(6.0);
            for t in tables {
                let name = category_name(&t.title, g);
                c = c
                    .child(row().w_full().px(12.0).pt(10.0).child(section_label(name.clone(), None, None, k)))
                    .child(stat_table(t, &name, f, k));
            }
            c
        }
    }
}

pub fn cell(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.as_f64().map(num).unwrap_or_default(),
        _ => "–".into(),
    }
}

/// A stat table: the names stay put while the figures scroll sideways.
fn stat_table(t: &BoxTable, name: &str, f: Frame, k: Sig) -> El {
    const HEAD: f32 = 30.0;
    // A finger's height: a name opens its Player.
    const ROW: f32 = TOUCH;
    let rule = |last: bool| if last { [0.0; 4] } else { [0.0, 0.0, 1.0, 0.0] };
    let room = f.width - 32.0 - 2.0;
    let names_w = (room * 0.44).min(168.0);
    let mut widths: Vec<f32> = (0..t.columns.len())
        .map(|c| {
            let longest = t.rows.iter().map(|r| cell(r.values.get(c)).chars().count()).max().unwrap_or(0) as f32 * 8.0;
            longest.max(t.columns[c].chars().count() as f32 * 7.4) + 14.0
        })
        .collect();
    cut_columns(&mut widths, room - names_w - 8.0);
    let font = TextStyle::new(13.0, 500.0);
    let last = t.rows.iter().map(|r| last_w(&r.player.name, 13.0)).fold(0.0, f32::max);
    let held = Names::new(format!("box-{name}"), names_w, last.clamp(70.0, 92.0) + 30.0);
    let stay = |e: El| e.fill(k.surface).sticky_top(0.0);
    let mut people = col().child(stay(el().w_full().h(HEAD).border_sides(rule(false), k.border)));
    let mut head = row().h(HEAD).pr(8.0).border_sides(rule(false), k.border);
    for (title, w) in t.columns.iter().zip(&widths) {
        head = head.child(text(title.to_uppercase()).font(LABEL_3XS).color(k.muted).w(*w).align(Align::End).pr(6.0).self_center());
    }
    let mut figures = col().child(stay(head));
    for (i, r) in t.rows.iter().enumerate() {
        let last = i + 1 == t.rows.len();
        let mut who = row()
            .w_full()
            .min_w(0.0)
            .h(ROW)
            .center_y()
            .pl(if r.sub { 24.0 } else { 12.0 })
            .border_sides(rule(last), k.border.alpha(0.5))
            .children(held.name(&r.player.name, names_w - 40.0, font, if r.sub { k.fg.alpha(0.8) } else { k.fg }));
        if let Some(n) = &r.note {
            who = who.child(held.goes(text(n.clone()).font(TextStyle::new(13.0, 400.0)).color(k.muted).pl(5.0)));
        }
        who = who.child(held.press());
        if let Some(id) = r.player.id.clone() {
            who = who
                .key(format!("box-player-{i}"))
                .role("button")
                .label(r.player.name.clone())
                .focusable(true)
                .press_fill(k.well)
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx));
        }
        people = people.child(who);
        let mut line = row().h(ROW).pr(8.0).border_sides(rule(last), k.border.alpha(0.5));
        for (c, w) in widths.iter().enumerate() {
            let v = cell(r.values.get(c));
            line = line.child(
                text(v)
                    .font(TextStyle::new(13.0, 400.0).features("\"tnum\""))
                    .color(k.fg.alpha(0.9))
                    .w(*w)
                    .align(Align::End)
                    .pr(6.0)
                    .self_center(),
            );
        }
        figures = figures.child(line);
    }
    row()
        .key(format!("table-{name}"))
        .role("table")
        .label(name.to_string())
        .w_full()
        .min_w(0.0)
        .child(held.table("figures", people, figures, k))
}

/// The Teams' totals side by side, each leaning toward whoever's ahead in it, in their color.
fn team_totals(b: &GameBox, g: &GameSummary, f: Frame) -> El {
    let k = f.k;
    let stats = team_stats_of(b, g);
    let away = team_ink(g.away_team.colors.as_ref(), k).map_or(k.muted, |c| readable(c, k.surface));
    let home = team_ink(g.home_team.colors.as_ref(), k).map_or(k.fg, |c| readable(c, k.surface));
    let mut c = col().key("team-totals").role("list").label("Team stats").w_full().min_w(0.0).px(12.0).pt(6.0).pb(12.0).gap(12.0);
    for st in &stats {
        let lead = stat_leader(st);
        let figure = |t: &str, ahead: bool, behind: bool, ink| {
            let e = text(t.to_string()).font(if ahead { FIGURE_BOLD } else { FIGURE });
            e.color(if ahead {
                ink
            } else if behind {
                k.fg.alpha(0.55)
            } else {
                k.fg
            })
        };
        let (a, h) = (lead == Some(Leader::Away), lead == Some(Leader::Home));
        c = c.child(
            col()
                .role("listitem")
                .label(format!("{}: {} {}, {} {}", st.label, g.away_team.abbreviation, st.away, g.home_team.abbreviation, st.home))
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(8.0)
                        .center_y()
                        .child(figure(&st.away, a, h, away).w(0.0).grow(1.0).align(Align::End))
                        .child(wrapping(st.label.to_uppercase()).font(LABEL_3XS).color(k.muted).align(Align::Center).max_w(f.width * 0.42))
                        .child(figure(&st.home, h, a, home).w(0.0).grow(1.0)),
                )
                .child(lean_meter(stat_lean(st), away, home, k)),
        );
    }
    c
}
