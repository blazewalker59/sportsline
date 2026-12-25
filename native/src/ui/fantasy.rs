//! Fantasy (ESPN, Sleeper), read-only: a card per league with its Matchup and a league's page
//! (Matchup, Standings, Scoring leaders): the web's FantasyScreen and LeagueScreen. A Matchup
//! in full is the pane beside them (`matchup`); the league page's other tabs are drawn by
//! `fantasy_extras`.

use rune::{El, col, row, text};

use super::fantasy_extras as fx;
use super::format::*;
use super::predictions::link_card;
use super::theme::*;
use super::{Ui, list_column, loading_or_error, page};
use crate::api::accounts::{FantasyLeague, FantasyLeaguePage, Matchup};
use crate::app::{Load, State};

pub fn list(s: &State, ui: Ui) -> El {
    let k = ui.k;
    if let Some((id, load)) = &s.league {
        return league_page(s, id, load, k);
    }
    let mut list = page("fantasy").child(row().w_full().justify_between().center_y().child(text("FANTASY").font(LABEL).color(k.fg)).child(
        super::keys::hinted_pill("refresh-fantasy", "REFRESH", "view.refresh", super::keys::At::Corner, k).on_press(
            |s: &mut State, tx: &mut rune::Tx| {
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
            .center_y()
            .child(league_mark(l, 20.0))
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
                .child(text(format!("{}{}", super::matchup::period_label(m).to_uppercase(), updated(m))).font(LABEL_LIGHT).color(k.muted))
                .child(super::matchup::scoreboard(m, true, None, false, None, k));
            c.on_press(move |s: &mut State| s.select_matchup(id.clone()))
        }
        None => c.child(text("No Matchup this week.").font(SMALL).color(k.muted)),
    }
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
        .child(row().w_full().gap(12.0).center_y().child(league_mark(l, 28.0)).child(wrapping(l.name.clone()).font(HEADLINE).color(k.fg)))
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
        let sel = s.matchup_sel.as_deref() == Some(id);
        let id = id.to_string();
        let source = if l.provider == "sleeper" { "SLEEPER" } else { "ESPN" };
        list = list.child(section(format!("MATCHUP · {}", super::matchup::period_label(m).to_uppercase()), k)).child(
            selectable(card(k).key("league-matchup").label("Matchup"), sel, k)
                .on_press(move |s: &mut State| s.select_matchup(id.clone()))
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(text(format!("{source} {}", l.sport.to_uppercase())).font(LABEL_LIGHT).color(k.muted))
                        .child(text(super::matchup::period_label(m).to_uppercase()).font(LABEL_LIGHT).color(k.muted)),
                )
                .child(super::matchup::scoreboard(m, true, None, false, None, k)),
        );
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
                    .child({
                        let url = crate::media::source::fantasy_headshot(
                            &l.sport,
                            p.espn_id,
                            p.source_player_id.as_deref(),
                            p.headshot.as_deref(),
                            p.team_logo.as_deref(),
                        );
                        super::images::player_avatar(&p.name, url.as_deref(), None, 28.0, k)
                    })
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

/// The league's sport's mark (the web's LeagueLogo beside a league's name).
fn league_mark(l: &FantasyLeague, size: f32) -> El {
    match super::matchup::sport_league(&l.sport) {
        Some(league) => super::images::league_logo(league, size),
        None => rune::el().size(size, size),
    }
}
