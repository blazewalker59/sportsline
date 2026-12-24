//! The iPhone's screens, headless on demo data: every supported width and text size, with nothing
//! past the edge or cut short, and the feed's end clear of the dock.

use rune::{Env, Runtime};
use sportsline::api::GameStake;
use sportsline::app::entity::{BoxView, Entity};
use sportsline::app::{Load, State};
use sportsline::config::{Config, Dev};
use sportsline::phone::nav::{self, Page};

/// The narrowest an iPhone on iOS 17.4 lays out (an SE with Display Zoom), the SE and mini, a 15,
/// a 17 and a Pro Max. With what the top and bottom of the screen take.
const PHONES: [((f32, f32), [f32; 4]); 5] = [
    ((320.0, 568.0), [20.0, 0.0, 0.0, 0.0]),
    ((375.0, 667.0), [20.0, 0.0, 0.0, 0.0]),
    ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]),
    ((402.0, 874.0), [62.0, 0.0, 34.0, 0.0]),
    ((440.0, 956.0), [62.0, 0.0, 34.0, 0.0]),
];
/// The system's text sizes: smallest, standard, large, and an accessibility size (clamped).
const TEXT: [f32; 4] = [0.82, 1.0, 1.24, 2.0];

fn demo(size: (f32, f32), safe: [f32; 4], text: f32, dark: bool) -> Runtime<State> {
    let mut rt = sportsline::phone::build().headless_runtime(size, Env::new(dark, 3.0));
    rt.set_safe_area(safe);
    rt.set_system_text_scale(text);
    rt.frame(0.0);
    rt.update(|s, _| {
        *s = State::demo(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() });
        s.select_scope("all");
        // The most a Game can have riding on it, on the first; one and two on the next.
        let every = [GameStake::Following, GameStake::Prediction, GameStake::Fantasy];
        for (i, g) in s.tl.games.values_mut().enumerate() {
            g.stakes = Some(every[..(3 - i % 3)].to_vec());
        }
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
}

/// Every phone at every text size, a thread to a phone.
fn every(check: impl Fn(&mut Runtime<State>, (f32, f32), &str) + Sync) {
    std::thread::scope(|threads| {
        for (size, safe) in PHONES {
            let check = &check;
            threads.spawn(move || {
                for text in TEXT {
                    let mut rt = demo(size, safe, text, false);
                    check(&mut rt, size, &format!("{} points, text {text}", size.0));
                }
            });
        }
    });
}

#[test]
fn nothing_passes_the_edge() {
    const SIDEWAYS: [&str; 5] = ["league-row", "chips", "ticker", "day-strip", "cards"];
    every(|rt, _, what| {
        // The view's own points: the screen's, over the text size.
        let width = rect(rt, "root").expect("the app")[2];
        let mut tiles = 0;
        for e in rt.elements() {
            if e.exiting || e.rect[2] <= 0.0 || e.path.split('/').any(|p| SIDEWAYS.contains(&p)) {
                continue;
            }
            let right = e.rect[0] + e.rect[2];
            assert!(e.rect[0] >= -0.5 && right <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
            // Inside its tile, with the tile's margin: a Stake's name is whole or isn't there.
            if let Some(tile) = e.path.split('/').find(|p| p.starts_with("tile-"))
                && e.key.as_deref() != Some(tile)
            {
                let t = rect(rt, tile).expect("the tile");
                assert!(right <= t[0] + t[2] - 11.5, "{what}: {:?} ends at {right} in {t:?}", e.text);
                tiles += 1;
            }
        }
        assert!(tiles > 0, "{what}: no tiles");
        let words: Vec<String> = rt.elements().iter().filter(|e| e.path.contains("tile-")).filter_map(|e| e.text.clone()).collect();
        assert!(!words.iter().any(|w| w.contains('…')), "{what}: {words:?}");
    });
}

#[test]
fn the_last_play_clears_the_dock() {
    every(|rt, _, what| {
        rt.update(|_, tx| tx.scroll_to_instant("timeline-scroll", 0.0, 1.0e6));
        settle(rt);
        let dock = rect(rt, "dock").expect("the dock");
        let feed = rect(rt, "timeline-scroll").expect("the feed");
        let plays = rect(rt, "plays").expect("the Plays");
        let end = plays[1] + plays[3];
        assert!(end > feed[1], "{what}: not scrolled to the end");
        assert!(end <= dock[1] - 8.0, "{what}: the last Play ends at {end}, the dock starts at {}", dock[1]);
    });
}

#[test]
fn several_live_games_are_one_bubble_that_lists_them() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    assert!(rect(&rt, "typing-all").is_some());
    rt.update(|s, _| s.phone.live_list = true);
    settle(&mut rt);
    assert!(rect(&rt, "live-list").is_some());
    let rows = rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("typing-") && k != "typing-all")).count();
    assert!(rows > 1, "{rows} rows");
}

// ---------------------------------------------------------------- A Game and a Play

fn open(rt: &mut Runtime<State>, page: Page) {
    rt.update(|s, tx| nav::open(s, page, tx));
    slide(rt);
}

/// Let a push or pop finish.
fn slide(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.frame(0.25);
        rt.update(|s, tx| {
            nav::poll(s, tx);
        });
    }
    settle(rt);
}

/// Nothing on the top screen is past the edge (what scrolls sideways aside), and its Teams'
/// names, scores and words have room.
fn fits(rt: &Runtime<State>, what: &str) {
    const SIDEWAYS: [&str; 2] = ["segments", "figures"];
    let width = rect(rt, "root").expect("the app")[2];
    let mut seen = 0;
    for e in rt.elements() {
        let on_screen = e.path.split('/').any(|p| p == "game" || p == "play");
        if !on_screen || e.exiting || e.rect[2] <= 0.0 || e.path.split('/').any(|p| SIDEWAYS.contains(&p)) {
            continue;
        }
        let right = e.rect[0] + e.rect[2];
        assert!(e.rect[0] >= -0.5 && right <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        seen += 1;
    }
    assert!(seen > 10, "{what}: {seen} elements");
}

fn long_names(s: &mut State) {
    fn t(t: &mut sportsline::api::TeamRef) {
        t.name = Some("Minnesota Golden Timberwolves of Saint Paul".into());
    }
    for g in s.tl.games.values_mut() {
        t(&mut g.away_team);
        t(&mut g.home_team);
        (g.score.away, g.score.home) = (128.0, 131.0);
    }
}

#[test]
fn games_and_plays_fit_every_phone() {
    every(|rt, size, what| {
        // The wider phones have room to spare: their smallest and largest text will do.
        if size.0 > 393.0 && (what.ends_with("text 1") || what.ends_with("text 1.24")) {
            return;
        }
        let games: Vec<String> = rt.state.tl.games.keys().cloned().collect();
        let mut leagues = std::collections::HashMap::new();
        for it in rt.state.tl.items.values() {
            leagues.entry(format!("{:?} {:?}", it.league, it.play_type)).or_insert_with(|| it.id.clone());
        }
        rt.update(|s, _| long_names(s));
        for id in games {
            open(rt, Page::Game(id.clone()));
            fits(rt, &format!("{what}, {id}"));
            rt.update(|s, _| s.phone.games.entry(id.clone()).or_default().box_score = true);
            for v in [BoxView::Teams, BoxView::Away, BoxView::Home] {
                rt.update(|s, _| s.game_ui_mut(&id).box_view = Some(v));
                settle(rt);
                fits(rt, &format!("{what}, {id} box {v:?}"));
            }
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
        for (kind, id) in leagues {
            open(rt, Page::Play(id));
            fits(rt, &format!("{what}, {kind}"));
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
    });
}

const PHONE: ((f32, f32), [f32; 4]) = ((402.0, 874.0), [62.0, 0.0, 34.0, 0.0]);

#[test]
fn screens_push_and_come_back() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
    let play = rt.state.tl.items.values().find(|i| i.game_id == "gm_nyy_bos").expect("a Play").id.clone();
    let game = Page::Game("gm_nyy_bos".into());
    open(&mut rt, game.clone());
    assert!(rect(&rt, "scoreboard").is_some() && rect(&rt, "game-plays").is_some());
    open(&mut rt, Page::Play(play.clone()));
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (3, 2));
    // Its Game is the screen below: going to it is going back.
    open(&mut rt, game.clone());
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (2, 1));
    assert_eq!(*rt.state.phone.nav.top(), game);
    // From the Timeline a Play's Game is pushed.
    rt.update(|s, tx| {
        nav::home(s, tx);
    });
    slide(&mut rt);
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (1, 0));
    open(&mut rt, Page::Play(play));
    open(&mut rt, game);
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (3, 2));
    // A new day empties the shared history: the screens read theirs again.
    rt.update(|s, _| s.pane.reset());
    slide(&mut rt);
    assert_eq!(rt.state.pane.stack.len(), 2);
    assert!(rect(&rt, "scoreboard").is_some());
}

#[test]
fn a_screen_that_failed_says_so_and_asks_again() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    rt.update(|s, _| match &mut s.pane.stack[0].entity {
        Entity::Game { load, .. } => *load = Load::Failed("No connection.".into()),
        _ => unreachable!(),
    });
    settle(&mut rt);
    // What the Timeline knows of it still shows.
    assert!(rect(&rt, "scoreboard").is_some() && rect(&rt, "problem").is_some() && rect(&rt, "retry").is_some());
    assert!(rect(&rt, "retry").expect("the key")[3] >= 44.0);
    rt.update(|s, _| assert!(nav::retry_failed(s)));
    settle(&mut rt);
    assert!(rect(&rt, "problem").is_none() && rect(&rt, "game-plays").is_some());
}

#[test]
fn a_game_that_hasnt_started_says_when() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    for status in ["scheduled", "postponed"] {
        rt.update(|s, _| {
            s.tl.games.get_mut("gm_nyy_bos").expect("the Game").status = status.into();
            if let Entity::Game { load: Load::Ready(d), .. } = &mut s.pane.stack[0].entity {
                d.game.status = status.into();
                d.items.clear();
                d.box_score = None;
            }
        });
        settle(&mut rt);
        assert!(rect(&rt, "not-started").is_some() && rect(&rt, "game-tabs").is_none() && rect(&rt, "score-away").is_none(), "{status}");
    }
}

#[test]
fn a_launch_without_a_connection_says_so_and_tries_again() {
    let mut rt = sportsline::phone::build().headless_runtime(PHONE.0, Env::new(false, 3.0));
    rt.frame(0.0);
    rt.update(|s, _| {
        *s = State::new(Config { base: "http://127.0.0.1:9".into(), token: None, dev: Dev::default() });
        s.auth = sportsline::app::Auth::SignedIn { from_env: true };
        s.apply(sportsline::backend::Response::Booted(Err(sportsline::api::Error::Transport("offline".into()))));
    });
    settle(&mut rt);
    assert!(rt.state.error.is_some() && rt.state.query.is_none());
    assert!(rect(&rt, "error").is_some() && rect(&rt, "error-retry").is_some());
    assert!(rect(&rt, "account").is_some(), "signing out is still at hand");
    // Before it has failed, the page waits.
    rt.update(|s, _| s.error = None);
    settle(&mut rt);
    assert!(rect(&rt, "waiting").is_some() && rect(&rt, "error").is_none());
}

#[test]
fn what_an_action_says_sits_over_the_dock() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    rt.update(|s, _| {
        s.notice = Some(sportsline::app::act::Notice { text: "Too many requests just now. Try again in a minute.".into(), scope: None })
    });
    settle(&mut rt);
    let (n, dock) = (rect(&rt, "notice").expect("the notice"), rect(&rt, "dock").expect("the dock"));
    assert!(n[1] + n[3] <= dock[1] - 8.0 && n[3] >= 44.0);
}

/// `GAME=file.json cargo test --release --features phone --test all frame_cost -- --ignored --nocapture`:
/// a Game's whole answer from the server, drawn with its first Plays and with all of them.
#[test]
#[ignore = "a measurement, on a recorded Game"]
fn frame_cost() {
    let read = std::fs::read(std::env::var("GAME").expect("GAME")).expect("the file");
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    rt.update(|s, _| {
        let d: sportsline::api::GameDetail = serde_json::from_slice(&read).expect("a Game");
        s.tl.games.insert("gm_nyy_bos".into(), d.game.clone());
        let Entity::Game { load, .. } = &mut s.pane.stack[0].entity else { unreachable!() };
        *load = Load::Ready(Box::new(d));
    });
    settle(&mut rt);
    for plays in [80, 240, 1000] {
        rt.update(|s, _| s.phone.games.entry("gm_nyy_bos".into()).or_default().plays = plays);
        settle(&mut rt);
        let mut times = vec![];
        for i in 0..60 {
            let at = std::time::Instant::now();
            rt.update(|s, _| s.frames += 1);
            rt.frame(i as f64 / 60.0);
            times.push(at.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!("{plays} plays: a rebuilt frame {:.2} ms median, {:.2} ms worst", times[30], times[59]);
    }
}
