//! A Player, pushed from their name (players/PlayerScreen.tsx, PlayerProfile.tsx, PlayerStats.tsx):
//! who they are and their Team, who has them in the Viewer's Fantasy leagues, their recent games,
//! their Game now or next, their season, news, the Viewer's Predictions on them, then every Play naming them by Sports Day.

use std::sync::OnceLock;

use rune::tok::TextStyle;
use rune::{Align, El, Tx, col, el, row, text};
use serde_json::Value;

use super::game::{cell, quiet, started};
use super::nav::{self, Page};
use super::{FADE, Frame, TOUCH, timeline};
use crate::api::accounts::Prediction;
use crate::api::players::{
    Form, PlayerDetail, PlayerLine, PlayerOverview, PlayerProfile, PlayerScreen, RecentGame, SeasonStat, SeasonStats,
};
use crate::api::{League, Side, TeamRef, TimelineItem};
use crate::app::entity::PlayerPane;
use crate::app::{Load, State};
use crate::timeline::{day_title, is_live};
use crate::ui::boxscore::cut_columns;
use crate::ui::entity::{clock, day};
use crate::ui::format::*;
use crate::ui::matchup::{injury_color, injury_label, sport_league};
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{charts, images, narrowing};

const TNUM: &str = "\"tnum\"";

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let title = text("Player").font(TITLE).color(f.k.fg);
    let Some((p, screen)) = nav::player(s, id).and_then(|p| Some((p, p.screen.ready()?))) else {
        let body = match nav::player(s, id).map(|p| &p.screen) {
            Some(Load::Failed(why)) => nav::problem("player", why, f.k),
            _ => nav::waiting("player", &[88.0, 180.0, 120.0, 56.0], f.k),
        };
        return nav::screen("player", title, None, col().child(body), f, |e| e);
    };
    let who = &screen.player;
    // Their Team's color, on the page and its cards.
    let k = nav::tinted(who.team.as_ref(), f.k);
    let mut body = col().gap(20.0);
    if p.rereading || s.phone.refreshing {
        body = body.child(timeline::reading_again(k));
    }
    // Whose they are is the first thing asked of a Fantasy Player.
    body = body.child(header(s, who, k)).children(fantasy(s, screen, k));
    body = match &p.detail {
        Load::Ready(d) => detail(s, d, who, f, k, body),
        Load::Failed(why) => body.child(nav::problem("player’s season", why, k)),
        _ => body.child(nav::waiting("their season", &[180.0, 120.0], k)),
    };
    body = body.children(predictions(&screen.predictions, f, k)).child(plays(s, p, screen, f));
    nav::screen("player", title, None, body, f, |e| e.on_scroll_offset(timeline::on_pull))
}

/// Follow, as a key (follows/FollowButton.tsx): pressed in while following. Never lit.
pub fn follow_key(s: &State, kind: &'static str, id: &str, name: &str, league: League, k: Sig) -> El {
    let on = s.is_following(kind, id);
    let mut cap = key_cap(row().h(36.0).px(12.0).gap(6.0).center().radius(18.0), on, k);
    if on {
        cap = cap.child(led_ink(k));
    }
    let said = if on { "Following" } else { "Follow" };
    let (id, called) = (id.to_string(), name.to_string());
    row()
        .key("follow")
        .role("button")
        .label(format!("{} {name}", if on { "Unfollow" } else { "Follow" }))
        .checked(on)
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .child(cap.child(text(said.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg)))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.haptic(rune::Haptic::Selection);
            s.toggle_follow(kind, id.clone(), called.clone(), league);
        })
}

fn header(s: &State, who: &PlayerProfile, k: Sig) -> El {
    let small = |t: String| text(t).font(TEXT_SM).color(k.muted);
    let mut facts = row().w_full().min_w(0.0).gap(6.0).center_y().flex_wrap().child(images::league_logo(who.league, 16.0));
    facts = match &who.team {
        Some(t) => {
            let name = t.name.clone().unwrap_or_else(|| t.abbreviation.clone());
            let id = t.id.clone();
            facts.child(
                row()
                    .key("player-team")
                    .role("button")
                    .label(format!("{name} team"))
                    .focusable(true)
                    .min_h(TOUCH)
                    .my(-10.0)
                    .min_w(0.0)
                    .max_w_full()
                    .gap(6.0)
                    .center_y()
                    .child(images::team_logo(t, 16.0))
                    .child(wrapping(name).font(TextStyle::new(14.0, 500.0).lh(19.0)).color(k.fg.alpha(0.8)))
                    .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Team(id.clone()), tx)),
            )
        }
        None => facts.child(small(who.league.label().to_string())),
    };
    if let Some(p) = &who.position {
        facts = facts.child(small(format!("· {p}")));
    }
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(wrapping(who.name.clone()).key("player-name").role("heading").font(NAME_LG).color(k.fg))
        .child(facts)
        .child(row().child(follow_key(s, "player", &who.id, &who.name, who.league, k)));
    row()
        .key("player-head")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .center_y()
        .child(images::player_avatar(&who.name, who.headshot_url.as_deref(), who.team.as_ref(), 88.0, k))
        .child(words)
}

/// A Player's or Team's name over their screen (`text-xl leading-tight font-bold`).
pub const NAME_LG: TextStyle = TextStyle::new(20.0, 700.0).lh(25.0).tracking(-0.5);

/// A section: its head, then what's in it.
pub fn titled(title: impl Into<String>, aside: Option<El>, body: El, k: Sig) -> El {
    col().w_full().min_w(0.0).gap(6.0).child(section_label(title, None, aside, k)).child(body)
}

/// A hairline under every row but the last.
pub fn ruled(e: El, last: bool, k: Sig) -> El {
    e.border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], k.border)
}

// ---------------------------------------------------------------- What their Source has

fn detail(s: &State, d: &PlayerDetail, who: &PlayerProfile, f: Frame, k: Sig, mut body: El) -> El {
    let o = d.overview.as_ref();
    if let Some(o) = o.filter(|o| !o.recent.is_empty()) {
        body = body.child(recent(o, f, k));
    }
    body = body.children(game_now(s, d, f, k));
    let Some(o) = o else {
        return if d.game.is_some() { body } else { body.child(quiet("no-season", "No season stats available.", k)) };
    };
    if let Some(n) = &o.note {
        let mut c = well(col(), k).w_full().min_w(0.0).gap(4.0).px(12.0).py(10.0).radius(18.0);
        c = c.child(wrapping(n.headline.clone()).font(TEXT_SM_SEMI).color(k.fg));
        c = c.children(n.story.as_ref().map(|t| wrapping(t.clone()).font(TextStyle::new(13.0, 400.0).lh(18.0)).color(k.muted)));
        body = body.child(titled("Latest", None, c, k).key("player-latest"));
    }
    if let Some(season) = &o.season {
        body = body.child(season_stats(season, who, f, k));
    }
    body.children(news(o, k))
}

/// A stat as the form prints it: a rate as ".912", a count whole, an average to one place.
fn form_value(label: &str, v: f64) -> String {
    match () {
        _ if label.contains('%') => {
            let t = format!("{v:.3}");
            t.strip_prefix('0').map(str::to_string).unwrap_or(t)
        }
        _ => num(v),
    }
}

/// A game's line in stats, without the headline one (it has its own column).
fn game_stats<'a>(g: &'a RecentGame, form: Option<&Form>) -> Vec<&'a str> {
    let label = form.map(|f| format!(" {}", if f.label.ends_with("yds") { "YDS" } else { &f.label }));
    g.line.split(" · ").filter(|t| !t.is_empty() && label.as_ref().is_none_or(|l| !t.ends_with(l.as_str()))).collect()
}

/// "9/28", from an instant or a plain date.
fn short_date(s: &str) -> String {
    parse_instant(s)
        .map(|t| t.with_timezone(&chrono::Local).date_naive())
        .or_else(|| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .map(|d| d.format("%-m/%-d").to_string())
        .unwrap_or_default()
}

/// Recent games: the headline stat as bars, then each game (basketball's stats a column each).
fn recent(o: &PlayerOverview, f: Frame, k: Sig) -> El {
    const HEAD: f32 = 30.0;
    const ROW: f32 = 50.0;
    let form = o.form.as_ref();
    let room = f.width - 34.0;
    let last = o.recent.len() - 1;
    let figure = TextStyle::new(13.0, 400.0).features(TNUM);
    let head = |t: &str| text(t.to_uppercase()).font(LABEL_3XS).color(k.muted);
    let lines: Vec<Vec<&str>> = o.recent.iter().map(|g| game_stats(g, form)).collect();
    let who = |g: &RecentGame, last: bool, w: f32| {
        let when = row()
            .gap(5.0)
            .center_y()
            .child(text(short_date(&g.date)).font(LABEL_3XS).color(k.muted))
            .child(text(format!("{} {}", if g.home { "vs" } else { "@" }, g.opponent)).font(TextStyle::new(13.0, 500.0)).color(k.fg));
        let score = row()
            .gap(4.0)
            .child(text(g.result.clone().unwrap_or_default()).font(TextStyle::new(11.0, 700.0)).color(k.fg))
            .child(text(g.score.clone().unwrap_or_default()).font(TextStyle::new(11.0, 400.0).features(TNUM)).color(k.muted));
        ruled(col(), last, k).w(w).min_h(ROW).pl(10.0).gap(2.0).justify_center().child(when).child(score)
    };
    let headline = |g: &RecentGame| {
        let v = g.value.map_or("–".into(), |v| form_value(form.map_or("", |f| &f.label), v));
        text(v).font(TextStyle::new(16.0, 700.0).features(TNUM)).color(k.fg)
    };
    let names_w = 104.0;
    let table = if form.is_some_and(|f| f.label == "PTS") {
        // A missing shooting line leaves a gap rather than shifting the rest.
        let has = |l: &str| l == "PTS" || lines.iter().flatten().any(|t| t.ends_with(&format!(" {l}")));
        let columns: Vec<&str> = ["MIN", "PTS", "REB", "AST", "BLK", "STL", "FG", "FT"].into_iter().filter(|l| has(l)).collect();
        let mut widths = vec![42.0f32; columns.len()];
        cut_columns(&mut widths, room - names_w - 8.0);
        let w = widths.first().copied().unwrap_or(42.0);
        let mut people = col().w(names_w).child(ruled(row(), false, k).h(HEAD).pl(10.0).center_y().child(head("Game")));
        let mut heads = ruled(row(), false, k).h(HEAD).pr(8.0);
        for c in &columns {
            heads = heads.child(row().w(w).h(HEAD).center().child(head(c)));
        }
        let mut figures = col().child(heads);
        for (i, g) in o.recent.iter().enumerate() {
            people = people.child(who(g, i == last, names_w).h(ROW));
            let mut line = ruled(row(), i == last, k).h(ROW).pr(8.0);
            for c in &columns {
                let v = lines[i].iter().find_map(|t| t.strip_suffix(&format!(" {c}"))).unwrap_or("–");
                line = line.child(row().w(w).center().child(if *c == "PTS" {
                    headline(g)
                } else {
                    text(v.to_string()).font(figure).color(k.fg.alpha(0.9))
                }));
            }
            figures = figures.child(line);
        }
        row()
            .w_full()
            .min_w(0.0)
            .child(people)
            .child(row().key("figures").w(0.0).grow(1.0).min_w(0.0).child(figures).scroll_x().scroll_edge_fade(FADE))
    } else {
        let mut heads = ruled(row(), false, k).w_full().h(HEAD).pl(10.0).pr(12.0).center_y().child(head("Game").w(names_w - 10.0));
        heads = heads
            .children(form.map(|f| row().min_w(48.0).center().child(head(&f.label))))
            .child(el().w(0.0).grow(1.0))
            .child(head("Stats"));
        let mut t = col().w_full().min_w(0.0).child(heads);
        for (i, g) in o.recent.iter().enumerate() {
            let stats = wrapping(lines[i].join(" · ")).font(TextStyle::new(12.0, 400.0).lh(16.0).features(TNUM)).color(k.fg.alpha(0.9));
            t = t.child(
                ruled(row(), i == last, k)
                    .w_full()
                    .min_w(0.0)
                    .pr(12.0)
                    .center_y()
                    .child(who(g, true, names_w))
                    .children(form.map(|_| row().w(48.0).center().child(headline(g))))
                    .child(row().w(0.0).grow(1.0).min_w(0.0).pl(6.0).py(8.0).justify_end().child(stats.align(Align::End))),
            );
        }
        t
    };
    let chart = form.and_then(|fm| charts::player_form(fm, &o.recent, f.width - 54.0, k));
    let card = panel(k).key("recent-games").role("table").label("Recent games").child(table);
    titled("Recent games", None, col().w_full().gap(8.0).children(chart).child(card), k).key("player-recent")
}

/// "Live now", "Today" or "Next game": their Team's Game, a tap opens it, and their line in it.
fn game_now(s: &State, d: &PlayerDetail, f: Frame, k: Sig) -> Option<El> {
    let Some(read) = &d.game else {
        let n = d.overview.as_ref()?.next.as_ref()?;
        let when = [day(&n.date), clock(&n.date).to_uppercase()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let c = panel(k).child(
            row()
                .w_full()
                .min_h(TOUCH)
                .px(14.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(text(format!("{} {}", if n.home { "vs" } else { "@" }, n.opponent)).font(TEXT_SM_SEMI).color(k.fg))
                .child(label(when, k)),
        );
        return Some(titled("Next game", None, c, k).key("player-game"));
    };
    let g = nav::fresh(s, &read.id, Some(read))?;
    let (live, on) = (is_live(g), started(g));
    let title = match () {
        _ if live => "Live now",
        _ if on => "Today",
        _ => "Next game",
    };
    let status = match () {
        _ if live || g.status == "final" || g.status == "postponed" => game_status(g),
        _ => format!("{} · {}", day(&g.starts_at), clock(&g.starts_at)),
    };
    let mut top = row().w_full().min_w(0.0).gap(8.0).center_y();
    if live {
        top = top.child(led_lit(8.0));
    }
    top = top
        .child(label(status.clone(), k).color(if live { k.live } else { k.muted }).truncate().shrink().min_w(0.0))
        .child(el().w(0.0).grow(1.0))
        .child(label("Game →", k));
    let side = |t: &TeamRef, mine: f64, theirs: f64, right: bool| {
        let (logo, name) = (images::team_logo(t, 22.0), text(t.abbreviation.clone()).font(TEXT_SM_SEMI).color(k.fg));
        let r = row().gap(6.0).center_y();
        let r = if right { r.child(name).child(logo) } else { r.child(logo).child(name) };
        // The leader's score is lit only while the Game is live.
        let lit = live && mine > theirs;
        let score = on.then(|| text(num(mine)).font(num_style(44.0)).color(if lit { k.live } else { k.fg }));
        let c = col().w(0.0).grow(1.0).min_w(0.0).gap(4.0).child(r).children(score);
        if right { c.items_end() } else { c.items_start() }
    };
    let (a, h) = (&g.away_team, &g.home_team);
    let said = if on {
        format!("{} {}, {} {}", a.abbreviation, num(g.score.away), h.abbreviation, num(g.score.home))
    } else {
        format!("{} at {}", a.abbreviation, h.abbreviation)
    };
    let id = g.id.clone();
    let open = col()
        .key("player-game-open")
        .role("button")
        .label(format!("{said}, {status}. Open the game"))
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .px(14.0)
        .pt(12.0)
        .pb(12.0)
        .gap(8.0)
        .press_scale(0.98)
        .child(top)
        .child(row().w_full().gap(12.0).child(side(a, g.score.away, g.score.home, false)).child(side(h, g.score.home, g.score.away, true)))
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx));
    let mut c = panel(k).child(open);
    for l in &d.line {
        c = c.child(line_table(l, f, k));
    }
    if on && d.line.is_empty() {
        let none = wrapping("Not in the box score yet.").font(TEXT_XS).color(k.muted).px(14.0).py(10.0);
        c = c.child(none.w_full().border_sides([1.0, 0.0, 0.0, 0.0], k.border));
    }
    Some(titled(title, None, c, k).key("player-game"))
}

/// One of their box-score rows: its columns over their figures, scrolling when they don't fit.
fn line_table(l: &PlayerLine, f: Frame, k: Sig) -> El {
    let shown = |v: Option<&Value>| cell(v);
    let mut widths: Vec<f32> = l
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| (c.chars().count().max(shown(l.values.get(i)).chars().count()) as f32 * 7.8 + 12.0).max(34.0))
        .collect();
    cut_columns(&mut widths, f.width - 34.0 - 8.0);
    let (mut heads, mut vals) = (row(), row());
    for (i, (c, w)) in l.columns.iter().zip(&widths).enumerate() {
        heads = heads.child(row().w(*w).center().pb(4.0).child(text(c.to_uppercase()).font(LABEL_3XS).color(k.muted)));
        let v = text(shown(l.values.get(i))).font(TextStyle::new(13.0, 600.0).features(TNUM)).color(k.fg);
        vals = vals.child(row().w(*w).center().pt(5.0).child(v));
    }
    let figures = col().px(8.0).child(ruled(heads, false, k)).child(vals);
    let said: Vec<String> = l.columns.iter().enumerate().map(|(i, c)| format!("{c} {}", shown(l.values.get(i)))).collect();
    col()
        .role("group")
        .label(format!("{}: {}", l.title, said.join(", ")))
        .w_full()
        .min_w(0.0)
        .py(10.0)
        .gap(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
        .child(label(l.title.clone(), k).px(14.0))
        .child(row().key("figures").w_full().min_w(0.0).child(figures).scroll_x().scroll_edge_fade(FADE))
}

fn news(o: &PlayerOverview, k: Sig) -> Option<El> {
    if o.news.is_empty() {
        return None;
    }
    let mut card = panel(k).role("list").label("News");
    for (i, n) in o.news.iter().enumerate() {
        let mut r = ruled(col(), i + 1 == o.news.len(), k).w_full().min_w(0.0).min_h(TOUCH).justify_center().gap(2.0).px(14.0).py(10.0);
        r = r.child(wrapping(n.headline.clone()).font(TextStyle::new(14.0, 500.0).lh(19.0)).color(k.fg));
        r = r.children(n.published.as_deref().map(|p| text(day(p)).font(LABEL_3XS).color(k.muted)));
        card = card.child(match n.url.clone() {
            Some(url) => r.key(format!("news-{i}")).role("link").label(n.headline.clone()).focusable(true).press_fill(k.well).on_press(
                move |_: &mut State, tx: &mut Tx| {
                    if let Err(e) = tx.open_url(&url) {
                        crate::log::warn("news", format!("couldn't open a link: {e:?}"));
                    }
                },
            ),
            None => r.role("listitem"),
        });
    }
    Some(titled("News", None, card, k).key("player-news"))
}

// ---------------------------------------------------------------- The season

/// NBA starters' and reserves' thirds for each stat, by position (lib/players/nbaBenchmarks.json).
fn benchmarks() -> &'static Value {
    static ALL: OnceLock<Value> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("../../../src/lib/players/nbaBenchmarks.json")).expect("the web's benchmarks"))
}

/// Whom an NBA Player is measured against (stats.ts `nbaGroup`).
fn nba_group(position: Option<&str>) -> Option<&'static str> {
    match position?.to_uppercase().split(['-', '/']).next()? {
        "G" | "PG" | "SG" | "GUARD" => Some("guards"),
        "F" | "SF" | "PF" | "FORWARD" => Some("forwards"),
        "C" | "CENTER" => Some("centers"),
        _ => None,
    }
}

/// The position's median, and whether this is among its best third (1), worst (−1) or neither
/// (stats.ts `compareStat`).
fn compare(group: Option<&str>, st: &SeasonStat) -> Option<(f64, i8)> {
    let range = benchmarks().get(group?)?.get("ranges")?.get(&st.label)?;
    let at = |i: usize| range.get(i).and_then(Value::as_f64);
    let v: f64 = st.value.trim_end_matches('%').parse().ok()?;
    // ESPN also reports 0% when there were no attempts.
    if st.label.ends_with('%') && v == 0.0 {
        return None;
    }
    let grade = if v > at(2)? {
        1
    } else if v < at(0)? {
        -1
    } else {
        0
    };
    Some((at(1)?, if matches!(st.label.as_str(), "PF" | "TO") { -grade } else { grade }))
}

const NBA_ORDER: [&str; 10] = ["PTS", "REB", "AST", "STL", "BLK", "FG%", "3P%", "FT%", "PF", "TO"];

fn season_stats(season: &SeasonStats, who: &PlayerProfile, f: Frame, k: Sig) -> El {
    let group = nba_group(who.position.as_deref()).filter(|_| who.league == League::Nba);
    let (usage, mut metrics): (Vec<&SeasonStat>, Vec<&SeasonStat>) =
        season.stats.iter().partition(|st| group.is_some() && matches!(st.label.as_str(), "GP" | "MIN"));
    let standard = group.is_some() && metrics.len() == NBA_ORDER.len() && NBA_ORDER.iter().all(|l| metrics.iter().any(|m| m.label == *l));
    if standard {
        metrics.sort_by_key(|m| NBA_ORDER.iter().position(|l| *l == m.label));
    }
    // The web's five or four across, fewer when large text leaves them no room.
    let room = f.width - 34.0;
    let across = if standard { 5 } else { 4 };
    let across = if room / across as f32 >= 60.0 || (!standard && room / 4.0 >= 52.0) { across } else { across / 2 + 1 };
    let mut all = col().w_full().min_w(0.0).gap(8.0);
    if let Some(g) = group {
        all = all.child(against(g, k));
    }
    // Consecutive stats of a group (Passing, then Rushing) share a grid.
    for run in metrics.chunk_by(|a, b| a.group == b.group) {
        let mut grid = panel(k).role("list");
        let rows = run.len().div_ceil(across);
        for (i, line) in run.chunks(across).enumerate() {
            let mut r = ruled(row(), i + 1 == rows, k).w_full();
            for c in 0..across {
                let e = col().w(0.0).grow(1.0).min_w(0.0).px(3.0).py(9.0).gap(2.0).items_center();
                let e = e.border_sides([0.0, if c + 1 == across { 0.0 } else { 1.0 }, 0.0, 0.0], k.border);
                r = r.child(line.get(c).map_or(el().w(0.0).grow(1.0), |st| stat(e, st, group, k)));
            }
            grid = grid.child(r);
        }
        let name = run[0].group.as_ref().map(|n| label(n.clone(), k).mb(4.0));
        all = all.child(col().w_full().children(name).child(grid));
    }
    let title = if group.is_some() { "Season stats" } else { season.title.as_str() };
    let used: Vec<String> = usage.iter().map(|u| format!("{} {}", u.value, u.label)).collect();
    titled(title, (!used.is_empty()).then(|| label(used.join(" · "), k)), all, k).key("player-season")
}

fn stat(e: El, st: &SeasonStat, group: Option<&str>, k: Sig) -> El {
    let tiny = |w: f32| TextStyle::new(11.0, w).lh(15.0).features(TNUM);
    let e = e
        .role("listitem")
        .child(text(st.label.to_uppercase()).font(LABEL_3XS).color(k.muted))
        .child(text(st.value.clone()).font(TextStyle::new(16.0, 600.0).lh(21.0).features(TNUM)).color(k.fg));
    let Some((median, grade)) = compare(group, st) else { return e.label(format!("{} {}", st.label, st.value)) };
    let (word, ink) = match grade {
        1 => ("Strong", Some(k.gain)),
        -1 => ("Weak", Some(k.negative)),
        _ => ("Typical", None),
    };
    let mut tag = text(word).font(tiny(600.0)).color(ink.unwrap_or(k.muted)).px(4.0).radius(8.0);
    if let Some(c) = ink {
        tag = tag.fill(c.alpha(0.15));
    }
    e.label(format!("{} {}, {word}, median {median:.1}", st.label, st.value))
        .child(text(format!("vs {median:.1}")).font(tiny(400.0)).color(k.muted))
        .child(tag)
}

/// Whom the medians and grades under it are of.
fn against(group: &str, k: Sig) -> El {
    label(format!("vs. {} NBA {group}", benchmarks()["season"].as_str().unwrap_or_default()), k)
}

// ---------------------------------------------------------------- The Viewer's stake in them

/// Who has them in the Viewer's leagues: the Matchups they're in this week, every other league
/// where a team has them, then where they can be picked up.
fn fantasy(s: &State, screen: &PlayerScreen, k: Sig) -> Option<El> {
    let free = super::moves::found(s, &screen.player.id, k);
    // A Matchup's row already says whose they are there.
    let others: Vec<_> = screen.rosters.teams.iter().filter(|r| !screen.fantasy.iter().any(|e| e.league.id == r.league.id)).collect();
    let unread = &screen.rosters.unread;
    let count = screen.fantasy.len() + others.len() + free.len() + usize::from(!unread.is_empty());
    if count == 0 {
        return None;
    }
    let mut card = panel(k).role("list").label("Fantasy");
    for (i, e) in screen.fantasy.iter().enumerate() {
        let (mine, p) = (e.side == "mine", &e.player);
        let mut name = row().gap(6.0).center_y().min_w(0.0);
        if mine {
            name = name.child(if p.starter { led_ink(k) } else { led_off(k) });
        }
        // Orange is the Viewer's own: their starter.
        let team =
            if mine { format!("Yours · {}", e.league.team_name.as_ref().unwrap_or(&e.team)) } else { format!("Rostered · {}", e.team) };
        name = name.child(wrapping(team).font(TEXT_SM_SEMI).color(if mine && p.starter { k.live } else { k.fg }));
        let slot = if p.starter { p.slot.as_str() } else { "Bench" };
        let mut under = format!("{} · {}{slot}", e.league.name, if mine { "" } else { "Facing you · " });
        let mut spans = vec![];
        if let Some(inj) = &p.injury {
            let at = under.len();
            under.push_str(&format!(" · {}", injury_label(inj)));
            spans.push(rune::Span { color: Some(injury_color(inj, k)), ..rune::Span::new(at, under.len()).weight(600.0) });
        }
        let mut points = col().items_end().gap(1.0);
        points = points.child(text(p.points.map_or("—".into(), |v| format!("{v:.1}"))).font(num_style(22.0)).color(k.fg));
        points = points.children(p.projected.map(|v| text(format!("proj {v:.1}")).font(TextStyle::new(11.0, 400.0)).color(k.muted)));
        let drop = mine.then(|| super::moves::player_key(s, &e.league.id, p.espn_id, k)).flatten();
        card = card.child(
            ruled(row(), i + 1 == count, k)
                .role("listitem")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .px(14.0)
                .py(10.0)
                .children(sport_league(&e.league.sport).map(|l| images::league_logo(l, 20.0)))
                .child(
                    col().w(0.0).grow(1.0).min_w(0.0).gap(1.0).child(name).child(wrapping(under).font(TEXT_XS).color(k.muted).spans(spans)),
                )
                .child(points)
                .children(drop),
        );
    }
    let mut done = screen.fantasy.len();
    let mut last = || {
        done += 1;
        done == count
    };
    for r in others {
        let whose = format!("{} · {}", if r.mine { "Yours" } else { "Rostered" }, r.team);
        card = card.child(
            ruled(row(), last(), k)
                .key(format!("rostered-in-{}", r.league.id))
                .role("listitem")
                .label(format!("{}, {}", whose.replace(" · ", ", "), r.league.name))
                .w_full()
                .min_w(0.0)
                .min_h(TOUCH)
                .gap(12.0)
                .center_y()
                .px(14.0)
                .py(10.0)
                .children(sport_league(&r.league.sport).map(|l| images::league_logo(l, 20.0)))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(wrapping(whose).font(TEXT_SM_SEMI).color(k.fg))
                        .child(wrapping(r.league.name.clone()).font(TEXT_XS).color(k.muted)),
                ),
        );
    }
    for e in free {
        card = card.child(ruled(e, last(), k));
    }
    if !unread.is_empty() {
        let said = format!("Couldn’t check who has them in {}.", unread.join(", "));
        card = card.child(wrapping(said).key("rosters-unread").role("listitem").font(TEXT_XS).color(k.muted).w_full().px(14.0).py(10.0));
    }
    Some(titled("Fantasy", None, card, k).key("player-fantasy"))
}

/// The Viewer's open Predictions with a Leg on this Player or Team, side by side.
pub fn predictions(all: &[Prediction], f: Frame, k: Sig) -> Option<El> {
    let w = match all.len() {
        0 => return None,
        1 => f.width - 32.0,
        _ => (f.width - 64.0).min(280.0),
    };
    let mut rail = row().key("cards").px(16.0).pb(10.0).mb(-10.0).gap(8.0).role("list").label("Your predictions");
    for p in all {
        let id = p.id.clone();
        rail = rail.child(
            narrowing::prediction_card(p, w, k)
                .role("button")
                .focusable(true)
                .press_scale(0.98)
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Prediction(id.clone()), tx)),
        );
    }
    let rail = row().mx(-16.0).child(rail.scroll_x().w(0.0).grow(1.0));
    Some(titled("Your predictions", None, rail, k).key("your-predictions"))
}

// ---------------------------------------------------------------- Their Plays

/// Every Play naming them, newest first, under each Sports Day.
fn plays(s: &State, p: &PlayerPane, screen: &PlayerScreen, f: Frame) -> El {
    let k = f.k;
    let mut c = col().key("player-plays").w_full().min_w(0.0).gap(12.0).child(section_label("Plays", None, None, k));
    if screen.items.is_empty() {
        return c.child(quiet("no-plays", "No plays yet.", k));
    }
    let w = (f.width - 72.0).min(300.0);
    for run in screen.items.chunk_by(|a, b| a.sports_day == b.sports_day) {
        c = c.child(label(day_title(&run[0].sports_day, &s.view.today), k));
        for it in run {
            c = c.child(play(it, w, k));
        }
    }
    if screen.next_before.is_none() {
        return c;
    }
    let more = if p.older_pending {
        row().h(TOUCH).center_y().child(label("Loading…", k))
    } else {
        nav::small_key("older-plays", "Earlier plays", k).on_press(|s: &mut State| {
            s.load_older_plays();
        })
    };
    c.child(row().w_full().center().child(more))
}

fn play(it: &TimelineItem, w: f32, k: Sig) -> El {
    let team = it.side.map(|side| if side == Side::Home { &it.home_team } else { &it.away_team });
    let score =
        |g: &TimelineItem| format!("{} {}–{} {}", g.away_team.abbreviation, num(g.score.away), num(g.score.home), g.home_team.abbreviation);
    let at = score(it);
    let spans = vec![rune::Span { color: Some(k.fg.alpha(0.8)), ..rune::Span::new(0, at.len()) }];
    let line = wrapping(format!("{at} · {}", it.segment_label.to_uppercase())).font(LABEL_3XS).color(k.muted).spans(spans).px(4.0);
    let id = it.id.clone();
    let bubble = timeline::with_mark(timeline::bubble(it, w, k), it, w, false, k)
        .key(format!("play-{}", it.id))
        .role("button")
        .label(timeline::spoken(it))
        .focusable(true)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Play(id.clone()), tx));
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_end()
        .child(timeline::avatar(team, it.league, k))
        .child(col().w(0.0).grow(1.0).min_w(0.0).gap(4.0).items_start().child(line).child(bubble))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(label: &str, value: &str) -> SeasonStat {
        SeasonStat { label: label.into(), value: value.into(), group: None }
    }

    // The web's rules (lib/players/stats.ts).
    #[test]
    fn stats_are_graded_against_their_position() {
        assert_eq!(nba_group(Some("PF/C")), Some("forwards"));
        assert_eq!(nba_group(Some("RB")), None);
        let g = Some("guards");
        assert_eq!(compare(g, &st("PTS", "27.9")), Some((9.4, 1)));
        assert_eq!(compare(g, &st("PTS", "12.8")), Some((9.4, 0)), "a tie at the cutoff is typical");
        assert_eq!(compare(g, &st("TO", "3.1")).map(|c| c.1), Some(-1), "fewer turnovers are better");
        assert_eq!(compare(g, &st("3P%", "0.0")), None, "no attempts");
        assert_eq!(compare(g, &st("AVG", ".279")), None);
        assert_eq!(compare(None, &st("PTS", "27.9")), None);
    }

    #[test]
    fn the_headline_stat_has_its_own_column() {
        let g = RecentGame {
            date: "2026-11-30".into(),
            opponent: "MIA".into(),
            home: true,
            result: None,
            score: None,
            line: "24/35 C/ATT · 312 YDS · 3 TD".into(),
            value: Some(312.0),
        };
        let form = Form { label: "Pass yds".into(), average: None, average_label: String::new() };
        assert_eq!(game_stats(&g, Some(&form)), ["24/35 C/ATT", "3 TD"]);
        assert_eq!(game_stats(&g, None).len(), 3);
        assert_eq!(
            (form_value("SV%", 0.912), form_value("SV%", 1.0), form_value("PTS", 27.94)),
            (".912".into(), "1.000".into(), "27.9".into())
        );
        assert_eq!(short_date("2026-11-30"), "11/30");
    }
}
