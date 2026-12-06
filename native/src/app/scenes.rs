//! Named starting points for headless tooling (`--scene NAME` with `--snap`, `--tree`,
//! `--script`). Each runs after `setup`: with `SPORTSLINE_TOKEN` against that server, without
//! one in demo mode. Scenes that inject data mark the header (`note`) so screenshots don't lie.

use std::time::Duration;

use super::{Auth, State, Tab};
use crate::api::{ItemKind, ItemStatus, Side, Significance, TimelineEvent, TimelineItem};
use crate::backend::Response;
use crate::live::{self, Conn};

/// A scene: its name and what it does to the freshly set-up state.
pub type Scene = (&'static str, fn(&mut State));

pub const SCENES: &[Scene] = &[
    ("default", |_| {}),
    ("dark", |s| s.dark = Some(true)),
    ("light", |s| s.dark = Some(false)),
    ("nhl", |s| s.filter = Some(crate::api::League::Nhl)),
    ("detail", |s| {
        let id = first_game(s);
        s.select(id);
    }),
    ("detail-dark", |s| {
        s.dark = Some(true);
        let id = first_game(s);
        s.select(id);
    }),
    ("older", |s| {
        s.load_older();
        s.note = Some("PAGE 2 LOADED");
    }),
    ("live-sim", simulate_frame),
    ("live-real", real_frame),
    ("reconnecting", |s| {
        s.conn = Conn::Reconnecting(3);
        s.note = Some("FORCED STATE");
    }),
    ("ticking", |s| s.ticker.on = true),
    ("predictions", |s| s.go(Tab::Predictions)),
    ("predictions-dark", |s| {
        s.dark = Some(true);
        s.go(Tab::Predictions);
    }),
    ("predictions-pane", |s| open_prediction(s, "single")),
    ("predictions-pane-combo", |s| open_prediction(s, "combo")),
    ("predictions-pane-dark", |s| {
        s.dark = Some(true);
        open_prediction(s, "single");
    }),
    ("fantasy", |s| s.go(Tab::Fantasy)),
    ("fantasy-pane", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id);
        }
    }),
    ("fantasy-league", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.open_league(id);
        }
    }),
    ("fantasy-league-pane", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.open_league(id.clone());
            s.select_matchup(id);
        }
    }),
    ("signin", |s| s.signed_out(None)),
    ("signin-error", |s| s.signed_out(Some("Timed out waiting for the browser. Try again.".into()))),
    ("signin-waiting", |s| {
        s.signed_out(None);
        super::sign_in::start(s, None);
    }),
    ("checking", |s| {
        s.signed_out(None);
        s.auth = Auth::Checking;
    }),
];

fn first_game(s: &State) -> Option<String> {
    let games = s.tl.ordered_games();
    games.iter().find(|g| g.status == "live").or(games.first()).map(|g| g.id.clone())
}

fn first_league(s: &State) -> Option<String> {
    s.fantasy.ready().and_then(|f| f.leagues.first()).map(|l| l.id.clone())
}

fn open_prediction(s: &mut State, kind: &str) {
    s.go(Tab::Predictions);
    let id = s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.kind == kind && p.status == "open")).map(|p| p.id.clone());
    if let Some(id) = id {
        s.select_prediction(id);
    }
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// A hand-built `/live` frame over the loaded data: a new Scoring Play, a Revision, an Overturn
/// pair, a Removal and a Game update, through the socket's parser and the reducer.
fn simulate_frame(s: &mut State) {
    let items: Vec<TimelineItem> = s.tl.ordered().into_iter().filter(|i| i.kind == ItemKind::Play).take(6).cloned().collect();
    let [first, second, third, fourth, ..] = items.as_slice() else { return };
    let mut fresh = first.clone();
    fresh.id = format!("{}~sim-goal", fresh.game_id);
    fresh.occurred_at = now();
    fresh.sequence += 1000.0;
    fresh.significance = Some(Significance::Scoring);
    fresh.play_type = Some("goal".into());
    fresh.description = "SIMULATED: wrist shot from the slot beats the goaltender glove side.".into();
    if fresh.side == Some(Side::Away) {
        fresh.score.away += 1.0
    } else {
        fresh.score.home += 1.0
    }
    let mut revised = second.clone();
    revised.description = format!("{} (SIMULATED revision)", revised.description);
    revised.revised_at = Some(now());
    let mut overturned = third.clone();
    overturned.status = ItemStatus::Overturned;
    let mut overturn = third.clone();
    overturn.id = format!("{}~sim-overturn", overturn.id);
    overturn.kind = ItemKind::Overturn;
    overturn.overturn_of = Some(third.id.clone());
    overturn.occurred_at = now();
    overturn.sequence += 1000.0;
    overturn.description = format!("SIMULATED: on review, overturned: {}", third.description);
    let mut events = vec![
        TimelineEvent::Upsert { item: Box::new(fresh.clone()) },
        TimelineEvent::Upsert { item: Box::new(revised) },
        TimelineEvent::Upsert { item: Box::new(overturned) },
        TimelineEvent::Upsert { item: Box::new(overturn) },
        TimelineEvent::Remove { id: fourth.id.clone(), game_id: fourth.game_id.clone() },
    ];
    if let Some(mut g) = s.tl.games.get(&fresh.game_id).cloned() {
        g.score = fresh.score;
        events.push(TimelineEvent::Game { game: Box::new(g) });
    }
    let parsed = serde_json::to_string(&events).map(|json| live::parse_frame(&json)).unwrap_or_default();
    s.apply(Response::Live(parsed));
    s.note = Some("SIMULATED FRAME");
}

/// Wait (up to 90s) for one real `/live` frame with an upsert and apply it.
fn real_frame(s: &mut State) {
    let Some(c) = s.backend.client().cloned() else { return };
    match live::first_frame(&c, &s.follows, Duration::from_secs(90)) {
        Ok(ev) => {
            crate::log::info("scene", format!("real /live frame with {} events", ev.len()));
            s.apply(Response::Live(ev));
            s.note = Some("REAL /LIVE FRAME");
        }
        Err(e) => s.error = Some(format!("No /live frame: {e}")),
    }
}
