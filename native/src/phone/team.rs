//! A Team, pushed from its name or avatar (teams/TeamScreen.tsx, TeamResults.tsx): its logo, record
//! and recent form, its results as a chart, the Viewer's Predictions on it, then its schedule (a
//! tap on an opponent opens that Team, on a result that Game) or its roster (each opens the Player).

use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::game::quiet;
use super::nav::{self, Page};
use super::player::{NAME_LG, follow_key, predictions, ruled, titled};
use super::{Frame, TOUCH, icons, timeline};
use crate::api::teams::{RosterPlayer, TeamGame, TeamPage, TeamProfile};
use crate::api::{League, TeamRef};
use crate::app::entity::{TeamPane, TeamTab};
use crate::app::{Load, State};
use crate::ui::entity::{clock, day};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{charts, images};

const RESULTS_SHOWN: usize = 10;
const UPCOMING_SHOWN: usize = 5;

/// A Team's page speaks of it as every Game does.
fn as_ref(t: &TeamProfile) -> TeamRef {
    TeamRef {
        id: t.id.clone(),
        abbreviation: t.abbreviation.clone(),
        logo_url: t.logo_url.clone(),
        colors: t.colors.clone(),
        rank: None,
        conference: None,
        name: Some(t.name.clone()),
    }
}

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let title = text("Team").font(TITLE).color(f.k.fg);
    let Some((t, page)) = nav::team(s, id).and_then(|t| Some((t, t.load.ready()?))) else {
        let body = match nav::team(s, id).map(|t| &t.load) {
            Some(Load::Failed(why)) => nav::problem("team", why, f.k),
            _ => nav::waiting("team", &[88.0, 180.0, 48.0, 56.0, 56.0], f.k),
        };
        return nav::screen("team", None, title, None, col().child(body), f, |e| e);
    };
    let team = as_ref(&page.team);
    let k = nav::tinted(Some(&team), f.k);
    let color = nav::wash(team.colors.as_ref(), f.k);
    let mut body = col().gap(18.0);
    if t.rereading || s.phone.refreshing {
        body = body.child(timeline::reading_again(k));
    }
    body = body
        .child(header(s, page, &team, f, k))
        .children(super::standings::line(s, id, page.team.league, k))
        .children(charts::team_results(&page.games, f.width - 54.0, k))
        .children(predictions(&page.predictions, f, k))
        .child(tabs(t.tab, page.roster.len(), k));
    body = match t.tab {
        TeamTab::Schedule => schedule(t, page, f, k, body),
        TeamTab::Roster => roster(&page.roster, page.team.league, k, body),
    };
    nav::screen("team", nav::crown(color, color, f), title, None, body, f, |e| e.on_scroll_offset(timeline::on_pull))
}

fn header(s: &State, page: &TeamPage, team: &TeamRef, f: Frame, k: Sig) -> El {
    let t = &page.team;
    // The logo on a panel, the Team's color as its bottom edge.
    let mut mark = el().size(88.0, 88.0).radius(18.0).fill(k.surface).border(1.0, k.border).clip_rounded(18.0).center();
    mark = mark.child(images::team_logo(team, 60.0));
    if t.colors.is_some() {
        mark = mark.child(el().absolute(0.0, 84.0).size(88.0, 4.0).fill(team_color(team)));
    }
    let name = match t.rank {
        Some(r) => format!("#{r} {}", t.name),
        None => t.name.clone(),
    };
    let ranked = t.rank.map_or(0, |r| format!("#{r}").len());
    let mut about = row().gap(6.0).center_y().child(images::league_logo(t.league, 16.0));
    about = about.child(text(t.conference.as_deref().map_or(t.league.label().to_string(), conference)).font(TEXT_SM).color(k.muted));
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            wrapping(name)
                .key("team-name")
                .role("heading")
                .font(NAME_LG)
                .color(k.fg)
                .spans(vec![rune::Span { color: Some(k.muted), ..rune::Span::new(0, ranked).weight(700.0) }]),
        )
        .child(about)
        .children(t.record.as_ref().map(|r| {
            // Beside the logo, with room for a hockey record at large text.
            let size = ((f.width - 136.0) / (r.chars().count() as f32 * 0.6)).min(34.0);
            row()
                .key("team-record")
                .label(format!("Record {r}"))
                .gap(8.0)
                .items_end()
                .flex_wrap()
                .child(text(r.clone()).font(num_style(size)).color(k.fg))
                .child(label("Record", k).mb(7.0))
        }))
        .children(recent_form(page, k))
        .child(row().child(follow_key(s, "team", &t.id, &t.name, t.league, k)));
    row().key("team-head").w_full().min_w(0.0).gap(16.0).child(mark).child(words)
}

fn conference(c: &str) -> String {
    match c {
        "sec" => "SEC",
        "big10" => "Big Ten",
        "big12" => "Big 12",
        "acc" => "ACC",
        other => return other.to_uppercase(),
    }
    .into()
}

/// The last Finals (football looks back 5, everything else 10) and the record over them; the NHL
/// keeps overtime losses apart, as its season records do.
fn last_games(page: &TeamPage) -> (Vec<&str>, String) {
    let n = if matches!(page.team.league, League::Nfl | League::Cfb) { 5 } else { 10 };
    let finals: Vec<&str> = page.games.iter().filter(|g| g.status == "final").filter_map(|g| g.result.as_deref()).collect();
    let recent = finals[finals.len().saturating_sub(n)..].to_vec();
    let count = |r: &str| recent.iter().filter(|x| **x == r).count();
    let (w, l, t, otl) = (count("W"), count("L"), count("T"), count("OTL"));
    let record = match () {
        _ if page.team.league == League::Nhl => format!("{w}–{l}–{otl}"),
        _ if t > 0 => format!("{w}–{}–{t}", l + otl),
        _ => format!("{w}–{}", l + otl),
    };
    (recent, record)
}

/// "Last 5 3–2" and the results as chips, oldest to newest.
fn recent_form(page: &TeamPage, k: Sig) -> Option<El> {
    let (recent, record) = last_games(page);
    if recent.is_empty() {
        return None;
    }
    let mut chips = row().gap(2.0).flex_wrap();
    for r in &recent {
        let won = *r == "W";
        let c = el().h(20.0).min_w(20.0).px(4.0).center().radius(5.0);
        let c = if won { c.fill(k.fg) } else { well(c, k) };
        chips = chips.child(c.child(text(r.to_string()).font(LABEL_3XS_BOLD).color(if won { k.bg } else { k.muted })));
    }
    let said = row().gap(6.0).child(label(format!("Last {}", recent.len()), k)).child(label(record.clone(), k).color(k.fg.alpha(0.8)));
    Some(col().key("team-form").label(format!("Last {}: {record}", recent.len())).w_full().gap(4.0).child(said).child(chips))
}

fn tabs(now: TeamTab, players: usize, k: Sig) -> El {
    let mut tray = well(row(), k).key("team-tabs").role("tablist").label("Team").w_full().padding(4.0).gap(4.0).radius(13.0);
    for (tab, name, n) in [(TeamTab::Schedule, "Schedule", 0), (TeamTab::Roster, "Roster", players)] {
        let on = tab == now;
        let ink = if on { k.fg } else { k.muted };
        let mut t = segment(row(), on, k)
            .key(format!("tab-{}", name.to_lowercase()))
            .role("tab")
            .label(name)
            .checked(on)
            .focusable(true)
            .h(TOUCH)
            .w(0.0)
            .grow(1.0)
            .gap(6.0)
            .center()
            .radius(10.0)
            .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(ink));
        if n > 0 {
            t = t.child(text(n.to_string()).font(LABEL_3XS).color(k.muted));
        }
        tray = tray.child(t.on_press(move |s: &mut State, tx: &mut Tx| {
            s.set_team_tab(tab);
            tx.haptic(rune::Haptic::Selection);
        }));
    }
    tray
}

// ---------------------------------------------------------------- Schedule

fn schedule(t: &TeamPane, page: &TeamPage, f: Frame, k: Sig, body: El) -> El {
    if page.games.is_empty() {
        return body.child(if page.schedule_error {
            well(row(), k)
                .key("schedule-error")
                .role("alert")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .px(14.0)
                .py(8.0)
                .radius(18.0)
                .child(wrapping("Couldn’t load the schedule right now.").font(TEXT_SM).color(k.fg).w(0.0).grow(1.0))
                .child(if t.rereading {
                    label("Trying…", k)
                } else {
                    nav::small_key("schedule-retry", "Try again", k).on_press(|s: &mut State| {
                        s.reread_pane();
                    })
                })
        } else {
            quiet("no-games", "No games on the schedule.", k)
        });
    }
    let of = |keep: &dyn Fn(&TeamGame) -> bool| page.games.iter().filter(|g| keep(g)).collect::<Vec<_>>();
    // A postponed Game whose date has passed is played as another Game, if at all.
    let now = chrono::Utc::now();
    let to_come = |g: &TeamGame| g.status == "postponed" && parse_instant(&g.starts_at).is_some_and(|d| d > now);
    let live = of(&TeamGame::live);
    let upcoming = of(&|g| g.status == "scheduled" || to_come(g));
    let mut results = of(&|g| g.status == "final");
    results.reverse();
    let next = if t.all_upcoming { upcoming.len() } else { UPCOMING_SHOWN };
    let past = if t.all_results { results.len() } else { RESULTS_SHOWN };
    body.children(games("Live", &live, live.len(), String::new(), t, f, k))
        .children(games("Up next", &upcoming, next, format!("All {} to come", upcoming.len()), t, f, k))
        .children(games("Results", &results, past, format!("All {} results", results.len()), t, f, k))
}

fn games(title: &'static str, all: &[&TeamGame], shown: usize, more: String, t: &TeamPane, f: Frame, k: Sig) -> Option<El> {
    if all.is_empty() {
        return None;
    }
    let shown = &all[..shown.min(all.len())];
    let mut card = panel(k).role("list").label(title);
    for (i, g) in shown.iter().enumerate() {
        card = card.child(ruled(game_row(g, t, f, k), i + 1 == shown.len(), k));
    }
    let mut c = col().w_full().gap(10.0).child(card);
    if shown.len() < all.len() {
        let results = title == "Results";
        c = c.child(
            row()
                .key(if results { "all-results" } else { "all-upcoming" })
                .role("button")
                .label(more.clone())
                .focusable(true)
                .w_full()
                .h(TOUCH)
                .child(
                    key_cap(row().w_full().h(42.0).center().radius(10.0), false, k)
                        .child(text(more.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg)),
                )
                .on_press(move |s: &mut State| s.show_all_team_games(results)),
        );
    }
    Some(titled(title, Some(label(all.len().to_string(), k)), c, k).key(format!("team-{}", title.to_lowercase().replace(' ', "-"))))
}

/// A Game on the schedule: its day, the opponent (a tap opens them) and how it went (a tap opens it).
fn game_row(g: &TeamGame, t: &TeamPane, f: Frame, k: Sig) -> El {
    let o = &g.opponent;
    let when = || text(day(&g.starts_at)).font(LABEL_3XS).color(k.muted);
    // Large text or a small phone: the day goes over the opponent.
    let narrow = f.width < 350.0;
    let mut name = row().gap(3.0).center_y().min_w(0.0);
    name = name.children(o.rank.map(|r| text(r.to_string()).font(TextStyle::new(11.0, 700.0)).color(k.muted)));
    name = name.child(text(o.abbreviation.clone()).font(TextStyle::new(15.0, 500.0)).color(k.fg));
    let mut opponent = row()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .min_h(56.0)
        .gap(6.0)
        .center_y()
        .child(text(if g.home { "vs" } else { "@" }).font(TEXT_XS).color(k.muted).w(16.0))
        .child(images::logo_url(o.logo_url.as_deref(), k.muted, 24.0))
        .child(if narrow { col().gap(1.0).child(name).child(when()) } else { name });
    if let Some(id) = o.id.clone() {
        opponent = opponent
            .key(format!("opponent-{}", g.source_game_id))
            .role("button")
            .label(format!("{} team", o.name))
            .focusable(true)
            .press_scale(0.98)
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Team(id.clone()), tx));
    }
    let opening = t.opening.as_deref() == Some(g.source_game_id.as_str());
    let mut result = row().min_h(56.0).gap(6.0).center_y().pl(8.0).child(outcome(g, k));
    if g.playable() {
        let game = g.clone();
        result = result
            .key(format!("open-{}", g.source_game_id))
            .role("button")
            .label("Open this game")
            .focusable(true)
            .disabled(opening)
            .press_scale(0.96)
            .child(if opening {
                text("…").font(TEXT_SM_SEMI).color(k.muted).w(12.0)
            } else {
                icon(&icons::CHEVRON_RIGHT, 12.0).color(k.muted)
            })
            .on_press(move |s: &mut State, tx: &mut Tx| match &game.game_id {
                Some(id) => nav::open(s, Page::Game(id.clone()), tx),
                // Stored first; its answer opens it (`nav::poll`).
                None => s.open_team_game(&game, None),
            });
    }
    let r = row().role("listitem").w_full().min_w(0.0).gap(6.0).center_y().px(12.0);
    let r = if narrow { r } else { r.child(row().w(78.0).child(when())) };
    r.child(opponent).child(result)
}

fn outcome(g: &TeamGame, k: Sig) -> El {
    let plain = |t: String| text(t).font(TEXT_SM).color(k.muted);
    match g.status.as_str() {
        "scheduled" => plain(clock(&g.starts_at)),
        "postponed" => plain("Postponed".into()),
        _ => {
            let mark = if g.live() {
                row().gap(4.0).center_y().child(led_lit(6.0)).child(text("LIVE").font(LABEL_3XS_BOLD).color(k.live))
            } else {
                let r = g.result.clone().unwrap_or_default();
                let ink = if r == "W" { k.fg } else { k.muted };
                row().child(text(r).font(TextStyle::new(13.0, 700.0)).color(ink))
            };
            // Fixed columns, so results line up down the list.
            let score = text(format!("{}–{}", g.score.team, g.score.opponent)).font(TEXT_SM_SEMI.features("\"tnum\"")).color(k.fg);
            row().gap(4.0).center_y().child(row().w(42.0).center().child(mark)).child(score.w(58.0).align(rune::Align::End))
        }
    }
}

// ---------------------------------------------------------------- Roster

/// Each sport's roster groups, in their usual order (lib/teams/positions.ts).
fn groups(league: League) -> &'static [(&'static str, &'static [&'static str])] {
    match league {
        League::Nfl | League::Cfb => &[
            ("Quarterbacks", &["QB"]),
            ("Running backs", &["RB", "FB", "HB"]),
            ("Wide receivers", &["WR"]),
            ("Tight ends", &["TE"]),
            ("Offensive line", &["OL", "OT", "OG", "T", "G", "C", "IOL"]),
            ("Defensive line", &["DL", "DE", "DT", "NT", "EDGE"]),
            ("Linebackers", &["LB", "OLB", "ILB", "MLB"]),
            ("Defensive backs", &["DB", "CB", "S", "FS", "SS"]),
            ("Special teams", &["K", "PK", "P", "LS", "PR", "KR"]),
        ],
        League::Mlb => &[
            ("Pitchers", &["P", "SP", "RP", "TWP"]),
            ("Catchers", &["C"]),
            ("Infielders", &["1B", "2B", "3B", "SS", "IF"]),
            ("Outfielders", &["LF", "CF", "RF", "OF"]),
            ("Designated hitters", &["DH"]),
        ],
        League::Nba | League::Cbb => &[("Guards", &["G", "PG", "SG"]), ("Forwards", &["F", "SF", "PF"]), ("Centers", &["C"])],
        League::Nhl => {
            &[("Centers", &["C"]), ("Left wings", &["L", "LW"]), ("Right wings", &["R", "RW"]), ("Defense", &["D"]), ("Goalies", &["G"])]
        }
    }
}

fn roster_groups(league: League, players: &[RosterPlayer]) -> Vec<(&'static str, Vec<&RosterPlayer>)> {
    let all = groups(league);
    let mut out: Vec<(&str, Vec<&RosterPlayer>)> = all.iter().map(|g| (g.0, vec![])).chain([("Other", vec![])]).collect();
    for p in players {
        let pos = p.position.as_deref().unwrap_or("").to_uppercase();
        let at = all.iter().position(|g| g.1.contains(&pos.as_str())).unwrap_or(all.len());
        out[at].1.push(p);
    }
    out.retain(|g| !g.1.is_empty());
    out.iter_mut().for_each(|g| g.1.sort_by_key(|p| p.name.to_lowercase()));
    out
}

fn roster(all: &[RosterPlayer], league: League, k: Sig, mut body: El) -> El {
    if all.is_empty() {
        return body.child(quiet("no-roster", "No roster yet.", k));
    }
    for (name, players) in roster_groups(league, all) {
        let mut card = panel(k).role("list").label(name);
        for (i, p) in players.iter().enumerate() {
            let id = p.id.clone();
            card = card.child(
                ruled(row(), i + 1 == players.len(), k)
                    .key(format!("roster-{}", p.id))
                    .role("button")
                    .label(format!("{}, {}", p.name, p.position.as_deref().unwrap_or(name)))
                    .focusable(true)
                    .press_fill(k.well)
                    .w_full()
                    .min_w(0.0)
                    .min_h(56.0)
                    .gap(12.0)
                    .px(12.0)
                    .py(8.0)
                    .center_y()
                    .child(images::player_avatar(&p.name, p.headshot_url.as_deref(), None, 40.0, k))
                    .child(wrapping(p.name.clone()).font(TextStyle::new(15.0, 500.0).lh(20.0)).color(k.fg).w(0.0).grow(1.0))
                    .children(p.position.as_ref().map(|t| label(t.clone(), k)))
                    .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(k.muted))
                    .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx)),
            );
        }
        body = body.child(titled(name, Some(label(players.len().to_string(), k)), card, k));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(league: &str, results: &[&str]) -> TeamPage {
        let games: Vec<serde_json::Value> = results
            .iter()
            .enumerate()
            .map(|(i, r)| {
                serde_json::json!({ "sourceGameId": i.to_string(), "gameId": null, "sportsDay": "2026-12-01", "startsAt": "2026-12-01T18:00Z",
                    "status": "final", "home": true, "score": { "team": 1, "opponent": 0 }, "result": r,
                    "opponent": { "id": null, "name": "X", "abbreviation": "X", "logoUrl": null, "rank": null } })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "team": { "id": "t", "name": "T", "abbreviation": "T", "logoUrl": null, "league": league, "colors": null, "rank": null, "conference": null, "record": null },
            "games": games, "roster": [], "scheduleError": false, "predictions": []
        }))
        .expect("a page")
    }

    #[test]
    fn recent_records_read_as_the_web_has_them() {
        assert_eq!(last_games(&page("nfl", &["L", "W", "W", "L", "T", "W"])).1, "3–1–1", "football looks back five");
        assert_eq!(last_games(&page("nhl", &["W", "OTL", "L"])).1, "1–1–1");
        assert_eq!(last_games(&page("nba", &["W", "L"])).1, "1–1");
    }

    #[test]
    fn a_roster_groups_by_position_in_the_sports_order() {
        let p = |name: &str, pos: Option<&str>| RosterPlayer {
            id: name.into(),
            name: name.into(),
            position: pos.map(Into::into),
            headshot_url: None,
        };
        let r = [p("Zed", Some("RW")), p("Bo", Some("C")), p("Al", Some("C")), p("Who", None), p("Gus", Some("G"))];
        let g: Vec<(&str, Vec<&str>)> =
            roster_groups(League::Nhl, &r).into_iter().map(|(n, v)| (n, v.iter().map(|p| p.name.as_str()).collect())).collect();
        assert_eq!(g, [("Centers", vec!["Al", "Bo"]), ("Right wings", vec!["Zed"]), ("Goalies", vec!["Gus"]), ("Other", vec!["Who"])]);
    }
}
