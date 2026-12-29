//! A Play, pushed from its bubble (games/PlayDetailScreen.tsx): its Game, what happened and the
//! score after it, its League's own picture (the strike zone and bases, the down, the rink), and
//! who was in it.

use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::game::{reading, readings, words};
use super::nav::{self, Page};
use super::{Frame, TOUCH, icons, play_text};
use crate::api::detail::{Bases, FootballPlay, HockeyPlay, MlbPlay, PlayDetail, play_detail};
use crate::api::plays::{PlayPlayer, PlayView};
use crate::api::{ItemKind, ItemStatus, Side, Significance, TimelineItem};
use crate::app::{Load, State};
use crate::timeline::is_live;
use crate::ui::entity::{clock, role_label};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{field, images};

/// The freshest copy of a Play: the open Game's or the Timeline's (`/live` revises both), else
/// the one read for its own screen.
pub fn item<'a>(s: &'a State, id: &str) -> Option<&'a TimelineItem> {
    let mut in_game = s.pane.stack.iter().filter_map(|e| match &e.entity {
        crate::app::entity::Entity::Game { load, .. } => load.ready()?.items.iter().find(|i| i.id == id),
        _ => None,
    });
    in_game.next_back().or_else(|| s.tl.items.get(id)).or_else(|| nav::play(s, id)?.ready().map(|p| &p.item))
}

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let load = nav::play(s, id);
    let read: Option<&PlayView> = load.and_then(Load::ready).map(|p| &**p);
    let title = text("Play").font(TITLE).color(f.k.fg);
    let Some(it) = item(s, id) else {
        let body = match load {
            Some(Load::Failed(why)) => nav::problem("play", why, f.k),
            _ => nav::waiting("play", &[48.0, 200.0, 80.0], f.k),
        };
        return nav::screen("play", None, title, None, col().child(body), f, |e| e);
    };
    let acting = it.side.map(|side| if side == Side::Home { &it.home_team } else { &it.away_team });
    let k = nav::tinted(acting, f.k);
    let color = acting.and_then(|t| nav::wash(t.colors.as_ref(), f.k));
    let game = nav::fresh(s, &it.game_id, read.map(|p| &p.game));
    let live = game.is_some_and(is_live);
    let mut body = col()
        .gap(16.0)
        .children(s.phone.refreshing.then(|| super::timeline::reading_again(k)))
        .child(game_link(it, live, f, k))
        .child(what(s, it, live, k));
    match play_detail(it) {
        Some(PlayDetail::Mlb(m)) => body = mlb(&m, f, k, body),
        Some(PlayDetail::Nfl(p) | PlayDetail::Cfb(p)) => body = football(&p, k, body),
        Some(PlayDetail::Nhl(h)) => {
            let lit = live && it.significance == Some(Significance::Scoring) && it.kind != ItemKind::Overturn;
            body = hockey(&h, lit, k, body);
        }
        _ => {}
    }
    body = match load {
        Some(Load::Ready(p)) if !p.players.is_empty() => body.child(players(&p.players, k)),
        Some(Load::Ready(_)) => body,
        Some(Load::Failed(why)) => body.child(nav::problem("play", why, k)),
        _ => body.child(nav::waiting("players", &[68.0, 68.0], k)),
    };
    nav::screen("play", nav::crown(color, color, f), title, None, body, f, |e| e.on_scroll_offset(super::timeline::on_pull))
}

/// Its Game: a tap opens it, or goes back to it.
fn game_link(it: &TimelineItem, live: bool, f: Frame, k: Sig) -> El {
    let team =
        |t| row().gap(6.0).center_y().child(images::team_logo(t, 18.0)).child(text(t.abbreviation.clone()).font(TEXT_SM_SEMI).color(k.fg));
    let mut end = row().gap(8.0).center_y();
    if live {
        end = end.child(led_lit(8.0));
    }
    let id = it.game_id.clone();
    panel(k)
        .key("play-game")
        .role("button")
        .label(format!("{} at {}. Open the game", it.away_team.abbreviation, it.home_team.abbreviation))
        .focusable(true)
        .press_scale(0.98)
        .child(
            row()
                .w_full()
                .min_h(TOUCH)
                .px(16.0)
                .gap(8.0)
                .center_y()
                .child(images::league_logo(it.league, 18.0))
                .child(team(&it.away_team))
                .child(text("@").font(TEXT_SM).color(k.muted))
                .child(team(&it.home_team))
                .child(el().w(0.0).grow(1.0))
                // Large text on a small phone leaves room for the arrow only.
                .child(end.child(label(if f.width < 310.0 { "→" } else { "Game →" }, k))),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx))
}

fn badge(t: &str, solid: bool, k: Sig) -> El {
    let e = wrapping(t.to_uppercase()).font(LABEL_3XS).px(6.0).py(1.0).radius(5.0);
    if solid { e.fill(k.fg).color(k.bg) } else { e.border(1.0, k.border).color(k.muted) }
}

/// "Revised yards", "Revised result, player".
fn revised_label(facts: &[String]) -> String {
    let words: Vec<&str> = facts
        .iter()
        .filter_map(|f| match f.as_str() {
            "score" => Some("score"),
            "result" => Some("result"),
            "yards" => Some("yards"),
            "players" => Some("player"),
            _ => None,
        })
        .collect();
    format!("Revised {}", words.join(", ")).trim_end().to_string()
}

/// What happened, when, and the score after it.
fn what(s: &State, it: &TimelineItem, live: bool, k: Sig) -> El {
    let overturn = it.kind == ItemKind::Overturn;
    let struck = it.status == ItemStatus::Overturned;
    let scoring = it.significance == Some(Significance::Scoring) && !overturn;
    let mut tags = row().w(0.0).grow(1.0).min_w(0.0).gap(8.0).center_y().flex_wrap();
    if let Some(sig) = it.significance.filter(|_| !overturn) {
        let (light, name) = match sig {
            Significance::Scoring => (led_lit(8.0), "Scoring"),
            Significance::Notable => (led_ink(k), "Notable"),
            Significance::Routine => (led_off(k), "Routine"),
        };
        tags = tags.child(row().gap(8.0).center_y().child(light).child(label(name, k).color(if scoring { k.live } else { k.muted })));
    }
    if overturn {
        tags = tags.child(badge("Overturned", true, k));
    }
    if struck {
        tags = tags.child(badge("Later overturned", true, k));
    }
    if super::timeline::revised(it) {
        tags = tags.child(badge(&revised_label(&it.revised_facts), false, k));
    }
    if matches!(play_detail(it), Some(PlayDetail::Mlb(m)) if m.reviewed) {
        tags = tags.child(badge("Reviewed", false, k));
    }
    let (said, spans, names) = play_text::styled(it, 0, k.surface, k);
    let end = said.len();
    let mut line =
        wrapping(said).key("play-text").role("heading").font(TextStyle::new(20.0, 600.0).lh(27.0).tracking(-0.4)).color(k.fg).spans(spans);
    line = names(line);
    if struck {
        line = line.strike(0, end, None);
    }
    let score = |t: &crate::api::TeamRef, v: f64, side: Side| {
        let lit = scoring && live && it.side == Some(side);
        reading(&t.abbreviation, text(num(v)).font(num_style(36.0)).color(if lit { k.live } else { k.fg }), k)
    };
    let when = if it.segment_label.is_empty() { "–".to_string() } else { it.segment_label.clone() };
    let after = well(row(), k)
        .key("play-score")
        .role("group")
        .label(format!(
            "{} {}, {} {}, {when}",
            it.away_team.abbreviation,
            num(it.score.away),
            it.home_team.abbreviation,
            num(it.score.home)
        ))
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .items_end()
        .radius(14.0)
        .child(score(&it.away_team, it.score.away, Side::Away))
        .child(reading(
            "When",
            wrapping(when.clone()).font(TextStyle::new(14.0, 700.0).mono()).color(k.fg).align(rune::Align::Center).pb(4.0),
            k,
        ))
        .child(score(&it.home_team, it.score.home, Side::Home));
    panel(k)
        .key("play-what")
        .padding(16.0)
        .gap(10.0)
        .child(row().w_full().gap(8.0).child(tags).child(label(clock(&it.occurred_at), k)))
        .child(row().w_full().min_w(0.0).gap(12.0).items_start().child(line.w(0.0).grow(1.0)).child(super::react::button(s, it, k)))
        .child(after.mt(6.0))
}

// ---------------------------------------------------------------- Each League's own

fn mlb(m: &MlbPlay, f: Frame, k: Sig, mut body: El) -> El {
    let on = |name: &str, b: &Bases| {
        col()
            .items_center()
            .gap(5.0)
            .label(format!("{name}: {}", b.names()))
            .child(row().h(28.0).center_y().child(field::bases(b.first.is_some(), b.second.is_some(), b.third.is_some(), 34.0, false, k)))
            .child(label(name, k))
    };
    let mut cells = vec![];
    cells.extend(m.bases_before.as_ref().map(|b| on("Before", b)));
    cells.extend(m.bases_after.as_ref().map(|b| on("After", b)));
    let under = |e: El, name: &str| col().items_center().gap(5.0).child(row().h(28.0).center_y().child(e)).child(label(name, k));
    cells.extend(m.outs.map(|o| under(field::outs(o, k), if o == 1.0 { "Out" } else { "Outs" })));
    cells.extend(m.rbi.filter(|r| *r > 0.0).map(|r| under(text(num(r)).font(FIGURE_BOLD).color(k.fg), "RBI")));
    if m.bases_before.is_some() || m.outs.is_some() {
        let mut w = well(row(), k).key("play-bases").w_full().min_w(0.0).gap(8.0).px(16.0).py(12.0).radius(18.0);
        for c in cells {
            w = w.child(c.w(0.0).grow(1.0));
        }
        body = body.child(w);
    }
    if let Some(h) = m.hit.as_ref().filter(|h| h.exit_velocity.is_some() || h.distance.is_some()) {
        let or = |v: Option<String>| words(v.unwrap_or_else(|| "–".into()), k);
        body = body.child(readings(
            "play-hit",
            vec![
                reading("Exit velo", or(h.exit_velocity.map(|v| format!("{v:.1} mph"))), k),
                reading("Angle", or(h.launch_angle.map(|v| format!("{}°", num(v)))), k),
                reading("Distance", or(h.distance.map(|v| format!("{} ft", num(v)))), k),
            ],
            k,
        ));
    }
    if m.pitches.is_empty() {
        return body;
    }
    let mut list = col().key("pitches").role("list").label("Pitches").w_full();
    for (i, p) in m.pitches.iter().enumerate() {
        let call = p.call.clone().unwrap_or_default();
        let kind: Vec<String> = [p.kind.clone(), p.mph.map(|v| format!("{v:.1} mph"))].into_iter().flatten().collect();
        let count = p.balls.zip(p.strikes).map(|(b, s)| format!("{}-{}", num(b), num(s))).unwrap_or_default();
        let last = i + 1 == m.pitches.len();
        list = list.child(
            row()
                .role("listitem")
                .label(format!("Pitch {}: {call}, {}, {count}", i + 1, kind.join(", ")))
                .w_full()
                .min_w(0.0)
                .gap(10.0)
                .py(7.0)
                .center_y()
                .border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], k.border)
                .child(field::pitch_marker(p, i, 24.0, k))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(wrapping(call.clone()).font(TEXT_SM).color(k.fg))
                        .child(wrapping(kind.join(" · ")).font(TEXT_XS).color(k.muted)),
                )
                .child(text(count.clone()).font(LABEL_3XS).color(k.muted)),
        );
    }
    let n = m.pitches.len();
    let mut card = panel(k).padding(if f.width < 300.0 { 10.0 } else { 16.0 }).gap(12.0).items_center();
    if m.pitches.iter().any(|p| p.px.is_some() && p.pz.is_some()) {
        card = card.child(field::strike_zone(&m.pitches, k));
    }
    body.child(
        col()
            .key("play-pitches")
            .w_full()
            .gap(6.0)
            .child(section_label(format!("{n} {}", plural(n as f64, "pitch", "pitches")), None, None, k))
            .child(card.child(list)),
    )
}

fn football(p: &FootballPlay, k: Sig, body: El) -> El {
    let or = |v: Option<String>| words(v.unwrap_or_else(|| "–".into()), k);
    let body = body.child(readings(
        "play-downs",
        vec![
            reading("Before", or(p.before.clone()), k),
            reading("Yards", or(p.yards.map(num)), k),
            reading("After", or(p.after.clone()), k),
        ],
        k,
    ));
    let Some(d) = &p.drive else { return body };
    let said: Vec<String> =
        [Some(format!("Drive {}", num(d.number))), d.description.clone(), d.result.clone()].into_iter().flatten().collect();
    body.child(panel(k).key("play-drive").px(16.0).py(11.0).child(wrapping(said.join(" · ")).font(TEXT_SM).color(k.muted)))
}

fn hockey(h: &HockeyPlay, lit: bool, k: Sig, mut body: El) -> El {
    let mut facts = vec![];
    facts.extend(h.strength.clone().map(|v| ("Strength", v)));
    facts.extend(h.shot_type.clone().map(|v| ("Shot", v.replace('-', " "))));
    facts.extend(h.reason.clone().map(|v| ("Result", v.replace('-', " "))));
    if let Some(p) = &h.penalty {
        facts.push(("Penalty", format!("{}{}", p.infraction, p.minutes.map(|m| format!(" · {} min", num(m))).unwrap_or_default())));
    }
    if !facts.is_empty() {
        // Two across, as the web has them.
        let mut w = well(col(), k).key("play-facts").w_full().min_w(0.0).gap(12.0).px(10.0).py(12.0).radius(18.0);
        for pair in facts.chunks(2) {
            let mut r = row().w_full().min_w(0.0).gap(8.0);
            for (name, v) in pair {
                r = r.child(reading(name, words(v.clone(), k), k));
            }
            w = w.child(r);
        }
        body = body.child(w);
    }
    match (h.x, h.y) {
        (Some(x), Some(y)) => body.child(panel(k).padding(12.0).child(field::rink(x, y, lit, k))),
        _ => body,
    }
}

/// Who was in it, and what they did (with their line so far, in baseball).
fn players(all: &[PlayPlayer], k: Sig) -> El {
    let mut card = panel(k).key("play-players").role("list").label("Players");
    for (i, p) in all.iter().enumerate() {
        let mut who = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(wrapping(p.player.name.clone()).font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.fg))
            .child(label(role_label(&p.player.role), k));
        if !p.lines.is_empty() {
            who = who.child(wrapping(p.lines.join(" · ")).font(TEXT_XS).color(k.fg.alpha(0.8)));
        }
        let id = p.player.id.clone();
        card = card.child(
            row()
                .key(format!("play-player-{i}"))
                .role("button")
                .label(format!("{}, {}", p.player.name, role_label(&p.player.role)))
                .focusable(true)
                .press_fill(k.well)
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .px(16.0)
                .py(12.0)
                .center_y()
                .border_sides([0.0, 0.0, if i + 1 == all.len() { 0.0 } else { 1.0 }, 0.0], k.border)
                .child(images::player_avatar(&p.player.name, p.headshot_url.as_deref(), p.team.as_ref(), 44.0, k))
                .child(who)
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted))
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx)),
        );
    }
    col().w_full().gap(6.0).child(section_label(if all.len() == 1 { "Player" } else { "Players" }, None, None, k)).child(card)
}
