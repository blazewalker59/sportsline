//! The Timeline on the phone, as the web draws it at 390 points: the tab's hero, the board, then
//! the Plays as chat (consecutive Plays by one Team in one Game share an avatar). The bubbles, Stakes and
//! Milestones are the Mac's.

use std::cell::Cell;

use rune::tok::TextStyle;
use rune::{Cycle, El, Live, LoopSpec, ScrollPos, ScrollSource, ScrollSpec, col, el, icon, row, text};

use super::line::stage;
use super::nav::{self, Page};
use super::{Frame, TOUCH, fantasy, header, icons, outlook, play_text, predictions, react};
use crate::api::detail::SituationDetail;
use crate::api::{GameStake, GameSummary, ItemKind, ItemStatus, Side, Significance, TeamRef, TimelineItem};
use crate::app::State;
use crate::app::timeline::item_key;
use crate::timeline::{self as tl, game_stakes, is_live};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{images, timeline as shared};

/// The feed's scroll viewport.
pub const SCROLL: &str = "timeline-scroll";
/// How far past the top a pull goes before letting go reads the Timeline again.
const PULL: f32 = 72.0;
/// Without a live Game, the board shows this many of what's next (LiveBoard's GRID_UPCOMING).
const UPCOMING: usize = 4;
/// With none to come either, this many of the finished ones.
const FINISHED: usize = 6;
/// A tile is as tall as its words and its line.
const TILE_H: f32 = 158.0;

thread_local! {
    /// The pull has passed `PULL` and not been let go.
    static ARMED: Cell<bool> = const { Cell::new(false) };
    /// How far the pull has come, 0 to 1, for its light.
    static PULLED: Live<f32> = Live::new(0.0);
}

/// The finger's pull past the top: a tick when it's far enough, and the read on letting go.
pub fn on_pull(at: ScrollPos) {
    let past = -at.offset[1];
    PULLED.with(|p| p.set((past / PULL).clamp(0.0, 1.0)));
    match at.source {
        ScrollSource::Direct => {
            let armed = past >= PULL;
            if armed && !ARMED.replace(armed) {
                crate::backend::on_ui(|_, tx| tx.haptic(rune::Haptic::Impact(rune::ImpactStrength::Light)));
            }
            ARMED.set(armed);
        }
        ScrollSource::EdgeReturn if ARMED.replace(false) => crate::backend::on_ui(|s, _| nav::refresh(s)),
        _ => {}
    }
}

/// Read the day shown again, once at a time.
pub fn refresh(s: &mut State) {
    if !s.page_loading {
        s.phone.refreshing = true;
        s.refresh_timeline();
    }
}

pub fn view(s: &State, f: Frame) -> El {
    let page = col().key("timeline").w_full().min_w(0.0).px(16.0).pt(12.0).pb(f.end()).gap(12.0);
    let feed = col()
        .key(SCROLL)
        .role("main")
        .label("Timeline")
        .w_full()
        .h(0.0)
        .grow(1.0)
        .min_h(0.0)
        .child(content(s, f, page))
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .on_scroll_offset(on_pull)
        .on_scroll_tail_gap_if(900.0, |s: &mut State, far| {
            if !far && !outlook::showing(s) {
                s.load_older();
            }
            false
        });
    let body = under_pull(feed, f.k);
    col().key("timeline-screen").w_full().h_full().min_h(0.0).child(header(s, f)).child(body)
}

/// A scroller over the light its pull uncovers.
pub fn under_pull(feed: El, k: Sig) -> El {
    let light = row().key("pull-light").w_full().center().child(led_ink(k)).live_opacity(&PULLED.with(Live::clone));
    col().key("body").w_full().h(0.0).grow(1.0).min_h(0.0).child(el().absolute(0.0, 14.0).w_full().child(light)).child(feed)
}

/// Said at the top while it's read again.
pub fn reading_again(k: Sig) -> El {
    row().key("refreshing").role("status").w_full().center().gap(8.0).child(led_ink(k)).child(label("Refreshing", k))
}

fn content(s: &State, f: Frame, mut page: El) -> El {
    let k = f.k;
    if s.phone.refreshing {
        page = page.child(reading_again(k));
    }
    if s.query.is_none() {
        // Launching: nothing has been read yet.
        return page.child(match &s.error {
            Some(why) => trouble("Can’t load your Timeline.", why, s.conn == crate::live::Conn::Connecting, k),
            None => nav::waiting("your Timeline", &[132.0, 100.0, 100.0, 56.0, 56.0, 84.0], k),
        });
    }
    if let Some(e) = &s.error {
        page = page.child(trouble("Can’t read this right now.", e, s.page_loading, k));
    }
    page = page.children(super::last_night::card(s, k));
    let games = s.board_games();
    // Not linked: there's no portfolio to head the page with.
    // And Fantasy's Matchups say it themselves, over their cards.
    let said = s.scope == "fantasy" && s.fantasy.ready().is_some_and(|f| f.leagues.iter().any(|l| l.matchup.is_some()));
    if !said && !matches!(s.setup.as_deref(), Some("predictions" | "fantasy" | "fantasy-matchups")) {
        page = page.child(hero(s, &games, f));
    }
    if let Some(setup) = &s.setup {
        return page.child(predictions::setup(s, setup, f).unwrap_or_else(|| shared::setup_card(s, setup, k)));
    }
    page = page.children(super::accounts::view::lapsed(s, &s.scope, k));
    page = page.children(super::following::prompt(s, k));
    page = page.child(board(s, &games, f).on_visible(|s: &mut State, on, _: &mut rune::Tx| {
        // Under another screen nothing is visible; the header stays as it was.
        if !s.phone.nav.can_pop() {
            s.phone.board_gone = !on;
        }
    }));
    if let Some(n) = predictions::narrowed(s, k).or_else(|| shared::narrowed_strip(s, k)) {
        page = page.child(n);
    }
    if s.selected.is_none() && s.view.narrow.is_none() {
        page = page.children(outlook::bar(s, f));
    }
    if outlook::showing(s) {
        return outlook::board(s, f, page);
    }
    if s.scope == "predictions" && s.view.narrow.is_none() {
        page = page.children(predictions::banner(s, f));
    }
    feed(s, f, page)
}

/// What went wrong and why, with a key that tries again (it also tries by itself).
fn trouble(what: &str, why: &str, trying: bool, k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(wrapping(what.to_string()).font(TEXT_SM_SEMI).color(k.fg))
        .child(wrapping(why.to_string()).font(TEXT_XS).color(k.muted));
    let r = well(row(), k).key("error").role("alert").w_full().min_w(0.0).gap(12.0).center_y().px(14.0).py(12.0).radius(18.0).child(words);
    if trying {
        return r.child(label("Trying…", k));
    }
    r.child(nav::small_key("error-retry", "Try again", k).on_press(super::try_again))
}

// ---------------------------------------------------------------- The hero

/// A tab's headline: its label row, one big figure, what's beside it and under it.
struct Headline {
    kicker: String,
    figure: String,
    unit: String,
    aside: Option<(String, rune::Color)>,
    line: Option<String>,
    live: bool,
}

/// `heroHeadline` (LiveBoard.tsx).
fn headline(s: &State, games: &[&GameSummary], k: Sig) -> Headline {
    let plain = |kicker: &str, figure: String| Headline {
        kicker: kicker.into(),
        figure,
        unit: String::new(),
        aside: None,
        line: None,
        live: false,
    };
    if s.scope == "predictions" {
        let Some((p, _)) = s.preds.ready() else { return plain("Predictions", "—".into()) };
        let open: Vec<_> = p.predictions.iter().filter(|p| p.status == "open").collect();
        let staked: f64 = open.iter().map(|p| p.cost).sum();
        let most: f64 = open.iter().map(|p| p.most()).sum();
        let priced: Vec<_> = open.iter().filter_map(|p| p.value.map(|v| (v, p.cost))).collect();
        let mut h = plain("Predictions", money(staked));
        h.line = Some(format!("{} open · max {} · staked {}", open.len(), money(most), money(staked)));
        h.aside = Some(("staked".into(), k.muted));
        if !priced.is_empty() {
            let worth: f64 = priced.iter().map(|p| p.0).sum();
            let up = worth - priced.iter().map(|p| p.1).sum::<f64>();
            h.figure = money(worth);
            if let Some(age) = crate::api::accounts::oldest_price(open.iter().copied(), chrono::Utc::now()) {
                h.line = h.line.map(|l| format!("{l} · prices {age}"));
            }
            h.aside = Some((
                signed(up),
                if up > 0.0 {
                    k.gain
                } else if up < 0.0 {
                    k.negative
                } else {
                    k.muted
                },
            ));
        }
        return h;
    }
    if s.scope == "fantasy" {
        let Some(fan) = s.fantasy.ready() else { return plain("Fantasy", "—".into()) };
        let all: Vec<_> = fan.leagues.iter().filter_map(|l| l.matchup.as_ref().map(|m| (l, m))).collect();
        if let [(l, m)] = all[..] {
            use crate::ui::matchup::{record_text, score_text, tally};
            let theirs = m.opponent.as_ref();
            let mut h = plain(
                "Fantasy",
                match &m.categories {
                    Some(c) => {
                        let (w, l, t) = tally(c);
                        record_text(w, l, t)
                    }
                    None => format!("{}–{}", score_text(m, m.mine.score), theirs.map_or("—".into(), |o| score_text(m, o.score))),
                },
            );
            h.aside = Some((
                match theirs {
                    None => "bye week".into(),
                    Some(o) if m.mine.score > o.score => format!("leading {}", o.abbrev),
                    Some(o) if m.mine.score < o.score => format!("trailing {}", o.abbrev),
                    Some(o) => format!("tied with {}", o.abbrev),
                },
                k.muted,
            ));
            h.line = Some(m.league_name.clone().unwrap_or_else(|| l.name.clone()));
            return h;
        }
        let ahead = all.iter().filter(|(_, m)| m.opponent.as_ref().is_none_or(|o| m.mine.score > o.score)).count();
        let mut h = plain("Fantasy", ahead.to_string());
        h.unit = format!("of {}", all.len());
        h.aside = Some(("leading".into(), k.muted));
        return h;
    }
    let live: Vec<&&GameSummary> = games.iter().filter(|g| is_live(g)).collect();
    let noun = plural(games.len() as f64, "game", "games");
    let kicker = match s.scope.as_str() {
        "following" => "Following".to_string(),
        "all" if s.view.is_today() => "Today".into(),
        "all" => tl::day_title(s.view.sports_day(), &s.view.today),
        _ => s.scope_league().map_or_else(|| s.scope.clone(), |l| l.label().to_string()),
    };
    if games.is_empty() && (s.view.day_loading || s.phone.ask.filling()) {
        return plain(&kicker, "—".into()); // not none: not here yet
    }
    let mut h = plain(&kicker, games.len().to_string());
    h.unit = noun.into();
    if !live.is_empty() {
        h.figure = live.len().to_string();
        h.unit = "live".into();
        h.live = true;
        h.aside = Some((format!("{} {noun}", games.len()), k.muted));
        if s.scope == "following" {
            let scores: Vec<String> = live
                .iter()
                .take(2)
                .map(|g| format!("{} {}–{} {}", g.away_team.abbreviation, num(g.score.away), num(g.score.home), g.home_team.abbreviation))
                .collect();
            h.line = Some(scores.join(" · "));
        }
    }
    h
}

fn hero(s: &State, games: &[&GameSummary], f: Frame) -> El {
    let k = f.k;
    let h = headline(s, games, k);
    let light = if h.live { led_lit(8.0) } else { icon(icons::scope(&s.scope), 14.0).color(k.muted) };
    let mut figure = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_end()
        .flex_wrap()
        .child(text(h.figure).key("hero-figure").font(num_style(52.0)).color(k.fg));
    if !h.unit.is_empty() {
        figure = figure
            .child(text(h.unit.to_uppercase()).font(TextStyle::new(14.0, 700.0).mono()).color(if h.live { k.fg } else { k.muted }).mb(9.0));
    }
    if let Some((t, c)) = h.aside {
        // Under the figure where there's no room beside it: an amount is never cut short.
        figure = figure.child(text(t).font(TEXT_SM_SEMI).color(c).truncate().max_w_full().min_w(0.0).ml(4.0).mb(8.0));
    }
    let mut p = panel(k)
        .key("hero")
        .px(16.0)
        .pt(14.0)
        .pb(16.0)
        .gap(10.0)
        .child({
            let r = row().w_full().gap(8.0).center_y().child(light).child(label(h.kicker, k));
            // Its own key is a finger tall; the row it's in isn't.
            let league = s.scopes.iter().flat_map(|sc| &sc.leagues).find(|l| l.scope == s.scope);
            let key = match league {
                Some(l) => Some(super::standings::way_in(l.league, k)),
                None if s.scope == "following" && s.setup.is_none() => Some(super::following::way_in(s, k)),
                None => None,
            };
            match key {
                Some(key) => r.child(el().w(0.0).grow(1.0)).child(key.my(-12.0).mr(-4.0)),
                None => r,
            }
        })
        .child(figure);
    if tl::is_games(&s.scope)
        && let Some(r) = filter_row(s, f)
    {
        p = p.child(r);
    } else if let Some(line) = h.line {
        // It breaks between its parts, not within one.
        let line = line.replace(' ', "\u{a0}").replace("\u{a0}·\u{a0}", "\u{a0}· ");
        p = p.child(label(line, k).wrap().min_w(0.0).w_full());
    }
    p
}

/// A chip among many: hairline, ink when it's the one, in a row tall enough for a finger.
pub fn chip(key: String, name: String, on: bool, mark: Option<El>, k: Sig) -> El {
    let mut r = row()
        .h(34.0)
        .px(11.0)
        .gap(6.0)
        .center_y()
        .radius(18.0)
        .fill(if on { k.fg } else { rune::Color::TRANSPARENT })
        .border(1.0, if on { k.fg } else { k.border });
    if let Some(m) = mark {
        r = r.child(m);
    }
    row()
        .key(key)
        .role("tab")
        .label(name.clone())
        .checked(on)
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .child(r.child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(if on { k.bg } else { k.fg })))
}

/// Under Games: every one, the Viewer's Follows, then their Leagues in their order, scrolling to
/// the panel's edges.
fn filter_row(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let scopes = s.scopes.as_ref().filter(|sc| !sc.leagues.is_empty())?;
    let mut r = row().key("league-row").px(16.0).gap(6.0).role("tablist").label("Games shown");
    r = r.child(chip("league-all".into(), "All".into(), s.scope == "all", None, k).on_press(|s: &mut State| s.select_scope("all")));
    let on = s.scope == "following";
    let star = icon(&icons::FOLLOWS, 15.0).color(if on { k.bg } else { k.fg });
    // With nobody followed there's nothing to show: it's the way to follow someone.
    let follows = !s.account.follows.is_empty();
    r = r.child(chip("league-following".into(), if follows || on { "Following" } else { "Follow" }.into(), on, Some(star), k).on_press(
        move |s: &mut State| match follows {
            true => s.select_scope("following"),
            false => super::following::open_picker(s),
        },
    ));
    for l in &scopes.leagues {
        let scope = l.scope.clone();
        let mark = images::league_logo(l.league, 16.0);
        r = r.child(
            chip(format!("league-{}", l.scope.replace(':', "-")), l.label.clone(), s.scope == l.scope, Some(mark), k)
                .on_press(move |s: &mut State| s.select_scope(&scope)),
        );
    }
    r = r.child(
        chip("leagues-edit-row".into(), "Edit".into(), false, None, k)
            .role("button")
            .label("Edit Leagues")
            .on_press(|s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Settings, tx)),
    );
    Some(row().mx(-16.0).my(-5.0).child(r.scroll_x().w(0.0).grow(1.0)))
}

// ---------------------------------------------------------------- The board

/// The board: what's live as tiles two across (else what's next), the rest as chips. Under
/// Predictions and Fantasy, their cards in a rail.
fn board(s: &State, games: &[&GameSummary], f: Frame) -> El {
    let k = f.k;
    let page = col().key("board").w_full().min_w(0.0).gap(8.0);
    let cards = match s.scope.as_str() {
        "predictions" => predictions::board(s, f),
        "fantasy" => fantasy::board(s, f),
        _ => None,
    };
    if let Some(cards) = cards {
        return cards;
    }
    if games.is_empty() {
        return page;
    }
    let live: Vec<&GameSummary> = games.iter().copied().filter(|g| is_live(g)).collect();
    let mut tiles = live.clone();
    if live.is_empty() {
        // A quiet board: what's next, else what's just been, each with its line.
        tiles = games.iter().copied().filter(|g| g.status != "final").take(UPCOMING).collect();
        if tiles.is_empty() {
            tiles = games.iter().copied().take(FINISHED).collect();
        }
    }
    let title = if live.is_empty() { format!("Games · {}", games.len()) } else { format!("Live now · {}", live.len()) };
    let mut page = page.child(section_label(title, None, None, k));
    let (across, w) = tile_grid(f.width);
    for (i, pair) in tiles.chunks(across).enumerate() {
        let mut r = row().key(format!("tiles-{i}")).w_full().gap(8.0);
        for g in pair {
            r = r.child(tile(s, g, w, k));
        }
        page = page.child(r);
    }
    let rest: Vec<&GameSummary> = games.iter().copied().filter(|g| !tiles.iter().any(|t| t.id == g.id)).collect();
    if !rest.is_empty() {
        let mut chips = row().key("chips").px(16.0).gap(6.0);
        for g in rest {
            chips = chips.child(game_chip(g, k));
        }
        page = page.child(row().mx(-16.0).my(-4.0).child(chips.scroll_x().w(0.0).grow(1.0)));
    }
    page
}

/// Tiles across, and each one's width: two, unless large text leaves one too narrow for its
/// League and clock on a line.
fn tile_grid(width: f32) -> (usize, f32) {
    let two = (width - 32.0 - 8.0) / 2.0;
    if two >= 140.0 { (2, two) } else { (1, width - 32.0) }
}

/// The Viewer's Stakes in a Game, in `room` points: their names when all of them fit, else each
/// by its tab's icon, as the web's narrow tiles do. Never cut short.
pub fn stake_line(st: &[GameStake], room: f32, k: Sig) -> Option<El> {
    let names = stake_names(st).to_uppercase();
    if names.is_empty() {
        return None;
    }
    let mut r = row().w_full().h(14.0).center_y();
    // The label face is monospaced: 7.5 points a letter, spacing included.
    if names.chars().count() as f32 * 7.5 <= room {
        r = r.child(text(names).font(LABEL_3XS).color(k.muted));
    } else {
        r = r.gap(6.0);
        for s in st {
            let scope = match s {
                GameStake::Following => "following",
                GameStake::Prediction => "predictions",
                GameStake::Fantasy => "fantasy",
                GameStake::Other => continue,
            };
            r = r.child(icon(icons::scope(scope), 14.0).color(k.muted));
        }
    }
    Some(r)
}

fn stake_names(st: &[GameStake]) -> String {
    let names: Vec<&str> = st
        .iter()
        .filter_map(|g| match g {
            GameStake::Following => Some("Following"),
            GameStake::Prediction => Some("Prediction"),
            GameStake::Fantasy => Some("Fantasy"),
            GameStake::Other => None,
        })
        .collect();
    names.join(" · ")
}

/// A Game, two across: League and segment, each Team with its logo and score, the Viewer's Stakes, and the Game's line
/// along its foot.
fn tile(s: &State, g: &GameSummary, w: f32, k: Sig) -> El {
    let live = is_live(g);
    let started = live || g.status == "final";
    let status = game_status(g);
    let mut head = row().w_full().h(15.0).gap(7.0).center_y();
    if live {
        head = head.child(led_lit(8.0));
    }
    head =
        head.child(label(g.league.label(), k)).child(el().w(0.0).grow(1.0)).child(label(status.clone(), k).truncate().shrink().min_w(0.0));
    let side = |n: usize, t: &TeamRef, mine: f64, theirs: f64| {
        let ink = if started && mine < theirs { k.muted } else { k.fg };
        let mut r = row()
            .w_full()
            .h(28.0)
            .gap(7.0)
            .center_y()
            .child(images::team_logo(t, 20.0))
            .child(text(t.abbreviation.clone()).font(TEXT_SM_SEMI).color(ink).truncate().w(0.0).grow(1.0).min_w(0.0));
        if started {
            r = r.child(stage::figure(&format!("tile-{}-{n}", g.id), num(mine), num_style(26.0), ink, k));
        }
        r
    };
    let stakes = stake_names(game_stakes(g));
    let line = stake_line(game_stakes(g), w - 24.0, k);
    let mut said =
        format!("{} {}, {} {}, {status}", g.away_team.abbreviation, num(g.score.away), g.home_team.abbreviation, num(g.score.home));
    let ground = k.glass.map_or(k.surface, |g| g.bottom);
    let drawing = stage::tile(s, g, [w, TILE_H], ground, k);
    let words = stage::tile_words(g);
    if !words.is_empty() {
        said.push_str(&format!(". {words}"));
    }
    if !stakes.is_empty() {
        said.push_str(&format!(". {stakes}"));
    }
    let mut t = panel(k)
        .key(format!("tile-{}", g.id))
        .role("button")
        .label(said)
        .focusable(true)
        .w(w)
        .h(TILE_H)
        .clip_rounded(18.0)
        .px(12.0)
        .pt(12.0)
        .gap(3.0)
        .press_scale(0.98)
        .child(drawing)
        .child(head)
        .child(side(0, &g.away_team, g.score.away, g.score.home))
        .child(side(1, &g.home_team, g.score.home, g.score.away));
    if let Some(l) = line {
        t = t.child(l);
    }
    let id = g.id.clone();
    t.on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Game(id.clone()), tx))
}

/// A Game not on now, small: "LAL @ DEN 9:30 PM", or its final score.
fn game_chip(g: &GameSummary, k: Sig) -> El {
    let (a, h) = (&g.away_team, &g.home_team);
    let teams = if g.status == "final" || is_live(g) {
        format!("{} {} · {} {}", a.abbreviation, num(g.score.away), h.abbreviation, num(g.score.home))
    } else {
        format!("{} @ {}", a.abbreviation, h.abbreviation)
    };
    let status = game_status(g);
    let id = g.id.clone();
    row()
        .key(format!("chip-{}", g.id))
        .role("button")
        .label(format!("{teams}, {status}"))
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .child(
            row()
                .h(34.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(18.0)
                .fill(k.surface)
                .border(1.0, k.border)
                .child(images::team_logo(a, 16.0))
                .child(text(teams).font(TEXT_XS_SEMI.features("\"tnum\"")).color(k.fg))
                .child(images::team_logo(h, 16.0))
                .child(text(status).font(LABEL_3XS).color(k.muted)),
        )
        .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Game(id.clone()), tx))
}

/// The board's scores, pinned under the header once it has scrolled away.
pub fn ticker(s: &State, f: Frame) -> El {
    let games = s.board_games();
    let live: Vec<&GameSummary> = games.iter().copied().filter(|g| is_live(g)).collect();
    let mut r = row().key("ticker").px(16.0).gap(6.0).role("list").label("Scores");
    for g in if live.is_empty() { games } else { live } {
        r = r.child(game_chip(g, f.k));
    }
    row().w_full().child(r.scroll_x().w(0.0).grow(1.0))
}

/// The last 30 Sports Days, today first.
pub fn day_strip(s: &State, f: Frame) -> El {
    let k = f.k;
    let mut r = row().key("day-strip").px(16.0).pb(6.0).gap(6.0).role("tablist").label("Sports Day");
    let mut days = tl::picker_days(&s.view.today);
    days.sort_by(|a, b| b.cmp(a));
    for d in days {
        let on = d == s.view.sports_day();
        let pick = d.clone();
        r = r.child(chip(format!("day-{d}"), tl::day_chip(&d, &s.view.today), on, None, k).on_press(move |s: &mut State| {
            s.select_day(Some(pick.clone()));
            s.view.day_picker = false;
        }));
    }
    row().w_full().child(r.scroll_x().w(0.0).grow(1.0))
}

// ---------------------------------------------------------------- The feed

/// Plays in display order as chat (chat.ts `buildChat`): consecutive ones by one Team in one Game
/// together; a Milestone, or a Play with no Team, alone.
pub fn clusters<'a>(items: &[&'a TimelineItem]) -> Vec<Vec<&'a TimelineItem>> {
    let alone = |it: &TimelineItem| it.kind == ItemKind::Milestone || it.side.is_none();
    let mut out: Vec<Vec<&TimelineItem>> = vec![];
    for it in items {
        match out.last_mut() {
            Some(c) if !alone(it) && !alone(c[0]) && c[0].game_id == it.game_id && c[0].side == it.side => c.push(it),
            _ => out.push(vec![it]),
        }
    }
    out
}

fn feed(s: &State, f: Frame, mut page: El) -> El {
    let k = f.k;
    if s.selected.is_none()
        && s.view.narrow.is_none()
        && let Some(c) = shared::catch_up_card(s, false, k)
    {
        page = page.child(c);
    }
    if let Some(t) = in_progress(s, k) {
        page = page.child(t);
    }
    let shown = s.shown();
    if shown.is_empty() {
        let loading =
            s.page_loading || s.view.day_loading || s.phone.ask.filling() || (s.conn == crate::live::Conn::Connecting && s.view.is_today());
        let msg = if loading {
            "Loading…"
        } else if s.view.highlights && !s.tl.items.is_empty() {
            "No highlights yet."
        } else if !s.view.is_today() && s.tl.games.is_empty() {
            "Nothing on this Sports Day."
        } else if !s.view.is_today() {
            "No Plays."
        } else {
            "No Plays yet."
        };
        page = page
            .child(well(wrapping(msg).key("empty").role("status").font(TEXT_SM).color(k.muted), k).w_full().px(16.0).py(28.0).radius(18.0));
    }
    let today = s.view.is_today();
    let read = s.account.read_at.as_deref().filter(|_| today);
    let mut plays = col().key("plays").w_full().min_w(0.0).gap(14.0).role("list").label("Plays");
    let mut divided = read.is_none();
    for (i, c) in clusters(&shown).into_iter().enumerate() {
        // Above the first Play the Read Marker had already covered.
        if !divided && read.is_some_and(|r| c[0].occurred_at.as_str() <= r) {
            divided = true;
            if i > 0 {
                plays = plays.child(read_divider(k));
            }
        }
        plays = plays.child(cluster(s, &c, today, false, f));
    }
    page = page.child(plays);
    if s.selected.is_none() { page.child(row().w_full().center().child(shared::older(s, k))) } else { page }
}

// ---------------------------------------------------------------- What's live

/// Who is "typing" in a live Game, and what's said of it (chat.ts `typingFor`); None without a Situation.
pub fn typing(g: &GameSummary) -> Option<(Option<Side>, String)> {
    let sit = g.situation.as_ref().filter(|_| g.status == "live")?;
    let label = sit.segment_label.clone();
    let side_of = |abbr: &str| match abbr {
        a if a == g.home_team.abbreviation => Some(Side::Home),
        a if a == g.away_team.abbreviation => Some(Side::Away),
        _ => None,
    };
    Some(match sit.detail.as_deref() {
        Some(SituationDetail::Mlb(m)) => {
            let side = if label.starts_with("Top") {
                Some(Side::Away)
            } else if label.starts_with("Bot") {
                Some(Side::Home)
            } else {
                None
            };
            let on: Vec<&str> =
                [(m.on_first, "1st"), (m.on_second, "2nd"), (m.on_third, "3rd")].iter().filter(|b| b.0).map(|b| b.1).collect();
            let mut said = vec![label, format!("{} out", num(m.outs.unwrap_or(0.0)))];
            if !on.is_empty() {
                said.push(format!("on {}", on.join(" & ")));
            }
            said.extend(m.batter.as_ref().map(|b| format!("{b} up")));
            (side, said.join(" · "))
        }
        Some(SituationDetail::Nfl(d) | SituationDetail::Cfb(d)) => {
            let said: Vec<String> = d.down_distance.clone().into_iter().chain([label]).collect();
            (d.possession.as_deref().and_then(side_of), said.join(" · "))
        }
        Some(SituationDetail::Nhl(h)) => (None, [Some(label), h.strength.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")),
        _ => (None, label),
    })
}

/// Today's Games with a Play in progress, in the board's order.
fn typing_games(s: &State) -> Vec<(&GameSummary, Option<Side>, String)> {
    if !s.view.is_today() {
        return vec![];
    }
    s.board_games()
        .into_iter()
        .filter(|g| s.selected.as_ref().is_none_or(|id| *id == g.id))
        .filter_map(|g| typing(g).map(|(side, said)| (g, side, said)))
        .collect()
}

fn team_of(g: &GameSummary, side: Option<Side>) -> Option<&TeamRef> {
    side.map(|x| if x == Side::Home { &g.home_team } else { &g.away_team })
}

/// Three dots taking turns: a Play in progress (ChatParts.tsx `TypingDots`).
fn dots(k: Sig) -> El {
    let mut r = row()
        .role("img")
        .label("Play in progress")
        .size(56.0, 33.0)
        .center()
        .gap(4.0)
        .corners([18.0, 18.0, 18.0, 12.0])
        .fill(if k.dark { rgb(0x1d1d1d) } else { rgb(0xf5f4ef) })
        .border(1.0, if k.dark { rgb(0x2a2a2a) } else { rgb(0xd6d5ce) })
        .shadow(1.0, 0.0, k.highlight);
    for i in 0..3 {
        // The web's keyframes: dim, bright at 40%, dim from 80%, each dot a fifth of a second later.
        r = r.child(el().size(7.0, 7.0).radius(3.5).fill(k.fg).looping(LoopSpec::cycle(Cycle {
            period: 1.4,
            phase: i as f32 / 7.0,
            stops: &[(0.0, 0.25), (0.4, 1.0), (0.8, 0.25), (1.0, 0.25)],
            still: 0.6,
            fps: 20.0,
        })));
    }
    r
}

/// One line and the dots, beside an avatar 32 points across.
fn typing_bubble(avatar: El, who: String, said: String, right: bool, k: Sig) -> El {
    let line = row()
        .w_full()
        .px(4.0)
        .child(text(who).font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {said}")).font(LABEL_3XS).color(k.muted).truncate().shrink().min_w(0.0));
    let words = col().w(0.0).grow(1.0).min_w(0.0).gap(4.0);
    let r = row().w_full().min_w(0.0).gap(8.0).items_end();
    if right {
        r.child(words.items_end().child(line.justify_end()).child(dots(k))).child(avatar)
    } else {
        r.child(avatar).child(words.items_start().child(line).child(dots(k)))
    }
}

/// A Play in progress; `focused` in its own Game's screen, where the home Team is on the right.
pub fn typing_row(g: &GameSummary, side: Option<Side>, said: String, focused: bool, k: Sig) -> El {
    let team = team_of(g, side);
    let who = team.map_or_else(|| format!("{} @ {}", g.away_team.abbreviation, g.home_team.abbreviation), |t| t.abbreviation.clone());
    let right = focused && side == Some(Side::Home);
    let r = typing_bubble(images::team_avatar(team, g.league, 32.0, k), who, said.clone(), right, k)
        .key(format!("typing-{}", g.id))
        .label(format!("{} @ {}, {said}", g.away_team.abbreviation, g.home_team.abbreviation));
    if focused {
        return r;
    }
    let id = g.id.clone();
    r.role("button")
        .focusable(true)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Game(id.clone()), tx))
}

/// Over the Plays: the one live Game as a bubble being typed, or several as one that lists them
/// (FeedRows.tsx `TypingRow`, `TypingSummary`).
fn in_progress(s: &State, k: Sig) -> Option<El> {
    let mut live = typing_games(s);
    if live.len() < 2 {
        return live.pop().map(|(g, side, said)| typing_row(g, side, said, false, k));
    }
    // Up to three avatars, stepped so the stack is one avatar's size.
    let shown = live.len().min(3);
    let mut stack = el().size(32.0, 32.0);
    for i in (0..shown).rev() {
        let (g, side, _) = &live[i];
        let at = (shown - 1 - i) as f32 * 4.0;
        let ring = el().absolute(at - 2.0, at - 2.0).size(28.0, 28.0).radius(14.0).center().fill(k.bg);
        stack = stack.child(ring.child(images::team_avatar(team_of(g, *side), g.league, 24.0, k)));
    }
    let which: Vec<String> = live.iter().map(|(g, ..)| format!("{}–{}", g.away_team.abbreviation, g.home_team.abbreviation)).collect();
    Some(
        typing_bubble(stack, format!("{} games live", live.len()), which.join(", "), false, k)
            .key("typing-all")
            .role("button")
            .label(format!("{} games in progress. Show them", live.len()))
            .focusable(true)
            .press_scale(0.98)
            .on_press(|s: &mut State| s.phone.live_list = true),
    )
}

/// The sheet of what's live: a tap opens that Game, as its tile does.
pub fn live_list(s: &State, f: Frame) -> El {
    let live = typing_games(s);
    let title = text(format!("Live now · {}", live.len())).font(TITLE).color(f.k.fg);
    let mut list = col().key("live-rows").w_full().gap(12.0).pb(4.0);
    for (g, side, said) in live {
        list = list.child(typing_row(g, side, said, false, f.k));
    }
    col().w_full().gap(12.0).child(title).child(col().w_full().max_h(f.height * 0.6).child(list).scroll(ScrollSpec::default()))
}

/// What happened since the Viewer looked: the Finals, then the key Plays, newest first
/// (timeline/CatchUp.tsx `CatchUpSheet`). Opening anything closes it.
pub fn catch_up(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let c = s.catch_up().filter(|_| s.view.catchup_open)?;
    let games = if c.game_count == 1 { "game" } else { "games" };
    let sums = wrapping(format!("{} new across {} {games} · {}", c.new_count, c.game_count, c.line())).font(TEXT_SM).color(k.muted);
    let head = col().w_full().gap(2.0).child(text("Catch up").font(TITLE).color(k.fg)).child(sums);
    let mut list = col().key("catch-up-rows").w_full().min_w(0.0).gap(20.0).pb(4.0);
    if !c.finals.is_empty() {
        let mut finals = col().w_full().min_w(0.0).gap(4.0).child(label("Finals", k));
        for it in &c.finals {
            finals = finals.child(milestone(it, false, k).key(format!("final-{}", it.id)).label(shared::item_label(it)));
        }
        list = list.child(finals);
    }
    if !c.key_plays.is_empty() {
        let mut plays = col().w_full().min_w(0.0).gap(12.0).child(label("Key plays", k));
        for it in &c.key_plays {
            plays = plays.child(key_play(it, f));
        }
        list = list.child(plays);
    }
    // Out to the screen's edges, so nothing is cut short of them.
    let list = col()
        .key("catch-up-scroll")
        .w(f.width)
        .mx(-16.0)
        .mb(-(f.bottom + 16.0))
        .max_h(f.height * 0.66 + f.bottom + 16.0)
        .child(col().w_full().px(16.0).pb(f.bottom + 16.0).child(list))
        .scroll(ScrollSpec::default());
    Some(super::sheet("catch-up", "Catch up", f, col().w_full().gap(16.0).child(head).child(list), |s| s.view.catchup_open = false))
}

/// A Play out of its Timeline: which Game it was in, over its bubble.
fn key_play(it: &TimelineItem, f: Frame) -> El {
    let k = f.k;
    let w = (f.width - 72.0).min(300.0);
    let team = match it.side {
        Some(Side::Home) => Some(&it.home_team),
        Some(Side::Away) => Some(&it.away_team),
        None => None,
    };
    let game = format!("{} @ {}", it.away_team.abbreviation, it.home_team.abbreviation);
    let line = row()
        .px(4.0)
        .child(text(game).font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {}", it.segment_label)).font(LABEL_3XS).color(k.muted));
    let id = it.id.clone();
    let play = with_mark(bubble(it, w, k), it, w, false, k)
        .key(format!("key-play-{}", it.id))
        .role("button")
        .label(spoken(it))
        .focusable(true)
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Play(id.clone()), tx));
    let said = col().w(0.0).grow(1.0).min_w(0.0).gap(4.0).items_start().child(line).child(play);
    row().w_full().min_w(0.0).gap(8.0).items_end().child(avatar(team, it.league, k)).child(said)
}

fn read_divider(k: Sig) -> El {
    let line = || el().h(1.0).w(0.0).grow(1.0).fill(k.live);
    row()
        .key("read-marker")
        .role("separator")
        .label("New since you looked")
        .w_full()
        .gap(10.0)
        .center_y()
        .child(line())
        .child(text("NEW SINCE YOU LOOKED").font(LABEL_3XS_BOLD).color(k.live))
        .child(line())
}

/// A cluster's Plays, with each run of two or more Routine ones together (chat.ts `foldRoutine`).
fn folds<'a>(items: &[&'a TimelineItem]) -> Vec<Vec<&'a TimelineItem>> {
    let quiet = |it: &TimelineItem| it.kind == ItemKind::Play && it.significance == Some(Significance::Routine);
    let mut out: Vec<Vec<&TimelineItem>> = vec![];
    for it in items {
        match out.last_mut() {
            Some(run) if quiet(it) && quiet(run[0]) => run.push(it),
            _ => out.push(vec![it]),
        }
    }
    out
}

fn acting(it: &TimelineItem) -> &TeamRef {
    if it.side == Some(Side::Home) { &it.home_team } else { &it.away_team }
}

/// `.team-tint` over ChatParts.tsx's `tintStyle`: a bubble's fill and edge in its Team's color.
fn tint(it: &TimelineItem, k: Sig) -> (rune::Color, rune::Color) {
    let (bubble, edge) = if k.dark { (rgb(0x1d1d1d), rgb(0x2a2a2a)) } else { (rgb(0xf5f4ef), rgb(0xd6d5ce)) };
    if acting(it).colors.is_none() {
        return (bubble, edge);
    }
    let c = srgb_mix(bubble, team_color(acting(it)), if k.dark { 0.2 } else { 0.5 });
    if k.dark { (srgb_mix(bubble, c, 0.5), srgb_mix(bubble, c, 0.7)) } else { (srgb_mix(bubble, c, 0.15), srgb_mix(edge, c, 0.36)) }
}

/// "+3 plays", and the first of them: a tap opens the run in place.
fn fold(run: &[&TimelineItem], w: f32, k: Sig) -> El {
    let first = run[0];
    let (fill, edge) = tint(first, k);
    let id = first.id.clone();
    let n = format!("+{} plays", run.len());
    let line = play_text::clean(&first.description, first.league);
    row()
        .key(format!("fold-{}", first.id))
        .role("button")
        .label(format!("{n}. {line}"))
        .focusable(true)
        .max_w(w)
        .min_w(0.0)
        .h(TOUCH)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .radius(12.0)
        .fill(fill)
        .border(1.0, edge)
        .border_dash(3.0, 3.0)
        .press_scale(0.98)
        .child(text(n.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg))
        .child(text(line).font(TEXT_SM).color(k.muted).truncate().shrink().min_w(0.0))
        .on_press(move |s: &mut State| {
            s.phone.unfolded.insert(id.clone());
        })
}

/// One Play: a Scoring Play or Overturn as the Mac's card, anything else in the web's words and
/// colors (ChatParts.tsx `PlayBubble`).
pub fn bubble(it: &TimelineItem, w: f32, k: Sig) -> El {
    if it.significance == Some(Significance::Scoring) || it.kind == ItemKind::Overturn {
        // The headline already says what the typed detail would.
        let plain =
            TimelineItem { detail: None, revised_at: None, description: play_text::clean(&it.description, it.league), ..it.clone() };
        return shared::play_card(&plain, k, false, |words, ink| play_text::on_card(words, &plain, ink));
    }
    let mut line = match &it.headline {
        Some(h) if it.significance == Some(Significance::Notable) && !h.is_empty() => format!("{h}. "),
        _ => String::new(),
    };
    let mut spans = vec![];
    if !line.is_empty() {
        spans.push(rune::Span { color: Some(k.notable), ..rune::Span::new(0, line.len()).weight(700.0) });
    }
    let (said, styles, names) = play_text::styled(it, line.len(), tint(it, k).0, k);
    line.push_str(&said);
    spans.extend(styles);
    let struck = it.status == ItemStatus::Overturned;
    let end = line.len();
    let mut words = names(wrapping(line).font(BODY).color(k.fg).spans(spans));
    if struck {
        words = words.strike(0, end, None);
    }
    let (fill, edge) = tint(it, k);
    let b = el().max_w(w).min_w(0.0).px(14.0).py(10.0).radius(18.0).fill(fill).border(1.0, edge).shadow(1.0, 0.0, k.highlight).child(words);
    if struck { b.opacity(0.6) } else { b }
}

/// A Revision worth a mark: one that changed the points, the result, the yards or who made the Play.
/// An Overturned one says so already.
pub fn revised(it: &TimelineItem) -> bool {
    !it.revised_facts.is_empty() && it.status == ItemStatus::Active
}

/// A bubble, with an editor's change bar just past its far edge when it was `revised`: on the page,
/// not the Team's tint, and out of the layout.
pub fn with_mark(bubble: El, it: &TimelineItem, w: f32, right: bool, k: Sig) -> El {
    if !revised(it) {
        return bubble;
    }
    let bar = el().key("revised").size(3.0, 16.0).radius(1.5).fill(k.muted);
    let over = row().absolute(0.0, 0.0).w_full().h_full().center_y();
    let over = if right { over.child(bar.ml(-7.0)) } else { over.justify_end().child(bar.mr(-7.0)) };
    let c = col().max_w(w).min_w(0.0);
    (if right { c.items_end() } else { c.items_start() }).child(bubble).child(over)
}

/// What VoiceOver says for a Play.
pub fn spoken(it: &TimelineItem) -> String {
    let said = shared::item_label(it);
    if revised(it) { format!("{said}. Revised") } else { said }
}

/// A Game Milestone between the Plays (ChatParts.tsx `Notice`): a pill in the middle, which on the
/// Timeline says whose League it is and opens its Game.
fn milestone(it: &TimelineItem, focused: bool, k: Sig) -> El {
    let end = it.description.len();
    let said = format!("{} · {}", it.description, ago(&it.occurred_at));
    let spans = vec![rune::Span::new(0, end).weight(600.0)];
    let ink = if it.play_type.is_none() && it.milestone.as_deref() == Some("final") { k.fg } else { k.muted };
    let words = wrapping(said).font(TEXT_XS).color(ink).spans(spans).align(rune::Align::Center);
    let mut pill = well(row(), k).max_w(320.0).min_w(0.0).gap(6.0).center_y().px(12.0).py(6.0).radius(14.0);
    if !focused {
        pill = pill.child(images::league_logo(it.league, 16.0));
    }
    let r = row().w_full().min_h(TOUCH).my(-6.0).center().transition(rune::Transition::offset(0.0, -28.0)).child(pill.child(words));
    if focused {
        return r.role("listitem");
    }
    let id = it.game_id.clone();
    r.role("button").focusable(true).on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Game(id.clone()), tx))
}

/// The acting Team's avatar, in a finger's reach: a tap opens the Team.
pub fn avatar(team: Option<&TeamRef>, league: crate::api::League, k: Sig) -> El {
    let face = images::team_avatar(team, league, 32.0, k);
    let Some(t) = team else { return face };
    let id = t.id.clone();
    let reach = el()
        .key("team-avatar")
        .role("button")
        .label(format!("{} team", t.name.clone().unwrap_or_else(|| t.abbreviation.clone())))
        .focusable(true)
        .absolute(-6.0, -6.0)
        .size(TOUCH, TOUCH)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Team(id.clone()), tx));
    el().size(32.0, 32.0).child(face).child(reach)
}

/// One Team's Plays in a row: its avatar at the foot, one label line, then a bubble each.
/// `focused` in its own Game's screen, where the home Team answers from the right.
pub fn cluster(s: &State, items: &[&TimelineItem], today: bool, focused: bool, f: Frame) -> El {
    let k = f.k;
    let lead = items[0];
    let right = focused && lead.side == Some(Side::Home);
    // A bubble's widest: what the avatar and the margins leave, up to the web's 300.
    let w = (f.width - 72.0).min(300.0);
    // Seen: the Read Marker moves up to it. Only today's Timeline moves it.
    let seen = |e: El, it: &TimelineItem| {
        let at = it.occurred_at.clone();
        if today {
            e.on_visible(move |s: &mut State, on, tx| {
                if on {
                    s.saw(&at, Some(tx));
                }
            })
        } else {
            e
        }
    };
    if lead.kind == ItemKind::Milestone {
        return seen(milestone(lead, focused, k).key(item_key(&lead.id)).label(shared::item_label(lead)), lead);
    }
    let team = match lead.side {
        Some(Side::Home) => Some(&lead.home_team),
        Some(Side::Away) => Some(&lead.away_team),
        None => None,
    };
    let name = team.map_or_else(|| lead.league.label().to_string(), |t| t.abbreviation.clone());
    let mut line = row()
        .px(4.0)
        .child(text(name).font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {} · {}", lead.segment_label, ago(&lead.occurred_at))).font(LABEL_3XS).color(k.muted));
    if !focused {
        // The label line opens its Game, as the web's does.
        let id = lead.game_id.clone();
        line = line
            .key(format!("game-of-{}", lead.id))
            .role("button")
            .label(format!("Open the {} at {} game", lead.away_team.abbreviation, lead.home_team.abbreviation))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Game(id.clone()), tx));
    }
    let mut stack = col().gap(4.0).w(0.0).grow(1.0).min_w(0.0);
    stack = if right { stack.items_end() } else { stack.items_start() };
    stack = stack.child(line);
    for run in folds(items) {
        let first = run[0];
        if run.len() > 1 && !s.phone.unfolded.contains(&first.id) {
            stack = stack.child(seen(fold(&run, w, k), first));
            continue;
        }
        for it in run {
            let id = it.id.clone();
            let mut b = col().key(item_key(&it.id)).max_w(w).min_w(0.0).gap(4.0);
            b = if right { b.items_end() } else { b.items_start() };
            b = b.child(
                react::holds(with_mark(bubble(it, w, k), it, w, right, k), it)
                    .key(format!("play-{}", it.id))
                    .role("button")
                    .label(spoken(it))
                    .focusable(true)
                    .press_scale(0.98)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| nav::open(s, Page::Play(id.clone()), tx)),
            );
            b = b.children(react::pills(s, it, k));
            // A Game's own copy may not have been read for the Viewer; the Timeline's was.
            let staked = if it.stakes.is_none() { s.tl.items.get(&it.id).unwrap_or(it) } else { it };
            if let Some(tags) = shared::stake_tags(staked, k) {
                b = b.child(tags);
            }
            stack = stack.child(seen(b, it));
        }
    }
    let r =
        row().key(format!("cluster-{}", lead.id)).w_full().min_w(0.0).gap(8.0).items_end().transition(rune::Transition::offset(0.0, -28.0));
    let avatar = avatar(team, lead.league, k);
    if right { r.child(stack).child(avatar) } else { r.child(avatar).child(stack) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_teams_plays_in_a_row_share_an_avatar() {
        let s = State::demo(crate::config::Config::from_env());
        let all = s.shown();
        let mut a = all.iter().find(|i| i.side.is_some() && i.kind != ItemKind::Milestone).map(|i| (*i).clone()).expect("a Play");
        a.id = "a".into();
        let b = TimelineItem { id: "b".into(), ..a.clone() };
        let other = TimelineItem { id: "c".into(), game_id: "another".into(), ..a.clone() };
        let quiet = TimelineItem { id: "d".into(), side: None, ..other.clone() };
        let ids: Vec<Vec<&str>> =
            clusters(&[&a, &b, &other, &quiet, &quiet]).iter().map(|c| c.iter().map(|i| i.id.as_str()).collect()).collect();
        assert_eq!(ids, [vec!["a", "b"], vec!["c"], vec!["d"], vec!["d"]]);
    }

    /// Every Team's names on every bubble they can be in, its own tint or another's: 4.5:1 or more
    /// in both themes, a tackler's quieter one too, and only what fell short is changed.
    #[test]
    fn every_teams_names_can_be_read() {
        let table = regex_lite::Regex::new(r"'(\w+):([^']+)': \['#(\w{6})', '#(\w{6})'\]").unwrap();
        let src = include_str!("../../../src/lib/brand/teamColors.ts");
        let teams: Vec<(String, String, crate::api::Colors)> = table
            .captures_iter(src)
            .map(|c| {
                let colors = crate::api::Colors { primary: format!("#{}", &c[3]), secondary: format!("#{}", &c[4]) };
                (c[1].to_string(), c[2].to_string(), colors)
            })
            .collect();
        assert!(teams.len() > 200, "{}", teams.len());
        let hue = |c: rune::Color| {
            let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
            let v = [c.r, c.g, c.b];
            (max - min > 0.02).then(|| (v.iter().position(|x| *x == max), v.iter().position(|x| *x == min)))
        };
        let s = State::demo(crate::config::Config::from_env());
        let it = s.shown().into_iter().find(|i| i.side.is_some()).expect("a Play").clone();
        for dark in [false, true] {
            let k = crate::phone::look::sig(dark);
            let mut lifted = vec![];
            for (league, name, colors) in &teams {
                let ink = team_ink(Some(colors), k).unwrap();
                for (_, _, other) in teams.iter().filter(|t| t.0 == *league) {
                    let mut it = it.clone();
                    it.away_team.colors = Some(other.clone());
                    it.home_team.colors = Some(other.clone());
                    for on in [tint(&it, k).0, k.surface] {
                        for quiet in [false, true] {
                            let was = if quiet { srgb_mix(on, ink, 0.8) } else { ink };
                            let now = readable(was, on);
                            assert!(contrast(now, on) >= 4.5, "{league} {name}, dark {dark}: {}", contrast(now, on));
                            assert!(contrast(was, on) < READABLE || now == was, "{name} was fine");
                            if let (Some(a), Some(b)) = (hue(was), hue(now)) {
                                assert_eq!(a, b, "{league} {name}, dark {dark}: another hue");
                            }
                            if !quiet && contrast(was, on) < 4.5 && other.primary == colors.primary && !lifted.contains(&name) {
                                lifted.push(name);
                            }
                        }
                    }
                }
            }
            println!("dark {dark}: {} of {} lifted: {lifted:?}", lifted.len(), teams.len());
        }
    }

    #[test]
    fn a_mark_is_for_a_revision_that_counts() {
        let s = State::demo(crate::config::Config::from_env());
        let it = s.shown().into_iter().find(|i| i.kind == ItemKind::Play).expect("a Play").clone();
        let of = |facts: &[&str], status| TimelineItem {
            significance: Some(Significance::Routine),
            status,
            revised_at: Some("2026-12-24T20:00:00Z".into()),
            revised_facts: facts.iter().map(|f| f.to_string()).collect(),
            ..it.clone()
        };
        assert!(revised(&of(&["yards"], ItemStatus::Active)));
        assert!(!revised(&of(&[], ItemStatus::Active)), "a tackler added, or an older server");
        assert!(!revised(&of(&["score"], ItemStatus::Overturned)));
        assert!(spoken(&of(&["yards"], ItemStatus::Active)).ends_with(". Revised"));
        assert!(!spoken(&of(&[], ItemStatus::Active)).contains("Revised"));
    }
}
