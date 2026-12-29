//! Headless UI tests on demo data: the real views and handlers in Rune's `Runtime` (real
//! layout, no window). Layout: at every window size, on every screen, with the pane closed and
//! open, nothing reaches past the window's right edge and the title bar clears the traffic
//! lights. Interaction: panes open from the list, close with Close and Esc.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sportsline::api::accounts::{PredictionRecord, Predictions};
use sportsline::app::{Auth, Load, State, Tab};
use sportsline::config::{Config, Dev};

const SIZES: [(f32, f32); 5] = [(1280.0, 800.0), (1440.0, 900.0), (1000.0, 700.0), (1920.0, 1200.0), (800.0, 600.0)];
fn config() -> Config {
    Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() }
}

/// The whole app (spec, title bar, key handler) on demo data, headless.
fn demo(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sportsline::app::build().headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| *s = State::demo(config()));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn read<T>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> T) -> T {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.expect("update ran")
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Every drawn element ends inside the window, except inside the strips meant to scroll sideways.
fn assert_fits(rt: &Runtime<State>, width: f32, what: &str) {
    const SIDEWAYS: [&str; 3] = ["tiles", "league-row", "linescore"];
    for e in rt.elements() {
        if e.exiting || e.rect[2] <= 0.0 || SIDEWAYS.iter().any(|k| e.path.split('/').any(|p| p == *k)) {
            continue;
        }
        let right = e.rect[0] + e.rect[2];
        assert!(right <= width + 0.5, "{what}: {} ends at {right} past {width} ({:?})", e.path, e.text);
        assert!(e.rect[0] >= -0.5, "{what}: {} starts at {}", e.path, e.rect[0]);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect)
}

#[test]
fn every_screen_fits_every_window() {
    for size in SIZES {
        let mut rt = demo(size);
        for (tab, select) in [
            (Tab::Timeline, (|s: &mut State| s.select(s.tl.ordered_games().first().map(|g| g.id.clone()))) as fn(&mut State)),
            (Tab::Predictions, |s: &mut State| s.select_prediction("pr_6".into())),
            (Tab::Fantasy, |s: &mut State| s.select_matchup("fl_mock_1".into())),
        ] {
            act(&mut rt, |s| s.go(tab));
            assert_fits(&rt, size.0, &format!("{tab:?} at {size:?}"));
            act(&mut rt, select);
            assert_fits(&rt, size.0, &format!("{tab:?} with its pane at {size:?}"));
            act(&mut rt, |s| {
                s.close_pane();
            });
        }
        act(&mut rt, |s| {
            s.go(Tab::Fantasy);
            s.open_league("fl_mock_1".into());
        });
        assert_fits(&rt, size.0, &format!("a league page at {size:?}"));
    }
}

#[test]
fn the_title_bar_clears_the_traffic_lights_and_drops_the_inset_in_full_screen() {
    let mut rt = demo((1280.0, 800.0));
    // The app's own title bar: the brand starts past the traffic lights (they end near 74pt).
    let brand = rect(&rt, "brand").expect("brand");
    assert!(brand[0] > 74.0, "brand at {} under the traffic lights", brand[0]);
    rt.set_titlebar_inset(0.0); // full screen: no traffic lights
    rt.update(|_, _| {});
    rt.frame(1.0 / 60.0);
    let brand = rect(&rt, "brand").expect("brand");
    assert!((brand[0] - 14.0).abs() < 0.5, "full screen keeps a plain margin, at {}", brand[0]);
}

#[test]
fn a_long_settled_title_keeps_its_amount_on_screen() {
    let mut rt = demo((1000.0, 700.0));
    act(&mut rt, |s| s.go(Tab::Predictions));
    let row = rect(&rt, "settled-pr_6").expect("the long combo row");
    assert!(row[0] + row[2] <= 1000.0, "row ends at {}", row[0] + row[2]);
    let amount = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("settled-pr_6") && e.text.as_deref() == Some("−$1,489.00"))
        .expect("the amount is drawn");
    assert!(amount.rect[0] + amount.rect[2] <= row[0] + row[2] + 0.5);
}

#[test]
fn a_prediction_opens_beside_the_list_and_esc_closes_it() {
    let mut rt = demo((1280.0, 800.0));
    rt.click("nav-predictions");
    rt.click("pred-pr_1");
    assert!(rt.find("prediction-pane").is_some());
    assert!(rt.find("predictions-col").is_some(), "the list stays beside it");
    assert!(rt.find("cash-out").is_some(), "cash-out, from the pane");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.find("prediction-pane").is_none());
}

#[test]
fn a_matchup_opens_from_its_league_and_close_closes_it() {
    let mut rt = demo((1280.0, 800.0));
    rt.click("nav-fantasy");
    rt.click("league-fl_mock_1");
    assert!(rt.find("matchup-pane").is_some());
    assert!(rt.find("lineup-0-QB").is_some(), "both lineups, slot by slot");
    rt.click("close-pane");
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.find("matchup-pane").is_none());
}

#[test]
fn a_game_opens_from_the_scoreboard() {
    let mut rt = demo((1280.0, 800.0));
    let id = read(&mut rt, |s| s.tl.ordered_games()[0].id.clone());
    rt.click(&format!("tile-{id}"));
    assert!(rt.find("game-pane").is_some());
}

#[test]
fn a_narrow_window_shows_the_pane_alone() {
    let mut rt = demo((800.0, 600.0));
    act(&mut rt, |s| {
        s.go(Tab::Predictions);
        s.select_prediction("pr_1".into());
    });
    assert!(rt.find("predictions-col").is_none());
    let pane = rect(&rt, "prediction-pane").expect("pane");
    assert!(pane[2] > 700.0, "the pane takes the window: {}", pane[2]);
}

#[test]
fn unlinked_accounts_point_to_the_web_app() {
    let mut rt = demo((1280.0, 800.0));
    act(&mut rt, |s| {
        s.go(Tab::Predictions);
        let p: Predictions = serde_json::from_str(r#"{"linked":false,"connection":null,"predictions":[]}"#).expect("json");
        let r: PredictionRecord = serde_json::from_str(r#"{"linked":false,"record":[]}"#).expect("json");
        s.preds = Load::Ready((p, r));
    });
    assert!(rt.find("link-kalshi").is_some());
    rt.click("open-web");
    assert_eq!(rt.take_url_requests(), vec!["https://sportsline.dev/predictions".to_string()]);
}

#[test]
fn the_sign_in_screen_offers_google_and_the_demo() {
    let mut rt = demo((1000.0, 700.0));
    act(&mut rt, |s| s.signed_out(None));
    assert!(rt.find("sign-in-google").is_some());
    assert_fits(&rt, 1000.0, "sign-in");
    rt.click("try-demo");
    assert_eq!(read(&mut rt, |s| s.auth.clone()), Auth::Demo);
    assert!(rt.find("timeline-col").is_some());
}

// ---------------------------------------------------------------- Actions

fn settle(rt: &mut Runtime<State>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

#[test]
fn cash_out_is_held_to_confirm_and_a_tap_doesnt_sell() {
    let mut rt = demo((1280.0, 800.0));
    rt.click("nav-predictions");
    rt.click("pred-pr_1");
    rt.click("cash-out");
    assert!(rt.find("cash-out-sheet").is_some());
    assert!(rt.find("countdown").is_some(), "the quote's countdown");
    // A quick tap does nothing.
    rt.click("hold-confirm");
    assert!(rt.find("hold-confirm").is_some(), "still asking to hold");
    // Held past the hold time, it sells.
    let (x, y) = rt.find("hold-confirm").expect("hold key");
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    std::thread::sleep(std::time::Duration::from_millis(1000));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.find("outcome").is_some(), "sold: the outcome shows");
    // Esc: the sheet first, then the pane.
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("cash-out-sheet").is_none());
    assert!(rt.find("prediction-pane").is_some());
}

#[test]
fn a_missing_scope_points_to_the_agents_page() {
    let mut rt = demo((1280.0, 800.0));
    act(&mut rt, |s| {
        s.go(Tab::Predictions);
        s.trades = Load::Locked(sportsline::api::actions::Scope::Trade);
    });
    assert!(rt.find("scope-trade").is_some());
    rt.click("open-agents");
    assert_eq!(rt.take_url_requests(), vec!["https://sportsline.dev/agents".to_string()]);
    assert_fits(&rt, 1280.0, "scope card");
}

#[test]
fn a_drop_is_confirmed_then_sent() {
    let mut rt = demo((1280.0, 800.0));
    rt.click("nav-fantasy");
    rt.click("league-fl_mock_1");
    assert!(rt.find("roster").is_some(), "roster moves in the Matchup pane");
    rt.update(|_, tx| tx.scroll_to_y("pane-scroll", 10_000.0));
    settle(&mut rt);
    rt.click("drop-1000");
    assert!(rt.find("move-sheet").is_some());
    rt.click("move-send");
    settle(&mut rt);
    assert!(rt.find("move-done").is_some());
}

#[test]
fn available_players_claim_on_waivers_and_add_otherwise() {
    let mut rt = demo((1440.0, 900.0));
    rt.click("nav-fantasy");
    rt.click("league-fl_mock_1");
    // The race sits above the roster: scroll the pane down to ADD A PLAYER.
    let (x, y) = rt.find("pane-scroll").expect("the pane");
    rt.wheel(x, y, -600.0);
    rt.wheel_ended();
    rt.settle_all();
    rt.frame(1.0);
    rt.click("browse-players");
    assert!(rt.find("players").is_some());
    rt.click("add-5002"); // Tucker Kraft, on waivers
    let draft = read(&mut rt, |s| s.move_sheet.as_ref().map(|m| m.draft.clone()));
    assert!(matches!(draft, Some(sportsline::api::actions::MoveDraft::Claim { .. })), "{draft:?}");
    rt.click("move-cancel");
    rt.click("add-5000");
    let draft = read(&mut rt, |s| s.move_sheet.as_ref().map(|m| m.draft.clone()));
    assert!(matches!(draft, Some(sportsline::api::actions::MoveDraft::Add { drop: None, .. })), "{draft:?}");
    rt.click("drop-pick-1004"); // and drop the bench QB
    let draft = read(&mut rt, |s| s.move_sheet.as_ref().map(|m| m.draft.clone()));
    assert!(matches!(draft, Some(sportsline::api::actions::MoveDraft::Add { drop: Some(ref d), .. }) if d.espn_id == 1004), "{draft:?}");
    assert_fits(&rt, 1440.0, "players and the add sheet");
}

#[test]
fn approving_a_trade_asks_first() {
    let mut rt = demo((1280.0, 800.0));
    rt.click("nav-predictions");
    rt.click("trade-approve");
    assert!(rt.find("trade-confirm").is_some(), "Send this order to Kalshi now?");
    rt.click("trade-send");
    settle(&mut rt);
    assert!(rt.find("trade-outcome").is_some());
}

/// Old prices say so, a sold Prediction says what it made (or nothing, until that's known), and a
/// Leg settled in between isn't still to play.
#[test]
fn old_prices_sales_and_split_legs_read_true() {
    let mut rt = demo((1280.0, 800.0));
    let said = |rt: &Runtime<State>| rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
    act(&mut rt, |s| {
        sportsline::app::mixed(s);
        s.go(Tab::Predictions);
    });
    let list = said(&rt);
    assert!(list.contains("WORTH 8M AGO") && !list.contains("WORTH NOW"), "{list}");
    assert!(list.contains("SOLD") && list.contains("+$3.40"), "{list}");
    assert!(!list.contains("$0.00"), "what a sale made isn't known yet: {list}");
    act(&mut rt, |s| s.select_prediction("pr_3".into()));
    let pane = said(&rt);
    assert!(pane.contains("ODDS 8M AGO") && !pane.contains("ODDS NOW") && !pane.contains("CASH OUT NOW"), "{pane}");
    assert!(pane.contains("SETTLED IN BETWEEN") && pane.contains("SETTLED 73%"), "{pane}");
    act(&mut rt, |s| s.select_prediction("pr_4".into()));
    let pane = said(&rt);
    assert!(pane.contains("Sold") && !pane.contains("Closed out"), "{pane}");
    act(&mut rt, |s| s.select_prediction("pr_6".into()));
    assert!(said(&rt).contains("5 sold early"));
}
