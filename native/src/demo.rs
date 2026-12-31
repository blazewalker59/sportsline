//! Demo mode: a built-in sample slate, Predictions and a Fantasy league, as the real API types,
//! so the app can be tried (and its screens tested) without a server or an account. It is
//! labelled DEMO wherever it shows; nothing here reaches a signed-in session.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::api::accounts::{Fantasy, FantasyLeaguePage, PredictionRecord, Predictions};
use crate::api::actions::{
    CashOut, CashOutQuote, FantasyMove, LeagueSettings, MakerQuote, MoveDraft, MoveOptions, SingleQuote, TradeProposal, Trading,
};
use crate::api::*;
use crate::backend::{Act, Boot, Request, Response};
use crate::cashout::Effect;

pub(crate) mod entities;

fn decode<T: DeserializeOwned>(v: Value) -> std::result::Result<T, Error> {
    serde_json::from_value(v).map_err(|e| Error::Transport(format!("demo data: {e}")))
}

fn not_found(what: &str) -> Error {
    Error::Api { status: 404, code: "not_found".into(), message: format!("No such {what}") }
}

/// Answer a request from the demo data.
pub fn respond(req: Request) -> Option<Response> {
    Some(match req {
        Request::Boot => Response::Booted(boot()),
        Request::Older { .. } => return None,
        Request::Day { query, day } => {
            let result = past_day(&query, &day);
            Response::Day { query, day, result }
        }
        Request::Timeline(query) => {
            let r = page(&query);
            Response::Page(query, r)
        }
        Request::Scopes => Response::Scopes(Ok(scopes())),
        Request::Stakes(ids) => Response::Stakes(Ok(stakes_of(&ids))),
        Request::Game(id) => {
            let r = detail(&id);
            Response::Game(id, r)
        }
        Request::Predictions => Response::Predictions(predictions()),
        Request::Fantasy => Response::Fantasy(fantasy()),
        #[cfg(feature = "phone")]
        Request::Games(day) => {
            let games = if day == SPORTS_DAY { crate::api::fantasy_extras::demo::fixture_games(&day) } else { vec![] };
            Response::Games(day, Ok(games))
        }
        #[cfg(feature = "phone")]
        Request::Outlook(scope) => {
            let r = Ok(outlook(&scope));
            Response::Outlook(scope, r)
        }
        Request::League(id) => {
            let r = fantasy_league(&id);
            Response::League(id, r)
        }
        Request::Extra(r) => Response::Extra(crate::api::fantasy_extras::demo::respond(r)),
        Request::Entity(r) => Response::Entity(Box::new(entities::respond(r))),
        Request::Act(a) => act(a),
    })
}

fn now_plus(secs: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339()
}

/// The demo's account: Follows made this run.
static FOLLOWS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

fn follows_list() -> Vec<MeFollow> {
    let list = FOLLOWS.lock().map(|l| l.clone()).unwrap_or_default();
    list.into_iter()
        .filter_map(|(kind, target)| {
            let follow = match kind.as_str() {
                "league" => json!({ "kind": "league", "league": target }),
                "team" => json!({ "kind": "team", "teamId": target }),
                _ => json!({ "kind": "player", "playerId": target }),
            };
            #[cfg(feature = "phone")]
            if let Some(f) = crate::phone::following::demo_named(&target) {
                return Some(f);
            }
            decode(json!({ "follow": follow, "label": target, "detail": null, "league": "nfl", "logoUrl": null })).ok()
        })
        .collect()
}

fn demo_trade(status: &str) -> TradeProposal {
    TradeProposal {
        id: "tp_demo".into(),
        agent_name: "Claude".into(),
        market_ticker: "KXNBAGAME-26DEC05BOSNYK-NYK".into(),
        market_title: "Knicks beat the Celtics".into(),
        side: "yes".into(),
        action: "buy".into(),
        count: 20.0,
        limit_cents: 64.0,
        max_cost_dollars: 13.08,
        note: Some("Brunson's hot; the Knicks lead late at home.".into()),
        status: status.into(),
        created_at: now_plus(-120),
        expires_at: now_plus(480),
        filled_count: (status == "filled").then_some(20.0),
        avg_price_dollars: (status == "filled").then_some(0.63),
        error: None,
    }
}

fn demo_cash_out(id: &str, status: &str, quote: Option<MakerQuote>) -> CashOut {
    let combo = id.contains("combo");
    CashOut {
        id: id.into(),
        status: status.into(),
        kind: if combo { "combo" } else { "single" }.into(),
        side: "yes".into(),
        count: if combo { 60.0 } else { 40.0 },
        filled_count: (status == "filled").then_some(if combo { 60.0 } else { 40.0 }),
        avg_price_dollars: (status == "filled").then_some(if combo { 0.19 } else { 0.71 }),
        fees_dollars: (status == "filled").then_some(if combo { 0.8 } else { 0.62 }),
        quote,
        error: None,
    }
}

fn act(a: Act) -> Response {
    match a {
        Act::Follow { kind, target, following, .. } => {
            if let Ok(mut l) = FOLLOWS.lock() {
                l.retain(|(k, t)| !(k == kind && *t == target));
                if following {
                    l.push((kind.to_string(), target));
                }
            }
            Response::Followed(Ok(follows_list()))
        }
        Act::React { item_id, emoji, .. } => Response::Reacted { item_id, emoji, result: Ok(()) },
        Act::Reactions { turn } => Response::Reactions { turn, result: Ok(Default::default()) },
        Act::ReadMarker { read_at, .. } => Response::ReadMarked { read_at, result: Ok(()) },
        Act::LeagueOrder { order, hidden, .. } => Response::LeagueOrdered(Ok(LeagueSettings { order, hidden })),
        Act::CashOut(Effect::Quote { prediction_id, count, key }) => {
            let combo = prediction_id == "pr_3";
            let held = if combo { 60.0 } else { 40.0 };
            let n = count.unwrap_or(held);
            let q = CashOutQuote {
                kind: if combo { "combo" } else { "single" }.into(),
                cash_out_id: if combo { "co_demo_combo".into() } else { "co_demo".into() },
                prediction_id,
                side: "yes".into(),
                count: n,
                quote: (!combo).then(|| SingleQuote {
                    quote_id: "q_demo".into(),
                    price: 0.71,
                    limit_price: 0.69,
                    gross: n * 0.71,
                    fees: 0.62,
                    net: n * 0.71 - 0.62,
                    min_proceeds: n * 0.69,
                }),
                expires_at: now_plus(if combo { 300 } else { 30 }),
                error: None,
            };
            Response::Quoted(key, Ok(q))
        }
        Act::CashOut(Effect::Poll { cash_out_id }) => {
            let maker = MakerQuote { id: "mq_demo".into(), price: 0.19, gross: 11.4, fees: 0.8, net: 10.6 };
            Response::CashOutStatus(Ok(demo_cash_out(&cash_out_id, "quoting", Some(maker))))
        }
        Act::CashOut(Effect::Sell { cash_out_id, .. }) => Response::Sold(Ok(demo_cash_out(&cash_out_id, "filled", None))),
        Act::CashOut(Effect::Cancel { .. } | Effect::Refresh) => Response::CashOutClosed,
        #[cfg(feature = "cash-out")]
        Act::Sale(a) => Response::Sale(Box::new(crate::phone::cash_out::demo(a))),
        Act::Trades => Response::Trades(Ok(Trading { key: None, spent_today: 0.0, trades: vec![demo_trade("pending")] })),
        Act::Decide { id, approve, .. } => {
            Response::Decided { id, result: Ok(Some(demo_trade(if approve { "filled" } else { "rejected" }))) }
        }
        #[cfg(feature = "phone")]
        Act::Roster(a) => Response::Roster(Box::new(crate::phone::moves::demo(a))),
        #[cfg(feature = "lineup")]
        Act::Lineup(a) => Response::Lineup(Box::new(crate::phone::lineup::demo(a))),
        Act::Moves(league_id) => {
            let roster: Vec<crate::api::actions::RosterPlayer> = fantasy()
                .ok()
                .and_then(|f| f.leagues.into_iter().find(|l| l.id == league_id))
                .and_then(|l| l.matchup)
                .map(|m| {
                    m.mine
                        .lineup
                        .into_iter()
                        .enumerate()
                        .map(|(i, p)| crate::api::actions::RosterPlayer {
                            // The fixture leagues keep ESPN's ids (their headshots); the mock's
                            // are the demo's own.
                            espn_id: if league_id.starts_with("fl_espn_") { p.espn_id.unwrap_or(1000 + i as i64) } else { 1000 + i as i64 },
                            name: p.name,
                            slot: p.slot,
                            starter: p.starter,
                            injury: p.injury,
                            team_abbrev: p.team_abbrev,
                            source_player_id: p.source_player_id,
                            headshot: p.headshot,
                            team_logo: p.team_logo,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let result = if roster.is_empty() {
                Err(not_found("Fantasy league"))
            } else {
                {
                    let lands_on = Some(crate::api::actions::LandsOn { period: 13, date: None, is_now: true });
                    Ok(MoveOptions { enabled: true, roster, budget: None, lands_on, moves: vec![] })
                }
            };
            Response::Moves { league_id, result }
        }
        Act::Players { league_id, query } => {
            let result = players(&league_id, &query);
            Response::Players { league_id, query, result }
        }
        Act::Move { league_id, move_id, draft, .. } => {
            let drop = match &draft {
                MoveDraft::Drop { player } => Some(player.clone()),
                MoveDraft::Add { drop, .. } | MoveDraft::Claim { drop, .. } => drop.clone(),
            };
            let (kind, add, status) = match &draft {
                MoveDraft::Drop { .. } => ("drop", None, "done"),
                MoveDraft::Add { add, .. } => ("add", Some(add.clone()), "done"),
                MoveDraft::Claim { add, .. } => ("claim", Some(add.clone()), "pending"),
            };
            let result = Ok(FantasyMove {
                id: move_id.clone(),
                kind: kind.into(),
                add,
                drop,
                bid: None,
                status: status.into(),
                reason: None,
                lands_on: None,
                created_at: now_plus(0),
            });
            Response::MoveMade { league_id, move_id, result }
        }
        Act::Viewer => Response::Viewer(boot().map(|b| b.me)),
        Act::More(ask, before) => Response::More(ask.demo(before)),
        Act::Extra(a) => Response::Extra(crate::api::fantasy_extras::demo::act(a)),
        #[cfg(feature = "phone")]
        Act::Phone(a) => Response::Phone(a.demo()),
    }
}

pub fn boot() -> std::result::Result<Boot, Error> {
    let me: ViewerState = decode(json!({
        "viewer": { "id": "demo", "name": "Demo", "image": null, "email": "" },
        "follows": [], "readAt": null,
        "leagues": { "order": ["mlb", "nba", "nfl", "nhl"], "hidden": [] },
        "scopes": { "default": "all", "tabs": [], "leagues": [] }
    }))?;
    let mut me = me;
    me.follows = follows_list();
    me.scopes = scopes();
    let scopes = me.scopes.clone();
    let query = TimelineQuery::Scope(scopes.default.clone());
    let page = page(&query)?;
    Ok(Boot { me, scope: scopes.default.clone(), scopes, query, page, games: games() })
}

// ---------------------------------------------------------------- Stakes, as the server says them
// The demo stands in for the server, which reads the Viewer's Stakes from their Matchups and
// open Predictions (src/lib/timeline/stakes.ts). These are its answers for the demo's own
// Matchup and Predictions (`fantasy()`, `predictions()`), by Player and by Game.

/// The demo Viewer's Starters (and their opponent's).
const STARTERS: [(&str, FantasySide); 8] = [
    ("pl_hurts", FantasySide::Mine),
    ("pl_kelce", FantasySide::Mine),
    ("pl_lamb", FantasySide::Mine),
    ("pl_pacheco", FantasySide::Mine),
    ("pl_mahomes", FantasySide::Opponent),
    ("pl_brown", FantasySide::Opponent),
    ("pl_cook", FantasySide::Opponent),
    ("pl_goedert", FantasySide::Opponent),
];

/// What the demo Viewer has riding on each Game (Following aside): an open Prediction's Leg, a
/// Starter's team.
const GAME_STAKES: [(&str, &[GameStake]); 5] = [
    ("gm_lad_sf", &[GameStake::Prediction]),
    ("gm_bos_nyk", &[GameStake::Prediction]),
    ("gm_kc_buf", &[GameStake::Prediction, GameStake::Fantasy]),
    ("gm_phi_dal", &[GameStake::Prediction, GameStake::Fantasy]),
    ("gm_tor_mtl", &[GameStake::Prediction]),
];

/// The open Predictions' pending Legs on the demo's Players.
fn leg_stakes(player_id: &str) -> Vec<LegStake> {
    match player_id {
        "pl_matthews" => vec![LegStake {
            prediction: StakePrediction { id: "pr_2".into(), title: "Auston Matthews 2+ points".into(), kind: "single".into() },
            leg: StakeLeg {
                title: "Matthews 2+ points".into(),
                player_name: Some("Auston Matthews".into()),
                progress: Some(crate::api::accounts::Progress { current: 1.0, target: 2.0, label: "PTS".into(), margin: None }),
                status: "pending".into(),
            },
        }],
        "pl_hurts" => vec![LegStake {
            prediction: StakePrediction { id: "pr_7".into(), title: "Jalen Hurts under 275 passing yards".into(), kind: "single".into() },
            leg: StakeLeg {
                title: "Jalen Hurts: 275+ passing yards".into(),
                player_name: Some("Jalen Hurts".into()),
                progress: Some(crate::api::accounts::Progress { current: 241.0, target: 275.0, label: "pass yds".into(), margin: None }),
                status: "pending".into(),
            },
        }],
        _ => vec![],
    }
}

/// What a demo play did for the Viewer, as the server would say.
fn item_stakes(players: &[crate::api::Player]) -> Option<ItemStakes> {
    let side_of = |id: &str| STARTERS.iter().find(|(p, _)| *p == id).map(|(_, s)| *s);
    let mine = players.iter().any(|p| side_of(&p.id) == Some(FantasySide::Mine));
    let side = if mine { FantasySide::Mine } else { FantasySide::Opponent };
    let mut names: Vec<String> = vec![];
    for p in players.iter().filter(|p| side_of(&p.id) == Some(side)) {
        let n = p.name.split_once(' ').map(|(_, rest)| rest.to_string()).unwrap_or_else(|| p.name.clone());
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let legs: Vec<LegStake> = players.iter().flat_map(|p| leg_stakes(&p.id)).collect();
    let fantasy = (!names.is_empty()).then_some(FantasyStake { side, names });
    if fantasy.is_none() && legs.is_empty() {
        return None;
    }
    Some(ItemStakes { affects_me: mine || !legs.is_empty(), fantasy, legs })
}

/// `/timeline/stakes`: the demo's items (its page's, and the ticker's `mock-live-<n>`).
fn stakes_of(ids: &[String]) -> crate::api::TimelineStakes {
    let page = items();
    let items = ids
        .iter()
        .filter_map(|id| {
            let it = match id.strip_prefix("mock-live-").and_then(|n| n.parse().ok()) {
                Some(n) => live_pool(n),
                None => page.iter().find(|i| &i.id == id)?.clone(),
            };
            Some(crate::api::ItemStakesOf { id: id.clone(), stakes: item_stakes(&it.players) })
        })
        .collect();
    crate::api::TimelineStakes { has_stakes: true, items }
}

/// `/outlook`, as the server would say it of the demo's own Predictions and Matchup.
#[cfg(any(feature = "phone", test))]
pub fn outlook(scope: &str) -> crate::api::outlook::Outlook {
    let mut o: crate::api::outlook::Outlook = serde_json::from_str(include_str!("demo/outlook.json")).expect("the demo's outlook");
    o.as_of = iso_ago(0);
    let games = games();
    o.games.retain(|x| {
        games.iter().find(|g| g.id == x.game_id).is_some_and(|g| match scope {
            "all" => true,
            "following" => game_stakes(g).contains(&GameStake::Following),
            s => s.strip_prefix("league:") == Some(g.league.slug()),
        })
    });
    o
}

/// A demo Game's marks, with Following from the demo's Follows.
fn game_stakes(g: &GameSummary) -> Vec<GameStake> {
    let following = follows_list().iter().any(|f| match &f.follow {
        ViewerFollow::League { league } => *league == g.league,
        ViewerFollow::Team { team_id } => *team_id == g.away_team.id || *team_id == g.home_team.id,
        ViewerFollow::Player { .. } => false,
    });
    let rest = GAME_STAKES.iter().find(|(id, _)| *id == g.id).map(|(_, s)| s.to_vec()).unwrap_or_default();
    following.then_some(GameStake::Following).into_iter().chain(rest).collect()
}

/// The demo's tabs, as `/timeline/scopes` gives them.
fn scopes() -> TimelineScopes {
    let tab = |t: &str, label: &str| ScopeTab { tab: t.into(), scope: t.into(), label: label.into(), setup: None };
    TimelineScopes {
        default: "all".into(),
        tabs: vec![tab("following", "Following"), tab("all", "All"), tab("predictions", "Predictions"), tab("fantasy", "Fantasy")],
        leagues: [League::Mlb, League::Nba, League::Nfl, League::Nhl]
            .into_iter()
            .map(|l| ScopeLeague { scope: format!("league:{}", l.slug()), league: l, label: l.label().into() })
            .collect(),
    }
}

/// A Scope's page, as the server would resolve it over the demo slate.
fn page(query: &TimelineQuery) -> std::result::Result<TimelinePage, Error> {
    let TimelineQuery::Scope(scope) = query;
    let follows = follows_list();
    let (items, setup, resolved): (Vec<TimelineItem>, Option<&str>, String) = match scope.as_str() {
        "all" => (items(), None, "league:mlb,league:nba,league:nfl,league:nhl".into()),
        "following" if follows.is_empty() => (vec![], Some("following"), String::new()),
        "following" => {
            let teams: Vec<String> = follows
                .iter()
                .filter_map(|f| if let ViewerFollow::Team { team_id } = &f.follow { Some(team_id.clone()) } else { None })
                .collect();
            let leagues: Vec<League> =
                follows.iter().filter_map(|f| if let ViewerFollow::League { league } = &f.follow { Some(*league) } else { None }).collect();
            let shown = items()
                .into_iter()
                .filter(|i| leagues.contains(&i.league) || teams.contains(&i.away_team.id) || teams.contains(&i.home_team.id))
                .collect();
            (shown, None, String::new())
        }
        // The Games the demo's open Predictions depend on.
        "predictions" => {
            let games = ["gm_bos_nyk", "gm_tor_mtl", "gm_kc_buf", "gm_phi_dal", "gm_lad_sf"];
            (
                items().into_iter().filter(|i| games.contains(&i.game_id.as_str())).collect(),
                None,
                games.map(|g| format!("game:{g}")).join(","),
            )
        }
        #[cfg(not(feature = "phone"))]
        "fantasy" => (vec![], Some("fantasy-matchups"), String::new()),
        #[cfg(feature = "phone")]
        "fantasy" => {
            let covers: Vec<_> = ["fl_mock_1", "fl_espn_nfl", "fl_espn_nba", "fl_espn_nba_points"]
                .iter()
                .map(|id| narrowed_cover(&format!("matchup:{id}")))
                .collect();
            let on = |id: &str| covers.iter().any(|c| c.0.iter().any(|p| p == id));
            let shown: Vec<_> = items().into_iter().filter(|i| i.players.iter().any(|p| on(&p.id))).collect();
            let mut follows: Vec<_> = covers.iter().flat_map(|c| &c.0).map(|p| format!("player:{p}")).collect();
            follows.sort();
            follows.dedup();
            (shown, None, follows.join(","))
        }
        // Narrowed to one of the demo's Predictions or Matchups, as the server covers them.
        s if s.starts_with("prediction:") || s.starts_with("matchup:") => {
            let (players, games) = narrowed_cover(s);
            let shown =
                items().into_iter().filter(|i| games.contains(&i.game_id) || i.players.iter().any(|p| players.contains(&p.id))).collect();
            let follows =
                players.iter().map(|p| format!("player:{p}")).chain(games.iter().map(|g| format!("game:{g}"))).collect::<Vec<_>>();
            (shown, None, follows.join(","))
        }
        s => match s.strip_prefix("league:").and_then(|l| serde_json::from_value::<League>(json!(l)).ok()) {
            Some(l) => (items().into_iter().filter(|i| i.league == l).collect(), None, s.to_string()),
            None => return Err(Error::Api { status: 400, code: "bad_request".into(), message: "scope: Unknown scope".into() }),
        },
    };
    Ok(TimelinePage {
        cursor: Some(DEMO_CURSOR),
        sports_day: SPORTS_DAY.into(),
        items: items
            .into_iter()
            .map(|mut i| {
                i.stakes = Some(item_stakes(&i.players));
                i
            })
            .collect(),
        next_before: None,
        follows: resolved,
        scope: Some(scope.clone()),
        setup: setup.map(Into::into),
        has_stakes: true,
        has_outlook: true,
    })
}

/// What `prediction:<id>` or `matchup:<leagueId>` covers over the demo's own Predictions and
/// Matchups, as the server would: a Prediction's Player Legs' Players and its other Legs' Games;
/// a Matchup's Starters, either side. (Players, Games.)
fn narrowed_cover(scope: &str) -> (Vec<String>, Vec<String>) {
    let (mut players, mut games) = (vec![], vec![]);
    if let Some(id) = scope.strip_prefix("prediction:") {
        let preds = predictions().map(|(p, _)| p.predictions).unwrap_or_default();
        for leg in preds.iter().filter(|p| p.id == id).flat_map(|p| &p.legs) {
            match (&leg.player_id, &leg.game) {
                (Some(pl), _) => players.push(pl.clone()),
                (None, Some(g)) => games.push(g.id.clone()),
                (None, None) => {}
            }
        }
    } else if let Some(id) = scope.strip_prefix("matchup:") {
        let leagues = fantasy().map(|f| f.leagues).unwrap_or_default();
        for m in leagues.iter().filter(|l| l.id == id && l.enabled).filter_map(|l| l.matchup.as_ref()) {
            let opp = m.opponent.as_ref().map(|o| o.lineup.as_slice()).unwrap_or_default();
            players.extend(m.mine.lineup.iter().chain(opp).filter(|p| p.starter).filter_map(|p| p.player_id.clone()));
        }
    }
    players.dedup();
    games.dedup();
    (players, games)
}

pub const SPORTS_DAY: &str = "2026-12-05";
/// The demo page's catch-up cursor (the demo has no `/live` to catch up with).
pub const DEMO_CURSOR: u64 = 1000;

/// A Sports Day in the demo: today's as it is; a past one the same Games, finished, with the
/// Scope's scoring and notable plays from them, that many days back.
fn past_day(query: &TimelineQuery, day: &str) -> std::result::Result<(TimelinePage, Vec<GameSummary>), Error> {
    let parse = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| not_found("Sports Day"));
    let back = (parse(SPORTS_DAY)? - parse(day)?).num_days();
    if back == 0 {
        return Ok((page(query)?, games())); // today, asked for by its date
    }
    if back < 0 {
        return Err(not_found("Sports Day"));
    }
    let shift = |iso: &str| {
        chrono::DateTime::parse_from_rfc3339(iso)
            .map(|t| (t - chrono::Duration::days(back)).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
            .unwrap_or_else(|_| iso.to_string())
    };
    let games = games()
        .into_iter()
        .map(|mut g| {
            g.sports_day = day.into();
            g.status = "final".into();
            g.situation = None;
            g
        })
        .collect();
    let mut page = page(query)?;
    page.sports_day = day.into();
    page.items.retain(|i| i.significance != Some(Significance::Routine) && i.status == ItemStatus::Active);
    for i in &mut page.items {
        i.sports_day = day.into();
        i.occurred_at = shift(&i.occurred_at);
        i.revised_at = None;
    }
    Ok((page, games))
}

/// The logo the server would store for a demo Team (src/lib/sources/*): ESPN's resized dark
/// marks for the NFL and NBA (by ESPN's abbreviation), MLB's cap marks by team id, NHL's SVGs.
pub fn logo_url(league: League, abbr: &str) -> Option<String> {
    let espn = |l: &str, a: &str| format!("https://a.espncdn.com/combiner/i?img=/i/teamlogos/{l}/500-dark/{a}.png&w=80&h=80");
    Some(match (league, abbr) {
        (League::Nba, "NYK") => espn("nba", "ny"),
        // ESPN's own short names for these.
        (League::Nba, "GSW") => espn("nba", "gs"),
        (League::Nba, "UTA") => espn("nba", "utah"),
        (League::Nba, "NOP") => espn("nba", "no"),
        (League::Nba, "SAS") => espn("nba", "sa"),
        (League::Nba, a) => espn("nba", &a.to_lowercase()),
        (League::Nfl, a) => espn("nfl", &a.to_lowercase()),
        (League::Mlb, a) => {
            let id = match a {
                "NYY" => 147,
                "BOS" => 111,
                "LAD" => 119,
                "SF" => 137,
                _ => return None,
            };
            format!("https://www.mlbstatic.com/team-logos/team-cap-on-dark/{id}.svg")
        }
        (League::Nhl, a) => format!("https://assets.nhle.com/logos/nhl/svg/{a}_dark.svg"),
        _ => return None,
    })
}

/// The headshot the roster sync would store for a demo Player, where the Source has one (the
/// rest show initials, as Players without a headshot do).
pub fn headshot_url(player_id: &str) -> Option<String> {
    let espn = |l: &str, id: u32| format!("https://a.espncdn.com/combiner/i?img=/i/headshots/{l}/players/full/{id}.png&w=128&h=93");
    let mlb = |id: u32| {
        format!(
            "https://img.mlbstatic.com/mlb-photos/image/upload/d_people:generic:headshot:silo:current.png/w_120,q_auto:best/v1/people/{id}/headshot/silo/current"
        )
    };
    let nhl = |team: &str, id: u32| format!("https://assets.nhle.com/mugs/nhl/20252026/{team}/{id}.png");
    Some(match player_id {
        "pl_judge" => mlb(592450),
        "pl_soto" => mlb(665742),
        "pl_stanton" => mlb(519317),
        "pl_cole" => mlb(543037),
        "pl_devers" => mlb(646240),
        "pl_story" => mlb(596115),
        "pl_ohtani" => mlb(660271),
        "pl_mahomes" => espn("nfl", 3139477),
        "pl_kelce" => espn("nfl", 15847),
        "pl_allen" => espn("nfl", 3918298),
        "pl_hurts" => espn("nfl", 4040715),
        "pl_lamb" => espn("nfl", 4241389),
        "pl_tatum" => espn("nba", 4065648),
        "pl_brown" => espn("nba", 3917376),
        "pl_brunson" => espn("nba", 3934672),
        "pl_towns" => espn("nba", 3136195),
        "pl_matthews" => nhl("TOR", 8479318),
        "pl_nylander" => nhl("TOR", 8477939),
        "pl_suzuki" => nhl("MTL", 8480018),
        "pl_caufield" => nhl("MTL", 8481540),
        _ => return None,
    })
}

/// Every image the demo shows (the fixture fetch in tests/image_fixtures.rs reads these): its
/// Teams' logos (both marks), the Leagues' marks and the Players' headshots.
pub fn image_urls() -> Vec<String> {
    let mut out = vec![];
    for g in games() {
        for t in [&g.away_team, &g.home_team] {
            if let Some(u) = &t.logo_url {
                out.extend(crate::media::source::light_logo(u));
                out.push(u.clone());
            }
        }
    }
    for l in [League::Mlb, League::Nba, League::Nfl, League::Nhl, League::Cfb] {
        out.push(crate::media::source::league_logo(l).to_string());
    }
    out.extend(entities::player_ids().iter().filter_map(|id| headshot_url(id)));
    // The Fantasy fixture leagues: their Players' headshots (a D/ST its Team's logo) and their
    // Games' logos, as the Matchup pane asks for them.
    for l in crate::api::fantasy_extras::demo::fixture_leagues() {
        let Some(m) = l.matchup else { continue };
        let sides = [Some(m.mine), m.opponent].into_iter().flatten();
        for p in sides.flat_map(|s| s.lineup.into_iter().chain(s.summary.unwrap_or_default())) {
            out.extend(crate::media::source::fantasy_headshot(
                &m.sport,
                p.espn_id,
                p.source_player_id.as_deref(),
                p.headshot.as_deref(),
                p.team_logo.as_deref(),
            ));
        }
    }
    for g in crate::api::fantasy_extras::demo::fixture_games(SPORTS_DAY) {
        for t in [&g.away_team, &g.home_team] {
            if let Some(u) = &t.logo_url {
                out.extend(crate::media::source::light_logo(u));
                out.push(u.clone());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn team(league: League, abbr: &str, color: &str) -> TeamRef {
    TeamRef {
        id: format!("tm_{}", abbr.to_lowercase()),
        abbreviation: abbr.into(),
        logo_url: logo_url(league, abbr),
        colors: Some(Colors { primary: color.into(), secondary: if abbr == "NYK" { "#1d428a" } else { "#ffffff" }.into() }),
        rank: None,
        conference: None,
        name: Some(abbr.into()),
    }
}

type G = (&'static str, League, (&'static str, &'static str), (&'static str, &'static str), (f64, f64), &'static str, &'static str);

const GAMES: [G; 8] = [
    (
        "gm_nyy_bos",
        League::Mlb,
        ("NYY", "#0c2340"),
        ("BOS", "#bd3039"),
        (4.0, 5.0),
        "BOT 8",
        r#"{"league":"mlb","outs":1,"balls":2,"strikes":1,"onSecond":true,"batter":"Judge"}"#,
    ),
    (
        "gm_lad_sf",
        League::Mlb,
        ("LAD", "#005a9c"),
        ("SF", "#fd5a1e"),
        (2.0, 1.0),
        "TOP 6",
        r#"{"league":"mlb","outs":0,"balls":0,"strikes":0}"#,
    ),
    (
        "gm_bos_nyk",
        League::Nba,
        ("BOS", "#007a33"),
        ("NYK", "#f58426"),
        (101.0, 103.0),
        "Q4 2:31",
        r#"{"league":"nba","onCourt":["pl_brunson","pl_tatum"]}"#,
    ),
    ("gm_lal_den", League::Nba, ("LAL", "#552583"), ("DEN", "#0e2240"), (78.0, 84.0), "Q3 5:12", r#"{"league":"nba","onCourt":[]}"#),
    (
        "gm_kc_buf",
        League::Nfl,
        ("KC", "#e31837"),
        ("BUF", "#00338d"),
        (17.0, 20.0),
        "Q3 8:04",
        r#"{"league":"nfl","downDistance":"2nd & 7 at BUF 34","possession":"KC"}"#,
    ),
    (
        "gm_phi_dal",
        League::Nfl,
        ("PHI", "#004c54"),
        ("DAL", "#041e42"),
        (14.0, 7.0),
        "Q2 1:10",
        r#"{"league":"nfl","downDistance":"3rd & 2 at DAL 41","possession":"DAL"}"#,
    ),
    (
        "gm_col_vgk",
        League::Nhl,
        ("COL", "#6f263d"),
        ("VGK", "#b4975a"),
        (2.0, 2.0),
        "P2 11:40",
        r#"{"league":"nhl","strength":null,"intermission":false}"#,
    ),
    (
        "gm_tor_mtl",
        League::Nhl,
        ("TOR", "#00205b"),
        ("MTL", "#af1e2d"),
        (3.0, 1.0),
        "P3 4:22",
        r#"{"league":"nhl","strength":"TOR power play","intermission":false}"#,
    ),
];

pub fn games() -> Vec<GameSummary> {
    GAMES
        .iter()
        .map(|&(id, league, a, h, (sa, sh), seg, sit)| GameSummary {
            id: id.into(),
            league,
            sports_day: SPORTS_DAY.into(),
            status: "live".into(),
            starts_at: "2026-12-05T23:00:00Z".into(),
            away_team: team(league, a.0, a.1),
            home_team: team(league, h.0, h.1),
            score: Score { away: sa, home: sh },
            situation: Some(Situation { segment_label: seg.into(), detail: serde_json::from_str(sit).ok() }),
            stakes: None,
        })
        .map(|mut g| {
            g.stakes = Some(game_stakes(&g));
            g
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum K {
    N,
    Revised,
    Overturned,
    Overturn,
}
use K::*;
use Significance::*;

fn iso_ago(mins: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(mins)).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[allow(clippy::too_many_arguments)]
fn item(
    id: u32,
    game: &str,
    home: bool,
    seg: &str,
    mins: i64,
    sig: Significance,
    k: K,
    play_type: &str,
    desc: &str,
    score: (u32, u32),
) -> TimelineItem {
    let g = GAMES.iter().find(|g| g.0 == game).unwrap();
    TimelineItem {
        id: format!("mock-{id}"),
        game_id: game.into(),
        league: g.1,
        sports_day: SPORTS_DAY.into(),
        kind: if k == Overturn { ItemKind::Overturn } else { ItemKind::Play },
        side: Some(if home { Side::Home } else { Side::Away }),
        sequence: id as f64,
        occurred_at: iso_ago(mins),
        segment_label: seg.into(),
        score: Score { away: score.0 as f64, home: score.1 as f64 },
        away_team: team(g.1, g.2.0, g.2.1),
        home_team: team(g.1, g.3.0, g.3.1),
        description: desc.into(),
        play_type: (!play_type.is_empty()).then(|| play_type.into()),
        significance: Some(sig),
        milestone: None,
        status: if k == Overturned { ItemStatus::Overturned } else { ItemStatus::Active },
        revised_at: (k == Revised).then(|| iso_ago(0)),
        revised_facts: if k == Revised { vec!["players".into()] } else { vec![] },
        overturn_of: (k == Overturn).then(|| "mock-15".into()),
        players: named_in(desc),
        // What the server's `headline` says for these (src/lib/timeline/headline.ts).
        headline: if k == Overturn {
            Some("Overturned".into())
        } else {
            (sig != Routine && !play_type.is_empty()).then(|| {
                let t = play_type.replace('-', " ");
                let mut c = t.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            })
        },
        summary: None,
        reactions: None,
        detail: None,
        // As `/live` sends it: the page (`page`) adds the Viewer's.
        stakes: None,
    }
}

/// The demo's Players, as the server names them on a Play.
const PLAYERS: [(&str, &str, &str); 9] = [
    ("Brunson", "pl_brunson", "Jalen Brunson"),
    ("Mahomes", "pl_mahomes", "Patrick Mahomes"),
    ("Kelce", "pl_kelce", "Travis Kelce"),
    ("Hurts", "pl_hurts", "Jalen Hurts"),
    ("Matthews", "pl_matthews", "Auston Matthews"),
    ("Pacheco", "pl_pacheco", "Isiah Pacheco"),
    ("Allen", "pl_allen", "Josh Allen"),
    ("Lamb", "pl_lamb", "CeeDee Lamb"),
    ("Ohtani", "pl_ohtani", "Shohei Ohtani"),
];

fn named_in(desc: &str) -> Vec<crate::api::Player> {
    PLAYERS
        .iter()
        .filter(|(needle, _, _)| desc.contains(needle))
        .map(|(_, id, name)| crate::api::Player { id: (*id).into(), name: (*name).into(), role: "actor".into() })
        .collect()
}

pub fn items() -> Vec<TimelineItem> {
    vec![
        item(
            20,
            "gm_col_vgk",
            false,
            "P2 11:40",
            0,
            Scoring,
            Overturn,
            "goal",
            "Goaltender interference on review: Eichel's goal is taken off the board.",
            (2, 2),
        ),
        item(
            19,
            "gm_bos_nyk",
            true,
            "Q4 2:31",
            1,
            Scoring,
            N,
            "three-pointer",
            "Jalen Brunson 27' pull-up three pointer (31 PTS), assist Hart.",
            (101, 103),
        ),
        item(
            18,
            "gm_kc_buf",
            false,
            "Q3 8:04",
            1,
            Routine,
            N,
            "",
            "P. Mahomes pass short right to T. Kelce to BUF 34 for 9 yards (T. Bernard).",
            (17, 20),
        ),
        item(
            17,
            "gm_nyy_bos",
            true,
            "BOT 8",
            2,
            Notable,
            N,
            "stolen-base",
            "Jarren Duran steals 2nd base. Throw by Wells is late.",
            (4, 5),
        ),
        item(
            16,
            "gm_tor_mtl",
            false,
            "P3 4:22",
            3,
            Notable,
            N,
            "penalty",
            "Juraj Slafkovsky 2 min tripping on Mitch Marner. TOR power play.",
            (3, 1),
        ),
        item(
            15,
            "gm_col_vgk",
            true,
            "P2 12:02",
            3,
            Scoring,
            Overturned,
            "goal",
            "Jack Eichel wrist shot from the slot (14), assists Marchessault, Theodore.",
            (2, 3),
        ),
        item(
            14,
            "gm_lal_den",
            true,
            "Q3 5:12",
            4,
            Routine,
            Revised,
            "",
            "Nikola Jokic 3' hook shot (22 PTS). Rescored from a two-point jumper.",
            (78, 84),
        ),
        item(
            13,
            "gm_bos_nyk",
            false,
            "Q4 3:05",
            4,
            Notable,
            N,
            "lead-change",
            "Jayson Tatum driving layup (29 PTS). BOS lead 101-100.",
            (101, 100),
        ),
        item(
            12,
            "gm_phi_dal",
            false,
            "Q2 1:10",
            5,
            Scoring,
            N,
            "touchdown",
            "Jalen Hurts right end for 12 yards, TOUCHDOWN. J. Elliott kick is good.",
            (14, 7),
        ),
        item(
            11,
            "gm_lad_sf",
            false,
            "TOP 6",
            6,
            Scoring,
            N,
            "home-run",
            "Shohei Ohtani homers (38) on a fly ball to right center field. 431 ft.",
            (2, 1),
        ),
        item(
            10,
            "gm_kc_buf",
            true,
            "Q3 9:30",
            7,
            Notable,
            N,
            "sack",
            "J. Allen sacked at BUF 28 for -6 yards (C. Jones). Fumble recovered by BUF.",
            (17, 20),
        ),
        item(9, "gm_nyy_bos", false, "TOP 8", 8, Routine, N, "", "Aaron Judge strikes out swinging. 3-2 count, 98 mph four-seam.", (4, 5)),
        item(
            8,
            "gm_tor_mtl",
            false,
            "P3 6:48",
            9,
            Scoring,
            N,
            "goal",
            "Auston Matthews wrist shot (41), assist Nylander. Power-play goal.",
            (3, 1),
        ),
        item(7, "gm_lal_den", false, "Q3 6:01", 10, Routine, N, "", "LeBron James defensive rebound.", (76, 82)),
        item(
            6,
            "gm_bos_nyk",
            true,
            "Q4 4:40",
            11,
            Routine,
            Revised,
            "",
            "Josh Hart offensive rebound. Previously credited to Mitchell Robinson.",
            (96, 98),
        ),
        item(
            5,
            "gm_phi_dal",
            true,
            "Q2 3:22",
            12,
            Notable,
            N,
            "interception",
            "D. Prescott pass deep left intended for C. Lamb INTERCEPTED by D. Slay at PHI 8.",
            (7, 7),
        ),
        item(4, "gm_col_vgk", false, "P2 15:10", 13, Routine, N, "", "Cale Makar shot blocked by Shea Theodore.", (2, 2)),
        item(
            3,
            "gm_nyy_bos",
            true,
            "BOT 7",
            15,
            Scoring,
            N,
            "double",
            "Rafael Devers doubles to deep left. Duran and Story score.",
            (4, 5),
        ),
        item(
            2,
            "gm_lad_sf",
            true,
            "BOT 5",
            17,
            Routine,
            N,
            "",
            "Matt Chapman grounds out, shortstop Betts to first baseman Freeman.",
            (1, 1),
        ),
        item(1, "gm_kc_buf", false, "Q3 11:02", 19, Routine, N, "", "I. Pacheco up the middle to KC 41 for 4 yards (M. Milano).", (17, 17)),
    ]
}

/// What the mock ticker posts, round-robin, as `/live` upserts would arrive.
pub fn live_pool(n: u32) -> TimelineItem {
    let pool = [
        item(0, "gm_tor_mtl", true, "P3 4:01", 0, Routine, N, "", "Nick Suzuki faceoff win in the TOR zone.", (3, 1)),
        item(
            0,
            "gm_bos_nyk",
            false,
            "Q4 2:09",
            0,
            Scoring,
            N,
            "three-pointer",
            "Jayson Tatum 24' three point jumper (32 PTS), assist White.",
            (104, 103),
        ),
        item(
            0,
            "gm_kc_buf",
            false,
            "Q3 7:20",
            0,
            Notable,
            N,
            "turnover-on-downs",
            "P. Mahomes pass incomplete short left to X. Worthy. Turnover on downs.",
            (17, 20),
        ),
        item(0, "gm_nyy_bos", true, "BOT 8", 0, Routine, N, "", "Trevor Story flies out to center fielder Bellinger.", (4, 5)),
        item(
            0,
            "gm_lad_sf",
            false,
            "TOP 6",
            0,
            Scoring,
            N,
            "home-run",
            "Freddie Freeman homers (24) on a line drive to right field.",
            (3, 1),
        ),
    ];
    #[cfg(feature = "phone")]
    let mut it = match (n as usize).checked_sub(pool.len()) {
        None => pool[n as usize].clone(),
        Some(i) => close_finish(i).unwrap_or_else(|| pool[3].clone()),
    };
    #[cfg(not(feature = "phone"))]
    let mut it = pool[n as usize % pool.len()].clone();
    it.id = format!("mock-live-{n}");
    it.sequence = 100.0 + n as f64;
    it
}

/// After those, on the phone: a close finish in New York, a run in Denver, and a score or two elsewhere.
#[cfg(feature = "phone")]
fn close_finish(i: usize) -> Option<TimelineItem> {
    type S = (&'static str, bool, &'static str, &'static str, &'static str, (u32, u32));
    const SCRIPT: [S; 17] = [
        ("gm_bos_nyk", true, "Q4 1:48", "three-pointer", "OG Anunoby 25' three point jumper, assist Brunson.", (104, 106)),
        ("gm_lal_den", false, "Q3 4:40", "layup", "LeBron James driving layup.", (80, 84)),
        ("gm_tor_mtl", true, "P3 3:10", "goal", "Cole Caufield scores on a wrist shot.", (3, 2)),
        ("gm_bos_nyk", false, "Q4 1:31", "layup", "Jaylen Brown driving layup.", (106, 106)),
        ("gm_lal_den", false, "Q3 4:12", "three-pointer", "Austin Reaves 26' three point jumper.", (83, 84)),
        ("gm_bos_nyk", true, "Q4 1:12", "jumper", "Jalen Brunson 14' pull-up jump shot.", (106, 108)),
        ("gm_kc_buf", true, "Q3 4:12", "field-goal", "Matt Prater 41 yard field goal is good.", (17, 23)),
        ("gm_lal_den", false, "Q3 3:41", "jumper", "Luka Dončić 12' turnaround jump shot.", (85, 84)),
        ("gm_bos_nyk", false, "Q4 0:55", "three-pointer", "Jayson Tatum 27' three point jumper, assist White.", (109, 108)),
        ("gm_lad_sf", true, "BOT 6", "home-run", "Rafael Devers homers on a fly ball to right field.", (3, 2)),
        ("gm_bos_nyk", true, "Q4 0:38", "dunk", "Karl-Anthony Towns dunk, assist Brunson.", (109, 110)),
        ("gm_lal_den", false, "Q3 3:05", "three-pointer", "Luka Dončić 28' step back three point jumper.", (88, 84)),
        ("gm_bos_nyk", true, "Q4 0:14", "free-throw", "Jalen Brunson makes 2 free throws.", (109, 112)),
        ("gm_bos_nyk", false, "Q4 0:06", "three-pointer", "Derrick White 26' three point jumper, assist Tatum.", (112, 112)),
        ("gm_lal_den", true, "Q3 2:44", "layup", "Nikola Jokić layup.", (88, 86)),
        ("gm_bos_nyk", true, "Q4 0:01", "jumper", "Jalen Brunson 9' floating jump shot.", (112, 114)),
        ("gm_bos_nyk", true, "Q4 0:00", "final", "Final: NYK 114, BOS 112", (112, 114)),
    ];
    let (game, home, label, kind, text, score) = *SCRIPT.get(i)?;
    let mut it = item(0, game, home, label, 0, Significance::Scoring, K::N, kind, text, score);
    if kind == "final" {
        it.kind = ItemKind::Milestone;
        it.milestone = Some("final".into());
        it.significance = None;
        it.play_type = None;
        it.side = None;
    }
    Some(it)
}

pub fn detail(game_id: &str) -> std::result::Result<GameDetail, Error> {
    if let Ok(full) = entities::game(game_id) {
        return Ok(full);
    }
    let game = games().into_iter().find(|g| g.id == game_id).ok_or_else(|| not_found("Game"))?;
    let mut items: Vec<TimelineItem> = items().into_iter().filter(|i| i.game_id == game_id).collect();
    items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
    Ok(GameDetail { game, box_score: None, items, preview: None, kalshi: None })
}

// ---------------------------------------------------------------- Predictions and Fantasy (mock)

fn game_json(id: &str) -> Value {
    games().into_iter().find(|g| g.id == id).and_then(|g| serde_json::to_value(g).ok()).unwrap_or(Value::Null)
}

fn history(from: f64, to: f64) -> Value {
    Value::Array(
        (0..12)
            .map(|i| {
                let t = i as f64 / 11.0;
                json!({ "at": iso_ago(60 * (12 - i)), "chance": from + (to - from) * t + if i % 3 == 0 { 0.03 } else { 0.0 } })
            })
            .collect(),
    )
}

pub fn predictions() -> std::result::Result<(Predictions, PredictionRecord), Error> {
    let p = json!({
        "linked": true,
        "connection": { "keyId": "mock", "status": "ok", "lastError": null, "syncedAt": iso_ago(1), "changeDisplay": "dollars" },
        "predictions": [
            { "id": "pr_1", "kind": "single", "side": "yes", "title": "Knicks to beat the Celtics", "contracts": 40, "cost": 21.2,
              "status": "open", "result": null, "payout": null, "pnl": null, "openedAt": iso_ago(300), "settledAt": null,
              "chance": 0.71, "entryChance": 0.53, "value": 28.4, "history": history(0.53, 0.71),
              "legs": [{ "title": "New York wins", "side": "yes", "chance": 0.71, "status": "pending", "game": game_json("gm_bos_nyk"),
                         "playerId": null, "playerName": null, "teamId": "tm_nyk", "progress": null,
                         "eventTicker": "KXNBAGAME-26DEC05BOSNYK" }] },
            { "id": "pr_2", "kind": "single", "side": "yes", "title": "Auston Matthews 2+ points", "contracts": 25, "cost": 9.0,
              "status": "open", "result": null, "payout": null, "pnl": null, "openedAt": iso_ago(200), "settledAt": null,
              "chance": 0.48, "entryChance": 0.36, "value": 12.0, "history": history(0.36, 0.48),
              "legs": [{ "title": "Matthews 2+ points", "side": "yes", "chance": 0.48, "status": "pending", "game": game_json("gm_tor_mtl"),
                         "playerId": "pl_matthews", "playerName": "Auston Matthews", "teamId": "tm_tor",
                         "progress": { "current": 1, "target": 2, "label": "PTS" } }] },
            { "id": "pr_3", "kind": "combo", "side": "yes", "title": "Chiefs, Eagles and Dodgers all win", "contracts": 60, "cost": 7.5,
              "status": "open", "result": null, "payout": null, "pnl": null, "openedAt": iso_ago(500), "settledAt": null,
              "chance": 0.19, "entryChance": 0.125, "value": 11.4, "history": history(0.125, 0.19),
              "legs": [
                { "title": "Kansas City wins", "side": "yes", "chance": 0.41, "status": "pending", "game": game_json("gm_kc_buf"), "playerId": null, "playerName": null, "teamId": "tm_kc", "progress": null },
                { "title": "Philadelphia wins", "side": "yes", "chance": 0.83, "status": "pending", "game": game_json("gm_phi_dal"), "playerId": null, "playerName": null, "teamId": "tm_phi", "progress": null },
                { "title": "Los Angeles wins", "side": "yes", "chance": 1.0, "status": "won", "game": game_json("gm_lad_sf"), "playerId": null, "playerName": null, "teamId": "tm_lad", "progress": null }
              ] },
            { "id": "pr_7", "kind": "single", "side": "no", "title": "Jalen Hurts under 275 passing yards", "contracts": 20, "cost": 11.0,
              "status": "open", "result": null, "payout": null, "pnl": null, "openedAt": iso_ago(100), "settledAt": null,
              "chance": 0.58, "entryChance": 0.55, "value": 11.6, "history": history(0.55, 0.58),
              "legs": [{ "title": "Jalen Hurts: 275+ passing yards", "side": "no", "chance": 0.58, "status": "pending", "game": game_json("gm_phi_dal"),
                         "playerId": "pl_hurts", "playerName": "Jalen Hurts", "teamId": "tm_phi",
                         "progress": { "current": 241, "target": 275, "label": "pass yds" } }] },
            { "id": "pr_4", "kind": "single", "side": "no", "title": "Lakers to beat the Nuggets", "contracts": 30, "cost": 16.8,
              "status": "settled", "result": "won", "payout": 30, "pnl": 13.2, "openedAt": iso_ago(2000), "settledAt": iso_ago(900),
              "chance": null, "entryChance": 0.56, "value": null, "history": [], "legs": [] },
            { "id": "pr_5", "kind": "single", "side": "yes", "title": "Bills cover -3.5", "contracts": 20, "cost": 10.4,
              "status": "settled", "result": "lost", "payout": 0, "pnl": -10.4, "openedAt": iso_ago(3000), "settledAt": iso_ago(1500),
              "chance": null, "entryChance": 0.52, "value": null, "history": [], "legs": [] },
            { "id": "pr_6", "kind": "combo", "side": "yes",
              "title": "St. John's wins · Arizona St. wins · Florida St. wins · Louisville wins · Baylor wins · Providence wins · Full Game: Over 5.5 goals scored · Full Game: Over 5.5 goals scored",
              "contracts": 400, "cost": 1489.0, "status": "settled", "result": "lost", "payout": 0, "pnl": -1489.0, "openedAt": iso_ago(6000), "settledAt": iso_ago(4000),
              "chance": null, "entryChance": 0.01, "value": null, "history": [], "legs": [] }
        ]
    });
    let r = json!({ "linked": true, "record": [
        { "id": "pr_4", "kind": "single", "title": "x", "cost": 16.8, "status": "settled", "result": "won", "pnl": 13.2, "madeAt": iso_ago(2000), "settledAt": iso_ago(900), "legs": [] },
        { "id": "pr_5", "kind": "single", "title": "x", "cost": 10.4, "status": "settled", "result": "lost", "pnl": -10.4, "madeAt": iso_ago(3000), "settledAt": iso_ago(1500), "legs": [] },
        { "id": "pr_6", "kind": "combo", "title": "x", "cost": 5.0, "status": "settled", "result": "won", "pnl": 22.5, "madeAt": iso_ago(5000), "settledAt": iso_ago(4000), "legs": [] }
    ]});
    let mut record: PredictionRecord = decode(r)?;
    // Two months more, so the Record's ranges, trend and calibration have something to show.
    record.record.extend(crate::api::record::fake::entries(chrono::Utc::now()));
    Ok((decode(p)?, record))
}

fn player(name: &str, slot: &str, team: &str, pts: f64, proj: f64) -> Value {
    // A plausible breakdown that adds up to the points.
    let breakdown = match slot {
        "QB" => {
            json!([{ "statId": 3, "label": "Pass Yds", "value": 241, "points": 9.6 }, { "statId": 4, "label": "Pass TD", "value": 2, "points": 8.0 },
                       { "statId": 24, "label": "Rush Yds", "value": 32, "points": 3.2 }, { "statId": 25, "label": "Rush TD", "value": 1, "points": pts - 20.8 }])
        }
        "RB" => {
            json!([{ "statId": 24, "label": "Rush Yds", "value": 58, "points": 5.8 }, { "statId": 53, "label": "Rec", "value": 3, "points": pts - 5.8 }])
        }
        "WR" | "TE" => {
            json!([{ "statId": 53, "label": "Rec", "value": 4, "points": 2.0 }, { "statId": 42, "label": "Rec Yds", "value": 47, "points": pts - 2.0 }])
        }
        _ => json!([]),
    };
    let injury = if name == "CeeDee Lamb" { json!("QUESTIONABLE") } else { Value::Null };
    // Matched to our Players and Teams, as the server does (Stakes read these).
    let player_id = format!("pl_{}", name.rsplit(' ').next().unwrap_or(name).to_lowercase());
    json!({ "espnId": 1, "name": name, "slot": slot, "slotId": 0, "positionId": null, "starter": slot != "BE",
            "points": pts, "projected": proj, "proTeamId": null, "injury": injury, "breakdown": breakdown, "teamAbbrev": team,
            "playerId": player_id, "teamId": format!("tm_{}", team.to_lowercase()) })
}

fn league_json() -> Value {
    json!({
        "id": "fl_mock_1", "sport": "football", "provider": "espn", "name": "Sunday Scaries", "teamName": "Tua Legit",
        "enabled": true, "whoHasEnabled": true, "lastError": null, "updatedAt": iso_ago(2),
        "matchup": {
            "sport": "football", "leagueName": "Sunday Scaries", "scoringType": "H2H_POINTS", "matchupPeriod": 13, "scoringPeriod": 13,
            "asOf": iso_ago(2),
            "mine": { "teamId": 1, "name": "Tua Legit", "abbrev": "TUA", "logo": null, "record": "8-4", "score": 87.4, "projected": 118.2,
                "lineup": [ player("Jalen Hurts", "QB", "PHI", 24.6, 22.1), player("Isiah Pacheco", "RB", "KC", 9.8, 13.4),
                            player("CeeDee Lamb", "WR", "DAL", 3.1, 16.0), player("Travis Kelce", "TE", "KC", 11.2, 12.5),
                            player("Josh Allen", "BE", "BUF", 0.0, 0.0) ] },
            "opponent": { "teamId": 2, "name": "Bijan Mustard", "abbrev": "BIJ", "logo": null, "record": "7-5", "score": 76.0, "projected": 109.7,
                "lineup": [ player("Patrick Mahomes", "QB", "KC", 18.2, 21.0), player("James Cook", "RB", "BUF", 14.0, 14.2),
                            player("A.J. Brown", "WR", "PHI", 8.9, 15.1), player("Dallas Goedert", "TE", "PHI", 4.4, 8.3) ] },
            "categories": null,
            "others": [
                { "left": { "teamId": 3, "name": "Waddle Waddle", "abbrev": "WAD", "logo": null, "record": "9-3", "score": 101.3 },
                  "right": { "teamId": 4, "name": "Puka Shells", "abbrev": "PUK", "logo": null, "record": "7-5", "score": 64.9 } },
                { "left": { "teamId": 5, "name": "Kittle Me This", "abbrev": "KIT", "logo": null, "record": "5-7", "score": 70.2 },
                  "right": { "teamId": 6, "name": "Hurts Donut", "abbrev": "HUR", "logo": null, "record": "4-8", "score": 88.0 } }
            ]
        }
    })
}

/// An Available player's Big night, for the demo's league (never live: the demo's Games are its own).
fn big_nights_json() -> Value {
    json!([{
        "id": "fl_mock_1:gm_phi_dal:5001", "leagueId": "fl_mock_1", "leagueName": "Sunday Scaries", "sport": "football",
        "player": { "espnId": 5001, "name": "Rico Dowdle", "positionId": 2, "proTeamId": null, "teamAbbrev": "DAL", "injury": null,
                    "owned": 48.0, "ownedChange": 0.4, "waivers": true, "projected": null, "playerId": "pl_dowdle" },
        "game": game_json("gm_phi_dal"),
        "figures": [{ "label": "Rush yards", "value": "118", "normal": "41.2 avg" }, { "label": "Rush TD", "value": "2", "normal": "0.3 avg" },
                    { "label": "Fantasy", "value": "27.4", "normal": "10.9 proj" }]
    }])
}

pub fn fantasy() -> std::result::Result<Fantasy, Error> {
    let mut f: Fantasy = decode(json!({
        "linked": true,
        "espn": { "status": "ok", "lastError": null, "syncedAt": iso_ago(2), "movesEnabled": false },
        "sleeper": null,
        "leagues": [league_json()],
        "bigNights": big_nights_json()
    }))?;
    // The web's ESPN fixtures, read by the web's own code: an NFL and an NBA Matchup.
    f.leagues.extend(crate::api::fantasy_extras::demo::fixture_leagues());
    Ok(f)
}

pub fn fantasy_league(id: &str) -> std::result::Result<FantasyLeaguePage, Error> {
    if let Some(league) = crate::api::fantasy_extras::demo::fixture_league(id) {
        return Ok(FantasyLeaguePage { league, standings: None, leaders: None });
    }
    if id != "fl_mock_1" {
        return Err(not_found("Fantasy league"));
    }
    let row = |rank: u32, name: &str, w: u32, l: u32, pf: f64, streak: &str, mine: bool| {
        json!({
        "teamId": rank, "name": name, "abbrev": "X", "logo": null, "rank": rank, "wins": w, "losses": l, "ties": 0,
        "pointsFor": pf, "pointsAgainst": 1200.0, "streak": streak, "mine": mine })
    };
    let leader = |name: &str, team: &str, pts: f64, ft: &str, mine: bool| {
        json!({
        "espnId": 1, "name": name, "positionId": null, "proTeamId": null, "starter": true, "points": pts,
        "fantasyTeamId": 1, "fantasyTeam": ft, "mine": mine, "teamAbbrev": team })
    };
    decode(json!({
        "league": league_json(),
        "standings": { "playoffTeams": 4, "rows": [
            row(1, "Waddle Waddle", 9, 3, 1488.2, "W3", false), row(2, "Tua Legit", 8, 4, 1452.9, "W1", true),
            row(3, "Bijan Mustard", 7, 5, 1401.0, "L1", false), row(4, "Puka Shells", 7, 5, 1388.6, "W2", false),
            row(5, "Kittle Me This", 5, 7, 1302.4, "L2", false), row(6, "Hurts Donut", 4, 8, 1270.3, "L4", false) ] },
        "leaders": { "scoringPeriod": 13, "players": [
            leader("Jalen Hurts", "PHI", 24.6, "Tua Legit", true), leader("Patrick Mahomes", "KC", 18.2, "Bijan Mustard", false),
            leader("Saquon Barkley", "PHI", 17.5, "Waddle Waddle", false), leader("James Cook", "BUF", 14.0, "Bijan Mustard", false),
            leader("Travis Kelce", "KC", 11.2, "Tua Legit", true) ] }
    }))
}

/// The demo league's Available players, filtered and paged as the server would.
pub fn players(
    league_id: &str,
    query: &crate::api::actions::PlayersQuery,
) -> std::result::Result<crate::api::actions::FantasyPlayers, Error> {
    if league_id != "fl_mock_1" {
        return Err(not_found("Fantasy league"));
    }
    let all = [
        // When their Team plays next, days and Eastern hours on from the demo's Saturday.
        ("Jaxon Smith-Njigba", "SEA", "WR", 61.2, false, "12.4", "7.1"),
        ("Rico Dowdle", "DAL", "RB", 48.0, false, "10.9", "4.2"),
        ("Tucker Kraft", "GB", "TE", 39.5, true, "9.8", "5.0"),
        ("Bo Nix", "DEN", "QB", 33.1, false, "17.2", "2.9"),
        ("Jalen McMillan", "TB", "WR", 22.7, true, "8.1", "3.3"),
        ("Tyjae Spears", "TEN", "RB", 18.4, false, "7.6", "1.8"),
    ];
    // Tonight, tomorrow, and a bye.
    let next = |i: usize| {
        let (days, hour, home, against) = [
            (1, 16, true, "ARI"),
            (0, 20, false, "CHI"),
            (1, 13, true, "MIN"),
            (8, 16, false, "KC"),
            (2, 20, true, "ATL"),
            (1, 13, false, "HOU"),
        ][i];
        let day = chrono::NaiveDate::parse_from_str(SPORTS_DAY, "%Y-%m-%d").unwrap_or_default() + chrono::Duration::days(days);
        let at = day.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc() + chrono::Duration::hours(hour + 5);
        json!({ "startsAt": at.timestamp_millis(), "opponent": against, "home": home, "tbd": false })
    };
    let words: Vec<String> = query.q.split_whitespace().map(|w| w.to_lowercase()).collect();
    let finds = |name: &str, team: &str| {
        let hay: Vec<String> = format!("{name} {team}").split([' ', '-']).map(|w| w.to_lowercase()).collect();
        words.iter().all(|w| hay.iter().any(|h| h.starts_with(w.as_str())))
    };
    // Whoever's in the Matchup is on a team.
    let league = league_json();
    let mut rostered: Vec<Value> = vec![];
    for side in ["mine", "opponent"].into_iter().filter(|_| query.everyone) {
        let team = &league["matchup"][side];
        for (i, p) in team["lineup"].as_array().into_iter().flatten().enumerate() {
            let (name, pro) = (p["name"].as_str().unwrap_or_default(), p["teamAbbrev"].as_str().unwrap_or_default());
            // The one on the bench is a quarterback.
            let pos = p["slot"].as_str().filter(|s| *s != "BE").unwrap_or("QB");
            let id = i + if side == "mine" { 4000 } else { 4100 };
            if !finds(name, pro) || query.position.as_deref().is_some_and(|x| x != pos) {
                continue;
            }
            let own = 99.0 - i as f64 * 1.3;
            rostered.push(json!({ "espnId": id, "name": name, "positionId": p["positionId"], "proTeamId": null,
                "teamAbbrev": p["teamAbbrev"], "teamLogo": p["teamLogo"], "headshot": p["headshot"],
                "playerId": p["playerId"].as_str().filter(|id| entities::player_screen(id).is_ok()),
                "injury": p["injury"], "owned": own, "ownedChange": 0.0, "waivers": false, "projected": null,
                "rosteredBy": { "teamId": 1, "team": team["name"], "mine": side == "mine" },
                "cells": { "pos": pos, "own": format!("{own:.1}%"), "avg": format!("{:.1}", 19.0 - i as f64), "proj": p["projected"].as_f64().map_or("–".into(), |v| format!("{v:.1}")) } }));
        }
    }
    let free: Vec<Value> = all
        .iter()
        .enumerate()
        .filter(|(_, p)| query.position.as_deref().is_none_or(|pos| pos == p.2))
        .filter(|(_, p)| finds(p.0, p.1))
        .map(|(i, p)| {
            json!({ "espnId": 5000 + i, "name": p.0, "positionId": null, "proTeamId": null, "teamAbbrev": p.1, "injury": null,
                    "owned": p.3, "ownedChange": 0.4, "waivers": p.4, "projected": null, "stats": { "season": null, "recent": null },
                    "nextGame": next(i), "cells": { "pos": p.2, "own": format!("{}%", p.3), "avg": p.5, "proj": p.6 } })
        })
        .collect();
    let rows: Vec<Value> = rostered.into_iter().chain(free).collect();
    decode(json!({
        "provider": "espn", "sport": "football", "order": "owned", "who": if query.everyone { "all" } else { "available" }, "recentLabel": "Last 15", "perGame": false,
        "positions": [{ "label": "QB", "ids": [1] }, { "label": "RB", "ids": [2] }, { "label": "WR", "ids": [3] }, { "label": "TE", "ids": [4] }],
        "position": query.position, "span": if query.recent { "recent" } else { "season" }, "found": rows.len(),
        "tables": [{ "title": null, "sort": query.sort, "total": rows.len(),
            "columns": [{ "key": "pos", "label": "POS", "reverse": false }, { "key": "own", "label": "OWN", "reverse": false },
                        { "key": "avg", "label": "AVG", "reverse": false }, { "key": "proj", "label": "PROJ", "reverse": false }],
            "players": rows }],
        "offset": query.offset, "limit": 50, "more": false
    }))
}

/// A Game of the demo's under another id, at another time.
#[cfg(all(test, feature = "phone"))]
pub fn game_for_tests(id: &str, at: &str) -> GameSummary {
    let mut g: GameSummary = serde_json::from_value(game_json("gm_bos_nyk")).unwrap();
    (g.id, g.starts_at) = (id.into(), at.into());
    g
}
