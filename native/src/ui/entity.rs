//! The entity pane's frame and the small pieces its views share: the pane with Back / Forward,
//! command-bound buttons (each from `app::entity::COMMANDS`, with a slot for its key's hint
//! badge), section labels, readouts, avatars and team marks. Signal styling throughout; every
//! control is focusable with a role and label, and shows a 2pt accent ring for keyboard focus.

use rune::{Color, El, Tx, col, el, row, text};

use super::format::*;
use super::theme::*;
use super::{Ui, loading_or_error, side_pane};
use crate::api::TeamRef;
use crate::app::entity::{BACK_KEY, Command, Entity, Open, command};
use crate::app::{Load, State};

/// The keyboard focus ring (Signal: 2pt accent, offset 2pt; Rune draws it for keyboard focus only).
pub fn ring(e: El) -> El {
    e.focus_ring(2.0, 2.0, signal())
}

/// A pressable control: role, label, focusable, ring; Return presses it as Space does.
pub fn control(e: El, role: &'static str, label: impl Into<String>) -> El {
    ring(e.role(role).label(label.into()).focusable(true).press_on_return())
}

/// A command's keycap hint (the keymap's key; Settings → Keyboard → "Show shortcuts on
/// buttons", or ⌘ held), pinned over the button's corner: it never changes the button's width.
fn hint_badge(c: &Command, k: Sig) -> Option<El> {
    Some(super::keys::hint(c.id, k))
}

/// A keycap-style button bound to a pane command: its id is the element key, its name the
/// accessible label, its suggested key the accessibility shortcut hint.
pub fn cmd_button(id: &'static str, label: impl Into<String>, on: bool, k: Sig) -> El {
    let c = command(id);
    let mut b = row()
        .key(id)
        .gap(6.0)
        .center_y()
        .px(10.0)
        .py(6.0)
        .radius(10.0)
        .fill(if on { k.fg } else { k.surface })
        .border(1.0, if on { k.fg } else { k.border })
        .press_scale(0.97)
        .child(text(label.into()).font(LABEL).color(if on { k.bg } else { k.fg }));
    if let Some(badge) = hint_badge(c, k) {
        b = b.child(badge);
    }
    let b = super::keys::shortcut(b, c.id);
    control(b, "button", c.name).on_press_tx(move |s: &mut State, tx: &mut Tx| {
        (c.run)(s, tx);
    })
}

/// A tab in a well (the web's raised key), bound to a command.
pub fn cmd_tab(id: &'static str, label: impl Into<String>, on: bool, k: Sig) -> El {
    let c = command(id);
    let mut t = row()
        .key(id)
        .h(34.0)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .center()
        .gap(6.0)
        .radius(9.0)
        .fill(if on { k.surface } else { k.well })
        .child(text(label.into()).font(LABEL).color(if on { k.fg } else { k.muted }).truncate().shrink().min_w(0.0));
    if on {
        t = t.shadow(1.0, 0.0, k.highlight).border(1.0, k.border);
    }
    if let Some(badge) = hint_badge(c, k) {
        t = t.child(badge);
    }
    let t = super::keys::shortcut(t, c.id);
    control(t, "tab", c.name).checked(on).on_press_tx(move |s: &mut State, tx: &mut Tx| {
        (c.run)(s, tx);
    })
}

/// A row of `cmd_tab`s in a well, arrows moving between them.
pub fn tab_well(key: &'static str, label: &'static str, tabs: Vec<El>, k: Sig) -> El {
    row()
        .key(key)
        .role("tablist")
        .label(label)
        .focus_group()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .padding(4.0)
        .radius(13.0)
        .fill(k.well)
        .children(tabs)
}

/// The pane's history keys: Back (always, in an entity view) and Forward (when there's a step).
fn history(s: &State, k: Sig) -> El {
    let mut r = row().key("pane-history").gap(6.0).center_y();
    if !s.pane.stack.is_empty() {
        r = r.child(cmd_button(BACK_KEY, "‹ BACK", false, k));
    }
    if !s.pane.forward.is_empty() {
        r = r.child(cmd_button("pane.forward", "›", false, k));
    }
    r
}

/// An entity view in the split pane: its title, Back / Forward and Close, and its body.
pub fn pane(s: &State, key: &'static str, title: String, pinned: Option<El>, body: El, ui: Ui) -> El {
    side_pane(key, title, Some(history(s, ui.k)), pinned, body, ui.k)
}

/// The Game pane's own history keys (Forward after stepping back to it).
pub fn base_history(s: &State, k: Sig) -> Option<El> {
    (!s.pane.forward.is_empty()).then(|| history(s, k))
}

/// The pane's view for what's on top of its history, if anything is.
pub fn view(s: &State, ui: Ui) -> Option<El> {
    let e = s.entity()?;
    Some(match e {
        Entity::Play { load, .. } => match load {
            Load::Ready(d) => super::play::view(s, d, ui),
            other => loading(s, "play-pane", "Play", other, ui),
        },
        Entity::Player(p) => match &p.screen {
            Load::Ready(screen) => super::player::view(s, p, screen, ui),
            other => loading(s, "player-pane", "Player", other, ui),
        },
        Entity::Team(t) => match &t.load {
            Load::Ready(page) => super::team::view(s, t, page, ui),
            other => loading(s, "team-pane", "Team", other, ui),
        },
        Entity::Game { load, .. } => match load {
            Load::Ready(d) => super::game::view(s, d, ui),
            other => loading(s, "game-pane", "Game", other, ui),
        },
    })
}

fn loading<T>(s: &State, key: &'static str, title: &str, load: &Load<T>, ui: Ui) -> El {
    let msg = loading_or_error(load, ui.k).unwrap_or_else(|| text(""));
    pane(s, key, title.to_string(), None, msg, ui)
}

/// A section's label, with an optional count (PLAYS · 12).
pub fn label(title: &str, count: Option<usize>, k: Sig) -> El {
    let mut r = row().gap(6.0).mt(6.0).mb(2.0).child(text(title.to_uppercase()).font(LABEL).color(k.muted));
    if let Some(n) = count {
        r = r.child(text(n.to_string()).font(LABEL_LIGHT).color(k.muted));
    }
    r
}

/// A titled section.
pub fn titled(key: impl Into<String>, title: &str, count: Option<usize>, body: El, k: Sig) -> El {
    col().key(key.into()).w_full().min_w(0.0).gap(6.0).child(label(title, count, k)).child(body)
}

/// A list card: rows divided by rules, arrows moving between its focusable rows.
pub fn list(key: impl Into<String>, label: impl Into<String>, rows: Vec<El>, k: Sig) -> El {
    let n = rows.len();
    let mut c = col()
        .key(key.into())
        .role("list")
        .label(label.into())
        .focus_group()
        .w_full()
        .min_w(0.0)
        .radius(18.0)
        .fill(k.surface)
        .border(1.0, k.border)
        .shadow(1.0, 0.0, k.highlight);
    for (i, r) in rows.into_iter().enumerate() {
        let r = r.w_full().min_w(0.0);
        c = c.child(if i + 1 < n { r.border_sides([0.0, 0.0, 1.0, 0.0], k.border) } else { r });
    }
    c
}

/// A readout: a small label over its value (the web's Readout / Stat).
pub fn readout(label: &str, value: El, k: Sig) -> El {
    col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(text(label.to_uppercase()).font(LABEL_LIGHT).color(k.muted).truncate())
        .child(value)
}

/// Readouts in one recessed well.
pub fn readouts(key: impl Into<String>, cells: Vec<El>, k: Sig) -> El {
    row().key(key.into()).w_full().min_w(0.0).gap(6.0).px(8.0).py(12.0).radius(18.0).fill(k.well).children(cells)
}

/// A readout's plain value.
pub fn value(t: impl Into<String>, k: Sig) -> El {
    text(t.into()).font(BODY_BOLD).color(k.fg).truncate().shrink().min_w(0.0)
}

/// Initials in a circle of the team's colour (headshots aren't loaded in the native app).
pub fn avatar(name: &str, team: Option<&TeamRef>, size: f32, k: Sig) -> El {
    let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
    let fill = team.map(team_color).unwrap_or(k.well);
    el().size(size, size)
        .radius(size / 2.0)
        .fill(fill)
        .border(1.0, k.border)
        .center()
        .child(text(initials).font(rune::tok::TextStyle::new(size * 0.36, 800.0)).color(Color::WHITE))
        .role("img")
        .label(name.to_string())
}

/// A team's colour chip and abbreviation.
pub fn team_mark(t: &TeamRef, k: Sig) -> El {
    row()
        .gap(6.0)
        .center_y()
        .child(el().size(14.0, 14.0).radius(4.0).fill(team_color(t)))
        .child(text(t.abbreviation.clone()).font(LABEL).color(k.fg))
}

/// Something that opens an entity in the pane when pressed (Return / Space from the keyboard),
/// remembering itself so Back returns focus here.
pub fn opens(e: El, key: impl Into<String>, label: impl Into<String>, what: Open) -> El {
    control(e.key(key.into()), "button", label).on_press_tx(move |s: &mut State, tx: &mut Tx| s.open_entity(what.clone(), Some(tx)))
}

/// A row's trailing chevron, for rows that open something.
pub fn chevron(k: Sig) -> El {
    text("›").font(BODY_BOLD).color(k.muted)
}

/// A small badge (OVERTURNED, REVIEWED).
pub fn badge(t: &str, solid: bool, k: Sig) -> El {
    let e = text(t.to_uppercase()).font(LABEL).px(6.0).py(2.0).radius(5.0);
    if solid { e.color(k.bg).fill(k.fg) } else { e.color(k.muted).border(1.0, k.border) }
}

/// The LED of a Play's significance: lit (pulsing when live) for scoring, ink for notable.
pub fn significance_led(scoring: bool, notable: bool, k: Sig) -> El {
    let e = el().size(8.0, 8.0).radius(4.0);
    if scoring {
        e.fill(signal()).shadow(0.0, 6.0, signal().alpha(0.6))
    } else if notable {
        e.fill(k.fg)
    } else {
        e.border(1.5, k.muted)
    }
}

/// "ROLE" labels for an Involved Player, as the web words them.
pub fn role_label(role: &str) -> String {
    match role {
        "steal" => "Steal",
        "sub in" => "Checked in",
        "sub out" => "Checked out",
        "scorer" => "Goal",
        "assist" => "Assist",
        "goalie" => "Goalie",
        "shooter" => "Shooter",
        "blocker" => "Blocked shot",
        "hitter" => "Hit",
        "hittee" => "Hit by",
        "winner" => "Won faceoff",
        "loser" => "Lost faceoff",
        "drew penalty" => "Drew penalty",
        "passer" => "Passer",
        "receiver" => "Receiver",
        "rusher" => "Rusher",
        "tackler" => "Tackler",
        "penalized" => "Penalized",
        "kicker" => "Kicker",
        "punter" => "Punter",
        "returner" => "Returner",
        "batter" => "Batter",
        "pitcher" => "Pitcher",
        "runner" => "Runner",
        "fielder" => "Fielder",
        "substitute" => "Substitute",
        other => return humanize(other),
    }
    .to_string()
}

/// A local clock time ("7:42 PM") from an ISO instant.
pub fn clock(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso).map(|t| t.with_timezone(&chrono::Local).format("%-I:%M %p").to_string()).unwrap_or_default()
}

/// A short local date ("SAT DEC 6") from an ISO instant or a `YYYY-MM-DD` day.
pub fn day(s: &str) -> String {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return t.with_timezone(&chrono::Local).format("%a %b %-d").to_string().to_uppercase();
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(|d| d.format("%a %b %-d").to_string().to_uppercase())
        .unwrap_or_else(|_| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_are_worded_and_unknown_ones_humanized() {
        assert_eq!(role_label("drew penalty"), "Drew penalty");
        assert_eq!(role_label("hold-up"), "Hold up");
    }

    #[test]
    fn days_read_short() {
        assert_eq!(day("2026-12-05"), "SAT DEC 5");
    }
}
