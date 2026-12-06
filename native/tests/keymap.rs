//! The app-wide keymap from the keyboard, headless on demo data (native-keyboard-spec.md):
//! Tab through the regions in visual order, F6 between them, ⌘K Quick Jump, the ⌘/ help and
//! its filter, keycap hints (the setting, ⇧⌘/, and ⌘ held), the global shortcuts, and the
//! menu bar the keymap generates.

use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, Runtime};
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};
use sportsline::keys::{self, Menu};

fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

fn runtime() -> (Runtime<State>, rune::AppHandle<State>) {
    let app = sportsline::app::build();
    let handle = app.handle();
    let mut rt = app.headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(config()));
    settle(&mut rt);
    (rt, handle)
}

fn demo() -> Runtime<State> {
    runtime().0
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn cmd(rt: &mut Runtime<State>, ch: &str) {
    press(rt, Key::Text(ch.into()), Mods { cmd: true, ..Mods::default() });
}

fn cmd_shift(rt: &mut Runtime<State>, ch: &str) {
    press(rt, Key::Text(ch.into()), Mods { cmd: true, shift: true, ..Mods::default() });
}

fn plain(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::default());
}

fn focused(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting)
}

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    focused(rt).and_then(|e| e.key)
}

/// A live (not leaving) element.
fn shown(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).unwrap_or_default()
}

/// Which region focus is in: the title bar, the screen's header, its list, the pane.
fn region(rt: &Runtime<State>) -> Option<usize> {
    let path = focused(rt)?.path;
    let has = |k: &str| path.split('/').any(|p| p == k);
    if has("titlebar") {
        Some(0)
    } else if has("screen-header") {
        Some(1)
    } else if has("list-scroll") {
        Some(2)
    } else if has("game-pane") || has("prediction-pane") {
        Some(3)
    } else {
        None
    }
}

fn open_first_game(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        let id = s.tl.ordered_games().first().map(|g| g.id.clone());
        s.select(id);
    });
    settle(rt);
    assert!(rt.find("game-pane").is_some());
}

#[test]
fn tab_moves_through_the_regions_in_visual_order() {
    let mut rt = demo();
    open_first_game(&mut rt);
    let mut seen: Vec<usize> = vec![];
    for _ in 0..120 {
        plain(&mut rt, Key::Tab);
        let Some(r) = region(&rt) else { continue };
        if seen.last() != Some(&r) {
            seen.push(r);
        }
        if seen.len() == 5 {
            break;
        }
    }
    assert_eq!(&seen[..4], &[0, 1, 2, 3], "title bar → Scopes and controls → Plays → pane, then round again: {seen:?}");
    assert_eq!(seen.get(4), Some(&0), "Tab wraps to the title bar");
    assert!(focused(&rt).is_some_and(|e| e.focus_visible), "keyboard focus shows its ring");
}

#[test]
fn f6_cycles_the_regions_and_shift_f6_goes_back() {
    let mut rt = demo();
    open_first_game(&mut rt);
    let mut order = vec![];
    for _ in 0..5 {
        plain(&mut rt, Key::Function(6));
        order.push(region(&rt));
    }
    assert_eq!(order, vec![Some(0), Some(1), Some(2), Some(3), Some(0)], "F6 visits each region, then wraps");
    press(&mut rt, Key::Function(6), Mods { shift: true, ..Mods::default() });
    assert_eq!(region(&rt), Some(3), "⇧F6 goes back to the pane");
    // The menu's Next Region does what F6 does.
    rt.update(|s, tx| {
        keys::run(s, "go.next-region", tx);
    });
    settle(&mut rt);
    assert_eq!(region(&rt), Some(0));
}

#[test]
fn cmd_k_finds_a_team_and_return_opens_its_game() {
    let mut rt = demo();
    plain(&mut rt, Key::Tab);
    let opener = focused_key(&rt);
    cmd(&mut rt, "k");
    assert!(shown(&rt, "palette"), "⌘K opens Quick Jump");
    assert_eq!(rt.presented_focus_key(), Some("palette-input"), "typing goes to its field");
    assert!(shown(&rt, "palette-row-0"), "screens and actions before anything's typed");

    let (game, team) = read(&mut rt, |s| {
        let g = s.tl.ordered_games().into_iter().next().expect("a game");
        (g.id.clone(), g.home_team.name.clone().unwrap_or_else(|| g.home_team.abbreviation.clone()))
    });
    rt.paste(team.clone());
    settle(&mut rt);
    let rows = read(&mut rt, |s| keys::palette::items(s, &s.keys.palette_q.text));
    assert!(rows.iter().any(|r| r.title == team), "{team} is found: {:?}", rows.iter().map(|r| &r.title).collect::<Vec<_>>());
    // Walk to the Team's row with the arrows.
    let at = rows.iter().position(|r| r.title == team).expect("row");
    for _ in 0..at {
        plain(&mut rt, Key::Down);
    }
    assert!(read(&mut rt, |s| s.keys.palette_sel(&s.keys.palette_q.text, 99)) == at);
    plain(&mut rt, Key::Enter);
    assert!(!shown(&rt, "palette"), "Return closes it");
    assert_eq!(read(&mut rt, |s| s.selected.clone()), Some(game), "and opens the Team's Game");

    // Esc closes without going anywhere, and focus goes back where it was.
    cmd(&mut rt, "k");
    rt.paste("predictions");
    settle(&mut rt);
    plain(&mut rt, Key::Escape);
    assert!(!shown(&rt, "palette"));
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline, "Esc went nowhere");
    assert_eq!(focused_key(&rt), opener, "focus is back on what had it");

    // A screen by name.
    cmd(&mut rt, "k");
    rt.paste("predic");
    settle(&mut rt);
    plain(&mut rt, Key::Enter);
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Predictions);

    // ⌘K again closes it.
    cmd(&mut rt, "k");
    cmd(&mut rt, "k");
    assert!(!shown(&rt, "palette"));
}

#[test]
fn cmd_k_runs_a_command_with_its_key_shown() {
    let mut rt = demo();
    cmd(&mut rt, "k");
    rt.paste("graphite");
    settle(&mut rt);
    let first = read(&mut rt, |s| keys::palette::items(s, &s.keys.palette_q.text).into_iter().next()).expect("a row");
    assert_eq!((first.title.as_str(), first.key.as_deref()), ("Light / Graphite", Some("⇧⌘L")));
    let before = read(&mut rt, |s| s.dark);
    plain(&mut rt, Key::Enter);
    assert_ne!(read(&mut rt, |s| s.dark), before, "the command ran");
}

#[test]
fn cmd_slash_lists_this_screen_first_and_filters() {
    let mut rt = demo();
    rt.click("nav-predictions");
    settle(&mut rt);
    rt.click("pred-pr_1");
    settle(&mut rt);
    cmd(&mut rt, "/");
    assert!(shown(&rt, "help"), "⌘/ opens the shortcuts");
    assert_eq!(rt.presented_focus_key(), Some("help-filter"));
    let groups = read(&mut rt, |s| keys::help::groups(s, ""));
    let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
    assert_eq!(&titles[..4], &["Prediction pane", "Predictions", "Navigation", "Global"], "here first: {titles:?}");
    assert!(groups[0].here && groups[1].here && !groups[2].here);
    assert!(groups.iter().any(|g| g.title == "Timeline"), "other screens' too");

    rt.paste("cash");
    settle(&mut rt);
    assert!(shown(&rt, "help-row-predictions.cash-out"));
    assert!(!shown(&rt, "help-row-go.timeline"), "filtered out");
    // By key, as people type it.
    rt.update(|s, _| s.keys.help_q = rune::TextEdit::new("cmd r"));
    settle(&mut rt);
    assert!(shown(&rt, "help-row-view.refresh") && !shown(&rt, "help-row-predictions.cash-out"));
    rt.update(|s, _| s.keys.help_q = rune::TextEdit::new("cash"));
    settle(&mut rt);

    // ↓ from the filter to the rows, Return runs the row's command.
    plain(&mut rt, Key::Down);
    assert_eq!(focused_key(&rt).as_deref(), Some("help-row-predictions.cash-out"));
    plain(&mut rt, Key::Enter);
    assert!(!shown(&rt, "help"), "it closes");
    assert!(read(&mut rt, |s| s.cash.is_some()), "and cashes out");
    plain(&mut rt, Key::Escape);

    // Esc closes; the title bar's ? and ⌘/ again open and close it.
    rt.click("help-button");
    settle(&mut rt);
    assert!(shown(&rt, "help"), "the ? button opens it");
    plain(&mut rt, Key::Escape);
    assert!(!shown(&rt, "help"));
    cmd(&mut rt, "/");
    cmd(&mut rt, "/");
    assert!(!shown(&rt, "help"), "⌘/ toggles");
}

#[test]
fn hints_show_with_the_setting_and_never_move_anything() {
    let mut rt = demo();
    rt.update(|s, _| s.more.show_shortcut_hints = false);
    settle(&mut rt);
    let before = [rect(&rt, "nav-timeline"), rect(&rt, "nav-fantasy"), rect(&rt, "timeline-highlights"), rect(&rt, "settings")];
    assert!(!shown(&rt, "hint-badge-go.timeline"));
    cmd_shift(&mut rt, "?");
    assert!(read(&mut rt, |s| s.more.show_shortcut_hints), "⇧⌘/ turns them on");
    for (id, label) in [("go.timeline", "⌘1"), ("go.predictions", "⌘2"), ("timeline.highlights", "H"), ("app.settings", "⌘,")] {
        let badge = format!("hint-badge-{id}");
        assert!(shown(&rt, &badge), "{id} shows its key");
        let text = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(badge.as_str())).and_then(|e| e.text);
        assert_eq!(text.as_deref(), Some(label), "{id}: from the keymap");
    }
    let after = [rect(&rt, "nav-timeline"), rect(&rt, "nav-fantasy"), rect(&rt, "timeline-highlights"), rect(&rt, "settings")];
    assert_eq!(before, after, "hints take no layout space");
    cmd_shift(&mut rt, "?");
    assert!(!read(&mut rt, |s| s.more.show_shortcut_hints));
    settle(&mut rt);
    assert!(!shown(&rt, "hint-badge-go.timeline"));
}

#[test]
fn holding_cmd_reveals_the_hints_until_it_is_let_go() {
    let mut rt = demo();
    rt.update(|s, _| s.more.show_shortcut_hints = false);
    settle(&mut rt);
    let down = Mods { cmd: true, ..Mods::default() };
    rt.physical_input(PhysicalInput::Modifiers(down));
    rt.frame(1.0 / 60.0);
    rt.frame(0.2);
    assert!(!shown(&rt, "hint-badge-go.timeline"), "not at once: a ⌘ chord shouldn't flash them");
    rt.frame(0.2);
    rt.frame(0.15);
    settle(&mut rt);
    assert!(shown(&rt, "hint-badge-go.timeline"), "after half a second they show");
    assert!(shown(&rt, "hint-badge-view.refresh") || shown(&rt, "hint-badge-timeline.highlights"));
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    settle(&mut rt);
    assert!(!shown(&rt, "hint-badge-go.timeline"), "letting go hides them");
    assert!(!read(&mut rt, |s| s.more.show_shortcut_hints), "the setting is untouched");

    // ⌘ held for a chord (⌘2) is a chord, not a peek.
    rt.physical_input(PhysicalInput::Modifiers(down));
    rt.frame(1.0 / 60.0);
    cmd(&mut rt, "2");
    rt.frame(0.4);
    rt.frame(0.4);
    settle(&mut rt);
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Predictions);
    assert!(!shown(&rt, "hint-badge-go.timeline"), "no hints after a chord");
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    settle(&mut rt);
}

#[test]
fn global_shortcuts_go_refresh_and_close() {
    let mut rt = demo();
    cmd(&mut rt, "2");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Predictions, "⌘2");
    cmd(&mut rt, "3");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Fantasy, "⌘3");
    cmd(&mut rt, ",");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Settings, "⌘,");
    cmd(&mut rt, "5");
    assert_eq!(read(&mut rt, |s| s.more.settings_tab), sportsline::app::extras::SettingsTab::Alerts, "⌘5 Alerts");
    cmd(&mut rt, "1");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline, "⌘1");

    // ⌘\ opens the pane on the Play under the keyboard; ⌘\ again closes it; ⌘W closes it too.
    plain(&mut rt, Key::Text("j".into()));
    cmd(&mut rt, "\\");
    assert!(rt.find("game-pane").is_some(), "⌘\\ opens the pane");
    cmd(&mut rt, "\\");
    assert!(rt.find("game-pane").is_none(), "and closes it");
    cmd(&mut rt, "\\");
    assert!(rt.find("game-pane").is_some(), "the one it closed comes back");
    cmd(&mut rt, "w");
    assert!(rt.find("game-pane").is_none(), "⌘W closes the pane, not the window");

    // ⌘[ ⌘] walk the pane's history.
    let games: Vec<String> = read(&mut rt, |s| s.tl.ordered_games().iter().take(2).map(|g| g.id.clone()).collect());
    for g in &games {
        let g = g.clone();
        rt.update(move |s, _| s.select(Some(g)));
        settle(&mut rt);
    }
    cmd(&mut rt, "[");
    assert_eq!(read(&mut rt, |s| s.selected.clone()), Some(games[0].clone()), "⌘[ back");
    cmd(&mut rt, "]");
    assert_eq!(read(&mut rt, |s| s.selected.clone()), Some(games[1].clone()), "⌘] forward");

    // ⌘⇧L flips the appearance, even over a sheet.
    let before = read(&mut rt, |s| s.dark);
    cmd_shift(&mut rt, "l");
    assert_ne!(read(&mut rt, |s| s.dark), before);

    // ⌘F: the screen's search field, else Quick Jump.
    cmd(&mut rt, "f");
    assert!(shown(&rt, "palette"), "the Timeline has no field: Quick Jump");
    plain(&mut rt, Key::Escape);
    rt.update(|s, _| s.open_settings_tab(sportsline::app::extras::SettingsTab::Leagues));
    settle(&mut rt);
    cmd(&mut rt, "f");
    assert_eq!(rt.presented_focus_key(), Some("college-search"));
}

#[test]
fn a_sheet_keeps_the_app_keys_out() {
    let mut rt = demo();
    rt.update(|s, _| {
        s.go(Tab::Predictions);
        s.open_prediction("pr_1".into());
    });
    settle(&mut rt);
    plain(&mut rt, Key::Text("c".into()));
    assert!(rt.find("cash-out-sheet").is_some());
    cmd(&mut rt, "1");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Predictions, "⌘1 does nothing under a sheet");
    cmd(&mut rt, "k");
    assert!(!shown(&rt, "palette"), "nor ⌘K");
    cmd(&mut rt, "w");
    assert!(rt.find("cash-out-sheet").is_none(), "⌘W closes the sheet");
    assert!(rt.find("prediction-pane").is_some(), "and only the sheet");
}

#[test]
fn typing_in_a_field_keeps_its_keys() {
    let mut rt = demo();
    rt.update(|s, _| s.open_settings_tab(sportsline::app::extras::SettingsTab::Leagues));
    settle(&mut rt);
    rt.click("college-search");
    settle(&mut rt);
    plain(&mut rt, Key::Text("j".into()));
    plain(&mut rt, Key::Text("r".into()));
    assert_eq!(read(&mut rt, |s| s.more.college_q.text.clone()), "jr", "letters type, they don't run commands");
    cmd(&mut rt, "1");
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline, "but ⌘1 still goes");
}

#[test]
fn the_menu_bar_lists_every_shortcut_with_its_key() {
    let (mut rt, handle) = runtime();
    rt.update(|s, _| {
        s.go(Tab::Predictions);
        s.open_prediction("pr_1".into());
    });
    settle(&mut rt);
    let model = read(&mut rt, |s| keys::menu::model(Some(s)));
    let item = |id: &str| model.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("no menu item {id}")).clone();
    for (id, menu, label) in [
        ("help.shortcuts", Menu::Help, "⌘/"),
        ("go.palette", Menu::Go, "⌘K"),
        ("go.timeline", Menu::Go, "⌘1"),
        ("go.next-region", Menu::Go, "F6"),
        ("view.refresh", Menu::View, "⌘R"),
        ("view.toggle-pane", Menu::View, "⌘\\"),
        ("view.theme", Menu::View, "⇧⌘L"),
        ("view.shortcut-hints", Menu::View, "⇧⌘/"),
        ("app.settings", Menu::App, "⌘,"),
        ("edit.find", Menu::Edit, "⌘F"),
        ("predictions.cash-out", Menu::Predictions, "C"),
        ("timeline.highlights", Menu::Timeline, "H"),
    ] {
        let m = item(id);
        assert_eq!((m.menu, m.label.as_deref()), (menu, Some(label)), "{id}");
        assert!(m.shortcut.is_some(), "{id} has a key equivalent");
    }
    assert!(item("predictions.cash-out").enabled, "the open pane's commands are on");
    assert!(!item("timeline.highlights").enabled, "another screen's are off");
    assert!(item("go.predictions").checked && !item("go.timeline").checked, "the screen shown is checked");
    assert!(model.iter().all(|m| m.id != "app.quit" && m.id != "window.close"), "AppKit's own items aren't doubled");

    rt.update(|s, _| s.set_shortcut_hints(true));
    let on = read(&mut rt, |s| keys::menu::model(Some(s)));
    assert!(on.iter().any(|m| m.id == "view.shortcut-hints" && m.checked), "the toggle is checked");
    rt.update(|s, _| s.set_shortcut_hints(false));

    // What Rune's menu validation asks: unique ids, a title each, valid key equivalents.
    let mut ids = std::collections::HashSet::new();
    for m in &model {
        assert!(ids.insert(m.id) && !m.title.is_empty(), "{} twice or untitled", m.id);
        if let Some(sc) = &m.shortcut {
            assert!(rune::Shortcut::parse_on(sc, rune::KeyPlatform::Mac).is_ok(), "{}: {sc}", m.id);
        }
    }
    let items = read(&mut rt, |s| keys::menu::items(Some(s)));
    assert_eq!(items.len(), model.len() + model.iter().filter(|m| m.separator).count() + 2, "plus Sign Out and Try the Demo");
    drop(handle);
    // Picking an item runs its command.
    rt.update(|s, tx| {
        keys::run(s, "go.timeline", tx);
    });
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline);
}
