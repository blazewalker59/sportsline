//! Named starting points for headless tooling (`--scene NAME` with `--snap`, `--tree`,
//! `--script`). Each runs after `setup`: with `SPORTSLINE_TOKEN` against that server, without
//! one in demo mode. Scenes that inject data mark the header (`note`) so screenshots don't lie.

use std::time::Duration;

use super::{Auth, State, Tab};
use crate::api::actions::{ActionError, MoveDraft, MovePlayer, Scope};
use crate::api::{ItemKind, ItemStatus, Side, Significance, TimelineEvent, TimelineItem};
use crate::backend::Response;
use crate::cashout;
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
    // Actions (demo data answers them).
    ("cash-out", |s| {
        open_prediction(s, "single");
        s.open_cash_out("pr_1", false);
    }),
    ("cash-out-combo", |s| {
        open_prediction(s, "combo");
        s.open_cash_out("pr_3", true);
    }),
    ("cash-out-asking", |s| {
        open_prediction(s, "combo");
        s.open_cash_out("pr_3", true);
        set_cash_phase(s, |since| cashout::Phase::Asking {
            cash_out_id: "co_demo_combo".into(),
            count: 60.0,
            side: "yes".into(),
            quote: None,
            since,
            expires: since + chrono::Duration::minutes(5),
            misses: 0,
        });
    }),
    ("cash-out-sold", |s| {
        open_prediction(s, "single");
        s.open_cash_out("pr_1", false);
        s.confirm_cash_out();
    }),
    ("cash-out-moved", |s| {
        open_prediction(s, "single");
        s.open_cash_out("pr_1", false);
        set_cash_phase(s, |_| cashout::Phase::Moved { message: "The price moved before it sold. Nothing was sold.".into() });
    }),
    ("cash-out-scope", |s| {
        open_prediction(s, "single");
        s.open_cash_out("pr_1", false);
        set_cash_phase(s, |_| cashout::Phase::MissingScope(String::new()));
    }),
    ("trades", |s| s.go(Tab::Predictions)),
    ("trade-confirm", |s| {
        s.go(Tab::Predictions);
        s.desk.confirm = Some("tp_demo".into());
    }),
    ("trades-locked", |s| {
        s.go(Tab::Predictions);
        s.trades = super::Load::Locked(Scope::Trade);
    }),
    ("roster", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id);
        }
    }),
    ("roster-drop", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id.clone());
            let first = s.moves.get(&id).and_then(|m| m.ready()).and_then(|m| m.roster.first().cloned());
            if let Some(p) = first {
                s.open_move(id, MoveDraft::Drop { player: MovePlayer { espn_id: p.espn_id, name: p.name } });
            }
        }
    }),
    ("roster-locked", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id.clone());
            s.moves.insert(id, super::Load::Locked(Scope::Roster));
        }
    }),
    ("players", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id.clone());
            s.browse_players(&id);
        }
    }),
    ("players-add", |s| {
        s.go(Tab::Fantasy);
        if let Some(id) = first_league(s) {
            s.select_matchup(id.clone());
            s.browse_players(&id);
            let first =
                s.players.as_ref().and_then(|p| p.load.ready()).and_then(|d| d.tables.first()).and_then(|t| t.players.first().cloned());
            if let Some(p) = first {
                s.open_move(id, p.draft(None));
            }
        }
    }),
    ("settings", |s| s.open_settings()),
    ("game-actions", |s| {
        let id = first_game(s);
        s.select(id.clone());
        let play = s.tl.ordered().into_iter().find(|i| Some(&i.game_id) == id.as_ref() && i.kind == ItemKind::Play).map(|i| i.id.clone());
        s.play_open = play;
    }),
    ("notice-scope", |s| {
        s.notice = Some(super::act::Notice {
            text: ActionError::MissingScope { scope: Scope::Account, message: String::new() }.user_message(),
            scope: Some(Scope::Account),
        })
    }),
    // The entity pane (WS2): Game visuals, Play, Player and Team.
    ("game-visuals", |s| super::entity::scene(s, "gm_kc_buf", None)),
    ("game-visuals-dark", |s| super::entity::scene_dark(s, "gm_kc_buf", None)),
    ("game-visuals-mlb", |s| super::entity::scene(s, "gm_nyy_bos", None)),
    ("game-visuals-nhl", |s| super::entity::scene(s, "gm_tor_mtl", None)),
    ("game-visuals-nba", |s| super::entity::scene(s, "gm_bos_nyk", None)),
    ("game-box", super::entity::scene_box),
    ("game-box-dark", |s| {
        s.dark = Some(true);
        super::entity::scene_box(s);
    }),
    ("play-mlb", |s| super::entity::scene(s, "gm_nyy_bos", Some(super::entity::Open::Play("mock-3".into())))),
    ("play-mlb-dark", |s| super::entity::scene_dark(s, "gm_nyy_bos", Some(super::entity::Open::Play("mock-3".into())))),
    ("play-nfl", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Play("gm_kc_buf~1".into())))),
    ("play-nhl", |s| super::entity::scene(s, "gm_tor_mtl", Some(super::entity::Open::Play("mock-8".into())))),
    ("play-nhl-dark", |s| super::entity::scene_dark(s, "gm_tor_mtl", Some(super::entity::Open::Play("mock-8".into())))),
    ("player", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Player("pl_mahomes".into())))),
    ("player-dark", |s| super::entity::scene_dark(s, "gm_kc_buf", Some(super::entity::Open::Player("pl_mahomes".into())))),
    ("team", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Team("tm_kc".into())))),
    ("team-dark", |s| super::entity::scene_dark(s, "gm_kc_buf", Some(super::entity::Open::Team("tm_kc".into())))),
    ("team-roster", super::entity::scene_roster),
    ("team-roster-dark", |s| {
        s.dark = Some(true);
        super::entity::scene_roster(s);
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

fn set_cash_phase(s: &mut State, phase: impl FnOnce(chrono::DateTime<chrono::Utc>) -> cashout::Phase) {
    if let Some(sheet) = &mut s.cash {
        sheet.flow.phase = phase(chrono::Utc::now());
    }
}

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
