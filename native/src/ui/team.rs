//! A Team in the pane (the web's TeamScreen): its colours, name, record and recent form, its
//! results chart, the Viewer's open Predictions on it, then Schedule (live, up next, results; a
//! Game opens in the pane, storing it first when it's been played but isn't stored) or Roster
//! (by position; a Player opens).

use rune::{El, Tx, col, el, row, text};

use super::Ui;
use super::charts::{self, team_results};
use super::entity::*;
use super::theme::*;
use crate::api::League;
use crate::api::teams::{RosterPlayer, TeamGame, TeamPage};
use crate::app::State;
use crate::app::entity::{Open, TeamPane, TeamTab};

const UPCOMING_SHOWN: usize = 3;
const RESULTS_SHOWN: usize = 10;

pub fn view(s: &State, t: &TeamPane, page: &TeamPage, ui: Ui) -> El {
    let k = ui.k;
    let team = &page.team;
    let color =
        team.colors.as_ref().and_then(|c| u32::from_str_radix(c.primary.trim_start_matches('#'), 16).ok()).map(rgb).unwrap_or(k.well);
    let mut body = col().w_full().min_w(0.0).gap(16.0);

    // The header: the colour panel, name, League, record, recent form, Follow.
    let panel = col()
        .size(84.0, 84.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .center()
        .child(match crate::media::logo(team.logo_url.as_deref(), 56.0) {
            Some(logo) => super::images::fitted(&logo, 56.0).mb(4.0),
            None => el()
                .size(56.0, 56.0)
                .mb(4.0)
                .center()
                .child(text(team.abbreviation.clone()).font(NUM_SM).color(k.fg))
                .test_id(super::images::FALLBACK),
        })
        .child(el().absolute(0.0, 78.0).size(84.0, 6.0).fill(color))
        .role("img")
        .label(format!("{} logo and colours", team.name));
    let mut name = row().gap(6.0).min_w(0.0);
    if let Some(r) = team.rank {
        name = name.child(text(format!("#{r}")).font(BODY_BOLD).color(k.muted));
    }
    name = name.child(text(team.name.clone()).font(HEADLINE).color(k.fg).wrap().shrink().min_w(0.0));
    let mut league = row().gap(8.0).child(text(team.league.label()).font(LABEL).color(k.muted));
    if let Some(c) = &team.conference {
        league = league.child(text(conference(c)).font(LABEL).color(k.muted));
    }
    let mut info = col().w(0.0).grow(1.0).min_w(0.0).gap(6.0).child(name).child(league);
    if let Some(rec) = &team.record {
        info = info.child(
            row()
                .gap(8.0)
                .items_end()
                .child(text(rec.clone()).font(NUM).color(k.fg))
                .child(text("RECORD").font(LABEL_LIGHT).color(k.muted).pb(6.0)),
        );
    }
    if let Some(form) = recent_form(page, k) {
        info = info.child(form);
    }
    info = info.child(row().child(super::actions::follow_pill(s, "team", &team.id, &team.abbreviation, team.league, k)));
    body = body.child(row().key("team-head").w_full().min_w(0.0).gap(14.0).child(panel).child(info));

    if let Some(l) = super::standings::line(s, &team.id, team.league, k) {
        body = body.child(l);
    }
    if let Some(chart) = team_results(&page.games, charts::W, k) {
        body = body.child(chart);
    }
    if let Some(p) = super::player::predictions_section("team-predictions", &page.predictions, k) {
        body = body.child(p);
    }
    let roster_label = if page.roster.is_empty() { "ROSTER".to_string() } else { format!("ROSTER · {}", page.roster.len()) };
    body = body.child(tab_well(
        "team-tabs",
        "Team",
        vec![
            cmd_tab("team.schedule", "SCHEDULE", t.tab == TeamTab::Schedule, k),
            cmd_tab("team.roster", roster_label, t.tab == TeamTab::Roster, k),
        ],
        k,
    ));
    body = body.child(match t.tab {
        TeamTab::Schedule => schedule(t, page, k),
        TeamTab::Roster => roster(&page.roster, k),
    });
    pane(s, "team-pane", "Team".into(), None, body, ui)
}

fn conference(c: &str) -> String {
    match c {
        "sec" => "SEC",
        "big10" => "BIG TEN",
        "big12" => "BIG 12",
        "acc" => "ACC",
        other => return other.to_uppercase(),
    }
    .into()
}

/// "LAST 5 · 3–2" and the results as chips, oldest to newest (NHL keeps OT losses apart).
fn recent_form(page: &TeamPage, k: Sig) -> Option<El> {
    let n = if matches!(page.team.league, League::Nfl | League::Cfb) { 5 } else { 10 };
    let finals: Vec<&TeamGame> = page.games.iter().filter(|g| g.status == "final").collect();
    let recent = &finals[finals.len().saturating_sub(n)..];
    if recent.is_empty() {
        return None;
    }
    let count = |r: &str| recent.iter().filter(|g| g.result.as_deref() == Some(r)).count();
    let (w, l, ties, otl) = (count("W"), count("L"), count("T"), count("OTL"));
    let record = if page.team.league == League::Nhl {
        format!("{w}–{l}–{otl}")
    } else if ties > 0 {
        format!("{w}–{l}–{ties}")
    } else {
        format!("{w}–{l}")
    };
    let mut chips = row().gap(3.0);
    for g in recent {
        let r = g.result.clone().unwrap_or_default();
        let won = r == "W";
        chips = chips.child(
            el().size(18.0, 18.0)
                .center()
                .radius(4.0)
                .fill(if won { k.fg } else { k.well })
                .child(text(if r == "OTL" { "O".to_string() } else { r.clone() }).font(LABEL).color(if won { k.bg } else { k.muted })),
        );
    }
    Some(
        row()
            .key("team-form")
            .role("img")
            .label(format!("Last {}: {record}", recent.len()))
            .gap(8.0)
            .center_y()
            .child(text(format!("LAST {} · {record}", recent.len())).font(LABEL_LIGHT).color(k.muted))
            .child(chips),
    )
}

fn schedule(t: &TeamPane, page: &TeamPage, k: Sig) -> El {
    if page.schedule_error && page.games.is_empty() {
        return text("Couldn’t load the schedule right now.").key("schedule-error").font(SMALL).color(k.muted).padding(20.0);
    }
    let now = chrono::Utc::now();
    let live: Vec<&TeamGame> = page.games.iter().filter(|g| g.live()).collect();
    let upcoming: Vec<&TeamGame> = page
        .games
        .iter()
        .filter(|g| {
            g.status == "scheduled"
                || (g.status == "postponed"
                    && chrono::DateTime::parse_from_rfc3339(&g.starts_at).is_ok_and(|d| d.with_timezone(&chrono::Utc) > now))
        })
        .collect();
    let results: Vec<&TeamGame> = page.games.iter().filter(|g| g.status == "final").rev().collect();
    let mut c = col().key("team-schedule").w_full().min_w(0.0).gap(16.0);
    if !live.is_empty() {
        c = c.child(game_section("live", "Live", &live, live.len(), None, t, k));
    }
    if !upcoming.is_empty() {
        let shown = if t.all_upcoming { upcoming.len() } else { upcoming.len().min(UPCOMING_SHOWN) };
        let more = (shown < upcoming.len()).then(|| format!("ALL {} TO COME", upcoming.len()));
        c = c.child(game_section("upcoming", "Up next", &upcoming[..shown], upcoming.len(), more.map(|m| (m, false)), t, k));
    }
    if !results.is_empty() {
        let shown = if t.all_results { results.len() } else { results.len().min(RESULTS_SHOWN) };
        let more = (shown < results.len()).then(|| format!("ALL {} RESULTS", results.len()));
        c = c.child(game_section("results", "Results", &results[..shown], results.len(), more.map(|m| (m, true)), t, k));
    }
    if page.games.is_empty() {
        c = c.child(text("No games on the schedule.").font(SMALL).color(k.muted).padding(20.0));
    }
    c
}

fn game_section(
    key: &'static str,
    title: &str,
    games: &[&TeamGame],
    total: usize,
    more: Option<(String, bool)>,
    t: &TeamPane,
    k: Sig,
) -> El {
    let rows: Vec<El> = games.iter().map(|g| game_row(g, t, k)).collect();
    let mut c = col().w_full().min_w(0.0).gap(6.0).child(list(format!("games-{key}"), title, rows, k));
    if let Some((label, results)) = more {
        let b = text(label.clone()).font(LABEL).color(k.fg).px(12.0).py(8.0).radius(10.0).fill(k.surface).border(1.0, k.border);
        c =
            c.child(row().w_full().center().child(
                control(b.key(format!("more-{key}")), "button", label).on_press(move |s: &mut State| s.show_all_team_games(results)),
            ));
    }
    titled(format!("team-{key}"), title, Some(total), c, k)
}

/// A schedule row: its day, the opponent (opens their page when known), and the outcome or time
/// (opens the Game when it can be: stored, or played).
fn game_row(g: &TeamGame, t: &TeamPane, k: Sig) -> El {
    let opponent = row()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(text(if g.home { "vs" } else { "@" }).font(LABEL_LIGHT).color(k.muted).w(18.0))
        .child(match crate::media::logo(g.opponent.logo_url.as_deref(), 18.0) {
            Some(logo) => super::images::fitted(&logo, 18.0),
            None => el().size(18.0, 18.0).radius(5.0).fill(k.well).border(1.0, k.border).test_id(super::images::FALLBACK),
        })
        .child(
            text(format!("{}{}", g.opponent.rank.map(|r| format!("{r} ")).unwrap_or_default(), g.opponent.abbreviation))
                .font(BODY_BOLD)
                .color(k.fg)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    let opponent = match &g.opponent.id {
        Some(id) => opens(opponent, format!("opp-{}", g.source_game_id), format!("{} team page", g.opponent.name), Open::Team(id.clone())),
        None => opponent,
    };
    let opening = t.opening.as_deref() == Some(g.source_game_id.as_str());
    let outcome = outcome(g, k);
    let playable = g.playable();
    let mut result = row().gap(6.0).center_y().px(8.0).py(6.0).radius(10.0).child(outcome);
    if playable {
        result = result.child(text(if opening { "…" } else { "›" }).font(BODY_BOLD).color(k.muted));
    }
    let what = match g.status.as_str() {
        "scheduled" => format!("{} {}", day(&g.starts_at), clock(&g.starts_at)),
        "postponed" => "Postponed".into(),
        _ => format!("{} {}–{}", g.result.clone().unwrap_or_else(|| "Live".into()), g.score.team, g.score.opponent),
    };
    let result = if playable {
        let game = g.clone();
        control(result.key(format!("open-{}", g.source_game_id)), "button", format!("Open this game: {what}"))
            .disabled(opening)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_team_game(&game, Some(tx)))
    } else {
        result.role("text").label(what)
    };
    row()
        .key(format!("team-game-{}", g.source_game_id))
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .px(12.0)
        .py(6.0)
        .min_h(48.0)
        .child(text(day(&g.starts_at)).font(LABEL_LIGHT).color(k.muted).w(86.0))
        .child(opponent)
        .child(result)
}

fn outcome(g: &TeamGame, k: Sig) -> El {
    match g.status.as_str() {
        "scheduled" => text(clock(&g.starts_at)).font(SMALL).color(k.muted),
        "postponed" => text("Postponed").font(SMALL).color(k.muted),
        _ => {
            let mark = if g.live() {
                row().gap(5.0).center_y().child(led(true)).child(text("LIVE").font(LABEL).color(k.live))
            } else {
                let r = g.result.clone().unwrap_or_default();
                row().child(text(r.clone()).font(BODY_BOLD).color(if r == "W" { k.fg } else { k.muted }))
            };
            row()
                .gap(4.0)
                .center_y()
                .child(row().w(44.0).center().child(mark))
                .child(text(format!("{}–{}", g.score.team, g.score.opponent)).font(BODY_BOLD).color(k.fg).w(64.0).align(rune::Align::End))
        }
    }
}

/// Position groups, in the roster's order (it comes by position, then name).
fn position_groups(roster: &[RosterPlayer]) -> Vec<(String, Vec<&RosterPlayer>)> {
    let mut out: Vec<(String, Vec<&RosterPlayer>)> = vec![];
    for p in roster {
        let pos = p.position.clone().unwrap_or_else(|| "Other".into());
        match out.iter_mut().find(|(g, _)| *g == pos) {
            Some((_, v)) => v.push(p),
            None => out.push((pos, vec![p])),
        }
    }
    out
}

fn roster(roster: &[RosterPlayer], k: Sig) -> El {
    if roster.is_empty() {
        return text("No roster yet.").key("roster-empty").font(SMALL).color(k.muted).padding(20.0);
    }
    let mut c = col().key("team-roster").w_full().min_w(0.0).gap(14.0);
    for (pos, players) in position_groups(roster) {
        let rows: Vec<El> = players
            .iter()
            .map(|p| {
                let line = row()
                    .w_full()
                    .min_w(0.0)
                    .gap(12.0)
                    .center_y()
                    .px(12.0)
                    .py(8.0)
                    .child(avatar(&p.name, p.headshot_url.as_deref(), None, 32.0, k))
                    .child(text(p.name.clone()).font(BODY_BOLD).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                    .child(text(p.position.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
                    .child(chevron(k));
                opens(
                    line.focus_fill(k.well),
                    format!("roster-{}", p.id),
                    format!("{}, {}", p.name, p.position.clone().unwrap_or_default()),
                    Open::Player(p.id.clone()),
                )
            })
            .collect();
        c = c.child(titled(format!("pos-{pos}"), &pos, Some(players.len()), list(format!("roster-{pos}"), pos.clone(), rows, k), k));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_groups_keep_their_order() {
        let p = |id: &str, pos: Option<&str>| RosterPlayer {
            id: id.into(),
            name: id.into(),
            position: pos.map(Into::into),
            headshot_url: None,
        };
        let r = [p("a", Some("QB")), p("b", Some("RB")), p("c", Some("QB")), p("d", None)];
        let g = position_groups(&r);
        assert_eq!(g.iter().map(|(p, v)| (p.as_str(), v.len())).collect::<Vec<_>>(), [("QB", 2), ("RB", 1), ("Other", 1)]);
    }
}
