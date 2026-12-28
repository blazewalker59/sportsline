//! A Game in the split pane, as the web's GamePane and BoxBody show it: the scoreboard (pinned),
//! then its live Situation drawn, each team's Follow, the linescore, the Game's flow, the box
//! score, and every Play newest first, grouped by segment (quarter, inning, period). A Play
//! opens its detail in the pane; a team opens its page.

use rune::{El, Tx, col, el, row, text};

use super::charts::{flow_chart, segment_of};
use super::entity::{chevron, control, label, list, opens};
use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error, side_pane};
use crate::api::{GameDetail, GameSummary, ItemKind, ItemStatus, League, Significance, TeamRef, TimelineItem};
use crate::app::entity::Open;
use crate::app::{Detail, Load, State};

/// The base Game (the one picked in the feed), with Forward when the pane stepped back to it.
pub fn base(s: &State, d: &Detail, ui: Ui) -> El {
    let data = match &d.load {
        Load::Ready(data) => data,
        other => {
            let msg = loading_or_error(other, ui.k).unwrap_or_else(|| text(""));
            return side_pane("game-pane", "Game".into(), super::entity::base_history(s, ui.k), None, msg, ui.k);
        }
    };
    // The Timeline's copy of the Game is fresher when `/live` updated it.
    let g = s.tl.games.get(&d.id).unwrap_or(&data.game);
    let (pinned, body) = content(s, g, data, ui.k);
    side_pane("game-pane", title(g), super::entity::base_history(s, ui.k), Some(pinned), body, ui.k)
}

/// A Game opened inside the pane (from a Team's schedule, say), with Back and Forward.
pub fn view(s: &State, data: &GameDetail, ui: Ui) -> El {
    let g = s.tl.games.get(&data.game.id).unwrap_or(&data.game);
    let (pinned, body) = content(s, g, data, ui.k);
    super::entity::pane(s, "game-pane", title(g), Some(pinned), body, ui)
}

fn title(g: &GameSummary) -> String {
    format!("Game · {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation)
}

fn live(g: &GameSummary) -> bool {
    g.status == "live" || g.status == "delayed"
}

/// One team's side of the scoreboard: it opens the team's page.
fn side(team: &TeamRef, score: f64, trailing: bool, home: bool, k: Sig) -> El {
    let name = team.name.clone().unwrap_or_else(|| team.abbreviation.clone());
    let mark = col()
        .gap(4.0)
        .items_center()
        .child(super::images::team_logo_or(team, 28.0, el().size(28.0, 28.0).radius(7.0).fill(team_color(team))))
        .child(text(team.abbreviation.clone()).font(LABEL).color(k.muted));
    let mut r = row().gap(12.0).center_y().padding(4.0).radius(12.0);
    let num_el = text(num(score)).font(NUM).color(if trailing { k.fg.alpha(0.55) } else { k.fg });
    r = if home { r.child(num_el).child(mark) } else { r.child(mark).child(num_el) };
    opens(r, format!("game-team-{}", team.id), format!("{name} team page"), Open::Team(team.id.clone()))
}

fn scoreboard(g: &GameSummary, k: Sig) -> El {
    let on = live(g);
    let started = on || g.status == "final";
    let mut board = row().w_full().justify_between().center_y();
    board = board
        .child(side(&g.away_team, g.score.away, started && g.score.away < g.score.home, false, k))
        .child(text(if started { "–" } else { "@" }).font(LABEL).color(k.muted))
        .child(side(&g.home_team, g.score.home, started && g.score.home < g.score.away, true, k));
    card(k)
        .key("scoreboard")
        .gap(8.0)
        .padding(12.0)
        .child(row().gap(8.0).center_y().child(led(on)).child(
            text(format!("{} · {}", g.league.label(), game_status(g).to_uppercase())).font(LABEL).color(if on { k.live } else { k.muted }),
        ))
        .child(board)
}

/// The pane's pinned scoreboard and the body under it.
fn content(s: &State, g: &GameSummary, data: &GameDetail, k: Sig) -> (El, El) {
    let ui = s.game_ui(&g.id);
    let mut body = col().w_full().min_w(0.0).gap(14.0);
    // The Situation drawn: the freshest copy that has it typed (an older `/live` frame may not),
    // with the box's names (who's on the court).
    let sit_game = if crate::api::detail::situation_detail(g).is_some() { g } else { &data.game };
    let with_box = GameDetail { game: sit_game.clone(), box_score: data.box_score.clone(), items: vec![], preview: None, kalshi: None };
    if let Some(sit) = super::field::situation(&with_box, k) {
        body = body.child(sit);
    }
    body = body.child(
        row()
            .key("game-follows")
            .w_full()
            .justify_between()
            .child(super::actions::follow_pill(s, "team", &g.away_team.id, &g.away_team.abbreviation, g.league, k))
            .child(super::actions::follow_pill(s, "team", &g.home_team.id, &g.home_team.abbreviation, g.league, k)),
    );
    if let Some(b) = &data.box_score
        && let Some(ls) = super::boxscore::linescore(b, g, k)
    {
        body = body.child(ls);
    }
    if let Some(chart) = flow_chart(g, &data.items, ui.flow_pick.as_deref(), k) {
        body = body.child(col().w_full().gap(4.0).child(label("Game flow", None, k)).child(chart));
    }
    match &data.box_score {
        Some(b) if !b.tables.is_empty() => body = body.child(super::boxscore::box_card(b, g, &ui, k)),
        _ => {
            body = body
                .child(text("No box score yet.").key("no-box").font(SMALL).color(k.muted).padding(16.0).w_full().radius(18.0).fill(k.well))
        }
    }
    body = body.child(plays(s, data, k));
    (scoreboard(g, k), body)
}

/// Play groups: consecutive Plays in one segment, newest first.
pub fn groups(items: &[TimelineItem], league: League) -> Vec<(String, Vec<&TimelineItem>)> {
    let mut out: Vec<(String, Vec<&TimelineItem>)> = vec![];
    for it in items.iter().rev() {
        let seg =
            segment_of(&it.segment_label, league).map(|s| segment_title(&s, league)).unwrap_or_else(|| it.segment_label.to_uppercase());
        match out.last_mut() {
            Some((last, v)) if *last == seg => v.push(it),
            _ => out.push((seg, vec![it])),
        }
    }
    out
}

/// "Q3", "INNING 8", "PERIOD 2", "OT".
fn segment_title(seg: &str, league: League) -> String {
    match league {
        League::Mlb => format!("INNING {seg}"),
        League::Nhl => seg.strip_prefix('P').map(|n| format!("PERIOD {n}")).unwrap_or_else(|| seg.to_uppercase()),
        _ => seg.to_uppercase(),
    }
}

fn glyph(it: &TimelineItem) -> &'static str {
    match (it.kind, it.significance) {
        (ItemKind::Milestone, _) => "■",
        (ItemKind::Overturn, _) => "↺",
        (_, Some(Significance::Scoring)) => "●",
        (_, Some(Significance::Notable)) => "◐",
        _ => "○",
    }
}

/// Every Play, newest first, under its segment; one list for the keyboard (↑ ↓ between Plays,
/// Return opens one).
fn plays(s: &State, data: &GameDetail, k: Sig) -> El {
    let league = data.game.league;
    let mut rows = vec![];
    for (seg, items) in groups(&data.items, league) {
        rows.push(
            row()
                .key(format!("seg-{seg}"))
                .px(12.0)
                .py(7.0)
                .gap(6.0)
                .fill(k.well)
                .child(text(seg.clone()).font(LABEL).color(k.fg))
                .child(text(format!("· {}", items.len())).font(LABEL_LIGHT).color(k.muted)),
        );
        for it in items {
            rows.push(play_row(s, it, k));
        }
    }
    let n = data.items.len();
    if rows.is_empty() {
        return col()
            .gap(4.0)
            .child(label("Plays", Some(0), k))
            .child(text("No plays in this game yet.").font(SMALL).color(k.muted).padding(16.0));
    }
    col().key("game-plays").w_full().min_w(0.0).gap(4.0).child(label("Plays", Some(n), k)).child(list("plays-list", "Plays", rows, k))
}

fn play_row(s: &State, it: &TimelineItem, k: Sig) -> El {
    let sig = it.significance;
    let mut desc = it.description.clone();
    if it.revised_at.is_some() {
        desc.push_str(" · updated");
    }
    // The detail worth a line (WS3): "104.2 mph · 28° · 431 ft", "+12 yds · 1st & 10".
    if let Some(d) = crate::api::detail::play_detail(it).and_then(|d| d.line()) {
        desc.push_str(" · ");
        desc.push_str(&d);
    }
    let mut t =
        text(desc.clone()).font(SMALL).color(if sig == Some(Significance::Routine) { k.muted } else { k.fg }).wrap().shrink().min_w(0.0);
    if it.status == ItemStatus::Overturned {
        t = t.strike(0, desc.len(), None);
    }
    let clock = it.segment_label.split_once(' ').map(|(_, c)| c.to_string()).unwrap_or_default();
    let reaction = s.account.reactions.get(&it.id).cloned().flatten().unwrap_or_default();
    let id = it.id.clone();
    let line = row()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .px(12.0)
        .py(9.0)
        .child(text(glyph(it)).font(SMALL).color(if sig == Some(Significance::Scoring) { k.live } else { k.muted }).w(12.0))
        .child(text(clock).font(LABEL_LIGHT).color(k.muted).w(40.0))
        .child(t.w(0.0).grow(1.0))
        .child(text(reaction).font(SMALL))
        .child(chevron(k));
    let open = s.play_open.as_deref() == Some(&it.id);
    let row_el = control(line.key(format!("pane-play-{}", it.id)), "button", it.description.clone())
        .checked(open)
        .focus_fill(k.well)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_entity(Open::Play(id.clone()), Some(tx)));
    let mut entry = col().key(format!("pane-item-{}", it.id)).w_full().min_w(0.0).child(row_el);
    // Its Reactions and Follows inline while it's the open one (the pane's actions).
    if open && it.kind == ItemKind::Play {
        entry = entry.child(super::actions::reaction_strip(s, &it.id, k).ml(34.0).mb(8.0));
        let mut people = row().gap(6.0).ml(34.0).mb(8.0);
        for p in &it.players {
            people = people.child(super::actions::follow_pill(s, "player", &p.id, &p.name, it.league, k));
        }
        entry = entry.child(people.scroll_x());
    }
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_group_by_segment_newest_first() {
        let d = crate::demo::detail("gm_kc_buf").unwrap();
        let g = groups(&d.items, League::Nfl);
        assert_eq!(g.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), ["Q3", "Q2", "Q1"]);
        assert_eq!(g.iter().map(|(_, v)| v.len()).sum::<usize>(), d.items.len());
        assert_eq!(g[0].1[0].id, d.items.last().unwrap().id);
        let mlb = crate::demo::detail("gm_nyy_bos").unwrap();
        let m = groups(&mlb.items, League::Mlb);
        assert!(m.iter().any(|(s, _)| s == "INNING 8"));
    }
}
