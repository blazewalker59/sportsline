//! Named starting points for headless tooling (`--scene NAME` with `--snap`, `--tree`,
//! `--script`). Each runs after `setup`: with `SPORTSLINE_TOKEN` against that server, without
//! one in demo mode. Scenes that inject data mark the header (`note`) so screenshots don't lie.

use std::time::Duration;

use super::{Auth, Load, State, Tab};
use crate::api::actions::{ActionError, MoveDraft, MovePlayer, Scope};
use crate::api::{ItemKind, ItemStatus, League, Side, Significance, TimelineEvent, TimelineItem};
use crate::backend::Response;
use crate::cashout;
use crate::live::{self, Conn};

/// A scene: its name and what it does to the freshly set-up state.
pub type Scene = (&'static str, fn(&mut State));

pub const SCENES: &[Scene] = &[
    ("default", |_| {}),
    ("dark", |s| s.dark = Some(true)),
    ("light", |s| s.dark = Some(false)),
    ("nhl", |s| s.select_scope("league:nhl")),
    ("following", |s| s.select_scope("following")),
    ("scope-fantasy", |s| s.select_scope("fantasy")),
    // WS3: the Timeline's view.
    ("board-row", |s| s.view.board_row = true),
    ("all-plays", |s| s.view.highlights = false),
    ("day-picker", |s| s.view.day_picker = true),
    ("past-day", |s| {
        let day = crate::timeline::shift_day(&s.view.today, -2);
        s.select_day(day);
    }),
    ("predictions-narrow", |s| {
        s.select_scope("predictions");
        let id =
            s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.status == "open" && p.legs.len() > 1).map(|p| p.id.clone()));
        s.narrow(id.map(crate::timeline::Narrow::Prediction));
    }),
    ("affects-me", |s| {
        s.view.highlights = false;
        s.view.mine = true;
    }),
    ("catch-up", |s| catch_up_since(s, 30)),
    ("catch-up-pane", |s| {
        catch_up_since(s, 30);
        s.open_catch_up();
    }),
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
    ("predictions-mixed", |s| {
        mixed(s);
        s.go(Tab::Predictions);
    }),
    ("predictions-mixed-pane", |s| {
        mixed(s);
        open_prediction(s, "combo");
    }),
    ("predictions-mixed-cards", |s| {
        mixed(s);
        s.select_scope("predictions");
    }),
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
    // Sharp picks, the Record, settings (app/extras.rs).
    ("sharp", |s| {
        s.go(Tab::Predictions);
        s.more.open_picks.insert(format!("{}:1", crate::demo::SPORTS_DAY));
        s.more.open_picks.insert(format!("{}:6", crate::demo::SPORTS_DAY));
    }),
    ("record", |s| {
        s.go(Tab::Predictions);
        s.set_range(crate::api::record::RangeKey::All);
    }),
    ("record-custom", |s| {
        s.go(Tab::Predictions);
        s.set_range(crate::api::record::RangeKey::Custom);
    }),
    ("multiplier", |s| {
        s.go(Tab::Predictions);
        s.set_price_display(crate::api::sharp::PriceDisplay::Multiplier);
    }),
    ("predictions-pane-life", |s| open_prediction(s, "single")),
    ("predictions-pane-day", |s| {
        open_prediction(s, "single");
        s.set_odds_window(crate::api::record::OddsWindow::Day);
    }),
    ("cash-out-custom", |s| {
        open_prediction(s, "single");
        s.open_cash_out("pr_1", false);
        s.cash_count_mode(super::extras::CountMode::Custom);
        s.more.cash_count = rune::TextEdit::new("12");
    }),
    ("settings-college", |s| s.open_settings_tab(super::extras::SettingsTab::Leagues)),
    ("settings-alerts", |s| {
        s.open_settings_tab(super::extras::SettingsTab::Alerts);
    }),
    ("settings-display", |s| s.open_settings_tab(super::extras::SettingsTab::Display)),
    ("settings-keyboard", |s| s.open_settings_tab(super::extras::SettingsTab::Keyboard)),
    // In-app updates (update/scenes.rs; screenshots in screenshots/updates/).
    ("update-available", crate::update::scenes::available),
    ("update-downloading", crate::update::scenes::downloading),
    ("update-installing", crate::update::scenes::installing),
    ("update-up-to-date", crate::update::scenes::up_to_date),
    ("update-failed", crate::update::scenes::failed),
    ("update-offline", crate::update::scenes::offline),
    ("update-cant-install", crate::update::scenes::cant_install),
    ("update-dev-build", crate::update::scenes::dev_build),
    ("update-updated", crate::update::scenes::updated),
    ("update-rolled-back", crate::update::scenes::rolled_back),
    ("settings-updates", crate::update::scenes::settings),
    ("update-signin", |s| {
        s.signed_out(None);
        crate::update::scenes::available(s);
    }),
    // Fantasy extras (app/extras/scenes.rs), each with a dark twin.
    ("fx-race", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::race(s);
    }),
    ("fx-race-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::race(s);
    }),
    ("fx-other", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::other(s);
    }),
    ("fx-other-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::other(s);
    }),
    ("fx-category", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::category(s);
    }),
    ("fx-category-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::category(s);
    }),
    ("fx-day", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::day(s);
    }),
    ("fx-day-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::day(s);
    }),
    ("fx-activity", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::activity(s);
    }),
    ("fx-activity-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::activity(s);
    }),
    ("fx-what-if", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::what_if(s);
    }),
    ("fx-what-if-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::what_if(s);
    }),
    ("fx-history", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::history(s);
    }),
    ("fx-history-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::history(s);
    }),
    ("fx-who-has", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::who_has(s);
    }),
    ("fx-who-has-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::who_has(s);
    }),
    ("fx-who-has-answered", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::who_has_answered(s);
    }),
    ("fx-who-has-answered-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::who_has_answered(s);
    }),
    ("fx-bid", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::bid(s);
    }),
    ("fx-bid-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::bid(s);
    }),
    // The Matchup pane against the web's MatchupDetail (screenshots/fantasy-web/), each with a dark twin.
    ("fx-matchup-nfl", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nfl(s);
    }),
    ("fx-matchup-nfl-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nfl(s);
    }),
    ("fx-matchup-nfl-breakdown", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nfl_breakdown(s);
    }),
    ("fx-matchup-nfl-breakdown-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nfl_breakdown(s);
    }),
    ("fx-matchup-nfl-bench", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nfl_bench(s);
    }),
    ("fx-matchup-nfl-bench-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nfl_bench(s);
    }),
    ("fx-matchup-nba", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nba(s);
    }),
    ("fx-matchup-nba-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nba(s);
    }),
    ("fx-matchup-nba-today", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nba_today(s);
    }),
    ("fx-matchup-nba-today-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nba_today(s);
    }),
    ("fx-matchup-nba-day", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nba_day(s);
    }),
    ("fx-matchup-nba-day-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nba_day(s);
    }),
    ("fx-matchup-nba-summary", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nba_summary(s);
    }),
    ("fx-matchup-nba-summary-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nba_summary(s);
    }),
    ("fx-matchup-nba-points", |s| {
        s.dark = Some(false);
        super::fantasy_extras::scenes::nba_points(s);
    }),
    ("fx-matchup-nba-points-dark", |s| {
        s.dark = Some(true);
        super::fantasy_extras::scenes::nba_points(s);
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
    ("play-mlb-reacted", |s| {
        super::entity::scene(s, "gm_nyy_bos", Some(super::entity::Open::Play("mock-3".into())));
        reacted_elsewhere(s, "mock-3");
    }),
    ("play-mlb-reacted-dark", |s| {
        super::entity::scene_dark(s, "gm_nyy_bos", Some(super::entity::Open::Play("mock-3".into())));
        reacted_elsewhere(s, "mock-3");
    }),
    ("play-nfl", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Play("gm_kc_buf~1".into())))),
    ("play-nhl", |s| super::entity::scene(s, "gm_tor_mtl", Some(super::entity::Open::Play("mock-8".into())))),
    ("play-nhl-dark", |s| super::entity::scene_dark(s, "gm_tor_mtl", Some(super::entity::Open::Play("mock-8".into())))),
    ("player", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Player("pl_mahomes".into())))),
    ("player-dark", |s| super::entity::scene_dark(s, "gm_kc_buf", Some(super::entity::Open::Player("pl_mahomes".into())))),
    ("team", |s| super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Team("tm_kc".into())))),
    ("standings", |s| scene_standings(s, League::Nba, None)),
    ("standings-team", |s| scene_standings(s, League::Nba, Some("tm_den"))),
    ("standings-nfl", |s| scene_standings(s, League::Nfl, None)),
    ("standings-nhl", |s| scene_standings(s, League::Nhl, None)),
    ("standings-cfb", |s| scene_standings(s, League::Cfb, None)),
    ("team-dark", |s| super::entity::scene_dark(s, "gm_kc_buf", Some(super::entity::Open::Team("tm_kc".into())))),
    ("team-roster", super::entity::scene_roster),
    ("team-roster-dark", |s| {
        s.dark = Some(true);
        super::entity::scene_roster(s);
    }),
    // The keyboard (keys/): ⌘K Quick Jump, the ⌘/ help, keycap hints on buttons.
    ("palette", |s| {
        s.keys.palette = true;
    }),
    ("palette-query", |s| {
        s.keys.palette = true;
        s.keys.palette_q = rune::TextEdit::new("bo");
    }),
    ("help", |s| {
        open_prediction(s, "single");
        s.keys.help = true;
    }),
    ("help-filter", |s| {
        s.keys.help = true;
        s.keys.help_q = rune::TextEdit::new("pane");
    }),
    ("hints", |s| {
        let id = first_game(s);
        s.select(id);
        s.more.show_shortcut_hints = true;
    }),
    ("hints-predictions", |s| {
        open_prediction(s, "single");
        s.more.show_shortcut_hints = true;
    }),
    ("hints-pane", |s| {
        super::entity::scene(s, "gm_kc_buf", Some(super::entity::Open::Player("pl_mahomes".into())));
        s.dark = None;
        s.more.show_shortcut_hints = true;
    }),
    // The Timeline's narrowing cards (screenshots/narrowing/), each with a `-dark` twin.
    ("narrow-fantasy", |s| narrow_fantasy(s, false)),
    ("narrow-fantasy-dark", |s| narrow_fantasy(s, true)),
    ("narrow-predictions", |s| narrow_predictions(s, false)),
    ("narrow-predictions-dark", |s| narrow_predictions(s, true)),
    ("narrow-following", |s| narrow_following(s, false)),
    ("narrow-following-dark", |s| narrow_following(s, true)),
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

/// The web fixtures' Games on the board (their Teams are the Matchups' and Predictions').
fn fixture_games(s: &mut State) {
    for g in crate::api::fantasy_extras::demo::fixture_games(&s.tl.sports_day.clone()) {
        s.tl.games.insert(g.id.clone(), g);
    }
}

/// Fantasy narrowed to the NFL Matchup, among every demo league (the web's ESPN fixtures, a
/// category league among them) with their Games on.
pub fn narrow_fantasy(s: &mut State, dark: bool) {
    s.dark = Some(dark);
    super::fantasy_extras::scenes::with_hoops(s);
    s.go(Tab::Timeline);
    s.select_scope("fantasy");
    s.setup = None; // the demo's Fantasy page predates its fixture leagues
    fixture_games(s);
    s.view.board_row = true;
    s.narrow(Some(crate::timeline::Narrow::Matchup(crate::api::fantasy_extras::demo::NFL.into())));
}

/// Open Predictions as a Kalshi account holds them on an NFL Sunday: a five-leg combo, a Player
/// props combo and a single with its stat's progress, over the fixtures' Games (one with its
/// start as ESPN writes it, without seconds).
pub fn production_predictions(s: &mut State) {
    use serde_json::json;
    fixture_games(s);
    let mut game = |id: &str, status: &str, score: [f64; 2], segment: Option<&str>| {
        let g = s.tl.games.get_mut(id)?;
        g.status = status.into();
        g.score.away = score[0];
        g.score.home = score[1];
        g.situation = segment.map(|seg| crate::api::Situation { segment_label: seg.into(), detail: None });
        if status == "scheduled" {
            g.starts_at = format!("{}Z", &g.starts_at[..16]);
        }
        serde_json::to_value(&*g).ok()
    };
    let cin = game("gm_fx_cin_cle", "live", [13.0, 10.0], Some("Q3 4:12"));
    let det = game("gm_fx_sea_det", "final", [24.0, 27.0], None);
    let gb = game("gm_fx_gb_no", "scheduled", [0.0, 0.0], None);
    let chi = game("gm_fx_nyj_chi", "scheduled", [0.0, 0.0], None);
    let den = game("gm_fx_atl_den", "live", [3.0, 10.0], Some("Q2 3:15"));
    let leg = |title: &str,
               chance: f64,
               status: &str,
               game: &Option<serde_json::Value>,
               team: &str,
               player: Option<(&str, &str)>,
               progress: Option<(f64, f64, &str)>| {
        json!({ "title": title, "side": "yes", "chance": chance, "status": status, "game": game, "teamId": team,
                "playerId": player.map(|p| p.0), "playerName": player.map(|p| p.1),
                "progress": progress.map(|(c, t, l)| json!({ "current": c, "target": t, "label": l })) })
    };
    let history = |from: f64, to: f64| -> Vec<serde_json::Value> {
        (0..12).map(|i| json!({ "at": "2026-12-06T18:00", "chance": from + (to - from) * i as f64 / 11.0 })).collect()
    };
    let preds = json!([
        { "id": "pr_nfl_combo", "kind": "combo", "side": "yes",
          "title": "Cincinnati wins · Detroit wins · Green Bay wins · Chicago wins · Denver wins",
          "contracts": 250, "cost": 9.5, "status": "open", "openedAt": "2026-12-06T16:00:00Z",
          "chance": 0.087, "entryChance": 0.038, "value": 21.75, "history": history(0.038, 0.087),
          "legs": [ leg("Cincinnati wins", 0.62, "pending", &cin, "tm_cin", None, None),
                    leg("Detroit wins", 1.0, "won", &det, "tm_det", None, None),
                    leg("Green Bay wins", 0.55, "pending", &gb, "tm_gb", None, None),
                    leg("Chicago wins", 0.48, "pending", &chi, "tm_chi", None, None),
                    leg("Denver wins", 0.71, "pending", &den, "tm_den", None, None) ] },
        { "id": "pr_burrow_combo", "kind": "combo", "side": "yes",
          "title": "Joe Burrow: 225+ passing yards · Ja'Marr Chase: 75+ receiving yards",
          "contracts": 80, "cost": 24.0, "status": "open", "openedAt": "2026-12-06T17:30:00Z",
          "chance": 0.41, "entryChance": 0.30, "value": 32.8, "history": history(0.30, 0.41),
          "legs": [ leg("Joe Burrow: 225+ passing yards", 0.64, "pending", &cin, "tm_cin", Some(("pl_burrow", "Joe Burrow")), Some((180.0, 225.0, "PASS YDS"))),
                    leg("Ja'Marr Chase: 75+ receiving yards", 0.58, "pending", &cin, "tm_cin", Some(("pl_chase", "Ja'Marr Chase")), Some((52.0, 75.0, "REC YDS"))) ] },
        { "id": "pr_burrow_td", "kind": "single", "side": "yes", "title": "Joe Burrow: 2+ passing touchdowns",
          "contracts": 50, "cost": 26.0, "status": "open", "openedAt": "2026-12-06T17:45:00Z",
          "chance": 0.44, "entryChance": 0.52, "value": 22.0, "history": history(0.52, 0.44),
          "legs": [ leg("Joe Burrow: 2+ passing touchdowns", 0.44, "pending", &cin, "tm_cin", Some(("pl_burrow", "Joe Burrow")), Some((1.0, 2.0, "PASS TD"))) ] }
    ]);
    let Ok(extra) = serde_json::from_value::<Vec<crate::api::accounts::Prediction>>(preds) else { return };
    // As the server marks the day's Games: each open Prediction's Legs' Games carry one.
    for id in extra.iter().flat_map(|p| &p.legs).filter_map(|l| l.game.as_ref().map(|g| g.id.clone())) {
        if let Some(g) = s.tl.games.get_mut(&id) {
            let marks = g.stakes.get_or_insert_with(Vec::new);
            if !marks.contains(&crate::api::GameStake::Prediction) {
                marks.push(crate::api::GameStake::Prediction);
            }
        }
    }
    if let super::Load::Ready((p, _)) = &mut s.preds {
        p.predictions.retain(|p| p.status != "open");
        p.predictions.splice(0..0, extra);
    }
    s.note = Some("SAMPLE NFL SUNDAY PREDICTIONS");
}

/// Predictions narrowed to the Player props combo.
pub fn narrow_predictions(s: &mut State, dark: bool) {
    s.dark = Some(dark);
    production_predictions(s);
    s.go(Tab::Timeline);
    s.select_scope("predictions");
    s.view.board_row = true;
    s.narrow(Some(crate::timeline::Narrow::Prediction("pr_burrow_combo".into())));
}

/// A League's Games with its Standings beside them, or a Team's place in them.
fn scene_standings(s: &mut State, league: League, team: Option<&str>) {
    if !league.is_college() {
        s.select_scope(&format!("league:{}", league.slug()));
    }
    if let Some(id) = team {
        s.open_entity(super::entity::Open::Team(id.into()), None);
    }
    s.open_entity(super::entity::Open::Standings(league, team.map(Into::into)), None);
}

/// Following: the board's Games are what it narrows to (⇧] ⇧[ step through them).
pub fn narrow_following(s: &mut State, dark: bool) {
    s.dark = Some(dark);
    for (team, label, league) in
        [("tm_kc", "KC", League::Nfl), ("tm_nyk", "NYK", League::Nba), ("tm_tor", "TOR", League::Nhl), ("tm_lad", "LAD", League::Mlb)]
    {
        if !s.is_following("team", team) {
            s.toggle_follow("team", team.into(), label.into(), league);
        }
    }
    s.go(Tab::Timeline);
    s.select_scope("following");
    s.view.board_row = true;
}

/// A Reaction given on another device, as the open Game says when it's read again.
fn reacted_elsewhere(s: &mut State, play: &str) {
    let Some(mut d) = s.detail.as_ref().and_then(|d| d.load.ready()).cloned() else { return };
    for it in d.items.iter_mut().filter(|i| i.id == play) {
        it.reactions = Some(crate::api::ItemReactions { counts: vec![], mine: Some("🔥".into()) });
    }
    s.apply(crate::backend::Response::Game(d.game.id.clone(), Ok(d)));
}

/// As if the Viewer last looked `mins` ago (the Catch-up counts from there).
fn catch_up_since(s: &mut State, mins: i64) {
    s.view.catchup_since = Some((chrono::Utc::now() - chrono::Duration::minutes(mins)).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string());
    s.view.catchup_dismissed = None;
    s.note = Some("CATCH-UP FROM 30 MIN AGO");
}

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
    revised.revised_facts = vec!["result".into()];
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
    let follows = s.follows.clone();
    match live::first_frame(&c, &follows, Duration::from_secs(90)) {
        Ok(ev) => {
            crate::log::info("scene", format!("real /live frame with {} events", ev.len()));
            s.apply(Response::Live(ev));
            s.note = Some("REAL /LIVE FRAME");
        }
        Err(e) => s.error = Some(format!("No /live frame: {e}")),
    }
}

/// Prices eight minutes old, a Leg settled in between, one sold, one just sold and one partly sold.
pub fn mixed(s: &mut State) {
    let Load::Ready((p, _)) = &mut s.preds else { return };
    let read = (chrono::Utc::now() - chrono::Duration::seconds(8 * 60 + 5)).to_rfc3339();
    for p in p.predictions.iter_mut().filter(|p| p.status == "open") {
        p.priced_at = Some(read.clone());
        if let [l, _, ..] = p.legs.as_mut_slice() {
            (l.settled, l.chance) = (Some("between".into()), Some(0.73));
        }
    }
    let mut over = p.predictions.iter_mut().filter(|p| p.status == "settled");
    if let Some(p) = over.next() {
        (p.status, p.result, p.pnl, p.sold) = ("closed".into(), None, Some(3.4), Some(p.contracts));
    }
    if let Some(p) = over.next() {
        (p.status, p.result, p.pnl) = ("closed".into(), None, None);
    }
    if let Some(p) = over.next() {
        p.sold = Some(5.0);
    }
}
