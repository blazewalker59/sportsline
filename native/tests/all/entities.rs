//! Headless tests of the entity pane on demo data, through the whole app (real layout, real
//! focus and key routing): Play → Player → Team → Game and back, ⌘[ / ⌘] and Esc, focus moving
//! into a view and back to what opened it, box-score cells by arrow keys with Return sorting,
//! F to follow, a Team's unstored Game, the Player's live re-read, and every view fitting every
//! window.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::app::entity::{BACK_KEY, BoxView, COMMANDS, Entity, Open};
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};

const SIZES: [(f32, f32); 5] = [(1280.0, 800.0), (1440.0, 900.0), (1000.0, 700.0), (1920.0, 1200.0), (800.0, 600.0)];

fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

fn demo(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(config()));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn focus(rt: &mut Runtime<State>, k: &str) {
    let k = k.to_string();
    rt.update(move |_, tx| tx.focus(k, true));
    settle(rt);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.key)
}

fn shown(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(k))
}

fn top(rt: &mut Runtime<State>) -> Option<Open> {
    read(rt, |s| s.entity().map(Entity::open))
}

/// Every drawn element ends inside the window (sideways strips excepted).
fn assert_fits(rt: &Runtime<State>, width: f32, what: &str) {
    const SIDEWAYS: [&str; 4] = ["tiles", "league-row", "linescore", "react-"];
    for e in rt.elements() {
        if e.exiting || e.rect[2] <= 0.0 || SIDEWAYS.iter().any(|k| e.path.split('/').any(|p| p.starts_with(*k))) {
            continue;
        }
        let right = e.rect[0] + e.rect[2];
        assert!(right <= width + 0.5, "{what}: {} ends at {right} past {width} ({:?})", e.path, e.text);
    }
}

#[test]
fn every_entity_view_fits_every_window() {
    let views: [(&str, Option<Open>); 8] = [
        ("gm_kc_buf", None),
        ("gm_nyy_bos", None),
        ("gm_tor_mtl", None),
        ("gm_bos_nyk", None),
        ("gm_nyy_bos", Some(Open::Play("mock-3".into()))),
        ("gm_tor_mtl", Some(Open::Play("mock-8".into()))),
        ("gm_kc_buf", Some(Open::Player("pl_mahomes".into()))),
        ("gm_kc_buf", Some(Open::Team("tm_kc".into()))),
    ];
    for size in SIZES {
        let mut rt = demo(size);
        for (game, what) in &views {
            let (game, what) = (game.to_string(), what.clone());
            act(&mut rt, move |s| {
                s.select(Some(game));
                if let Some(w) = what {
                    s.open_entity(w, None);
                }
            });
            let what = format!("{size:?} {:?}", top(&mut rt));
            assert_fits(&rt, size.0, &what);
            act(&mut rt, |s| s.select(None));
        }
    }
}

#[test]
fn a_play_opens_from_the_game_and_focus_follows_there_and_back() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.select(Some("gm_nyy_bos".into())));
    focus(&mut rt, "pane-play-mock-3");
    assert_eq!(focused(&rt).as_deref(), Some("pane-play-mock-3"));
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(top(&mut rt), Some(Open::Play("mock-3".into())));
    assert!(shown(&rt, "strike-zone"), "the pitches on the zone");
    assert_eq!(focused(&rt).as_deref(), Some(BACK_KEY), "focus lands on the new view's Back");
    key(&mut rt, Key::Command('['), cmd());
    assert_eq!(top(&mut rt), None);
    assert_eq!(focused(&rt).as_deref(), Some("pane-play-mock-3"), "and returns to the Play that opened it");
    key(&mut rt, Key::Command(']'), cmd());
    assert_eq!(top(&mut rt), Some(Open::Play("mock-3".into())));
}

#[test]
fn play_to_player_to_team_to_game_then_esc_and_left_step_back() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| {
        s.select(Some("gm_kc_buf".into()));
        s.open_entity(Open::Play("gm_kc_buf~1".into()), None);
    });
    focus(&mut rt, "play-player-pl_mahomes");
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(top(&mut rt), Some(Open::Player("pl_mahomes".into())));
    focus(&mut rt, "player-team");
    key(&mut rt, Key::Text(" ".into()), Mods::default());
    assert_eq!(top(&mut rt), Some(Open::Team("tm_kc".into())));
    // A played Game the server hasn't stored: stored, then opened in the pane.
    let source = read(&mut rt, |s| match s.entity() {
        Some(Entity::Team(t)) => t
            .load
            .ready()
            .and_then(|p| p.games.iter().find(|g| g.game_id.is_none() && g.status == "final").map(|g| g.source_game_id.clone())),
        _ => None,
    })
    .expect("a final to open");
    act(&mut rt, |s| s.show_all_team_games(true));
    focus(&mut rt, &format!("open-{source}"));
    key(&mut rt, Key::Enter, Mods::default());
    assert!(matches!(top(&mut rt), Some(Open::Game(id)) if id == format!("gm_final_{source}")));
    assert!(shown(&rt, "flow-chart"));
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(top(&mut rt), Some(Open::Team("tm_kc".into())));
    assert_eq!(focused(&rt), Some(format!("open-{source}")), "Esc back returns focus to the schedule row");
    rt.update(|_, tx| tx.blur());
    key(&mut rt, Key::Left, Mods::default());
    assert_eq!(top(&mut rt), Some(Open::Player("pl_mahomes".into())));
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(top(&mut rt), None, "the base Game");
    assert!(read(&mut rt, |s| s.detail.is_some()));
    key(&mut rt, Key::Escape, Mods::default());
    assert!(read(&mut rt, |s| s.detail.is_none()), "then Esc closes the pane");
}

#[test]
fn box_score_cells_move_by_arrows_and_return_sorts() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| {
        s.select(Some("gm_kc_buf".into()));
        s.set_box_view(BoxView::Away);
    });
    // Rushing: two players.
    focus(&mut rt, "box-away-1-0-0");
    key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("box-away-1-0-1"));
    key(&mut rt, Key::Right, Mods::default());
    key(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("box-away-1-1-2"));
    key(&mut rt, Key::Down, Mods::default());
    key(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("box-away-1-2-2"), "stops at the last row");
    key(&mut rt, Key::Up, Mods::default());
    key(&mut rt, Key::Up, Mods::default());
    key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("box-away-1-0-1"), "back on the CAR header");
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(read(&mut rt, |s| s.game_ui("gm_kc_buf").box_sort), Some(("away-1".into(), 0, false)));
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(read(&mut rt, |s| s.game_ui("gm_kc_buf").box_sort), Some(("away-1".into(), 0, true)), "again flips");
    assert_eq!(focused(&rt).as_deref(), Some("box-away-1-0-1"), "focus stays on the header as it sorts");
    // A name opens the Player.
    focus(&mut rt, "box-away-1-1-0");
    key(&mut rt, Key::Enter, Mods::default());
    assert!(matches!(top(&mut rt), Some(Open::Player(_))));
}

#[test]
fn box_score_tabs_and_flow_keys_are_commands() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.select(Some("gm_kc_buf".into())));
    assert!(shown(&rt, "team-totals"), "football opens on the team totals");
    rt.click("box.home");
    settle(&mut rt);
    assert!(shown(&rt, "box-table-home-0"));
    rt.click("flow.next");
    settle(&mut rt);
    let first = read(&mut rt, |s| s.game_ui("gm_kc_buf").flow_pick);
    assert_eq!(first.as_deref(), Some("gm_kc_buf~0"));
    rt.click("flow.previous");
    settle(&mut rt);
    assert_ne!(read(&mut rt, |s| s.game_ui("gm_kc_buf").flow_pick), first, "wraps to the last");
    for c in COMMANDS {
        assert!(!c.name.is_empty() && c.id.contains('.'), "{c:?}");
    }
}

#[test]
fn f_follows_the_shown_player() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| {
        s.select(Some("gm_kc_buf".into()));
        s.open_entity(Open::Player("pl_mahomes".into()), None);
    });
    rt.update(|_, tx| tx.blur());
    key(&mut rt, Key::Text("f".into()), Mods::default());
    assert!(read(&mut rt, |s| s.is_following("player", "pl_mahomes")));
    key(&mut rt, Key::Text("F".into()), Mods::default());
    assert!(!read(&mut rt, |s| s.is_following("player", "pl_mahomes")));
}

#[test]
fn earlier_plays_page_in_from_the_button() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| {
        s.select(Some("gm_kc_buf".into()));
        s.open_entity(Open::Player("pl_mahomes".into()), None);
    });
    let count = |rt: &mut Runtime<State>| {
        read(rt, |s| match s.entity() {
            Some(Entity::Player(p)) => p.screen.ready().map_or(0, |x| x.items.len()),
            _ => 0,
        })
    };
    let before = count(&mut rt);
    focus(&mut rt, "player.older-plays");
    assert_eq!(focused(&rt).as_deref(), Some("player.older-plays"));
    key(&mut rt, Key::Enter, Mods::default());
    assert!(count(&mut rt) > before);
    assert!(!shown(&rt, "player.older-plays"), "no more pages");
}

#[test]
fn the_players_detail_rereads_every_30s_while_their_game_is_live() {
    let mut rt = demo((1440.0, 900.0));
    act(&mut rt, |s| s.open_entity(Open::Player("pl_mahomes".into()), None));
    let asked = |rt: &mut Runtime<State>| {
        read(rt, |s| match s.entity() {
            Some(Entity::Player(p)) => p.detail_asked,
            _ => None,
        })
    };
    let first = asked(&mut rt).expect("asked on opening");
    // Not yet due: nothing asked.
    rt.update(|s, tx| {
        s.tick_player_detail(first + std::time::Duration::from_secs(10), tx);
    });
    assert_eq!(asked(&mut rt), Some(first));
    // Due: asked again (the demo answers at once).
    let later = first + std::time::Duration::from_secs(31);
    rt.update(move |s, tx| {
        s.tick_player_detail(later, tx);
    });
    assert!(asked(&mut rt).is_some_and(|t| t > first));
    // A Final isn't re-read.
    rt.update(|s, _| {
        if let Some(Entity::Player(p)) = s.pane.stack.last_mut().map(|e| &mut e.entity)
            && let sportsline::app::Load::Ready(d) = &mut p.detail
            && let Some(g) = d.game.as_mut()
        {
            g.status = "final".into();
        }
    });
    let at = asked(&mut rt);
    rt.update(move |s, tx| {
        s.tick_player_detail(later + std::time::Duration::from_secs(120), tx);
    });
    assert_eq!(asked(&mut rt), at);
}

#[test]
fn entity_controls_have_roles_labels_and_take_focus() {
    let mut rt = demo((1440.0, 900.0));
    for what in [Open::Play("mock-3".into()), Open::Player("pl_devers".into()), Open::Team("tm_bos".into())] {
        act(&mut rt, move |s| {
            s.select(Some("gm_nyy_bos".into()));
            s.open_entity(what, None);
        });
        for e in rt.elements().iter().filter(|e| e.focusable && !e.exiting) {
            assert!(
                !e.role.is_empty() && e.role != "group" && e.label.as_deref().is_some_and(|l| !l.is_empty()),
                "{} ({}) {:?}",
                e.path,
                e.role,
                e.label
            );
        }
        act(&mut rt, |s| s.select(None));
    }
    assert_eq!(read(&mut rt, |s| s.tab), Tab::Timeline);
}

#[test]
fn a_plays_reactions_are_by_it_and_on_screen_and_light_the_viewers_own() {
    use sportsline::api::ItemReactions;
    use sportsline::backend::Response;
    for size in SIZES {
        let mut rt = demo(size);
        act(&mut rt, |s| {
            s.select(Some("gm_nyy_bos".into()));
            s.open_entity(Open::Play("mock-3".into()), None);
        });
        let at = |rt: &Runtime<State>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).map(|e| e.rect);
        let last = at(&rt, "react-mock-3-5").expect("the six Reactions");
        assert!(last[1] + last[3] <= size.1, "without scrolling at {size:?}: {last:?}");
        assert!(last[1] + last[3] <= at(&rt, "play-pitches").expect("the pitches")[1], "above the pitches");
        // Given on another device: the Game, read again, says so.
        act(&mut rt, |s| {
            let mut d = s.detail.as_ref().and_then(|d| d.load.ready()).expect("the Game").clone();
            let it = d.items.iter_mut().find(|i| i.id == "mock-3").expect("the Play");
            it.reactions = Some(ItemReactions { counts: vec![], mine: Some("👏".into()) });
            s.apply(Response::Game("gm_nyy_bos".into(), Ok(d)));
        });
        let edge =
            |rt: &Runtime<State>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).and_then(|e| e.border_color);
        assert_ne!(edge(&rt, "react-mock-3-5"), edge(&rt, "react-mock-3-0"), "theirs is lit");
        assert_eq!(edge(&rt, "react-mock-3-1"), edge(&rt, "react-mock-3-0"), "and only theirs");
    }
}
