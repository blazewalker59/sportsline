//! The iPhone app's front end (docs/design/iphone.md): one `State`, reducer and API with the Mac
//! app, drawn as the web app looks at phone width, with a phone's navigation. Built only with the
//! `phone` feature, so none of it is in the Mac app. The binary is `bin/sportsline-phone.rs`; on
//! a Mac it runs headless (`--snap`), which is how most of its screens are drawn and tested.

pub mod accounts;
pub mod alerts;
pub mod ask;
#[cfg(target_os = "ios")]
mod auth_sheet;
pub mod big_night;
pub mod card;
#[cfg(feature = "cash-out")]
pub mod cash_out;
// Only a phone's sheet answers; a Mac just draws and tests this.
#[cfg_attr(any(not(target_os = "ios"), feature = "loopback"), allow(dead_code))]
mod connect;
#[cfg_attr(any(not(target_os = "ios"), feature = "loopback"), allow(dead_code))]
pub mod door;
pub mod fantasy;
pub mod following;
mod game;
mod icons;
pub mod kalshi;
pub mod last_night;
pub mod league;
pub mod legs;
pub mod line;
mod lines;
#[cfg(feature = "lineup")]
pub mod lineup;
pub mod look;
pub mod matchup;
pub mod moves;
pub mod nav;
pub mod next_game;
mod odds;
mod order;
pub mod outlook;
mod play;
mod play_text;
mod player;
mod poster;
mod prediction;
pub mod predictions;
mod preview;
mod react;
mod record;
pub mod refresh;
pub mod settings;
pub mod share;
mod sharp;
#[cfg_attr(any(not(target_os = "ios"), feature = "loopback"), allow(dead_code))]
mod sign_in;
pub mod standings;
mod team;
mod timeline;
#[cfg(feature = "lineup")]
pub mod voice;

use std::time::{Duration, Instant};

use rune::tok::TextStyle;
use rune::{App, AppSpec, Cx, El, Shadow, Spring, Transition, col, el, icon, row, text};

use crate::app::{self, Auth, State};
use crate::config::Config;
use crate::live::Conn;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The dock: its height, and how far it floats off the edges.
const DOCK_H: f32 = 64.0;
const DOCK_MARGIN: f32 = 12.0;
/// A wide table fades out where it goes on past the edge.
pub const FADE: f32 = 24.0;
/// The smallest thing a finger is asked to hit.
pub const TOUCH: f32 = 44.0;

/// The dock's tabs, of the server's. Following isn't one here: it's a filter on Games (`all`).
const TABS: [(&str, &str); 3] = [("all", "Games"), ("predictions", "Predictions"), ("fantasy", "Fantasy")];
/// The widest a key on the dock gets, so a few of them don't stretch across the screen.
const KEY_MAX: f32 = 112.0;

/// What only the phone's front end knows.
#[derive(Default)]
pub struct Phone {
    /// The account sheet is up.
    pub account: bool,
    /// The home board has scrolled away: its scores are pinned under the header.
    pub board_gone: bool,
    /// A pull asked for the Timeline again (its light shows until the page lands).
    pub refreshing: bool,
    /// Folded runs of quiet Plays the Viewer opened, by their first Play.
    pub unfolded: std::collections::HashSet<String>,
    /// The list of what's live is up.
    pub live_list: bool,
    /// The screens over the Timeline.
    pub nav: nav::Nav,
    /// Each opened Game's screen, as it was left.
    pub games: std::collections::HashMap<String, game::Look>,
    /// The web address was tried and no sign-in has finished since: the app's scheme is used until one does.
    pub skip_link: bool,
    /// When the first load was last tried, while it keeps failing.
    tried: Option<Instant>,
    /// When what's said over the dock came up.
    told: Option<Instant>,
    /// When the sheet that's up came up, and whether it's been drawn again since it stopped.
    sheet_since: Option<(Instant, bool)>,
    /// The light or dark the status bar was last told of.
    bar_dark: Option<bool>,
    /// A development build's `SPORTSLINE_OPEN`, until it's opened.
    open_first: Option<String>,
    /// The Predictions screens, as they were left.
    pub predictions: predictions::Look,
    /// The Fantasy screens, and the Games their Lineups need.
    pub fantasy: fantasy::Look,
    /// Who's followed, the search, and the first-run picker.
    pub following: following::Look,
    pub settings: settings::Look,
    /// Kalshi, ESPN and Sleeper: how they stand, and one being connected.
    pub accounts: accounts::Look,
    /// The other ways in, and deleting the account.
    pub door: door::Look,
    /// The tab tapped before the first load, to open once it's in.
    wanted_tab: Option<String>,
    /// Alerts on this phone, and one just tapped.
    pub alerts: alerts::Look,
    pub card: card::Look,
    /// The image of a win, about to be shared.
    pub share: share::Look,
    /// What it asks for itself.
    pub ask: ask::Asks,
    /// The refresh that's going, if one is.
    pub refresh: refresh::Refresh,
    /// Need: what the Viewer's stakes still need of the live Games.
    pub outlook: outlook::Look,
    /// The Play a long press is reacting to.
    pub reacting: Option<react::Reacting>,
    /// Roster moves: the one being put together, and any still unsettled.
    pub moves: moves::Moves,
    /// The Viewer's own Lineups.
    #[cfg(feature = "lineup")]
    pub lineups: lineup::Lineups,
    /// Sales held for on this phone, and the sheet that makes them.
    #[cfg(feature = "cash-out")]
    pub sales: cash_out::Sales,
    /// The sign-in the sheet is up for: its secrets, and nothing else's.
    attempt: Option<connect::Attempt>,
}

/// What every phone screen needs about this frame. Lengths are in the view's points: the
/// phone's, divided by the text size.
#[derive(Clone, Copy)]
pub struct Frame {
    pub k: Sig,
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
    /// What the keyboard covers, while it's up.
    pub keyboard: f32,
    /// The text size, as the layout's scale.
    pub zoom: f32,
    /// Reduce Motion is on.
    pub still: bool,
}

impl Frame {
    /// Room a list leaves at its end, so its last row clears the dock.
    pub fn end(&self) -> f32 {
        (dock_bottom(self.bottom) + DOCK_H + 24.0).max(self.keyboard + 24.0)
    }
}

/// How far the dock sits above the screen's edge (the web's `max(safe-area, 12px)`).
fn dock_bottom(safe: f32) -> f32 {
    safe.max(DOCK_MARGIN)
}

/// The system's text size, as the whole layout's scale, stopped where score rows would break.
pub fn text_zoom(system: f32) -> f32 {
    system.clamp(0.9, 1.3)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // The phone's own light or dark, unless the app was given one; `match_status_bar` follows.
    let dark = s.dark.unwrap_or_else(|| cx.system_dark());
    let zoom = text_zoom(cx.system_text_scale());
    cx.zoom(zoom);
    let [top, _, bottom, _] = cx.safe_area().map(|v| v / zoom);
    let f = Frame {
        k: look::sig(dark),
        width: cx.window_size().0,
        height: cx.window_size().1,
        top,
        bottom,
        keyboard: cx.keyboard_inset() / zoom,
        zoom,
        still: cx.is_reduced_motion(),
    };
    crate::media::begin_frame(cx.env().scale, dark);
    let root = col().key("root").w_full().h_full().fill(f.k.bg);
    if matches!(s.auth, Auth::Checking | Auth::SignedOut(_) | Auth::Waiting) {
        return root.child(sign_in::view(s, f));
    }
    line::stage::begin(f);
    let mut root = root.child(nav::view(s, f)).child(line::stage::over(f)).child(dock(s, f));
    line::stage::end();
    if s.phone.account {
        root = root.child(account_sheet(s, f));
    }
    if s.phone.live_list {
        root = root.child(sheet("live-list", "Live now", f, timeline::live_list(s, f), |s| s.phone.live_list = false));
    }
    root = root.children(timeline::catch_up(s, f)).children(outlook::sheet(s, f));
    if let Some(sheet) = predictions::sheets(s, f) {
        root = root.child(sheet);
    }
    root = root.children(share::sheet(s, f));
    // Over the keyboard, while a bid, or a number of contracts, is typed.
    let up = Frame { bottom: f.bottom.max(f.keyboard), ..f };
    root = root.children(moves::sheet(s, up));
    #[cfg(feature = "lineup")]
    {
        root = root.children(lineup::sheet(s, f));
    }
    #[cfg(feature = "cash-out")]
    {
        root = root.children(cash_out::sheet(s, up));
    }
    root.children(fantasy::who_has(s, f)).children(following::picker(s, f)).children(notice(s, f)).children(react::bar(s, f))
}

/// What the last action said, over the dock for a few seconds; a tap puts it away.
fn notice(s: &State, f: Frame) -> Option<El> {
    let n = s.notice.as_ref()?;
    let k = f.k;
    let words = row()
        .key("notice")
        .role("alert")
        .label(n.text.clone())
        .w_full()
        .min_w(0.0)
        .min_h(TOUCH)
        .center_y()
        .px(16.0)
        .py(10.0)
        .radius(14.0)
        .fill(k.fg)
        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.3))
        .child(wrapping(n.text.clone()).font(TEXT_SM).color(k.bg).w(0.0).grow(1.0))
        .transition(Transition::offset(0.0, 24.0))
        .on_press(|s: &mut State| s.notice = None);
    Some(row().pin(Some(16.0), None, Some(16.0), Some(dock_bottom(f.bottom) + DOCK_H + 12.0)).raise().child(words))
}

// ---------------------------------------------------------------- The dock

/// The tab a Scope belongs to: Following's and a League's (or any other) are Games'.
fn tab_of(s: &State) -> usize {
    let scope = s.phone.wanted_tab.as_deref().unwrap_or(&s.scope);
    TABS.iter().position(|t| t.0 == scope).unwrap_or(0)
}

/// The Scopes (layout/AppNav.tsx) this build has: an aluminium tray, the current key a raised cap that
/// slides between them.
fn dock(s: &State, f: Frame) -> El {
    let k = f.k;
    // The same three for everyone, whatever the server or the first load says: one with nothing in it yet says how to fill it.
    let all = TABS;
    let width = (f.width - 32.0).min(448.0).min(KEY_MAX * all.len() as f32 + 12.0);
    let inner = width - 12.0;
    let cell = inner / all.len() as f32;
    let active = tab_of(s);
    let g = k.glass.expect("the phone's own colours");
    let quiet = k.muted;
    let ink = k.fg;
    // "PREDICTIONS" has a quarter of a small phone: the label gives before the key does.
    let label = TextStyle::new((cell / 7.6).min(10.5), 700.0).mono();
    let mut keys = row().absolute(6.0, 0.0).w(inner).h(DOCK_H).role("tablist").label("Main");
    for (i, (scope, name)) in all.iter().enumerate() {
        let on = i == active;
        let scope = scope.to_string();
        let glyph = el().size(28.0, 24.0).center().child(icon(icons::scope(&scope), 22.0).color(if on { ink } else { quiet }));
        keys = keys.child(
            col()
                .key(format!("tab-{scope}"))
                .role("tab")
                .label(name.to_string())
                .checked(on)
                .focusable(true)
                .w(cell)
                .h(DOCK_H)
                .center()
                .gap(3.0)
                .child(glyph)
                .child(text(name.to_uppercase()).font(label).color(if on { ink } else { quiet }))
                .on_press(move |s: &mut State, tx: &mut rune::Tx| pick_tab(s, &scope, tx)),
        );
    }
    el().key("dock")
        .pin(Some((f.width - width) / 2.0), None, None, Some(dock_bottom(f.bottom)))
        .size(width, DOCK_H)
        .raise()
        .radius(DOCK_H / 2.0)
        .fill(g.top)
        .gradient(g.top, g.bottom)
        .border_gradient(1.0, g.rim_top, g.rim_bottom)
        // What scrolls under it stops at its edge.
        .box_shadow(Shadow {
            x: 0.0,
            y: 10.0,
            blur: 22.0,
            spread: -8.0,
            color: rune::Color::BLACK.alpha(if k.dark { 0.9 } else { 0.25 }),
            inset: false,
        })
        .child(line::stage::pill([inner, DOCK_H], cell, active, k))
        // Where the light is going, for what reads the layout.
        .child(el().key("dock-cap").absolute(6.0 + cell * active as f32, 6.0).size(cell, DOCK_H - 12.0).inert())
        .child(keys)
}

/// A key on the dock: its Scope (Games goes back to the filter last chosen under it), from under any
/// Game or Play. The current one again goes back to the Timeline, then to its top.
fn pick_tab(s: &mut State, scope: &str, tx: &mut rune::Tx) {
    let over = nav::home(s, tx);
    if s.scopes.is_none() {
        s.phone.wanted_tab = Some(scope.to_string());
        return;
    }
    let on_all = crate::timeline::is_games(&s.scope);
    if scope == s.scope || (scope == "all" && on_all) {
        if !over && !s.clear_narrowing() {
            tx.scroll_to_y(timeline::SCROLL, 0.0);
        }
        return;
    }
    let target = match scope {
        "all" => s.games_filter(),
        other => other.to_string(),
    };
    tx.haptic(rune::Haptic::Selection);
    s.phone.board_gone = false;
    s.select_scope(&target);
    tx.scroll_to_instant(timeline::SCROLL, 0.0, 0.0);
}

// ---------------------------------------------------------------- The header

/// The header over every tab: the Sports Day (a tap opens the day chips), a lost connection,
/// Highlights and the account.
fn header(s: &State, f: Frame) -> El {
    let k = f.k;
    let day = if s.view.today.is_empty() { "Today".into() } else { crate::timeline::day_title(s.view.sports_day(), &s.view.today) };
    let open = s.view.day_picker;
    let title = row()
        .key("day")
        .role("button")
        .label(format!("{day}. Choose a day"))
        .checked(open)
        .focusable(true)
        .h(TOUCH)
        .gap(4.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(text(day).font(TextStyle::new(20.0, 800.0).tracking(-0.4)).color(k.fg).truncate().shrink().min_w(0.0))
        .child(icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 16.0).color(k.muted))
        .on_press(|s: &mut State| s.view.day_picker = !s.view.day_picker);
    // Said only when it's missing: orange means a live Game, not this.
    let lost = match &s.conn {
        Conn::Reconnecting(_) => Some("RECONNECTING"),
        Conn::Offline(_) => Some("OFFLINE"),
        _ => None,
    };
    // Large text on a small phone, or a lost connection to say: the spark alone.
    let wide = f.width >= 300.0 && lost.is_none();
    let on = s.view.highlights;
    let highlights = row()
        .key("highlights")
        .role("button")
        .label("Highlights")
        .checked(on)
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .child({
            let r = row().h(36.0).px(12.0).gap(6.0).center_y().radius(18.0);
            let r = if on { r.fill(k.fg) } else { key_cap(r, false, k) };
            let ink = if on { k.bg } else { k.muted };
            r.child(icon(&icons::SPARK, 14.0).color(ink)).child(if wide {
                text("HIGHLIGHTS").font(LABEL_3XS_BOLD).color(ink)
            } else {
                el()
            })
        })
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.view.highlights = !s.view.highlights;
            tx.haptic(rune::Haptic::Selection);
        });
    let who = s.viewer.clone().unwrap_or_default();
    let account = el()
        .key("account")
        .role("button")
        .label("Account")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(
            key_cap(el().size(36.0, 36.0).radius(18.0).center(), false, k)
                // Before the first load there's no name to take them from.
                .child(if who.is_empty() {
                    icon(&icons::PERSON, 18.0).color(k.fg)
                } else {
                    text(initials(&who)).font(TextStyle::new(12.0, 800.0)).color(k.fg)
                }),
        )
        .on_press(|s: &mut State| s.phone.account = true);
    let mut bar = row().w_full().h(52.0).pl(16.0).pr(12.0).gap(8.0).center_y().child(title);
    if let Some(t) = lost {
        bar = bar.child(row().key("conn").role("status").gap(6.0).center_y().child(led_off(k)).child(label(t, k)));
    }
    bar = bar.child(el().w(0.0).grow(1.0)).child(highlights).child(account);
    let mut h = col().key("header").w_full().pt(f.top).fill(k.bg).border_sides([0.0, 0.0, 1.0, 0.0], k.border).child(bar);
    if open {
        h = h.child(timeline::day_strip(s, f));
    } else if s.phone.board_gone {
        h = h.child(timeline::ticker(s, f));
    }
    h
}

// ---------------------------------------------------------------- The account sheet

/// A sheet from the bottom edge, over a dimmed screen; a tap outside closes it.
fn sheet(key: &'static str, name: &str, f: Frame, body: El, close: fn(&mut State)) -> El {
    let k = f.k;
    let g = k.glass.expect("the phone's own colours");
    let panel = col()
        .key(key)
        .role("dialog")
        .label(name.to_string())
        .modal(true, close)
        .w_full()
        .px(16.0)
        .pt(8.0)
        .pb(f.bottom + 16.0)
        .gap(12.0)
        .corners([24.0, 24.0, 0.0, 0.0])
        .fill(k.surface)
        .gradient(k.surface, g.bottom)
        .border_gradient(1.0, g.rim_top, k.surface)
        .transition(Transition::offset(0.0, 320.0))
        .transition_motion(Spring::new(0.38, 0.0), Spring::new(0.25, 0.0))
        .child(row().w_full().center().child(el().size(36.0, 5.0).radius(2.5).fill(k.border)))
        .child(body);
    col()
        .key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .raise()
        .justify_end()
        .fill(rune::Color::BLACK.alpha(0.4))
        .child(panel)
}

fn account_sheet(s: &State, f: Frame) -> El {
    let k = f.k;
    let who = s.viewer.clone().unwrap_or_else(|| "Signed in".into());
    let out = if s.is_demo() { "Leave the demo" } else { "Sign out" };
    let predictions = menu_row("menu-predictions", "Predictions", &icons::PREDICTIONS, k).on_press(|s: &mut State, tx: &mut rune::Tx| {
        s.phone.account = false;
        nav::open(s, nav::Page::Predictions, tx);
    });
    let leagues = menu_row("menu-fantasy", "Fantasy", &icons::FANTASY, k).on_press(|s: &mut State, tx: &mut rune::Tx| {
        s.phone.account = false;
        nav::open(s, nav::Page::Fantasy, tx);
    });
    let following = menu_row("menu-following", "Following", &icons::FOLLOWS, k).on_press(|s: &mut State, tx: &mut rune::Tx| {
        s.phone.account = false;
        nav::open(s, nav::Page::Following, tx);
    });
    let settings = menu_row("menu-settings", "Settings", &icons::SETTINGS, k).on_press(|s: &mut State, tx: &mut rune::Tx| {
        s.phone.account = false;
        nav::open(s, nav::Page::Settings, tx);
    });
    let body = col()
        .w_full()
        .gap(12.0)
        .child(
            col()
                .gap(2.0)
                .py(4.0)
                .child(text(who).font(TITLE).color(k.fg))
                .child(text(s.config.host().to_string()).font(LABEL_3XS).color(k.muted)),
        )
        .child(predictions)
        .child(leagues)
        .child(following)
        .child(settings)
        .child(wide_key("sign-out", out, false, k).on_press(|s: &mut State| {
            s.phone.account = false;
            sign_in::sign_out(s);
        }));
    sheet("account-sheet", "Account", f, body, |s| s.phone.account = false)
}

/// A place in the account's menu (AppHeader.tsx `MenuItem`).
fn menu_row(key: &'static str, name: &str, glyph: &'static rune::Icon, k: Sig) -> El {
    row()
        .key(key)
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(52.0)
        .gap(12.0)
        .center_y()
        .press_scale(0.98)
        .child(well(el().size(36.0, 36.0).radius(10.0).center(), k).child(icon(glyph, 18.0).color(k.fg)))
        .child(text(name.to_string()).font(TextStyle::new(16.0, 600.0)).color(k.fg).w(0.0).grow(1.0).min_w(0.0))
        .child(icon(&icons::CHEVRON_RIGHT, 16.0).color(k.muted))
}

/// A key as wide as its column.
fn wide_key(key: &'static str, name: &str, primary: bool, k: Sig) -> El {
    wide_key_with(key, name, primary, None, k)
}

/// `wide_key` with a mark before its name.
fn wide_key_with(key: &'static str, name: &str, primary: bool, mark: Option<El>, k: Sig) -> El {
    let e = row().key(key).role("button").label(name.to_string()).focusable(true).w_full().h(50.0).center().radius(25.0).press_scale(0.98);
    let e = if primary { e.fill(k.fg) } else { key_cap(e, false, k) };
    let e = match mark {
        Some(m) => e.gap(10.0).child(m),
        None => e,
    };
    e.child(text(name.to_string()).font(TextStyle::new(16.0, 700.0)).color(if primary { k.bg } else { k.fg }))
}

// ---------------------------------------------------------------- The app

/// Behind another app, `/live` is let go. In front again, it's asked to answer or opened, reads
/// what it missed, a new Sports Day is noticed, and Kalshi and Fantasy are read again if that was a while ago.
fn on_visibility(s: &mut State, visible: bool, _: &mut rune::Tx) {
    line::stage::on_visibility(visible);
    crate::live::in_front(visible);
    moves::on_visibility(s, visible);
    alerts::on_visibility(s, visible);
    card::on_visibility(s, visible);
    #[cfg(feature = "lineup")]
    lineup::on_visibility(s, visible);
    #[cfg(feature = "cash-out")]
    cash_out::on_visibility(s, visible);
    if visible {
        s.phone.tried = None; // a first load that failed is tried again now
        s.phone.predictions.look_again();
        s.phone.fantasy.look_again();
        s.phone.ask.look_again();
        s.phone.accounts.look_again();
        s.phone.refresh.came_back();
        s.check_clock(chrono::Utc::now());
    }
}

/// How often a first load that failed is tried again.
const BOOT_RETRY: Duration = Duration::from_secs(10);
/// How long a notice stays.
const NOTICE: Duration = Duration::from_secs(6);

/// "Try again": the first load, or the day shown.
fn try_again(s: &mut State) {
    if s.query.is_none() {
        s.phone.tried = Some(Instant::now());
        s.boot_again();
    } else {
        timeline::refresh(s);
    }
}

/// The first load failed: try again now and then, until it's in.
fn keep_booting(s: &mut State, tx: &mut rune::Tx) -> bool {
    let failed = matches!(s.auth, Auth::SignedIn { .. }) && s.query.is_none() && s.error.is_some();
    if !failed || s.conn == Conn::Connecting {
        return false;
    }
    let since = s.phone.tried.map_or(BOOT_RETRY, |at| at.elapsed());
    if since < BOOT_RETRY {
        tx.wake_after(BOOT_RETRY - since);
        return false;
    }
    try_again(s);
    true
}

/// Put a notice away once it's been up long enough.
fn settle_notice(s: &mut State, tx: &mut rune::Tx) -> bool {
    if s.notice.is_none() {
        s.phone.told = None;
        return false;
    }
    let up = s.phone.told.get_or_insert_with(Instant::now).elapsed();
    if up < NOTICE {
        tx.wake_after(NOTICE - up);
        return false;
    }
    s.notice = None;
    true
}

/// A sheet slides in with nothing else changing, and the system isn't told where it came to rest:
/// VoiceOver and Switch Control would go by where it started. Draw it once more when it's there.
fn settle_sheet(s: &mut State, tx: &mut rune::Tx) -> bool {
    const SLIDE: Duration = Duration::from_millis(600);
    let conflict = outlook::sheet_up(s);
    let p = &mut s.phone;
    let up = p.account
        || p.live_list
        || p.predictions.portfolio
        || p.predictions.picking.is_some()
        || p.reacting.is_some()
        || p.share.open.is_some()
        || p.fantasy.who_has_up;
    let up = up || conflict || p.moves.sheet_up();
    #[cfg(feature = "lineup")]
    let up = up || p.lineups.quick.is_some();
    #[cfg(feature = "cash-out")]
    let up = up || p.sales.open.is_some() || s.cash.is_some();
    if !up {
        p.sheet_since = None;
        return false;
    }
    let (since, drawn) = p.sheet_since.get_or_insert_with(|| (Instant::now(), false));
    if *drawn {
        return false;
    }
    let left = SLIDE.saturating_sub(since.elapsed());
    if !left.is_zero() {
        tx.wake_after(left);
        return false;
    }
    *drawn = true;
    true
}

/// The status bar's ink against the app's own light or dark, when it isn't the phone's.
fn match_status_bar(s: &mut State, tx: &mut rune::Tx) {
    if s.phone.bar_dark == s.dark {
        return;
    }
    s.phone.bar_dark = s.dark;
    let style = match s.dark {
        Some(true) => rune::StatusBarStyle::Light,
        Some(false) => rune::StatusBarStyle::Dark,
        None => rune::StatusBarStyle::Auto,
    };
    tx.set_system_chrome(rune::SystemChrome::new().status_bar_style(style));
}

/// `SPORTSLINE_OPEN=game:ID`, `box:ID`, `play:ID`, `player:ID`, `team:ID`, `roster:ID`,
/// `scope:NAME`, `feed:NAME`, `need:NAME`, `need-game:ID`, `conflict:GAME/ID`, `predictions:`, `prediction:ID`, `share:ID`, `fantasy:`, `league:ID`, `standings:ID` (and the
/// league's other tabs) `matchup:ID`, `table:LEAGUE`,
/// `menu:`, `live-list:`, `big-night:` (or `big-night:claim`, its sheet) or `who-has:` on the demo, for screenshots (`feed` and `need` scroll past the tiles;
/// `lineup:ID+SCENE` is one of a Lineup's named states).
fn open_first(s: &mut State, tx: &mut rune::Tx) -> bool {
    if s.query.is_none() {
        return false;
    }
    let Some(what) = s.phone.open_first.take() else { return false };
    // `lineup:ID+SCENE`: in one of the Lineups' named states.
    #[cfg(feature = "lineup")]
    let (what, scene) = what.split_once('+').map_or((what.clone(), None), |(w, n)| (w.to_string(), Some(n.to_string())));
    let Some((kind, id)) = what.split_once(':') else { return false };
    let id = id.to_string();
    match kind {
        "play" => nav::open(s, nav::Page::Play(id), tx),
        "player" => nav::open(s, nav::Page::Player(id), tx),
        "scope" => s.select_scope(&id),
        "share" => {
            nav::open(s, nav::Page::Prediction(id.clone()), tx);
            share::open(s, &id);
        }
        "feed" => {
            s.select_scope(&id);
            tx.scroll_to_instant("timeline-scroll", 0.0, 710.0);
        }
        // `need:all`, `need:league:nba`.
        "need" => {
            s.phone.outlook.need = true;
            s.select_scope(&id);
            tx.scroll_to_instant("timeline-scroll", 0.0, 710.0);
        }
        // The demo's Plays as they'd come, on Games or in one Game.
        "tick" if s.is_demo() => {
            s.ticker.on = true;
            if !id.is_empty() {
                nav::open(s, nav::Page::Game(id), tx);
            }
        }
        "need-game" => {
            s.phone.outlook.need = true;
            nav::open(s, nav::Page::Game(id), tx);
        }
        // `conflict:GAME/ID`, its sheet over Need.
        "conflict" => {
            s.phone.outlook.need = true;
            s.phone.outlook.conflict = id.split_once('/').map(|(g, c)| (g.into(), c.into()));
        }
        "predictions" => nav::open(s, nav::Page::Predictions, tx),
        // The demo's combo cashed out with a Leg still live (`sold:`), or in part and then lost (`sold:partly`); with
        // `-share`, its sheet, and `-share-hidden` or `-share-story`, that one.
        #[cfg(debug_assertions)]
        "sold" if s.is_demo() => {
            let (how, sheet) = id.split_once("-share").map_or((id.as_str(), None), |(how, which)| (how, Some(which)));
            share::scene(s, how);
            nav::open(s, nav::Page::Prediction("pr_3".into()), tx);
            if let Some(which) = sheet {
                share::open_as(s, "pr_3", which);
            }
        }
        // A combo of every kind of Leg.
        #[cfg(debug_assertions)]
        "legs" if s.is_demo() => {
            legs::scene(s, id.trim_end_matches("-open"));
            if id.ends_with("-open") {
                legs::toggle(s, "pr_3", 0);
            }
            s.phone.predictions.open_leg = id.parse().ok().map(|i| ("pr_3".into(), i));
            nav::open(s, nav::Page::Prediction("pr_3".into()), tx);
        }
        // The sign-in screen: as it opens, after an error, or waiting.
        #[cfg(debug_assertions)]
        "sign-in" => {
            s.signed_out((id == "error").then(|| "That sign-in didn't finish. Start again.".into()));
            door::scene(s, &id);
            if id == "waiting" {
                s.auth = Auth::Waiting;
            }
        }
        #[cfg(all(debug_assertions, feature = "cash-out"))]
        "cash-out" if s.is_demo() => {
            nav::open(s, nav::Page::Prediction(id.clone()), tx);
            cash_out::open(s, &id);
        }
        "big-night" if s.is_demo() => big_night::scene(s, id == "claim"),
        // Old prices, sold ones and a Leg settled in between: the list, or one.
        "mixed" if s.is_demo() => {
            crate::app::mixed(s);
            nav::open(s, if id.is_empty() { nav::Page::Predictions } else { nav::Page::Prediction(id) }, tx);
        }
        "prediction" => nav::open(s, nav::Page::Prediction(id), tx),
        "fantasy" => nav::open(s, nav::Page::Fantasy, tx),
        "following" => nav::open(s, nav::Page::Following, tx),
        "settings" => nav::open(s, nav::Page::Settings, tx),
        // `delete:`, or `delete:failed`, `delete:going`.
        #[cfg(debug_assertions)]
        "delete" if s.is_demo() => {
            nav::open(s, nav::Page::DeleteAccount, tx);
            door::scene(s, &id);
        }
        // `setup:predictions` or `setup:fantasy`, the tab as a new person finds it; `account:espn/none`, one of
        // the states connecting goes through (accounts/scenes.rs).
        #[cfg(debug_assertions)]
        "setup" if s.is_demo() => accounts::scenes::tab(s, &id),
        #[cfg(debug_assertions)]
        "account" if s.is_demo() => accounts::scenes::account(s, &id, tx),
        // `connect:espn`, or `connect:sleeper/NAME`: for real, on a local server.
        #[cfg(debug_assertions)]
        "connect" => accounts::scenes::connect(s, &id, tx),
        "last-night" => nav::open(s, nav::Page::LastNight, tx),
        "menu" => s.phone.account = true,
        "live-list" => s.phone.live_list = true,
        "picker" => following::open_picker(s),
        // `table:nba`, or `table:nba/TEAM`.
        "table" => {
            let (league, team) = id.split_once('/').map_or((id.as_str(), None), |(l, t)| (l, Some(t.to_string())));
            if let Some(l) = crate::api::League::ALL.into_iter().find(|l| l.slug() == league) {
                nav::open(s, nav::Page::Standings(l, team), tx);
            }
        }
        // `day:LEAGUE/PERIOD`, another day of its Matchup.
        #[cfg(debug_assertions)]
        "day" => {
            if let Some((id, day)) = id.split_once('/') {
                nav::open(s, nav::Page::League(id.into()), tx);
                s.set_day(id, day.parse().ok());
            }
        }
        "who-has" if s.is_demo() => s.offer_who_has(crate::api::fantasy_extras::demo::who_has()),
        "matchup" | "league" | "standings" | "what-if" | "players" | "activity" | "history" | "lineup" => {
            nav::open(s, nav::Page::League(id.clone()), tx);
            league::change(s, &id, |l| {
                l.what_if = kind == "what-if";
                l.tab = match kind {
                    "standings" | "what-if" => league::Tab::Standings,
                    "players" => league::Tab::Players,
                    "activity" => league::Tab::Activity,
                    "history" => league::Tab::History,
                    #[cfg(feature = "lineup")]
                    "lineup" => league::Tab::Roster,
                    "league" => league::Tab::League,
                    _ => league::Tab::Matchup,
                };
            });
        }
        "team" | "roster" => {
            nav::open(s, nav::Page::Team(id), tx);
            if kind == "roster" {
                s.set_team_tab(app::entity::TeamTab::Roster);
            }
        }
        _ => {
            s.phone.games.entry(id.clone()).or_default().tab = (kind == "box").then_some(outlook::Tab::Box);
            nav::open(s, nav::Page::Game(id), tx);
        }
    }
    #[cfg(feature = "lineup")]
    if let Some((_, set)) = lineup::SCENES.iter().find(|(name, _)| s.is_demo() && Some(*name) == scene.as_deref()) {
        set(s);
    }
    true
}

/// The tab tapped while the first load was on its way.
fn go_to_wanted(s: &mut State, tx: &mut rune::Tx) -> bool {
    if s.scopes.is_none() {
        return false;
    }
    let Some(tab) = s.phone.wanted_tab.take() else { return false };
    if tab != "all" {
        pick_tab(s, &tab, tx);
    }
    true
}

fn poll(s: &mut State, now: f64, tx: &mut rune::Tx) -> bool {
    let mut changed = app::poll_data(s, now, tx);
    changed |= go_to_wanted(s, tx) | door::poll(s, tx);
    match_status_bar(s, tx);
    changed |= keep_booting(s, tx) | settle_notice(s, tx) | settle_sheet(s, tx) | open_first(s, tx);
    changed |= nav::poll(s, tx);
    changed |= moves::poll(s, tx);
    #[cfg(feature = "lineup")]
    {
        changed |= lineup::poll(s, tx);
    }
    changed |= refresh::poll(s, tx) | outlook::poll(s, tx);
    changed |= alerts::poll(s, tx);
    card::poll(s);
    share::draw(s);
    last_night::poll(s);
    #[cfg(feature = "cash-out")]
    {
        changed |= cash_out::poll(s, tx);
    }
    if s.phone.refreshing && !s.page_loading && !s.phone.refresh.asked() {
        s.phone.refreshing = false;
        changed = true;
    }
    changed |= line::stage::poll(s, now, tx);
    // Signed in, refused or cancelled: the system's sheet has nothing left to show.
    #[cfg(target_os = "ios")]
    if s.auth != Auth::Waiting {
        s.phone.attempt = None;
        if !s.phone.accounts.uses_sheet() {
            auth_sheet::close();
        }
    }
    changed
}

fn setup(s: &mut State, _: rune::Waker) {
    alerts::install();
    card::setup(s);
    s.phone.refresh.came_back();
    let prefs = crate::prefs::load();
    s.phone.predictions.dismissed = prefs.sharp_dismissed;
    s.phone.outlook.need = prefs.games_need;
    if let Some(dir) = crate::prefs::dir() {
        moves::load(s, moves::record::Book::Dir(dir));
    }
    #[cfg(feature = "lineup")]
    if let Some(dir) = crate::prefs::dir() {
        lineup::load(s, moves::record::Book::Dir(dir));
    }
    #[cfg(feature = "cash-out")]
    if let Some(dir) = crate::prefs::dir() {
        cash_out::load(s, cash_out::sale::Book::Dir(dir));
    }
    if cfg!(debug_assertions) {
        s.phone.open_first = std::env::var("SPORTSLINE_OPEN").ok();
        if std::env::var_os("SPORTSLINE_DEMO").is_some() {
            return s.start_demo();
        }
    }
    app::resume(s);
}

pub fn build() -> App<State> {
    let spec = AppSpec { poll: Some(poll), setup: Some(setup), ..AppSpec::new("Sportsline", (390.0, 844.0), app::init, view) };
    #[cfg(feature = "lineup")]
    let spec = AppSpec { scenes: lineup::SCENES, ..spec };
    App::new(spec).on_visibility(on_visibility).on_remote_notification_token(alerts::on_token).on_open_url(card::on_open_url)
}

/// Development builds in the simulator: a tapped Alert opens the app with none of `ios/run.sh`'s
/// environment, so it's kept in a file there (`dev.env`, a `NAME=value` a line).
#[cfg(all(debug_assertions, target_os = "ios", target_abi = "sim"))]
fn dev_env() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let all = std::fs::read_to_string(std::path::Path::new(&home).join("Documents/dev.env")).unwrap_or_default();
    for (k, v) in all.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| std::env::var_os(k).is_none()) {
        // SAFETY: first thing in `main`; nothing else runs yet.
        unsafe { std::env::set_var(k, v) };
    }
}

pub fn run() {
    #[cfg(all(debug_assertions, target_os = "ios", target_abi = "sim"))]
    dev_env();
    crate::prefs::enable();
    alerts::prepare();
    card::prepare(&Config::from_env().base);
    let app = build();
    crate::backend::install(app.handle());
    crate::media::start(&Config::from_env().base);
    app.run();
}

pub(crate) use predictions::{card as prediction_card, wraps};

/// The demo's Predictions come out as its Games do: a Leg on the winner of a Game that's now Final, and what it pays.
pub(crate) fn demo_result(s: &mut State) {
    let games = &s.tl.games;
    let app::Load::Ready((all, _)) = &mut s.preds else { return };
    for p in all.predictions.iter_mut().filter(|p| p.status == "open") {
        let mut new = false;
        for l in p.legs.iter_mut().filter(|l| l.pending() && l.progress.is_none()) {
            let Some(g) = l.game.as_ref().and_then(|g| games.get(&g.id)).filter(|g| g.status == "final") else { continue };
            let home = g.score.home > g.score.away;
            let winner = if home { &g.home_team } else { &g.away_team };
            let won = l.team_id.as_deref() == Some(&winner.id);
            (l.status, l.chance, new) = (if won { "won" } else { "lost" }.into(), None, true);
        }
        if new && p.legs.iter().all(|l| !l.pending()) {
            let won = p.legs.iter().all(|l| l.status == "won");
            let pays = if won { p.contracts } else { 0.0 };
            p.status = "settled".into();
            p.result = Some(if won { "won" } else { "lost" }.into());
            (p.payout, p.pnl) = (Some(pays), Some(pays - p.cost));
        }
    }
}
