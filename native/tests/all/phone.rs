//! The iPhone's screens, headless on demo data: every supported width and text size, with nothing
//! past the edge or cut short, and the feed's end clear of the dock.

use rune::{Env, Runtime};
use sportsline::api::GameStake;
use sportsline::app::State;
use sportsline::config::{Config, Dev};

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

fn every(check: impl Fn(&mut Runtime<State>, (f32, f32), &str)) {
    for (size, safe) in PHONES {
        for text in TEXT {
            let mut rt = demo(size, safe, text, false);
            check(&mut rt, size, &format!("{} points, text {text}", size.0));
        }
    }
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
