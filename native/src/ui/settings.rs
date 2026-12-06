//! Settings (⚙): Leagues (the League row's order, which Leagues All shows, League Follows, and
//! college opt-ins), Alerts (their levels), Display (how Kalshi prices read, and the theme:
//! Light or Graphite, as the web's, or the Mac's own), Keyboard (shortcut hints) and Updates
//! (this copy's version and channel, automatic checks).

use rune::{El, col, el, row, text};

use super::actions::{chip_key_owned, follow_pill, pill_keyed};
use super::format::*;
use super::record::segmented;
use super::theme::*;
use super::{Ui, list_column, page};
use crate::api::sharp::{PriceDisplay, format_price};
use crate::app::State;
use crate::app::act::follow_target;
use crate::app::extras::SettingsTab;

const TABS: [(SettingsTab, &str); 5] = [
    (SettingsTab::Leagues, "LEAGUES"),
    (SettingsTab::Alerts, "ALERTS"),
    (SettingsTab::Display, "DISPLAY"),
    (SettingsTab::Keyboard, "KEYBOARD"),
    (SettingsTab::Updates, "UPDATES"),
];

pub fn view(s: &State, ui: Ui) -> El {
    let k = ui.k;
    let tab = s.more.settings_tab;
    let mut head = row().w_full().center_y().child(text("SETTINGS").font(LABEL).color(k.fg).w(0.0).grow(1.0));
    if tab == SettingsTab::Leagues {
        head = head.child(pill("settings-save", "SAVE", k).on_press(|s: &mut State| s.save_settings()));
    }
    let mut list = page("settings").child(head).child(segmented("settings-tabs", "Settings", &TABS, tab, |s, t| s.open_settings_tab(t), k));
    list = match tab {
        SettingsTab::Leagues => leagues(s, list, k),
        SettingsTab::Alerts => list.child(super::alerts::panel(s, k)),
        SettingsTab::Display => list.child(display(s, ui)),
        SettingsTab::Keyboard => list.child(keyboard(s, k)),
        SettingsTab::Updates => list.child(super::updates::panel(s, k)),
    };
    list_column("settings-col", None, list)
}

// ---------------------------------------------------------------- Leagues

fn leagues(s: &State, mut list: El, k: Sig) -> El {
    list = list.child(
        wrapping("The order of the League row, and which Leagues All shows. Following a League puts it in Following.")
            .font(SMALL)
            .color(k.muted),
    );
    let Some(d) = &s.account.draft else {
        return list.child(text("Loading…").font(SMALL).color(k.muted));
    };
    let mut rows = card(k).key("league-settings").gap(0.0);
    let n = d.order.len();
    for (i, l) in d.order.iter().copied().enumerate() {
        let shown = !d.hidden.contains(&l);
        let college = l.is_college();
        let mut name = col().w(0.0).grow(1.0).min_w(0.0).child(text(l.label()).font(BODY_BOLD).color(if shown { k.fg } else { k.muted }));
        if college {
            name = name.child(text("Your teams’ and Predictions’ games").font(LABEL_LIGHT).color(k.muted).truncate());
        }
        let mut r = row()
            .key(format!("league-{}", l.slug()))
            .w_full()
            .gap(8.0)
            .py(8.0)
            .center_y()
            .border_sides([0.0, 0.0, if i + 1 < n { 1.0 } else { 0.0 }, 0.0], k.border)
            .child(el().size(10.0, 10.0).radius(2.0).fill(league_color(l)))
            .child(name);
        if i > 0 {
            r = r.child(
                pill_keyed(format!("up-{}", l.slug()), "↑", k)
                    .label(format!("Move {} up", l.label()))
                    .on_press(move |s: &mut State| s.move_league(l, true)),
            );
        }
        if i + 1 < n {
            r = r.child(
                pill_keyed(format!("down-{}", l.slug()), "↓", k)
                    .label(format!("Move {} down", l.label()))
                    .on_press(move |s: &mut State| s.move_league(l, false)),
            );
        }
        // The last League shown stays (the web won't hide every one).
        let last_shown = shown && !college && d.order.iter().filter(|o| !o.is_college() && !d.hidden.contains(o)).count() <= 1;
        r = r.child(
            chip_key_owned(format!("show-{}", l.slug()), if shown { "SHOWN" } else { "HIDDEN" }, shown, k)
                .label(format!("{} {}", if shown { "Hide" } else { "Show" }, l.label()))
                .on_press(move |s: &mut State| {
                    if !last_shown {
                        s.toggle_hidden(l)
                    }
                }),
        );
        // A college League is followed by Team, not whole (opt-in, below).
        if !college {
            r = r.child(follow_pill(s, "league", l.slug(), l.label(), l, k));
        }
        rows = rows.child(r);
    }
    list = list.child(rows).child(college_card(s, k));
    let mut follows = col().key("follows").w_full().gap(6.0).child(section(format!("FOLLOWING · {}", s.account.follows.len()), k));
    for f in &s.account.follows {
        let (kind, target) = follow_target(&f.follow);
        follows = follows.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(f.label.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0))
                .child(text(f.detail.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
                .child(follow_pill(s, kind, &target, "", f.league, k)),
        );
    }
    list.child(follows)
}

/// College opt-ins (the web's first-run Team picker for cfb and cbb): a college League shows
/// only the Games of Teams the Viewer follows (and of their Predictions). Filter the list, follow
/// or unfollow a Team; Esc in the filter clears it.
fn college_card(s: &State, k: Sig) -> El {
    let mut c = card(k).key("college").child(text("COLLEGE").font(LABEL).color(k.muted)).child(
        wrapping("College games show in All when you follow one of their teams, or make a Prediction on one.").font(SMALL).color(k.fg),
    );
    let followed: Vec<_> = s.account.follows.iter().filter(|f| f.league.is_college()).collect();
    if !followed.is_empty() {
        c = c.child(text(format!("YOUR COLLEGE TEAMS · {}", followed.len())).font(LABEL_LIGHT).color(k.muted).mt(4.0));
        for f in followed {
            let (kind, target) = follow_target(&f.follow);
            c = c.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(el().size(8.0, 8.0).radius(2.0).fill(league_color(f.league)))
                    .child(text(format!("{} · {}", f.label, f.league.label())).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0))
                    .child(follow_pill(s, kind, &target, "", f.league, k)),
            );
        }
    }
    let teams = match &s.more.college {
        crate::app::Load::Ready(t) => t,
        crate::app::Load::Failed(e) => {
            return c.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(wrapping(format!("Couldn’t load college teams: {e}")).font(SMALL).color(k.live).w(0.0).grow(1.0))
                    .child(pill("college-retry", "TRY AGAIN", k).on_press(|s: &mut State| s.load_college())),
            );
        }
        _ => return c.child(text("Loading college teams…").key("college-loading").font(SMALL).color(k.muted)),
    };
    c = c.child(
        rune::text_input(&s.more.college_q, SMALL)
            .key("college-search")
            .label("Find a college team")
            .single_line()
            .placeholder("Find a college team", k.muted)
            .color(k.fg)
            .w_full()
            .px(12.0)
            .py(9.0)
            .radius(10.0)
            .fill(k.well)
            .border(1.0, k.border)
            .focus_visible_within_ring(2.0, 2.0, signal())
            .on_edit(|s: &mut State| &mut s.more.college_q)
            .on_input_key(|s: &mut State, ev: &rune::KeyEvent, _| {
                if matches!(ev.key, rune::Key::Escape) && !s.more.college_q.text.is_empty() {
                    s.more.college_q = rune::TextEdit::new("");
                    return true;
                }
                false
            }),
    );
    let q = s.more.college_q.text.trim().to_lowercase();
    let shown: Vec<_> = teams
        .iter()
        .filter(|t| {
            q.is_empty() || t.label.to_lowercase().contains(&q) || t.detail.as_deref().is_some_and(|d| d.to_lowercase().contains(&q))
        })
        .collect();
    let mut list = col().key("college-teams").role("list").label("College teams").w_full().gap(0.0);
    for t in shown.iter().take(60) {
        let (kind, target) = follow_target(&t.follow);
        list = list.child(
            row()
                .key(format!("college-{target}"))
                .w_full()
                .gap(8.0)
                .py(6.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(el().size(8.0, 8.0).radius(2.0).fill(league_color(t.league)))
                .child(text(t.label.clone()).font(SMALL).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0))
                .child(
                    text(format!("{}{}", t.league.label(), t.detail.as_deref().map(|d| format!(" · {d}")).unwrap_or_default()))
                        .font(LABEL_LIGHT)
                        .color(k.muted)
                        .truncate(),
                )
                .child(follow_pill(s, kind, &target, "", t.league, k)),
        );
    }
    let more = shown.len().saturating_sub(60);
    c = c.child(list);
    if shown.is_empty() {
        c = c.child(text("No college team by that name.").key("college-none").font(SMALL).color(k.muted));
    } else if more > 0 {
        c = c.child(text(format!("{more} more: type to narrow it down.")).font(LABEL_LIGHT).color(k.muted));
    }
    c
}

// ---------------------------------------------------------------- Display

fn display(s: &State, ui: Ui) -> El {
    let k = ui.k;
    let d = s.more.price_display;
    let example = match d {
        PriceDisplay::Multiplier => format!("What $1 pays back, after Kalshi’s fee: {}", format_price(0.54, d)),
        PriceDisplay::Cents => format!("What a contract costs: {}", format_price(0.54, d)),
    };
    let theme = match s.dark {
        None => 0u8,
        Some(false) => 1,
        Some(true) => 2,
    };
    col()
        .key("display")
        .w_full()
        .gap(12.0)
        .child(
            card(k)
                .key("price-display")
                .child(text("SHOW PRICES AS").font(LABEL).color(k.muted))
                .child(price_toggle(s, k))
                .child(wrapping(example).font(SMALL).color(k.muted))
                .child(wrapping("One setting for the app and your Agents.").font(LABEL_LIGHT).color(k.muted)),
        )
        .child(
            card(k)
                .key("appearance")
                .child(text("APPEARANCE").font(LABEL).color(k.muted))
                .child(segmented(
                    "theme",
                    "Appearance",
                    &[(0u8, "MAC"), (1, "LIGHT"), (2, "GRAPHITE")],
                    theme,
                    |s, t| {
                        s.set_dark(match t {
                            1 => Some(false),
                            2 => Some(true),
                            _ => None,
                        })
                    },
                    k,
                ))
                .child(
                    wrapping(if theme == 0 { "Follows this Mac’s appearance." } else { "Remembered on this Mac." })
                        .font(SMALL)
                        .color(k.muted),
                ),
        )
}

fn keyboard(s: &State, k: Sig) -> El {
    let on = s.more.show_shortcut_hints;
    // Every shortcut, from the keymap (the ⌘/ help's groups, this screen's first).
    let mut list = col().key("shortcut-list").w_full().gap(4.0);
    for g in crate::keys::help::groups(s, "") {
        list = list.child(section(g.title.to_uppercase(), k));
        for r in g.rows {
            let mut caps = row().gap(4.0).center_y();
            for (i, key) in r.keys.iter().take(2).enumerate() {
                if i > 0 {
                    caps = caps.child(text("or").font(LABEL_LIGHT).color(k.muted));
                }
                caps = caps.child(super::keys::keycap(key.clone(), k));
            }
            list = list.child(
                row().w_full().gap(8.0).center_y().child(text(r.name).font(SMALL).color(k.fg).w(0.0).grow(1.0).truncate()).child(caps),
            );
        }
    }
    col()
        .key("keyboard")
        .w_full()
        .gap(12.0)
        .child(
            card(k)
                .key("shortcut-hints")
                .child(text("SHORTCUTS ON BUTTONS").font(LABEL).color(k.muted))
                .child(segmented(
                    "shortcut-hints-toggle",
                    "Show shortcuts on buttons",
                    &[(false, "OFF"), (true, "ON")],
                    on,
                    |s, v| s.set_shortcut_hints(v),
                    k,
                ))
                .child(
                    wrapping("Show each button’s key beside it. Remembered on this Mac. Hold ⌘ to see them for a moment, or press ⇧⌘/.")
                        .font(SMALL)
                        .color(k.muted),
                ),
        )
        .child(
            card(k)
                .key("shortcuts")
                .child(
                    row().w_full().center_y().child(text("KEYBOARD SHORTCUTS").font(LABEL).color(k.muted).w(0.0).grow(1.0)).child(
                        super::keys::hinted_pill("shortcuts-open", "SEARCH SHORTCUTS", "help.shortcuts", super::keys::At::Corner, k)
                            .on_press_tx(|s: &mut State, tx| {
                                s.open_help(tx);
                            }),
                    ),
                )
                .child(list),
        )
}

/// Cents or Multiplier (the web's PriceDisplayToggle).
pub fn price_toggle(s: &State, k: Sig) -> El {
    segmented(
        "price-display",
        "Show prices as",
        &[(PriceDisplay::Cents, "CENTS"), (PriceDisplay::Multiplier, "MULTIPLIER")],
        s.more.price_display,
        |s, d| s.set_price_display(d),
        k,
    )
}
