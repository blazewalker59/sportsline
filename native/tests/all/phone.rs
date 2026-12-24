//! The iPhone's screens, headless on demo data: every supported width and text size, with nothing
//! past the edge or cut short, and the feed's end clear of the dock.

use rune::{Env, Runtime};
use sportsline::api::GameStake;
use sportsline::api::detail::PlayDetail;
use sportsline::api::plays::PlayView;
use sportsline::app::entity::{BoxView, Entity, Open, TeamTab};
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
    const SIDEWAYS: [&str; 3] = ["segments", "figures", "cards"];
    let width = rect(rt, "root").expect("the app")[2];
    let mut seen = 0;
    for e in rt.elements() {
        let on_screen = e.path.split('/').any(|p| ["game", "play", "player", "team"].contains(&p));
        if !on_screen || e.exiting || e.rect[2] <= 0.0 || e.path.split('/').any(|p| SIDEWAYS.contains(&p)) {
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
                rt.update(|s, _| s.phone.games.entry(id.into()).or_default().box_score = true);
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
                let m = rect(rt, &format!("pitch-{i}")).unwrap_or_else(|| panic!("{what}: no pitch {i}"));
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
                s.phone.about_stats = true;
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
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let depth = |rt: &Runtime<State>| (rt.state.phone.nav.depth(), rt.state.pane.stack.len());
    // From a Play's text in its Game: the name opens the Player, the rest of the bubble the Play.
    open(&mut rt, Page::Game("gm_nyy_bos".into()));
    let play = rt.state.pane.stack[0].entity.open();
    assert_eq!(play, Open::Game("gm_nyy_bos".into()));
    rt.update(|_, tx| tx.scroll_into_view("play-mock-9"));
    settle(&mut rt);
    let bubble = rect(&rt, "play-mock-9").expect("Judge's strikeout");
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
    rt.update(|s, _| s.phone.games.entry("gm_nyy_bos".into()).or_default().box_score = true);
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
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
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
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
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
