//! The menu bar, generated from the keymap: every command with a menu gets an item showing
//! its key equivalent, enabled while its context is live, checked where it's a toggle. Items
//! are `keys_first`: the window's key handling sees the key before the menu does (so a text
//! field keeps its typing and the keymap's own context rules decide), and the item runs only
//! if nothing took the key. Picking an item always runs its command.

use rune::{KeyPlatform, MenuItem, Shortcut};

use super::{Context, Entry, Menu, active, entries};
use crate::app::{State, Tab};

/// The menus, in the order they appear.
const ORDER: [Menu; 8] = [Menu::App, Menu::Edit, Menu::View, Menu::Go, Menu::Timeline, Menu::Predictions, Menu::Fantasy, Menu::Help];

/// Commands whose items carry a check mark.
pub const CHECKABLE: &[&str] =
    &["view.shortcut-hints", "view.price-display", "go.timeline", "go.predictions", "go.fantasy", "timeline.highlights", "timeline.mine"];

/// Whether toggle `id` is on (None: not a toggle).
pub fn checked(s: &State, id: &str) -> Option<bool> {
    Some(match id {
        "view.shortcut-hints" => s.more.show_shortcut_hints,
        "view.price-display" => s.more.price_display == crate::api::sharp::PriceDisplay::Multiplier,
        "go.timeline" => s.tab == Tab::Timeline,
        "go.predictions" => s.tab == Tab::Predictions,
        "go.fantasy" => s.tab == Tab::Fantasy,
        "timeline.highlights" => s.view.highlights,
        "timeline.mine" => s.only_mine(),
        _ => return None,
    })
}

/// One item as the bar shows it: plain data, for the bar and for tests.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuSpec {
    pub menu: Menu,
    pub id: &'static str,
    pub title: &'static str,
    /// The key equivalent as a `rune::Shortcut` spec ("super+k"); None when the command has no
    /// key, or a more specific live command has taken it.
    pub shortcut: Option<String>,
    /// As the bar draws the equivalent ("⌘K").
    pub label: Option<String>,
    pub enabled: bool,
    pub checked: bool,
    /// A separator goes above it (a new group in its menu).
    pub separator: bool,
}

/// `e`'s key, unless a live command at a more specific level has the same one now.
fn shown_key(e: &Entry, live: &[Context]) -> Option<rune::Chord> {
    let ch = *e.chords.first()?;
    let taken = entries().iter().any(|o| {
        o.context.level() > e.context.level()
            && live.contains(&o.context)
            && o.chords.first().is_some_and(|c| c.same_keys(&ch, KeyPlatform::Mac))
    });
    (!taken).then_some(ch)
}

/// The key equivalent a chord makes.
pub fn shortcut(ch: &rune::Chord) -> Option<Shortcut> {
    Shortcut::parse_on(&ch.to_string(), KeyPlatform::Mac).ok()
}

/// Every keymap item for the bar now (`None`: at launch, before there's a state; the first
/// poll sets the real states).
pub fn model(s: Option<&State>) -> Vec<MenuSpec> {
    let live = s.map(active).unwrap_or_else(|| vec![Context::Anywhere, Context::Global]);
    let mut out = vec![];
    for menu in ORDER {
        let mut last_group: Option<usize> = None;
        for e in entries().iter().filter(|e| e.menu == menu) {
            // Commands of one registry slice form a group; groups are separated.
            let group = group_of(e);
            let separator = last_group.is_some_and(|g| g != group);
            last_group = Some(group);
            let key = shown_key(e, &live);
            let enabled = live.contains(&e.context)
                && match (e.id(), s) {
                    ("pane.back", Some(s)) => !s.pane.stack.is_empty() || s.keys.history.can_go_back(),
                    ("pane.forward", Some(s)) => !s.pane.forward.is_empty() || s.keys.history.can_go_forward(),
                    ("timeline.mine", Some(s)) => s.offers_mine(),
                    _ => true,
                };
            out.push(MenuSpec {
                menu,
                id: e.id(),
                title: e.name(),
                shortcut: key.as_ref().and_then(shortcut).map(|k| k.to_string()),
                label: key.as_ref().map(super::label),
                enabled,
                checked: s.and_then(|s| checked(s, e.id())).unwrap_or(false),
                separator: separator && menu != Menu::App,
            });
        }
    }
    out
}

/// The menu group `e` is in: its registry slice, and apart from it when placed in another
/// menu than its registry's.
fn group_of(e: &Entry) -> usize {
    let at = super::REGISTRY.iter().position(|r| r.commands.iter().any(|c| std::ptr::eq(c, e.cmd)));
    match at {
        Some(i) => i * 2 + usize::from(e.menu != super::REGISTRY[i].menu),
        None => usize::MAX,
    }
}

/// The bar's items: the keymap's, then the account's (Sign Out, Try the Demo).
pub fn items(s: Option<&State>) -> Vec<MenuItem<State>> {
    let mut v = vec![];
    for m in model(s) {
        if m.separator {
            v.push(place(MenuItem::separator(), m.menu));
        }
        let id = m.id;
        let mut item = MenuItem::with_action(m.title, move |s: &mut State, tx| {
            super::run(s, id, tx);
        })
        .id(id)
        .enabled(m.enabled)
        .checked(m.checked);
        if let Some(k) = m.shortcut.as_deref().and_then(|k| Shortcut::parse_on(k, KeyPlatform::Mac).ok()) {
            item = item.key_equivalent(k).keys_first();
        }
        v.push(place(item, m.menu));
    }
    v.push(MenuItem::new("Sign Out", |s: &mut State, _| crate::app::sign_in::sign_out(s)).id("sign-out"));
    v.push(MenuItem::new("Try the Demo", |s: &mut State, _| s.start_demo()).id("demo"));
    v
}

fn place(item: MenuItem<State>, menu: Menu) -> MenuItem<State> {
    match menu.title() {
        Some(t) => item.menu(t),
        None => item,
    }
}
