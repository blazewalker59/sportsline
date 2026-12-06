//! The Timeline: the hero (counts, scoreboard strip, League row), the feed of Plays, and a Game
//! in the pane.

use rune::tok::TextStyle;
use rune::{Color, El, Spring, Transition, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error, page, side_pane};
use crate::api::{GameSummary, ItemKind, ItemStatus, League, Side, Significance, TeamRef, TimelineItem};
use crate::app::{Load, State};
use crate::live::Conn;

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
    super::list_column_paged("timeline-col", Some(header(s, ui.k)), feed(s, ui.k))
}

pub fn pane(s: &State, ui: Ui) -> Option<El> {
    s.detail.as_ref().map(|d| game_pane(s, d, ui.k))
}

/// Counts, the scoreboard strip and the League row.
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

    let games: Vec<&GameSummary> = s.tl.ordered_games().into_iter().filter(|g| s.filter.is_none_or(|l| l == g.league)).collect();
    let live = games.iter().filter(|g| g.status == "live").count();
    let mut chips = row().key("league-row").gap(6.0).role("tablist").label("Leagues");
    chips = chips.child(chip(s.filter.is_none(), None, k));
    for &l in &s.leagues {
        chips = chips.child(chip(s.filter == Some(l), Some(l), k));
    }
    let hero = col()
        .key("hero")
        .mx(20.0)
        .padding(16.0)
        .gap(12.0)
        .radius(18.0)
        .min_w(0.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(row().gap(8.0).center_y().child(led(live > 0)).child(
            text(format!("{} · {live} LIVE · {} GAMES", s.filter.map_or("ALL", |l| l.label()), games.len())).font(LABEL).color(k.muted),
        ))
        .child(scoreboard_strip(s, &games, k))
        .child(chips.scroll_x());
    let mut c = col().w_full().min_w(0.0).gap(2.0).child(sub).child(hero);
    if let Some(e) = &s.error {
        c = c.child(wrapping(e.clone()).key("error").font(SMALL).color(k.live).mx(20.0).mt(8.0).px(12.0).py(8.0).radius(10.0).fill(k.well));
    }
    c
}

fn chip(on: bool, l: Option<League>, k: Sig) -> El {
    let label = l.map_or("ALL LEAGUES", |l| l.label());
    let key = l.map_or("all", |l| l.slug());
    let mut r = row()
        .key(format!("chip-{key}"))
        .role("tab")
        .label(label)
        .checked(on)
        .focusable(true)
        .h(32.0)
        .px(11.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
        .motion(Spring::new(0.25, 0.1));
    if let Some(l) = l {
        r = r.child(el().size(10.0, 10.0).radius(2.0).fill(league_color(l)));
    }
    r.child(text(label).font(LABEL).color(if on { k.bg } else { k.fg })).on_press(move |s: &mut State| {
        s.filter = l;
        s.select(None);
    })
}

fn scoreboard_strip(s: &State, games: &[&GameSummary], k: Sig) -> El {
    let mut strip = row().key("tiles").gap(8.0);
    if games.is_empty() {
        strip = strip.child(text("No Games on this Sports Day.").font(SMALL).color(k.muted));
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
        let tile = col()
            .key(format!("tile-{}", g.id))
            .role("button")
            .label(format!("{} at {}", g.away_team.abbreviation, g.home_team.abbreviation))
            .focusable(true)
            .checked(sel)
            .w(112.0)
            .padding(10.0)
            .gap(4.0)
            .radius(12.0)
            .fill(k.well)
            .border(if sel { 1.5 } else { 0.0 }, k.fg)
            .child(
                text(format!("{} · {}", g.league.label(), game_status(g)))
                    .font(LABEL_LIGHT)
                    .color(if g.status == "live" { k.live } else { k.muted })
                    .truncate(),
            )
            .child(line(&g.away_team, g.score.away, g.score.away >= g.score.home))
            .child(line(&g.home_team, g.score.home, g.score.home >= g.score.away))
            .on_press(move |s: &mut State| s.select(Some(id.clone())));
        strip = strip.child(tile);
    }
    strip.scroll_x()
}

fn feed(s: &State, k: Sig) -> El {
    let mut list = page("timeline").gap(14.0).role("list").label("Timeline");
    if let Some(id) = &s.selected {
        let label =
            s.tl.games
                .get(id)
                .map(|g| format!("ONLY {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation))
                .unwrap_or_else(|| "ONLY THIS GAME".into());
        list = list.child(
            row()
                .key("narrow-strip")
                .w_full()
                .justify_between()
                .center_y()
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(k.well)
                .child(text(label).font(LABEL).color(k.fg))
                .child(
                    text("SHOW ALL ×").key("show-all").role("button").font(LABEL).color(k.muted).on_press(|s: &mut State| s.select(None)),
                ),
        );
    }
    let shown: Vec<&TimelineItem> =
        s.tl.ordered()
            .into_iter()
            .filter(|it| s.filter.is_none_or(|l| l == it.league) && s.selected.as_ref().is_none_or(|id| id == &it.game_id))
            .collect();
    if shown.is_empty() {
        let msg = match &s.conn {
            Conn::Connecting => "Loading…",
            _ => "Nothing yet. Plays will appear here as they happen.",
        };
        list = list.child(text(msg).key("empty").font(SMALL).color(k.muted).padding(24.0).radius(18.0).fill(k.well));
    }
    // "New since you looked": above the first item the Read Marker had already covered.
    let divider = s.account.read_at.as_deref().and_then(|r| shown.iter().position(|it| it.occurred_at.as_str() <= r)).filter(|i| *i > 0);
    for (i, it) in shown.into_iter().enumerate() {
        if divider == Some(i) {
            list = list.child(
                row()
                    .key("read-marker")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(el().h(1.0).w(0.0).grow(1.0).fill(k.live))
                    .child(text("NEW SINCE YOU LOOKED").font(LABEL).color(k.live))
                    .child(el().h(1.0).w(0.0).grow(1.0).fill(k.live)),
            );
        }
        let at = it.occurred_at.clone();
        let entry = if it.kind == ItemKind::Milestone { milestone(it, k) } else { cluster(s, it, k) };
        // Seen: the Read Marker moves up to it (saved a moment later).
        list = list.child(entry.on_visible(move |s: &mut State, on, tx| {
            if on {
                s.saw(&at, Some(tx));
            }
        }));
    }
    if s.tl.next_before.is_some() && s.selected.is_none() {
        let label = if s.loading_older { "LOADING…" } else { "LOAD OLDER" };
        list = list.child(pill("load-older", label, k).px(14.0).py(10.0).on_press(|s: &mut State| s.load_older()));
    }
    list
}

fn milestone(it: &TimelineItem, k: Sig) -> El {
    let line = || el().h(1.0).w(0.0).grow(1.0).fill(k.border);
    row()
        .key(format!("item-{}", it.id))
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

/// One Play: the acting team's avatar, the label line, and the bubble.
fn cluster(s: &State, it: &TimelineItem, k: Sig) -> El {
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
    let id = it.game_id.clone();
    let bubble = bubble(it, k).on_press(move |s: &mut State| s.select(Some(id.clone())));
    row()
        .key(format!("item-{}", it.id))
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_end()
        .transition(Transition::offset(0.0, -28.0))
        .transition_motion(Spring::new(0.5, 0.3), Spring::new(0.3, 0.0))
        .motion(Spring::new(0.5, 0.25))
        .child(avatar)
        .child(col().gap(4.0).shrink().min_w(0.0).child(label).child(bubble))
}

fn struck(e: El, s: &str, on: bool) -> El {
    if on { e.strike(0, s.len(), None) } else { e }
}

/// A Scoring Play or Overturn as a heavy card; anything else as a chat bubble. Revisions say
/// "updated"; an Overturned Play stays, struck through.
fn bubble(it: &TimelineItem, k: Sig) -> El {
    let is_struck = it.status == ItemStatus::Overturned;
    let overturn = it.kind == ItemKind::Overturn;
    let revised = it.revised_at.is_some();
    let headline = it.play_type.as_deref().map(humanize).unwrap_or_default();
    if it.significance == Some(Significance::Scoring) || overturn {
        let (fill, ink) = if overturn { (k.surface, k.fg) } else { (k.fg, k.bg) };
        let mut b = col()
            .role("button")
            .label(it.description.clone())
            .focusable(true)
            .max_w(380.0)
            .min_w(0.0)
            .px(16.0)
            .pt(12.0)
            .pb(14.0)
            .gap(6.0)
            .radius(18.0)
            .fill(fill)
            .press_scale(0.98);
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
        let head = if overturn { "OVERTURNED".to_string() } else { headline.to_uppercase() };
        b.child(row().gap(8.0).center_y().child(led(!overturn && !is_struck)).child(text(tag).font(LABEL).color(if overturn {
            k.muted
        } else {
            ink.alpha(0.7)
        })))
        .child(struck(text(head.clone()).font(HEADLINE).color(ink), &head, is_struck))
        .child(struck(wrapping(it.description.clone()).font(BODY_BOLD).color(ink), &it.description, is_struck))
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
            .role("button")
            .label(it.description.clone())
            .focusable(true)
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
            return side_pane("game-pane", "Game".into(), None, None, msg, k);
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
    side_pane("game-pane", format!("Game · {} @ {}", g.away_team.abbreviation, g.home_team.abbreviation), None, Some(pinned), plays, k)
}
