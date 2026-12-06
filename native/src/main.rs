//! Sportsline live Timeline, as a throwaway Rune spike. Hard-coded mock data, no network.
//! `cargo run --release` opens the window; debug builds take Rune's headless flags:
//! `cargo run -- --snap screenshots/timeline.png --scene default`.

use std::time::Duration;

use rune::tok::TextStyle;
use rune::{AppSpec, Color, Cx, El, ScrollSpec, Spring, Transition, Tx, col, el, row, text};

// ---------------------------------------------------------------- Signal tokens (docs/design)

/// Rune colours are linear-light; Sportsline's tokens are sRGB hex.
fn rgb(hex: u32) -> Color {
    let d = |v: u32| {
        let c = (v & 0xff) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: d(hex >> 16), g: d(hex >> 8), b: d(hex), a: 1.0 }
}

#[derive(Clone, Copy)]
struct Sig {
    bg: Color,
    surface: Color,
    well: Color,
    border: Color,
    fg: Color,
    muted: Color,
    live: Color, // orange text
    notable: Color,
    highlight: Color, // lit top edge
}

#[allow(non_snake_case)]
fn SIGNAL() -> Color { rgb(0xff4f00) }

fn sig(dark: bool) -> Sig {
    if dark {
        Sig {
            bg: rgb(0x111111),
            surface: rgb(0x1a1a1a),
            well: rgb(0x0b0b0b),
            border: rgb(0x262626),
            fg: rgb(0xecebe6),
            muted: rgb(0x8f8e88),
            live: rgb(0xff6a2b),
            notable: rgb(0xc4c3bd),
            highlight: Color::WHITE.alpha(0.06),
        }
    } else {
        Sig {
            bg: rgb(0xe9e8e3),
            surface: rgb(0xf5f4ef),
            well: rgb(0xdcdbd4),
            border: rgb(0xd6d5ce),
            fg: rgb(0x121212),
            muted: rgb(0x64635d),
            live: rgb(0xb33600),
            notable: rgb(0x3b3b38),
            highlight: Color::WHITE.alpha(0.8),
        }
    }
}

const LABEL: TextStyle = TextStyle::new(10.5, 700.0).mono().tracking(0.4);
const LABEL_LIGHT: TextStyle = TextStyle::new(10.5, 400.0).mono();
const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0);
const BODY_BOLD: TextStyle = TextStyle::new(15.0, 700.0).lh(20.0);
const SMALL: TextStyle = TextStyle::new(12.5, 400.0).lh(17.0);
const HEADLINE: TextStyle = TextStyle::new(22.0, 800.0).tracking(-0.4);
const NUM: TextStyle = TextStyle::new(34.0, 900.0).tracking(-1.0).features("\"tnum\"");
const NUM_SM: TextStyle = TextStyle::new(20.0, 900.0).tracking(-0.5).features("\"tnum\"");
const WORDMARK: TextStyle = TextStyle::new(17.0, 800.0).mono().tracking(2.0);

// ---------------------------------------------------------------- Domain (CONTEXT.md)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum League { Mlb, Nba, Nfl, Nhl }
const LEAGUES: [League; 4] = [League::Mlb, League::Nba, League::Nfl, League::Nhl];

impl League {
    fn label(self) -> &'static str {
        match self { League::Mlb => "MLB", League::Nba => "NBA", League::Nfl => "NFL", League::Nhl => "NHL" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Significance { Scoring, Notable, Routine }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    /// A Revision: keeps its place, marked "updated".
    Revised,
    /// The original Play an Overturn undid: stays visible, struck through.
    Overturned,
    /// The Overturn itself: a new item at the top.
    Overturn,
}

#[derive(Clone, Copy)]
struct Team { abbr: &'static str, color: u32 }

struct Game {
    id: &'static str,
    league: League,
    away: Team,
    home: Team,
    score: (u32, u32),
    status: &'static str,
    situation: &'static str,
}

#[derive(Clone)]
struct Play {
    id: u32,
    game: &'static str,
    home_side: bool,
    segment: &'static str,
    mins_ago: u32,
    sig: Significance,
    kind: Kind,
    lead: &'static str,     // Notable lead ("Turnover") or Scoring headline ("Home run")
    summary: &'static str,  // Scoring: short who-did-what
    desc: &'static str,
    score: (u32, u32),
}

const fn t(abbr: &'static str, color: u32) -> Team { Team { abbr, color } }

fn games() -> Vec<Game> {
    vec![
        Game { id: "nyy-bos", league: League::Mlb, away: t("NYY", 0x0c2340), home: t("BOS", 0xbd3039), score: (4, 5), status: "BOT 8", situation: "1 out · runner on 2nd · 2-1 count" },
        Game { id: "lad-sf", league: League::Mlb, away: t("LAD", 0x005a9c), home: t("SF", 0xfd5a1e), score: (2, 1), status: "TOP 6", situation: "0 out · bases empty" },
        Game { id: "bos-nyk", league: League::Nba, away: t("BOS", 0x007a33), home: t("NYK", 0xf58426), score: (101, 103), status: "Q4 2:31", situation: "NYK ball" },
        Game { id: "lal-den", league: League::Nba, away: t("LAL", 0x552583), home: t("DEN", 0x0e2240), score: (78, 84), status: "Q3 5:12", situation: "LAL ball" },
        Game { id: "kc-buf", league: League::Nfl, away: t("KC", 0xe31837), home: t("BUF", 0x00338d), score: (17, 20), status: "Q3 8:04", situation: "KC 2nd & 7 at BUF 34" },
        Game { id: "phi-dal", league: League::Nfl, away: t("PHI", 0x004c54), home: t("DAL", 0x041e42), score: (14, 7), status: "Q2 1:10", situation: "DAL 3rd & 2 at DAL 41" },
        Game { id: "col-vgk", league: League::Nhl, away: t("COL", 0x6f263d), home: t("VGK", 0xb4975a), score: (2, 2), status: "P2 11:40", situation: "Even strength" },
        Game { id: "tor-mtl", league: League::Nhl, away: t("TOR", 0x00205b), home: t("MTL", 0xaf1e2d), score: (3, 1), status: "P3 4:22", situation: "TOR power play 1:12" },
    ]
}

use Kind::*;
use Significance::*;

#[allow(clippy::too_many_arguments)]
fn p(id: u32, game: &'static str, home_side: bool, segment: &'static str, mins_ago: u32, sig: Significance,
     kind: Kind, lead: &'static str, summary: &'static str, desc: &'static str, score: (u32, u32)) -> Play {
    Play { id, game, home_side, segment, mins_ago, sig, kind, lead, summary, desc, score }
}

/// Newest first, as the Timeline shows them.
fn mock_plays() -> Vec<Play> {
    vec![
        p(20, "col-vgk", false, "P2 11:40", 0, Scoring, Overturn, "Overturned", "Eichel goal disallowed", "Goaltender interference on review: Eichel's goal is taken off the board.", (2, 2)),
        p(19, "bos-nyk", true, "Q4 2:31", 1, Scoring, Normal, "Go-ahead", "Brunson pull-up three", "Jalen Brunson 27' pull-up three pointer (31 PTS), assist Hart.", (101, 103)),
        p(18, "kc-buf", false, "Q3 8:04", 1, Routine, Normal, "", "", "P. Mahomes pass short right to T. Kelce to BUF 34 for 9 yards (T. Bernard).", (17, 20)),
        p(17, "nyy-bos", true, "BOT 8", 2, Notable, Normal, "Stolen base", "", "Jarren Duran steals 2nd base. Throw by Wells is late.", (4, 5)),
        p(16, "tor-mtl", false, "P3 4:22", 3, Notable, Normal, "Penalty", "", "Juraj Slafkovsky 2 min tripping on Mitch Marner. TOR power play.", (3, 1)),
        p(15, "col-vgk", true, "P2 12:02", 3, Scoring, Overturned, "Goal", "Eichel wrister, VGK lead", "Jack Eichel wrist shot from the slot (14), assists Marchessault, Theodore.", (2, 3)),
        p(14, "lal-den", true, "Q3 5:12", 4, Routine, Revised, "", "", "Nikola Jokic 3' hook shot (22 PTS). Rescored from a two-point jumper.", (78, 84)),
        p(13, "bos-nyk", false, "Q4 3:05", 4, Notable, Normal, "Lead change", "", "Jayson Tatum driving layup (29 PTS). BOS lead 101-100.", (101, 100)),
        p(12, "phi-dal", false, "Q2 1:10", 5, Scoring, Normal, "Touchdown", "Hurts 12-yd run", "Jalen Hurts right end for 12 yards, TOUCHDOWN. J. Elliott kick is good.", (14, 7)),
        p(11, "lad-sf", false, "TOP 6", 6, Scoring, Normal, "Home run", "Ohtani solo shot", "Shohei Ohtani homers (38) on a fly ball to right center field. 431 ft.", (2, 1)),
        p(10, "kc-buf", true, "Q3 9:30", 7, Notable, Normal, "Sack", "", "J. Allen sacked at BUF 28 for -6 yards (C. Jones). Fumble recovered by BUF.", (17, 20)),
        p(9, "nyy-bos", false, "TOP 8", 8, Routine, Normal, "", "", "Aaron Judge strikes out swinging. 3-2 count, 98 mph four-seam.", (4, 5)),
        p(8, "tor-mtl", false, "P3 6:48", 9, Scoring, Normal, "Goal", "Matthews snipe", "Auston Matthews wrist shot (41), assist Nylander. Power-play goal.", (3, 1)),
        p(7, "lal-den", false, "Q3 6:01", 10, Routine, Normal, "", "", "LeBron James defensive rebound.", (76, 82)),
        p(6, "bos-nyk", true, "Q4 4:40", 11, Routine, Revised, "", "", "Josh Hart offensive rebound. Previously credited to Mitchell Robinson.", (96, 98)),
        p(5, "phi-dal", true, "Q2 3:22", 12, Notable, Normal, "Interception", "", "D. Prescott pass deep left intended for C. Lamb INTERCEPTED by D. Slay at PHI 8.", (7, 7)),
        p(4, "col-vgk", false, "P2 15:10", 13, Routine, Normal, "", "", "Cale Makar shot blocked by Shea Theodore.", (2, 2)),
        p(3, "nyy-bos", true, "BOT 7", 15, Scoring, Normal, "Go-ahead", "Devers 2-run double", "Rafael Devers doubles to deep left. Duran and Story score.", (4, 5)),
        p(2, "lad-sf", true, "BOT 5", 17, Routine, Normal, "", "", "Matt Chapman grounds out, shortstop Betts to first baseman Freeman.", (1, 1)),
        p(1, "kc-buf", false, "Q3 11:02", 19, Routine, Normal, "", "", "I. Pacheco up the middle to KC 41 for 4 yards (M. Milano).", (17, 17)),
    ]
}

/// What the live timer posts, round-robin.
fn live_pool() -> Vec<Play> {
    vec![
        p(0, "tor-mtl", true, "P3 4:01", 0, Routine, Normal, "", "", "Nick Suzuki faceoff win in the TOR zone.", (3, 1)),
        p(0, "bos-nyk", false, "Q4 2:09", 0, Scoring, Normal, "Go-ahead", "Tatum corner three", "Jayson Tatum 24' three point jumper (32 PTS), assist White.", (104, 103)),
        p(0, "kc-buf", false, "Q3 7:20", 0, Notable, Normal, "Fourth-down stop", "", "P. Mahomes pass incomplete short left to X. Worthy. Turnover on downs.", (17, 20)),
        p(0, "nyy-bos", true, "BOT 8", 0, Routine, Normal, "", "", "Trevor Story flies out to center fielder Bellinger.", (4, 5)),
        p(0, "lad-sf", false, "TOP 6", 0, Scoring, Normal, "Home run", "Freeman back-to-back", "Freddie Freeman homers (24) on a line drive to right field.", (3, 1)),
    ]
}

// ---------------------------------------------------------------- State

struct State {
    games: Vec<Game>,
    plays: Vec<Play>,
    filter: Option<League>,
    selected: Option<&'static str>,
    dark: Option<bool>,
    live: bool,
    next_tick: f64,
    next_id: u32,
    pool_at: usize,
}

impl Default for State {
    fn default() -> Self {
        State {
            games: games(),
            plays: mock_plays(),
            filter: None,
            selected: None,
            dark: None,
            live: true,
            next_tick: 4.0,
            next_id: 100,
            pool_at: 0,
        }
    }
}

impl State {
    fn game(&self, id: &str) -> &Game { self.games.iter().find(|g| g.id == id).unwrap() }
}

/// Every few seconds a new Play lands on top: the "live" in livestream.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if !s.live { return false; }
    if now < s.next_tick {
        tx.wake_after(Duration::from_secs_f64(s.next_tick - now));
        return false;
    }
    let pool = live_pool();
    let mut play = pool[s.pool_at % pool.len()].clone();
    s.pool_at += 1;
    play.id = s.next_id;
    s.next_id += 1;
    for q in &mut s.plays { if q.mins_ago < 60 && s.pool_at % 2 == 0 { q.mins_ago += 1; } }
    if let Some(g) = s.games.iter_mut().find(|g| g.id == play.game) { g.score = play.score; g.status = play.segment; }
    s.plays.insert(0, play);
    // Commits no input caused mount at once unless asked: ask, so the new Play springs in.
    tx.animated();
    s.next_tick = now + 4.0;
    tx.wake_after(Duration::from_secs(4));
    true
}

// ---------------------------------------------------------------- View

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.system_dark());
    let k = sig(dark);

    let feed_col = col().key("feed-col").grow(1.0).min_w(0.0).min_h(0.0).h_full()
        .child(header(s, k, dark))
        .child(feed(s, k));

    let mut body = row().key("body").w_full().h_full().fill(k.bg).child(feed_col);
    if let Some(id) = s.selected {
        body = body.child(game_pane(s, s.game(id), k));
    }
    body
}

fn led(lit: bool) -> El {
    let e = el().size(8.0, 8.0).radius(4.0);
    if lit { e.fill(SIGNAL()).shadow(0.0, 6.0, SIGNAL().alpha(0.6)) } else { e.border(1.5, rgb(0x8f8e88)) }
}

fn header(s: &State, k: Sig, dark: bool) -> El {
    let theme_key = text(if dark { "☀ LIGHT" } else { "☾ DARK" }).key("theme-toggle").font(LABEL).color(k.fg)
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press(move |s: &mut State| s.dark = Some(!dark));
    let live_key = text(if s.live { "● LIVE" } else { "○ PAUSED" }).key("live-toggle").font(LABEL)
        .color(if s.live { k.live } else { k.muted })
        .px(10.0).py(6.0).radius(10.0).fill(k.surface).border(1.0, k.border)
        .on_press(|s: &mut State| s.live = !s.live);
    let top = row().w_full().center_y().justify_between().px(20.0).pt(18.0).pb(10.0)
        .child(row().gap(10.0).center_y().child(led(true)).child(text("SPORTSLINE").font(WORDMARK).color(k.fg)))
        .child(row().gap(8.0).child(live_key).child(theme_key));

    // Hero: the All tab's panel with the live count and the League row.
    let live_games = s.games.iter().filter(|g| s.filter.is_none_or(|l| l == g.league)).count();
    let mut chips = row().key("league-row").gap(6.0).role("tablist").label("Leagues");
    chips = chips.child(chip("all", "ALL LEAGUES", s.filter.is_none(), k, |s| { s.filter = None; s.selected = None; }));
    for l in LEAGUES {
        let key: &'static str = match l { League::Mlb => "mlb", League::Nba => "nba", League::Nfl => "nfl", League::Nhl => "nhl" };
        chips = chips.child(chip_league(key, l, s.filter == Some(l), k));
    }
    let hero = col().key("hero").mx(20.0).padding(16.0).gap(12.0).radius(18.0).fill(k.surface).border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .child(row().gap(8.0).center_y().child(led(true))
            .child(text(format!("A1 · {} · {live_games} GAMES LIVE", s.filter.map_or("ALL", |l| l.label()))).font(LABEL).color(k.muted)))
        .child(scoreboard_strip(s, k))
        .child(chips);
    col().w_full().gap(4.0).child(top).child(hero)
}

fn chip(key: &'static str, label: &'static str, on: bool, k: Sig, f: fn(&mut State)) -> El {
    row().key(format!("chip-{key}")).role("tab").label(label).checked(on).focusable(true)
        .child(text(label).font(LABEL).color(if on { k.bg } else { k.fg }))
        .h(32.0).px(11.0).center_y().radius(10.0)
        .fill(if on { k.fg } else { k.surface }).border(1.0, if on { k.fg } else { k.border })
        .motion(Spring::new(0.25, 0.1))
        .on_press(move |s: &mut State| f(s))
}

fn chip_league(key: &'static str, l: League, on: bool, k: Sig) -> El {
    let dot = el().size(10.0, 10.0).radius(2.0).fill(league_color(l));
    row().key(format!("chip-{key}")).role("tab").label(l.label()).checked(on).focusable(true)
        .h(32.0).px(11.0).gap(6.0).center_y().radius(10.0)
        .fill(if on { k.fg } else { k.surface }).border(1.0, if on { k.fg } else { k.border })
        .motion(Spring::new(0.25, 0.1))
        .child(dot).child(text(l.label()).font(LABEL).color(if on { k.bg } else { k.fg }))
        .on_press(move |s: &mut State| { s.filter = Some(l); s.selected = None; })
}

fn league_color(l: League) -> Color {
    match l { League::Mlb => rgb(0x2b5fa8), League::Nba => rgb(0xc9082a), League::Nfl => rgb(0x013369), League::Nhl => rgb(0x8a8d8f) }
}

/// Game tiles across the hero: light + League + clock, both teams with heavy scores.
fn scoreboard_strip(s: &State, k: Sig) -> El {
    let mut strip = row().key("tiles").gap(8.0);
    for g in s.games.iter().filter(|g| s.filter.is_none_or(|l| l == g.league)) {
        let id = g.id;
        let sel = s.selected == Some(id);
        let line = |team: Team, score: u32, lead: bool| {
            row().gap(6.0).center_y()
                .child(el().size(9.0, 9.0).radius(2.0).fill(rgb(team.color)))
                .child(text(team.abbr).font(LABEL).color(if lead { k.fg } else { k.muted }).w(30.0))
                .child(text(score.to_string()).font(NUM_SM).color(if lead { k.fg } else { k.muted }))
        };
        let tile = col().key(format!("tile-{id}")).w(104.0).padding(10.0).gap(4.0).radius(12.0)
            .fill(k.well).border(if sel { 1.5 } else { 0.0 }, k.fg)
            .child(text(format!("{} · {}", g.league.label(), g.status)).font(LABEL_LIGHT).color(k.live))
            .child(line(g.away, g.score.0, g.score.0 >= g.score.1))
            .child(line(g.home, g.score.1, g.score.1 >= g.score.0))
            .on_press(move |s: &mut State| s.selected = if s.selected == Some(id) { None } else { Some(id) });
        strip = strip.child(tile);
    }
    strip.scroll_x()
}

fn feed(s: &State, k: Sig) -> El {
    let mut list = col().key("timeline").gap(14.0).px(20.0).pt(14.0).pb(40.0).max_w(640.0).w_full()
        .role("list").label("Timeline");
    if let Some(id) = s.selected {
        let g = s.game(id);
        list = list.child(
            row().key("narrow-strip").w_full().justify_between().center_y().px(12.0).py(8.0).radius(10.0).fill(k.well)
                .child(text(format!("ONLY {} @ {}", g.away.abbr, g.home.abbr)).font(LABEL).color(k.fg))
                .child(text("SHOW ALL ×").font(LABEL).color(k.muted).on_press(|s: &mut State| s.selected = None)),
        );
    }
    let shown: Vec<&Play> = s.plays.iter().filter(|pl| {
        let g = s.game(pl.game);
        s.filter.is_none_or(|l| l == g.league) && s.selected.is_none_or(|id| id == pl.game)
    }).collect();
    if shown.is_empty() {
        list = list.child(text("Nothing yet. Plays will appear here as they happen.").font(SMALL).color(k.muted).padding(24.0).radius(18.0).fill(k.well));
    }
    for pl in shown {
        list = list.child(cluster(s, pl, k));
    }
    col().key("feed-scroll").w_full().grow(1.0).min_h(0.0).items_center()
        .child(list)
        .scroll(ScrollSpec::default())
}

/// One Play: the acting team's avatar, the label line, and the bubble.
fn cluster(s: &State, pl: &Play, k: Sig) -> El {
    let g = s.game(pl.game);
    let team = if pl.home_side { g.home } else { g.away };
    let avatar = el().size(32.0, 32.0).center().radius(16.0).fill(rgb(team.color))
        .child(text(team.abbr).font(TextStyle::new(10.0, 800.0)).color(Color::WHITE));
    let label = row().px(4.0).gap(0.0)
        .child(text(format!("{} ", g.league.label())).font(LABEL_LIGHT).color(k.muted))
        .child(text(team.abbr).font(LABEL).color(k.fg.alpha(0.8)))
        .child(text(format!(" · {} · {}", pl.segment, ago(pl.mins_ago))).font(LABEL_LIGHT).color(k.muted));
    let id = pl.game;
    let bubble = bubble(g, pl, k)
        .on_press(move |s: &mut State| s.selected = if s.selected == Some(id) { None } else { Some(id) });
    row().key(format!("play-{}", pl.id)).w_full().gap(8.0).items_end()
        .transition(Transition::offset(0.0, -28.0))
        .transition_motion(Spring::new(0.5, 0.3), Spring::new(0.3, 0.0))
        .motion(Spring::new(0.5, 0.25))
        .child(avatar)
        .child(col().gap(4.0).shrink().min_w(0.0).child(label).child(bubble))
}

fn ago(m: u32) -> String { if m == 0 { "now".into() } else { format!("{m}m") } }

fn struck(e: El, s: &str, on: bool) -> El { if on { e.strike(0, s.len(), None) } else { e } }

fn bubble(g: &Game, pl: &Play, k: Sig) -> El {
    let is_struck = pl.kind == Overturned;
    if pl.sig == Scoring || pl.kind == Overturn {
        let overturn = pl.kind == Overturn;
        let (fill, ink) = if overturn { (k.surface, k.fg) } else { (k.fg, k.bg) };
        let mut b = col().role("button").label(pl.summary).focusable(true)
            .max_w(380.0).px(16.0).pt(12.0).pb(14.0).gap(6.0).radius(18.0).fill(fill)
            .press_scale(0.98);
        b = if overturn { b.border(2.0, k.fg) } else { b.shadow(2.0, 0.0, Color::BLACK).shadow(8.0, 18.0, Color::BLACK.alpha(0.25)) };
        if is_struck { b = b.opacity(0.6); }
        let tag = if overturn { "OVERTURN" } else { "SCORE" };
        b.child(row().gap(8.0).center_y().child(led(!overturn && !is_struck))
                .child(text(tag).font(LABEL).color(if overturn { k.muted } else { ink.alpha(0.7) })))
            .child(struck(text(pl.lead.to_uppercase()).font(HEADLINE).color(ink), pl.lead, is_struck))
            .child(struck(text(pl.summary).font(BODY_BOLD).color(ink).wrap().shrink(), pl.summary, is_struck))
            .child(struck(text(pl.desc).font(SMALL).color(ink.alpha(0.7)).wrap().shrink(), pl.desc, is_struck))
            .child(row().mt(2.0).pt(8.0).gap(8.0).center_y().border_sides([1.0, 0.0, 0.0, 0.0], ink.alpha(0.15))
                .child(el().size(9.0, 9.0).radius(2.0).fill(rgb(g.away.color)))
                .child(text(format!("{} {} – {} {}", g.away.abbr, pl.score.0, pl.score.1, g.home.abbr)).font(LABEL).color(ink))
                .child(el().size(9.0, 9.0).radius(2.0).fill(rgb(g.home.color))))
    } else {
        let team = if pl.home_side { g.home } else { g.away };
        let tint = rgb(team.color).alpha(0.07);
        let mut line = String::new();
        if pl.sig == Notable { line.push_str(pl.lead); line.push_str(". "); }
        let lead_len = line.len();
        line.push_str(pl.desc);
        let desc_end = line.len();
        if pl.kind == Revised { line.push_str("  · updated"); }
        let mut tx = text(line.clone()).font(BODY).color(k.fg).wrap().shrink();
        if lead_len > 0 { tx = tx.spans(vec![rune::Span { color: Some(k.notable), ..rune::Span::new(0, lead_len).weight(700.0) }]); }
        if pl.kind == Revised {
            tx = tx.spans(vec![rune::Span { color: Some(k.muted), ..rune::Span::new(desc_end, line.len()).weight(600.0) }]);
        }
        tx = struck(tx, &line, is_struck);
        let mut b = el().role("button").label(pl.desc).focusable(true)
            .max_w(380.0).px(14.0).py(10.0).radius(18.0).fill(k.surface).border(1.0, k.border)
            .shadow(1.0, 0.0, k.highlight).hover_fill(k.surface.mix(k.fg, 0.04)).press_scale(0.98)
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(18.0).fill(tint))
            .child(tx);
        if is_struck { b = b.opacity(0.6); }
        b
    }
}

/// Game Detail, beside the feed on a wide screen: scoreboard, Situation, and every Play.
fn game_pane(s: &State, g: &Game, k: Sig) -> El {
    let side = |team: Team, score: u32| {
        col().gap(4.0).items_center()
            .child(el().size(28.0, 28.0).radius(6.0).fill(rgb(team.color)))
            .child(text(team.abbr).font(LABEL).color(k.muted))
            .child(text(score.to_string()).font(NUM).color(k.fg))
    };
    let board = col().padding(16.0).gap(10.0).radius(18.0).fill(k.surface).border(1.0, k.border).shadow(1.0, 0.0, k.highlight)
        .child(row().gap(8.0).center_y().child(led(true))
            .child(text(format!("{} · LIVE · {}", g.league.label(), g.status)).font(LABEL).color(k.live)))
        .child(row().w_full().justify_between().center_y().px(12.0)
            .child(side(g.away, g.score.0))
            .child(text("@").font(LABEL).color(k.muted))
            .child(side(g.home, g.score.1)))
        .child(text(g.situation.to_uppercase()).font(LABEL_LIGHT).color(k.muted).px(10.0).py(8.0).radius(10.0).fill(k.well).w_full());

    let mut plays = col().gap(0.0);
    for pl in s.plays.iter().filter(|pl| pl.game == g.id) {
        let glyph = match pl.sig { Scoring => "●", Notable => "◐", Routine => "○" };
        let mut d = text(pl.desc).font(SMALL).color(if pl.sig == Routine { k.muted } else { k.fg }).wrap().shrink();
        if pl.kind == Overturned { d = d.strike(0, pl.desc.len(), None); }
        plays = plays.child(row().key(format!("pane-play-{}", pl.id)).w_full().gap(10.0).py(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(glyph).font(SMALL).color(if pl.sig == Scoring { k.live } else { k.muted }).w(12.0))
            .child(text(pl.segment).font(LABEL_LIGHT).color(k.muted).w(64.0))
            .child(d));
    }
    col().key("game-pane").role("dialog").label("Game detail").w(380.0).h_full().padding(16.0).gap(14.0)
        .fill(k.bg).border_sides([0.0, 0.0, 0.0, 1.0], k.border)
        .transition(Transition::offset(40.0, 0.0)).transition_motion(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0))
        .child(row().w_full().justify_between().center_y()
            .child(text(format!("GAME · {} @ {}", g.away.abbr, g.home.abbr)).font(LABEL).color(k.fg))
            .child(text("CLOSE ×").key("close-pane").font(LABEL).color(k.fg).px(10.0).py(6.0).radius(10.0)
                .fill(k.surface).border(1.0, k.border).on_press(|s: &mut State| s.selected = None)))
        .child(board)
        .child(text("B1 · PLAYS").font(LABEL).color(k.muted))
        .child(col().grow(1.0).min_h(0.0).child(plays).scroll(ScrollSpec::default()))
}

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("default", |s| s.live = false),
            ("nba", |s| { s.live = false; s.filter = Some(League::Nba); }),
            ("detail", |s| { s.live = false; s.selected = Some("col-vgk"); }),
            ("dark", |s| { s.live = false; s.dark = Some(true); }),
            ("light", |s| { s.live = false; s.dark = Some(false); }),
            ("detail-dark", |s| { s.live = false; s.dark = Some(true); s.selected = Some("bos-nyk"); }),
            ("live", |_| {}),
        ],
        poll: Some(poll),
        ..AppSpec::new("Sportsline", (1080.0, 820.0), State::default, view)
    });
}
