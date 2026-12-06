//! The Timeline: the hero (Scope tabs, League row, narrowing, the day and filters, and the
//! board as a row), the feed (the board as a grid, Catch-up, the Plays with their Stakes, and
//! older pages as it scrolls), and a Game or the Catch-up in the pane.
//!
//! Keyboard (native-keyboard-spec.md): every control is a focusable, labelled Tab stop with a
//! keyboard-only ring; each row of controls is one roving focus group (arrows move within it);
//! the Plays are a list (↑ ↓ Home End, Return opens). The Timeline's letter keys are its
//! `COMMANDS` (app/timeline.rs); buttons run commands by id, with a trailing slot for the
//! keymap's keycap hint.

use rune::tok::TextStyle;
use rune::{Color, El, Spring, Transition, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error, page, side_pane};
use crate::api::{GameSummary, ItemKind, ItemStatus, League, Side, Significance, TeamRef, TimelineItem};
use crate::app::timeline::{command, item_key, run};
use crate::app::{Load, State};
use crate::live::Conn;
use crate::stakes::{self, GameStake, StakeIndex};
use crate::timeline::{self as tl, Narrow};

/// The keyboard focus ring (Signal style: 2pt, offset 2pt), on a control of corner `radius`.
fn ring(e: El, radius: f32) -> El {
    e.focus_ring(2.0, 2.0, signal()).focus_ring_radius(radius + 2.0)
}

/// A control that runs the Timeline command `id`: its name as the label, and its keycap hint
/// (`hint-<id>`) from the keymap.
fn command_pill(s: &State, id: &'static str, text_: String, on: bool, k: Sig) -> El {
    let name = command(id).map_or(id, |c| c.name);
    let r = row()
        .key(id.replace('.', "-"))
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .checked(on)
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
        .press_scale(0.97)
        .child(text(text_).font(LABEL).color(if on { k.bg } else { k.fg }))
        .child(super::keys::hint(s, id, k))
        .on_press_tx(move |s: &mut State, tx| {
            run(s, id, tx);
        });
    ring(super::keys::shortcut(r, id), 10.0)
}

/// The connection, in the title bar. In the demo, it starts and stops the ticker.
pub fn conn_pill(s: &State, k: Sig) -> El {
    let (label, color) = match &s.conn {
        Conn::Demo => (if s.ticker.on { "◇ DEMO · TICKING" } else { "◇ DEMO" }.to_string(), k.muted),
        Conn::Connecting => ("◌ CONNECTING".into(), k.muted),
        Conn::Live => ("● LIVE".into(), k.live),
        Conn::Reconnecting(n) => (format!("◌ RECONNECTING · {n}"), k.notable),
        Conn::Offline(_) => ("○ OFFLINE".into(), k.muted),
    };
    let mut p =
        text(label).key("conn").role("status").font(LABEL).color(color).px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border);
    if s.is_demo() {
        p = p.on_press(|s: &mut State| s.ticker.on = !s.ticker.on);
    }
    p
}

pub fn list(s: &State, ui: Ui) -> El {
    // A trackpad swipe across the Timeline steps through the Scopes.
    super::list_column_paged("timeline-col", Some(header(s, ui.k)), feed(s, ui.k)).on_button(|s: &mut State, b, _| s.swipe(b))
}

pub fn pane(s: &State, ui: Ui) -> Option<El> {
    // Closing gives focus back to what opened it (a Play, a tile, the Catch-up card).
    let back = |e: El, opener: Option<&String>| match opener {
        Some(o) => e.focus_return(o.clone()),
        None => e,
    };
    if let Some(d) = &s.detail {
        return Some(back(game_pane(s, d, ui.k), s.view.opener.as_ref()));
    }
    s.view.catchup_open.then(|| catch_up_pane(s, ui.k).focus_return("catchup-open"))
}

/// The Games on the board for what the Timeline shows: the Scope's, or the narrowing's.
fn board_games<'a>(s: &'a State, ix: &StakeIndex) -> Vec<&'a GameSummary> {
    let row: Vec<League> = s.scopes.as_ref().map(|sc| sc.leagues.iter().map(|l| l.league).collect()).unwrap_or_default();
    let cover = s.cover();
    let games: Vec<&GameSummary> =
        s.tl.games
            .values()
            .filter(|g| match &cover {
                Some(c) => c.covers_game(g, &s.tl.items),
                None => tl::in_scope(g, &s.scope, &row, &s.account.follows, &s.tl.items, &ix.prediction_games),
            })
            .collect();
    let mut by_start = games;
    by_start.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    stakes::board_order(&by_start, |g| !stakes::game_stakes(g, ix, &s.account.follows).is_empty())
}

/// The Scope's name, as the hero says it.
fn scope_label(s: &State) -> String {
    s.scopes
        .as_ref()
        .and_then(|sc| {
            sc.tabs
                .iter()
                .map(|t| (&t.scope, &t.label))
                .chain(sc.leagues.iter().map(|l| (&l.scope, &l.label)))
                .find(|(sc, _)| **sc == s.scope)
        })
        .map(|(_, l)| l.to_uppercase())
        .unwrap_or_else(|| s.scope.to_uppercase())
}

/// The pinned top: stats, then the hero with the tabs, the rows under them, the controls and
/// (as a row) the board.
fn header(s: &State, k: Sig) -> El {
    let source = if s.is_demo() { "DEMO DATA".to_string() } else { s.viewer.clone().unwrap_or_else(|| "…".into()) };
    let mut stats = format!("{source} · {} · {} ITEMS", s.tl.sports_day, s.tl.items.len());
    if s.frames > 0 {
        stats.push_str(&format!(" · {} LIVE UPDATES", s.frames));
    }
    if let Some(n) = s.note {
        stats.push_str(" · ");
        stats.push_str(n);
    }
    let sub = text(stats).key("stats").font(LABEL_LIGHT).color(k.muted).px(20.0).pb(6.0).truncate().w_full();

    let ix = s.stakes();
    let games = board_games(s, &ix);
    let live = games.iter().filter(|g| stakes::is_live(g)).count();
    let day =
        if s.view.is_today() { String::new() } else { format!(" · {}", tl::day_title(s.view.sports_day(), &s.view.today).to_uppercase()) };
    let mut hero = col()
        .key("hero")
        .mx(20.0)
        .padding(16.0)
        .gap(12.0)
        .radius(18.0)
        .min_w(0.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(
            row().gap(8.0).center_y().child(led(live > 0)).child(
                text(format!("{}{day} · {live} LIVE · {} GAMES", scope_label(s), games.len()))
                    .key("hero-title")
                    .font(LABEL)
                    .color(k.muted)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            ),
        );
    if s.view.board_row {
        hero = hero.child(scoreboard(s, &games, &ix, false, k));
    }
    hero = hero.child(scope_rows(s, k));
    if let Some(n) = narrow_row(s, k) {
        hero = hero.child(n);
    }
    hero = hero.child(controls(s, &ix, k));
    if s.view.day_picker {
        hero = hero.child(day_strip(s, k));
    }
    let mut c = col().w_full().min_w(0.0).gap(2.0).child(sub).child(hero);
    if let Some(e) = &s.error {
        c = c.child(
            wrapping(e.clone())
                .key("error")
                .role("alert")
                .font(SMALL)
                .color(k.live)
                .mx(20.0)
                .mt(8.0)
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(k.well),
        );
    }
    c
}

/// The tabs as the server orders them, and under All (or a League) the League row. Each is a
/// tab bar: one Tab stop, ← → move and switch.
fn scope_rows(s: &State, k: Sig) -> El {
    let league = s.scope_league();
    let mut chips = row().key("scope-row").gap(6.0).role("tablist").label("Timeline").focus_group();
    let mut row_ = row().key("league-row").gap(6.0).role("tablist").label("Leagues").focus_group();
    let has_tabs = s.scopes.as_ref().is_some_and(|sc| sc.tabs.len() > 1);
    if let Some(scopes) = &s.scopes {
        // One tab (an older server's All): it leads the League row instead of a row of its own.
        let lone = scopes.tabs.len() == 1;
        for t in &scopes.tabs {
            let on = s.scope == t.scope || (t.scope == "all" && league.is_some() && !lone);
            let c = chip(&t.scope, &t.label.to_uppercase(), None, if lone { s.scope == t.scope } else { on }, k);
            if lone { row_ = row_.child(c) } else { chips = chips.child(c) }
        }
        if s.scope == "all" || league.is_some() {
            for l in &scopes.leagues {
                row_ = row_.child(chip(&l.scope, &l.label.to_uppercase(), Some(l.league), s.scope == l.scope, k));
            }
        }
    }
    col().gap(8.0).min_w(0.0).child(if has_tabs { chips.scroll_x() } else { el() }).child(row_.scroll_x())
}

/// A Scope chip: a tab, or a League with its colour.
fn chip(scope: &str, label: &str, league: Option<League>, on: bool, k: Sig) -> El {
    let key = scope.replace(':', "-");
    let mut r = row()
        .key(format!("chip-{key}"))
        .role("tab")
        .label(label.to_string())
        .checked(on)
        .focusable(true)
        .focus_selected(on)
        .h(32.0)
        .px(11.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
        .motion(Spring::new(0.25, 0.1));
    if let Some(l) = league {
        r = r.child(el().size(10.0, 10.0).radius(2.0).fill(league_color(l)));
    }
    let scope = scope.to_string();
    ring(
        r.child(text(label.to_string()).font(LABEL).color(if on { k.bg } else { k.fg }))
            .on_press(move |s: &mut State| s.select_scope(&scope)),
        10.0,
    )
}

/// Under Predictions, the open Predictions; under Fantasy, the Matchups: narrowing to one.
fn narrow_row(s: &State, k: Sig) -> Option<El> {
    let options: Vec<(Narrow, String)> = match s.scope.as_str() {
        "predictions" => s
            .preds
            .ready()?
            .0
            .predictions
            .iter()
            .filter(|p| p.status == "open")
            .map(|p| (Narrow::Prediction(p.id.clone()), p.title.clone()))
            .collect(),
        "fantasy" => s
            .fantasy
            .ready()?
            .leagues
            .iter()
            .filter(|l| l.enabled && l.matchup.is_some())
            .map(|l| {
                let vs = l.matchup.as_ref().and_then(|m| m.opponent.as_ref()).map(|o| format!(" vs {}", o.name)).unwrap_or_default();
                (Narrow::Matchup(l.id.clone()), format!("{}{vs}", l.name))
            })
            .collect(),
        _ => return None,
    };
    if options.len() < 2 && s.view.narrow.is_none() {
        return None; // one Prediction or Matchup is the whole Scope already
    }
    let label = if s.scope == "predictions" { "Narrow to a Prediction" } else { "Narrow to a Matchup" };
    let mut r = row().key("narrow-row").gap(6.0).role("toolbar").label(label).focus_group();
    for (n, title) in options {
        let on = s.view.narrow.as_ref() == Some(&n);
        let key = match &n {
            Narrow::Prediction(id) | Narrow::Matchup(id) => format!("narrow-{id}"),
        };
        let short: String =
            if title.chars().count() > 34 { format!("{}…", title.chars().take(33).collect::<String>()) } else { title.clone() };
        let c = row()
            .key(key)
            .role("button")
            .label(title)
            .checked(on)
            .focusable(true)
            .focus_selected(on)
            .h(28.0)
            .px(10.0)
            .center_y()
            .radius(9.0)
            .fill(if on { k.fg } else { k.well })
            .child(text(short).font(LABEL_LIGHT).color(if on { k.bg } else { k.fg }))
            .on_press(move |s: &mut State| s.narrow(Some(n.clone())));
        r = r.child(ring(c, 9.0));
    }
    Some(r.scroll_x())
}

/// The day, Highlights, "Affects me" and the board's layout: one toolbar.
fn controls(s: &State, ix: &StakeIndex, k: Sig) -> El {
    let day = if s.view.today.is_empty() { String::new() } else { tl::day_title(s.view.sports_day(), &s.view.today).to_uppercase() };
    let mut r = row().key("timeline-controls").gap(6.0).center_y().role("toolbar").label("Timeline controls").focus_group().flex_wrap();
    if !day.is_empty() {
        r = r.child(command_pill(
            s,
            "timeline.sports-day",
            format!("◷ {day} {}", if s.view.day_picker { "▴" } else { "▾" }),
            s.view.day_picker,
            k,
        ));
    }
    r = r.child(command_pill(s, "timeline.highlights", "✦ HIGHLIGHTS".into(), s.view.highlights, k));
    if ix.any() {
        r = r.child(command_pill(s, "timeline.affects-me", "AFFECTS ME".into(), s.view.mine, k));
    }
    r.child(el().grow(1.0)).child(command_pill(
        s,
        "timeline.board-layout",
        if s.view.board_row { "☰ ROW".into() } else { "▦ GRID".into() },
        false,
        k,
    ))
}

/// The last 30 days as chips ending at Today: a tab bar, so ← → move through the days.
fn day_strip(s: &State, k: Sig) -> El {
    let mut r = row().key("day-strip").gap(6.0).role("tablist").label("Sports Day").focus_group();
    for d in tl::picker_days(&s.view.today) {
        let on = d == s.view.sports_day();
        let label = tl::day_chip(&d, &s.view.today);
        let full = tl::day_title(&d, &s.view.today);
        let pick = d.clone();
        let c = col()
            .key(format!("day-{d}"))
            .role("tab")
            .label(full)
            .checked(on)
            .focusable(true)
            .focus_selected(on)
            .w(56.0)
            .h(36.0)
            .center()
            .radius(10.0)
            .fill(if on { k.fg } else { k.well })
            .child(text(label.to_uppercase()).font(LABEL).color(if on { k.bg } else { k.fg }))
            .on_press_tx(move |s: &mut State, tx| {
                s.select_day(Some(pick.clone()));
                // A click picks and closes; arrows (the keyboard) keep the picker open.
                if !tx.focus_visible() {
                    s.view.day_picker = false;
                }
            });
        r = r.child(ring(c, 10.0));
    }
    r.scroll_x()
}

/// What a tile's marks say: ☆ followed, ◆ a Prediction, ★ a Starter.
fn marks(st: &[GameStake]) -> String {
    st.iter()
        .map(|g| match g {
            GameStake::Following => "☆",
            GameStake::Prediction => "◆",
            GameStake::Fantasy => "★",
        })
        .collect()
}

/// The board: tiles in a row (in the hero) or a grid (atop the feed). One Tab stop; arrows
/// move between tiles; Return opens the Game.
fn scoreboard(s: &State, games: &[&GameSummary], ix: &StakeIndex, grid: bool, k: Sig) -> El {
    let mut strip = row().key(if grid { "board-grid" } else { "tiles" }).gap(8.0).role("toolbar").label("Games").focus_group();
    if grid {
        strip = strip.flex_wrap().w_full();
    }
    if games.is_empty() {
        let none =
            if s.tl.games.is_empty() { "No Games on this Sports Day." } else { "None of this Sports Day's Games are in this Scope." };
        strip = strip.child(text(none).font(SMALL).color(k.muted));
    }
    for g in games {
        let id = g.id.clone();
        let sel = s.selected.as_deref() == Some(&g.id);
        let line = |team: &TeamRef, sc: f64, lead: bool| {
            row()
                .gap(6.0)
                .center_y()
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(team)))
                .child(text(team.abbreviation.clone()).font(LABEL).color(if lead { k.fg } else { k.muted }).w(34.0))
                .child(text(num(sc)).font(NUM_SM).color(if lead { k.fg } else { k.muted }))
        };
        let st = stakes::game_stakes(g, ix, &s.account.follows);
        let key = format!("tile-{}", g.id);
        let opener = key.clone();
        let mut label = format!("{} at {}, {}", g.away_team.abbreviation, g.home_team.abbreviation, game_status(g));
        if !st.is_empty() {
            label.push_str(&format!(", {}", st.iter().map(|x| format!("{x:?}").to_lowercase()).collect::<Vec<_>>().join(", ")));
        }
        let tile = col()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .checked(sel)
            .focus_selected(sel)
            .w(if grid { 132.0 } else { 112.0 })
            .padding(10.0)
            .gap(4.0)
            .radius(12.0)
            .fill(k.well)
            .border(if sel { 1.5 } else { 0.0 }, k.fg)
            .child(
                row()
                    .gap(4.0)
                    .child(
                        text(format!("{} · {}", g.league.label(), game_status(g)))
                            .font(LABEL_LIGHT)
                            .color(if g.status == "live" { k.live } else { k.muted })
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(text(marks(&st)).font(LABEL).color(k.live)),
            )
            .child(line(&g.away_team, g.score.away, g.score.away >= g.score.home))
            .child(line(&g.home_team, g.score.home, g.score.home >= g.score.away))
            .on_press(move |s: &mut State| {
                s.select(Some(id.clone()));
                s.view.opener = Some(opener.clone());
            });
        strip = strip.child(ring(tile, 12.0));
    }
    if grid { strip } else { strip.scroll_x() }
}

/// "Only this Game / Prediction / Matchup": over the feed while it's narrowed, with the way back.
fn narrowed_strip(s: &State, k: Sig) -> Option<El> {
    let label = if let Some(id) = &s.selected {
        s.tl.games
            .get(id)
            .map(|g| format!("ONLY {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation))
            .unwrap_or_else(|| "ONLY THIS GAME".into())
    } else {
        match s.view.narrow.as_ref()? {
            Narrow::Prediction(id) => {
                let t = s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| &p.id == id)).map(|p| p.title.clone());
                format!("ONLY {}", t.unwrap_or_else(|| "THIS PREDICTION".into()).to_uppercase())
            }
            Narrow::Matchup(id) => {
                let t = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| &l.id == id)).map(|l| l.name.clone());
                format!("ONLY {}", t.unwrap_or_else(|| "THIS MATCHUP".into()).to_uppercase())
            }
        }
    };
    let show_all = text("SHOW ALL ×")
        .key("show-all")
        .role("button")
        .label("Show all")
        .focusable(true)
        .font(LABEL)
        .color(k.muted)
        .px(6.0)
        .py(4.0)
        .radius(6.0)
        .on_press(|s: &mut State| {
            if s.selected.is_some() {
                s.select(None);
            } else {
                s.narrow(None);
            }
        });
    Some(
        row()
            .key("narrow-strip")
            .w_full()
            .justify_between()
            .center_y()
            .px(12.0)
            .py(8.0)
            .radius(10.0)
            .fill(k.well)
            .child(text(label).font(LABEL).color(k.fg).truncate().shrink().min_w(0.0))
            .child(ring(show_all, 6.0)),
    )
}

/// The Catch-up card: what happened while the Viewer was away, opening the full list.
fn catch_up_card(s: &State, k: Sig) -> Option<El> {
    let c = s.catch_up()?;
    let line = c.line();
    let open = row()
        .key("catchup-open")
        .role("button")
        .label(format!("Catch up: {line}"))
        .focusable(true)
        .gap(10.0)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(led(true))
        .child(
            col().gap(2.0).shrink().min_w(0.0).child(text("CATCH UP").font(LABEL).color(k.live)).child(
                wrapping(format!("{line} in {} Game{} since you looked", c.game_count, if c.game_count == 1 { "" } else { "s" }))
                    .font(SMALL)
                    .color(k.fg),
            ),
        )
        .child(super::keys::hint(s, "timeline.catch-up", k))
        .on_press_tx(|s: &mut State, tx| {
            run(s, "timeline.catch-up", tx);
        });
    let dismiss = text("×")
        .key("catchup-dismiss")
        .role("button")
        .label("Dismiss Catch-up")
        .focusable(true)
        .font(BODY_BOLD)
        .color(k.muted)
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .on_press_tx(|s: &mut State, tx| {
            run(s, "timeline.dismiss-catch-up", tx);
        });
    Some(
        row()
            .key("catchup-card")
            .w_full()
            .gap(8.0)
            .center_y()
            .px(14.0)
            .py(12.0)
            .radius(16.0)
            .fill(k.surface)
            .border(1.0, k.live.alpha(0.5))
            .child(ring(open, 12.0))
            .child(ring(dismiss, 8.0)),
    )
}

/// The Catch-up in the pane: the Finals, then the key Plays, newest first.
fn catch_up_pane(s: &State, k: Sig) -> El {
    let mut body = col().gap(10.0).w_full().role("list").label("Catch-up").focus_group();
    let Some(c) = s.catch_up() else {
        return side_pane(
            s,
            "catchup-pane",
            "Catch-up".into(),
            None,
            None,
            text("Nothing new since you looked.").font(SMALL).color(k.muted),
            k,
        );
    };
    let entry = |it: &TimelineItem, final_: bool| {
        let id = it.game_id.clone();
        let key = format!("catchup-{}", it.id);
        let opener = key.clone();
        let line = if final_ {
            format!("{} {} – {} {} · FINAL", it.away_team.abbreviation, num(it.score.away), num(it.score.home), it.home_team.abbreviation)
        } else {
            it.summary.clone().unwrap_or_else(|| it.description.clone())
        };
        let head = if final_ {
            it.league.label().to_string()
        } else {
            format!("{} · {}", it.league.label(), it.headline.clone().unwrap_or_default().to_uppercase())
        };
        ring(
            col()
                .key(key)
                .role("listitem")
                .label(line.clone())
                .focusable(true)
                .w_full()
                .gap(4.0)
                .padding(10.0)
                .radius(12.0)
                .fill(k.well)
                .child(text(head).font(LABEL).color(if final_ { k.muted } else { k.live }))
                .child(wrapping(line).font(if final_ { BODY_BOLD } else { BODY }).color(k.fg))
                .on_press(move |s: &mut State| s.open_game(id.clone(), Some(opener.clone()))),
            12.0,
        )
    };
    if !c.finals.is_empty() {
        body = body.child(section(format!("FINALS · {}", c.finals.len()), k));
        for it in &c.finals {
            body = body.child(entry(it, true));
        }
    }
    if !c.key_plays.is_empty() {
        body = body.child(section(format!("KEY PLAYS · {}", c.key_plays.len()), k));
        for it in &c.key_plays {
            body = body.child(entry(it, false));
        }
    }
    let dismiss = command_pill(s, "timeline.dismiss-catch-up", "DISMISS".into(), false, k);
    let since = wrapping(format!("{} since you looked, in {} Game{}.", c.line(), c.game_count, if c.game_count == 1 { "" } else { "s" }))
        .font(SMALL)
        .color(k.muted);
    side_pane(s, "catchup-pane", "Catch-up".into(), Some(dismiss), Some(since), body, k)
}

/// Under a bubble: whose Starter the Play named, and which of the Viewer's Legs it moved.
fn stake_tags(it: &TimelineItem, ix: &StakeIndex, k: Sig) -> Option<El> {
    let st = stakes::item_stakes(it, ix);
    if st.is_empty() {
        return None;
    }
    let mut r = row().key(format!("stakes-{}", it.id)).gap(10.0).px(6.0).flex_wrap().min_w(0.0);
    if let Some((side, names)) = &st.fantasy {
        let (lead, color) = match side {
            stakes::Side::Mine => ("★ YOUR STARTER", k.live),
            stakes::Side::Opponent => ("OPPONENT", k.notable),
        };
        r = r.child(text(format!("{lead} · {}", names.join(", ").to_uppercase())).font(LABEL).color(color));
    }
    for l in &st.legs {
        let progress = l.progress.map(|(c, t)| format!(" {}/{}", num(c), num(t))).unwrap_or_default();
        r = r.child(text(format!("◆ {}{progress}", l.title.to_uppercase())).font(LABEL).color(k.live));
    }
    Some(r)
}

/// The feed: the board as a grid, the narrowing, Catch-up, the Plays, then older pages.
fn feed(s: &State, k: Sig) -> El {
    let mut list = page("timeline").gap(14.0);
    let ix = s.stakes();
    if !s.view.board_row {
        let games = board_games(s, &ix);
        list = list.child(scoreboard(s, &games, &ix, true, k));
    }
    if let Some(n) = narrowed_strip(s, k) {
        list = list.child(n);
    }
    if let Some(setup) = &s.setup {
        return list.child(setup_card(s, setup, k));
    }
    if s.selected.is_none()
        && s.view.narrow.is_none()
        && let Some(c) = catch_up_card(s, k)
    {
        list = list.child(c);
    }
    let shown = s.shown();
    if shown.is_empty() {
        let msg = match &s.conn {
            _ if s.page_loading || s.view.day_loading => "Loading…".to_string(),
            Conn::Connecting if s.view.is_today() => "Loading…".into(),
            _ if s.view.highlights && !s.tl.items.is_empty() => "No highlights yet. Turn Highlights off (H) to see every Play.".into(),
            _ if s.view.mine && !s.tl.items.is_empty() => "Nothing that affects you yet.".into(),
            _ if !s.view.is_today() => "Nothing on this Sports Day.".into(),
            _ => "Nothing yet. Plays will appear here as they happen.".into(),
        };
        list = list.child(text(msg).key("empty").role("status").font(SMALL).color(k.muted).padding(24.0).radius(18.0).fill(k.well));
    }
    // The Plays: one list. ↑ ↓ (and J K) move, Return opens the Game.
    let mut plays = col().key("plays").w_full().min_w(0.0).gap(14.0).role("list").label("Plays").focus_group();
    let today = s.view.is_today();
    // "New since you looked": above the first item the Read Marker had already covered.
    let divider = s
        .account
        .read_at
        .as_deref()
        .filter(|_| today)
        .and_then(|r| shown.iter().position(|it| it.occurred_at.as_str() <= r))
        .filter(|i| *i > 0);
    let next_ids: Vec<Option<String>> = (0..shown.len())
        .map(|i| shown.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| shown.get(j))).map(|n| item_key(&n.id)))
        .collect();
    for (i, it) in shown.iter().enumerate() {
        if divider == Some(i) {
            plays = plays.child(
                row()
                    .key("read-marker")
                    .role("separator")
                    .label("New since you looked")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(el().h(1.0).w(0.0).grow(1.0).fill(k.live))
                    .child(text("NEW SINCE YOU LOOKED").font(LABEL).color(k.live))
                    .child(el().h(1.0).w(0.0).grow(1.0).fill(k.live)),
            );
        }
        let at = it.occurred_at.clone();
        let entry = if it.kind == ItemKind::Milestone { milestone(it, k) } else { cluster(s, it, &ix, k) };
        let key = item_key(&it.id);
        let (id, game, opener) = (it.id.clone(), it.game_id.clone(), key.clone());
        let mut entry = entry
            .key(key)
            .role("listitem")
            .label(item_label(it))
            .focusable(true)
            .on_press(move |s: &mut State| s.open_game(game.clone(), Some(opener.clone())))
            .on_focus_change(move |s: &mut State, on, _| {
                if on {
                    s.view.cursor = Some(id.clone());
                }
            });
        // A live Removal of the focused Play hands focus to its neighbour.
        if let Some(n) = &next_ids[i] {
            entry = entry.focus_return(n.clone());
        }
        // Seen: the Read Marker moves up to it (saved a moment later). Only today's Timeline
        // moves it; browsing a past day must not.
        if today {
            entry = entry.on_visible(move |s: &mut State, on, tx| {
                if on {
                    s.saw(&at, Some(tx));
                }
            });
        }
        plays = plays.child(ring(entry, 18.0));
    }
    list = list.child(plays);
    if s.selected.is_none() {
        list = list.child(older(s, k));
    }
    list
}

/// The end of the feed: older pages load as it comes into view (and as the list nears its
/// end); a failure offers to try again; the last page says so.
fn older(s: &State, k: Sig) -> El {
    let Some(cursor) = s.tl.next_before.clone() else {
        let done = !s.tl.items.is_empty() && !s.page_loading;
        return if done { text("THE START OF THE DAY").key("older-end").font(LABEL_LIGHT).color(k.muted).py(10.0) } else { el() };
    };
    if s.view.older_failed && !s.loading_older {
        let retry = pill("older-retry", "TRY AGAIN", k).label("Load older Plays again").on_press(|s: &mut State| s.load_older());
        return row()
            .key("older")
            .gap(10.0)
            .center_y()
            .child(text("Couldn't load older Plays.").font(SMALL).color(k.muted))
            .child(ring(retry, 10.0));
    }
    // Keyed by its cursor: each page's end is a new element, so coming into view loads the next.
    text(if s.loading_older { "LOADING OLDER PLAYS…" } else { "OLDER PLAYS" })
        .key(format!("older-{cursor}"))
        .role("status")
        .font(LABEL_LIGHT)
        .color(k.muted)
        .py(10.0)
        .on_visible(|s: &mut State, on, _| {
            if on {
                s.load_older();
            }
        })
}

/// What a screen reader says for a Play in the list.
fn item_label(it: &TimelineItem) -> String {
    let mut l = format!(
        "{}, {} {} – {} {}, {}",
        it.league.label(),
        it.away_team.abbreviation,
        num(it.score.away),
        num(it.score.home),
        it.home_team.abbreviation,
        it.segment_label
    );
    if let Some(h) = &it.headline {
        l.push_str(&format!(". {h}"));
    }
    l.push_str(&format!(". {}", it.description));
    if it.status == ItemStatus::Overturned {
        l.push_str(" (overturned)");
    }
    l
}

/// What a Scope needs before it shows anything, as the web's Timeline says it.
fn setup_card(s: &State, setup: &str, k: Sig) -> El {
    let (title, body, path) = match setup {
        "following" => {
            ("Nothing followed yet", "Follow Teams, Players or Leagues (☆ in a Game, or ⚙ for Leagues) and their Plays show here.", None)
        }
        "predictions" => {
            ("Link Kalshi in the web app", "Predictions shows the Games your open Predictions depend on.", Some("/predictions"))
        }
        "fantasy" => {
            ("Link ESPN or Sleeper in the web app", "Fantasy shows Plays by the Players starting in your Matchups.", Some("/fantasy"))
        }
        _ => ("No Matchup this week", "Fantasy shows Plays by the Players starting in your Matchups, when there are some.", None),
    };
    match path {
        Some(p) => super::predictions::link_card(s, "scope-setup", title, body, p, k),
        None => card(k)
            .key("scope-setup")
            .child(wrapping(title.to_string()).font(HEADLINE).color(k.fg))
            .child(wrapping(body.to_string()).font(SMALL).color(k.muted)),
    }
}

fn milestone(it: &TimelineItem, k: Sig) -> El {
    let line = || el().h(1.0).w(0.0).grow(1.0).fill(k.border);
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .py(4.0)
        .transition(Transition::offset(0.0, -28.0))
        .child(line())
        .child(
            text(format!(
                "{} · {} · {} {} – {} {}",
                it.league.label(),
                it.description.to_uppercase(),
                it.away_team.abbreviation,
                num(it.score.away),
                num(it.score.home),
                it.home_team.abbreviation
            ))
            .font(LABEL_LIGHT)
            .color(k.muted)
            .truncate()
            .shrink()
            .min_w(0.0),
        )
        .child(line())
}

/// One Play: the acting team's avatar, the label line, the bubble, and its Stakes.
fn cluster(s: &State, it: &TimelineItem, ix: &StakeIndex, k: Sig) -> El {
    let team = match it.side {
        Some(Side::Home) => Some(&it.home_team),
        Some(Side::Away) => Some(&it.away_team),
        None => None,
    };
    let (abbr, fill) = team.map_or((it.league.label().to_string(), league_color(it.league)), |t| (t.abbreviation.clone(), team_color(t)));
    let avatar = el()
        .size(32.0, 32.0)
        .center()
        .radius(16.0)
        .fill(fill)
        .child(text(abbr.clone()).font(TextStyle::new(10.0, 800.0)).color(Color::WHITE));
    let fresh = s.tl.live_ids.iter().rev().take(50).any(|id| id == &it.id);
    let mut label = row()
        .px(4.0)
        .gap(0.0)
        .child(text(format!("{} ", it.league.label())).font(LABEL_LIGHT).color(k.muted))
        .child(text(abbr).font(LABEL).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {} · {}", it.segment_label, ago(&it.occurred_at))).font(LABEL_LIGHT).color(k.muted));
    if fresh {
        label = label.child(text(" · LIVE").font(LABEL).color(k.live));
    }
    let mut body = col().gap(4.0).shrink().min_w(0.0).child(label).child(bubble(it, k));
    if let Some(tags) = stake_tags(it, ix, k) {
        body = body.child(tags);
    }
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_end()
        .radius(18.0)
        .transition(Transition::offset(0.0, -28.0))
        .transition_motion(Spring::new(0.5, 0.3), Spring::new(0.3, 0.0))
        .motion(Spring::new(0.5, 0.25))
        .child(avatar)
        .child(body)
}

fn struck(e: El, s: &str, on: bool) -> El {
    if on { e.strike(0, s.len(), None) } else { e }
}

/// A Scoring Play or Overturn as a heavy card; anything else as a chat bubble. Revisions say
/// "updated"; an Overturned Play stays, struck through. The big line is the server's
/// `headline` (no client mapping of `playType`); under the description, the typed detail.
fn bubble(it: &TimelineItem, k: Sig) -> El {
    let detail = it.detail.as_ref().and_then(|d| d.line());
    let is_struck = it.status == ItemStatus::Overturned;
    let overturn = it.kind == ItemKind::Overturn;
    let revised = it.revised_at.is_some();
    let headline = it.headline.clone().unwrap_or_default();
    if it.significance == Some(Significance::Scoring) || overturn {
        let (fill, ink) = if overturn { (k.surface, k.fg) } else { (k.fg, k.bg) };
        let mut b = col().max_w(380.0).min_w(0.0).px(16.0).pt(12.0).pb(14.0).gap(6.0).radius(18.0).fill(fill).press_scale(0.98);
        b = if overturn { b.border(2.0, k.fg) } else { b.shadow(2.0, 0.0, Color::BLACK).shadow(8.0, 18.0, Color::BLACK.alpha(0.25)) };
        if is_struck {
            b = b.opacity(0.6);
        }
        let mut tag = if overturn {
            "OVERTURN".to_string()
        } else if is_struck {
            "SCORE · OVERTURNED".into()
        } else {
            "SCORE".into()
        };
        if revised {
            tag.push_str(" · UPDATED");
        }
        let head = if overturn { it.headline.clone().unwrap_or_else(|| "Overturned".into()) } else { headline.clone() }.to_uppercase();
        let head_el = if head.is_empty() { el() } else { struck(text(head.clone()).font(HEADLINE).color(ink), &head, is_struck) };
        b.child(row().gap(8.0).center_y().child(led(!overturn && !is_struck)).child(text(tag).font(LABEL).color(if overturn {
            k.muted
        } else {
            ink.alpha(0.7)
        })))
        .child(head_el)
        .child(match &it.summary {
            Some(sum) => struck(wrapping(sum.clone()).font(BODY_BOLD).color(ink), sum, is_struck),
            None => el(),
        })
        .child(struck(
            wrapping(it.description.clone()).font(if it.summary.is_some() { SMALL } else { BODY_BOLD }).color(if it.summary.is_some() {
                ink.alpha(0.7)
            } else {
                ink
            }),
            &it.description,
            is_struck,
        ))
        .child(match &detail {
            Some(d) => text(d.clone()).key(format!("detail-{}", it.id)).font(LABEL_LIGHT).color(ink.alpha(0.7)),
            None => el(),
        })
        .child(
            row()
                .mt(2.0)
                .pt(8.0)
                .gap(8.0)
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], ink.alpha(0.15))
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(&it.away_team)))
                .child(
                    text(format!(
                        "{} {} – {} {}",
                        it.away_team.abbreviation,
                        num(it.score.away),
                        num(it.score.home),
                        it.home_team.abbreviation
                    ))
                    .font(LABEL)
                    .color(ink),
                )
                .child(el().size(9.0, 9.0).radius(2.0).fill(team_color(&it.home_team))),
        )
    } else {
        let team = if it.side == Some(Side::Home) { &it.home_team } else { &it.away_team };
        let tint = team_color(team).alpha(0.07);
        let mut line = String::new();
        if it.significance == Some(Significance::Notable) && !headline.is_empty() {
            line.push_str(&headline);
            line.push_str(". ");
        }
        let lead_len = line.len();
        line.push_str(&it.description);
        let desc_end = line.len();
        if revised {
            line.push_str("  · updated");
        }
        if is_struck {
            line.push_str("  · overturned");
        }
        if let Some(d) = &detail {
            line.push_str("  · ");
            line.push_str(d);
        }
        let mut tx = wrapping(line.clone()).font(BODY).color(k.fg);
        if lead_len > 0 {
            tx = tx.spans(vec![rune::Span { color: Some(k.notable), ..rune::Span::new(0, lead_len).weight(700.0) }]);
        }
        if desc_end < line.len() {
            tx = tx.spans(vec![rune::Span { color: Some(k.muted), ..rune::Span::new(desc_end, line.len()).weight(600.0) }]);
        }
        if is_struck {
            tx = tx.strike(0, desc_end, None);
        }
        let mut b = el()
            .max_w(380.0)
            .min_w(0.0)
            .px(14.0)
            .py(10.0)
            .radius(18.0)
            .fill(k.surface)
            .border(1.0, k.border)
            .shadow(1.0, 0.0, k.highlight)
            .hover_fill(k.surface.mix(k.fg, 0.04))
            .press_scale(0.98)
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(18.0).fill(tint))
            .child(tx);
        if is_struck {
            b = b.opacity(0.6);
        }
        b
    }
}

/// A Game beside the feed: scoreboard, Situation, linescore, and every Play, newest first.
fn game_pane(s: &State, d: &crate::app::Detail, k: Sig) -> El {
    let data = match &d.load {
        Load::Ready(data) => data,
        other => {
            let msg = loading_or_error(other, k).unwrap_or_else(|| text(""));
            return side_pane(s, "game-pane", "Game".into(), None, None, msg, k);
        }
    };
    // The Timeline's copy of the Game is fresher when `/live` updated it.
    let g = s.tl.games.get(&d.id).unwrap_or(&data.game);
    let side = |team: &TeamRef, sc: f64| {
        col()
            .gap(4.0)
            .items_center()
            .child(el().size(28.0, 28.0).radius(6.0).fill(team_color(team)))
            .child(text(team.abbreviation.clone()).font(LABEL).color(k.muted))
            .child(text(num(sc)).font(NUM).color(k.fg))
    };
    let live = g.status == "live";
    let mut board = card(k)
        .gap(10.0)
        .child(row().gap(8.0).center_y().child(led(live)).child(
            text(format!("{} · {} · {}", g.league.label(), g.status.to_uppercase(), game_status(g))).font(LABEL).color(if live {
                k.live
            } else {
                k.muted
            }),
        ))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .px(12.0)
                .child(side(&g.away_team, g.score.away))
                .child(text("@").font(LABEL).color(k.muted))
                .child(side(&g.home_team, g.score.home)),
        )
        .child(
            wrapping(situation_text(g).to_uppercase()).font(LABEL_LIGHT).color(k.muted).px(10.0).py(8.0).radius(10.0).fill(k.well).w_full(),
        );
    if let Some(bx) = &data.box_score {
        let ls = &bx.linescore;
        let cell = |t: String, w: f32, c: Color| text(t).font(LABEL_LIGHT).color(c).w(w);
        let mut hdr = row().child(cell(String::new(), 44.0, k.muted));
        for seg in &ls.segments {
            hdr = hdr.child(cell(seg.clone(), 24.0, k.muted));
        }
        for t in &ls.total_columns {
            hdr = hdr.child(cell(t.clone(), 34.0, k.muted));
        }
        let line = |team: &TeamRef, by: &[Option<f64>], tot: &[f64]| {
            let mut r = row().child(cell(team.abbreviation.clone(), 44.0, k.fg));
            for v in by {
                r = r.child(cell(v.map(num).unwrap_or_else(|| "-".into()), 24.0, k.fg));
            }
            for v in tot {
                r = r.child(cell(num(*v), 34.0, k.fg));
            }
            r
        };
        // Extra innings or overtimes scroll sideways rather than widen the pane.
        let table = col().gap(4.0).child(hdr).child(line(&g.away_team, &ls.away, &ls.away_totals)).child(line(
            &g.home_team,
            &ls.home,
            &ls.home_totals,
        ));
        board = board.child(row().key("linescore").w_full().min_w(0.0).child(table).scroll_x());
    }
    let mut plays = col().gap(0.0);
    for it in data.items.iter().rev() {
        let sig_ = it.significance;
        let glyph = match (it.kind, sig_) {
            (ItemKind::Milestone, _) => "■",
            (ItemKind::Overturn, _) => "↺",
            (_, Some(Significance::Scoring)) => "●",
            (_, Some(Significance::Notable)) => "◐",
            _ => "○",
        };
        let mut desc = it.description.clone();
        if it.revised_at.is_some() {
            desc.push_str(" · updated");
        }
        if let Some(d) = it.detail.as_ref().and_then(|d| d.line()) {
            desc.push_str(" · ");
            desc.push_str(&d);
        }
        let mut t = wrapping(desc.clone()).font(SMALL).color(if sig_ == Some(Significance::Routine) { k.muted } else { k.fg });
        if it.status == ItemStatus::Overturned {
            t = t.strike(0, desc.len(), None);
        }
        let open = s.play_open.as_deref() == Some(&it.id);
        let id = it.id.clone();
        let mut entry =
            col().key(format!("pane-item-{}", it.id)).w_full().gap(8.0).py(9.0).border_sides([0.0, 0.0, 1.0, 0.0], k.border).child(
                row()
                    .key(format!("pane-play-{}", it.id))
                    .role("button")
                    .label(it.description.clone())
                    .focusable(true)
                    .checked(open)
                    .w_full()
                    .gap(10.0)
                    .child(text(glyph).font(SMALL).color(if sig_ == Some(Significance::Scoring) { k.live } else { k.muted }).w(12.0))
                    .child(text(it.segment_label.clone()).font(LABEL_LIGHT).color(k.muted).w(70.0))
                    .child(t)
                    .child(text(s.account.reactions.get(&it.id).cloned().flatten().unwrap_or_default()).font(SMALL))
                    .on_press(move |s: &mut State| s.play_open = if s.play_open.as_deref() == Some(&id) { None } else { Some(id.clone()) }),
            );
        // Opened: react to it, follow the Players in it.
        if open && it.kind == ItemKind::Play {
            entry = entry.child(super::actions::reaction_strip(s, &it.id, k).ml(22.0));
            let mut people = row().gap(6.0).ml(22.0);
            for p in &it.players {
                people = people.child(super::actions::follow_pill(s, "player", &p.id, &p.name, it.league, k));
            }
            entry = entry.child(people.scroll_x());
        }
        plays = plays.child(entry);
    }
    let follows = row()
        .key("game-follows")
        .gap(6.0)
        .child(super::actions::follow_pill(s, "team", &g.away_team.id, &g.away_team.abbreviation, g.league, k))
        .child(super::actions::follow_pill(s, "team", &g.home_team.id, &g.home_team.abbreviation, g.league, k));
    let pinned = col()
        .w_full()
        .gap(14.0)
        .child(board)
        .child(follows)
        .child(text(format!("PLAYS · {}", data.items.len())).font(LABEL).color(k.muted));
    side_pane(s, "game-pane", format!("Game · {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation), None, Some(pinned), plays, k)
}
