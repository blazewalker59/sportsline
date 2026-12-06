//! The app-wide commands (native-keyboard-spec.md, "Global shortcuts"): screens, the palette,
//! refresh, settings, help, the pane (toggle, back and forward), regions, the theme and hints.

use rune::Tx;

use super::Command;
use crate::api::sharp::PriceDisplay;
use crate::app::extras::SettingsTab;
use crate::app::{State, Tab};

/// Over everything, sheets included: the View menu's appearance toggles.
pub const ANYWHERE_VIEW: &[Command] = &[
    Command {
        id: "view.theme",
        name: "Light / Graphite",
        keys: &["mod+shift+l"],
        run: |s, _| {
            // Before a choice, the Mac's appearance; the title bar's key knows which that is.
            s.set_dark(Some(!s.dark.unwrap_or(false)));
            true
        },
    },
    Command {
        id: "view.shortcut-hints",
        name: "Show Shortcuts on Buttons",
        keys: &["mod+shift+/"],
        run: |s, _| {
            let on = !s.more.show_shortcut_hints;
            s.set_shortcut_hints(on);
            true
        },
    },
];

/// Over everything, with AppKit's own items (or none) in the menu bar.
pub const ANYWHERE_SYSTEM: &[Command] = &[
    Command { id: "app.dismiss", name: "Close Sheet, Pane or Filter", keys: &["escape"], run: |s, _| s.dismiss() },
    // AppKit's Close item hands ⌘W to the window first: a sheet, the palette or the pane
    // closes; with nothing open, the window does.
    Command { id: "window.close", name: "Close Pane, Sheet or Window", keys: &["mod+w"], run: |s, _| close(s) },
    Command { id: "window.minimize", name: "Minimize", keys: &["mod+m"], run: |_, _| false },
    Command { id: "window.full-screen", name: "Enter Full Screen", keys: &["ctrl+mod+f"], run: |_, _| false },
    Command { id: "app.hide", name: "Hide Sportsline", keys: &["mod+h"], run: |_, _| false },
    Command { id: "app.hide-others", name: "Hide Others", keys: &["alt+mod+h"], run: |_, _| false },
    Command { id: "app.quit", name: "Quit Sportsline", keys: &["mod+q"], run: |_, _| false },
];

/// The app menu, after About.
pub const APP: &[Command] = &[Command {
    id: "app.settings",
    name: "Settings…",
    keys: &["mod+,"],
    run: |s, _| {
        let last = s.more.settings_tab;
        s.open_settings_tab(last);
        true
    },
}];

pub const EDIT: &[Command] = &[Command { id: "edit.find", name: "Find…", keys: &["mod+f"], run: find }];

pub const VIEW: &[Command] = &[
    Command { id: "view.refresh", name: "Refresh", keys: &["mod+r"], run: |s, _| refresh(s) },
    Command { id: "view.toggle-pane", name: "Show or Hide Detail Pane", keys: &["mod+\\"], run: toggle_pane },
    Command {
        id: "view.price-display",
        name: "Show Prices as Multipliers",
        keys: &["mod+shift+m"],
        run: |s, _| {
            let next = if s.more.price_display == PriceDisplay::Cents { PriceDisplay::Multiplier } else { PriceDisplay::Cents };
            s.set_price_display(next);
            true
        },
    },
];

pub const GO_SCREENS: &[Command] = &[
    Command { id: "go.timeline", name: "Timeline", keys: &["mod+1"], run: |s, _| go(s, Tab::Timeline) },
    Command { id: "go.predictions", name: "Predictions", keys: &["mod+2"], run: |s, _| go(s, Tab::Predictions) },
    Command { id: "go.fantasy", name: "Fantasy", keys: &["mod+3"], run: |s, _| go(s, Tab::Fantasy) },
    Command {
        id: "go.follows",
        name: "Follows",
        keys: &["mod+4"],
        run: |s, _| {
            s.open_settings_tab(SettingsTab::Leagues);
            true
        },
    },
    Command {
        id: "go.alerts",
        name: "Alerts",
        keys: &["mod+5"],
        run: |s, _| {
            s.open_settings_tab(SettingsTab::Alerts);
            true
        },
    },
];

pub const GO_JUMP: &[Command] = &[
    Command { id: "go.palette", name: "Quick Jump…", keys: &["mod+k"], run: |s, tx| s.open_palette(tx) },
    Command { id: "go.back", name: "Back", keys: &["mod+["], run: |s, _| s.pane_back() },
    Command { id: "go.forward", name: "Forward", keys: &["mod+]"], run: |s, _| s.pane_forward() },
];

pub const GO_REGIONS: &[Command] = &[
    // F6 itself is Rune's landmark cycling (it remembers focus in each region); these run
    // when picked from the menu.
    Command { id: "go.next-region", name: "Next Region", keys: &["f6"], run: |s, tx| region(s, tx, 1) },
    Command { id: "go.previous-region", name: "Previous Region", keys: &["shift+f6"], run: |s, tx| region(s, tx, -1) },
];

pub const HELP: &[Command] =
    &[Command { id: "help.shortcuts", name: "Keyboard Shortcuts", keys: &["mod+/"], run: |s, tx| s.open_help(tx) }];

fn go(s: &mut State, tab: Tab) -> bool {
    s.go(tab);
    true
}

/// ⌘W: the palette or help, a sheet, then the pane. Nothing open: false, and the window closes.
fn close(s: &mut State) -> bool {
    if s.keys.overlay_open() {
        s.keys.close_overlays();
        return true;
    }
    if s.move_sheet.take().is_some() || s.desk.confirm.take().is_some() {
        return true;
    }
    if s.cash.is_some() {
        s.close_cash_out();
        return true;
    }
    s.close_pane()
}

/// ⌘R: the screen's data again.
fn refresh(s: &mut State) -> bool {
    match s.tab {
        Tab::Timeline => s.refresh_timeline(),
        Tab::Predictions => {
            s.load_predictions();
            s.load_trades();
            s.load_sharp();
        }
        Tab::Fantasy => {
            s.load_fantasy();
            if let Some(id) = s.league.as_ref().map(|(id, _)| id.clone()) {
                s.open_league(id);
            }
        }
        Tab::Settings => match s.more.settings_tab {
            SettingsTab::Alerts | SettingsTab::Leagues => {
                let tab = s.more.settings_tab;
                s.open_settings_tab(tab);
            }
            _ => return false,
        },
    }
    true
}

/// ⌘\: close the pane, or open again the one closed last on this screen (else the item under
/// the keyboard, else the first).
fn toggle_pane(s: &mut State, tx: &mut Tx) -> bool {
    if s.close_pane() {
        return true;
    }
    if let Some(p) = s.keys.history.last_closed().filter(|p| p.tab() == s.tab).cloned() {
        p.open(s);
        return true;
    }
    match s.tab {
        Tab::Timeline => {
            let item = s.view.cursor.clone().and_then(|c| s.tl.items.get(&c).cloned()).or_else(|| s.shown().first().map(|i| (*i).clone()));
            match item {
                Some(i) => {
                    s.open_game(i.game_id.clone(), Some(crate::app::timeline::item_key(&i.id)));
                    true
                }
                None => false,
            }
        }
        Tab::Predictions => {
            let first = s.prediction_order().into_iter().next();
            first.is_some_and(|id| {
                s.open_prediction(id.clone());
                tx.focus(crate::app::commands::row_key(s, &id), tx.focus_visible());
                true
            })
        }
        Tab::Fantasy => {
            let first = s.fantasy.ready().and_then(|f| f.leagues.iter().find(|l| l.matchup.is_some())).map(|l| l.id.clone());
            first.is_some_and(|id| {
                s.select_matchup(id);
                true
            })
        }
        Tab::Settings => false,
    }
}

/// ⌘F: the screen's search field if it has one (Settings' college filter, Available players),
/// else Quick Jump.
fn find(s: &mut State, tx: &mut Tx) -> bool {
    let field = match s.tab {
        Tab::Settings if s.more.settings_tab == SettingsTab::Leagues => Some("college-search"),
        Tab::Fantasy if s.players.is_some() => Some("players-search"),
        _ => None,
    };
    match field {
        Some(f) => {
            tx.focus(f, true);
            true
        }
        None => s.open_palette(tx),
    }
}

/// The regions F6 moves between, in Tab order: the title bar, the screen's header, its list,
/// the pane. Each named by the control focus lands on.
fn region_targets(s: &State) -> Vec<String> {
    let nav = format!("nav-{}", super::tab_name(s.tab).to_lowercase());
    let mut v = vec![if s.tab == Tab::Settings { "settings".to_string() } else { nav }];
    match s.tab {
        Tab::Timeline => {
            v.push(format!("scope-{}", s.scope));
            if let Some(i) = s.view.cursor.clone().or_else(|| s.shown().first().map(|i| i.id.clone())) {
                v.push(crate::app::timeline::item_key(&i));
            }
        }
        Tab::Predictions => {
            v.push("refresh-predictions".into());
            if let Some(id) = s.pred_sel.clone().or_else(|| s.prediction_order().into_iter().next()) {
                v.push(crate::app::commands::row_key(s, &id));
            }
        }
        Tab::Fantasy => v.push("refresh-fantasy".into()),
        Tab::Settings => v.push(format!("settings-tabs-{}", s.more.settings_tab as usize)),
    }
    if !super::Pane::open(s).is_empty() {
        v.push("close-pane".into());
    }
    v
}

/// The menu's Next / Previous Region: as F6, onto each region's main control.
fn region(s: &mut State, tx: &mut Tx, by: isize) -> bool {
    let targets = region_targets(s);
    let at = targets.iter().position(|t| tx.focused() == Some(t.as_str()));
    let next = match at {
        Some(i) => (i as isize + by).rem_euclid(targets.len() as isize) as usize,
        None if by > 0 => 0,
        None => targets.len() - 1,
    };
    tx.focus(targets[next].clone(), true);
    true
}
