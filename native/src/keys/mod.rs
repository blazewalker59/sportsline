//! The app's one keymap (docs: native-keyboard-spec.md): every command, its keys, where it
//! applies and which menu shows it. The key handlers, the menu bar, the ⌘/ help, the ⌘K
//! palette and the keycap hints on buttons all read this one table, so a key, its menu item,
//! its help row and its badge can't drift apart.
//!
//! A screen registers its commands with one line in [`REGISTRY`]: a [`Context`] (where its
//! keys work), a [`Menu`] (where the menu bar lists them) and a `&'static [Command]` slice
//! of (id, name, keys, handler). `keys` are `rune::Chord` strings ("mod+k", "shift+f6", "j"),
//! the first the one menus, badges and the palette show.
//!
//! A more specific context shadows a less specific one's key (in order: Sheet, Pane, Screen,
//! Global, Anywhere): a pane may give ⌘R or Esc its own meaning while it's open, and the
//! general command runs when the specific one declines (returns false). The conflict test
//! (`no_two_commands_share_a_key_where_both_apply`) fails if two commands at the same level
//! that can be live together share a key.
//!
//! Dispatch: chords with ⌘ or ⌃, and F-keys, run from the window's capture hook (before any
//! control sees them, and in text fields only when they aren't editing keys); plain keys run
//! after the focused control has passed them on (never while typing), so Return on a button,
//! arrows in a roving group and typing in a field keep working.

mod global;
pub mod help;
mod history;
pub mod menu;
pub mod palette;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;
use std::time::Duration;

use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Mods, Tx};

use crate::app::{Auth, State, Tab};

pub use history::{History, Place};

/// One command: what a key, a menu item, a palette row and a button all run.
pub struct Command {
    /// Stable id, `area.verb` ("timeline.next-play"); buttons and menu items name it.
    pub id: &'static str,
    /// As menus and the help show it ("Cash Out…").
    pub name: &'static str,
    /// `rune::Chord` strings; the first is the one shown. Empty: a command with no key (it
    /// still gets a menu item and a palette row).
    pub keys: &'static [&'static str],
    /// Runs it; whether it did anything (a key it didn't use passes on).
    pub run: fn(&mut State, &mut Tx) -> bool,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}) {:?}", self.name, self.id, self.keys)
    }
}

/// A detail pane, as a context for commands that work while it's open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    /// A Game beside the Timeline.
    Game,
    /// The Catch-up beside the Timeline.
    CatchUp,
    /// A Prediction beside Predictions.
    Prediction,
    /// A Matchup beside Fantasy.
    Matchup,
    /// Available players, in the Matchup pane.
    Players,
}

impl Pane {
    /// The screen the pane opens on.
    pub fn tab(self) -> Tab {
        match self {
            Pane::Game | Pane::CatchUp => Tab::Timeline,
            Pane::Prediction => Tab::Predictions,
            Pane::Matchup | Pane::Players => Tab::Fantasy,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Pane::Game => "Game",
            Pane::CatchUp => "Catch-up",
            Pane::Prediction => "Prediction",
            Pane::Matchup => "Matchup",
            Pane::Players => "Available Players",
        }
    }

    /// The panes open now.
    pub fn open(s: &State) -> Vec<Pane> {
        let mut v = vec![];
        match s.tab {
            // The Game, and the entity pane over it (Plays, Players, Teams).
            Tab::Timeline if s.detail.is_some() || !s.pane.stack.is_empty() => v.push(Pane::Game),
            Tab::Timeline if s.view.catchup_open => v.push(Pane::CatchUp),
            Tab::Predictions if s.pred_sel.is_some() => v.push(Pane::Prediction),
            Tab::Fantasy => {
                if s.matchup_sel.is_some() {
                    v.push(Pane::Matchup);
                }
                if s.players.is_some() {
                    v.push(Pane::Players);
                }
            }
            _ => {}
        }
        v
    }
}

/// Where a command's keys work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Context {
    /// Always, even over a sheet or the palette (Esc, ⌘W, the theme, hints).
    Anywhere,
    /// Signed in (or the demo) with no sheet up: the whole app.
    Global,
    /// On that screen.
    Screen(Tab),
    /// While that pane is open.
    Pane(Pane),
    /// While any detail pane is open (drill-ins that work in whichever pane: back, close).
    AnyPane,
    /// While a sheet or confirmation is up (they trap focus; little else applies).
    Sheet,
}

impl Context {
    /// As the help groups it.
    pub fn title(self) -> &'static str {
        match self {
            Context::Anywhere | Context::Global => "Global",
            Context::Screen(t) => tab_name(t),
            Context::Pane(p) => p.title(),
            Context::AnyPane => "Detail Pane",
            Context::Sheet => "Sheets",
        }
    }

    /// How specific: a live command at a higher level shadows a lower one's key.
    pub fn level(self) -> u8 {
        match self {
            Context::Anywhere => 0,
            Context::Global => 1,
            Context::Screen(_) => 2,
            Context::Pane(_) | Context::AnyPane => 3,
            Context::Sheet => 4,
        }
    }

    /// Whether commands in `self` and `other` can both be live at once.
    pub fn co_occurs(self, other: Context) -> bool {
        use Context::*;
        match (self, other) {
            (Anywhere, _) | (_, Anywhere) => true,
            (Sheet, Sheet) => true,
            (Sheet, _) | (_, Sheet) => false,
            (Global, _) | (_, Global) => true,
            (AnyPane, _) | (_, AnyPane) => true,
            (Screen(a), Screen(b)) => a == b,
            (Screen(t), Pane(p)) | (Pane(p), Screen(t)) => p.tab() == t,
            (Pane(a), Pane(b)) => a.tab() == b.tab(),
        }
    }
}

pub fn tab_name(t: Tab) -> &'static str {
    match t {
        Tab::Timeline => "Timeline",
        Tab::Predictions => "Predictions",
        Tab::Fantasy => "Fantasy",
        Tab::Settings => "Settings",
    }
}

/// Which menu of the menu bar lists a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Menu {
    /// The app menu (Settings…).
    App,
    Edit,
    View,
    Go,
    Timeline,
    Predictions,
    Fantasy,
    Help,
    /// An item AppKit already has (Quit, Hide, Minimize, Close, Full Screen) or none at all
    /// (Esc): listed in the help, never added to the bar.
    System,
}

impl Menu {
    /// The menu's title; `None` for the app menu and `System`.
    pub fn title(self) -> Option<&'static str> {
        match self {
            Menu::App | Menu::System => None,
            Menu::Edit => Some("Edit"),
            Menu::View => Some("View"),
            Menu::Go => Some("Go"),
            Menu::Timeline => Some("Timeline"),
            Menu::Predictions => Some("Predictions"),
            Menu::Fantasy => Some("Fantasy"),
            Menu::Help => Some("Help"),
        }
    }
}

/// One screen's (or area's) commands, registered with the keymap.
pub struct Registry {
    pub context: Context,
    pub menu: Menu,
    pub commands: &'static [Command],
}

impl Registry {
    pub const fn new(context: Context, menu: Menu, commands: &'static [Command]) -> Registry {
        Registry { context, menu, commands }
    }
}

/// Every command in the app. Adding a screen's commands is one line here.
pub const REGISTRY: &[Registry] = &[
    // Check for Updates…, first in the app menu after About; on the sign-in screen too.
    Registry::new(Context::Anywhere, Menu::App, crate::update::COMMANDS),
    Registry::new(Context::Global, Menu::App, global::APP),
    Registry::new(Context::Global, Menu::Edit, global::EDIT),
    Registry::new(Context::Global, Menu::View, global::VIEW),
    Registry::new(Context::Anywhere, Menu::View, global::ANYWHERE_VIEW),
    Registry::new(Context::Global, Menu::Go, global::GO_SCREENS),
    Registry::new(Context::Global, Menu::Go, global::GO_JUMP),
    Registry::new(Context::Global, Menu::Go, global::GO_REGIONS),
    Registry::new(Context::Global, Menu::Help, global::HELP),
    Registry::new(Context::Anywhere, Menu::System, global::ANYWHERE_SYSTEM),
    Registry::new(Context::Screen(Tab::Timeline), Menu::Timeline, crate::app::timeline::COMMANDS),
    Registry::new(Context::Screen(Tab::Predictions), Menu::Predictions, crate::app::commands::PREDICTIONS),
    Registry::new(Context::Pane(Pane::Prediction), Menu::Predictions, crate::app::commands::PREDICTION_PANE),
    Registry::new(Context::Pane(Pane::Game), Menu::Timeline, crate::app::entity::COMMANDS),
    Registry::new(Context::Screen(Tab::Fantasy), Menu::Fantasy, crate::ui::fantasy_extras::COMMANDS),
];

/// Where commands of a list that spans several go, by id prefix (the longest match wins): a
/// context and/or a menu other than their registry's. This keeps a mixed list (a pane's
/// commands beside its sheets') one registration line.
pub const PLACE_BY_PREFIX: &[(&str, Option<Context>, Option<Menu>)] = &[
    // The entity pane's Back and Forward are the app's ⌘[ ⌘] (they go on through the panes
    // opened before): live everywhere, in Go.
    ("pane.back", Some(Context::Global), Some(Menu::Go)),
    ("pane.forward", Some(Context::Global), Some(Menu::Go)),
    ("fantasy.matchup.", Some(Context::Pane(Pane::Matchup)), None),
    ("fantasy.add-player", Some(Context::Pane(Pane::Matchup)), None),
    ("fantasy.drop-player", Some(Context::Pane(Pane::Matchup)), None),
    ("fantasy.day.", Some(Context::Pane(Pane::Matchup)), None),
    ("fantasy.bid.", Some(Context::Sheet), None),
    ("who-has.", Some(Context::Sheet), None),
];

fn place_for(id: &str) -> Option<&'static (&'static str, Option<Context>, Option<Menu>)> {
    PLACE_BY_PREFIX.iter().filter(|(p, _, _)| id.starts_with(p)).max_by_key(|(p, _, _)| p.len())
}

/// Command `id`'s context: its prefix's, else its registry's.
pub fn context_for(id: &str, registry: Context) -> Context {
    place_for(id).and_then(|p| p.1).unwrap_or(registry)
}

/// Command `id`'s menu: its prefix's, else its registry's.
pub fn menu_for(id: &str, registry: Menu) -> Menu {
    place_for(id).and_then(|p| p.2).unwrap_or(registry)
}

/// A command as the keymap holds it: where it lives, its keys parsed.
pub struct Entry {
    pub cmd: &'static Command,
    pub context: Context,
    pub menu: Menu,
    pub chords: Vec<Chord>,
}

impl Entry {
    pub fn id(&self) -> &'static str {
        self.cmd.id
    }

    pub fn name(&self) -> &'static str {
        self.cmd.name
    }

    /// The key shown for it ("⌘K"), if it has one.
    pub fn label(&self) -> Option<String> {
        self.chords.first().map(label)
    }

    /// Every key for it, as shown.
    pub fn labels(&self) -> Vec<String> {
        self.chords.iter().map(label).collect()
    }
}

/// The keymap, parsed once, most specific context first (the order keys are tried in).
pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        REGISTRY
            .iter()
            .flat_map(|r| {
                r.commands.iter().map(move |c| Entry {
                    cmd: c,
                    context: context_for(c.id, r.context),
                    menu: menu_for(c.id, r.menu),
                    // A key that doesn't parse is dropped here and fails `every_key_parses`.
                    chords: c.keys.iter().filter_map(|k| Chord::parse(k).ok()).collect(),
                })
            })
            .collect::<Vec<_>>()
    })
}

/// The live entries in the order a key tries them: most specific context first.
fn by_level(live: &[Context]) -> Vec<&'static Entry> {
    let mut v: Vec<&'static Entry> = entries().iter().filter(|e| live.contains(&e.context)).collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.context.level()));
    v
}

/// The command `id`.
pub fn entry(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.cmd.id == id)
}

/// The key shown for command `id` ("⌘R"), from the keymap: what badges and menus print.
pub fn key_label(id: &str) -> Option<String> {
    entry(id).and_then(Entry::label)
}

/// A chord as the Mac writes it ("⇧⌘L", "⌥↓", "J"); Escape as "esc", and a lone ⇧ with a
/// symbol as the symbol it types ("?").
pub fn label(ch: &Chord) -> String {
    let shifted_only = ch.has(ChordMod::Shift) && !command_chord(ch) && !ch.has(ChordMod::Alt);
    match ch.key() {
        ChordKey::Escape if !command_chord(ch) => "esc".into(),
        ChordKey::Char('/') if shifted_only => "?".into(),
        ChordKey::Char('[') if shifted_only => "{".into(),
        ChordKey::Char(']') if shifted_only => "}".into(),
        _ => ch.label_on(KeyPlatform::Mac),
    }
}

/// Run command `id` (a button, a menu item, a palette row). Whether it did anything.
pub fn run(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    let Some(e) = entry(id) else { return false };
    let done = (e.cmd.run)(s, tx);
    s.keys.history.observe(s.place());
    done
}

/// The contexts live now, outermost first.
pub fn active(s: &State) -> Vec<Context> {
    contexts(s, s.keys.overlay_open())
}

/// The contexts as they are behind the palette and help (what a command picked there runs in).
pub fn active_behind_overlays(s: &State) -> Vec<Context> {
    contexts(s, false)
}

fn contexts(s: &State, overlay: bool) -> Vec<Context> {
    let mut v = vec![Context::Anywhere];
    if !matches!(s.auth, Auth::Demo | Auth::SignedIn { .. }) {
        return v;
    }
    if s.sheet_open() {
        v.push(Context::Sheet);
        return v;
    }
    if overlay {
        return v; // the palette and the help have their own keys
    }
    v.push(Context::Global);
    v.push(Context::Screen(s.tab));
    let panes = Pane::open(s);
    if !panes.is_empty() {
        v.push(Context::AnyPane);
    }
    v.extend(panes.into_iter().map(Context::Pane));
    v
}

/// Whether command `id` applies now (its context is live).
pub fn is_live(s: &State, id: &str) -> bool {
    entry(id).is_some_and(|e| active(s).contains(&e.context))
}

/// A chord the capture hook takes: with ⌘ or ⌃, or an F-key.
fn command_chord(ch: &Chord) -> bool {
    ch.has(ChordMod::Primary) || ch.has(ChordMod::Ctrl) || ch.has(ChordMod::Super) || matches!(ch.key(), ChordKey::Function(_))
}

/// Keys a text field edits with, even with ⌘ (⌘← to the line's start, ⌘↩ to submit…): a
/// field keeps them.
fn editing_key(ch: &Chord) -> bool {
    matches!(
        ch.key(),
        ChordKey::Left
            | ChordKey::Right
            | ChordKey::Up
            | ChordKey::Down
            | ChordKey::Home
            | ChordKey::End
            | ChordKey::Enter
            | ChordKey::Backspace
            | ChordKey::Delete
            | ChordKey::Tab
    ) || matches!(ch.key(), ChordKey::Char('a' | 'c' | 'v' | 'x' | 'z' | 'y'))
}

/// The window's capture hook (`App::on_key_capture`): the palette's and help's own keys, then
/// ⌘/⌃ chords and F-keys for the live contexts.
pub fn capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd {
        s.keys.chorded = true; // ⌘ held for a chord, not to peek at hints
    }
    if let Some(done) = overlay_key(s, ev, tx) {
        return done;
    }
    if matches!(ev.key, Key::Function(6)) {
        return false; // Rune cycles the landmarks itself (and remembers focus in each)
    }
    dispatch(s, ev, tx, true)
}

/// Plain keys for the live contexts, after the focused control passed them on: the window's
/// `on_key`, and screens that must hear keys before their roving groups do.
pub fn plain(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    dispatch(s, ev, tx, false)
}

fn dispatch(s: &mut State, ev: &KeyEvent, tx: &mut Tx, command: bool) -> bool {
    let typing = tx.text_focused();
    if !command && typing {
        return false;
    }
    let live = active(s);
    s.view.by_key = true;
    let mut done = false;
    for e in by_level(&live) {
        // The layout's own reading first; the US one too, as a key event may report either
        // ("?" or "/" with ⇧).
        let hit =
            e.chords.iter().any(|c| command_chord(c) == command && !(typing && editing_key(c)) && (c.matches_tx(ev, tx) || c.matches(ev)));
        if hit && (e.cmd.run)(s, tx) {
            done = true;
            break;
        }
    }
    s.view.by_key = false;
    if done {
        s.keys.history.observe(s.place());
    }
    done
}

/// The palette's and the help's keys while one is open; `None` passes the key on.
fn overlay_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> Option<bool> {
    let plain = !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt);
    let is = |c: char| matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case(&c.to_string()));
    if s.keys.palette {
        if ev.mods.cmd && is('k') {
            s.keys.close_overlays();
            return Some(true);
        }
        return match ev.key {
            Key::Escape => {
                s.keys.close_overlays();
                Some(true)
            }
            Key::Down if plain => Some(s.keys.move_palette(s_items_len(s), 1)),
            Key::Up if plain => Some(s.keys.move_palette(s_items_len(s), -1)),
            Key::Enter if plain => Some(palette::run_selected(s, tx)),
            _ => None,
        };
    }
    if s.keys.help {
        if ev.mods.cmd && is('/') && !ev.mods.shift {
            s.keys.close_overlays();
            return Some(true);
        }
        let on_row = tx.focused().and_then(|f| f.strip_prefix("help-row-")).map(str::to_string);
        return match ev.key {
            Key::Escape => {
                s.keys.close_overlays();
                Some(true)
            }
            Key::Down if plain && on_row.is_none() => {
                let first = help::groups(s, &s.keys.help_q.text).into_iter().flat_map(|g| g.rows).next();
                if let Some(r) = first {
                    tx.focus(help::row_key(r.id), true);
                }
                Some(true)
            }
            Key::Up if plain && on_row.is_some() => {
                let first = help::groups(s, &s.keys.help_q.text).into_iter().flat_map(|g| g.rows).next();
                if first.is_some_and(|r| Some(r.id) == on_row.as_deref()) {
                    tx.focus("help-filter", true);
                    return Some(true);
                }
                None // the list's own roving focus
            }
            Key::Enter if plain => match on_row {
                Some(id) => {
                    s.keys.close_overlays();
                    Some(run(s, &id, tx))
                }
                None => None,
            },
            _ => None,
        };
    }
    None
}

fn s_items_len(s: &State) -> usize {
    palette::items(s, &s.keys.palette_q.text).len()
}

/// How long ⌘ is held alone before every hint shows.
pub const PEEK_AFTER: f64 = 0.5;

/// The keymap's own state: the palette, the help, hints peeking while ⌘ is held, the pane
/// history ⌘[ ⌘] walk, and what the menu bar last showed.
pub struct KeyState {
    pub palette: bool,
    pub palette_q: rune::TextEdit,
    /// The highlighted row, for the query it was moved under (another query starts at the top).
    palette_sel: (String, usize),
    pub help: bool,
    pub help_q: rune::TextEdit,
    /// Focus when the palette or help opened; it goes back there when they close.
    pub opener: Option<String>,
    /// ⌘ is down alone (`App::on_modifiers`), and since when on the poll's clock.
    cmd_down: bool,
    cmd_since: Option<f64>,
    /// A key went down with ⌘ held: a chord, not a peek.
    chorded: bool,
    /// Every hint shows (⌘ held long enough); released on key up.
    pub peek: bool,
    pub history: History,
    menu_sig: Option<u64>,
}

impl Default for KeyState {
    fn default() -> Self {
        KeyState {
            palette: false,
            palette_q: rune::TextEdit::new(""),
            palette_sel: (String::new(), 0),
            help: false,
            help_q: rune::TextEdit::new(""),
            opener: None,
            cmd_down: false,
            cmd_since: None,
            chorded: false,
            peek: false,
            history: History::default(),
            menu_sig: None,
        }
    }
}

impl KeyState {
    pub fn overlay_open(&self) -> bool {
        self.palette || self.help
    }

    pub fn close_overlays(&mut self) {
        self.palette = false;
        self.help = false;
    }

    /// The palette's highlighted row for `query`, clamped to `len`.
    pub fn palette_sel(&self, query: &str, len: usize) -> usize {
        let at = if self.palette_sel.0 == query { self.palette_sel.1 } else { 0 };
        at.min(len.saturating_sub(1))
    }

    pub fn set_palette_sel(&mut self, at: usize) {
        self.palette_sel = (self.palette_q.text.to_string(), at);
    }

    /// Move the palette's highlight `by` rows (wrapping).
    fn move_palette(&mut self, len: usize, by: isize) -> bool {
        if len == 0 {
            return true;
        }
        let q = self.palette_q.text.to_string();
        let at = self.palette_sel(&q, len) as isize;
        let next = (at + by).rem_euclid(len as isize) as usize;
        self.palette_sel = (q, next);
        true
    }
}

impl State {
    /// A sheet or confirmation is up.
    pub fn sheet_open(&self) -> bool {
        self.update.sheet.is_some()
            || self.cash.is_some()
            || self.move_sheet.is_some()
            || self.desk.confirm.is_some()
            || self.fx.who_has.showing()
    }

    /// Whether keycap hints show on buttons: the setting, or ⌘ held.
    pub fn hints_shown(&self) -> bool {
        self.more.show_shortcut_hints || self.keys.peek
    }

    /// The pane's place now (for ⌘[ ⌘]).
    pub fn place(&self) -> Option<Place> {
        Place::of(self)
    }

    /// Open the ⌘K palette (again: closes it), focus in its field.
    pub fn open_palette(&mut self, tx: &mut Tx) -> bool {
        if self.keys.palette {
            self.keys.close_overlays();
            return true;
        }
        self.keys.opener = tx.focused().filter(|f| !f.starts_with('#')).map(str::to_string);
        self.keys.close_overlays();
        self.keys.palette = true;
        self.keys.palette_q = rune::TextEdit::new("");
        self.keys.palette_sel = (String::new(), 0);
        tx.focus_when_shown("palette-input", false);
        true
    }

    /// Open the ⌘/ help (again: closes it), focus in its filter.
    pub fn open_help(&mut self, tx: &mut Tx) -> bool {
        if self.keys.help {
            self.keys.close_overlays();
            return true;
        }
        self.keys.opener = tx.focused().filter(|f| !f.starts_with('#')).map(str::to_string);
        self.keys.close_overlays();
        self.keys.help = true;
        self.keys.help_q = rune::TextEdit::new("");
        tx.focus_when_shown("help-filter", false);
        true
    }
}

/// `App::on_modifiers`: ⌘ alone going down starts the hint peek's clock; letting go hides them.
pub fn on_modifiers(s: &mut State, mods: Mods, tx: &mut Tx) {
    let alone = mods.cmd && !mods.shift && !mods.alt && !mods.ctrl;
    if alone == s.keys.cmd_down {
        return;
    }
    s.keys.cmd_down = alone;
    s.keys.cmd_since = None;
    s.keys.chorded = false;
    if alone {
        tx.wake_after(Duration::ZERO); // the poll stamps when it went down
    } else {
        s.keys.peek = false;
    }
}

/// The keymap's share of the app's poll: the hint peek, the pane history, and the menu bar's
/// enabled and checked states. Whether anything on screen changed.
pub fn poll(s: &mut State, now: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.keys.cmd_down && !s.keys.chorded && !s.keys.peek {
        let since = *s.keys.cmd_since.get_or_insert(now);
        let left = PEEK_AFTER - (now - since);
        if left <= 0.0 {
            s.keys.peek = true;
            changed = true;
        } else {
            _tx.wake_after(Duration::from_secs_f64(left));
        }
    }
    let place = s.place();
    s.keys.history.observe(place);
    let sig = menu_signature(s);
    if s.keys.menu_sig != Some(sig) {
        s.keys.menu_sig = Some(sig);
        if let Some(h) = crate::backend::handle()
            && let Err(e) = h.set_menu(menu::items(Some(s)))
        {
            crate::log::warn("menu", e.to_string());
        }
    }
    changed
}

/// What the menu bar's enabled and checked states depend on.
fn menu_signature(s: &State) -> u64 {
    let mut h = DefaultHasher::new();
    for c in active(s) {
        c.hash(&mut h);
    }
    for id in menu::CHECKABLE {
        menu::checked(s, id).hash(&mut h);
    }
    (s.keys.history.can_go_back(), s.keys.history.can_go_forward(), s.pane.stack.len(), s.pane.forward.len()).hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests;
