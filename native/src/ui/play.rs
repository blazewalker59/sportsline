//! A Play's detail in the pane (the web's PlaySheet / PlayDetailScreen): its Game (opens it),
//! what happened with the score after it, its Reactions, its League context (MLB bases, outs,
//! batted ball and every pitch on the strike zone; football's down and distance and drive;
//! hockey's facts and the rink), and each Involved Player (opens them) with their line so far.

use rune::{El, col, row, text};

use super::Ui;
use super::entity::*;
use super::field::{bases, outs, pitch_marker, rink, strike_zone};
use super::format::*;
use super::theme::*;
use crate::api::detail::{Bases, FootballPlay, HockeyPlay, MlbPlay, PlayDetail, play_detail};
use crate::api::plays::PlayView;
use crate::api::{ItemKind, ItemStatus, League, Side, Significance};
use crate::app::State;
use crate::app::entity::Open;

pub fn view(s: &State, d: &PlayView, ui: Ui) -> El {
    let k = ui.k;
    let item = &d.item;
    let game = &d.game;
    let overturn = item.kind == ItemKind::Overturn;
    let live = game.status == "live" || game.status == "delayed";
    let scoring = item.significance == Some(Significance::Scoring) && !overturn;
    let lit = if scoring && live { item.side } else { None };
    let detail = play_detail(item);

    let mut body = col().w_full().min_w(0.0).gap(14.0);
    // The Game, as a link back to it.
    let game_link = row()
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(text(game.league.label()).font(LABEL).color(k.muted))
        .child(team_mark(&game.away_team, k))
        .child(text("@").font(LABEL_LIGHT).color(k.muted))
        .child(team_mark(&game.home_team, k))
        .child(row().grow(1.0))
        .child(led(live))
        .child(text("GAME ›").font(LABEL).color(k.muted));
    body = body.child(opens(
        game_link,
        "play-game",
        format!("{} at {} game", game.away_team.abbreviation, game.home_team.abbreviation),
        Open::Game(game.id.clone()),
    ));

    // What happened.
    let mut tags = row().w_full().min_w(0.0).gap(8.0).center_y();
    if let (Some(sig), false) = (item.significance, overturn) {
        let word = match sig {
            Significance::Scoring => "SCORING",
            Significance::Notable => "NOTABLE",
            Significance::Routine => "ROUTINE",
        };
        tags = tags
            .child(significance_led(sig == Significance::Scoring, sig == Significance::Notable, k))
            .child(text(word).font(LABEL).color(if sig == Significance::Scoring { k.live } else { k.muted }));
    }
    if overturn {
        tags = tags.child(badge("Overturned", true, k));
    }
    if item.status == ItemStatus::Overturned {
        tags = tags.child(badge("Later overturned", true, k));
    }
    if super::timeline::revised(item) {
        tags = tags.child(badge(&revised_label(&item.revised_facts), false, k));
    }
    if matches!(&detail, Some(PlayDetail::Mlb(m)) if m.reviewed) {
        tags = tags.child(badge("Reviewed", false, k));
    }
    tags = tags.child(row().grow(1.0)).child(text(clock(&item.occurred_at)).font(LABEL_LIGHT).color(k.muted));
    let mut headline = text(item.description.clone()).key("play-text").font(HEADLINE).color(k.fg).wrap().shrink().min_w(0.0);
    if item.status == ItemStatus::Overturned {
        headline = headline.strike(0, item.description.len(), None);
    }
    let score = |abbr: &str, v: f64, on: bool| readout(abbr, text(num(v)).font(NUM).color(if on { k.live } else { k.fg }), k);
    let well = row()
        .key("play-score")
        .role("group")
        .label(format!(
            "{} {}, {} {}, {}",
            game.away_team.abbreviation,
            num(item.score.away),
            game.home_team.abbreviation,
            num(item.score.home),
            item.segment_label
        ))
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(12.0)
        .radius(14.0)
        .fill(k.well)
        .child(score(&game.away_team.abbreviation, item.score.away, lit == Some(Side::Away)))
        .child(readout("When", value(if item.segment_label.is_empty() { "–".into() } else { item.segment_label.clone() }, k), k))
        .child(score(&game.home_team.abbreviation, item.score.home, lit == Some(Side::Home)));
    body = body.child(card(k).key("play-head").gap(12.0).child(tags).child(headline).child(well));

    // By the Play itself, above what can run long (the pitches, the rink).
    if item.kind == ItemKind::Play {
        body = body.child(titled("play-react", "React", None, super::actions::reaction_strip(s, &item.id, k), k));
    }

    match &detail {
        Some(PlayDetail::Mlb(m)) => body = body.child(mlb(m, k)),
        Some(PlayDetail::Nfl(f) | PlayDetail::Cfb(f)) => body = body.child(football(f, k)),
        Some(PlayDetail::Nhl(h)) => body = body.child(nhl(h, scoring && live, k)),
        _ => {}
    }

    if !d.players.is_empty() {
        let rows: Vec<El> = d
            .players
            .iter()
            .map(|pp| {
                let mut who = col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(pp.player.name.clone()).font(BODY_BOLD).color(k.fg).truncate())
                    .child(text(role_label(&pp.player.role).to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate());
                if !pp.lines.is_empty() {
                    who = who.child(text(pp.lines.join(" · ")).font(SMALL).color(k.fg.alpha(0.8)).truncate());
                }
                let person = row()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(12.0)
                    .center_y()
                    .child(avatar(&pp.player.name, pp.headshot_url.as_deref(), pp.team.as_ref(), 40.0, k))
                    .child(who);
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(8.0)
                    .center_y()
                    .px(12.0)
                    .py(10.0)
                    .child(opens(
                        person,
                        format!("play-player-{}", pp.player.id),
                        pp.player.name.clone(),
                        Open::Player(pp.player.id.clone()),
                    ))
                    .child(super::actions::follow_pill(
                        s,
                        "player",
                        &pp.player.id,
                        pp.player.name.rsplit(' ').next().unwrap_or(&pp.player.name),
                        item.league,
                        k,
                    ))
            })
            .collect();
        let players = list("play-players", "Players", rows, k);
        let title = if d.players.len() == 1 { "Involved player" } else { "Players" };
        let title = if item.league == League::Mlb { format!("{title} · this game") } else { title.to_string() };
        body = body.child(titled("play-people", &title, None, players, k));
    }
    pane(s, "play-pane", "Play".into(), None, body, ui)
}

fn base_state(label: &str, b: &Bases, k: Sig) -> El {
    col()
        .w(0.0)
        .grow(1.0)
        .gap(6.0)
        .items_center()
        .child(bases(b.first.is_some(), b.second.is_some(), b.third.is_some(), 34.0, false, k).label(b.names()))
        .child(text(label.to_uppercase()).font(LABEL_LIGHT).color(k.muted))
}

fn mlb(m: &MlbPlay, k: Sig) -> El {
    let mut c = col().w_full().min_w(0.0).gap(14.0);
    if m.bases_before.is_some() || m.outs.is_some() {
        let mut well = row().key("play-bases").w_full().min_w(0.0).center_y().px(10.0).py(12.0).radius(18.0).fill(k.well);
        if let Some(b) = &m.bases_before {
            well = well.child(base_state("Before", b, k));
        }
        if let Some(b) = &m.bases_after {
            well = well.child(base_state("After", b, k));
        }
        if let Some(o) = m.outs {
            well = well.child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .gap(6.0)
                    .items_center()
                    .child(outs(o, k).h(24.0))
                    .child(text(if o == 1.0 { "OUT" } else { "OUTS" }).font(LABEL_LIGHT).color(k.muted)),
            );
        }
        if let Some(rbi) = m.rbi.filter(|r| *r > 0.0) {
            well = well.child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .gap(4.0)
                    .items_center()
                    .child(text(num(rbi)).font(NUM_SM).color(k.fg))
                    .child(text("RBI").font(LABEL_LIGHT).color(k.muted)),
            );
        }
        c = c.child(well);
    }
    if let Some(hit) = m.hit.as_ref().filter(|h| h.exit_velocity.is_some() || h.distance.is_some()) {
        c = c.child(readouts(
            "play-hit",
            vec![
                readout("Exit velo", value(hit.exit_velocity.map(|v| format!("{v:.1} mph")).unwrap_or_else(|| "–".into()), k), k),
                readout("Launch angle", value(hit.launch_angle.map(|v| format!("{}°", num(v))).unwrap_or_else(|| "–".into()), k), k),
                readout("Distance", value(hit.distance.map(|v| format!("{} ft", num(v))).unwrap_or_else(|| "–".into()), k), k),
            ],
            k,
        ));
    }
    if !m.pitches.is_empty() {
        let n = m.pitches.len();
        let rows: Vec<El> = m
            .pitches
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let call = p.call.clone().unwrap_or_default();
                let what: Vec<String> = [p.kind.clone(), p.mph.map(|v| format!("{v:.1} mph"))].into_iter().flatten().collect();
                let count = match (p.balls, p.strikes) {
                    (Some(b), Some(s)) => format!("{}-{}", num(b), num(s)),
                    _ => String::new(),
                };
                control(
                    row()
                        .key(format!("pitch-{i}"))
                        .w_full()
                        .min_w(0.0)
                        .gap(10.0)
                        .center_y()
                        .px(12.0)
                        .py(7.0)
                        .child(pitch_marker(p, i, 24.0, k))
                        .child(
                            col()
                                .w(0.0)
                                .grow(1.0)
                                .min_w(0.0)
                                .child(text(call.clone()).font(SMALL).color(k.fg).truncate())
                                .child(text(what.join(" · ")).font(LABEL_LIGHT).color(k.muted).truncate()),
                        )
                        .child(text(count.clone()).font(LABEL_LIGHT).color(k.muted)),
                    "listitem",
                    format!("Pitch {}: {call}, {}, count {count}", num(p.number.unwrap_or(i as f64 + 1.0)), what.join(", ")),
                )
                .focus_fill(k.well)
            })
            .collect();
        let zone =
            col().w_full().items_center().py(10.0).radius(18.0).fill(k.surface).border(1.0, k.border).child(strike_zone(&m.pitches, k));
        c = c.child(titled(
            "play-pitches",
            &format!("{n} {}", if n == 1 { "pitch" } else { "pitches" }),
            None,
            col()
                .w_full()
                .gap(8.0)
                .child(zone)
                .child(list("pitch-list", "Pitches", rows, k))
                .child(text("CATCHER’S VIEW.").font(LABEL_LIGHT).color(k.muted).px(4.0)),
            k,
        ));
    }
    c
}

fn football(f: &FootballPlay, k: Sig) -> El {
    let mut c = col().w_full().min_w(0.0).gap(10.0).child(readouts(
        "play-downs",
        vec![
            readout("Before", value(f.before.clone().unwrap_or_else(|| "–".into()), k), k),
            readout("Yards", value(f.yards.map(num).unwrap_or_else(|| "–".into()), k), k),
            readout("After", value(f.after.clone().unwrap_or_else(|| "–".into()), k), k),
        ],
        k,
    ));
    if let Some(d) = &f.drive {
        let mut t = format!("Drive {}", num(d.number));
        for part in [&d.description, &d.result].into_iter().flatten() {
            t.push_str(&format!(" · {part}"));
        }
        c = c.child(
            text(t)
                .key("play-drive")
                .font(SMALL)
                .color(k.muted)
                .px(14.0)
                .py(10.0)
                .w_full()
                .radius(18.0)
                .fill(k.surface)
                .border(1.0, k.border),
        );
    }
    c
}

fn nhl(h: &HockeyPlay, lit: bool, k: Sig) -> El {
    let mut facts = vec![];
    if let Some(v) = &h.strength {
        facts.push(("Strength", humanize(v)));
    }
    if let Some(v) = &h.shot_type {
        facts.push(("Shot", humanize(v)));
    }
    if let Some(v) = &h.reason {
        facts.push(("Result", humanize(v)));
    }
    if let Some(p) = &h.penalty {
        facts.push(("Penalty", format!("{}{}", p.infraction, p.minutes.map(|m| format!(" · {} min", num(m))).unwrap_or_default())));
    }
    if let Some(s) = h.shots_on_goal {
        facts.push(("Shots", format!("{}–{}", num(s.away), num(s.home))));
    }
    let mut c = col().w_full().min_w(0.0).gap(10.0);
    if !facts.is_empty() {
        c = c.child(readouts("play-facts", facts.into_iter().map(|(l, v)| readout(l, value(v, k), k)).collect(), k));
    }
    if let (Some(x), Some(y)) = (h.x, h.y) {
        c = c.child(col().w_full().padding(12.0).radius(18.0).fill(k.surface).border(1.0, k.border).child(rink(x, y, lit, k)));
    }
    c
}
/// "Revised yards", "Revised result, player" (PlayDetailScreen.tsx `revisedLabel`).
fn revised_label(facts: &[String]) -> String {
    let words: Vec<&str> = facts
        .iter()
        .filter_map(|f| match f.as_str() {
            "score" | "result" | "yards" => Some(f.as_str()),
            "players" => Some("player"),
            _ => None,
        })
        .collect();
    format!("Revised {}", words.join(", ")).trim_end().to_string()
}
