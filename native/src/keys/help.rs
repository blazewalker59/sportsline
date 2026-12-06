//! ⌘/: every shortcut, grouped, generated from the keymap (so it can't be wrong). The open pane's
//! and this screen's come first, then Navigation, Global, and the other screens'. A filter
//! matches names, keys ("⌘R", "cmd r") and group titles.

use super::{Context, Entry, Menu, active_behind_overlays, entries};
use crate::app::State;

#[derive(Clone, Debug)]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    /// Its keys as shown ("J", "↓").
    pub keys: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub title: String,
    /// The pane's or screen's group shown now (marked "here").
    pub here: bool,
    pub rows: Vec<Row>,
}

/// The help row's element key.
pub fn row_key(id: &str) -> String {
    format!("help-row-{id}")
}

/// The group an entry belongs to, and its order (lower first) given the live contexts.
fn group_of(e: &Entry, live: &[Context]) -> (u8, String, bool) {
    match e.context {
        Context::Pane(p) if live.contains(&e.context) => (0, format!("{} pane", p.title()), true),
        Context::AnyPane if live.contains(&e.context) => (0, "Detail pane".into(), true),
        Context::Screen(_) if live.contains(&e.context) => (1, e.context.title().to_string(), true),
        _ if e.menu == Menu::Go => (2, "Navigation".into(), false),
        Context::Anywhere | Context::Global => (3, "Global".into(), false),
        Context::Sheet => (5, "Sheets".into(), false),
        Context::Screen(_) => (4, e.context.title().to_string(), false),
        Context::Pane(p) => (4, format!("{} pane", p.title()), false),
        Context::AnyPane => (4, "Detail pane".into(), false),
    }
}

/// Words that match a key label as people type it ("cmd", "shift", "opt").
fn spoken(label: &str) -> String {
    label.replace('⌘', "cmd ").replace('⇧', "shift ").replace('⌥', "opt alt ").replace('⌃', "ctrl ").replace('↩', "return enter ")
}

fn matches(filter: &str, e: &Entry, group: &str) -> bool {
    let f = filter.trim().to_lowercase();
    if f.is_empty() {
        return true;
    }
    let keys = e.labels().join(" ");
    let hay = format!("{} {} {} {}", e.name(), group, keys, spoken(&keys)).to_lowercase();
    f.split_whitespace().all(|w| hay.contains(w))
}

/// The groups for `filter`, in order; only commands with keys, each once.
pub fn groups(s: &State, filter: &str) -> Vec<Group> {
    let live = active_behind_overlays(s);
    let mut groups: Vec<(u8, Group)> = vec![];
    for e in entries().iter().filter(|e| !e.chords.is_empty()) {
        let (order, title, here) = group_of(e, &live);
        if !matches(filter, e, &title) {
            continue;
        }
        let row = Row { id: e.id(), name: e.name(), keys: e.labels() };
        match groups.iter_mut().find(|(_, g)| g.title == title) {
            Some((_, g)) => g.rows.push(row),
            None => groups.push((order, Group { title, here, rows: vec![row] })),
        }
    }
    groups.sort_by_key(|(o, _)| *o);
    groups.into_iter().map(|(_, g)| g).collect()
}
