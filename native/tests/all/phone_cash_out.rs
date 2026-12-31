//! Cash out on the phone, on demo data: every state on every phone and text size, the hold, and
//! the lock. What it sends is counted against the stand-in for Kalshi (docs/design/iphone-cash-out.md).

use super::*;
use sportsline::api::actions::{ActionError, CashOut, MakerQuote};
use sportsline::app::extras::CountMode;
use sportsline::cashout::Phase;
use sportsline::phone::cash_out::net::Answer;
use sportsline::phone::cash_out::sale::{Book, Found, MINUTE, Over, Sale, now};
use sportsline::phone::cash_out::{self, Held, Stage, Unlock};

const ONE: &str = "pr_1";
const COMBO: &str = "pr_3";

fn sale(id: &str, minutes: i64) -> Sale {
    serde_json::from_value(serde_json::json!({
        "viewer": "demo", "predictionId": id, "title": format!("{LONG} beat the {LONG}"), "side": "no", "combo": id == COMBO,
        "cashOutId": "co", "key": "key-1234", "quoteId": "q", "count": 12500.5, "held": 25000, "price": 0.71, "minProceeds": 8000,
        "sentAt": now() - minutes * MINUTE
    }))
    .unwrap()
}

fn record(status: &str, error: Option<&str>) -> CashOut {
    serde_json::from_value(serde_json::json!({
        "id": "co", "status": status, "kind": "single", "side": "no", "count": 12500.5, "filledCount": 9000, "avgPriceDollars": 0.71,
        "feesDollars": 129.72, "quote": null, "error": error
    }))
    .unwrap()
}

/// The clock's part, as the app runs it.
fn tick(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        cash_out::poll(s, tx);
    });
    settle(rt);
}

/// A Prediction's screen, with somewhere to keep a sale.
fn at(rt: &mut Runtime<State>, id: &str) {
    open(rt, Page::Prediction(id.into()));
    tick(rt);
}

/// A sale of `id` in this state, its sheet up.
fn show(rt: &mut Runtime<State>, id: &str, minutes: i64, stage: Stage, unlock: Unlock) {
    let mut h = Held::new(sale(id, minutes), stage);
    h.unlock = unlock;
    tap_state(rt, |s| {
        s.cash = None;
        s.phone.sales.list = vec![h];
        s.phone.sales.open = Some("co".into());
    });
}

/// The sheet is inside the screen, what's in it is inside the sheet, and its keys can be reached.
fn sheet_fits(rt: &Runtime<State>, what: &str) {
    let [_, _, width, height] = rect(rt, "root").expect("the app");
    let mut seen = 0;
    for e in rt.elements() {
        if e.exiting || e.rect[2] <= 0.0 || !e.path.split('/').any(|p| p == "cash-out-sheet") {
            continue;
        }
        assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= width + 0.5, "{what}: {} is {:?} of {width}", e.path, e.rect);
        let key = e.key.as_deref().unwrap_or_default();
        if e.path.split('/').all(|p| p != "cash-out-scroll") {
            assert!(e.rect[1] >= 0.0 && e.rect[1] + e.rect[3] <= height + 0.5, "{what}: {} is {:?} of {height}", e.path, e.rect);
        }
        let pressed = matches!(e.role, "button" | "link") && !key.is_empty();
        assert!(!pressed || e.rect[3] >= 43.5, "{what}: {key} is {:?}", e.rect);
        seen += 1;
    }
    assert!(seen > 5, "{what}: {seen} elements");
}

#[test]
fn every_state_fits_every_phone() {
    every(|rt, size, what| {
        if size.0 > 393.0 && (what.ends_with("text 1") || what.ends_with("text 1.24")) {
            return;
        }
        rt.update(|s, _| {
            for p in &mut preds(s).predictions {
                p.title = format!("{LONG} beat the {LONG}: over 224.5 points");
                (p.cost, p.contracts) = (12489.25, 25000.0);
                p.value = p.value.map(|_| 11240.75);
            }
        });
        for id in [ONE, COMBO] {
            at(rt, id);
            fits(rt, &format!("{what}, {id}"));
            assert!(rect(rt, "cash-out").expect("the key")[3] >= 44.0);
            rt.update(|s, _| cash_out::open(s, id));
            settle(rt);
            sheet_fits(rt, &format!("{what}, {id}: a price"));
            tap_state(rt, |s| s.cash_count_mode(CountMode::Custom));
            tap_state(rt, |s| s.more.cash_count = rune::TextEdit::new("12"));
            assert!(rect(rt, "cash-out-price").is_some() && rect(rt, "hold-confirm").is_none(), "{what}: 12 isn't priced");
            sheet_fits(rt, &format!("{what}, {id}: a number"));
            rt.set_keyboard_inset(300.0);
            settle(rt);
            sheet_fits(rt, &format!("{what}, {id}: the keyboard up"));
            let key = rect(rt, "cash-out-price").expect("its key");
            let screen = rect(rt, "root").expect("the app");
            assert!(key[1] + key[3] <= screen[3] * (size.1 - 300.0) / size.1 + 0.5, "{what}: {key:?} is under the keyboard");
            rt.set_keyboard_inset(0.0);
            settle(rt);
            for p in [
                Phase::Quoting,
                Phase::Moved { message: "The price moved before it sold. Nothing was sold.".into() },
                Phase::Expired,
                Phase::NoPrice,
                Phase::MissingScope(String::new()),
                Phase::Problem("Cashing out sells with a Kalshi trade key. Connect one on the Agents page.".into()),
                Phase::Problem("Kalshi isn’t trading this market right now.".into()),
            ] {
                let name = format!("{what}, {id}: {p:?}");
                tap_state(rt, |s| s.cash.as_mut().expect("the sheet").flow.phase = p);
                sheet_fits(rt, &name);
            }
            for (minutes, stage) in [
                (0, Stage::Sending),
                (1, Stage::Checking),
                (6, Stage::Checking),
                (16, Stage::Checking),
                (1, Stage::Over(Over::Record(record("filled", None)))),
                (1, Stage::Over(Over::Record(record("partial", None)))),
                (1, Stage::Over(Over::Record(record("unfilled", None)))),
                (1, Stage::Over(Over::Record(record("failed", Some("Kalshi has no record of this order, so nothing was sold."))))),
                (1, Stage::Over(Over::Nothing("The sale never reached Kalshi. Nothing was sold.".into()))),
                (1, Stage::Over(Over::NoSwitch)),
            ] {
                let name = format!("{what}, {id}: {minutes} minutes, {stage:?}");
                show(rt, id, minutes, stage, Unlock::No);
                sheet_fits(rt, &name);
                // The same sale under its Prediction's name, and among them all.
                tap_state(rt, |s| s.phone.sales.open = None);
                fits(rt, &name);
            }
            for u in [
                Unlock::Reading,
                Unlock::Cant("Sportsline has just read Kalshi a few times. Try again in a minute.".into()),
                Unlock::Shown(12499.5, now()),
                Unlock::Shown(12499.5, now() - 2 * MINUTE),
            ] {
                let name = format!("{what}, {id}: {u:?}");
                show(rt, id, 16, Stage::Checking, u);
                sheet_fits(rt, &name);
            }
            tap_state(rt, |s| (s.phone.sales.open, s.phone.sales.list) = (None, vec![]));
            rt.update(nav::back);
            slide(rt);
        }
    });
}

fn finger(rt: &mut Runtime<State>, key: &str, phase: rune::TouchPhase, time: f64) {
    let [x, y, w, h] = rect(rt, key).unwrap_or_else(|| panic!("nothing to hold: {key}"));
    rt.touch(1, phase, x + w / 2.0, y + h / 2.0, time);
    tick(rt); // the key hears of it on the next frame
}

/// This long, a frame at a time.
fn wait(rt: &mut Runtime<State>, ms: u64) {
    let since = std::time::Instant::now();
    while since.elapsed() < std::time::Duration::from_millis(ms) {
        std::thread::sleep(std::time::Duration::from_millis(16));
        tick(rt);
    }
}

/// A finger held on the key this long.
fn hold(rt: &mut Runtime<State>, ms: u64) {
    finger(rt, "hold-confirm", rune::TouchPhase::Started, 1.0);
    wait(rt, ms);
    if rect(rt, "hold-confirm").is_some() {
        finger(rt, "hold-confirm", rune::TouchPhase::Ended, 1.0 + ms as f64 / 1000.0);
    } else {
        rt.touch(1, rune::TouchPhase::Ended, 1.0, 1.0, 1.0 + ms as f64 / 1000.0);
    }
    tick(rt);
}

fn phone() -> Runtime<State> {
    demo(PHONE.0, PHONE.1, 1.0, false)
}

/// A phone nobody has switched it on for, one with no key of theirs that can sell, and the demo account Apple's reviewers
/// use: each says why, with nothing to hold and nothing kept.
#[test]
fn a_phone_that_may_not_sell_only_says_why() {
    let refused = |why: &str| Phase::Problem(why.into());
    let no_key = "Cashing out sells with a Kalshi trade key. Connect one on the Agents page.";
    let demo = "This is the demo account, so that’s switched off here.";
    for (phase, reviewer, says, key) in [
        (Phase::MissingScope(String::new()), false, "Cash out is off for this", Some("Turn on on the web")),
        (refused(no_key), false, "Cash out needs a Kalshi trade key", Some("Connect on the web")),
        (refused(demo), true, demo, None),
    ] {
        for id in [ONE, COMBO] {
            let mut rt = phone();
            let dir = tempfile::tempdir().unwrap();
            at(&mut rt, id);
            rt.state.phone.sales.book = Book::Dir(dir.path().into());
            go(&mut rt, "cash-out");
            tap_state(&mut rt, |s| {
                if reviewer {
                    // Theirs is a real sign-in, to made-up data.
                    s.auth = sportsline::app::Auth::SignedIn { from_env: true };
                    s.phone.door.is_demo = true;
                }
                s.cash.as_mut().expect("the sheet").flow.phase = phase.clone();
            });
            assert!(said(&rt).contains(says), "{}", said(&rt));
            let way_on = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("agents-page"))
                .map(|e| e.label.unwrap_or_default());
            assert_eq!(way_on.as_deref(), key);
            assert!(!reviewer || !said(&rt).contains("Try again"), "{}", said(&rt));
            assert!(rect(&rt, "hold-confirm").is_none() && rect(&rt, "cash-out-price").is_none());
            sheet_fits(&rt, says);
            // What was offered a moment ago can't be held either.
            rt.update(cash_out::press);
            wait(&mut rt, 1200);
            assert!(rt.state.cash.is_some() && rt.state.phone.sales.list.is_empty());
            assert!(!dir.path().join("sales.json").exists());
        }
    }
}

#[test]
fn only_a_whole_hold_sells() {
    let mut rt = phone();
    let dir = tempfile::tempdir().unwrap();
    at(&mut rt, ONE);
    rt.state.phone.sales.book = Book::Dir(dir.path().into());
    go(&mut rt, "cash-out");
    let kept = || std::fs::read_to_string(dir.path().join("sales.json")).unwrap_or_default();
    // A tap, and a hold let go early.
    tap(&mut rt, "hold-confirm");
    tick(&mut rt);
    hold(&mut rt, 500);
    assert!(rt.state.cash.is_some() && rt.state.phone.sales.list.is_empty() && kept().is_empty());
    // Off the key partway.
    finger(&mut rt, "hold-confirm", rune::TouchPhase::Started, 3.0);
    rt.touch(1, rune::TouchPhase::Moved, 200.0, 300.0, 3.2);
    wait(&mut rt, 1000);
    rt.touch(1, rune::TouchPhase::Ended, 200.0, 300.0, 4.3);
    tick(&mut rt);
    assert!(rt.state.phone.sales.list.is_empty() && kept().is_empty());
    // Off the key while the app was stuck: it hears of that only after.
    finger(&mut rt, "hold-confirm", rune::TouchPhase::Started, 5.0);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    rt.touch(1, rune::TouchPhase::Ended, 200.0, 300.0, 6.2);
    tick(&mut rt);
    assert!(rt.state.phone.sales.list.is_empty() && kept().is_empty());
    // All the way.
    hold(&mut rt, 1000);
    assert!(rt.state.cash.is_none());
    assert!(matches!(&rt.state.phone.sales.list[0].stage, Stage::Over(Over::Record(c)) if c.status == "filled"));
    assert!(kept().contains("co_demo"), "it was written down");
    assert!(said(&rt).contains("40 contracts at 71¢"));
    tap(&mut rt, "cash-out-done");
    assert!(rt.state.phone.sales.list.is_empty() && !kept().contains("co_demo"), "read, so put away");
}

#[test]
fn a_sale_that_cant_be_saved_isnt_sent() {
    let mut rt = phone();
    at(&mut rt, ONE);
    rt.state.phone.sales.book = Book::Closed;
    go(&mut rt, "cash-out");
    hold(&mut rt, 1000);
    assert!(rt.state.phone.sales.list.is_empty() && rt.state.phone.sales.open.is_none());
    assert!(said(&rt).contains("couldn’t save the sale, so it wasn’t sent"), "{}", said(&rt));
}

#[test]
fn a_new_price_needs_a_new_hold() {
    let mut rt = phone();
    at(&mut rt, COMBO);
    go(&mut rt, "cash-out");
    rt.update(|s, _| {
        let sheet = s.cash.as_mut().expect("the sheet");
        let Phase::Asking { quote, .. } = &mut sheet.flow.phase else { panic!("a Combo") };
        *quote = Some(MakerQuote { id: "a".into(), price: 0.19, gross: 11.4, fees: 0.8, net: 10.6 });
    });
    settle(&mut rt);
    finger(&mut rt, "hold-confirm", rune::TouchPhase::Started, 1.0);
    tick(&mut rt);
    rt.update(|s, _| {
        let Phase::Asking { quote: Some(q), .. } = &mut s.cash.as_mut().expect("the sheet").flow.phase else { panic!("a quote") };
        (q.id, q.price) = ("b".into(), 0.18);
    });
    tick(&mut rt);
    wait(&mut rt, 1000);
    assert!(rt.state.phone.sales.list.is_empty() && rt.state.cash.is_some(), "still holding, but for a price that's gone");
}

/// VoiceOver can't hold: its press asks, and "Yes" sells.
#[test]
fn voice_over_is_asked_once_more() {
    let mut rt = phone();
    at(&mut rt, ONE);
    go(&mut rt, "cash-out");
    assert!(rt.accessibility_action("hold-confirm", rune::a11y::Action::Click, None), "it can be pressed");
    settle(&mut rt);
    assert!(rt.state.phone.sales.asking && rt.state.phone.sales.list.is_empty(), "the first press only asks");
    assert!(said(&rt).contains("Sell 40 contracts at 71¢?"));
    rt.accessibility_action("hold-no", rune::a11y::Action::Click, None);
    settle(&mut rt);
    assert!(!rt.state.phone.sales.asking && rt.state.phone.sales.list.is_empty());
    rt.accessibility_action("hold-confirm", rune::a11y::Action::Click, None);
    settle(&mut rt);
    rt.accessibility_action("hold-yes", rune::a11y::Action::Click, None);
    settle(&mut rt);
    assert_eq!(rt.state.phone.sales.list.len(), 1);
}

#[test]
fn coming_back_asks_for_the_price_again() {
    let mut rt = phone();
    at(&mut rt, ONE);
    go(&mut rt, "cash-out");
    let id = |s: &State| match &s.cash.as_ref().expect("the sheet").flow.phase {
        Phase::Single { expires, .. } => *expires,
        p => panic!("{p:?}"),
    };
    let before = id(&rt.state);
    finger(&mut rt, "hold-confirm", rune::TouchPhase::Started, 1.0);
    rt.update(|s, _| cash_out::on_visibility(s, false));
    wait(&mut rt, 1100);
    assert!(rt.state.phone.sales.list.is_empty(), "nothing sells behind another app");
    rt.update(|s, _| cash_out::on_visibility(s, true));
    tick(&mut rt);
    assert!(id(&rt.state) > before, "asked again");
    assert!(rt.state.phone.sales.list.is_empty(), "and that hold is over");
}

#[test]
fn an_unsettled_sale_locks_its_prediction_and_no_other() {
    let mut rt = phone();
    at(&mut rt, ONE);
    show(&mut rt, ONE, 6, Stage::Checking, Unlock::No);
    tap(&mut rt, "cash-out-close");
    assert!(rect(&rt, "cash-out").is_none() && rect(&rt, "cash-out-checking").is_some());
    go(&mut rt, "cash-out-checking");
    assert!(rt.state.cash.is_none() && rt.state.phone.sales.open.is_some());
    assert!(said(&rt).contains("check and unlock it in 9 minutes") && rect(&rt, "check-and-unlock").is_none(), "{}", said(&rt));
    // Not by asking early, nor by anything but its record or the hold.
    rt.update(|s, _| cash_out::check_and_unlock(s));
    tick(&mut rt);
    assert!(rt.state.phone.sales.list[0].locks() && rt.state.phone.sales.list[0].unlock == Unlock::No);
    tap(&mut rt, "cash-out-close");
    assert_eq!(rt.state.phone.sales.list.len(), 1, "closing its sheet doesn't put it away");
    rt.update(nav::back);
    slide(&mut rt);
    at(&mut rt, "pr_2");
    assert!(rect(&rt, "cash-out").is_some(), "the others aren't locked");
    // Another Viewer signed in here isn't shown it.
    rt.state.phone.sales.viewer = Some("another".into());
    assert!(rt.state.phone.sales.lock(ONE).is_none());
}

#[test]
fn only_the_hold_unlocks_and_only_with_a_fresh_position() {
    let mut rt = phone();
    at(&mut rt, ONE);
    show(&mut rt, ONE, 14, Stage::Checking, Unlock::Shown(20.0, now()));
    assert!(rect(&rt, "hold-confirm").is_none(), "14 minutes");
    show(&mut rt, ONE, 16, Stage::Checking, Unlock::Shown(20.0, now() - 61_000));
    assert!(rect(&rt, "hold-confirm").is_none(), "a position a minute old");
    show(&mut rt, ONE, 16, Stage::Checking, Unlock::Shown(20.0, now()));
    tap(&mut rt, "hold-confirm");
    hold(&mut rt, 400);
    assert!(rt.state.phone.sales.list[0].locks());
    hold(&mut rt, 1000);
    assert!(!rt.state.phone.sales.list[0].locks() && rt.state.phone.sales.list[0].sale.unlocked_at.is_some());
    assert!(matches!(rt.state.cash.as_ref().expect("a new price").flow.phase, Phase::Single { .. }), "it starts over, and sells nothing");
    assert_eq!(rt.state.phone.sales.list.len(), 1, "its record is still read for a day");
}

#[test]
fn a_position_that_cant_be_read_stays_locked() {
    let mut rt = phone();
    at(&mut rt, ONE);
    show(&mut rt, ONE, 16, Stage::Checking, Unlock::No);
    // The demo reads no record, then no Kalshi.
    tap(&mut rt, "check-and-unlock");
    assert!(matches!(rt.state.phone.sales.list[0].unlock, Unlock::Cant(_)));
    assert!(said(&rt).to_lowercase().contains("still locked") && rect(&rt, "hold-confirm").is_none());
}

#[test]
fn an_outcome_is_said_wherever_the_viewer_is_and_kept_until_its_read() {
    let mut rt = phone();
    at(&mut rt, ONE);
    show(&mut rt, ONE, 3, Stage::Checking, Unlock::No);
    tap_state(&mut rt, |s| s.phone.sales.open = None);
    rt.update(|s, tx| {
        nav::home(s, tx);
        cash_out::apply(s, Answer::Read { id: "co".into(), found: Found::Record(record("partial", None)) });
    });
    slide(&mut rt);
    assert!(rt.state.notice.as_ref().expect("said").text.starts_with("Partly sold."));
    assert!(!rt.state.phone.sales.list[0].locks());
    // The app opened again before it was read: its row says it, and nothing comes over the screen.
    rt.update(|s, _| {
        s.notice = None;
        let kept = s.phone.sales.list[0].sale.clone();
        s.phone.sales.list = vec![Held::new(kept, Stage::Checking)];
        cash_out::apply(s, Answer::Read { id: "co".into(), found: Found::Record(record("partial", None)) });
        assert!(s.notice.is_none());
    });
    open(&mut rt, Page::Predictions);
    go(&mut rt, "sale-co");
    assert!(rect(&rt, "sale-outcome").is_some());
    tap(&mut rt, "cash-out-done");
    assert!(rt.state.phone.sales.list.is_empty() && rect(&rt, "sales").is_none());
}

/// An answer to a sale whose record is already being read, or to a price asked for by a sheet
/// since closed, changes nothing.
#[test]
fn late_answers_change_nothing() {
    let mut rt = phone();
    at(&mut rt, ONE);
    show(&mut rt, ONE, 3, Stage::Checking, Unlock::No);
    let e = ActionError::MissingScope { scope: sportsline::api::actions::Scope::Trade, message: String::new() };
    rt.update(|s, _| {
        cash_out::apply(s, Answer::Sent { id: "co".into(), result: Err(e), lost: false });
    });
    assert!(rt.state.phone.sales.list[0].locks());
    tap_state(&mut rt, |s| (s.phone.sales.open, s.phone.sales.list) = (None, vec![]));
    rt.update(|s, _| cash_out::open(s, ONE));
    let phase = |s: &State| s.cash.as_ref().expect("the sheet").flow.phase.clone();
    let before = phase(&rt.state);
    rt.update(|s, _| {
        s.apply(Response::Quoted("another sheet's".into(), Err(ActionError::Unauthorized)));
        s.apply(Response::CashOutStatus(Ok(record("filled", None))));
    });
    assert_eq!(phase(&rt.state), before);
}

/// Signing out and in again isn't a way round the lock, and the demo doesn't touch what's kept.
#[test]
fn signing_out_keeps_an_unsettled_sale_locked() {
    let mut rt = phone();
    let dir = tempfile::tempdir().unwrap();
    let book = Book::Dir(dir.path().into());
    let theirs = Sale { viewer: "v1".into(), ..sale(ONE, 3) };
    book.write(std::slice::from_ref(&theirs)).unwrap();
    rt.update(|s, _| {
        cash_out::signed_out(s);
        cash_out::load(s, book.clone());
        s.phone.sales.signed_in("v1");
    });
    assert!(rt.state.phone.sales.lock(ONE).is_some());
    rt.update(|s, _| cash_out::signed_out(s));
    assert!(rt.state.phone.sales.lock(ONE).is_none(), "no one is signed in");
    // The demo sells one meanwhile.
    at(&mut rt, ONE);
    assert!(rt.state.phone.sales.lock(ONE).is_none());
    go(&mut rt, "cash-out");
    hold(&mut rt, 1000);
    assert_eq!(rt.state.phone.sales.list.len(), 2);
    assert_eq!(book.read().unwrap(), vec![theirs.clone()]);
    rt.update(|s, _| {
        cash_out::signed_out(s);
        s.phone.sales.signed_in("v1");
    });
    assert!(rt.state.phone.sales.lock(ONE).is_some(), "still locked");
    assert_eq!(rt.state.phone.sales.list.len(), 1);
    assert_eq!(book.read().unwrap(), vec![theirs]);
}

/// What was kept is read again when the app opens; a file that can't be is said, not ignored.
#[test]
fn a_kept_sale_locks_again_after_a_restart() {
    let mut rt = phone();
    let dir = tempfile::tempdir().unwrap();
    let book = Book::Dir(dir.path().into());
    book.write(&[sale(ONE, 30)]).unwrap();
    rt.update(|s, _| cash_out::load(s, book.clone()));
    at(&mut rt, ONE);
    assert!(rect(&rt, "cash-out-checking").is_some(), "half an hour and a restart don't unlock it");
    std::fs::write(dir.path().join("sales.json"), "{").unwrap();
    rt.update(|s, _| cash_out::load(s, book));
    assert!(rt.state.notice.as_ref().expect("said").text.contains("Check Kalshi"));
}

/// Nothing else happens as a price runs out: that alone takes it and its hold off the screen.
#[test]
fn a_price_that_runs_out_comes_off_the_screen() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    at(&mut rt, ONE);
    tap_state(&mut rt, |s| cash_out::open(s, ONE));
    for _ in 0..200 {
        if rect(&rt, "hold-confirm").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        slide(&mut rt);
    }
    assert!(rect(&rt, "hold-confirm").is_some(), "a price to hold for");
    rt.update(|s, _| {
        if let Some(Phase::Single { expires, .. }) = s.cash.as_mut().map(|c| &mut c.flow.phase) {
            *expires = chrono::Utc::now() - chrono::Duration::seconds(1);
        }
    });
    let mut said = false;
    rt.update(|s, tx| said = s.tick_cash_out(std::time::Instant::now(), tx));
    assert!(said, "the screen is told to draw again");
    settle(&mut rt);
    assert!(rect(&rt, "hold-confirm").is_none() && rect(&rt, "cash-out-expired").is_some());
}
