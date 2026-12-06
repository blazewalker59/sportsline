//! Logos and headshots in the real views, headless, from a cache of generated images (no
//! network, no third-party artwork): every screen that shows them draws them once they're
//! cached, the same boxes hold the fallbacks when they aren't, and nothing moves between the two.
//! The app's image loader is global, so these tests take turns (`TURN`).

use std::io::Cursor;

use rune::{Env, Runtime};
use sportsline::app::{State, Tab};
use sportsline::config::{Config, Dev};
use sportsline::media::disk::{self, Disk, Meta};
use sportsline::media::{Loader, Mode, Options};
use sportsline::ui::images::{FALLBACK, IMAGE};

static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

fn png(seed: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(96, 96, |x, y| {
        let inside = (x as i32 - 48).pow(2) + (y as i32 - 48).pow(2) < 44 * 44;
        image::Rgba([seed.wrapping_mul(37), 90, 255 - seed, if inside { 255 } else { 0 }])
    });
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn svg() -> Vec<u8> {
    br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64"><circle cx="32" cy="32" r="30" fill="#0a7"/></svg>"##.to_vec()
}

/// A cache holding a generated image for every URL the demo shows.
fn fill(dir: &std::path::Path) {
    let disk = Disk::new(dir, u64::MAX);
    for (i, url) in sportsline::demo::image_urls().into_iter().enumerate() {
        let body = if url.ends_with(".svg") { svg() } else { png(i as u8) };
        disk.put(Meta { url, fetched_at: disk::now(), max_age: 3600, ..Meta::default() }, &body).unwrap();
    }
}

fn install(dir: Option<&std::path::Path>) {
    sportsline::media::install(dir.map(|d| {
        Loader::new(Options {
            mode: Mode::Inline,
            base: String::new(),
            disk: Some(Disk::new(d, u64::MAX)),
            fetch: None,
            notify: Box::new(|| {}),
            memory_cap: 64 * 1024 * 1024,
        })
    }));
}

fn demo(scale: f32, dark: bool) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime((1440.0, 900.0), Env::new(dark, scale));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(config()));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn count(rt: &Runtime<State>, id: &str) -> usize {
    rt.elements().iter().filter(|e| !e.exiting && e.test_id.as_deref() == Some(id)).count()
}

/// Every image or fallback: its place in the tree, and its rect relative to its nearest keyed
/// ancestor (a tile, a row: lists may order differently from run to run).
fn boxes(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let all = rt.elements();
    all.iter()
        .filter(|e| !e.exiting && matches!(e.test_id.as_deref(), Some(IMAGE | FALLBACK)))
        .map(|e| {
            let segs: Vec<&str> = e.path.split('/').collect();
            // The nearest ancestor whose own segment is a key, not a position ("#2").
            let anchor = (1..segs.len()).rev().find(|&n| !segs[n - 1].starts_with('#')).map(|n| segs[..n].join("/"));
            let origin = anchor.and_then(|a| all.iter().find(|x| x.path == a)).map_or([0.0, 0.0], |a| [a.rect[0], a.rect[1]]);
            (e.path.clone(), [e.rect[0] - origin[0], e.rect[1] - origin[1], e.rect[2], e.rect[3]])
        })
        .collect()
}

/// Every screen that shows images, as (name, how to get there).
type Screen = (&'static str, fn(&mut State));

fn screens() -> Vec<Screen> {
    vec![
        ("timeline", |s| s.go(Tab::Timeline)),
        ("game pane", |s| {
            let id = s.tl.ordered_games().first().map(|g| g.id.clone());
            s.select(id);
        }),
        ("player", |s| s.open_entity(sportsline::app::entity::Open::Player("pl_judge".into()), None)),
        ("team", |s| s.open_entity(sportsline::app::entity::Open::Team("tm_kc".into()), None)),
        ("predictions", |s| {
            s.close_pane();
            s.go(Tab::Predictions);
            s.select_prediction("pr_1".into());
        }),
        ("settings", |s| s.open_settings_tab(sportsline::app::extras::SettingsTab::Leagues)),
        ("palette", |s| {
            s.go(Tab::Timeline);
            s.keys.palette = true;
            s.keys.palette_q = rune::TextEdit::new("b");
        }),
    ]
}

#[test]
fn every_screen_draws_cached_images_in_the_boxes_its_fallbacks_hold() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());

    for (name, go) in screens() {
        // Without images: fallbacks only.
        install(None);
        let mut plain = demo(2.0, true);
        act(&mut plain, go);
        let fallback_boxes = boxes(&plain);
        assert_eq!(count(&plain, IMAGE), 0, "{name}: no images without a cache");
        assert!(count(&plain, FALLBACK) > 0, "{name}: draws fallbacks");

        // With the cache: images, in the same places.
        install(Some(dir.path()));
        let mut rt = demo(2.0, true);
        act(&mut rt, go);
        assert!(count(&rt, IMAGE) > 0, "{name}: draws images from the cache");
        let image_boxes = boxes(&rt);
        // Each place that held a fallback holds its image at the same rect (a headshot's Team
        // badge is the only addition).
        let mut same = 0;
        for (path, b) in &fallback_boxes {
            if let Some((_, i)) = image_boxes.iter().find(|(p, _)| p == path) {
                assert!((0..4).all(|j| (i[j] - b[j]).abs() < 0.5), "{name}: {path} moved from {b:?} to {i:?}");
                same += 1;
            }
        }
        assert!(same * 2 >= fallback_boxes.len(), "{name}: only {same} of {} places compared", fallback_boxes.len());
    }
    install(None);
}

#[test]
fn light_mode_and_retina_ask_for_their_own_images() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());
    install(Some(dir.path()));
    let loader = sportsline::media::loader().unwrap();
    let mut rt = demo(2.0, false);
    act(&mut rt, |s| s.go(Tab::Timeline));
    assert!(count(&rt, IMAGE) > 0);
    // Light mode: the light marks; 2×: a Game tile's 16 pt logo at 32 px.
    let kc = sportsline::demo::logo_url(sportsline::api::League::Nfl, "KC").unwrap();
    let light = sportsline::media::source::light_logo(&kc).unwrap();
    let key = sportsline::media::loader::Key { url: light, px: 32 };
    assert!(matches!(loader.status(&key), Some(sportsline::media::loader::Status::Ready(_))), "{key:?}");
    install(None);
}
