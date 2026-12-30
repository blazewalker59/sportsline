//! A Prediction in full (predictions/PredictionSheet.tsx, PredictionGames.tsx): its Odds now and
//! since they got in, the money, every Leg with its Game, and those Games as they're played. In
//! its Team's color, or its Game's two. It sells only with the `cash-out` feature.

use chrono::Utc;
use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::game::{cell, linescore};
use super::kalshi::*;
use super::line::stage;
use super::nav::{self, Page};
use super::{Frame, TOUCH, ask, icons, kalshi, odds, play_text, predictions, timeline};
use crate::api::accounts::{Leg, Prediction};
use crate::api::{GameBox, GameDetail, GameSummary, ItemKind};
use crate::app::{Load, State};
use crate::timeline::is_live;
use crate::ui::format::*;
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The latest Plays shown of an open Game (PredictionGames.tsx).
const PLAYS: usize = 5;

pub fn view(s: &State, id: &str, f: Frame) -> El {
    let found = find(s, id);
    let combo = found.is_some_and(|p| p.kind == "combo");
    let title = text(if combo { "Combo" } else { "Prediction" }).font(TITLE).color(f.k.fg);
    let finish =
        |crown: Option<El>, body: El| nav::screen("prediction", crown, title, None, body, f, |e| e.on_scroll_offset(timeline::on_pull));
    let mut body = col().gap(16.0);
    body = body.children(predictions::reading_again(s, f.k));
    #[cfg(feature = "cash-out")]
    {
        body = body.children(super::cash_out::rows(s, Some(id), f.k));
    }
    let Some(p) = found else {
        return finish(
            None,
            body.child(match &s.preds {
                Load::Ready(_) => nav::problem("Prediction", "That's no longer there.", f.k),
                Load::Failed(why) => nav::problem("Prediction", why, f.k),
                _ => nav::waiting("Prediction", &[180.0, 220.0, 90.0, 120.0], f.k),
            }),
        );
    };
    let whose = teams(&p.legs);
    let k = nav::tinted(whose.filter(|(_, other)| other.is_none()).map(|(t, _)| t), f.k);
    let crown = whose.and_then(|(a, b)| {
        let ink = |t: &crate::api::TeamRef| nav::wash(t.colors.as_ref(), f.k);
        nav::crown(ink(a), b.map_or(ink(a), ink), f)
    });
    body = body.child(head(p, f, k)).child(on_kalshi(s, p, f, k));
    // A combo is its Legs; a single is its Odds.
    body = if combo {
        body.child(legs(s, p, f, k)).child(odds::chart(s, p, f, k))
    } else {
        body.child(odds::chart(s, p, f, k)).child(legs(s, p, f, k))
    };
    body = body.children(games(s, p, f, k));
    finish(crown, body)
}

/// What it is, and its Odds now, or how it came out.
fn head(p: &Prediction, f: Frame, k: Sig) -> El {
    let combo = p.kind == "combo";
    let mut stake = row().w_full().min_w(0.0).gap(8.0).center_y();
    if live(p) {
        stake = stake.child(led_lit(8.0));
    }
    let count = if combo && !p.legs.is_empty() { format!("{} legs · ", p.legs.len()) } else { String::new() };
    let said = format!("{count}{} to win {}", money(p.cost), money(p.most())).to_uppercase();
    stake = stake.child(wrapping(said).font(LABEL_3XS.lh(15.0)).color(k.muted).w(0.0).grow(1.0));
    let c = panel(k)
        .key("prediction-head")
        .drawn_rect_into(&stage::spot("bet"))
        .padding(16.0)
        .gap(10.0)
        .child(stake)
        .child(title(&p.side, &p.title, TextStyle::new(18.0, 700.0).lh(24.0), k).key("prediction-title").role("heading"));
    if p.status != "open" {
        // How it came out, as large as its Odds were.
        let mut r = col().key("prediction-result").w_full().min_w(0.0).gap(4.0);
        if let Some(d) = p.pnl {
            r = r.child(kalshi::figure(change(d), 56.0, f.width - 66.0).color(money_ink(d, k)));
        }
        let mut said = p.outcome().to_string();
        if let Some(t) = p.sold_early() {
            said += &format!(" · {t}");
        }
        let c = c.child(r.child(wrapping(said).font(TEXT_SM_SEMI).color(k.fg)));
        let c = if combo && !p.legs.is_empty() { c.child(leg_bar(&p.legs, 10.0, k)) } else { c };
        return c.child(el().w_full().h(1.0).fill(k.border)).child(money_row(p, f, k));
    }
    let size = if f.width < 330.0 { 56.0 } else { 76.0 };
    let mut now = row().items_end().child(
        text(p.chance.map_or("—".into(), |c| (c * 100.0).round().to_string())).key("prediction-odds").font(num_style(size)).color(k.fg),
    );
    if p.chance.is_some() {
        now = now.child(text("%").font(num_style(size * 0.42)).color(k.muted).mb(size * 0.12).ml(2.0));
    }
    let mut since =
        col().items_end().pb(8.0).gap(2.0).child(label(format!("Odds {}", p.price_age(Utc::now()).as_deref().unwrap_or("now")), k));
    if let (Some(c), Some(e)) = (p.chance, p.entry_chance) {
        let mv = ((c - e) * 100.0).round();
        since = since.child(label(format!("{} {} pts from {}", arrow(mv), mv.abs(), pct(e)), k)).child(label("when you got in", k));
    }
    let c = c.child(row().w_full().min_w(0.0).gap(12.0).justify_between().items_end().flex_wrap().child(now).child(since));
    let c = if combo && !p.legs.is_empty() { c.child(leg_bar(&p.legs, 10.0, k)) } else { c };
    c.child(el().w_full().h(1.0).fill(k.border)).child(money_row(p, f, k))
}

/// What can be done with it on Kalshi.
fn on_kalshi(s: &State, p: &Prediction, f: Frame, k: Sig) -> El {
    #[cfg(feature = "cash-out")]
    if p.status == "open" {
        let cash = super::cash_out::key(s, p, k);
        // Side by side where there's room for both names.
        return if f.width < 360.0 {
            col().w_full().gap(8.0).child(cash).child(open_kalshi(&p.id, k))
        } else {
            let half = |e: El| col().w(0.0).grow(1.0).min_w(0.0).child(e);
            row().w_full().min_w(0.0).gap(8.0).child(half(open_kalshi(&p.id, k))).child(half(cash))
        };
    }
    // Side by side where there's room for both names.
    match super::share::key(s, p, k) {
        Some(share) if f.width < 360.0 => col().w_full().gap(8.0).child(share).child(open_kalshi(&p.id, k)),
        Some(share) => {
            let half = |e: El| col().w(0.0).grow(1.0).min_w(0.0).child(e);
            row().w_full().min_w(0.0).gap(8.0).child(half(open_kalshi(&p.id, k))).child(half(share))
        }
        None => open_kalshi(&p.id, k),
    }
}

/// Its own page on Kalshi; the Viewer's portfolio there for a combo.
fn open_kalshi(id: &str, k: Sig) -> El {
    let id = id.to_string();
    row()
        .key("open-kalshi")
        .role("link")
        .label("Open in Kalshi")
        .focusable(true)
        .w_full()
        .on_press(move |s: &mut State, tx: &mut Tx| ask::open_market(s, &id, tx))
        .child(
            key_cap(row().w_full().h(48.0).center().radius(25.0), false, k)
                .child(text("Open in Kalshi ↗").font(TextStyle::new(15.0, 700.0)).color(k.fg)),
        )
}

/// What it cost, pays, and is worth now.
fn money_row(p: &Prediction, f: Frame, k: Sig) -> El {
    let value = |t: String| text(t).font(TextStyle::new(16.0, 600.0).features("\"tnum\"")).color(k.fg);
    let first = if p.status == "open" {
        ("Max payout", row().child(value(money(p.most())).drawn_rect_into(&stage::spot("pays"))), None)
    } else {
        let held = if p.contracts.fract() == 0.0 { num(p.contracts) } else { format!("{:.2}", p.contracts) };
        ("Contracts", value(held), None)
    };
    let worth = p.price_age(Utc::now()).map_or("Cash out now".into(), |age| format!("Worth {age}"));
    let last = if p.status != "open" {
        ("Payout", value(p.payout.map_or("—".into(), money)), None)
    } else {
        let up = profit(p.value, p.cost).map(|d| {
            let share = d.percent().map(|t| format!(" ({t})")).unwrap_or_default();
            wrapping(format!("{}{share}", change(d.dollars))).font(TEXT_XS_SEMI).color(money_ink(d.dollars, k))
        });
        (worth.as_str(), value(p.value.map_or("—".into(), money)), up)
    };
    let cost = ("Cost", value(money(p.cost)), None);
    let cells = if p.status == "open" { vec![last, first, cost] } else { vec![first, cost, last] };
    row().key("prediction-money").w_full().min_w(0.0).child(facts(cells, f, k))
}

// ---------------------------------------------------------------- Legs

fn legs(s: &State, p: &Prediction, f: Frame, k: Sig) -> El {
    let combo = p.kind == "combo";
    let done = p.legs.iter().filter(|l| !l.pending()).count();
    let count = combo.then(|| label(format!("{done} of {} settled", p.legs.len()), k));
    let head = if combo { format!("{} legs", p.legs.len()) } else { "Market".into() };
    let mut c = col().key("legs").w_full().min_w(0.0).gap(8.0);
    // An old one was kept without them; and one on a Game, with nothing to count, is that Game, under this.
    if p.legs.is_empty() || !combo && p.legs.iter().all(|l| l.progress.is_none() && l.player_id.is_none() && l.game.is_some()) {
        return c;
    }
    c = c.child(section_label(head, None, count, k));
    // Each Leg's own Team, unless the whole screen is one Team's.
    let pips = !matches!(teams(&p.legs), Some((_, None)));
    let mut all = panel(k).key("leg-list");
    for (i, l) in p.legs.iter().enumerate() {
        if i > 0 {
            all = all.child(el().w_full().h(1.0).fill(k.border));
        }
        all = all.child(leg(s, p, l, i, pips, f, k));
    }
    c.child(all)
}

fn leg(s: &State, p: &Prediction, l: &Leg, i: usize, pips: bool, f: Frame, k: Sig) -> El {
    let combo = p.kind == "combo";
    let g = l.game.as_ref().and_then(|g| nav::fresh(s, &g.id, Some(g)));
    let odds = l.chance.filter(|_| l.pending());
    let figure = |t: String, ink| text(t).font(TextStyle::new(16.0, 700.0).features("\"tnum\"")).color(ink).shrink_by(0.0);
    // How it came out, or its Odds; a single's are at the top already.
    let now = match (l.state(), odds) {
        ("won", _) => Some(figure("✓ Won".into(), k.gain)),
        ("lost", _) => Some(figure("Lost".into(), k.muted)),
        ("between", _) => {
            let share = l.chance.map(|c| figure(pct(c), k.fg));
            Some(col().items_end().gap(1.0).children(share).child(label("Settled in between", k)))
        }
        (_, Some(o)) if combo => Some(figure(pct(o), k.fg).label(format!("Odds {}", pct(o)))),
        _ => None,
    };
    let lost = l.status == "lost";
    let mut words = title(&l.side, &l.title, TextStyle::new(15.0, 600.0).lh(20.0), k).w(0.0).grow(1.0);
    if lost {
        let len = l.title.len() + if l.side == "no" { "Not: ".len() } else { 0 };
        words = words.color(k.muted).strikes([(0, len, None)]);
    }
    let mut name = row().w_full().min_w(0.0).gap(8.0);
    if pips && let Some(t) = leg_team(l) {
        name = name.child(pip(t, k));
    }
    name = name.child(words);
    if let Some(id) = l.player_id.clone() {
        name = name
            .key(format!("leg-player-{i}"))
            .role("button")
            .label(l.player_name.clone().unwrap_or_else(|| l.title.clone()))
            .focusable(true)
            .min_h(TOUCH)
            .my(-8.0)
            .center_y()
            .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted))
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx));
    }
    let mut c = col()
        .key(format!("leg-{i}"))
        .drawn_rect_into(&stage::spot(&format!("leg-{i}")))
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(row().w_full().min_w(0.0).gap(12.0).child(col().w(0.0).grow(1.0).min_w(0.0).child(name)).children(now));
    // A Player's count; else its Game's line, once there is one.
    let begun = g.filter(|g| super::game::started(g));
    c = match (&l.progress, begun, odds) {
        (Some(pr), ..) => c.child(progress(pr, &l.side, !l.pending(), false, k)),
        (None, Some(g), _) => {
            let ground = k.glass.map_or(k.surface, |g| g.bottom);
            c.child(row().mx(-16.0).child(stage::strip(s, &i.to_string(), g, [f.width - 34.0, 62.0], ground, k)))
        }
        (None, None, Some(o)) => c.child(segmented_meter(o, 20, true, k).label(format!("Odds {}", pct(o)))),
        _ => c,
    };
    // A single's is the key at the top.
    let page = ask::leg(s, &p.id, l.event_ticker.as_ref())
        .filter(|_| combo)
        .map(|url| link_key(format!("leg-kalshi-{i}"), "Kalshi", &format!("Open {} in Kalshi", l.title), url.clone(), k).my(-4.0));
    let Some(g) = g else { return c.children(page.map(|key| row().child(key))) };
    let id = g.id.clone();
    let on = is_live(g);
    c.child(
        row()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .justify_between()
            .center_y()
            .flex_wrap()
            .child(
                row()
                    .key(format!("leg-game-{i}"))
                    .role("button")
                    .label(format!("{} at {}", g.away_team.abbreviation, g.home_team.abbreviation))
                    .focusable(true)
                    .max_w_full()
                    .min_h(TOUCH)
                    .my(-4.0)
                    .center_y()
                    .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx))
                    .child(
                        well(row(), k)
                            .min_w(0.0)
                            .max_w(f.width - 66.0)
                            .px(10.0)
                            .py(7.0)
                            .gap(8.0)
                            .center_y()
                            .flex_wrap()
                            .radius(10.0)
                            .child(images::league_logo(g.league, 13.0))
                            .child(predictions::game_line(g, 12.0, k))
                            .children(on.then(|| led_lit(8.0)))
                            .child(text(standing(g)).font(TEXT_XS_SEMI).color(if on { k.live } else { k.muted })),
                    ),
            )
            .children(page),
    )
}

/// Where a Game stands: its clock, "Final", or when it starts.
fn standing(g: &GameSummary) -> String {
    match g.status.as_str() {
        _ if is_live(g) => g.situation.as_ref().map_or("Live".into(), |x| x.segment_label.clone()),
        "final" => "Final".into(),
        "postponed" => "Postponed".into(),
        _ => start_time(&g.starts_at).unwrap_or_else(|| game_status(g)),
    }
}

// ---------------------------------------------------------------- Its Games

/// Each of its Games; one open at a time, kept up to date.
fn games(s: &State, p: &Prediction, f: Frame, k: Sig) -> Option<El> {
    let all = predictions::games(p);
    if all.is_empty() {
        return None;
    }
    let shown = predictions::open_game(s, p);
    let head = if all.len() == 1 { "The game".to_string() } else { format!("{} games", all.len()) };
    let mut c = col().key("prediction-games").w_full().min_w(0.0).gap(8.0).child(section_label(head, None, None, k));
    for g in all {
        let open = shown.as_deref() == Some(&g.id);
        let g = nav::fresh(s, &g.id, Some(g)).unwrap_or(g);
        let on = is_live(g);
        let (id, game) = (p.id.clone(), g.id.clone());
        let mut state = row().gap(6.0).center_y();
        if on {
            state = state.child(led_lit(8.0));
        }
        let said = text(standing(g).to_uppercase());
        state = state.child(if on { said.font(LABEL_3XS_BOLD).color(k.live) } else { said.font(LABEL_3XS).color(k.muted) });
        let line = row()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .center_y()
            .justify_between()
            .flex_wrap()
            .child(row().gap(8.0).center_y().child(images::league_logo(g.league, 16.0)).child(predictions::game_line(g, 14.0, k)))
            .child(state);
        let head = row()
            .key(format!("game-{}", g.id))
            .role("button")
            .label(format!("{} at {}, {}", g.away_team.abbreviation, g.home_team.abbreviation, standing(g)))
            .expanded(open)
            .focusable(true)
            .w_full()
            .min_w(0.0)
            .min_h(52.0)
            .px(16.0)
            .py(8.0)
            .gap(10.0)
            .center_y()
            .child(line)
            .child(icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 14.0).color(k.muted))
            .on_press(move |s: &mut State| {
                s.phone.predictions.open_game.insert(id.clone(), (!open).then(|| game.clone()));
            });
        let mut card = panel(k).key(format!("in-game-{}", g.id)).child(head);
        if open {
            card = card.child(el().w_full().h(1.0).fill(k.border)).child(game_panel(s, p, g, f, k));
        }
        c = c.child(card);
    }
    Some(c)
}

fn game_panel(s: &State, p: &Prediction, g: &GameSummary, f: Frame, k: Sig) -> El {
    let c = col().w_full().min_w(0.0).padding(16.0).gap(14.0);
    let d = match s.phone.predictions.games.get(&g.id) {
        Some(Load::Ready(d)) => d,
        Some(Load::Failed(why)) => return c.child(nav::problem("game", why, k)),
        _ => return c.child(nav::waiting("the game", &[60.0, 14.0, 14.0], k)),
    };
    let mut c = c;
    if p.kind != "combo" && super::game::started(g) {
        let ground = k.glass.map_or(k.surface, |g| g.bottom);
        c = c.child(row().mx(-16.0).mt(-8.0).child(stage::strip(s, "game", g, [f.width - 34.0, 72.0], ground, k)));
    }
    if let Some((_, said)) = timeline::typing(g) {
        c = c.child(wrapping(said).font(TEXT_SM_SEMI).color(k.live));
    }
    // Inside a card, the page's margins again.
    if let Some(ls) = d.box_score.as_ref().and_then(|b| linescore(b, g, Frame { width: f.width - 34.0, k, ..f })) {
        c = c.child(ls);
    }
    let theirs = your_players(p, g, d.box_score.as_ref(), k);
    if !theirs.is_empty() {
        c = c.child(col().w_full().min_w(0.0).gap(6.0).child(label("Your players", k)).children(theirs));
    }
    c = c.children(latest(d, k));
    let id = g.id.clone();
    c.child(
        row().child(
            nav::small_key("open-game", "Open the game ›", k)
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx)),
        ),
    )
}

/// Its Legs' Players' lines in the box score: "Receiving: 5 REC · 72 YDS · 1 TD".
fn your_players(p: &Prediction, g: &GameSummary, b: Option<&GameBox>, k: Sig) -> Vec<El> {
    let mut ids: Vec<&str> = vec![];
    for l in p.legs.iter().filter(|l| l.game.as_ref().is_some_and(|x| x.id == g.id)) {
        if let Some(id) = l.player_id.as_deref().filter(|id| !ids.contains(id)) {
            ids.push(id);
        }
    }
    let mut out = vec![];
    for id in ids {
        for t in b.into_iter().flat_map(|b| &b.tables) {
            for r in t.rows.iter().filter(|r| r.player.id.as_deref() == Some(id)) {
                // "NYK Receiving" → "Receiving"
                let table = t.title.split_once(' ').map_or(t.title.as_str(), |(_, rest)| rest);
                let stats: Vec<String> = t.columns.iter().enumerate().map(|(i, c)| format!("{} {c}", cell(r.values.get(i)))).collect();
                let id = id.to_string();
                out.push(
                    col()
                        .key(format!("your-player-{}", out.len()))
                        .role("button")
                        .label(r.player.name.clone())
                        .focusable(true)
                        .w_full()
                        .min_w(0.0)
                        .min_h(TOUCH)
                        .justify_center()
                        .gap(1.0)
                        .child(wrapping(r.player.name.clone()).font(TEXT_SM_SEMI).color(k.fg))
                        .child(
                            wrapping(if table == "Players" { stats.join(" · ") } else { format!("{table}: {}", stats.join(" · ")) })
                                .font(TEXT_XS)
                                .color(k.muted),
                        )
                        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx)),
                );
            }
        }
    }
    out
}

fn latest(d: &GameDetail, k: Sig) -> Option<El> {
    let plays: Vec<_> = d.items.iter().rev().filter(|i| i.kind != ItemKind::Milestone).take(PLAYS).collect();
    if plays.is_empty() {
        return None;
    }
    let mut c = col().key("latest-plays").w_full().min_w(0.0).gap(8.0).child(label("Latest", k));
    for it in plays {
        let at = format!("{}  ", it.segment_label.to_uppercase());
        let (line, mut spans, link) = play_text::styled(it, at.len(), k.surface, k);
        spans.insert(0, rune::Span { color: Some(k.muted), ..rune::Span::new(0, at.len()) });
        c = c.child(link(wrapping(format!("{at}{line}")).font(TextStyle::new(13.0, 400.0).lh(18.0)).color(k.fg).spans(spans)));
    }
    Some(c)
}
