//! A Player in the pane (the web's PlayerScreen and PlayerProfile): who they are and their
//! Team (opens it), their Game now or next (opens it) with their line in it, the Viewer's stake
//! (Fantasy matchups, open Predictions), the latest note, their season, recent form as a chart
//! and a list, news, and every Play naming them, by day, paging back with "Earlier plays".
//! The Source detail re-reads every 30 s while their Game is live (app::entity).

use rune::{Align, El, col, row, text};

use super::charts::{self, player_form};
use super::entity::*;
use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error};
use crate::api::players::{PlayerDetail, PlayerLine, PlayerOverview, PlayerScreen};
use crate::app::State;
use crate::app::entity::{Open, PlayerPane};

pub fn view(s: &State, p: &PlayerPane, screen: &PlayerScreen, ui: Ui) -> El {
    let k = ui.k;
    let who = &screen.player;
    let mut body = col().w_full().min_w(0.0).gap(16.0);

    // Who.
    let mut facts = row().gap(8.0).center_y().min_w(0.0).child(text(who.league.label()).font(LABEL).color(k.muted));
    if let Some(pos) = &who.position {
        facts = facts.child(text(pos.clone()).font(LABEL).color(k.muted));
    }
    let mut info = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text(who.name.clone()).font(HEADLINE).color(k.fg).wrap().shrink().min_w(0.0))
        .child(facts);
    if let Some(team) = &who.team {
        let name = team.name.clone().unwrap_or_else(|| team.abbreviation.clone());
        let link = row()
            .gap(6.0)
            .center_y()
            .child(team_mark(team, k))
            .child(text(name.clone()).font(SMALL).color(k.muted).truncate().shrink().min_w(0.0))
            .child(chevron(k));
        info = info.child(opens(link, "player-team", format!("{name} team page"), Open::Team(team.id.clone())));
    }
    if let Some(f) = p.detail.ready().and_then(|d| d.overview.as_ref()).and_then(|o| o.fantasy.clone()) {
        info = info.child(text(f.to_uppercase()).font(LABEL_LIGHT).color(k.muted));
    }
    let follow = super::actions::follow_pill(s, "player", &who.id, "Follow", who.league, k).label(format!(
        "{} {}",
        if s.is_following("player", &who.id) { "Unfollow" } else { "Follow" },
        who.name
    ));
    info = info.child(row().child(follow));
    body = body.child(
        row()
            .key("player-head")
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .child(avatar(&who.name, who.headshot_url.as_deref(), who.team.as_ref(), 72.0, k))
            .child(info),
    );

    // Their Game and the Source's detail (read apart; slow).
    match &p.detail {
        crate::app::Load::Ready(d) => {
            if let Some(g) = game_section(d, k) {
                body = body.child(g);
            }
            if let Some(o) = &d.overview {
                body = body.children(overview_sections(screen, o, k));
            } else {
                body = body.children(stake_sections(screen, k));
            }
        }
        other => {
            body = body.children(stake_sections(screen, k));
            if let Some(msg) = loading_or_error(other, k) {
                body = body.child(msg.key("player-detail-state"));
            }
        }
    }
    body = body.child(plays(p, screen, k));
    pane(s, "player-pane", "Player".into(), None, body, ui)
}

/// Fantasy and Predictions, in the web's order, when there's no overview to put them among.
fn stake_sections(screen: &PlayerScreen, k: Sig) -> Vec<El> {
    [fantasy(screen, k), predictions(screen, k)].into_iter().flatten().collect()
}

fn overview_sections(screen: &PlayerScreen, o: &PlayerOverview, k: Sig) -> Vec<El> {
    let mut out = stake_sections(screen, k);
    if let Some(n) = &o.note {
        let mut c =
            card(k).key("player-note").gap(6.0).child(text(n.headline.clone()).font(BODY_BOLD).color(k.fg).wrap().shrink().min_w(0.0));
        if let Some(story) = &n.story {
            c = c.child(text(story.clone()).font(SMALL).color(k.muted).wrap().shrink().min_w(0.0));
        }
        out.push(titled("player-latest", "Latest", None, c, k));
    }
    if let Some(season) = &o.season {
        let mut grid = col().w_full().min_w(0.0).gap(10.0);
        let mut group: Option<&str> = None;
        let mut line = row().w_full().min_w(0.0).gap(6.0);
        let mut n = 0;
        for st in &season.stats {
            if st.group.as_deref() != group || n == 4 {
                if n > 0 {
                    grid = grid.child(line);
                }
                if st.group.as_deref() != group
                    && let Some(g) = &st.group
                {
                    grid = grid.child(text(g.to_uppercase()).font(LABEL_LIGHT).color(k.muted));
                }
                group = st.group.as_deref();
                line = row().w_full().min_w(0.0).gap(6.0);
                n = 0;
            }
            line = line.child(readout(&st.label, text(st.value.clone()).font(NUM_SM).color(k.fg), k));
            n += 1;
        }
        if n > 0 {
            grid = grid.child(line);
        }
        out.push(titled("player-season", &season.title, None, grid.px(8.0).py(12.0).radius(18.0).fill(k.well), k));
    }
    if !o.recent.is_empty() {
        let mut c = col().w_full().min_w(0.0).gap(8.0);
        if let Some(chart) = o.form.as_ref().and_then(|f| player_form(f, &o.recent, charts::W, k)) {
            c = c.child(chart);
        }
        let rows: Vec<El> = o
            .recent
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let result = [g.result.clone(), g.score.clone()].into_iter().flatten().collect::<Vec<_>>().join(" ");
                let won = g.result.as_deref() == Some("W");
                control(
                    row()
                        .key(format!("recent-{i}"))
                        .w_full()
                        .min_w(0.0)
                        .gap(10.0)
                        .center_y()
                        .px(12.0)
                        .py(8.0)
                        .child(text(day(&g.date)).font(LABEL_LIGHT).color(k.muted).w(76.0))
                        .child(text(format!("{}{}", if g.home { "vs " } else { "@ " }, g.opponent)).font(LABEL).color(k.fg).w(58.0))
                        .child(text(g.line.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                        .child(text(result.clone()).font(LABEL).color(if won { k.fg } else { k.muted })),
                    "listitem",
                    format!("{} {} {}: {}, {result}", g.date, if g.home { "vs" } else { "at" }, g.opponent, g.line),
                )
                .focus_fill(k.well)
            })
            .collect();
        c = c.child(list("recent-list", "Recent games", rows, k));
        out.push(titled("player-recent", "Recent games", None, c, k));
    }
    if !o.news.is_empty() {
        let rows: Vec<El> = o
            .news
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let when = n.published.as_deref().map(ago).unwrap_or_default();
                control(
                    col()
                        .key(format!("news-{i}"))
                        .w_full()
                        .min_w(0.0)
                        .gap(2.0)
                        .px(12.0)
                        .py(9.0)
                        .child(text(n.headline.clone()).font(SMALL).color(k.fg).wrap().shrink().min_w(0.0))
                        .child(text(when.to_uppercase()).font(LABEL_LIGHT).color(k.muted)),
                    "listitem",
                    n.headline.clone(),
                )
                .focus_fill(k.well)
            })
            .collect();
        out.push(titled("player-news", "News", None, list("news-list", "News", rows, k), k));
    }
    out
}

/// "Live now", "Today" or "Next game": their Team's Game (opens it) and their line in it.
fn game_section(d: &PlayerDetail, k: Sig) -> Option<El> {
    let next = d.overview.as_ref().and_then(|o| o.next.as_ref());
    let Some(g) = &d.game else {
        let n = next?;
        let c = card(k).key("player-next").child(
            row()
                .gap(10.0)
                .child(text(day(&n.date)).font(LABEL).color(k.muted))
                .child(text(format!("{}{}", if n.home { "vs " } else { "@ " }, n.opponent)).font(BODY_BOLD).color(k.fg)),
        );
        return Some(titled("player-game", "Next game", None, c, k));
    };
    let live = d.live();
    let started = live || g.status == "final";
    let title = if live {
        "Live now"
    } else if started {
        "Today"
    } else {
        "Next game"
    };
    let score = if started {
        format!("{} {} – {} {}", g.away_team.abbreviation, num(g.score.away), num(g.score.home), g.home_team.abbreviation)
    } else {
        format!("{} @ {}", g.away_team.abbreviation, g.home_team.abbreviation)
    };
    let head = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(led(live))
        .child(text(score.clone()).font(BODY_BOLD).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
        .child(text(game_status(g).to_uppercase()).font(LABEL).color(if live { k.live } else { k.muted }))
        .child(chevron(k));
    let mut c = col().w_full().min_w(0.0).gap(10.0).child(opens(
        head,
        "player-game-open",
        format!("{score}, open the game"),
        Open::Game(g.id.clone()),
    ));
    for (i, l) in d.line.iter().enumerate() {
        c = c.child(line_table(l, i, k));
    }
    Some(titled("player-game", title, None, c.padding(14.0).radius(18.0).fill(k.surface).border(1.0, k.border), k))
}

/// One of their box-score rows: the table's title, its columns over their values.
fn line_table(l: &PlayerLine, i: usize, k: Sig) -> El {
    let mut heads = row().w_full().min_w(0.0);
    let mut vals = row().w_full().min_w(0.0);
    for (c, name) in l.columns.iter().enumerate() {
        let v = l
            .values
            .get(c)
            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.as_f64().map(num).unwrap_or_default()))
            .unwrap_or_default();
        heads = heads.child(text(name.clone()).font(LABEL_LIGHT).color(k.muted).w(0.0).grow(1.0).min_w(0.0).align(Align::Center));
        vals = vals.child(text(v).font(BODY_BOLD).color(k.fg).w(0.0).grow(1.0).min_w(0.0).align(Align::Center));
    }
    let label = l
        .columns
        .iter()
        .zip(&l.values)
        .map(|(c, v)| format!("{c} {}", v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))
        .collect::<Vec<_>>()
        .join(", ");
    col()
        .key(format!("player-line-{i}"))
        .role("table")
        .label(format!("{}: {label}", l.title))
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .px(6.0)
        .py(8.0)
        .radius(12.0)
        .fill(k.well)
        .child(text(l.title.to_uppercase()).font(LABEL).color(k.muted).px(4.0))
        .child(heads)
        .child(vals)
}

fn fantasy(screen: &PlayerScreen, k: Sig) -> Option<El> {
    if screen.fantasy.is_empty() {
        return None;
    }
    let rows: Vec<El> = screen
        .fantasy
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mine = e.side == "mine";
            let team = if mine { e.league.team_name.clone().unwrap_or_else(|| "Your team".into()) } else { format!("vs {}", e.team) };
            let pts = e.player.points.map(num).unwrap_or_else(|| "–".into());
            let proj = e.player.projected.map(|p| format!("proj {}", num(p))).unwrap_or_default();
            let slot = if mine && !e.player.starter { "BENCH".to_string() } else { e.player.slot.clone() };
            control(
                row()
                    .key(format!("fantasy-{i}"))
                    .w_full()
                    .min_w(0.0)
                    .gap(10.0)
                    .center_y()
                    .px(12.0)
                    .py(9.0)
                    .child(
                        col().w(0.0).grow(1.0).min_w(0.0).child(text(e.league.name.clone()).font(BODY_BOLD).color(k.fg).truncate()).child(
                            text(format!("{} · {slot}", team.to_uppercase()))
                                .font(LABEL_LIGHT)
                                .color(if mine { k.fg } else { k.muted })
                                .truncate(),
                        ),
                    )
                    .child(
                        col()
                            .items_end()
                            .child(text(pts.clone()).font(NUM_SM).color(k.fg))
                            .child(text(proj.clone()).font(LABEL_LIGHT).color(k.muted)),
                    ),
                "listitem",
                format!("{}: {team}, {slot}, {pts} points {proj}", e.league.name),
            )
            .focus_fill(k.well)
        })
        .collect();
    Some(titled("player-fantasy", "Fantasy", None, list("fantasy-list", "Fantasy", rows, k), k))
}

fn predictions(screen: &PlayerScreen, k: Sig) -> Option<El> {
    predictions_section("player-predictions", &screen.predictions, k)
}

/// "Your predictions": the Viewer's open Predictions with a Leg on this Player or Team.
pub fn predictions_section(key: &'static str, preds: &[crate::api::accounts::Prediction], k: Sig) -> Option<El> {
    if preds.is_empty() {
        return None;
    }
    let rows: Vec<El> = preds
        .iter()
        .map(|p| {
            let chance = p.chance.map(pct).unwrap_or_else(|| "–".into());
            let worth = p.value.map(money).unwrap_or_default();
            let old = p.price_age(chrono::Utc::now()).map(|a| format!(" {}", a.to_uppercase())).unwrap_or_default();
            control(
                col()
                    .key(format!("{key}-{}", p.id))
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .px(12.0)
                    .py(10.0)
                    .child(
                        row()
                            .w_full()
                            .min_w(0.0)
                            .gap(10.0)
                            .center_y()
                            .child(text(p.title.clone()).font(BODY_BOLD).color(k.fg).wrap().max_lines(2).w(0.0).grow(1.0).min_w(0.0))
                            .child(text(chance.clone()).font(NUM_SM).color(k.fg)),
                    )
                    .child(meter(p.chance.unwrap_or(0.0), k))
                    .child(
                        text(format!("{} · {} · WORTH {worth}{old}", p.side.to_uppercase(), p.kind.to_uppercase()))
                            .font(LABEL_LIGHT)
                            .color(k.muted),
                    ),
                "listitem",
                format!("{}: {chance}, worth {worth}", p.title),
            )
            .focus_fill(k.well)
        })
        .collect();
    Some(titled(key, "Your predictions", Some(preds.len()), list(format!("{key}-list"), "Your predictions", rows, k), k))
}

/// Every Play naming them, newest first, under each Sports Day; "Earlier plays" pages back.
fn plays(p: &PlayerPane, screen: &PlayerScreen, k: Sig) -> El {
    let mut rows = vec![];
    let mut last_day: Option<&str> = None;
    for it in &screen.items {
        if last_day != Some(it.sports_day.as_str()) {
            rows.push(
                text(day(&it.sports_day))
                    .key(format!("day-{}", it.sports_day))
                    .font(LABEL)
                    .color(k.fg)
                    .px(12.0)
                    .py(7.0)
                    .w_full()
                    .fill(k.well),
            );
            last_day = Some(it.sports_day.as_str());
        }
        let line = row()
            .w_full()
            .min_w(0.0)
            .gap(10.0)
            .center_y()
            .px(12.0)
            .py(9.0)
            .child(
                col()
                    .w(64.0)
                    .child(text(format!("{} @ {}", it.away_team.abbreviation, it.home_team.abbreviation)).font(LABEL_LIGHT).color(k.muted))
                    .child(text(it.segment_label.clone()).font(LABEL_LIGHT).color(k.muted)),
            )
            .child(text(it.description.clone()).font(SMALL).color(k.fg).wrap().shrink().w(0.0).grow(1.0).min_w(0.0))
            .child(chevron(k));
        rows.push(opens(line.focus_fill(k.well), format!("player-play-{}", it.id), it.description.clone(), Open::Play(it.id.clone())));
    }
    let mut c = col().key("player-plays").w_full().min_w(0.0).gap(6.0).child(label("Plays", Some(screen.items.len()), k));
    if rows.is_empty() {
        c = c.child(text("No plays yet.").font(SMALL).color(k.muted).padding(12.0));
    } else {
        c = c.child(list("player-plays-list", "Plays", rows, k));
    }
    if p.older_pending {
        c = c.child(text("Loading…").key("older-loading").font(SMALL).color(k.muted).padding(8.0));
    } else if screen.next_before.is_some() {
        c = c.child(row().w_full().center().child(cmd_button("player.older-plays", "EARLIER PLAYS", false, k)));
    }
    c
}
