//! The phone's screens over the Timeline: a Game, a Play, a Player and a Team, pushed from a tap and left by Back,
//! a swipe from the left edge, or the dock. Rune's `NavigationStack` moves them; what they show
//! is the shared entity pane's history (`app::entity`), kept in step with it here.

use std::ops::{Deref, DerefMut};
use std::time::{Duration, Instant};

use rune::{El, ScrollSpec, Spring, Tx, col, el, icon, row, text};
use rune_kit_core::shell::{NavigationEffect, NavigationPage, NavigationStack, NavigationStackState};

use super::{Frame, TOUCH, icons};
use crate::api::entity::EntityRead;
use crate::api::plays::PlayView;
use crate::api::{Colors, GameDetail, GameSummary, League, TeamRef};
use crate::app::entity::{Entity, Open, PlayerPane, TeamPane};
use crate::app::{Load, State};
use crate::backend::Request;
use crate::live::Conn;
use crate::timeline::is_live;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// How often an open live Game's box score is read again (the web's `BOX_REFRESH_MS`).
const BOX_REFRESH: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Game(String),
    Play(String),
    Player(String),
    Team(String),
    /// Every Prediction, the Record, Sharp picks and the Kalshi connection (the web's `/predictions`).
    Predictions,
    Prediction(String),
    /// The Viewer's leagues and connections (the web's `/fantasy`), and a league with its Matchup.
    Fantasy,
    League(String),
    /// Who the Viewer follows (the web's `/follows`).
    Following,
    Settings,
    LastNight,
    /// A League's Standings, from one of its Teams or not.
    Standings(League, Option<String>),
}

impl Page {
    /// What of the shared history it shows; Predictions and Fantasy are read from lists of their own.
    fn open(&self) -> Option<Open> {
        match self {
            Page::Home
            | Page::Predictions
            | Page::Prediction(_)
            | Page::Fantasy
            | Page::League(_)
            | Page::Following
            | Page::Settings
            | Page::LastNight
            | Page::Standings(..) => None,
            Page::Game(id) => Some(Open::Game(id.clone())),
            Page::Play(id) => Some(Open::Play(id.clone())),
            Page::Player(id) => Some(Open::Player(id.clone())),
            Page::Team(id) => Some(Open::Team(id.clone())),
        }
    }

    fn of(open: Open) -> Page {
        match open {
            Open::Game(id) => Page::Game(id),
            Open::Play(id) => Page::Play(id),
            Open::Player(id) => Page::Player(id),
            Open::Team(id) => Page::Team(id),
            Open::Standings(league, team) => Page::Standings(league, team),
        }
    }
}

/// The screens, Home at the bottom.
pub struct Nav {
    stack: NavigationStackState<Page>,
    /// When the Game on top was last asked for, and which.
    asked: Option<(String, Instant)>,
    /// What of a Player's screen to ask for again (their Plays and their season are read apart).
    again: Vec<EntityRead>,
    /// `/live` was up at the last look: a screen that failed is read again when it comes back.
    was_live: bool,
}

impl Default for Nav {
    fn default() -> Self {
        Nav { stack: NavigationStackState::new(Page::Home), asked: None, again: vec![], was_live: false }
    }
}

impl Deref for Nav {
    type Target = NavigationStackState<Page>;
    fn deref(&self) -> &Self::Target {
        &self.stack
    }
}

impl DerefMut for Nav {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.stack
    }
}

// ---------------------------------------------------------------- Moving

/// Push a screen. The one this screen came from is gone back to instead.
pub fn open(s: &mut State, page: Page, tx: &mut Tx) {
    if page == Page::Home {
        return;
    }
    s.phone.live_list = false;
    s.view.catchup_open = false;
    s.phone.predictions.portfolio = false;
    s.phone.reacting = None;
    if *s.phone.nav.top() == page {
        return;
    }
    if s.phone.nav.previous() == Some(&page) {
        return back(s, tx);
    }
    if let Page::League(id) = &page {
        super::league::opened(s, id);
    }
    match page {
        Page::Following => super::following::opened(s),
        Page::Settings => super::following::reread(s),
        Page::Standings(league, _) => super::standings::want(s, league),
        _ => {}
    }
    if let Some(what) = page.open() {
        s.open_entity(what, None);
    }
    NavigationStack::<Page>::push(&mut s.phone.nav, page, tx);
    follow_top(s);
}

/// How many of the screens show something of the shared history.
fn entities_open(s: &State) -> usize {
    s.phone.nav.entries().iter().filter(|p| p.open().is_some()).count()
}

pub fn back(s: &mut State, tx: &mut Tx) {
    if NavigationStack::<Page>::pop(&mut s.phone.nav, tx).is_some() {
        popped(s);
    }
}

/// All the way back to the Timeline; whether there was anything over it.
pub fn home(s: &mut State, tx: &mut Tx) -> bool {
    if !s.phone.nav.can_pop() {
        return false;
    }
    for e in s.phone.nav.pop_to_root_at(tx.clock()) {
        if let NavigationEffect::WakeAt { due, .. } = e {
            tx.wake_at(due);
        }
    }
    while s.pane_back(None) {}
    s.phone.reacting = None;
    follow_top(s);
    true
}

fn popped(s: &mut State) {
    if s.pane.stack.len() > entities_open(s) {
        s.pane_back(None);
    }
    s.phone.reacting = None;
    follow_top(s);
}

/// Whether `every` has passed since `at`, which is then now; else wake when it has.
pub fn due(at: &mut Option<Instant>, every: Duration, tx: &mut Tx) -> bool {
    let since = at.map_or(every, |t| t.elapsed());
    let due = since >= every;
    if due {
        *at = Some(Instant::now());
    }
    tx.wake_after(if due { every } else { every - since });
    due
}

/// The Game on top gets all its events.
fn follow_top(s: &mut State) {
    let game = match s.phone.nav.top() {
        Page::Game(id) => Some(id.clone()),
        _ => None,
    };
    s.phone.nav.asked = game.clone().map(|id| (id, Instant::now()));
    s.backend.watch_game(game);
}

/// The clock's part: a finished slide, a live Game's box score, a screen that failed while
/// offline, and signing out from under a screen. Whether anything on screen changed.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let clock = tx.clock();
    let mut changed = s.phone.nav.poll(clock);
    if !matches!(s.auth, crate::app::Auth::SignedIn { .. } | crate::app::Auth::Demo) {
        if s.phone.nav.can_pop() {
            s.phone.nav = Nav::default();
            s.backend.watch_game(None);
            changed = true;
        }
        s.phone.predictions.signed_out();
        s.phone.fantasy.signed_out();
        s.phone.following = Default::default();
        s.phone.settings = Default::default();
        s.standings = Default::default();
        s.phone.ask = Default::default();
        return changed;
    }
    // An answer opened something: a Team's Game, once it was stored.
    if s.pane.stack.len() == entities_open(s) + 1
        && let Some(top) = s.pane.top().map(|e| Page::of(e.open()))
    {
        NavigationStack::<Page>::push(&mut s.phone.nav, top, tx);
        follow_top(s);
        changed = true;
    }
    // Something else emptied the history (a new Sports Day began): read the screens again.
    if s.pane.stack.len() != entities_open(s) {
        s.pane.reset();
        for what in s.phone.nav.entries().iter().filter_map(Page::open).collect::<Vec<_>>() {
            s.open_entity(what, None);
        }
        changed = true;
    }
    let live = matches!(s.conn, Conn::Live | Conn::Demo);
    if live && !std::mem::replace(&mut s.phone.nav.was_live, live) {
        changed |= retry_failed(s);
        if s.error.is_some() {
            super::timeline::refresh(s);
            changed = true;
        }
    }
    s.phone.nav.was_live = live;
    changed |= super::predictions::poll(s, tx);
    changed |= super::fantasy::poll(s, tx);
    changed |= super::ask::poll(s, tx);
    changed |= super::following::poll(s, tx);
    super::standings::poll(s);
    let Page::Game(id) = s.phone.nav.top().clone() else { return changed };
    if s.conn != Conn::Live || !game(s, &id).and_then(Load::ready).is_some_and(|d| is_live(&d.game)) {
        return changed;
    }
    let since = s.phone.nav.asked.as_ref().filter(|(g, _)| *g == id).map_or(BOX_REFRESH, |(_, at)| at.elapsed());
    if since >= BOX_REFRESH {
        s.phone.nav.asked = Some((id.clone(), Instant::now()));
        s.request(Request::Entity(EntityRead::Game(id)));
        tx.wake_after(BOX_REFRESH);
    } else {
        tx.wake_after(BOX_REFRESH - since);
    }
    changed
}

fn failed(s: &State, page: &Page) -> bool {
    match page {
        // The Predictions and Fantasy Scopes' cards come from the same lists.
        Page::Home => match s.scope.as_str() {
            "predictions" => matches!(s.preds, Load::Failed(_)),
            "fantasy" => matches!(s.fantasy, Load::Failed(_)),
            _ => false,
        },
        Page::Fantasy | Page::League(_) => super::fantasy::failed(s, page),
        Page::Following => super::following::failed(s),
        Page::Settings => false,
        Page::LastNight => matches!(s.more.night, Load::Failed(_)),
        Page::Standings(league, _) => matches!(super::standings::of(s, *league), Some(Load::Failed(_))),
        Page::Predictions => {
            let record = s.more.record.as_ref().is_some_and(|(_, l)| matches!(l, Load::Failed(_)));
            matches!(s.preds, Load::Failed(_)) || matches!(s.more.slate, Load::Failed(_)) || record
        }
        Page::Prediction(id) => {
            matches!(s.preds, Load::Failed(_))
                || matches!(s.more.odds.get(id), Some(Load::Failed(_)))
                || s.phone.predictions.games.values().any(|l| matches!(l, Load::Failed(_)))
        }
        Page::Game(id) => matches!(game(s, id), Some(Load::Failed(_))),
        Page::Play(id) => matches!(play(s, id), Some(Load::Failed(_))),
        Page::Player(id) => player(s, id).is_some_and(|p| matches!(p.screen, Load::Failed(_)) || matches!(p.detail, Load::Failed(_))),
        Page::Team(id) => team(s, id).is_some_and(|t| matches!(t.load, Load::Failed(_))),
    }
}

/// Read again every screen that couldn't be. Whether there was one.
pub fn retry_failed(s: &mut State) -> bool {
    let pages: Vec<Page> = s.phone.nav.entries().iter().filter(|p| failed(s, p)).cloned().collect();
    for p in &pages {
        for e in s.pane.stack.iter_mut() {
            match (&mut e.entity, p) {
                (Entity::Game { id, load }, Page::Game(g)) if id == g => *load = Load::Loading,
                (Entity::Play { id, load }, Page::Play(g)) if id == g => *load = Load::Loading,
                (Entity::Player(p), Page::Player(g)) if p.id == *g => {
                    if matches!(p.screen, Load::Failed(_)) {
                        p.screen = Load::Loading;
                        s.phone.nav.again.push(EntityRead::Player(g.clone()));
                    }
                    if matches!(p.detail, Load::Failed(_)) {
                        (p.detail, p.detail_pending) = (Load::Loading, true);
                        s.phone.nav.again.push(EntityRead::PlayerDetail(g.clone()));
                    }
                }
                (Entity::Team(t), Page::Team(g)) if t.id == *g => t.load = Load::Loading,
                _ => {}
            }
        }
        match p {
            Page::Game(id) => s.request(Request::Entity(EntityRead::Game(id.clone()))),
            Page::Play(id) => s.request(Request::Entity(EntityRead::Play(id.clone()))),
            Page::Team(id) => s.request(Request::Entity(EntityRead::Team(id.clone()))),
            Page::Player(_) => {
                for r in std::mem::take(&mut s.phone.nav.again) {
                    s.request(Request::Entity(r));
                }
            }
            Page::Home if s.scope == "fantasy" => super::fantasy::retry(s, p),
            Page::Home | Page::Predictions | Page::Prediction(_) => super::predictions::retry(s, p),
            Page::Fantasy | Page::League(_) => super::fantasy::retry(s, p),
            Page::Following => super::following::retry(s),
            Page::Settings => {}
            Page::LastNight => super::last_night::retry(s),
            Page::Standings(league, _) => super::standings::read(s, *league),
        }
    }
    !pages.is_empty()
}

/// A pull let go: read what's on top again, keeping it on screen meanwhile, and what the others share with it.
pub fn refresh(s: &mut State) {
    retry_failed(s);
    super::refresh::pull(s);
}

/// The Player or Team on top is being read again.
pub fn rereading(s: &State) -> bool {
    match s.phone.nav.top() {
        Page::Player(id) => player(s, id).is_some_and(|p| p.rereading),
        Page::Team(id) => team(s, id).is_some_and(|t| t.rereading),
        _ => false,
    }
}

// ---------------------------------------------------------------- What they show

/// The history, and what Back just stepped off (it's still sliding away).
fn entities(s: &State) -> impl Iterator<Item = &Entity> {
    s.pane.stack.iter().chain(&s.pane.forward).map(|e| &e.entity)
}

pub fn game<'a>(s: &'a State, id: &str) -> Option<&'a Load<Box<GameDetail>>> {
    entities(s).find_map(|e| match e {
        Entity::Game { id: open, load } if open == id => Some(load),
        _ => None,
    })
}

pub fn play<'a>(s: &'a State, id: &str) -> Option<&'a Load<Box<PlayView>>> {
    entities(s).find_map(|e| match e {
        Entity::Play { id: open, load } if open == id => Some(load),
        _ => None,
    })
}

pub fn player<'a>(s: &'a State, id: &str) -> Option<&'a PlayerPane> {
    entities(s).find_map(|e| match e {
        Entity::Player(p) if p.id == id => Some(&**p),
        _ => None,
    })
}

pub fn team<'a>(s: &'a State, id: &str) -> Option<&'a TeamPane> {
    entities(s).find_map(|e| match e {
        Entity::Team(t) if t.id == id => Some(&**t),
        _ => None,
    })
}

pub fn view(s: &State, f: Frame) -> El {
    let kit = rune_kit_core::Kit::neutral(f.k.dark);
    NavigationStack::new("nav", &*s.phone.nav)
        .bind(|s: &mut State| &mut *s.phone.nav)
        .on_pop(|s: &mut State, _, _| popped(s))
        .label("Sportsline")
        .pad_bottom_safe_area(false)
        .reduced_motion(f.still)
        .motion(Spring::new(0.38, 0.0))
        .page(move |p| {
            let (key, content) = match p {
                Page::Home => ("home".to_string(), super::timeline::view(s, f)),
                Page::Game(id) => (format!("page-{id}"), super::game::view(s, id, f)),
                Page::Play(id) => (format!("page-{id}"), super::play::view(s, id, f)),
                Page::Player(id) => (format!("page-{id}"), super::player::view(s, id, f)),
                Page::Team(id) => (format!("page-{id}"), super::team::view(s, id, f)),
                Page::Predictions => ("page-predictions".into(), super::predictions::view(s, f)),
                Page::Prediction(id) => (format!("page-{id}"), super::prediction::view(s, id, f)),
                Page::Following => ("page-following".into(), super::following::view(s, f)),
                Page::Settings => ("page-settings".into(), super::settings::view(s, f)),
                Page::LastNight => ("page-last-night".into(), super::last_night::view(s, f)),
                Page::Standings(l, team) => {
                    let key = format!("page-standings-{}-{}", l.slug(), team.as_deref().unwrap_or_default());
                    (key, super::standings::view(s, *l, team.as_deref(), f))
                }
                Page::Fantasy => ("page-fantasy".into(), super::fantasy::view(s, f)),
                Page::League(id) => (format!("page-league-{id}"), super::league::view(s, id, f)),
            };
            NavigationPage::new(key, "", content).hide_bar(true).background(f.k.bg)
        })
        .build(&kit)
}

// ---------------------------------------------------------------- A pushed screen

/// A pushed screen: Back and its title, what stays put under them, and a body that scrolls out
/// of sight beneath, on the Teams' color. `feed_with` finishes the scroller.
pub fn screen(key: &str, crown: Option<El>, title: El, pinned: Option<El>, body: El, f: Frame, feed_with: impl FnOnce(El) -> El) -> El {
    let back_key = el()
        .key("back")
        .role("button")
        .label("Back")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(key_cap(el().size(36.0, 36.0).radius(18.0).center(), false, f.k).child(icon(&icons::CHEVRON_LEFT, 18.0).color(f.k.fg)))
        .on_press(back);
    let bar = row()
        .w_full()
        .h(52.0)
        .px(12.0)
        .center_y()
        .child(back_key)
        .child(row().w(0.0).grow(1.0).min_w(0.0).center().child(title))
        .child(el().size(TOUCH, 1.0));
    let mut head = col().key("screen-header").w_full().pt(f.top).child(bar);
    if let Some(p) = pinned {
        head = head.child(p);
    }
    let feed = feed_with(
        col()
            .key(format!("{key}-scroll"))
            .role("main")
            .w_full()
            .h(0.0)
            .grow(1.0)
            .min_h(0.0)
            .child(body.w_full().min_w(0.0).px(16.0).pt(12.0).pb(f.end()))
            .scroll(ScrollSpec::default())
            .always_bounce_y(true)
            .scroll_edge_fade(24.0),
    );
    let feed = super::timeline::under_pull(feed, f.k);
    let mut page = col().key(key.to_string()).w_full().h_full().min_h(0.0);
    if let Some(c) = crown {
        page = page.child(c);
    }
    page.child(head).child(feed)
}

pub fn hex(c: &str) -> Option<rune::Color> {
    let c = c.strip_prefix('#').filter(|c| c.len() == 6)?;
    u32::from_str_radix(c, 16).ok().map(rgb)
}

/// A Team's color where it washes a surface: its primary, else its secondary where the primary
/// would vanish into the page (lib/brand/subject.ts `washColor`).
pub fn wash(colors: Option<&Colors>, k: Sig) -> Option<rune::Color> {
    let c = colors?;
    let primary = hex(&c.primary)?;
    let lum = |c: rune::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (a, b) = (lum(primary), lum(k.bg));
    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
    Some(if contrast < if k.dark { 1.6 } else { 1.3 } { hex(&c.secondary).unwrap_or(primary) } else { primary })
}

/// The top of the screen in its Team's color, or its two Teams', fading into the page
/// (styles.css `.subject-crown`).
pub fn crown(away: Option<rune::Color>, home: Option<rune::Color>, f: Frame) -> Option<El> {
    let (a, b) = (away.or(home)?, home.or(away)?);
    let amount = if f.k.dark { 0.26 } else { 0.16 };
    let (a, b) = (srgb_mix(f.k.bg, a, amount), srgb_mix(f.k.bg, b, amount));
    let h = f.top + 260.0;
    let across = std::f32::consts::FRAC_PI_2;
    Some(
        el().key("crown").absolute(0.0, 0.0).w_full().h(h).linear_gradient(across, [(0.0, a), (0.38, a), (0.62, b), (1.0, b)]).child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h(h)
                .linear_gradient(across * 2.0, [(0.0, f.k.bg.alpha(0.0)), ((f.top + 64.0) / h, f.k.bg.alpha(0.0)), (1.0, f.k.bg)]),
        ),
    )
}

/// Cards in a Team's color, as the web's `.subject-cards` tints them.
pub fn tinted(team: Option<&TeamRef>, k: Sig) -> Sig {
    let Some(c) = team.and_then(|t| wash(t.colors.as_ref(), k)) else { return k };
    let (tint, edge) = if k.dark { (0.05, 0.22) } else { (0.02, 0.14) };
    Sig { surface: srgb_mix(k.surface, c, tint), border: srgb_mix(k.border, c, edge), ..k }
}

/// The freshest copy of a Game: the Timeline's (which `/live` updates), else the one read.
pub fn fresh<'a>(s: &'a State, id: &str, read: Option<&'a GameSummary>) -> Option<&'a GameSummary> {
    s.tl.games.get(id).or(read)
}

/// What couldn't be read, why, and a key that asks again (RouteStates.tsx `InlineError`).
pub fn problem(what: &str, why: &str, k: Sig) -> El {
    let gone = why == "That's no longer there.";
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(row().gap(6.0).center_y().child(led_ink(k)).child(label(if gone { "Not found" } else { "Error" }, k)))
        .child(
            wrapping(if gone { format!("This {what} isn’t there any more.") } else { format!("Couldn’t load this {what}.") })
                .font(TEXT_SM_SEMI)
                .color(k.fg),
        );
    let mut r = well(row(), k).key("problem").role("alert").w_full().min_w(0.0).gap(12.0).center_y().px(14.0).py(12.0).radius(18.0);
    if gone {
        return r.child(words);
    }
    r = r.child(words.child(wrapping(why.to_string()).font(TEXT_XS).color(k.muted)));
    r.child(small_key("retry", "Try again", k).on_press(|s: &mut State| {
        retry_failed(s);
    }))
}

/// What couldn't be read, in full ("Couldn’t load your record."), with a key that tries again.
pub fn trouble(key: &'static str, what: &str, why: &str, again: fn(&mut State), k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(row().gap(6.0).center_y().child(led_ink(k)).child(label("Error", k)))
        .child(wrapping(what.to_string()).font(TEXT_SM_SEMI).color(k.fg))
        .child(wrapping(why.to_string()).font(TEXT_XS).color(k.muted));
    let again = small_key("again", "Try again", k).on_press(again);
    let r = well(row(), k).key(key).role("alert").w_full().min_w(0.0).gap(12.0).center_y().px(14.0).py(12.0).radius(18.0);
    r.child(words).child(again)
}

/// A key 36 points tall in a finger's 44.
pub fn small_key(key: &'static str, name: &str, k: Sig) -> El {
    row().key(key).role("button").label(name.to_string()).focusable(true).h(TOUCH).center_y().child(
        key_cap(row().h(36.0).px(12.0).center().radius(10.0), false, k).child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(k.fg)),
    )
}

/// Blocks where the content will be, breathing while it's read.
pub fn waiting(name: &str, heights: &[f32], k: Sig) -> El {
    let mut c = col().key("waiting").role("status").label(format!("Loading {name}")).w_full().gap(12.0);
    for (i, h) in heights.iter().enumerate() {
        c = c.child(el().w_full().h(*h).radius(18.0).fill(k.well).looping(rune::LoopSpec::cycle(rune::Cycle {
            period: 1.6,
            phase: i as f32 / 10.0,
            stops: &[(0.0, 0.9), (0.5, 0.45), (1.0, 0.9)],
            still: 0.7,
            fps: 20.0,
        })));
    }
    c
}
