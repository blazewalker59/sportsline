//! The keymap's own checks: every key parses, ids are unique, no two commands that can be
//! live together at the same level share a key, and the menu bar shows every command with a key.

use rune::KeyPlatform;

use super::*;

#[test]
fn every_key_parses_and_every_id_is_unique() {
    let mut ids = std::collections::HashSet::new();
    for r in REGISTRY {
        for c in r.commands {
            assert!(ids.insert(c.id), "{} is registered twice", c.id);
            assert!(!c.name.is_empty(), "{} has no name", c.id);
            for k in c.keys {
                assert!(Chord::parse(k).is_ok(), "{}: {k:?} doesn't parse", c.id);
            }
        }
    }
    assert_eq!(entries().len(), ids.len());
}

#[test]
fn no_two_commands_share_a_key_where_both_apply() {
    let all = entries();
    let mut clashes = vec![];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            if a.context.level() != b.context.level() || !a.context.co_occurs(b.context) {
                continue;
            }
            for ca in &a.chords {
                for cb in &b.chords {
                    if ca.same_keys(cb, KeyPlatform::Mac) {
                        clashes.push(format!("{} ({:?}) and {} ({:?}) both bind {}", a.id(), a.context, b.id(), b.context, label(ca)));
                    }
                }
            }
        }
        // Nor one command binding the same key twice.
        for (j, ca) in a.chords.iter().enumerate() {
            assert!(!a.chords[j + 1..].iter().any(|cb| ca.same_keys(cb, KeyPlatform::Mac)), "{} lists a key twice", a.id());
        }
    }
    assert!(clashes.is_empty(), "key conflicts:\n{}", clashes.join("\n"));
}

#[test]
fn contexts_overlap_as_the_screens_do() {
    use Context::*;
    let tl = Screen(Tab::Timeline);
    assert!(tl.co_occurs(Pane(super::Pane::Game)) && !tl.co_occurs(Pane(super::Pane::Prediction)));
    assert!(!tl.co_occurs(Screen(Tab::Fantasy)), "one screen at a time");
    assert!(Pane(super::Pane::Matchup).co_occurs(Pane(super::Pane::Players)), "both Fantasy panes can be open");
    assert!(!Sheet.co_occurs(Global) && Sheet.co_occurs(Anywhere), "a sheet keeps only Anywhere keys");
    assert!(AnyPane.co_occurs(Pane(super::Pane::Prediction)) && !AnyPane.co_occurs(Sheet));
}

#[test]
fn mixed_lists_take_their_contexts_by_id_prefix() {
    use Context::*;
    let fantasy = Screen(Tab::Fantasy);
    assert_eq!(context_for("fantasy.matchup.refresh", fantasy), Pane(super::Pane::Matchup));
    assert_eq!(context_for("fantasy.league.refresh", fantasy), fantasy, "no prefix: the registry's");
    assert_eq!(context_for("who-has.pass", fantasy), Sheet);
    assert_eq!(context_for("pane.back", Pane(super::Pane::Game)), Global, "⌘[ ⌘] work everywhere");
    assert_eq!(menu_for("pane.back", Menu::Timeline), Menu::Go);
    assert_eq!(context_for("pane.close", Pane(super::Pane::Game)), Pane(super::Pane::Game));
    assert_eq!(context_for("timeline.next-play", Screen(Tab::Timeline)), Screen(Tab::Timeline));
    // The pending lists' keys sit where they don't clash with ours: a pane's ⌘R and Esc shadow
    // the global ones (a higher level); the Fantasy pane's [ ] never meets the Timeline's.
    assert!(Pane(super::Pane::Matchup).level() > Global.level());
    assert!(!Pane(super::Pane::Matchup).co_occurs(Screen(Tab::Timeline)));
}

#[test]
fn the_spec_shortcuts_are_bound() {
    for (id, key) in [
        ("go.timeline", "⌘1"),
        ("go.predictions", "⌘2"),
        ("go.fantasy", "⌘3"),
        ("go.follows", "⌘4"),
        ("go.alerts", "⌘5"),
        ("go.palette", "⌘K"),
        ("edit.find", "⌘F"),
        ("view.refresh", "⌘R"),
        ("app.settings", "⌘,"),
        ("help.shortcuts", "⌘/"),
        ("pane.back", "⌘["),
        ("pane.forward", "⌘]"),
        ("view.toggle-pane", "⌘\\"),
        ("window.close", "⌘W"),
        ("view.theme", "⇧⌘L"),
        ("view.shortcut-hints", "⇧⌘/"),
        ("go.next-region", "F6"),
        ("go.previous-region", "⇧F6"),
        ("predictions.cash-out", "C"),
        ("timeline.next-play", "J"),
    ] {
        assert_eq!(key_label(id).as_deref(), Some(key), "{id}");
    }
}

#[test]
fn every_command_with_a_menu_is_in_the_bar_with_its_key() {
    let model = menu::model(None);
    for e in entries() {
        let item = model.iter().find(|m| m.id == e.id());
        if e.menu == Menu::System {
            assert!(item.is_none(), "{} is AppKit's own item", e.id());
            continue;
        }
        let item = item.unwrap_or_else(|| panic!("{} has no menu item", e.id()));
        assert_eq!(item.menu, e.menu);
        assert_eq!(item.label, e.label(), "{}", e.id());
        if let Some(ch) = e.chords.first() {
            let sc = menu::shortcut(ch).unwrap_or_else(|| panic!("{}: {ch} makes no key equivalent", e.id()));
            assert_eq!(item.shortcut.as_deref(), Some(sc.to_string().as_str()), "{}", e.id());
        }
    }
    let help = model.iter().find(|m| m.id == "help.shortcuts").expect("Help → Keyboard Shortcuts");
    assert_eq!((help.menu, help.label.as_deref()), (Menu::Help, Some("⌘/")));
}
