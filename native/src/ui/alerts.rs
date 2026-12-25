//! Alert levels (the web's AlertsScreen): for each source, how much it sends: Following, and
//! Predictions and Fantasy when they're linked. A change shows at once and saves behind.

use rune::{El, col, row, text};

use super::record::segmented;
use super::theme::*;
use crate::api::alerts::{AlertLevels, Choice, FANTASY, FOLLOWING, PREDICTIONS};
use crate::app::{Load, State};
use crate::notify::Permission;

fn source<T: Copy + PartialEq + 'static>(
    key: &'static str,
    title: &str,
    choices: &'static [Choice<T>; 3],
    value: T,
    set: fn(&mut State, T),
    last: bool,
    k: Sig,
) -> El {
    let opts: Vec<(T, &str)> = choices.iter().map(|c| (c.value, c.short)).collect();
    let mut c = col().key(key).w_full().gap(8.0).py(14.0).border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], k.border).child(
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(text(title.to_string()).font(BODY_BOLD).color(k.fg).w(110.0))
            .child(segmented(key, &format!("{title} Alerts"), &opts, value, set, k).w(0.0).grow(1.0)),
    );
    if let Some(ch) = choices.iter().find(|c| c.value == value && !c.hint.is_empty()) {
        c = c.child(wrapping(format!("{}. {}", ch.label, ch.hint)).key(format!("{key}-hint")).font(SMALL).color(k.muted));
    }
    c
}

pub fn panel(s: &State, k: Sig) -> El {
    let mut c = col().key("alerts").w_full().gap(12.0);
    c = c.child(device(s, k));
    let levels: AlertLevels = match &s.more.alerts {
        Load::Ready(l) => *l,
        Load::Failed(e) => {
            return c.child(
                row()
                    .key("alerts-error")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .padding(12.0)
                    .radius(12.0)
                    .fill(k.well)
                    .child(wrapping(format!("Couldn’t load your Alert choices: {e}")).font(SMALL).color(k.live).w(0.0).grow(1.0))
                    .child(
                        pill("alerts-retry", "TRY AGAIN", k)
                            .on_press(|s: &mut State| s.open_settings_tab(crate::app::extras::SettingsTab::Alerts)),
                    ),
            );
        }
        _ => return c.child(text("Loading your Alert choices…").key("alerts-loading").font(SMALL).color(k.muted)),
    };
    // Predictions and Fantasy only once they're linked (as the web).
    let kalshi = s.preds.ready().is_some_and(|(p, _)| p.linked);
    let fantasy = s.fantasy.ready().is_some_and(|f| f.linked);
    let mut list = col().key("alert-levels").w_full().px(16.0).radius(18.0).fill(k.surface).border(1.0, k.border);
    list = list.child(source(
        "alerts-following",
        "Following",
        &FOLLOWING,
        levels.following,
        |s, v| set(s, |l| l.following = v),
        !kalshi && !fantasy,
        k,
    ));
    if kalshi {
        list = list.child(source(
            "alerts-predictions",
            "Predictions",
            &PREDICTIONS,
            levels.predictions,
            |s, v| set(s, |l| l.predictions = v),
            !fantasy,
            k,
        ));
    }
    if fantasy {
        list = list.child(source("alerts-fantasy", "Fantasy", &FANTASY, levels.fantasy, |s, v| set(s, |l| l.fantasy = v), true, k));
    }
    c.child(text("ALERT LEVELS").font(LABEL).color(k.muted).mt(6.0))
        .child(list)
        .child(wrapping("A newer Alert about the same game replaces the older one on your lock screen.").font(SMALL).color(k.muted))
}

/// Whether macOS shows this Mac's Alerts (notify.rs), and a way to System Settings.
fn device(s: &State, k: Sig) -> El {
    let status = match s.fx.notify.permission {
        Permission::Allowed => "Shown while Sportsline runs: scores and Fantasy events, at the levels below.",
        Permission::NotDetermined => "macOS asks the first time there’s an Alert to show.",
        Permission::Asking => "Waiting for your answer to macOS.",
        Permission::Denied => "Turned off in System Settings › Notifications.",
        Permission::Unavailable => "Only the installed app can show Alerts.",
    };
    card(k)
        .key("alerts-device")
        .child(text("ALERTS ON THIS MAC").font(LABEL).color(k.muted))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(wrapping(status).key("alerts-permission").role("status").font(SMALL).color(k.fg).w(0.0).grow(1.0))
                .child(
                    pill("alerts-open-settings", "OPEN SETTINGS", k)
                        .label("Open Notifications in System Settings")
                        .press_on_return()
                        .on_press(|_: &mut State, tx: &mut rune::Tx| {
                            let url = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
                            if let Err(e) = tx.open_url(url) {
                                crate::log::warn("ui", format!("couldn't open {url}: {e:?}"));
                            }
                        }),
                ),
        )
        .child(
            wrapping(
                "These levels are your account’s: they also choose what your phone and browsers get. Prediction key moments (odds swings, Legs, results) need remote push, which this Mac doesn’t have yet.",
            )
            .font(SMALL)
            .color(k.muted),
        )
}

fn set(s: &mut State, f: impl FnOnce(&mut AlertLevels)) {
    if let Some(mut l) = s.more.alerts.ready().copied() {
        f(&mut l);
        s.set_alerts(l);
    }
}
