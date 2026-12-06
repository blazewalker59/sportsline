//! Fantasy (ESPN, Sleeper), read-only: a card per league with its Matchup, a league's page
//! (Matchup, Standings, Scoring leaders), and a Matchup in full in the pane (the web's
//! FantasyScreen, LeagueScreen and MatchupDetail). The extras (race, days, other Matchups,
//! Activity, What-if, History) are drawn by `fantasy_extras`.

use rune::{El, col, row, text};

use super::fantasy_extras as fx;
use super::format::*;
use super::predictions::link_card;
use super::theme::*;
use super::{Ui, list_column, loading_or_error, page, side_pane};
use crate::api::accounts::{FantasyLeague, FantasyLeaguePage, LineupPlayer, Matchup, MatchupSide};
use crate::api::{GameSummary, League};
use crate::app::{Load, State};

pub fn list(s: &State, ui: Ui) -> El {
    let k = ui.k;
    if let Some((id, load)) = &s.league {
        return league_page(s, id, load, k);
    }
    let mut list = page("fantasy").child(row().w_full().justify_between().center_y().child(text("FANTASY").font(LABEL).color(k.fg)).child(
        super::keys::hinted_pill("refresh-fantasy", "REFRESH", "view.refresh", super::keys::At::Corner, k).on_press_tx(
            |s: &mut State, tx| {
                crate::keys::run(s, "view.refresh", tx);
            },
        ),
    ));
    let f = match &s.fantasy {
        Load::Ready(f) => f,
        other => {
            if let Some(e) = loading_or_error(other, k) {
                list = list.child(e);
            }
            return list_column("fantasy-col", None, list);
        }
    };
    if !f.linked {
        list = list.child(link_card(
            s,
            "link-fantasy",
            "Link ESPN or Sleeper in the web app",
            "Your leagues, Matchups and Standings come from ESPN or Sleeper. Connect them on the Fantasy page in Sportsline on the web, then refresh here.",
            "/fantasy",
            k,
        ));
        return list_column("fantasy-col", None, list);
    }
    let mut links = vec![];
    if let Some(e) = &f.espn {
        links.push(if e.status == "ok" {
            "ESPN OK".to_string()
        } else {
            format!("ESPN: {}", e.last_error.clone().unwrap_or_else(|| "error".into()))
        });
    }
    if let Some(sl) = &f.sleeper {
        links.push(format!("SLEEPER @{} {}", sl.username, if sl.status == "ok" { "OK" } else { "ERROR" }));
    }
    list = list.child(wrapping(links.join(" · ")).font(LABEL_LIGHT).color(k.muted));
    if f.leagues.is_empty() {
        list = list.child(text("No leagues yet.").font(SMALL).color(k.muted));
    }
    for l in &f.leagues {
        list = list.child(league_card(l, s.matchup_sel.as_deref() == Some(&l.id), k));
    }
    list_column("fantasy-col", None, list)
}

fn side_score(side: &MatchupSide, right: bool, k: Sig) -> El {
    let mut c = col().gap(2.0).w(0.0).grow(1.0).min_w(0.0);
    if right {
        c = c.items_end();
    }
    c.child(text(side.name.clone()).font(BODY_BOLD).color(k.fg).truncate())
        .child(text(side.record.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
        .child(text(num(side.score)).font(NUM).color(k.fg))
        .child(text(side.projected.map(|p| format!("PROJ {}", num(p))).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
}

/// Both sides' scores, and a category league's categories.
pub(super) fn scoreboard(m: &Matchup, k: Sig) -> El {
    let mut r = row().w_full().items_end().gap(12.0).child(side_score(&m.mine, false, k));
    r = match &m.opponent {
        Some(o) => r.child(text("VS").font(LABEL).color(k.muted).pb(14.0)).child(side_score(o, true, k)),
        None => r.child(text("BYE").font(LABEL).color(k.muted)),
    };
    let mut c = col().gap(10.0).w_full().child(r);
    if let Some(cats) = &m.categories {
        for cat in cats {
            let lead = cat.leader.as_deref();
            c = c.child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text(cat.mine.clone()).font(LABEL).color(if lead == Some("mine") { k.fg } else { k.muted }).w(64.0))
                    .child(text(cat.label.clone()).font(LABEL_LIGHT).color(k.muted))
                    .child(text(cat.opponent.clone()).font(LABEL).color(if lead == Some("opponent") { k.fg } else { k.muted }).w(64.0)),
            );
        }
    }
    c
}

fn updated(m: &Matchup) -> String {
    m.as_of.as_deref().map(|a| format!(" · UPDATED {} AGO", ago(a).to_uppercase())).unwrap_or_default()
}

fn league_card(l: &FantasyLeague, selected: bool, k: Sig) -> El {
    let id = l.id.clone();
    let hint = if !l.enabled {
        "OFF"
    } else if selected {
        "OPEN"
    } else {
        "MATCHUP ›"
    };
    let mut c = selectable(card(k).key(format!("league-{}", l.id)).label(l.name.clone()), selected, k).child(
        row()
            .w_full()
            .gap(8.0)
            .child(
                text(format!("{} · {} · {}", l.provider.to_uppercase(), l.sport.to_uppercase(), l.name))
                    .font(LABEL)
                    .color(k.fg)
                    .truncate()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(text(hint).font(LABEL).color(k.muted)),
    );
    if let Some(e) = &l.last_error {
        c = c.child(wrapping(format!("Last sync failed: {e}")).font(SMALL).color(k.live));
    }
    match &l.matchup {
        Some(m) => {
            c = c
                .child(text(format!("WEEK {}{}", num(m.matchup_period), updated(m))).font(LABEL_LIGHT).color(k.muted))
                .child(scoreboard(m, k));
            c.on_press(move |s: &mut State| s.select_matchup(id.clone()))
        }
        None => c.child(text("No Matchup this week.").font(SMALL).color(k.muted)),
    }
}

fn lineup(side: &MatchupSide, k: Sig) -> El {
    let mut c = col().gap(0.0).w(0.0).grow(1.0).min_w(0.0).child(text(side.name.to_uppercase()).font(LABEL).color(k.fg).truncate().pb(6.0));
    for p in side.lineup.iter().filter(|p| p.starter) {
        let meta =
            format!("{}{}", p.team_abbrev.clone().unwrap_or_default(), p.injury.as_deref().map(|i| format!(" · {i}")).unwrap_or_default());
        c = c.child(
            row()
                .w_full()
                .gap(8.0)
                .py(6.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(text(p.slot.clone()).font(LABEL_LIGHT).color(k.muted).w(36.0))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(p.name.clone()).font(SMALL).color(k.fg).truncate())
                        .child(text(meta).font(LABEL_LIGHT).color(k.muted).truncate()),
                )
                .child(text(p.points.map(num).unwrap_or_else(|| "—".into())).font(LABEL).color(k.fg)),
        );
    }
    c
}

fn league_page(s: &State, id: &str, load: &Load<FantasyLeaguePage>, k: Sig) -> El {
    let back = pill("league-back", "‹ LEAGUES", k).on_press(|s: &mut State| s.league = None);
    let mut list = page("league").child(row().w_full().child(back));
    let pg = match load {
        Load::Ready(pg) => pg,
        other => {
            if let Some(e) = loading_or_error(other, k) {
                list = list.child(e);
            }
            return list_column("league-col", None, list);
        }
    };
    let l = &pg.league;
    list = list
        .child(wrapping(l.name.clone()).font(HEADLINE).color(k.fg))
        .child(
            text(format!("{} · {} · {}", l.provider.to_uppercase(), l.sport.to_uppercase(), l.team_name.clone().unwrap_or_default()))
                .font(LABEL_LIGHT)
                .color(k.muted)
                .truncate(),
        )
        .child(fx::league_tabs(s, l, k));
    if let Some(body) = fx::league_tab_body(s, l, k) {
        return list_column("league-col", None, list.child(body));
    }
    if let Some(m) = &l.matchup {
        let mut lineups = row().w_full().gap(16.0).items_start().child(lineup(&m.mine, k));
        if let Some(o) = &m.opponent {
            lineups = lineups.child(lineup(o, k));
        }
        let sel = s.matchup_sel.as_deref() == Some(id);
        let id = id.to_string();
        list = list
            .child(section(format!("MATCHUP · WEEK {}", num(m.matchup_period)), k))
            .child(
                selectable(card(k).key("league-matchup").label("Matchup"), sel, k)
                    .on_press(move |s: &mut State| s.select_matchup(id.clone()))
                    .child(scoreboard(m, k)),
            )
            .child(lineups);
    }
    if let Some(st) = &pg.standings {
        let mut t = card(k).key("standings").gap(0.0);
        let playoff = st.playoff_teams.unwrap_or(0.0);
        for r in &st.rows {
            let ink = if r.mine { k.fg } else { k.notable };
            let line = r.rank == playoff;
            let record =
                format!("{}-{}{}", num(r.wins), num(r.losses), if r.ties > 0.0 { format!("-{}", num(r.ties)) } else { String::new() });
            t = t.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .py(7.0)
                    .center_y()
                    .border_sides([0.0, 0.0, if line { 2.0 } else { 1.0 }, 0.0], if line { k.muted } else { k.border })
                    .child(text(num(r.rank)).font(LABEL).color(k.muted).w(20.0))
                    .child(
                        text(r.name.clone()).font(if r.mine { BODY_BOLD } else { SMALL }).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0),
                    )
                    .child(text(record).font(LABEL).color(ink).w(52.0))
                    .child(text(r.points_for.map(|p| format!("{p:.1}")).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted).w(60.0))
                    .child(text(r.streak.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted).w(28.0)),
            );
        }
        list = list.child(section("STANDINGS".into(), k)).child(t);
    }
    if let Some(ld) = &pg.leaders {
        let mut t = card(k).key("leaders").gap(0.0);
        for (i, p) in ld.players.iter().take(10).enumerate() {
            t = t.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .py(7.0)
                    .center_y()
                    .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                    .child(text(format!("{}", i + 1)).font(LABEL).color(k.muted).w(20.0))
                    .child(
                        col()
                            .w(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(p.name.clone()).font(if p.mine { BODY_BOLD } else { SMALL }).color(k.fg).truncate())
                            .child(
                                text(format!("{} · {}", p.team_abbrev.clone().unwrap_or_default(), p.fantasy_team))
                                    .font(LABEL_LIGHT)
                                    .color(k.muted)
                                    .truncate(),
                            ),
                    )
                    .child(text(num(p.points)).font(LABEL).color(k.fg)),
            );
        }
        list = list.child(section(format!("SCORING LEADERS · PERIOD {}", num(ld.scoring_period)), k)).child(t);
    }
    list_column("league-col", None, list)
}

// ---------------------------------------------------------------- Pane

fn sport_league(sport: &str) -> Option<League> {
    match sport {
        "football" => Some(League::Nfl),
        "basketball" => Some(League::Nba),
        "baseball" => Some(League::Mlb),
        _ => None,
    }
}

/// A Lineup Player's Game today, by team abbreviation in the Matchup's sport.
fn player_game<'a>(s: &'a State, sport: &str, p: &LineupPlayer) -> Option<&'a GameSummary> {
    let abbr = p.team_abbrev.as_deref()?;
    let league = sport_league(sport)?;
    s.tl.games.values().find(|g| g.league == league && (g.away_team.abbreviation == abbr || g.home_team.abbreviation == abbr))
}

/// What a Player did: a category league's day line, else their points by stat.
fn player_line(p: &LineupPlayer) -> String {
    match &p.day_line {
        Some(dl) if !dl.is_empty() => dl.iter().map(|d| format!("{} {}", d.value, d.label)).collect::<Vec<_>>().join(" · "),
        _ => p
            .breakdown
            .iter()
            .filter(|b| b.value != 0.0)
            .filter_map(|b| b.label.as_ref().map(|l| format!("{} {l}", num(b.value))))
            .collect::<Vec<_>>()
            .join(" · "),
    }
}

/// One Player's cell in the mirrored Lineups. `owner`: the league, when this is the Viewer's
/// own side (⌫ on it asks to drop the Player).
fn player_cell(s: &State, sport: &str, p: Option<&LineupPlayer>, right: bool, owner: Option<&str>, k: Sig) -> El {
    let cell = col().w(0.0).grow(1.0).min_w(0.0).gap(3.0).px(6.0).py(6.0);
    let Some(p) = p else { return cell };
    let label = format!(
        "{}, {}, {} points{}",
        p.name,
        p.slot,
        p.points.map(num).unwrap_or_else(|| "no".into()),
        p.injury.as_deref().map(|i| format!(", {}", humanize(i))).unwrap_or_default()
    );
    let mut cell = cell.role("listitem").label(label).focusable(true).focus_fill(k.well).radius(8.0);
    if let Some(league) = owner {
        let (league, player) =
            (league.to_string(), crate::api::actions::MovePlayer { espn_id: p.espn_id.unwrap_or(0), name: p.name.clone() });
        cell = cell
            .on_focus_change(move |s: &mut State, on, _| {
                if on {
                    s.fx.focused = Some((league.clone(), player.clone()));
                } else if s.fx.focused.as_ref().is_some_and(|(_, f)| f.name == player.name) {
                    s.fx.focused = None;
                }
            })
            // ⌫ drops (the keymap's fantasy.drop-player), before the Lineup's roving focus.
            .on_key(crate::keys::plain);
    }
    let mut c = if right { cell.items_end() } else { cell };
    let name = text(p.name.clone()).font(BODY_BOLD).color(k.fg).truncate().shrink().min_w(0.0);
    let pts = text(p.points.map(num).unwrap_or_else(|| "—".into())).font(NUM_SM).color(if p.points.unwrap_or(0.0) > 0.0 {
        k.fg
    } else {
        k.muted
    });
    c = c.child(if right {
        row().gap(8.0).center_y().min_w(0.0).child(pts).child(name)
    } else {
        row().gap(8.0).center_y().min_w(0.0).child(name).child(pts)
    });
    let mut meta = p.team_abbrev.clone().unwrap_or_default();
    if let Some(i) = &p.injury {
        meta.push_str(&format!(" · {}", i.chars().take(4).collect::<String>()));
    }
    if let Some(pr) = p.projected {
        meta.push_str(&format!(" · PROJ {}", num(pr)));
    }
    c = c.child(text(meta).font(LABEL_LIGHT).color(if p.injury.is_some() { k.live } else { k.muted }).truncate());
    let line = player_line(p);
    if !line.is_empty() {
        c = c.child(wrapping(line).font(LABEL_LIGHT).color(k.notable));
    }
    if let Some(g) = player_game(s, sport, p) {
        c = c.child(
            text(format!(
                "{} {} – {} {} · {}",
                g.away_team.abbreviation,
                num(g.score.away),
                num(g.score.home),
                g.home_team.abbreviation,
                game_status(g)
            ))
            .font(LABEL_LIGHT)
            .color(if g.status == "live" { k.live } else { k.muted })
            .truncate()
            .px(6.0)
            .py(4.0)
            .radius(6.0)
            .fill(k.well),
        );
    }
    c
}

/// Both Lineups side by side, slot by slot (arrows move along each side).
pub(super) fn mirrored(s: &State, sport: &str, mine: &[&LineupPlayer], theirs: &[&LineupPlayer], k: Sig) -> El {
    mirrored_owned(s, sport, mine, theirs, None, k)
}

fn mirrored_owned(s: &State, sport: &str, mine: &[&LineupPlayer], theirs: &[&LineupPlayer], owner: Option<&str>, k: Sig) -> El {
    let mut t = col().role("list").label("Lineups").directional_focus().w_full().gap(0.0);
    for i in 0..mine.len().max(theirs.len()) {
        let slot = mine.get(i).or(theirs.get(i)).map(|p| p.slot.clone()).unwrap_or_default();
        t = t.child(
            row()
                .key(format!("lineup-{i}-{slot}"))
                .w_full()
                .items_start()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(player_cell(s, sport, mine.get(i).copied(), false, owner, k).key(format!("cell-{i}-{slot}-l")))
                .child(text(slot.clone()).font(LABEL).color(k.muted).w(34.0).pt(10.0).center())
                .child(player_cell(s, sport, theirs.get(i).copied(), true, None, k).key(format!("cell-{i}-{slot}-r"))),
        );
    }
    t
}

fn find_league<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    if let Some(l) = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.id == id)) {
        return Some(l);
    }
    match &s.league {
        Some((_, Load::Ready(pg))) if pg.league.id == id => Some(&pg.league),
        _ => None,
    }
}

fn split_lineup(v: &[LineupPlayer]) -> (Vec<&LineupPlayer>, Vec<&LineupPlayer>) {
    v.iter().partition(|p| p.starter)
}

/// A Matchup in full, beside the list: the web's MatchupDetail (score pinned, the race or a
/// category Matchup's days, both Lineups mirrored by slot, roster moves, the league's other
/// Matchups, each of which opens here in full). ⌘N adds a Player; [ and ] step the days.
pub fn pane(s: &State, ui: Ui) -> Option<El> {
    let k = ui.k;
    let id = s.matchup_sel.as_ref()?;
    let l = find_league(s, id)?;
    let own = l.matchup.as_ref()?;
    let on_league_page = s.league.as_ref().is_some_and(|(open, _)| open == id);
    let action = (!on_league_page).then(|| {
        let id = id.clone();
        text("LEAGUE ›")
            .key("pane-league")
            .role("button")
            .label("Open the league")
            .focusable(true)
            .press_on_return()
            .font(LABEL)
            .color(k.muted)
            .px(6.0)
            .py(6.0)
            .on_press(move |s: &mut State| s.open_league(id.clone()))
    });
    let source = if l.provider == "sleeper" { "SLEEPER" } else { "ESPN FANTASY" };
    let other = s.fx.leagues.get(id).and_then(|e| e.other.as_ref());
    // Another Matchup open: the way back, then its score once read.
    let m = match other {
        Some((_, Load::Ready(m))) => m,
        Some(_) => {
            let pinned = fx::other_header(s, id, k);
            return Some(keyed(side_pane("matchup-pane", l.name.clone(), action, pinned, col(), k)));
        }
        None => own,
    };
    let mut pinned = card(k)
        .key("matchup-score")
        .child(row().w_full().gap(8.0).justify_between().child(text(source).font(LABEL_LIGHT).color(k.muted)).child(
            text(format!("WEEK {}{}", num(m.matchup_period), updated(m))).font(LABEL_LIGHT).color(k.muted).truncate().shrink().min_w(0.0),
        ))
        .child(scoreboard(m, k));
    if let Some(head) = fx::other_header(s, id, k) {
        pinned = col().w_full().gap(10.0).child(head).child(pinned);
    }
    // Adding a Player: the Available players browser takes the pane's body.
    if other.is_none()
        && let Some(panel) = s.players.as_ref().filter(|p| &p.league_id == id).and_then(|_| super::actions::players_panel(s, k))
    {
        return Some(keyed(side_pane("matchup-pane", l.name.clone(), action, Some(pinned), panel, k)));
    }
    let mut body = col().w_full().gap(12.0);
    if other.is_none()
        && let Some(race) = fx::race_card(s, id, m, k)
    {
        body = body.child(race);
    }
    if let Some(days) = fx::day_stepper(s, id, m, k) {
        body = body.child(days);
    }
    let owner = other.is_none().then_some(id.as_str());
    if let Some(day) = fx::day_body(s, id, &m.sport, k) {
        body = body.child(day);
    } else {
        let (mine_on, mine_bench) = split_lineup(&m.mine.lineup);
        let (theirs_on, theirs_bench) = m.opponent.as_ref().map(|o| split_lineup(&o.lineup)).unwrap_or_default();
        body = body.child(section("STARTERS".into(), k)).child(mirrored_owned(s, &m.sport, &mine_on, &theirs_on, owner, k));
        if !mine_bench.is_empty() || !theirs_bench.is_empty() {
            body = body.child(section("BENCH".into(), k)).child(mirrored_owned(s, &m.sport, &mine_bench, &theirs_bench, owner, k));
        }
    }
    if other.is_none() {
        if let Some(roster) = super::actions::roster_section(s, id, k) {
            body = body.child(roster);
        }
        if let Some(others) = fx::other_matchups(id, own, k) {
            body = body.child(others);
        }
    }
    Some(keyed(side_pane("matchup-pane", l.name.clone(), action, Some(pinned), body, k)))
}

/// The pane hears its keymap keys ([ and ] for the days, ⌫ to drop) before its roving groups.
fn keyed(pane: El) -> El {
    pane.on_key(crate::keys::plain)
}
