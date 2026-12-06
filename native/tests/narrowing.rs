//! The Timeline's narrowing cards, headless: under Fantasy every league's Matchup and under
//! Predictions every open Prediction as a card that says what it is in full (no text cut short
//! at 1440 points), the "ONLY …" bar's readable summary, the cards as a roving group (← → ↑ ↓
//! across rows, Home End, Return and Space narrow, Esc widens), and ⇧] ⇧[ ⌘⌫ from anywhere on
//! the Timeline, in the menu bar, the ⌘/ help and the hint badges. Following steps through the
//! board's Games. The game tiles say when a Game starts, never "SCHEDULED".

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::fantasy_extras::demo;
use sportsline::app::State;
use sportsline::config::{Config, Dev};
use sportsline::timeline::Narrow;

fn rt_at(size: (f32, f32), scene: fn(&mut State, bool)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }));
    settle(&mut rt);
    rt.update(|s, _| scene(s, false));
    settle(&mut rt);
    // Twice: the cards' row reports its width once it's laid out.
    settle(&mut rt);
    rt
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

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
}

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.key)
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

/// Every text drawn inside the element `key`.
fn texts_in(rt: &Runtime<State>, key: &str) -> Vec<ElementInfo> {
    let r = element(rt, key).rect;
    let inside = |e: &ElementInfo| {
        e.rect[0] >= r[0] - 0.5
            && e.rect[1] >= r[1] - 0.5
            && e.rect[0] + e.rect[2] <= r[0] + r[2] + 0.5
            && e.rect[1] + e.rect[3] <= r[1] + r[3] + 0.5
    };
    rt.elements().into_iter().filter(|e| e.text.is_some() && !e.exiting && inside(e)).collect()
}

/// The texts in `key` and none cut short.
fn whole_texts(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let texts = texts_in(rt, key);
    let cut: Vec<&String> = texts.iter().filter(|e| e.text_cut).filter_map(|e| e.text.as_ref()).collect();
    assert!(cut.is_empty(), "{key}: cut short: {cut:?}");
    texts.into_iter().filter_map(|e| e.text).collect()
}

const SHIFT: Mods = Mods { shift: true, cmd: false, alt: false, ctrl: false, logo: false };
const CMD: Mods = Mods { shift: false, cmd: true, alt: false, ctrl: false, logo: false };

fn next(rt: &mut Runtime<State>) {
    press(rt, Key::Text("}".into()), SHIFT);
}

fn previous(rt: &mut Runtime<State>) {
    press(rt, Key::Text("{".into()), SHIFT);
}

#[test]
fn matchup_cards_name_the_league_both_teams_and_the_live_score_in_full() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_fantasy);
    let leagues = read(&mut rt, |s| {
        s.fantasy.ready().map(|f| f.leagues.iter().filter(|l| l.matchup.is_some()).cloned().collect::<Vec<_>>()).unwrap_or_default()
    });
    assert_eq!(leagues.len(), 5, "every demo league with a Matchup has a card");
    for l in &leagues {
        let m = l.matchup.as_ref().expect("a Matchup");
        let o = m.opponent.as_ref().expect("an opponent");
        let key = format!("narrow-{}", l.id);
        let texts = whole_texts(&rt, &key);
        let league = m.league_name.clone().unwrap_or_else(|| l.name.clone());
        assert!(texts.contains(&league.to_uppercase()), "{key}: the league, whole: {texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("ESPN LEAGUE · ")), "{key}: marked as a league: {texts:?}");
        assert!(
            texts.contains(&m.mine.name.trim().to_string()) && texts.contains(&o.name.trim().to_string()),
            "{key}: both teams: {texts:?}"
        );
        let score = |n: f64| if m.categories.is_some() { format!("{}", n.round() as i64) } else { format!("{n:.1}") };
        assert!(texts.contains(&score(o.score)), "{key}: their score: {texts:?}");
        let label = element(&rt, &key).label.unwrap_or_default();
        assert!(label.contains(&league) && label.contains("Your team") && label.contains(m.mine.name.trim()), "{label}");
    }
    // The NFL Matchup: points to one place, the Viewer's Starters in play and to go, a light.
    let nfl = whole_texts(&rt, &format!("narrow-{}", demo::NFL));
    assert!(nfl.contains(&"83.3".to_string()) && nfl.contains(&"114.2".to_string()), "{nfl:?}");
    assert!(nfl.iter().any(|t| t.contains("IN PLAY")), "{nfl:?}");
    assert!(rt.find(&format!("narrow-led-{}", demo::NFL)).is_some(), "Starters in play: the light");
    // The category Matchup: its record of categories.
    let nba = whole_texts(&rt, &format!("narrow-{}", demo::NBA));
    assert!(nba.iter().any(|t| t.ends_with("CATEGORIES")), "{nba:?}");
    // Narrowed to it: the card is checked and the bar reads whole.
    assert!(element(&rt, &format!("narrow-{}", demo::NFL)).item_selected, "the card narrowed to is selected");
    let bar = whole_texts(&rt, "narrow-strip");
    assert!(bar.iter().any(|t| t == "ONLY STAFFORD INFECTION 83.3 – 114.2 MAYE DAY · GRIDIRON GURUS"), "{bar:?}");
}

#[test]
fn long_team_and_league_names_wrap_rather_than_cut() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_fantasy);
    act(&mut rt, |s| {
        if let sportsline::app::Load::Ready(f) = &mut s.fantasy
            && let Some(l) = f.leagues.iter_mut().find(|l| l.id == demo::NBA)
            && let Some(m) = l.matchup.as_mut()
        {
            m.league_name = Some("OG SNU Trophy League VI Basketball Dynasty".into());
            m.mine.name = "SNU Dynasty ".into();
            if let Some(o) = m.opponent.as_mut() {
                o.name = "Atleast McConk is Cooked Again".into();
            }
        }
    });
    let texts = whole_texts(&rt, &format!("narrow-{}", demo::NBA));
    assert!(texts.contains(&"SNU Dynasty".to_string()) && texts.contains(&"Atleast McConk is Cooked Again".to_string()), "{texts:?}");
    assert!(texts.contains(&"OG SNU TROPHY LEAGUE VI BASKETBALL DYNASTY".to_string()), "{texts:?}");
}

#[test]
fn prediction_cards_show_odds_worth_progress_and_their_games() {
    let rt = rt_at((1440.0, 900.0), sportsline::app::narrow_predictions);
    let combo = whole_texts(&rt, "narrow-pr_burrow_combo");
    for want in ["Joe Burrow: 225+ passing yards", "Ja'Marr Chase: 75+ receiving yards", "41%", "Worth $32.80", "+$8.80", "Pays $80.00"] {
        assert!(combo.iter().any(|t| t == want || t == &want.to_uppercase()), "combo: {want}: {combo:?}");
    }
    assert!(combo.iter().any(|t| t == "180/225 PASS YDS"), "the stat's progress: {combo:?}");
    assert!(combo.iter().any(|t| t.contains("Q3 4:12")), "its Game's state: {combo:?}");
    assert!(combo.iter().any(|t| t == "2 LEGS · 0 HIT"), "{combo:?}");
    let five = whole_texts(&rt, "narrow-pr_nfl_combo");
    for leg in ["Cincinnati wins", "Detroit wins", "Green Bay wins", "Chicago wins", "Denver wins", "HIT", "9%"] {
        assert!(five.iter().any(|t| t == leg), "five-leg combo: {leg}: {five:?}");
    }
    assert!(five.iter().any(|t| t.contains("2 LIVE") && t.contains("2 TO GO")), "{five:?}");
    let single = whole_texts(&rt, "narrow-pr_burrow_td");
    assert!(single.iter().any(|t| t == "Joe Burrow: 2+ passing touchdowns") && single.iter().any(|t| t == "1 / 2 pass td"), "{single:?}");
    assert!(single.iter().any(|t| t == "▼ 8"), "odds down since entry: {single:?}");
    // Narrowed to the props combo: its Player legs' Game is on the board; the bar reads whole.
    assert!(rt.find("tile-gm_fx_cin_cle").is_some(), "the board shows the legs' Game");
    let bar = whole_texts(&rt, "narrow-strip");
    assert!(bar.iter().any(|t| t.starts_with("ONLY JOE BURROW: 225+ PASSING YARDS + 1 MORE · 0/2 LEGS HIT · 41%")), "{bar:?}");
}

#[test]
fn the_cards_rove_across_rows_and_return_narrows_and_esc_widens() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_fantasy);
    act(&mut rt, |s| s.narrow(None));
    let keys: Vec<String> = read(&mut rt, |s| s.narrow_options().iter().map(sportsline::app::timeline::narrow_key).collect());
    assert_eq!(keys.len(), 5);
    let cols = read(&mut rt, |s| sportsline::ui::narrowing::columns(s.view.narrow_w));
    assert_eq!(cols, 4, "four cards a row at 1440");
    let first = keys[0].clone();
    rt.update(|_, tx| tx.focus(first, true));
    settle(&mut rt);
    press(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[1].clone()), "→ the next card");
    press(&mut rt, Key::Left, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[4].clone()), "↓ the card under it, in the next row");
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[4].clone()), "↓ from the last row: stays");
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[0].clone()), "↑ back up a row");
    press(&mut rt, Key::End, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[4].clone()));
    press(&mut rt, Key::Home, Mods::default());
    assert_eq!(focused_key(&rt), Some(keys[0].clone()));
    press(&mut rt, Key::Enter, Mods::default());
    let first_id = keys[0].trim_start_matches("narrow-").to_string();
    assert_eq!(read(&mut rt, |s| s.view.narrow.clone()), Some(Narrow::Matchup(first_id.clone())), "Return narrows");
    assert!(rt.find("narrow-strip").is_some());
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(read(&mut rt, |s| s.view.narrow.clone()), None, "Esc widens");
    press(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(read(&mut rt, |s| s.view.narrow.clone()), Some(Narrow::Matchup(first_id)), "Space narrows too");
    assert_eq!(focused_key(&rt), Some(keys[0].clone()), "focus stays on the card");
}

#[test]
fn shift_brackets_step_the_narrowing_and_cmd_backspace_clears_it() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_predictions);
    act(&mut rt, |s| s.narrow(None));
    let opts = read(&mut rt, |s| s.narrow_options());
    assert_eq!(opts.len(), 3);
    let narrow = |rt: &mut Runtime<State>| read(rt, |s| s.view.narrow.clone());
    next(&mut rt);
    assert_eq!(narrow(&mut rt), Some(opts[0].clone()), "}} from the whole Scope: the first");
    assert_eq!(focused_key(&rt).as_deref(), Some(sportsline::app::timeline::narrow_key(&opts[0]).as_str()), "focus follows, ringed");
    next(&mut rt);
    assert_eq!(narrow(&mut rt), Some(opts[1].clone()));
    previous(&mut rt);
    previous(&mut rt);
    assert_eq!(narrow(&mut rt), None, "{{ past the first: the whole Scope");
    previous(&mut rt);
    assert_eq!(narrow(&mut rt), Some(opts[2].clone()), "{{ from the whole Scope: the last");
    press(&mut rt, Key::Backspace, CMD);
    assert_eq!(narrow(&mut rt), None, "⌘⌫ widens");
    // The bar's SHOW ALL and the head's ‹ › do the same by pointer.
    rt.click("narrow-next");
    settle(&mut rt);
    assert_eq!(narrow(&mut rt), Some(opts[0].clone()));
    rt.click("show-all");
    settle(&mut rt);
    assert_eq!(narrow(&mut rt), None);
}

#[test]
fn following_steps_through_the_boards_games() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_following);
    let games: Vec<String> = read(&mut rt, |s| s.board_games(&s.stakes()).iter().map(|g| g.id.clone()).collect());
    assert!(games.len() >= 2, "{games:?}");
    next(&mut rt);
    assert_eq!(read(&mut rt, |s| s.selected.clone()), Some(games[0].clone()), "}} opens the board's first Game");
    next(&mut rt);
    assert_eq!(read(&mut rt, |s| s.selected.clone()), Some(games[1].clone()));
    press(&mut rt, Key::Backspace, CMD);
    assert_eq!(read(&mut rt, |s| s.selected.clone()), None, "⌘⌫ back to the whole Scope");
}

#[test]
fn the_narrowing_commands_are_in_the_menu_the_help_and_the_hints() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_fantasy);
    let ids = ["timeline.next-narrowing", "timeline.previous-narrowing", "timeline.clear-narrowing"];
    let model = sportsline::keys::menu::model(None);
    for id in ids {
        let item = model.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id} in the menu bar"));
        assert_eq!(item.menu, sportsline::keys::Menu::Timeline);
        assert!(item.shortcut.is_some(), "{id} has a key equivalent");
    }
    assert_eq!(sportsline::keys::key_label("timeline.next-narrowing").as_deref(), Some("}"));
    assert_eq!(sportsline::keys::key_label("timeline.previous-narrowing").as_deref(), Some("{"));
    assert_eq!(sportsline::keys::key_label("timeline.clear-narrowing").as_deref(), Some("⌘⌫"));
    let rows: Vec<&str> = read(&mut rt, |s| sportsline::keys::help::groups(s, "").into_iter().flat_map(|g| g.rows).map(|r| r.id).collect());
    for id in ids {
        assert!(rows.contains(&id), "{id} in the ⌘/ help");
    }
    act(&mut rt, |s| s.more.show_shortcut_hints = true);
    for id in ids {
        assert!(rt.find(&format!("hint-badge-{id}")).is_some(), "{id}'s hint badge");
    }
}

#[test]
fn game_tiles_say_when_a_game_starts_and_nothing_is_cut() {
    let mut rt = rt_at((1440.0, 900.0), sportsline::app::narrow_predictions);
    act(&mut rt, |s| s.narrow(None));
    // gm_fx_gb_no starts as ESPN writes it ("…T01:20Z"): a time, not "SCHEDULED".
    let tile = whole_texts(&rt, "tile-gm_fx_gb_no");
    assert!(tile.iter().any(|t| t.ends_with(" PM") || t.ends_with(" AM")), "{tile:?}");
    assert!(!tile.iter().any(|t| t.contains("SCHE")), "{tile:?}");
    let ids: Vec<String> = read(&mut rt, |s| s.board_games(&s.stakes()).iter().map(|g| g.id.clone()).collect());
    assert!(ids.len() >= 5);
    for id in ids {
        whole_texts(&rt, &format!("tile-{id}"));
    }
}

#[test]
fn every_card_fits_at_2000_and_a_narrow_window_wraps_them() {
    for (w, cols) in [(2000.0, 6), (1000.0, 2)] {
        let mut rt = rt_at((w, 900.0), sportsline::app::narrow_fantasy);
        assert_eq!(read(&mut rt, |s| sportsline::ui::narrowing::columns(s.view.narrow_w)), cols, "at {w}");
        let keys: Vec<String> = read(&mut rt, |s| s.narrow_options().iter().map(sportsline::app::timeline::narrow_key).collect());
        for k in keys {
            let r = element(&rt, &k).rect;
            assert!(r[0] >= 0.0 && r[0] + r[2] <= w, "{k} on screen at {w}: {r:?}");
            whole_texts(&rt, &k);
        }
    }
}
