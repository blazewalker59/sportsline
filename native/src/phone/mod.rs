//! The iPhone app's front end (docs/design/iphone.md): one `State`, reducer and API with the Mac
//! app, drawn as the web app looks at phone width, with a phone's navigation. Built only with the
//! `phone` feature, so none of it is in the Mac app. The binary is `bin/sportsline-phone.rs`; on
//! a Mac it runs headless (`--snap`), which is how most of its screens are drawn and tested.

#[cfg(target_os = "ios")]
mod auth_sheet;
// Only a phone's sheet answers; a Mac just draws and tests this.
#[cfg_attr(any(not(target_os = "ios"), feature = "loopback"), allow(dead_code))]
mod connect;
mod icons;
mod play_text;
#[cfg_attr(any(not(target_os = "ios"), feature = "loopback"), allow(dead_code))]
mod sign_in;
mod timeline;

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
/// The smallest thing a finger is asked to hit.
pub const TOUCH: f32 = 44.0;

/// The server's tabs this build has finished (docs/design/iphone.md, "Builds"). The rest aren't
/// shown at all, rather than leading to a stub.
const TABS: [&str; 2] = ["following", "all"];
/// The widest a key on the dock gets, so two of them don't stretch across the screen.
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
}

impl Frame {
    /// Room a list leaves at its end, so its last row clears the dock.
    pub fn end(&self) -> f32 {
        dock_bottom(self.bottom) + DOCK_H + 24.0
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
    // The phone's own light or dark: Rune's pinned revision can't restyle the status bar.
    let dark = s.dark.unwrap_or_else(|| cx.system_dark());
    let zoom = text_zoom(cx.system_text_scale());
    cx.zoom(zoom);
    let [top, _, bottom, _] = cx.safe_area().map(|v| v / zoom);
    let f = Frame { k: sig(dark), width: cx.window_size().0, height: cx.window_size().1, top, bottom };
    crate::media::begin_frame(cx.env().scale, dark);
    let root = col().key("root").w_full().h_full().fill(f.k.bg);
    if matches!(s.auth, Auth::Checking | Auth::SignedOut(_) | Auth::Waiting) {
        return root.child(sign_in::view(s, f));
    }
    let mut root = root.child(timeline::view(s, f)).child(dock(s, f));
    if s.phone.account {
        root = root.child(account_sheet(s, f));
    }
    if s.phone.live_list {
        root = root.child(sheet("live-list", "Live now", f, timeline::live_list(s, f), |s| s.phone.live_list = false));
    }
    root
}

// ---------------------------------------------------------------- The dock

/// The tab a Scope belongs to: a League's (or any other) is All's.
fn tab_of<'a>(s: &'a State, tabs: &[&'a str]) -> usize {
    tabs.iter().position(|t| *t == s.scope).or_else(|| tabs.iter().position(|t| *t == "all")).unwrap_or(0)
}

/// The Scopes (layout/AppNav.tsx) this build has: an aluminium tray, the current key a raised cap that
/// slides between them and carries an orange light.
fn dock(s: &State, f: Frame) -> El {
    let k = f.k;
    let all: Vec<(&str, &str)> = match &s.scopes {
        Some(sc) => sc.tabs.iter().filter(|t| TABS.contains(&t.scope.as_str())).map(|t| (t.scope.as_str(), t.label.as_str())).collect(),
        None => vec![],
    };
    if all.is_empty() {
        return el();
    }
    let width = (f.width - 32.0).min(448.0).min(KEY_MAX * all.len() as f32 + 12.0);
    let inner = width - 12.0;
    let cell = inner / all.len() as f32;
    let scopes: Vec<&str> = all.iter().map(|t| t.0).collect();
    let active = tab_of(s, &scopes);
    let (fill, ink, quiet, edge) = if k.dark {
        (rgb(0x1c1c1c), k.fg, rgb(0xa9a8a2), rune::Color::BLACK.alpha(0.6))
    } else {
        (rgb(0xdcdbd4), k.fg, rgb(0x4a4a46), rune::Color::BLACK.alpha(0.1))
    };
    let cap = el()
        .key("dock-cap")
        .absolute(6.0, 6.0)
        .size(cell, DOCK_H - 12.0 - 2.0)
        .radius(22.0)
        .fill(k.key_top)
        .gradient(k.key_top, k.key_bottom)
        .box_shadow(Shadow { x: 0.0, y: 2.0, blur: 0.0, spread: 0.0, color: k.key_edge, inset: false })
        .box_shadow(Shadow { x: 0.0, y: 4.0, blur: 8.0, spread: -4.0, color: k.key_shade, inset: false })
        .offset(cell * active as f32, 0.0)
        .offset_motion(Spring::new(0.38, 0.25));
    // "PREDICTIONS" has a quarter of a small phone: the label gives before the key does.
    let label = TextStyle::new((cell / 7.6).min(11.0), 700.0).mono();
    let mut keys = row().absolute(6.0, 0.0).w(inner).h(DOCK_H).role("tablist").label("Main");
    for (i, (scope, name)) in all.iter().enumerate() {
        let on = i == active;
        let scope = scope.to_string();
        let mut glyph = el().size(28.0, 24.0).center().child(icon(icons::scope(&scope), 22.0).color(if on { ink } else { quiet }));
        if on {
            glyph = glyph.child(el().absolute(23.0, -1.0).size(6.0, 6.0).radius(3.0).fill(signal()).shadow(0.0, 6.0, signal().alpha(0.8)));
        }
        keys = keys.child(
            col()
                .key(format!("tab-{scope}"))
                .role("tab")
                .label(if scope == "all" { "All Leagues".to_string() } else { name.to_string() })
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
        .fill(fill)
        .border(1.0, edge)
        .box_shadow(Shadow {
            x: 0.0,
            y: 10.0,
            blur: 26.0,
            spread: -12.0,
            color: rune::Color::BLACK.alpha(if k.dark { 0.8 } else { 0.28 }),
            inset: false,
        })
        .box_shadow(Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: k.highlight, inset: true })
        .child(cap)
        .child(keys)
}

/// A key on the dock: its Scope (All goes back to the League last chosen under it). The current
/// one again lets go of any narrowing, then goes to the top.
fn pick_tab(s: &mut State, scope: &str, tx: &mut rune::Tx) {
    let on_all = s.scope == "all" || s.scope.starts_with("league:");
    if scope == s.scope || (scope == "all" && on_all) {
        if !s.clear_narrowing() {
            tx.scroll_to_y(timeline::SCROLL, 0.0);
        }
        return;
    }
    let target = match scope {
        "all" => s.view.last_league.clone().unwrap_or_else(|| "all".into()),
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
    // Large text on a small phone: the spark alone.
    let wide = f.width >= 300.0;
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
            let r = row().h(36.0).px(12.0).gap(6.0).center_y().radius(10.0);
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
                .child(text(initials(&who)).font(TextStyle::new(12.0, 800.0)).color(k.fg)),
        )
        .on_press(|s: &mut State| s.phone.account = true);
    let mut bar = row().w_full().h(52.0).pl(16.0).pr(12.0).gap(8.0).center_y().child(title);
    // Said only when it's missing: orange means a live Game, not this.
    let lost = match &s.conn {
        Conn::Reconnecting(_) => Some("RECONNECTING"),
        Conn::Offline(_) => Some("OFFLINE"),
        _ => None,
    };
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
        .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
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
        .child(wide_key("sign-out", out, false, k).on_press(|s: &mut State| {
            s.phone.account = false;
            sign_in::sign_out(s);
        }));
    sheet("account-sheet", "Account", f, body, |s| s.phone.account = false)
}

/// A key as wide as its column.
fn wide_key(key: &'static str, name: &str, primary: bool, k: Sig) -> El {
    wide_key_with(key, name, primary, None, k)
}

/// `wide_key` with a mark before its name.
fn wide_key_with(key: &'static str, name: &str, primary: bool, mark: Option<El>, k: Sig) -> El {
    let e = row().key(key).role("button").label(name.to_string()).focusable(true).w_full().h(50.0).center().radius(12.0).press_scale(0.98);
    let e = if primary { e.fill(k.fg) } else { key_cap(e, false, k) };
    let e = match mark {
        Some(m) => e.gap(10.0).child(m),
        None => e,
    };
    e.child(text(name.to_string()).font(TextStyle::new(16.0, 700.0)).color(if primary { k.bg } else { k.fg }))
}

// ---------------------------------------------------------------- The app

/// In front again: the sockets reconnect and read what they missed, and a new Sports Day is
/// noticed. Nothing already here is read again.
fn on_visibility(s: &mut State, visible: bool, _: &mut rune::Tx) {
    if visible {
        crate::live::nudge();
        s.check_clock(chrono::Utc::now());
    }
}

fn poll(s: &mut State, now: f64, tx: &mut rune::Tx) -> bool {
    let mut changed = app::poll_data(s, now, tx);
    if s.phone.refreshing && !s.page_loading {
        s.phone.refreshing = false;
        changed = true;
    }
    // Signed in, refused or cancelled: the system's sheet has nothing left to show.
    #[cfg(target_os = "ios")]
    if s.auth != Auth::Waiting {
        s.phone.attempt = None;
        auth_sheet::close();
    }
    changed
}

fn setup(s: &mut State, _: rune::Waker) {
    app::resume(s);
}

pub fn build() -> App<State> {
    let spec = AppSpec { poll: Some(poll), setup: Some(setup), ..AppSpec::new("Sportsline", (390.0, 844.0), app::init, view) };
    App::new(spec).on_visibility(on_visibility)
}

pub fn run() {
    crate::prefs::enable();
    let app = build();
    crate::backend::install(app.handle());
    crate::media::start(&Config::from_env().base);
    app.run();
}
