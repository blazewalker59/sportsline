//! The keyboard's own views: the keycap (one component for every hint badge, help row and
//! palette key), hint badges on buttons, the ⌘K palette and the ⌘/ help. Every key drawn here
//! comes from the keymap (`keys::key_label`), never typed out, so it can't drift from the real
//! binding.

use std::cell::Cell;

use rune::tok::TextStyle;
use rune::{Color, El, ScrollSpec, Spring, Transition, col, el, row, text};

use super::Ui;
use super::theme::*;
use crate::app::State;
use crate::keys::{self, help, palette};

/// A keycap's type: the system face (it has ⌘ ⇧ ⌥ ⌃), small and firm.
pub const CAP: TextStyle = TextStyle::new(10.5, 600.0).features("\"tnum\"");

/// A key as a keycap ("⌘K", "C", "↓").
pub fn keycap(label: impl Into<String>, k: Sig) -> El {
    text(label.into())
        .font(CAP)
        .color(k.fg)
        .align(rune::Align::Center)
        .min_w(20.0)
        .px(6.0)
        .py(2.0)
        .radius(5.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
}

/// Where a badge sits on its button.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Over the top trailing corner (buttons in content).
    Corner,
    /// Centred under the button (the title bar, where above is the window's edge).
    Under,
}

thread_local! {
    /// Whether this frame's view shows hints (`State::hints_shown`), set once as the view
    /// starts, so any builder can place a badge without carrying the state.
    static HINTS: Cell<bool> = const { Cell::new(false) };
}

/// At the start of a frame's view: whether its buttons show their hints.
pub fn begin_frame(s: &State) {
    HINTS.with(|h| h.set(s.hints_shown()));
}

/// Where a button's hint goes: a slot keyed `hint-<id>`, a direct child of the button, holding
/// the command's keycap (from the keymap) while hints show (the setting, or ⌘ held). It's out of
/// layout (pinned to the button's corner), so showing it never moves anything.
pub fn hint(id: &str, k: Sig) -> El {
    hint_at(id, At::Corner, k)
}

pub fn hint_at(id: &str, at: At, k: Sig) -> El {
    let slot = match at {
        At::Corner => el().key(format!("hint-{id}")).pin(None, Some(-9.0), Some(-9.0), None),
        At::Under => row().key(format!("hint-{id}")).pin(Some(-24.0), None, Some(-24.0), Some(-12.0)).justify_center(),
    };
    match keys::key_label(id) {
        Some(label) if HINTS.with(Cell::get) => slot.paint_order(20).child(badge(id, label, k)),
        _ => slot,
    }
}

fn badge(id: &str, label: String, k: Sig) -> El {
    keycap(label, k)
        .key(format!("hint-badge-{id}"))
        .role("none")
        .paint_order(20)
        .shadow(6.0, 2.0, Color::BLACK.alpha(0.18))
        .transition(Transition::scale(0.8).combined(Transition::opacity()))
        .transition_motion(Spring::new(0.22, 0.2), Spring::new(0.14, 0.0))
}

/// `e` tells assistive technology its command's key (from the keymap).
pub fn shortcut(e: El, id: &str) -> El {
    match keys::key_label(id) {
        Some(l) => e.shortcut_hint(l),
        None => e,
    }
}

/// A pill (REFRESH, CLOSE ×, ⚙) for command `id`, its hint slot inside: `theme::pill`'s look,
/// as a row so the slot can sit in it. The caller adds what pressing it does.
pub fn hinted_pill(key: &'static str, label: impl Into<String>, id: &str, at: At, k: Sig) -> El {
    let label = label.into();
    let r = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .center_y()
        .gap(0.0)
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .child(text(label).font(LABEL).color(k.fg))
        .child(hint_at(id, at, k));
    shortcut(r, id)
}

/// `theme::button` for command `id`, with its hint slot.
pub fn hinted_button(key: &'static str, label: &str, primary: bool, id: &str, k: Sig) -> El {
    let r = row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .center()
        .px(18.0)
        .py(12.0)
        .radius(12.0)
        .fill(if primary { k.fg } else { k.surface })
        .border(1.0, if primary { k.fg } else { k.border })
        .press_scale(0.98)
        .child(text(label.to_string()).font(BODY_BOLD).color(if primary { k.bg } else { k.fg }))
        .child(hint(id, k));
    shortcut(r, id)
}

/// The dimmed layer an overlay card sits on (click outside closes it), handing focus back to
/// what had it when the overlay opened.
fn layer(key: &'static str, s: &State, card: El, top: f32) -> El {
    let mut l = col()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.32))
        .items_center()
        .pt(top)
        .child(card.modal(true, |s: &mut State| s.keys.close_overlays()))
        .transition(Transition::opacity())
        .transition_motion(Spring::new(0.18, 0.0), Spring::new(0.12, 0.0));
    if let Some(o) = &s.keys.opener {
        l = l.focus_return(o.clone());
    }
    l
}

fn overlay_card(key: &'static str, label: &'static str, w: f32, k: Sig) -> El {
    col()
        .key(key)
        .role("dialog")
        .label(label)
        .w(w)
        .max_w(w)
        .min_w(0.0)
        .radius(16.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight)
        .shadow(32.0, 12.0, Color::BLACK.alpha(0.28))
        .transition(Transition::scale(0.97).combined(Transition::offset(0.0, -8.0)))
        .transition_motion(Spring::new(0.28, 0.12), Spring::new(0.14, 0.0))
}

fn search_field(edit: &rune::TextEdit, key: &'static str, label: &'static str, placeholder: &'static str, k: Sig) -> El {
    rune::text_input(edit, BODY)
        .key(key)
        .label(label)
        .single_line()
        .placeholder(placeholder, k.muted)
        .color(k.fg)
        .w_full()
        .px(16.0)
        .py(14.0)
}

/// A row of keycaps with a word after each: the overlays' footers ("↑↓ move  ↩ open").
fn legend(items: &[(&str, &str)], k: Sig) -> El {
    let mut r = row().gap(14.0).center_y().px(16.0).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], k.border).w_full();
    for (cap, word) in items {
        r = r.child(row().gap(6.0).center_y().child(keycap(*cap, k)).child(text(word.to_string()).font(LABEL_LIGHT).color(k.muted)));
    }
    r
}

/// ⌘K: Quick Jump.
pub fn palette(s: &State, ui: Ui) -> Option<El> {
    if !s.keys.palette {
        return None;
    }
    let k = ui.k;
    let q = s.keys.palette_q.text.clone();
    let rows = palette::items(s, &q);
    let sel = s.keys.palette_sel(&q, rows.len());
    let mut list = col().key("palette-results").role("listbox").label("Results").w_full().gap(2.0).padding(6.0);
    for (i, it) in rows.iter().enumerate() {
        let on = i == sel;
        let target = it.target.clone();
        let mut r = row()
            .key(format!("palette-row-{i}"))
            .role("option")
            .label(it.title.clone())
            .checked(on)
            .w_full()
            .min_w(0.0)
            .gap(10.0)
            .center_y()
            .px(10.0)
            .py(8.0)
            .radius(10.0)
            .fill(if on { k.well } else { k.surface })
            .child(text(it.kind.tag()).font(LABEL_LIGHT).color(k.muted).w(78.0).truncate())
            .child(palette_mark(it.mark.as_ref(), k))
            .child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(it.title.clone()).font(BODY_BOLD).color(k.fg).truncate())
                    .child(text(it.detail.clone()).font(SMALL).color(k.muted).truncate()),
            )
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                palette::open(s, &target, tx);
            });
        if let Some(key) = &it.key {
            r = r.child(keycap(key.clone(), k));
        }
        list = list.child(r);
    }
    if rows.is_empty() {
        list = list.child(text(format!("Nothing matches “{q}”")).key("palette-empty").font(SMALL).color(k.muted).padding(14.0));
    }
    let card = overlay_card("palette", "Quick Jump", 600.0, k)
        .child(
            search_field(&s.keys.palette_q, "palette-input", "Quick jump", "Jump to a screen, team, player, game, league or action…", k)
                .on_edit(|s: &mut State| &mut s.keys.palette_q),
        )
        .child(el().h(1.0).w_full().fill(k.border))
        .child(col().key("palette-scroll").w_full().max_h(400.0).min_h(0.0).child(list).scroll(ScrollSpec::default()))
        .child(legend(&[("↑↓", "move"), ("↩", "open"), ("esc", "close")], k));
    Some(layer("palette-layer", s, card, 96.0))
}

/// A Quick Jump row's logo or face, in a 24 pt box (empty for screens and actions, so the
/// names line up).
fn palette_mark(m: Option<&palette::Mark>, k: Sig) -> El {
    use super::images;
    match m {
        Some(palette::Mark::League(l)) => images::league_logo(*l, 24.0),
        Some(palette::Mark::Team(t)) => images::team_logo(t, 24.0),
        Some(palette::Mark::Game(a, h)) => el()
            .size(24.0, 24.0)
            .child(el().absolute(0.0, 0.0).child(images::team_logo(a, 16.0)))
            .child(el().absolute(8.0, 8.0).child(images::team_logo(h, 16.0))),
        Some(palette::Mark::Player { name, team }) => images::player_avatar(name, None, team.as_ref(), 24.0, k),
        None => el().size(24.0, 24.0),
    }
}

/// ⌘/: the keyboard shortcuts, this screen's first.
pub fn help_sheet(s: &State, ui: Ui) -> Option<El> {
    if !s.keys.help {
        return None;
    }
    let k = ui.k;
    let q = s.keys.help_q.text.clone();
    let groups = help::groups(s, &q);
    let mut list = col().key("help-list").role("list").label("Keyboard shortcuts").focus_group().w_full().gap(2.0).px(10.0).pb(12.0);
    for g in &groups {
        let title = if g.here { format!("{} · HERE", g.title.to_uppercase()) } else { g.title.to_uppercase() };
        list = list.child(text(title).font(LABEL).color(if g.here { k.live } else { k.muted }).px(8.0).pt(12.0).pb(4.0));
        for r in &g.rows {
            let id = r.id;
            let mut caps = row().gap(4.0).center_y();
            for (i, key) in r.keys.iter().take(3).enumerate() {
                if i > 0 {
                    caps = caps.child(text("or").font(LABEL_LIGHT).color(k.muted));
                }
                caps = caps.child(keycap(key.clone(), k));
            }
            list = list.child(
                row()
                    .key(help::row_key(id))
                    .role("button")
                    .label(format!("{}: {}", r.name, r.keys.join(" or ")))
                    .focusable(true)
                    .w_full()
                    .min_w(0.0)
                    .gap(10.0)
                    .center_y()
                    .px(8.0)
                    .py(6.0)
                    .radius(8.0)
                    .focus_ring(2.0, 0.0, signal())
                    .child(text(r.name).font(SMALL).color(k.fg).w(0.0).grow(1.0).truncate())
                    .child(caps)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.keys.close_overlays();
                        keys::run(s, id, tx);
                    }),
            );
        }
    }
    if groups.is_empty() {
        list = list.child(text(format!("No shortcut matches “{q}”")).key("help-empty").font(SMALL).color(k.muted).padding(14.0));
    }
    let head = row()
        .w_full()
        .center_y()
        .px(16.0)
        .pt(14.0)
        .child(text("KEYBOARD SHORTCUTS").font(LABEL).color(k.fg).w(0.0).grow(1.0))
        .child(pill("help-close", "CLOSE ×", k).label("Close").on_press(|s: &mut State| s.keys.close_overlays()));
    let card = overlay_card("help", "Keyboard Shortcuts", 640.0, k)
        .child(head)
        .child(
            search_field(&s.keys.help_q, "help-filter", "Filter shortcuts", "Filter by name or key…", k)
                .on_edit(|s: &mut State| &mut s.keys.help_q),
        )
        .child(el().h(1.0).w_full().fill(k.border))
        .child(col().key("help-scroll").w_full().max_h(520.0).min_h(0.0).child(list).scroll(ScrollSpec::default()))
        .child(legend(&[("↑↓", "move"), ("↩", "run"), ("esc", "close")], k));
    Some(layer("help-layer", s, card, 64.0))
}
