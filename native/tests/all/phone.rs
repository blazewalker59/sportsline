//! The iPhone's screens, headless on demo data: every supported width and text size, with nothing
//! past the edge or cut short, and the feed's end clear of the dock.

#[path = "phone_accounts.rs"]
mod accounts;
#[path = "phone_alerts.rs"]
mod alerts;
#[path = "phone_ask.rs"]
mod ask;
#[path = "phone_big_night.rs"]
mod big_night;
#[path = "phone_card.rs"]
mod card;
#[cfg(feature = "cash-out")]
#[path = "phone_cash_out.rs"]
mod cash_out;
#[path = "phone_door.rs"]
mod door;
#[path = "phone_fantasy.rs"]
mod fantasy;
#[path = "phone_following.rs"]
mod follows;
#[cfg(feature = "lineup")]
#[path = "phone_lineup.rs"]
mod lineup;
#[path = "phone_moves.rs"]
mod moves;
#[path = "phone_outlook.rs"]
mod outlook;
#[path = "phone_standings.rs"]
mod standings;

use rune::{Env, Runtime};
use sportsline::api::GameStake;
use sportsline::api::detail::PlayDetail;
use sportsline::api::plays::PlayView;
use sportsline::api::record::RangeKey;
use sportsline::app::entity::{BoxView, Entity, Open, TeamTab};
use sportsline::app::extras::Breakdown;
use sportsline::app::{Load, State};
use sportsline::backend::Response;
use sportsline::config::{Config, Dev};
use sportsline::phone::nav::{self, Page};
use sportsline::phone::outlook::Tab;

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

/// Where a key is; on the top screen, when one under it has it too.
fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().rfind(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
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
            // Its line runs to its edges.
            if let Some(tile) = e.path.split('/').find(|p| p.starts_with("tile-"))
                && e.key.as_deref() != Some(tile)
                && e.key.as_deref() != Some("the-line")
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

/// A score rolls its own Game's figure, holds its orange for a moment, and then nothing asks for another frame.
#[test]
fn a_score_moves_and_then_everything_rests() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    let shown = |rt: &Runtime<State>, key: &str| -> String {
        rt.elements().iter().filter(|e| !e.exiting && e.path.contains(key)).filter_map(|e| e.text.clone()).collect()
    };
    open(&mut rt, Page::Game("gm_bos_nyk".into()));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(shown(&rt, "score-away"), "101");
    rt.update(|s, _| {
        let mut g = s.tl.games["gm_bos_nyk"].clone();
        g.score.away = 104.0;
        s.apply_events(vec![sportsline::api::TimelineEvent::Game { game: Box::new(g) }]);
    });
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(shown(&rt, "score-away"), "104");
    // Home again: eight live Games, and none of them needs a frame.
    rt.update(nav::back);
    slide(&mut rt);
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    let n = drawings(&mut rt, 60);
    assert!(!rt.animating() && n == 0, "at rest with eight live Games: {n} drawings in 60 frames");
}

/// How many of the lines' drawings the next `n` frames take.
fn drawings(rt: &mut Runtime<State>, n: usize) -> u64 {
    let was = sportsline::phone::line::stage::drawn();
    for _ in 0..n {
        rt.frame(1.0 / 60.0);
    }
    sportsline::phone::line::stage::drawn() - was
}

/// The keys under the line take it to each key play, the score with it, and past the last one is now.
#[test]
fn key_plays_step_along_the_line() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    let shown = |rt: &Runtime<State>, key: &str| -> String {
        rt.elements().iter().filter(|e| !e.exiting && e.path.contains(key)).filter_map(|e| e.text.clone()).collect()
    };
    let wait = |rt: &mut Runtime<State>| {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    };
    open(&mut rt, Page::Game("gm_kc_buf".into()));
    wait(&mut rt);
    let now = (shown(&rt, "score-away"), shown(&rt, "score-home"));
    let latest = shown(&rt, "key-play");
    assert!(latest.contains("7/7") && now == ("17".into(), "20".into()), "{latest} {now:?}");
    for (key, play, score) in [("flow-back", "7/7", ("17", "20")), ("flow-back", "6/7", ("17", "17")), ("flow-back", "5/7", ("10", "17"))] {
        rt.click(key);
        wait(&mut rt);
        assert!(shown(&rt, "key-play").contains(play), "{key}: {}", shown(&rt, "key-play"));
        assert_eq!((shown(&rt, "score-away").as_str(), shown(&rt, "score-home").as_str()), score, "{play}");
    }
    assert!(rect(&rt, "live-dot").is_none(), "it isn't now");
    for _ in 0..3 {
        rt.click("flow-on");
        wait(&mut rt);
    }
    assert_eq!((shown(&rt, "score-away"), shown(&rt, "score-home")), now);
    assert!(rect(&rt, "live-dot").is_some());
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
    const SIDEWAYS: [&str; 10] = [
        "segments",
        "figures",
        "cards",
        "positions",
        "league-tabs",
        "box-stats-view",
        "day-pills",
        "roster-days",
        "conference-row",
        "stakes",
    ];
    let width = rect(rt, "root").expect("the app")[2];
    let mut seen = 0;
    for e in rt.elements() {
        let on_screen = e.path.split('/').any(|p| {
            [
                "game",
                "play",
                "player",
                "team",
                "predictions",
                "prediction",
                "portfolio-sheet",
                "day-sheet",
                "fantasy",
                "league",
                "matchup",
                "who-has-sheet",
                "following",
                "settings",
                "picker",
                "standings",
                "outlook",
                "conflict-sheet",
            ]
            .contains(&p)
        });
        // A bar's fill is moved along behind its edge.
        let hidden = e.key.as_deref() == Some("fill") || e.path.contains("/fill/");
        if !on_screen || hidden || e.exiting || e.rect[2] <= 0.0 || e.path.split('/').any(|p| SIDEWAYS.contains(&p)) {
            continue;
        }
        let right = e.rect[0] + e.rect[2];
        assert!(e.rect[0] >= -0.5 && right <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        seen += 1;
    }
    assert!(seen > 10, "{what}: {seen} elements");
}

const LONG: &str = "Minnesota Golden Timberwolves of Saint Paul";

fn long_names(s: &mut State) {
    fn t(t: &mut sportsline::api::TeamRef) {
        t.name = Some(LONG.into());
    }
    for g in s.tl.games.values_mut() {
        t(&mut g.away_team);
        t(&mut g.home_team);
        (g.score.away, g.score.home) = (128.0, 131.0);
    }
}

/// A Play's page says what a Revision changed, and has a key to react.
#[test]
fn a_plays_page_names_its_revision_and_takes_a_reaction() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    let id = "mock-3".to_string();
    rt.update(|s, _| s.tl.items.get_mut(&id).expect("it").revised_facts = vec!["result".into(), "players".into(), "later".into()]);
    open(&mut rt, Page::Play(id.clone()));
    assert!(said(&rt).to_uppercase().contains("REVISED RESULT, PLAYER"), "{}", said(&rt));
    tap(&mut rt, "play-react");
    let (key, bar) = (rect(&rt, "play-react").expect("the key"), rect(&rt, "react-bar").expect("the bar"));
    assert!(bar[1] >= key[1] + key[3] || bar[1] + bar[3] <= key[1], "the bar covers its key");
    tap(&mut rt, "react-0");
    assert!(rect(&rt, "react-bar").is_none());
    assert!(rt.state.my_reaction(&id).is_some());
    // Again takes it back.
    tap(&mut rt, "play-react");
    tap(&mut rt, "react-0");
    assert!(rt.state.my_reaction(&id).is_none());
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
            rt.update(|s, _| s.phone.games.entry(id.clone()).or_default().tab = Some(Tab::Box));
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
            rt.update(|s, _| {
                for it in s.tl.items.values_mut().filter(|it| it.id == id) {
                    it.revised_facts = ["score", "result", "yards", "players", "later"].map(Into::into).into();
                }
            });
            open(rt, Page::Play(id));
            fits(rt, &format!("{what}, {kind}"));
            tap(rt, "play-react");
            let bar = rect(rt, "react-bar").expect("the bar");
            let app = rect(rt, "root").expect("the app");
            assert!(bar[0] >= 0.0 && bar[1] >= 0.0 && bar[0] + bar[2] <= app[2] && bar[1] + bar[3] <= app[3], "{what}, {kind}: {bar:?}");
            rt.update(|s, _| s.phone.reacting = None);
            settle(rt);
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
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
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
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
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

/// The open Game, stopped: rain, or called off before it began.
fn stop(rt: &mut Runtime<State>, id: &str, status: &str) {
    rt.update(|s, _| {
        let g = s.tl.games.get_mut(id).expect("the Game");
        g.status = status.into();
        let Some(Entity::Game { load: Load::Ready(d), .. }) = s.pane.stack.last_mut().map(|e| &mut e.entity) else { panic!("the Game") };
        d.game.status = status.into();
        let mut why = d.items.last().expect("a Play").clone();
        (why.id, why.kind, why.side, why.significance) = (format!("{id}~why"), sportsline::api::ItemKind::Milestone, None, None);
        (why.headline, why.summary, why.detail) = (None, None, None);
        why.sequence += 1.0;
        why.description = if status == "delayed" { "Delayed: Rain: NYY 4, BOS 5" } else { "NYY @ BOS postponed" }.into();
        if status == "postponed" {
            d.items.clear();
            d.box_score = None;
        }
        d.items.push(why);
    });
    settle(rt);
}

#[test]
fn delayed_and_postponed_games_fit_every_phone() {
    let words = |rt: &Runtime<State>| -> Vec<String> { rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect() };
    every(|rt, _, what| {
        for (id, status) in [("gm_nyy_bos", "delayed"), ("gm_kc_buf", "postponed")] {
            open(rt, Page::Game(id.into()));
            stop(rt, id, status);
            let what = format!("{what}, {status}");
            fits(rt, &what);
            let said = words(rt);
            let has = |w: &str| said.iter().any(|t| t.contains(w));
            if status == "delayed" {
                // Still on: its score, Plays and box score, and why it stopped, with nobody typing.
                assert!(has("DELAYED") && has("Delayed: Rain"), "{what}: {said:?}");
                assert!(rect(rt, "score-home").is_some() && rect(rt, "game-tabs").is_some() && rect(rt, "situation").is_none(), "{what}");
                assert!(rect(rt, &format!("typing-{id}")).is_none(), "{what}: a Play in progress");
                rt.update(|s, _| s.phone.games.entry(id.into()).or_default().tab = Some(Tab::Box));
                settle(rt);
                fits(rt, &format!("{what} box"));
            } else {
                assert!(has("PPD") && has("This game was postponed.") && has("NYY @ BOS postponed"), "{what}: {said:?}");
                assert!(rect(rt, "score-home").is_none() && rect(rt, "game-tabs").is_none(), "{what}");
            }
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
        // On the board: a delayed Game with the live ones, a postponed one without a score.
        fits_home(rt, what);
    });
}

fn fits_home(rt: &Runtime<State>, what: &str) {
    let delayed = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tile-gm_nyy_bos"));
    assert!(delayed.is_some_and(|e| e.label.as_deref().is_some_and(|l| l.contains("DELAYED"))), "{what}: no delayed tile");
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("chip-gm_kc_buf"));
    assert!(chip.is_some_and(|e| e.label.as_deref() == Some("KC @ BUF, PPD")), "{what}: no postponed chip");
}

/// Real pitches (MLB's feed of a Final, as the API answers it): the ones the strike zone's range
/// leaves out, in the dirt or behind the batter, stay on its card.
#[test]
fn recorded_pitches_stay_on_the_strike_zone() {
    let plays: Vec<PlayView> = serde_json::from_str(include_str!("../fixtures/mlb-recorded-plays.json")).expect("recorded Plays");
    let all: Vec<usize> = plays
        .iter()
        .map(|p| match sportsline::api::detail::play_detail(&p.item) {
            Some(PlayDetail::Mlb(m)) => m.pitches.iter().filter(|p| p.px.is_some() && p.pz.is_some()).count(),
            _ => panic!("its pitches"),
        })
        .collect();
    assert_eq!(all[0], 10, "the longest at-bat");
    every(|rt, _, what| {
        for (p, n) in plays.iter().zip(&all) {
            open(rt, Page::Play(p.item.id.clone()));
            rt.update(|s, _| {
                let Some(Entity::Play { load, .. }) = s.pane.stack.last_mut().map(|e| &mut e.entity) else { panic!("the Play") };
                *load = Load::Ready(Box::new(p.clone()));
            });
            settle(rt);
            let what = format!("{what}, {}", p.item.id);
            fits(rt, &what);
            let zone = rect(rt, "strike-zone").unwrap_or_else(|| panic!("{what}: no strike zone"));
            for i in 1..=*n {
                let m = rect(rt, &format!("zone-pitch-{i}")).unwrap_or_else(|| panic!("{what}: no pitch {i}"));
                let inside = m[0] >= zone[0] - 0.5
                    && m[1] >= zone[1] - 0.5
                    && m[0] + m[2] <= zone[0] + zone[2] + 0.5
                    && m[1] + m[3] <= zone[1] + zone[3] + 0.5;
                assert!(inside, "{what}: pitch {i} at {m:?}, the zone is {zone:?}");
            }
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
    });
}

// ---------------------------------------------------------------- A Player and a Team

fn top(s: &mut State) -> &mut Entity {
    &mut s.pane.stack.last_mut().expect("a screen").entity
}

#[test]
fn players_and_teams_fit_every_phone() {
    every(|rt, size, what| {
        if size.0 > 393.0 && (what.ends_with("text 1") || what.ends_with("text 1.24")) {
            return;
        }
        let home = |rt: &mut Runtime<State>| {
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        };
        // One in each League, and one a Fantasy team and a Prediction have.
        for id in ["pl_devers", "pl_mahomes", "pl_matthews", "pl_tatum", "pl_kelce"] {
            open(rt, Page::Player(id.into()));
            fits(rt, &format!("{what}, {id}"));
            rt.update(|s, _| {
                let Entity::Player(p) = top(s) else { panic!("the Player") };
                let Load::Ready(screen) = &mut p.screen else { panic!("loaded") };
                screen.player.name = "Bartholomew Featherstonehaugh-Montgomery III".into();
                screen.player.headshot_url = None;
                screen.player.team.as_mut().expect("their Team").name = Some(LONG.into());
            });
            settle(rt);
            fits(rt, &format!("{what}, {id} with long names"));
            home(rt);
        }
        for id in ["tm_bos", "tm_kc", "tm_mtl", "tm_nyk"] {
            open(rt, Page::Team(id.into()));
            rt.update(|s, _| {
                let Entity::Team(t) = top(s) else { panic!("the Team") };
                (t.all_results, t.all_upcoming) = (true, true);
                let Load::Ready(p) = &mut t.load else { panic!("loaded") };
                p.team.name = LONG.into();
                (p.team.rank, p.team.record) = (Some(25), Some("101–61–12".into()));
                for (i, g) in p.games.iter_mut().enumerate() {
                    (g.opponent.rank, g.opponent.abbreviation) = (Some(24), "MINN".into());
                    (g.score.team, g.score.opponent) = (128, 131);
                    match i {
                        0 => g.status = "delayed".into(),
                        1 => (g.status, g.starts_at) = ("postponed".into(), "2099-01-01T18:00:00Z".into()),
                        2 => g.result = Some("OTL".into()),
                        _ => {}
                    }
                }
                p.roster[0].name = "Bartholomew Featherstonehaugh-Montgomery III".into();
            });
            settle(rt);
            fits(rt, &format!("{what}, {id}"));
            // Every score is whole: nothing in a row runs into the next.
            rt.update(|s, _| s.set_team_tab(TeamTab::Roster));
            settle(rt);
            fits(rt, &format!("{what}, {id} roster"));
            home(rt);
        }
    });
}

/// A finger's tap at a key, or at a name in a Play's text (its Player's id).
fn tap(rt: &mut Runtime<State>, key: &str) {
    let all = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key));
    // The last on the screen: a name can be in more than one Play.
    let at = all.map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)).rfind(|at| at.1 > 0.0 && at.1 < PHONE.0.1);
    let (x, y) = at.or_else(|| rt.find(key)).unwrap_or_else(|| panic!("nothing to tap: {key}"));
    rt.touch(1, rune::TouchPhase::Started, x, y, 1.0);
    rt.touch(1, rune::TouchPhase::Ended, x, y, 1.05);
    slide(rt);
}

#[test]
fn names_open_their_players_and_teams() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    let depth = |rt: &Runtime<State>| (rt.state.phone.nav.depth(), rt.state.pane.stack.len());
    // From a Play's text in its Game: the name opens the Player, the rest of the bubble the Play.
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    let play = rt.state.pane.stack[0].entity.open();
    assert_eq!(play, Open::Game("gm_nyy_bos".into()));
    // In the Game's own feed, not the Timeline's under it, and clear of the tab bar.
    rt.update(|_, tx| tx.scroll_into_view_in("game", "play-mock-3"));
    settle(&mut rt);
    let bubble = rect(&rt, "play-mock-9").expect("Judge's strikeout");
    assert!(bubble[1] > 0.0 && bubble[1] + bubble[3] < PHONE.0.1 - 100.0, "on the screen: {bubble:?}");
    let named = rt.find("pl_judge").expect("his name in it");
    assert!(named.1 >= bubble[1] && named.1 <= bubble[1] + bubble[3], "{named:?} in {bubble:?}");
    tap(&mut rt, "pl_judge");
    assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_judge".into()));
    assert!(rect(&rt, "player-head").is_some() && rect(&rt, "player-recent").is_some() && rect(&rt, "player-plays").is_some());
    // Their Team, one of its Games (stored first), and all the way back.
    tap(&mut rt, "player-team");
    assert_eq!(*rt.state.phone.nav.top(), Page::Team("tm_nyy".into()));
    let game = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("open-tm_nyy-") && !k.ends_with("live"))
        .expect("a result to open");
    rt.update(|_, tx| tx.scroll_into_view(game.clone()));
    settle(&mut rt);
    tap(&mut rt, &game);
    assert!(matches!(rt.state.phone.nav.top(), Page::Game(id) if id.starts_with("gm_final_")), "{:?}", rt.state.phone.nav.top());
    assert_eq!(depth(&rt), (5, 4), "the answer opened its screen, and only once");
    for left in (1..5).rev() {
        rt.update(nav::back);
        slide(&mut rt);
        assert_eq!(depth(&rt), (left, left - 1));
    }
    // From the box score, the Play's players, the scoreboard and an avatar.
    rt.update(|s, _| s.phone.games.entry("gm_nyy_bos".into()).or_default().tab = Some(Tab::Box));
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    rt.update(|s, _| s.game_ui_mut("gm_nyy_bos").box_view = Some(BoxView::Away));
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("box-player-1"));
    settle(&mut rt);
    assert!(rect(&rt, "box-player-1").expect("a row")[3] >= 44.0);
    tap(&mut rt, "box-player-1");
    assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_soto".into()));
    rt.update(nav::back);
    slide(&mut rt);
    tap(&mut rt, "team-home");
    assert_eq!(*rt.state.phone.nav.top(), Page::Team("tm_bos".into()));
    open(&mut rt, Page::Play("mock-3".into()));
    rt.update(|_, tx| tx.scroll_into_view("play-player-1"));
    settle(&mut rt);
    // The row above it, clear of the dock.
    tap(&mut rt, "play-player-0");
    assert!(matches!(rt.state.phone.nav.top(), Page::Player(_)), "{:?}", rt.state.phone.nav.top());
}

#[test]
fn follow_presses_in_and_out() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    open(&mut rt, Page::Player("pl_judge".into()));
    let was = rt.state.is_following("player", "pl_judge");
    assert!(rect(&rt, "follow").expect("Follow")[3] >= 44.0);
    tap(&mut rt, "follow");
    assert_eq!(rt.state.is_following("player", "pl_judge"), !was);
    tap(&mut rt, "follow");
    assert_eq!(rt.state.is_following("player", "pl_judge"), was);
}

#[test]
fn a_player_or_team_that_cant_be_read_says_so() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    let failed = || "No connection.".to_string();
    // Their season failing leaves who they are and their Plays.
    open(&mut rt, Page::Player("pl_judge".into()));
    rt.update(|s, _| {
        let Entity::Player(p) = top(s) else { panic!("the Player") };
        p.detail = Load::Failed(failed());
    });
    settle(&mut rt);
    assert!(rect(&rt, "problem").is_some() && rect(&rt, "player-head").is_some() && rect(&rt, "player-plays").is_some());
    tap(&mut rt, "retry");
    assert!(rect(&rt, "problem").is_none() && rect(&rt, "player-recent").is_some());
    // Nothing from their Source, and no Plays.
    rt.update(|s, _| {
        let Entity::Player(p) = top(s) else { panic!("the Player") };
        p.detail = Load::Ready(serde_json::from_str(r#"{"overview":null,"game":null,"line":[]}"#).expect("an empty detail"));
        let Load::Ready(screen) = &mut p.screen else { panic!("loaded") };
        screen.items.clear();
    });
    settle(&mut rt);
    assert!(rect(&rt, "no-season").is_some() && rect(&rt, "no-plays").is_some());
    rt.update(|s, _| {
        let Entity::Player(p) = top(s) else { panic!("the Player") };
        (p.screen, p.detail) = (Load::Failed(failed()), Load::Loading);
    });
    settle(&mut rt);
    assert!(rect(&rt, "problem").is_some() && rect(&rt, "player-head").is_none());
    rt.update(|s, tx| {
        nav::home(s, tx);
    });
    slide(&mut rt);
    // A Team: loading, failed, gone, and its Source without a schedule.
    open(&mut rt, Page::Team("tm_nyy".into()));
    for (load, key) in
        [(Load::Loading, "waiting"), (Load::Failed(failed()), "retry"), (Load::Failed("That's no longer there.".into()), "problem")]
    {
        rt.update(|s, _| {
            let Entity::Team(t) = top(s) else { panic!("the Team") };
            t.load = load;
        });
        settle(&mut rt);
        assert!(rect(&rt, key).is_some(), "{key}");
    }
    assert!(rect(&rt, "retry").is_none(), "nothing to try again");
    rt.update(|s, _| assert!(nav::retry_failed(s)));
    rt.update(|s, _| {
        let Entity::Team(t) = top(s) else { panic!("the Team") };
        let Load::Ready(p) = &mut t.load else { panic!("loaded") };
        p.games.clear();
        p.schedule_error = true;
    });
    settle(&mut rt);
    assert!(rect(&rt, "schedule-error").is_some() && rect(&rt, "team-head").is_some());
    tap(&mut rt, "schedule-retry");
    assert!(rect(&rt, "schedule-error").is_none() && rect(&rt, "team-results").is_some());
}

/// A Game that hasn't started shows what's known of it, on every phone; from a server with no
/// preview, when it starts.
#[test]
fn a_game_to_come_has_a_preview() {
    every(|rt, _, what| {
        open(rt, Page::Game("gm_next_bos_nyk".into()));
        for part in [
            "preview-when",
            "kalshi-lines",
            "kalshi-table",
            "game-kalshi",
            "preview-chance",
            "preview-form",
            "preview-leaders",
            "preview-injuries",
        ] {
            assert!(rect(rt, part).is_some(), "{what}: no {part}");
        }
        assert!(rect(rt, "not-started").is_none(), "{what}");
        assert!(!said(rt).contains("OVER/UNDER"), "{what}: Kalshi's prices take the line's place");
        fits(rt, &format!("{what}, a preview"));
        // The one after it on the screen too, so the tab bar isn't over the one tapped.
        rt.update(|_, tx| tx.scroll_into_view("leader-home-1".to_string()));
        settle(rt);
        let at = rect(rt, "leader-home-0");
        tap(rt, "leader-home-0");
        let top = rt.state.phone.nav.top();
        assert!(matches!(top, Page::Player(id) if id == "pl_brunson"), "{what}: {top:?}, tapped {at:?}");
    });
}

/// Every Play revised: no words for it, a mark by the ones that count alone, on the page at every
/// size, and nothing moves for it.
#[test]
fn a_revision_is_a_mark_and_not_a_word() {
    every(|rt, _, what| {
        // Every Play, whoever another test has the demo following (with nobody, it opens on the highlights).
        tap_state(rt, |s| s.view.highlights = false);
        let width = rect(rt, "root").expect("the app")[2];
        let last = |rt: &Runtime<State>| rect(rt, "plays").map(|r| r[3]);
        let before = last(rt);
        tap_state(rt, |s| {
            for i in s.tl.items.values_mut() {
                i.revised_at = Some("2026-12-24T20:00:00Z".into());
            }
        });
        assert_eq!(last(rt), before, "{what}: it takes no room");
        let marks: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("revised")).collect();
        let count = |f: fn(&sportsline::api::TimelineItem) -> bool| rt.state.tl.items.values().filter(|i| f(i)).count();
        assert!(!marks.is_empty() && marks.len() < count(|i| i.revised_at.is_some()), "{what}: {}", marks.len());
        for m in &marks {
            assert!(m.rect[0] > 0.0 && m.rect[0] + m.rect[2] < width, "{what}: {:?}", m.rect);
        }
        assert!(!said(rt).to_lowercase().contains("updated"), "{what}");
    });
}

// ---------------------------------------------------------------- Predictions

fn preds(s: &mut State) -> &mut sportsline::api::accounts::Predictions {
    let Load::Ready((p, _)) = &mut s.preds else { panic!("Predictions") };
    p
}

fn go(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    settle(rt);
    tap(rt, key);
}

/// Everything said on the screen, and what VoiceOver hears.
fn said(rt: &Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n").replace('\u{a0}', " ")
}

#[test]
fn predictions_fit_every_phone() {
    every(|rt, size, what| {
        if size.0 > 393.0 && (what.ends_with("text 1") || what.ends_with("text 1.24")) {
            return;
        }
        let long = |s: &mut State| {
            for p in &mut preds(s).predictions {
                p.title = format!("{LONG} beat the {LONG}: over 224.5 points");
                (p.cost, p.contracts) = (12489.25, 25000.0);
                p.value = p.value.map(|_| 11240.75);
                p.pnl = p.pnl.map(|_| -12489.25);
                for l in &mut p.legs {
                    l.title = format!("{LONG} wins");
                }
            }
        };
        for names in ["", ", long names"] {
            if !names.is_empty() {
                rt.update(|s, _| long(s));
            }
            rt.update(|s, _| s.select_scope("predictions"));
            slide(rt);
            assert!(rect(rt, "board").is_some(), "{what}{names}");
            rt.update(|s, _| s.phone.predictions.portfolio = true);
            settle(rt);
            fits(rt, &format!("{what}{names}, the portfolio"));
            open(rt, Page::Predictions);
            for custom in [false, true] {
                rt.update(|s, _| {
                    s.set_range(if custom { RangeKey::Custom } else { RangeKey::All });
                    let ids: Vec<String> =
                        s.more.slate.ready().and_then(Option::as_ref).expect("a slate").picks.iter().map(|p| p.id.clone()).collect();
                    for id in ids {
                        s.toggle_pick(&id);
                    }
                });
                slide(rt);
                for part in [
                    "portfolio",
                    "open-predictions",
                    "sharp",
                    "picks-record",
                    "record",
                    "breakdowns",
                    "kalshi",
                    "change-display",
                    "settled",
                ] {
                    assert!(rect(rt, part).is_some(), "{what}{names}: no {part}");
                }
                fits(rt, &format!("{what}{names}, custom {custom}"));
            }
            for b in [Breakdown::Market, Breakdown::Size, Breakdown::Legs] {
                rt.update(|s, _| s.more.breakdown = b);
                settle(rt);
                fits(rt, &format!("{what}{names}, {b:?}"));
            }
            tap_state(rt, |s| s.phone.predictions.picking = Some((true, s.more.custom.0)));
            fits(rt, &format!("{what}{names}, a day"));
            tap_state(rt, |s| s.phone.predictions.picking = None);
            for id in ["pr_1", "pr_2", "pr_3", "pr_4", "pr_6"] {
                open(rt, Page::Prediction(id.into()));
                assert!(rect(rt, "prediction-title").is_some(), "{what}: {id}");
                fits(rt, &format!("{what}{names}, {id}"));
                rt.update(nav::back);
                slide(rt);
            }
            rt.update(|s, tx| {
                nav::home(s, tx);
            });
            slide(rt);
        }
    });
}

fn tap_state(rt: &mut Runtime<State>, change: impl FnOnce(&mut State)) {
    rt.update(|s, _| change(s));
    settle(rt);
}

/// A card narrows, then opens; the portfolio, a Leg's Game and Player, and all the way back.
#[test]
fn predictions_open_from_their_cards_and_the_portfolio() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    tap(&mut rt, "tab-predictions");
    assert_eq!(rt.state.scope, "predictions");
    let card = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.contains("pr_1") && k.starts_with("narrow")).expect("a card");
    tap(&mut rt, &card);
    assert!(rt.state.view.narrow.is_some() && rt.state.phone.nav.depth() == 1, "the first tap narrows");
    assert!(rect(&rt, "narrowed").is_some());
    tap(&mut rt, &card);
    assert_eq!(*rt.state.phone.nav.top(), Page::Prediction("pr_1".into()));
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (2, 0), "it isn't one of the shared history's");
    // Its Game, under it, then on; back to it.
    assert!(rect(&rt, "latest-plays").is_some(), "the Game's Plays were read");
    go(&mut rt, "open-game");
    assert_eq!(*rt.state.phone.nav.top(), Page::Game("gm_bos_nyk".into()));
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (3, 1));
    rt.update(nav::back);
    slide(&mut rt);
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (2, 0));
    rt.update(nav::back);
    slide(&mut rt);
    tap(&mut rt, "show-all");
    assert!(rt.state.view.narrow.is_none());
    // From the portfolio to one, and from the prop to its Player.
    tap(&mut rt, "portfolio-open");
    assert!(rect(&rt, "portfolio-pr_2").expect("a row")[3] >= 44.0);
    tap(&mut rt, "portfolio-pr_2");
    assert!(!rt.state.phone.predictions.portfolio);
    go(&mut rt, "leg-player-0");
    assert_eq!(*rt.state.phone.nav.top(), Page::Player("pl_matthews".into()));
    // Home by the dock, whatever is stacked.
    tap(&mut rt, "tab-predictions");
    assert_eq!((rt.state.phone.nav.depth(), rt.state.pane.stack.len()), (1, 0));
    // The account's own way there.
    tap(&mut rt, "account");
    tap(&mut rt, "menu-predictions");
    assert_eq!(*rt.state.phone.nav.top(), Page::Predictions);
    go(&mut rt, "settled-pr_4");
    assert!(rect(&rt, "prediction-result").is_some() && rect(&rt, "prediction-odds").is_none());
}

/// Side by side, open Predictions are one height whatever kind they are, and none is mostly empty.
#[test]
fn prediction_cards_are_one_height() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    tap(&mut rt, "tab-predictions");
    let heights: Vec<f32> =
        rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("odds-line")).map(|e| e.rect[1] + e.rect[3]).collect();
    assert!(heights.len() > 2, "{heights:?}");
    assert!(heights.iter().all(|h| (h - heights[0]).abs() < 2.0), "their lines end level: {heights:?}");
}

/// A Leg that's won while its combo is open is news: a stroke, then rest. The same found on opening isn't.
#[test]
fn a_leg_won_moves_and_then_rests() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    open(&mut rt, Page::Prediction("pr_3".into()));
    let run = drawings;
    run(&mut rt, 120);
    let idle = run(&mut rt, 60);
    rt.update(|s, tx| {
        let Load::Ready((all, _)) = &mut s.preds else { panic!("Predictions") };
        let p = all.predictions.iter_mut().find(|p| p.id == "pr_3").unwrap();
        (p.legs[1].status, p.legs[1].chance) = ("won".into(), None);
        tx.request_poll();
    });
    let moving = run(&mut rt, 60);
    run(&mut rt, 120);
    let after = run(&mut rt, 60);
    assert!(idle < 5 && moving > 30 && after < 5, "at rest {idle}, the stroke {moving}, after {after}, of 60 frames");
}

/// A combo's Legs are under their Game's score, said once, in the order the Games start; one opens at a time.
#[test]
fn a_combos_legs_are_by_game_and_open_one_at_a_time() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| sportsline::phone::legs::scene(s, ""));
    open(&mut rt, Page::Prediction("pr_3".into()));
    let of = |rt: &Runtime<State>, p: &str| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.key)
            .filter_map(|k| Some(k.strip_prefix(p)?.to_string()))
            .collect()
    };
    let games = of(&rt, "leg-game-");
    assert_eq!(games.len(), 4, "each once, but the one whose only Leg is won: {games:?}");
    let starts: Vec<String> = games.iter().map(|g| rt.state.tl.games[g].starts_at.clone()).collect();
    assert!(starts.windows(2).all(|w| w[0] <= w[1]), "{starts:?}");
    let legs: Vec<usize> = of(&rt, "leg-open-").iter().map(|i| i.parse().unwrap()).collect();
    let mut every = legs.clone();
    every.sort_unstable();
    assert_eq!(every, (0..12).collect::<Vec<_>>());
    // Under its own Game's score, and in the combo's order there.
    let Load::Ready((p, _)) = &rt.state.preds else { panic!("Predictions") };
    let game = |i: usize| p.predictions[2].legs[i].game.as_ref().unwrap().id.clone();
    for w in legs.windows(2) {
        assert!(w[0] < w[1] || game(w[0]) != game(w[1]), "{legs:?}");
    }
    let at = |who: &str| p.predictions[2].legs.iter().position(|l| l.title.starts_with(who)).unwrap();
    let (tatum, hurts) = (at("Jayson Tatum"), at("Jalen Hurts"));
    let (first, next) = (format!("leg-more-{tatum}"), format!("leg-more-{}", tatum + 1));
    assert!(rect(&rt, &first).is_none() && rect(&rt, "prediction-games").is_none());
    go(&mut rt, &format!("leg-open-{tatum}"));
    assert!(rect(&rt, &first).is_some());
    let name =
        |rt: &Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap();
    assert_eq!(name(&rt, &format!("leg-open-{tatum}")), "Jayson Tatum: 25+ points, 21 of 25 pts, 4 to go, odds 94%");
    assert_eq!(
        name(&rt, &format!("leg-open-{hurts}")),
        "Not: Jalen Hurts: 275+ passing yards, 241 · under 275 pass yds, 33 to spare, odds 58%"
    );
    go(&mut rt, &format!("leg-open-{}", tatum + 1));
    assert!(rect(&rt, &first).is_none() && rect(&rt, &next).is_some());
    go(&mut rt, &format!("leg-open-{}", tatum + 1));
    assert!(rect(&rt, &next).is_none(), "a second tap shuts it");
    go(&mut rt, "leg-game-gm_bos_nyk");
    assert_eq!(*rt.state.phone.nav.top(), Page::Game("gm_bos_nyk".into()));
}

/// Legs of every kind, whole on every phone at every text size, each as tall as a finger.
#[test]
fn legs_fit_every_phone() {
    every(|rt, _, what| {
        rt.update(|s, _| sportsline::phone::legs::scene(s, ""));
        open(rt, Page::Prediction("pr_3".into()));
        let legs = &sportsline::phone::kalshi::find(&rt.state, "pr_3").unwrap().legs;
        let open_them = ["Jayson Tatum", "Jalen Hurts", "CeeDee Lamb"].map(|n| legs.iter().position(|l| l.title.starts_with(n)).unwrap());
        for i in open_them {
            tap_state(rt, |s| s.phone.predictions.open_leg = Some(("pr_3".into(), i)));
            fits(rt, &format!("{what}, Leg {i} open"));
        }
        let words: Vec<String> = rt.elements().iter().filter(|e| e.path.contains("leg-list")).filter_map(|e| e.text.clone()).collect();
        assert!(!words.iter().any(|w| w.contains('…')), "{what}: {words:?}");
        for i in 0..12 {
            assert!(rect(rt, &format!("leg-open-{i}")).unwrap()[3] > 43.9, "{what}: Leg {i}");
            assert!(rect(rt, &format!("leg-{i}")).is_some());
        }
    });
}

/// Two counts that go up at once fill one after the other, and then all is at rest.
#[test]
fn bars_fill_one_at_a_time_and_rest() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| sportsline::phone::legs::scene(s, "props"));
    open(&mut rt, Page::Prediction("pr_3".into()));
    let fills = |rt: &Runtime<State>| -> Vec<f32> {
        rt.elements().iter().filter(|e| e.path.contains("leg-open-") && e.key.as_deref() == Some("fill")).map(|e| e.rect[0]).collect()
    };
    drawings(&mut rt, 120);
    let was = fills(&rt);
    drawings(&mut rt, 30);
    assert_eq!(fills(&rt), was, "at rest");
    rt.update(|s, tx| {
        let Load::Ready((all, _)) = &mut s.preds else { panic!("Predictions") };
        let p = all.predictions.iter_mut().find(|p| p.id == "pr_3").unwrap();
        p.legs[0].progress.as_mut().unwrap().current = 23.0;
        p.legs[2].progress.as_mut().unwrap().current = 4.0;
        tx.request_poll();
    });
    drawings(&mut rt, 12);
    let soon = fills(&rt);
    println!("{was:?} {soon:?}");
    assert!((soon[0] != was[0]) != (soon[2] != was[2]), "one of them: {was:?} {soon:?}");
    drawings(&mut rt, 120);
    let then = fills(&rt);
    assert!(then[0] > was[0] && then[2] > was[2] && then[1] == was[1], "{was:?} {then:?}");
    drawings(&mut rt, 30);
    assert_eq!(fills(&rt), then, "at rest again");
}

#[test]
fn a_custom_range_is_picked_by_the_day() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    open(&mut rt, Page::Predictions);
    go(&mut rt, "record-range-3");
    assert_eq!(rt.state.more.range, RangeKey::Custom);
    go(&mut rt, "custom-from");
    tap(&mut rt, "month-back");
    let month = rt.state.phone.predictions.picking.expect("still picking").1;
    let day = month.format("pick-%Y-%m-02").to_string();
    assert!(rect(&rt, &day).expect("the 2nd")[3] >= 40.0);
    tap(&mut rt, &day);
    assert!(rt.state.phone.predictions.picking.is_none());
    assert_eq!(rt.state.more.custom.0.format("pick-%Y-%m-%d").to_string(), day);
    // The last day can't be before the first, or after today.
    go(&mut rt, "custom-to");
    let tomorrow = chrono::Local::now().date_naive() + chrono::Duration::days(1);
    let to = rt.state.more.custom.1;
    if let Some(at) = rect(&rt, &tomorrow.format("pick-%Y-%m-%d").to_string()) {
        rt.touch(1, rune::TouchPhase::Started, at[0] + 5.0, at[1] + 5.0, 1.0);
        rt.touch(1, rune::TouchPhase::Ended, at[0] + 5.0, at[1] + 5.0, 1.05);
        slide(&mut rt);
    }
    assert_eq!(rt.state.more.custom.1, to);
}

#[test]
fn predictions_that_cant_be_shown_say_why() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    let failed = || "No connection.".to_string();
    open(&mut rt, Page::Predictions);
    // Reading; failed, and read again by its key.
    tap_state(&mut rt, |s| s.preds = Load::Loading);
    assert!(rect(&rt, "waiting").is_some());
    tap_state(&mut rt, |s| s.preds = Load::Failed(failed()));
    assert!(rect(&rt, "predictions-error").is_some());
    tap(&mut rt, "again");
    assert!(rect(&rt, "predictions-error").is_none() && rect(&rt, "open-predictions").is_some());
    // Kalshi not answering; no range; no slate.
    tap_state(&mut rt, |s| {
        let c = preds(s).connection.as_mut().expect("linked");
        (c.status, c.last_error) = ("error".into(), Some("Kalshi refused the key.".into()));
        s.more.slate = Load::Ready(None);
        if let Some((_, r)) = &mut s.more.record {
            *r = Load::Failed(failed());
        }
    });
    assert!(rect(&rt, "kalshi-error").is_some() && rect(&rt, "no-slate").is_some() && rect(&rt, "record-error").is_some());
    // Nothing open, nothing ever.
    tap_state(&mut rt, |s| preds(s).predictions.clear());
    assert!(rect(&rt, "none-open").is_some() && rect(&rt, "portfolio").is_none() && rect(&rt, "settled").is_none());
    // Not linked, here and under the Scope: a way to the web, and nothing about a Mac.
    tap_state(&mut rt, |s| preds(s).linked = false);
    assert!(rect(&rt, "not-linked").is_some() && !said(&rt).contains("Mac"), "{}", said(&rt));
    rt.update(|s, tx| {
        nav::home(s, tx);
        s.select_scope("predictions");
        s.setup = Some("predictions".into());
    });
    slide(&mut rt);
    assert!(rect(&rt, "scope-setup").is_some() && rect(&rt, "connect-main").expect("the key")[3] >= 44.0);
    // One that's gone, and one whose odds didn't come.
    rt.update(|s, _| s.load_predictions());
    slide(&mut rt);
    open(&mut rt, Page::Prediction("pr_gone".into()));
    assert!(rect(&rt, "problem").is_some());
    rt.update(nav::back);
    slide(&mut rt);
    open(&mut rt, Page::Prediction("pr_1".into()));
    tap_state(&mut rt, |s| {
        s.more.odds.insert("pr_1".into(), Load::Failed(failed()));
    });
    assert!(rect(&rt, "odds-error").is_some() && rect(&rt, "prediction-money").is_some());
}

/// A read that fails under what's shown leaves it, and is said only to who asked.
#[test]
fn a_failed_reread_keeps_what_is_shown() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    open(&mut rt, Page::Predictions);
    let offline = || Response::Predictions(Err(sportsline::api::Error::Transport("offline".into())));
    for asked in [false, true] {
        tap_state(&mut rt, |s| {
            s.more.rereading = Some(asked);
            s.apply(offline());
        });
        assert!(rect(&rt, "open-predictions").is_some());
        assert_eq!(rt.state.notice.is_some(), asked);
        assert!(rt.state.more.rereading.is_none());
    }
}

/// Without the `cash-out` feature no screen offers it. Every build that can be installed has it (ios/build-rust.sh).
#[cfg(not(feature = "cash-out"))]
#[test]
fn nothing_offers_to_cash_out() {
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    let check = |rt: &Runtime<State>, at: &str| {
        for e in rt.elements().iter().filter(|e| !e.exiting) {
            let key = e.key.as_deref().unwrap_or_default();
            assert!(!key.contains("cash-out") && !key.contains("cashout"), "{at}: {}", e.path);
            // The facts say "Cash out now"; nothing to press does.
            let words = e.text.as_deref().unwrap_or_default().to_lowercase();
            assert!(
                !words.starts_with("cash out")
                    || words == "cash out now"
                    || words.starts_with("cash out $")
                    || words.starts_with("cash out is"),
                "{at}: {words}"
            );
        }
        assert!(rt.state.cash.is_none());
    };
    for id in ["pr_1", "pr_2", "pr_3", "pr_4"] {
        open(&mut rt, Page::Prediction(id.into()));
        check(&rt, id);
        rt.update(nav::back);
        slide(&mut rt);
    }
    open(&mut rt, Page::Predictions);
    check(&rt, "Predictions");
    tap_state(&mut rt, |s| s.phone.predictions.portfolio = true);
    check(&rt, "the portfolio");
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
    let mut rt = demo((402.0, 874.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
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

// ---------------------------------------------------------------- Taps

/// What's on screen, as a tap could change it.
fn shows(rt: &Runtime<State>) -> Vec<String> {
    let seen = |e: rune::ElementInfo| format!("{}|{:?}|{:?}|{:?}|{:?}", e.path, e.text, e.label, e.fill, e.rect.map(|v| v.round()));
    rt.elements().into_iter().filter(|e| !e.exiting).map(seen).collect()
}

/// Everything that can be tapped on every screen does something a finger can see, or leaves for a page elsewhere.
#[test]
fn no_tap_leads_nowhere() {
    use sportsline::phone::league::{self, Tab};
    let ids = {
        let rt = demo(PHONE.0, PHONE.1, 1.0, false);
        let s = &rt.state;
        let play = s.tl.items.values().find(|i| i.side.is_some()).expect("a Play");
        (play.game_id.clone(), play.id.clone(), play.home_team.id.clone())
    };
    type Setup = Box<dyn Fn(&mut Runtime<State>) + Send + Sync>;
    let page = |p: Page| -> Setup { Box::new(move |rt| open(rt, p.clone())) };
    let scope = |n: &'static str| -> Setup { Box::new(move |rt| tap_state(rt, |s| s.select_scope(n))) };
    let with = |f: fn(&mut State)| -> Setup { Box::new(move |rt| tap_state(rt, f)) };
    let league = |tab: Tab| -> Setup {
        Box::new(move |rt| {
            open(rt, Page::League("fl_mock_1".into()));
            tap_state(rt, |s| league::change(s, "fl_mock_1", |l| l.tab = tab));
        })
    };
    let screens: Vec<(&str, Setup)> = vec![
        ("All, back after a while", with(|s| s.view.catchup_since = Some("2000-01-01T00:00:00.000Z".into()))),
        (
            "Catch-up",
            with(|s| {
                s.view.catchup_since = Some("2000-01-01T00:00:00.000Z".into());
                s.open_catch_up();
            }),
        ),
        ("Following", scope("following")),
        ("Predictions' Scope", scope("predictions")),
        ("Fantasy's Scope", scope("fantasy")),
        ("a League", with(|s| s.select_scope(&s.scopes.as_ref().expect("read").leagues[0].scope.clone()))),
        ("the days", with(|s| s.view.day_picker = true)),
        ("the account", with(|s| s.phone.account = true)),
        ("what's live", with(|s| s.phone.live_list = true)),
        ("Need", with(outlook::need)),
        ("a conflict", with(outlook::conflict)),
        (
            "a Game's Need",
            Box::new(|rt| {
                tap_state(rt, outlook::need);
                open(rt, Page::Game("gm_phi_dal".into()));
            }),
        ),
        ("a Game", page(Page::Game(ids.0.clone()))),
        (
            "a box score",
            Box::new({
                let game = ids.0.clone();
                move |rt| {
                    open(rt, Page::Game(game.clone()));
                    tap_state(rt, |s| s.phone.games.entry(game.clone()).or_default().tab = Some(sportsline::phone::outlook::Tab::Box));
                }
            }),
        ),
        ("a Play", page(Page::Play(ids.1.clone()))),
        ("a Team", page(Page::Team(ids.2.clone()))),
        (
            "a roster",
            Box::new({
                let team = ids.2.clone();
                move |rt| {
                    open(rt, Page::Team(team.clone()));
                    tap_state(rt, |s| s.set_team_tab(TeamTab::Roster));
                }
            }),
        ),
        ("a Player", page(Page::Player("pl_kelce".into()))),
        ("the Standings", page(Page::Standings(sportsline::api::League::Nba, Some("tm_den".into())))),
        ("a college League's Standings", page(Page::Standings(sportsline::api::League::Cfb, None))),
        ("Predictions", page(Page::Predictions)),
        ("the portfolio", with(|s| s.phone.predictions.portfolio = true)),
        ("the first day", with(|s| s.phone.predictions.picking = Some((true, chrono::Utc::now().date_naive())))),
        ("a single", page(Page::Prediction("pr_1".into()))),
        ("a Combo", page(Page::Prediction("pr_3".into()))),
        ("a win", page(Page::Prediction("pr_4".into()))),
        (
            "a win, to be shared",
            Box::new(|rt: &mut Runtime<State>| {
                open(rt, Page::Prediction("pr_4".into()));
                tap(rt, "share-win");
            }),
        ),
        (
            "Who you follow",
            Box::new(|rt: &mut Runtime<State>| {
                open(rt, Page::Following);
                // The demo's Follows are the whole run's: here, none yet.
                rt.update(|s, _| s.account.follows.clear());
            }),
        ),
        ("Settings", page(Page::Settings)),
        ("Last night", page(Page::LastNight)),
        ("the first-run picker", with(sportsline::phone::following::open_picker)),
        ("Fantasy", page(Page::Fantasy)),
        ("a league's Matchup", league(Tab::Matchup)),
        ("a league", league(Tab::League)),
        ("its Standings", league(Tab::Standings)),
        ("its Players", league(Tab::Players)),
        ("its Activity", league(Tab::Activity)),
        ("its History", league(Tab::History)),
    ];

    let dead = std::sync::Mutex::new(vec![]);
    std::thread::scope(|threads| {
        for (name, set) in &screens {
            let dead = &dead;
            threads.spawn(move || {
                let fresh = || {
                    // Tall enough that nothing is scrolled away or under the dock.
                    let mut rt = demo((PHONE.0.0, 9000.0), PHONE.1, 1.0, false);
                    set(&mut rt);
                    slide(&mut rt);
                    rt
                };
                let rt = fresh();
                let can = |e: &rune::ElementInfo| {
                    !e.exiting
                        && !e.disabled
                        && !e.inert
                        && e.rect[2] > 0.0
                        && e.rect[0] < PHONE.0.0
                        // A grip is for dragging.
                        && !e.key.as_deref().is_some_and(|k| k.starts_with("grip-"))
                        && matches!(e.role, "button" | "link" | "tab" | "radio")
                };
                // Three of each kind: rows of a list all do the same, and one may be the one already chosen.
                let mut kinds: std::collections::BTreeMap<String, Vec<(String, String)>> = Default::default();
                let sheet = rt.elements().iter().any(|e| !e.exiting && e.path.contains("-scrim/"));
                for e in rt.elements().into_iter().filter(|e| can(e)) {
                    let key = e.key.clone().unwrap_or_default();
                    // The sheet over a screen is what's tapped, not what's under it.
                    if key.starts_with("nav-page") || (sheet && !e.path.contains("-scrim")) {
                        continue;
                    }
                    let parts = match key.split(['-', '_']).next() {
                        Some("pl") => 0,
                        // (A column may be scrolled under the keys beside it.)
                        Some("filter" | "sort") => 1,
                        _ if e.role == "tab" => 1,
                        _ => 2,
                    };
                    let stem: Vec<&str> =
                        key.split(['-', ':', '~', '_']).filter(|p| !p.chars().any(|c| c.is_ascii_digit())).take(parts).collect();
                    kinds.entry(format!("{} {}", e.role, stem.join("-"))).or_default().push((e.path.clone(), key));
                }
                println!("{name}: {} kinds of thing to tap", kinds.len());
                for (kind, all) in kinds {
                    let mut tried = vec![];
                    // At either end too: a chart may already be showing what's in the middle.
                    let works = all.iter().take(3).flat_map(|e| [(e, 0.4), (e, 0.05), (e, 0.95)]).any(|((path, key), across)| {
                        let mut rt = fresh();
                        let it = |e: &rune::ElementInfo| if key.is_empty() { e.path == *path } else { e.key.as_ref() == Some(key) };
                        let Some(r) = rt.elements().into_iter().rfind(|e| !e.exiting && it(e)).map(|e| e.rect) else { return false };
                        let (x, y) = (r[0] + r[2] * across, r[1] + r[3] * 0.5);
                        tried.push(format!("{key} at {x},{y}"));
                        let before = shows(&rt);
                        rt.touch(1, rune::TouchPhase::Started, x, y, 1.0);
                        rt.touch(1, rune::TouchPhase::Ended, x, y, 1.05);
                        slide(&mut rt);
                        shows(&rt) != before || !rt.take_url_requests().is_empty()
                    });
                    // One gone the next time was another screen's doing: the demo's Follows are shared by all of them.
                    if !works && !tried.is_empty() {
                        dead.lock().unwrap().push(format!("{name}: {kind}: {tried:?}"));
                    }
                }
            });
        }
    });
    let dead = dead.into_inner().unwrap();
    assert!(dead.is_empty(), "nothing happened:\n{}", dead.join("\n"));
}

/// The card opens a sheet of what was missed; opening any of it, or closing it, puts it away.
#[test]
fn catch_up_opens_what_was_missed() {
    let away = |s: &mut State| s.view.catchup_since = Some("2000-01-01T00:00:00.000Z".into());
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    assert!(rect(&rt, "catchup-card").is_none(), "nothing's been missed");
    tap_state(&mut rt, away);
    let up = |rt: &mut Runtime<State>| {
        rt.update(|_, tx| tx.scroll_to_instant("timeline-scroll", 0.0, 0.0));
        settle(rt);
        let card = rect(rt, "catchup-card").expect("the card")[1];
        rt.update(|_, tx| tx.scroll_to_instant("timeline-scroll", 0.0, card - 300.0));
        settle(rt);
        tap(rt, "catchup-open");
        assert!(rect(rt, "catch-up").is_some(), "its sheet");
    };
    up(&mut rt);
    let c = rt.state.catch_up().expect("a Catch-up");
    let (finals, plays) =
        (c.finals.iter().map(|i| i.id.clone()).collect::<Vec<_>>(), c.key_plays.iter().map(|i| i.id.clone()).collect::<Vec<_>>());
    let line = c.line();
    for key in finals.iter().map(|i| format!("final-{i}")).chain(plays.iter().map(|i| format!("key-play-{i}"))) {
        assert!(rect(&rt, &key).is_some(), "{key}");
    }
    assert!(!plays.is_empty() && said(&rt).contains(&line));
    let first = format!("key-play-{}", plays[0]);
    if finals.is_empty() {
        tap(&mut rt, &first);
    } else {
        go(&mut rt, &first);
    }
    assert_eq!(*rt.state.phone.nav.top(), Page::Play(plays[0].clone()));
    assert!(rect(&rt, "catch-up").is_none() && !rt.state.view.catchup_open);
    rt.update(nav::back);
    slide(&mut rt);
    up(&mut rt);
    // On the page over it.
    rt.touch(1, rune::TouchPhase::Started, 200.0, 70.0, 1.0);
    rt.touch(1, rune::TouchPhase::Ended, 200.0, 70.0, 1.05);
    slide(&mut rt);
    assert!(rect(&rt, "catch-up").is_none());
    let card = rect(&rt, "catchup-dismiss").expect("its x");
    assert!(card[2] >= 43.5 && card[3] >= 43.5, "{card:?}");
    tap(&mut rt, "catchup-dismiss");
    assert!(rect(&rt, "catchup-card").is_none());
}

#[test]
fn catch_up_fits_every_phone() {
    every(|rt, size, what| {
        rt.update(|s, _| {
            for i in s.tl.items.values_mut() {
                i.home_team.name = Some(LONG.into());
            }
            s.view.catchup_since = Some("2000-01-01T00:00:00.000Z".into());
            s.open_catch_up();
        });
        slide(rt);
        let [_, y, w, h] = rect(rt, "catch-up").expect("the sheet");
        let [_, _, width, height] = rect(rt, "root").expect("the app");
        assert!(y >= 20.0 && w <= width + 0.5 && y + h <= height + 0.5, "{what}: {:?}", (y, w, h, size));
        for e in rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("catch-up-scroll")) {
            assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        }
    });
}

/// Last night's card opens its recap; × puts it away for good, and Settings still opens it.
#[test]
fn last_night_is_put_away_and_found_again() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
    let shut = rect(&rt, "night-dismiss").expect("the card, in the morning");
    assert!(shut[2] >= 44.0 && shut[3] >= 44.0, "{shut:?}");
    tap(&mut rt, "night-total");
    assert_eq!(*rt.state.phone.nav.top(), Page::LastNight);
    tap(&mut rt, "night-pr_4");
    assert_eq!(*rt.state.phone.nav.top(), Page::Prediction("pr_4".into()));
    tap(&mut rt, "back");
    tap(&mut rt, "back");
    tap(&mut rt, "night-dismiss");
    assert!(rect(&rt, "night-card").is_none());
    assert_eq!(*rt.state.phone.nav.top(), Page::Home, "putting it away opens nothing");
    // Read again before the server has heard: still away.
    tap_state(&mut rt, State::read_night);
    assert!(rect(&rt, "night-card").is_none());
    open(&mut rt, Page::Settings);
    tap(&mut rt, "settings-night");
    assert_eq!(*rt.state.phone.nav.top(), Page::LastNight);
}

/// A Play that decided one opens it.
#[test]
fn what_decided_last_night_opens_its_play() {
    use sportsline::api::last_night::Moment;
    // Tall enough that it isn't under the dock.
    let mut rt = demo((PHONE.0.0, 2000.0), PHONE.1, 1.0, true);
    let id = rt.state.tl.items.keys().next().expect("a Play").clone();
    let moment = Moment {
        id: id.clone(),
        team: "DEN".into(),
        color: Some("#fec524".into()),
        when: "Q4 3:20".into(),
        headline: "Murray 26′ three. DEN 104–101, and the longest headline there is wraps onto another line".into(),
        line: "Los Angeles Lakers to lose +$13.20".into(),
    };
    tap_state(&mut rt, move |s| {
        if let sportsline::app::Load::Ready(n) = &mut s.more.night {
            n.moments = vec![moment];
        }
    });
    open(&mut rt, Page::LastNight);
    tap(&mut rt, &format!("moment-{id}"));
    assert_eq!(*rt.state.phone.nav.top(), Page::Play(id));
}

/// Its card is only for a night with something in it, on today's Games, until it runs out.
#[test]
fn last_nights_card_knows_when_to_go() {
    use sportsline::app::Load;
    type Change = fn(&mut State);
    let cases: [(&str, Change); 4] = [
        ("a quiet night", |s| {
            if let Load::Ready(n) = &mut s.more.night {
                n.eventful = false;
            }
        }),
        ("the day's first Game", |s| {
            if let Load::Ready(n) = &mut s.more.night {
                n.card_until = "2000-01-01T00:00:00Z".into();
            }
        }),
        ("dismissed on another device", |s| {
            if let Load::Ready(n) = &mut s.more.night {
                n.dismissed = true;
            }
        }),
        ("another Scope", |s| s.select_scope("fantasy")),
    ];
    for (what, change) in cases {
        let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
        assert!(rect(&rt, "night-card").is_some(), "{what}: first it's there");
        tap_state(&mut rt, change);
        assert!(rect(&rt, "night-card").is_none(), "{what}");
    }
}

/// A win has its image to share, first with its amounts. Nothing else has.
#[test]
fn a_win_can_be_shared() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    for id in ["pr_1", "pr_5"] {
        open(&mut rt, Page::Prediction(id.into()));
        slide(&mut rt);
        assert!(rect(&rt, "share-win").is_none(), "{id}");
        rt.update(nav::back);
        slide(&mut rt);
    }
    open(&mut rt, Page::Prediction("pr_4".into()));
    slide(&mut rt);
    tap(&mut rt, "share-win");
    let image = |rt: &Runtime<State>| {
        let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("share-image")).expect("the image");
        (e.label.clone().unwrap_or_default(), e.rect[3] / e.rect[2])
    };
    let (words, shape) = image(&rt);
    assert!(words.contains("+$13.20") && words.contains("$16.80 → $30.00"), "{words}");
    assert!((shape - 1.25).abs() < 0.01);
    tap(&mut rt, "share-amounts");
    let (words, _) = image(&rt);
    assert!(words.contains("1.7×") && !words.contains('$'), "{words}");
    tap(&mut rt, "share-shape-1");
    let (words, shape) = image(&rt);
    assert!(!words.contains('$') && (shape - 1920.0 / 1080.0).abs() < 0.01, "{words}");
    tap(&mut rt, "share-close");
    assert!(rect(&rt, "share-sheet").is_none());
}

/// One cashed out at a profit can be shared though a Leg plays on; one still held, or that made nothing, can't, whatever
/// was read before.
#[test]
fn a_cash_out_can_be_shared() {
    for (how, label, made) in [("", "CASHED OUT", "+$50.70"), ("partly", "PARTLY CASHED OUT", "+$12.60")] {
        let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
        rt.update(|s, _| sportsline::phone::share::scene(s, how));
        open(&mut rt, Page::Prediction("pr_3".into()));
        slide(&mut rt);
        assert!(said(&rt).contains(made), "the same as its page says");
        tap(&mut rt, "share-win");
        let words = |rt: &Runtime<State>| {
            let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("share-image")).expect("the image");
            e.label.unwrap_or_default()
        };
        assert!(words(&rt).contains(made) && words(&rt).contains(label), "{}", words(&rt));
        tap(&mut rt, "share-amounts");
        assert!(words(&rt).contains(label) && !words(&rt).contains('$'), "{}", words(&rt));
        tap(&mut rt, "share-amounts");
        tap(&mut rt, "share-close");
        for (status, pnl) in [("open", Some(50.7)), ("closed", None), ("closed", Some(0.0)), ("closed", Some(-3.0))] {
            tap_state(&mut rt, |s| {
                let p = preds(s).predictions.iter_mut().find(|p| p.id == "pr_3").unwrap();
                (p.status, p.pnl) = (status.into(), pnl);
            });
            assert!(rect(&rt, "share-win").is_none(), "{status} {pnl:?}");
        }
    }
}

/// The first-run picker is over everything: a press on it, even on a key that's off, goes no further.
#[test]
fn nothing_under_the_picker_is_pressed() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, true);
    tap_state(&mut rt, sportsline::phone::following::open_picker);
    slide(&mut rt);
    let [x, y, w, h] = rect(&rt, "tab-predictions").expect("the tabs are under it");
    rt.touch(1, rune::TouchPhase::Started, x + w / 2.0, y + h / 2.0, 9.0);
    rt.touch(1, rune::TouchPhase::Ended, x + w / 2.0, y + h / 2.0, 9.1);
    settle(&mut rt);
    assert_eq!(rt.state.scope, "all");
    assert!(rect(&rt, "picker-next").is_some());
}

#[test]
fn the_share_sheet_fits_every_phone() {
    every(|rt, _, what| {
        open(rt, Page::Prediction("pr_4".into()));
        slide(rt);
        rt.update(|s, _| sportsline::phone::share::open(s, "pr_4"));
        slide(rt);
        let [_, _, width, height] = rect(rt, "root").expect("the app");
        for key in ["share-sheet", "share-close", "share-send"] {
            let [x, y, w, h] = rect(rt, key).unwrap_or_else(|| panic!("{what}: {key}"));
            assert!(x >= -0.5 && x + w <= width + 0.5 && y >= 20.0 && y + h <= height + 0.5, "{what}: {key} {:?}", (x, y, w, h));
        }
    });
}

/// Light, dark, or the phone's own, from the account.
#[test]
fn light_or_dark_can_be_chosen() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let paper = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("root")).expect("the app").fill;
    let light = paper(&rt);
    tap_state(&mut rt, |s| s.phone.account = true);
    tap(&mut rt, "menu-settings");
    assert_eq!(*rt.state.phone.nav.top(), Page::Settings);
    go(&mut rt, "appearance-2");
    assert!(rt.state.dark == Some(true) && paper(&rt) != light);
    go(&mut rt, "appearance-1");
    assert!(rt.state.dark == Some(false) && paper(&rt) == light);
    go(&mut rt, "appearance-0");
    assert_eq!(rt.state.dark, None);
}

/// Old prices say so, a sold Prediction says what it made (or nothing, until that's known), and a
/// Leg settled in between isn't still to play.
#[test]
fn old_prices_sales_and_split_legs_read_true() {
    let mut rt = demo((402.0, 2400.0), [62.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| sportsline::app::mixed(s));
    open(&mut rt, Page::Predictions);
    let list = said(&rt).to_uppercase();
    assert!(list.contains("8M AGO") && !list.contains("CASH OUT $"), "{list}");
    assert!(list.contains("SOLD") && !list.contains("CLOSED") && list.contains("+$3.40"), "{list}");
    open(&mut rt, Page::Prediction("pr_3".into()));
    let one = said(&rt).to_uppercase();
    assert!(one.contains("ODDS 8M AGO") && one.contains("WORTH 8M AGO") && !one.contains("CASH OUT NOW"), "{one}");
    assert!(one.contains("SETTLED IN BETWEEN") && one.contains("73%"), "{one}");
}

/// The names under a combo's parts are whole, each under its own, and in the order of the rows; where one wouldn't fit
/// there are none.
#[test]
fn a_combos_parts_are_named_as_its_rows_are() {
    every(|rt, _, what| {
        for many in ["teams4", "teams5-settled", "teams7", "teams10"] {
            rt.update(|s, tx| {
                nav::home(s, tx);
                sportsline::phone::legs::scene(s, many);
                nav::open(s, Page::Prediction("pr_3".into()), tx);
            });
            slide(rt);
            let all = rt.elements();
            let under: Vec<_> = all.iter().filter(|e| !e.exiting && e.path.contains("leg-names") && e.text.is_some()).collect();
            if under.is_empty() {
                assert_ne!(many, "teams4", "{what}: four have room anywhere");
                continue;
            }
            for two in under.windows(2) {
                let (a, b) = (two[0].rect, two[1].rect);
                assert!(a[0] + a[2] <= b[0] + 0.5, "{what}, {many}: {:?} runs into {:?}", two[0].text, two[1].text);
            }
            let legs = &sportsline::phone::kalshi::find(&rt.state, "pr_3").unwrap().legs;
            let short = |l: &sportsline::api::accounts::Leg| l.game.as_ref().unwrap().home_team.abbreviation.clone();
            assert_eq!(under.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>(), legs.iter().map(short).collect::<Vec<_>>());
            assert!(legs.windows(2).all(|w| w[0].game.as_ref().unwrap().starts_at <= w[1].game.as_ref().unwrap().starts_at));
        }
    });
}

/// A combo's won Leg is only its green bar until it's opened: no score or line of its Game but where another Leg on it
/// needs them, and then once.
#[test]
fn a_won_leg_is_only_its_bar_until_its_opened() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| sportsline::phone::legs::scene(s, "won"));
    open(&mut rt, Page::Prediction("pr_3".into()));
    let games = |rt: &Runtime<State>| -> Vec<String> {
        let all = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key);
        all.filter_map(|k| Some(k.strip_prefix("leg-game-")?.to_string())).collect()
    };
    let spoken = |rt: &Runtime<State>, i: usize| {
        let e = rt.elements().into_iter().find(|e| !e.exiting && e.key == Some(format!("leg-open-{i}"))).unwrap();
        assert!(e.rect[3] > 43.9, "a finger's height");
        e.label.unwrap()
    };
    let more = |rt: &Runtime<State>, i: usize| rect(rt, &format!("leg-more-{i}")).is_some();
    // As it's found: the two won are bars, the two to play are whole.
    assert_eq!(games(&rt), ["gm_tor_mtl", "gm_kc_buf"]);
    assert!(spoken(&rt, 0).ends_with("won") && spoken(&rt, 3).ends_with("won") && !more(&rt, 0));
    // Each opens by itself, beside one of the rest.
    go(&mut rt, "leg-open-0");
    assert_eq!(games(&rt), ["gm_bos_nyk", "gm_tor_mtl", "gm_kc_buf"]);
    go(&mut rt, "leg-open-1");
    tap_state(&mut rt, |s| {
        let Load::Ready((all, _)) = &mut s.preds else { panic!("Predictions") };
        let p = all.predictions.iter_mut().find(|p| p.id == "pr_3").unwrap();
        // Read again with another order, and another of them won, live.
        p.legs[1].status = "won".into();
        p.legs[1].chance = None;
        p.legs.swap(0, 1);
        let at = |l: &mut sportsline::api::accounts::Leg, t: &str| l.game.as_mut().unwrap().starts_at = t.into();
        at(&mut p.legs[0], "2026-12-30T00:00:00Z");
    });
    slide(&mut rt);
    assert_eq!(games(&rt), ["gm_bos_nyk", "gm_kc_buf"], "the opened one still is, and the one just won is a bar");
    assert!(more(&rt, 1) && !more(&rt, 0));
    go(&mut rt, "leg-open-1");
    assert_eq!(games(&rt), ["gm_kc_buf"], "a second tap shuts it");
}

#[test]
fn a_won_leg_leaves_its_game_to_the_others_on_it() {
    let mut rt = demo((390.0, 844.0), [59.0, 0.0, 34.0, 0.0], 1.0, true);
    rt.update(|s, _| sportsline::phone::legs::scene(s, "won-shared"));
    open(&mut rt, Page::Prediction("pr_3".into()));
    let score = |rt: &Runtime<State>| {
        let all: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("leg-game-gm_bos_nyk")).collect();
        (all.len(), all.first().map(|e| e.rect[3]))
    };
    let first = score(&rt);
    assert_eq!(first.0, 1);
    go(&mut rt, "leg-open-0");
    assert_eq!(score(&rt), first, "once, the same, with it open");
    go(&mut rt, "leg-open-0");
    // Its Player's Leg needs the score and not the line.
    tap_state(&mut rt, |s| {
        let Load::Ready((all, _)) = &mut s.preds else { panic!("Predictions") };
        let l = &mut all.predictions.iter_mut().find(|p| p.id == "pr_3").unwrap().legs[1];
        l.player_id = Some("pl_matthews".into());
    });
    slide(&mut rt);
    assert!(score(&rt).0 == 1 && score(&rt).1 < first.1);
    // Every one on it won: no score.
    tap_state(&mut rt, |s| {
        let Load::Ready((all, _)) = &mut s.preds else { panic!("Predictions") };
        all.predictions.iter_mut().find(|p| p.id == "pr_3").unwrap().legs[1].status = "won".into();
    });
    slide(&mut rt);
    assert_eq!(score(&rt).0, 0);
}

#[test]
fn won_legs_fit_every_phone_open_and_shut() {
    every(|rt, _, what| {
        rt.update(|s, _| sportsline::phone::legs::scene(s, "won-shared"));
        open(rt, Page::Prediction("pr_3".into()));
        fits(rt, &format!("{what}, won and shut"));
        // Clear of the tabs: the next but one is in view.
        rt.update(|_, tx| tx.scroll_into_view("leg-open-2".to_string()));
        settle(rt);
        tap(rt, "leg-open-0");
        assert!(rect(rt, "leg-more-0").is_some(), "{what}");
        fits(rt, &format!("{what}, won and open"));
    });
}
