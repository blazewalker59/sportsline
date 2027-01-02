//! The views. `view` picks the screen; every screen is a list column and, when something is
//! selected, a detail pane beside it (`split`), under one title bar (`top_bar`).
//!
//! Layout rule: the window's width decides every column's width, never the content's. Columns
//! are `w(0).grow(1)` with `min_w(0)`, text wraps or truncates, and lists cap at `PAGE_MAX`
//! centred in what's left.

mod actions;
pub mod ahead;
mod alerts;
mod fantasy;
pub mod fantasy_extras;
pub mod format;
pub mod images;
pub mod keys;
pub mod matchup;
pub mod narrowing;
mod predictions;
pub(crate) mod record;
mod settings;
pub(crate) mod sharp;
mod sign_in;
pub mod signal;
pub mod theme;
pub(crate) mod timeline;
mod updates;
pub(crate) mod wide;
// The entity pane (Play, Player, Team, Game visuals).
pub(crate) mod boxscore;
pub(crate) mod charts;
pub(crate) mod entity;
pub(crate) mod field;
mod game;
mod play;
mod player;
mod standings;
mod team;

use rune::{Cx, El, ScrollSpec, Spring, Transition, col, row, text};

use crate::app::{Auth, State, Tab};
use crate::live::Conn;
use theme::*;

/// The title bar's height; the traffic lights sit centred in it.
pub const TITLEBAR_H: f32 = 52.0;
/// The detail pane's width beside a list.
pub const PANE_W: f32 = 400.0;
/// The narrowest a list may get beside the pane; below this the pane takes the window.
pub const LIST_MIN_W: f32 = 440.0;
/// A list's widest.
pub const PAGE_MAX: f32 = 720.0;

/// What every builder needs about this frame.
#[derive(Clone, Copy)]
pub struct Ui {
    pub k: Sig,
    pub dark: bool,
    /// Window width in points.
    pub width: f32,
    /// The traffic lights' trailing edge (0 in full screen).
    pub inset: f32,
}

impl Ui {
    /// Is there room for the list and the pane side by side?
    pub fn wide(&self) -> bool {
        self.width >= LIST_MIN_W + PANE_W
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.dark.unwrap_or_else(|| cx.system_dark());
    let ui = Ui { k: sig(dark), dark, width: cx.window_size().0, inset: cx.titlebar_inset() };
    // One keyboard ring everywhere (Signal: 2pt accent, 2pt out), shown only for keyboard
    // focus; controls with their own corner radius or offset still set theirs.
    cx.focus_ring(2.0, 2.0, signal());
    keys::begin_frame(s);
    crate::media::begin_frame(cx.env().scale, dark);
    if matches!(s.auth, Auth::Checking | Auth::SignedOut(_) | Auth::Waiting) {
        let mut root = col().key("root").w_full().h_full().fill(ui.k.bg).child(drag_band(ui)).child(sign_in::view(s, ui));
        // Check for Updates… works before signing in too.
        if let Some(o) = updates::sheet(s, ui) {
            root = root.child(o);
        }
        return root;
    }
    let (list, pane) = match s.tab {
        Tab::Timeline => (timeline::list(s, ui), entity::view(s, ui).or_else(|| timeline::pane(s, ui))),
        Tab::Predictions => (predictions::list(s, ui), predictions::pane(s, ui)),
        Tab::Fantasy => (fantasy::list(s, ui), matchup::pane(s, ui)),
        Tab::Settings => (settings::view(s, ui), None),
    };
    let mut root = col().key("root").w_full().h_full().fill(ui.k.bg).child(top_bar(s, ui)).child(split(list, pane, ui));
    if let Some(n) = actions::notice_bar(s, ui.k) {
        root = root.child(n);
    }
    // Sheets over everything (one at a time: the newest action's).
    let overlay = updates::sheet(s, ui)
        .or_else(|| actions::move_sheet(s, ui))
        .or_else(|| actions::trade_confirm_sheet(s, ui))
        .or_else(|| actions::cash_out_sheet(s, ui))
        .or_else(|| fantasy_extras::who_has_sheet(s, ui));
    if let Some(o) = overlay {
        root = root.child(o);
    }
    // The keyboard's overlays: ⌘K Quick Jump and the ⌘/ shortcuts.
    if let Some(o) = keys::palette(s, ui).or_else(|| keys::help_sheet(s, ui)) {
        root = root.child(o);
    }
    root
}

/// An empty, draggable title band (the sign-in screen has no bar of its own).
fn drag_band(ui: Ui) -> El {
    row().key("titlebar").w_full().h(TITLEBAR_H).window_drag().fill(ui.k.bg)
}

/// The window's title bar: drawn by the app (traffic lights over its leading inset), and it
/// moves the window. Wordmark, the three screens, the server, connection, theme, account.
fn top_bar(s: &State, ui: Ui) -> El {
    let k = ui.k;
    let dark = ui.dark;
    // The screens: one tab bar (← → move between them), each with its ⌘1 ⌘2 ⌘3 hint.
    let mut nav = row().key("nav").gap(2.0).role("tablist").label("Screens").focus_group().shrink().min_w(0.0);
    for (tab, key, label, id) in [
        (Tab::Timeline, "nav-timeline", "TIMELINE", "go.timeline"),
        (Tab::Predictions, "nav-predictions", "PREDICTIONS", "go.predictions"),
        (Tab::Fantasy, "nav-fantasy", "FANTASY", "go.fantasy"),
    ] {
        let on = s.tab == tab;
        nav = nav.child(keys::shortcut(
            row()
                .key(key)
                .role("tab")
                .label(label)
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .center_y()
                .px(9.0)
                .py(7.0)
                .radius(9.0)
                .fill(if on { k.well } else { k.bg })
                .child(text(label).font(LABEL).color(if on { k.fg } else { k.muted }))
                .child(keys::hint_at(id, keys::At::Under, k))
                .on_press(move |s: &mut State| s.go(tab)),
            id,
        ));
    }
    let mut brand = row().key("brand").gap(10.0).center_y().child(led(s.conn == Conn::Live || s.conn == Conn::Demo));
    if ui.width >= 900.0 {
        brand = brand.child(text("SPORTSLINE").font(WORDMARK).color(k.fg));
    }
    let mut right = row().gap(8.0).center_y();
    if ui.width >= 1100.0 && !s.is_demo() {
        right = right.child(text(s.config.host().to_string()).key("host").font(LABEL_LIGHT).color(k.muted).mr(4.0));
    }
    // Quick Jump and the shortcuts, where a mouse user finds the keyboard's features.
    let jump = keys::hinted_pill("quick-jump", "⌕ JUMP", "go.palette", keys::At::Under, k).label("Quick jump").on_press(
        |s: &mut State, tx: &mut rune::Tx| {
            s.open_palette(tx);
        },
    );
    let help = keys::hinted_pill("help-button", "?", "help.shortcuts", keys::At::Under, k).label("Keyboard shortcuts").on_press(
        |s: &mut State, tx: &mut rune::Tx| {
            s.open_help(tx);
        },
    );
    // Light or Graphite, remembered on this Mac (Settings › Display also offers the Mac's own).
    let theme = keys::hinted_pill("theme-toggle", if dark { "☀" } else { "☾" }, "view.theme", keys::At::Under, k)
        .label(if dark { "Light appearance" } else { "Graphite appearance" })
        .on_press(move |s: &mut State| s.set_dark(Some(!dark)));
    let on_settings = s.tab == Tab::Settings;
    let gear = keys::hinted_pill("settings", "⚙", "app.settings", keys::At::Under, k).label("Settings").checked(on_settings).on_press(
        move |s: &mut State| {
            if on_settings {
                s.go(Tab::Timeline)
            } else {
                let last = s.more.settings_tab;
                s.open_settings_tab(last)
            }
        },
    );
    right = right.child(timeline::conn_pill(s, k)).child(jump).child(help).child(gear).child(theme).child(account_key(s, k));
    row()
        .key("titlebar")
        // A landmark F6 visits: the screens and the window's controls.
        .role("banner")
        .label("Title bar")
        .w_full()
        .h(TITLEBAR_H)
        .center_y()
        .gap(14.0)
        // Clear of the traffic lights; in full screen (inset 0) a normal margin.
        .pl(ui.inset + 14.0)
        .pr(14.0)
        .window_drag()
        .child(brand)
        .child(nav)
        .child(row().grow(1.0).min_w(0.0))
        .child(right)
}

fn account_key(s: &State, k: Sig) -> El {
    if s.is_demo() {
        pill("account", "SIGN IN", k).on_press(|s: &mut State| s.signed_out(None))
    } else {
        pill("account", "SIGN OUT", k).on_press(|s: &mut State| crate::app::sign_in::sign_out(s))
    }
}

/// A list and, when something is selected, its pane beside it. A closed pane takes no space;
/// a window too narrow for both shows the pane alone (Close or Esc goes back to the list).
pub fn split(list: El, pane: Option<El>, ui: Ui) -> El {
    let body = row().key("body").w_full().grow(1.0).min_h(0.0);
    match pane {
        None => body.child(list),
        Some(p) if ui.wide() => body.child(list).child(p),
        Some(p) => body.child(p.w(0.0).grow(1.0)),
    }
}

/// A screen's list column: fills what the pane leaves, scrolls, and centres a page of at most
/// `PAGE_MAX` in it.
pub fn list_column(key: &'static str, header: Option<El>, page: El) -> El {
    let mut c = col().key(key).w(0.0).grow(1.0).min_w(0.0).h_full().min_h(0.0);
    if let Some(h) = header {
        c = c.child(header_region(h));
    }
    c.child(
        col()
            .key("list-scroll")
            // The main landmark F6 visits.
            .role("main")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .child(page)
            .scroll(ScrollSpec::default()),
    )
}

/// A screen's pinned header (the Timeline's Scopes and controls): a landmark of its own, so
/// F6 stops there between the title bar and the list.
fn header_region(h: El) -> El {
    col().key("screen-header").role("region").label("Screen controls").w_full().min_w(0.0).child(h)
}

/// `list_column` that pages back on its own when scrolled near the end.
pub fn list_column_paged(key: &'static str, header: Option<El>, page: El) -> El {
    let mut c = col().key(key).w(0.0).grow(1.0).min_w(0.0).h_full().min_h(0.0);
    if let Some(h) = header {
        c = c.child(header_region(h));
    }
    c.child(
        col()
            .key("list-scroll")
            .role("main")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .child(page)
            .scroll(ScrollSpec::default())
            // Live items arriving above keep the reader's place (WS3).
            .scroll_anchor()
            .on_scroll_tail_gap_if(600.0, |s: &mut State, far| {
                if !far {
                    s.load_older();
                }
                false
            }),
    )
}

/// The page inside a list column.
pub fn page(key: &'static str) -> El {
    col().key(key).gap(12.0).px(20.0).pt(10.0).pb(40.0).max_w(PAGE_MAX).w_full().min_w(0.0)
}

/// The detail pane every screen opens beside its list (the web's DetailPane / GamePane): a
/// header with the title, an optional action and Close (Esc closes it too), an optional pinned
/// part, then content that scrolls on its own.
pub fn side_pane(key: &'static str, title: String, action: Option<El>, pinned: Option<El>, body: El, k: Sig) -> El {
    let close = keys::hinted_pill("close-pane", "CLOSE ×", "app.dismiss", keys::At::Corner, k).label("Close").on_press(|s: &mut State| {
        s.close_pane();
    });
    let mut head = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(text(title.to_uppercase()).font(LABEL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0));
    if let Some(a) = action {
        head = head.child(a);
    }
    let mut pane = col()
        .key(key)
        // Beside the list, not modal: the landmark F6 reaches last.
        .role("complementary")
        .label(title)
        .w(PANE_W)
        .h_full()
        .min_h(0.0)
        .px(16.0)
        .pt(4.0)
        .gap(14.0)
        .fill(k.bg)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.border)
        .transition(Transition::offset(40.0, 0.0))
        .transition_motion(Spring::new(0.4, 0.15), Spring::new(0.25, 0.0))
        .child(head.child(close));
    if let Some(p) = pinned {
        pane = pane.child(p);
    }
    pane.child(
        col().key("pane-scroll").grow(1.0).min_h(0.0).w_full().child(body.w_full().min_w(0.0).pb(32.0)).scroll(ScrollSpec::default()),
    )
}

/// A screen's data while it loads, or what went wrong.
pub fn loading_or_error<T>(load: &crate::app::Load<T>, k: Sig) -> Option<El> {
    use crate::app::Load;
    match load {
        Load::Idle | Load::Loading => Some(text("Loading…").key("loading").font(SMALL).color(k.muted).padding(24.0)),
        Load::Failed(e) => Some(
            wrapping(format!("Couldn't load: {e}")).key("load-error").font(SMALL).color(k.live).padding(16.0).radius(12.0).fill(k.well),
        ),
        Load::Ready(_) => None,
        Load::Locked(scope) => Some(
            wrapping(format!("Turned off for this Mac: turn on “{}” on the web’s Agents page.", scope.switch_name()))
                .key("locked")
                .font(SMALL)
                .color(k.muted)
                .padding(16.0)
                .radius(12.0)
                .fill(k.well),
        ),
    }
}
