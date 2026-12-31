//! Need (CONTEXT.md): what the Viewer's Predictions and Fantasy Matchups still need, Game by live
//! Game, in the feed's place on Games, and the whole of it on a Game's own page. Every figure and
//! word is the server's (`/outlook`); this asks for them and draws them, as the web does
//! (components/outlook/Outlook.tsx).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, row, text};

use super::nav::{self, Page};
use super::{Frame, TOUCH, legs};
use crate::api::outlook::{
    Outlook, OutlookConflict, OutlookGame, OutlookLine, OutlookMatchup, OutlookStake, OutlookStarter, OutlookSubject,
};
use crate::api::{Error, GameStake, GameSummary, TimelineEvent};
use crate::app::{Auth, State};
use crate::backend::{Request, Response};
use crate::live::Conn;
use crate::timeline::{game_stakes, is_games, is_live};
use crate::ui::format::*;
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

// What they're called, here and nowhere else.
const FEED: &str = "Feed";
const NEED: &str = "Need";
const PLAYS: &str = "Plays";
const BOX: &str = "Box score";
const ALL: &str = "All";
const MINE: &str = "Mine";

/// A Game's block shows this many lines; its own page has them all.
const LINES: usize = 3;
/// At most this often, however fast the Plays come.
const EVERY: Duration = Duration::from_secs(4);
/// An ask this old has no answer coming (the client gives up at 15 seconds).
const LOST: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Look {
    /// Games is on Need rather than the feed: the last choice, kept.
    pub need: bool,
    /// The last answer for each filter on Games.
    pub held: HashMap<String, Outlook>,
    /// The filters whose answer nothing has happened to since.
    fresh: HashSet<String>,
    /// What was last asked for, and when.
    asked: Option<(String, Instant)>,
    waiting: bool,
    /// Why the last ask failed.
    failed: Option<String>,
    /// The conflict whose sheet is up: its Game, and which.
    pub conflict: Option<(String, String)>,
}

impl Look {
    /// Something has happened since `scope`'s answer was asked for.
    pub fn is_old(&self, scope: &str) -> bool {
        !self.fresh.contains(scope)
    }
}

// ---------------------------------------------------------------- Asking

/// There's a Need to offer: it's about now, so not on a past day.
fn offered(s: &State) -> bool {
    s.has_outlook && s.view.is_today()
}

/// Games shows Need in the feed's place.
pub fn showing(s: &State) -> bool {
    s.phone.outlook.need && offered(s) && is_games(&s.scope) && s.setup.is_none() && s.view.narrow.is_none() && s.selected.is_none()
}

/// The filter whose answer is on screen, or would be.
fn wanted(s: &State) -> Option<String> {
    match s.phone.nav.top() {
        Page::Home if showing(s) => Some(s.scope.clone()),
        Page::Game(id) if offered(s) && s.tl.games.get(id).is_some_and(is_live) => Some("all".into()),
        _ => None,
    }
}

/// `/live` is one socket for everyone and doesn't say what the Viewer needs: a Play or a score in a
/// Game they have a Prediction or a Starter in, or either list read again, makes the answer old.
pub fn heard(s: &mut State, r: &Response) {
    let staked = |id: &str| {
        s.tl.games.get(id).is_some_and(|g| game_stakes(g).iter().any(|x| matches!(x, GameStake::Prediction | GameStake::Fantasy)))
    };
    let of = |e: &TimelineEvent| match e {
        TimelineEvent::Upsert { item } => staked(&item.game_id),
        TimelineEvent::Remove { game_id, .. } => staked(game_id),
        TimelineEvent::Game { game } => staked(&game.id),
    };
    let moved = match r {
        Response::Booted(Ok(_)) => {
            s.phone.outlook = Look { need: s.phone.outlook.need, ..Look::default() };
            return;
        }
        Response::Live(events) | Response::GameLive(_, events) => events.iter().any(of),
        Response::Boards(games) => games.iter().any(|g| staked(&g.id)),
        // Back on the socket, whatever was missed.
        Response::Changes(..) | Response::GapFilled(..) | Response::Page(_, Ok(_)) => true,
        Response::Predictions(Ok(_)) | Response::Fantasy(Ok(_)) => true,
        _ => false,
    };
    if moved {
        s.phone.outlook.fresh.clear();
    }
}

pub fn answered(s: &mut State, scope: String, r: Result<Outlook, Error>) {
    let o = &mut s.phone.outlook;
    o.waiting = false;
    match r {
        Ok(answer) => {
            o.failed = None;
            o.held.insert(scope, answer);
        }
        // What's shown stays, with its age. It's asked for again when something happens, or a tap does.
        Err(e) => {
            crate::log::info("outlook", e.to_string());
            o.failed = Some(e.user_message());
        }
    }
}

/// Ask for what's on screen when it's old, a burst of Plays at a time. Nothing repeats by itself.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        s.phone.outlook = Look { need: s.phone.outlook.need, ..Look::default() };
        return false;
    }
    let Some(scope) = wanted(s) else { return false };
    let o = &mut s.phone.outlook;
    if o.fresh.contains(&scope) {
        return false;
    }
    if let Some((what, at)) = &o.asked {
        let since = at.elapsed();
        let hold = if o.waiting {
            LOST
        } else if *what == scope {
            EVERY
        } else {
            Duration::ZERO
        };
        if since < hold {
            tx.wake_after(hold - since);
            return false;
        }
    }
    o.asked = Some((scope.clone(), Instant::now()));
    o.waiting = true;
    // Before it's sent: what happens on the way there makes it old again.
    o.fresh.insert(scope.clone());
    s.request(Request::Outlook(scope));
    true
}

fn retry(s: &mut State) {
    let o = &mut s.phone.outlook;
    (o.failed, o.asked, o.waiting) = (None, None, false);
    o.fresh.clear();
}

/// A live Game's part in the last answer, whichever filter it came with.
pub fn of_game<'a>(s: &'a State, id: &str) -> Option<&'a OutlookGame> {
    let held = &s.phone.outlook.held;
    let live = offered(s) && s.tl.games.get(id).is_some_and(is_live);
    let read = held.get("all").or_else(|| held.get(&s.scope)).filter(|_| live)?;
    read.games.iter().find(|g| g.game_id == id)
}

// ---------------------------------------------------------------- Which view

fn choose(s: &mut State, need: bool, tx: &mut Tx) {
    tx.haptic(rune::Haptic::Selection);
    s.phone.outlook.need = need;
    crate::prefs::update(|p| p.games_need = need);
}

/// Under the board: Feed or Need, and at the other end of the row which of the feed's Plays, as
/// quiet words. Both are Games' alone; with nothing linked, nothing.
pub fn bar(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let views = offered(s) && is_games(&s.scope);
    let on_need = showing(s);
    let filter = s.offers_mine() && !on_need;
    if !views && !filter {
        return None;
    }
    // Large text on the smallest phone.
    let tight = f.width < 300.0;
    let mut r = row().key("feed-bar").w_full().min_w(0.0).center_y();
    if views {
        let mut tray = well(row(), k).key("games-view").role("group").label("View").padding(3.0).gap(2.0).radius(24.0);
        for (need, name) in [(false, FEED), (true, NEED)] {
            tray = tray.child(
                tab(if need { "view-need" } else { "view-feed" }, name, need == on_need, k)
                    .px(if tight { 12.0 } else { 20.0 })
                    .on_press(move |s: &mut State, tx: &mut Tx| choose(s, need, tx)),
            );
        }
        r = r.child(tray).child(el().w(0.0).grow(1.0));
    }
    if filter {
        let mut words = row().key("feed-filter").role("group").label("Which Plays");
        words = if views { words.mr(-8.0) } else { words.ml(-8.0) };
        for (mine, name) in [(false, ALL), (true, MINE)] {
            let on = s.view.mine == mine;
            let said = text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(if on { k.fg } else { k.muted });
            let under = el().w_full().h(2.0).radius(1.0).fill(if on { k.fg } else { rune::Color::TRANSPARENT });
            let key = row()
                .key(if mine { "filter-mine" } else { "filter-all" })
                .role("button")
                .label(name)
                .checked(on)
                .focusable(true)
                .h(TOUCH)
                .min_w(TOUCH)
                .px(8.0)
                .center()
                .child(col().gap(4.0).pt(6.0).child(said).child(under));
            words = words.child(key.on_press(move |s: &mut State| s.set_mine(mine)));
        }
        r = r.child(words);
    }
    Some(r)
}

/// One of a tray's choices, a finger tall.
fn tab(key: &'static str, name: &str, on: bool, k: Sig) -> El {
    segment(row(), on, k)
        .key(key)
        .role("tab")
        .label(name.to_string())
        .checked(on)
        .focusable(true)
        .h(40.0)
        .center()
        .radius(20.0)
        .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(segment_ink(on, k)))
}

/// What a Game's own page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    Need,
    #[default]
    Plays,
    Box,
}

/// A Game's tabs, Need among them while it has any.
pub fn tabs(id: &str, on: Tab, need: bool, k: Sig) -> El {
    let mut tray = well(row(), k).key("game-tabs").role("tablist").label("Show").w_full().padding(4.0).gap(4.0).radius(24.0);
    for (t, key, name) in [(Tab::Need, "tab-need", NEED), (Tab::Plays, "tab-plays", PLAYS), (Tab::Box, "tab-box", BOX)] {
        if t == Tab::Need && !need {
            continue;
        }
        let id = id.to_string();
        tray = tray.child(tab(key, name, t == on, k).w(0.0).grow(1.0).px(0.0).on_press(move |s: &mut State, tx: &mut Tx| {
            s.phone.games.entry(id.clone()).or_default().tab = Some(t);
            tx.haptic(rune::Haptic::Selection);
        }));
    }
    tray
}

// ---------------------------------------------------------------- The board

/// "8m ago": beside anything that's no longer now.
fn age(since: &str, k: Sig) -> El {
    let t = match ago(since) {
        now if now == "now" => "1m ago".to_string(),
        t => format!("{t} ago"),
    };
    text(t).font(LABEL_3XS).color(k.muted).shrink_by(0.0)
}

fn figure_font(size: f32) -> TextStyle {
    TextStyle::new(size, 700.0).features("\"tnum\"")
}

/// Need: what it's all for, then each live Game.
pub fn board(s: &State, f: Frame, page: El) -> El {
    let k = f.k;
    let look = &s.phone.outlook;
    let Some(o) = look.held.get(&s.scope) else {
        return page.child(match &look.failed {
            Some(why) => problem(why, k),
            None => nav::waiting("what you need", &[64.0, 160.0, 120.0], k),
        });
    };
    let old = look.failed.is_some() || matches!(s.conn, Conn::Reconnecting(_) | Conn::Offline(_));
    let mut c = col().key("outlook").w_full().min_w(0.0).gap(12.0);
    if old {
        c = c.child(row().key("outlook-age").role("status").px(4.0).child(age(&o.as_of, k)));
    }
    // One that ended since this was read leaves with the next read.
    let shown: Vec<(&OutlookGame, &GameSummary)> =
        o.games.iter().filter_map(|g| s.tl.games.get(&g.game_id).filter(|x| is_live(x)).map(|x| (g, x))).collect();
    if shown.is_empty() {
        let none = well(
            wrapping("Nothing at stake").key("outlook-none").role("status").font(TEXT_SM_SEMI).color(k.fg).align(rune::Align::Center),
            k,
        );
        c = c.child(none.w_full().px(16.0).py(24.0).radius(18.0));
        return page.child(c.children(next_up(s, o, k)));
    }
    c = c.child(strip(&o.stakes, k));
    for (g, game) in shown {
        c = c.child(block(g, game, old, f));
    }
    page.child(c)
}

fn problem(why: &str, k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(wrapping("Couldn’t load what you need.").font(TEXT_SM_SEMI).color(k.fg))
        .child(wrapping(why.to_string()).font(TEXT_XS).color(k.muted));
    well(row(), k)
        .key("outlook-problem")
        .role("alert")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .px(14.0)
        .py(12.0)
        .radius(18.0)
        .child(words)
        .child(nav::small_key("outlook-retry", "Try again", k).on_press(retry))
}

/// What the Games below are for, each as it stands overall.
fn strip(stakes: &[OutlookStake], k: Sig) -> El {
    let mut cells = row().key("stakes").role("list").label("At stake");
    for st in stakes {
        let (id, prediction) = (st.id.clone(), st.kind == "prediction");
        let ink = if st.stale_since.is_some() { k.muted } else { k.fg };
        let value = st.value.clone().unwrap_or_else(|| "—".into());
        let figures = row().gap(6.0).items_end().child(text(value.clone()).font(figure_font(17.0)).color(ink));
        cells = cells.child(
            col()
                .key(format!("stake-{}", st.id))
                .role("button")
                .label(format!("{}, {value}", st.label))
                .focusable(true)
                .min_w(104.0)
                .shrink_by(0.0)
                .px(14.0)
                .py(12.0)
                .gap(4.0)
                .press_scale(0.98)
                .child(label(st.label.clone(), k).max_w(150.0).truncate())
                .child(figures.children(st.stale_since.as_deref().map(|t| age(t, k))))
                .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, prediction, &id, tx)),
        );
    }
    well(row(), k).w_full().min_w(0.0).radius(18.0).child(cells.scroll_x().w(0.0).grow(1.0).scroll_edge_fade(super::FADE))
}

fn open_stake(s: &mut State, prediction: bool, id: &str, tx: &mut Tx) {
    s.phone.outlook.conflict = None;
    nav::open(s, if prediction { Page::Prediction(id.into()) } else { Page::League(id.into()) }, tx);
}

fn rule(k: Sig) -> El {
    el().w_full().h(1.0).fill(k.border)
}

/// One live Game: its score, what's still needed, and what each side's Starters have in it.
fn block(o: &OutlookGame, g: &GameSummary, old: bool, f: Frame) -> El {
    let k = f.k;
    let status = game_status(g);
    let now = g.status == "live" && o.stale_since.is_none() && !old;
    let side = |t: &crate::api::TeamRef, mine: f64, theirs: f64| {
        let ink = if mine < theirs { k.muted } else { k.fg };
        row()
            .gap(6.0)
            .center_y()
            .shrink_by(0.0)
            .child(images::team_logo(t, 18.0))
            .child(text(t.abbreviation.clone()).font(TEXT_SM_SEMI).color(ink))
            .child(text(num(mine)).font(num_style(20.0)).color(ink))
    };
    let mut clock = row().gap(6.0).center_y().min_w(0.0).shrink();
    if now {
        clock = clock.child(led_lit(7.0));
    }
    clock = clock
        .child(text(status.to_uppercase()).font(LABEL_3XS).color(if now { k.live } else { k.muted }).truncate().shrink().min_w(0.0))
        .children(o.stale_since.as_deref().map(|t| age(t, k)));
    let (a, h) = (&g.away_team.abbreviation, &g.home_team.abbreviation);
    let opens = |e: El| {
        let id = g.id.clone();
        e.on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx))
    };
    let head = row()
        .key(format!("need-open-{}", g.id))
        .role("button")
        .label(format!("{a} {}, {h} {}, {status}. Open the game", num(g.score.away), num(g.score.home)))
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .child(side(&g.away_team, g.score.away, g.score.home))
        .child(side(&g.home_team, g.score.home, g.score.away));
    // Large text on the smallest phone: no room beside the scores.
    let tight = f.width < 300.0;
    let head = if tight { head.flex_wrap().py(8.0).child(clock) } else { head.child(el().w(0.0).grow(1.0)).child(clock) };
    let mut p = panel(k).key(format!("need-{}", g.id)).clip_x().clip_y().child(opens(head));
    for l in o.lines.iter().take(LINES) {
        p = p.child(rule(k)).child(opens(line(l, g, k)));
    }
    for (i, m) in o.matchups.iter().enumerate() {
        // Inside the panel's border, and its corners where it's the last.
        let last = i + 1 == o.matchups.len();
        let round = if last { 17.0 } else { 0.0 };
        let foot = row()
            .w_full()
            .min_w(0.0)
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .fill(k.bg)
            .corners([0.0, 0.0, round, round])
            .child(label(m.name.clone(), k).truncate().w(0.0).grow(1.0).min_w(0.0))
            .child(score(&m.mine, m.opponent.as_deref(), m.stale_since.as_deref(), k));
        let foot = col().w_full().min_w(0.0).px(1.0).pb(if last { 1.0 } else { 0.0 }).child(opens(foot));
        p = p.child(rule(k)).child(foot);
    }
    p
}

/// The Viewer's in ink, the other side's quiet.
fn score(mine: &str, opponent: Option<&str>, since: Option<&str>, k: Sig) -> El {
    let ink = if since.is_some() { k.muted } else { k.fg };
    let mut r = row().gap(6.0).center_y().shrink_by(0.0).children(since.map(|t| age(t, k)));
    r = r.child(text(mine.to_string()).font(figure_font(14.0)).color(ink));
    match opponent {
        Some(o) => r.child(text(format!("– {o}")).font(TEXT_SM_SEMI).color(k.muted).ml(-2.0)),
        None => r,
    }
}

/// A Player's face, a Team's logo, or an empty square for the Game itself.
fn mark(x: &OutlookSubject, title: &str, g: Option<&GameSummary>, k: Sig) -> El {
    let team = g.and_then(|g| [&g.away_team, &g.home_team].into_iter().find(|t| Some(&t.id) == x.team_id.as_ref()));
    let inside = match (x.kind.as_str(), team) {
        ("player", _) => images::player_avatar(x.name.as_deref().unwrap_or(title), x.headshot_url.as_deref(), team, 32.0, k),
        (_, Some(t)) => images::team_logo(t, 22.0),
        _ => el().size(20.0, 20.0).radius(6.0).border(1.0, k.border),
    };
    el().size(32.0, 32.0).shrink_by(0.0).center().child(inside)
}

/// Opens both sides of a conflict: a small tag in a finger's reach.
fn conflict_key(game: &str, id: &str, k: Sig) -> El {
    let what = (game.to_string(), id.to_string());
    let tag = row().px(6.0).py(2.0).radius(6.0).fill(k.fg).child(text("CONFLICT").font(TextStyle::new(10.0, 700.0).mono()).color(k.bg));
    row()
        .key(format!("conflict-{id}"))
        .role("button")
        .label("Conflict. Show both sides")
        .focusable(true)
        .shrink_by(0.0)
        .h(TOUCH)
        .my(-12.0)
        .center_y()
        .child(tag)
        .on_press(move |s: &mut State| s.phone.outlook.conflict = Some(what.clone()))
}

fn figures(figure: Option<&str>, detail: Option<&str>, k: Sig) -> El {
    let c = col().items_end().shrink_by(0.0).gap(1.0);
    c.children(figure.map(|t| text(t.to_string()).font(figure_font(16.0)).color(k.fg)))
        .children(detail.map(|t| text(t.to_string()).font(TEXT_XS).color(k.muted)))
}

fn line(l: &OutlookLine, g: &GameSummary, k: Sig) -> El {
    let said = [Some(l.title.as_str()), Some(l.note.as_str()), l.figure.as_deref(), l.detail.as_deref()];
    let title = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(text(l.title.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg).truncate().shrink().min_w(0.0))
        .children(l.conflict.as_deref().map(|c| conflict_key(&g.id, c, k)));
    row()
        .key(format!("line-{}", l.id))
        .role("listitem")
        .label(said.into_iter().flatten().collect::<Vec<_>>().join(", "))
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(9.0)
        .gap(10.0)
        .center_y()
        .child(mark(&l.subject, &l.title, Some(g), k))
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(title)
                .child(wrapping(l.note.clone()).font(TEXT_XS).color(k.muted).max_lines(2)),
        )
        .child(figures(l.figure.as_deref(), l.detail.as_deref(), k))
}

/// Nothing live: what's to come.
fn next_up(s: &State, o: &Outlook, k: Sig) -> Option<El> {
    if o.next.is_empty() {
        return None;
    }
    let mut p = panel(k).key("outlook-next").clip_x().clip_y();
    for (i, n) in o.next.iter().enumerate() {
        let at = start_time(&n.starts_at).unwrap_or_default();
        let id = n.game_id.clone();
        if i > 0 {
            p = p.child(rule(k));
        }
        p = p.child(
            row()
                .key(format!("next-{i}"))
                .role("button")
                .label(format!("{}, {}, {at}", n.title, n.note))
                .focusable(true)
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .child(mark(&n.subject, &n.title, s.tl.games.get(&n.game_id), k))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(n.title.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg).truncate().w_full())
                        .child(wrapping(n.note.clone()).font(TEXT_XS).color(k.muted).max_lines(2)),
                )
                .child(text(at).font(TEXT_SM_SEMI).color(k.muted).shrink_by(0.0))
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Game(id.clone()), tx)),
        );
    }
    Some(col().w_full().min_w(0.0).gap(8.0).child(section_label("Next", None, None, k)).child(p))
}

// ---------------------------------------------------------------- One Game

/// One Game's bets and Fantasy together: every Leg, every Starter.
pub fn detail(s: &State, o: &OutlookGame, g: &GameSummary, f: Frame, mut body: El) -> El {
    let k = f.k;
    for p in &o.predictions {
        let pays = format!("Pays {}", money(p.pays));
        let odds = p.chance.iter().cloned().chain([pays]).collect::<Vec<_>>().join(" · ");
        let id = p.id.clone();
        let head = card_head(format!("need-prediction-{}", p.id), &p.label, k)
            .label(format!("{}, {odds}", p.title))
            .children(p.stale_since.as_deref().map(|t| age(t, k)))
            .child(label(odds, k).shrink_by(0.0))
            .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, true, &id, tx));
        let c = panel(k).clip_x().clip_y().child(head);
        let mut bars = col().w_full().min_w(0.0).px(6.0).pb(6.0).gap(4.0);
        // Each in the colour it has on the Prediction's own screen.
        let whole = super::kalshi::find(s, &p.id).map(|p| (&p.legs, super::kalshi::leg_inks(&p.legs, k)));
        for l in &p.legs {
            let title = row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(wrapping(l.title.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg).shrink().min_w(0.0))
                .children(l.conflict.as_deref().map(|c| conflict_key(&g.id, c, k)));
            let said = col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(title)
                .children(l.note.clone().map(|n| wrapping(n).font(TEXT_XS).color(k.muted)));
            let top =
                row().w_full().min_w(0.0).gap(10.0).center_y().child(said).child(figures(l.figure.as_deref(), l.detail.as_deref(), k));
            let words = col().w(0.0).grow(1.0).min_w(0.0).child(top);
            let leg = row().w_full().min_w(0.0).min_h(TOUCH).px(11.0).pt(8.0).pb(11.0).gap(10.0);
            let leg = leg.center_y().child(mark(&l.subject, &l.title, Some(g), k)).child(words);
            let tone = if l.share.is_some_and(|s| s >= 1.0) { legs::Tone::Made } else { legs::Tone::Toward };
            let own = whole.as_ref().and_then(|(all, inks)| {
                let same = |x: &crate::api::accounts::Leg| x.title == l.title && x.game.as_ref().is_none_or(|x| x.id == g.id);
                inks[all.iter().position(same)?]
            });
            let team = [&g.away_team, &g.home_team].into_iter().find(|t| Some(&t.id) == l.subject.team_id.as_ref());
            let own = own.or_else(|| nav::wash(team?.colors.as_ref(), k));
            let bar =
                legs::trough(&format!("need-{}-{}", p.id, l.id), f.width - 32.0 - 12.0, l.share.map(|s| s as f32), (tone, own), leg, k);
            bars = bars.child(legs::outline(col(), k).key(format!("leg-{}", l.id)).role("listitem").child(bar));
        }
        body = body.child(c.child(bars));
    }
    for m in &o.matchups {
        body = body.child(matchup(m, k));
    }
    body
}

fn card_head(key: String, name: &str, k: Sig) -> El {
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
}

/// A Matchup's part in the Game: a category league's needs, then the Viewer's Starters down the left
/// and the opponent's down the right.
fn matchup(m: &OutlookMatchup, k: Sig) -> El {
    let id = m.league_id.clone();
    let head = card_head(format!("need-matchup-{}", m.league_id), &m.name, k)
        .label(match &m.opponent {
            Some(o) => format!("{}, {} to {o}", m.name, m.mine),
            None => format!("{}, {}", m.name, m.mine),
        })
        .child(score(&m.mine, m.opponent.as_deref(), m.stale_since.as_deref(), k))
        .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, false, &id, tx));
    let mut p = panel(k).clip_x().clip_y().child(head);
    for c in &m.categories {
        let said = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .child(text(c.label.clone()).font(TEXT_SM_SEMI).color(k.fg))
            .child(text(c.score.clone()).font(TEXT_XS).color(k.muted));
        let figure = figures(Some(c.figure.as_str()), Some(c.detail.as_str()), k);
        p = p.child(rule(k)).child(row().w_full().min_w(0.0).px(12.0).py(8.0).gap(10.0).center_y().child(said).child(figure));
    }
    let lines = m.scoring == "categories";
    let cell = |s: Option<&OutlookStarter>, theirs: bool| {
        let e = if lines { col().gap(1.0) } else { row().gap(8.0).center_y() }.w(0.0).grow(1.0).min_w(0.0).px(12.0).py(9.0);
        let Some(s) = s else { return e };
        let ink = if theirs { k.muted } else { k.fg };
        let name = text(s.name.clone()).font(TEXT_SM_SEMI).color(ink).truncate();
        if lines {
            let value = wrapping(s.value.clone()).font(TEXT_XS).color(k.muted);
            let side = if theirs { rune::Align::End } else { rune::Align::Start };
            return e.child(name.w_full().align(side)).child(value.w_full().align(side));
        }
        let value = text(s.value.clone()).font(figure_font(14.0)).color(ink).shrink_by(0.0);
        let name = name.w(0.0).grow(1.0).min_w(0.0);
        if theirs { e.child(value).child(name.align(rune::Align::End)) } else { e.child(name).child(value) }
    };
    for i in 0..m.my_starters.len().max(m.their_starters.len()) {
        let r = row().w_full().min_w(0.0).child(cell(m.my_starters.get(i), false));
        p = p.child(rule(k)).child(r.child(el().w(1.0).fill(k.border)).child(cell(m.their_starters.get(i), true)));
    }
    p
}

// ---------------------------------------------------------------- A conflict

fn found(s: &State) -> Option<(&OutlookConflict, &GameSummary)> {
    let (game, id) = s.phone.outlook.conflict.as_ref()?;
    let c = of_game(s, game)?.conflicts.iter().find(|c| c.id == *id)?;
    Some((c, s.tl.games.get(game)?))
}

/// Its sheet is up (it closes by itself once the Leg is decided).
pub fn sheet_up(s: &State) -> bool {
    found(s).is_some()
}

/// Both sides of it, and the way into each.
pub fn sheet(s: &State, f: Frame) -> Option<El> {
    let (c, g) = found(s)?;
    let k = f.k;
    let side = |name: &str, figure: &str, detail: &str| {
        well(col(), k)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .px(14.0)
            .py(12.0)
            .radius(18.0)
            .child(label(name.to_string(), k))
            .child(wrapping(figure.to_string()).font(num_style(24.0)).color(k.fg))
            .child(wrapping(detail.to_string()).font(TEXT_XS).color(k.muted))
    };
    let two = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(side(&c.need.label, c.need.figure.as_deref().unwrap_or("—"), c.need.detail.as_deref().unwrap_or_default()))
        .child(side(&c.starter.label, &c.starter.value, &c.starter.detail));
    let mut rows: Vec<El> = vec![];
    let way = |key: String, name: &str, under: String, right: El, prediction: bool, id: &str| {
        let id = id.to_string();
        row()
            .key(key)
            .role("button")
            .label(format!("{name}, {under}"))
            .focusable(true)
            .w_full()
            .min_w(0.0)
            .min_h(TOUCH)
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(wrapping(name.to_string()).font(TEXT_SM_SEMI).color(k.fg).max_lines(2))
                    .child(wrapping(under).font(TEXT_XS).color(k.muted)),
            )
            .child(right)
            .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, prediction, &id, tx))
    };
    for p in &c.predictions {
        let under = [Some(format!("{} in", money(p.cost))), p.chance.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let pays = text(format!("Pays {}", money(p.pays))).font(TEXT_SM_SEMI).color(k.fg).shrink_by(0.0);
        rows.push(way(format!("conflict-prediction-{}", p.id), &p.title, under, pays, true, &p.id));
    }
    for m in &c.matchups {
        let under = format!("{} yours in play · {} theirs", m.my_playing, m.their_playing);
        let right = score(&m.mine, m.opponent.as_deref(), None, k);
        rows.push(way(format!("conflict-matchup-{}", m.league_id), &m.name, under, right, false, &m.league_id));
    }
    let mut list = col().w_full().min_w(0.0).radius(18.0).fill(k.bg).border(1.0, k.border).clip_x().clip_y();
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.child(rule(k));
        }
        list = list.child(r);
    }
    let head = col().w_full().gap(2.0).child(wrapping(c.name.clone()).font(TITLE).color(k.fg)).child(
        text(format!("{} @ {} · {}", g.away_team.abbreviation, g.home_team.abbreviation, game_status(g))).font(TEXT_SM).color(k.muted),
    );
    let mut keys = row().w_full().min_w(0.0).gap(8.0);
    if let Some(p) = c.predictions.first() {
        let id = p.id.clone();
        keys = keys.child(
            super::wide_key("conflict-to-prediction", "Prediction", false, k)
                .w(0.0)
                .grow(1.0)
                .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, true, &id, tx)),
        );
    }
    if let Some(m) = c.matchups.first() {
        let id = m.league_id.clone();
        keys = keys.child(
            super::wide_key("conflict-to-matchup", "Matchup", false, k)
                .w(0.0)
                .grow(1.0)
                .on_press(move |s: &mut State, tx: &mut Tx| open_stake(s, false, &id, tx)),
        );
    }
    let all = col().w_full().min_w(0.0).gap(12.0).child(two).child(list);
    let all = col().w_full().max_h(f.height * 0.55).child(all).scroll(ScrollSpec::default());
    let body = col().w_full().min_w(0.0).gap(12.0).child(head).child(all).child(keys);
    Some(super::sheet("conflict-sheet", "Conflict", f, body, |s| s.phone.outlook.conflict = None))
}
