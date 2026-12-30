//! What only the phone asks: a pull that reads the service, a past day filling in, Kalshi's own
//! pages and the two settings; and each of them on a server that hasn't got it.

use sportsline::api::actions::ActionError;
use sportsline::api::entity::EntityAnswer;
use sportsline::api::{Error, TimelinePage};
use sportsline::backend::Backend;
use sportsline::live::Conn;
use sportsline::phone::ask::{self, Ensured, Links, Patch, PhoneAnswer, Service};

use super::*;

/// The demo's data, with nobody answering: each answer is given by hand.
fn alone(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.backend = Backend::None);
}

fn answer(rt: &mut Runtime<State>, a: PhoneAnswer) {
    tap_state(rt, |s| {
        s.apply(Response::Phone(a));
    });
}

fn missing(status: u16) -> ActionError {
    ActionError::Refused { status, code: "not_found".into(), message: "No such endpoint".into() }
}

fn limited(wait: u64) -> ActionError {
    ActionError::RateLimited { message: "Too many".into(), retry_after: Some(wait) }
}

#[test]
fn a_pull_reads_the_service_then_what_it_said() {
    for (page, service, list) in
        [(Page::Predictions, Service::Kalshi, "open-predictions"), (Page::Fantasy, Service::Fantasy, "league-list")]
    {
        let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
        open(&mut rt, page);
        alone(&mut rt);
        let rereading = |s: &State| if service == Service::Kalshi { s.more.rereading } else { None };
        tap_state(&mut rt, nav::refresh);
        assert!(rt.state.phone.ask.reading(service) && rect(&rt, "refreshing").is_some() && rect(&rt, list).is_some());
        assert_eq!(rereading(&rt.state), None, "nothing stored is read before the service answers");
        answer(&mut rt, PhoneAnswer::Synced(service, Ok(())));
        assert!(!rt.state.phone.ask.reading(service) && rect(&rt, "refreshing").is_some(), "now what's stored");
        if service == Service::Kalshi {
            assert_eq!(rereading(&rt.state), Some(true));
        }
        assert!(rt.state.notice.is_none() && rect(&rt, list).is_some());
    }
}

/// Over the limit: what's stored is read, nothing is said, and it goes again after the wait.
#[test]
fn a_pull_over_the_limit_is_quiet_and_goes_again() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Predictions);
    alone(&mut rt);
    rt.update(|s, _| s.conn = Conn::Live);
    tap_state(&mut rt, nav::refresh);
    answer(&mut rt, PhoneAnswer::Synced(Service::Kalshi, Err(limited(1))));
    assert!(rt.state.notice.is_none() && rect(&rt, "open-predictions").is_some());
    assert_eq!(rt.state.more.rereading, Some(true));
    tap_state(&mut rt, |s| s.more.rereading = None);
    // Another pull inside the wait doesn't ask the service.
    tap_state(&mut rt, nav::refresh);
    assert!(!rt.state.phone.ask.reading(Service::Kalshi));
    assert_eq!(rt.state.more.rereading, Some(true));
    tap_state(&mut rt, |s| s.more.rereading = None);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    slide(&mut rt);
    assert!(!rt.state.phone.ask.reading(Service::Kalshi), "nothing shows that it went again");
    answer(&mut rt, PhoneAnswer::Synced(Service::Kalshi, Ok(())));
    assert_eq!(rt.state.more.rereading, Some(false), "read again, and a failure would go unsaid");
    assert!(rt.state.notice.is_none());
}

/// A service that didn't answer says so; a server without the address reads what's stored.
#[test]
fn a_pull_that_cant_reach_the_service() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Fantasy);
    alone(&mut rt);
    tap_state(&mut rt, nav::refresh);
    let why = "ESPN didn’t answer. Try again in a minute.";
    answer(
        &mut rt,
        PhoneAnswer::Synced(Service::Fantasy, Err(ActionError::Refused { status: 400, code: "invalid_input".into(), message: why.into() })),
    );
    assert_eq!(rt.state.notice.take().map(|n| n.text).as_deref(), Some(why));
    assert!(rect(&rt, "league-list").is_some());
    for status in [404, 405] {
        rt.update(|s, _| s.phone.ask.look_again());
        tap_state(&mut rt, nav::refresh);
        assert!(rt.state.phone.ask.reading(Service::Fantasy));
        answer(&mut rt, PhoneAnswer::Synced(Service::Fantasy, Err(missing(status))));
        assert!(rt.state.notice.is_none() && rect(&rt, "league-list").is_some());
        tap_state(&mut rt, nav::refresh);
        assert!(!rt.state.phone.ask.reading(Service::Fantasy), "it isn't asked again");
    }
}

#[test]
fn settings_show_only_where_they_can_be_saved() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    alone(&mut rt);
    let keys = [(Page::Predictions, Service::Kalshi, "change-display"), (Page::Fantasy, Service::Fantasy, "leagues-edit")];
    for (page, service, key) in keys {
        open(&mut rt, page);
        assert!(rect(&rt, key).is_none(), "not until the server says it can");
        answer(&mut rt, PhoneAnswer::CanSave(service, Some(false)));
        assert!(rect(&rt, key).is_none());
        answer(&mut rt, PhoneAnswer::CanSave(service, Some(true)));
        assert!(rect(&rt, key).is_some());
    }
}

fn shown_percent(rt: &Runtime<State>) -> bool {
    let p = rt.elements().into_iter().rfind(|e| e.key.as_deref() == Some("portfolio")).expect("the portfolio").path;
    rt.elements().into_iter().filter(|e| e.path.starts_with(&p)).filter_map(|e| e.text).any(|t| t.ends_with('%'))
}

#[test]
fn profit_and_loss_as_a_percent() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Predictions);
    assert!(rect(&rt, "change-display").is_some());
    alone(&mut rt);
    assert!(!shown_percent(&rt));
    go(&mut rt, "change-display-1");
    assert!(shown_percent(&rt), "at once");
    // Changed back and forth while it saves: only the last is sent after.
    go(&mut rt, "change-display-0");
    go(&mut rt, "change-display-1");
    answer(&mut rt, PhoneAnswer::DisplaySaved { percent: true, result: Ok(()) });
    assert!(shown_percent(&rt) && rt.state.notice.is_none());
    // One that can't be saved goes back to what the account has.
    go(&mut rt, "change-display-0");
    assert!(!shown_percent(&rt));
    answer(&mut rt, PhoneAnswer::DisplaySaved { percent: false, result: Err(limited(9)) });
    assert!(shown_percent(&rt) && rt.state.notice.take().is_some());
}

fn order(s: &State) -> Vec<String> {
    s.fantasy.ready().expect("leagues").leagues.iter().map(|l| l.id.clone()).collect()
}

fn read_leagues(rt: &mut Runtime<State>, was: &sportsline::api::accounts::Fantasy) {
    let was = was.clone();
    tap_state(rt, |s| {
        s.apply(Response::Fantasy(Ok(was)));
    });
}

/// A finger carries a league by its grip: the page stays, the others make room, and the order is
/// kept through a read that began before it was saved.
#[test]
fn leagues_are_put_in_order_by_the_grip() {
    for size in [1.0, 1.24] {
        let mut rt = demo(PHONE.0, PHONE.1, size, false);
        open(&mut rt, Page::Fantasy);
        go(&mut rt, "leagues-edit");
        alone(&mut rt);
        let was = rt.state.fantasy.ready().expect("leagues").clone();
        let ids = order(&rt.state);
        rt.update(|_, tx| tx.scroll_into_view("league-edit"));
        settle(&mut rt);
        let grip = rect(&rt, &format!("grip-{}", ids[0])).expect("a grip");
        let next = rect(&rt, &format!("grip-{}", ids[1])).expect("another");
        let top = rect(&rt, "leagues").expect("the list")[1];
        let at = (grip[0] + 20.0, grip[1] + 20.0);
        fantasy::drag(&mut rt, at, (at.0, at.1 + next[1] - grip[1]));
        assert_eq!(rect(&rt, "leagues").expect("the list")[1], top, "the page stays");
        let mut now = ids.clone();
        now.swap(0, 1);
        assert_eq!(order(&rt.state), now);
        read_leagues(&mut rt, &was);
        assert_eq!(order(&rt.state), now, "an answer from before it was saved");
        answer(&mut rt, PhoneAnswer::LeaguesSaved(Ok(())));
        read_leagues(&mut rt, &was);
        assert_eq!(order(&rt.state), now);
        // Refused: what the server has comes back.
        tap_state(&mut rt, |s| ask::set_league(s, &ids[0], Some(false), None));
        assert!(!rt.state.fantasy.ready().expect("leagues").leagues[1].enabled);
        answer(&mut rt, PhoneAnswer::LeaguesSaved(Err(limited(9))));
        read_leagues(&mut rt, &was);
        assert!(order(&rt.state) == ids && rt.state.notice.is_some());
        assert!(rt.state.fantasy.ready().expect("leagues").leagues[0].enabled);
    }
}

#[test]
fn a_league_is_hidden_and_offers_who_has() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    open(&mut rt, Page::Fantasy);
    go(&mut rt, "leagues-edit");
    let id = order(&rt.state)[0].clone();
    let league = |s: &State| s.fantasy.ready().expect("leagues").leagues.iter().find(|l| l.id == id).expect("it").clone();
    go(&mut rt, &format!("show-{id}"));
    assert!(!league(&rt.state).enabled);
    go(&mut rt, &format!("show-{id}"));
    assert!(league(&rt.state).enabled);
    go(&mut rt, "leagues-edit");
    open(&mut rt, Page::League(id.clone()));
    let was = league(&rt.state).who_has_enabled;
    go(&mut rt, "league-tab-league");
    go(&mut rt, "who-has-switch");
    assert_eq!(league(&rt.state).who_has_enabled, !was);
    assert!(Patch::default().is_empty());
}

#[test]
fn a_prediction_opens_its_own_page_on_kalshi() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    alone(&mut rt);
    let combo = preds(&mut rt.state).predictions.iter().find(|p| p.kind == "combo" && p.legs.len() > 1).expect("a combo").clone();
    rt.update(|s, _| {
        for p in &mut preds(s).predictions {
            for (i, l) in p.legs.iter_mut().enumerate() {
                l.event_ticker = Some(format!("EV-{i}"));
            }
        }
    });
    let page = "https://kalshi.com/markets/kxnba/x".to_string();
    let links = |market: Option<&String>| Links {
        market: market.cloned(),
        portfolio: ask::PORTFOLIO.into(),
        legs: [("EV-0".to_string(), page.clone()), ("EV-1".into(), "https://example.org/".into())].into(),
    };
    open(&mut rt, Page::Prediction("pr_1".into()));
    assert!(rect(&rt, "open-kalshi").is_some());
    assert_eq!(ask::market(&rt.state, "pr_1"), ask::PORTFOLIO, "until it's known");
    answer(&mut rt, PhoneAnswer::Links("pr_1".into(), Ok(links(Some(&page)))));
    assert_eq!(ask::market(&rt.state, "pr_1"), page);
    assert!(rect(&rt, "leg-kalshi-0").is_none(), "a single's is the key at the top");
    rt.update(nav::back);
    slide(&mut rt);
    open(&mut rt, Page::Prediction(combo.id.clone()));
    answer(&mut rt, PhoneAnswer::Links(combo.id.clone(), Ok(links(None))));
    assert_eq!(ask::market(&rt.state, &combo.id), ask::PORTFOLIO);
    for i in [1, 0] {
        tap_state(&mut rt, |s| s.phone.predictions.open_leg = Some((combo.id.clone(), i)));
        assert_eq!(rect(&rt, &format!("leg-kalshi-{i}")).is_some(), i == 0, "only Kalshi's own pages");
    }
    fits(&rt, "a combo's Legs");
    // A server that can't say: the portfolio, and nothing said.
    let gone = Error::Api { status: 404, code: "not_found".into(), message: "No such endpoint".into() };
    answer(&mut rt, PhoneAnswer::Links(combo.id.clone(), Err(gone)));
    assert_eq!(ask::market(&rt.state, &combo.id), ask::PORTFOLIO);
    assert!(rect(&rt, "leg-kalshi-0").is_none() && rt.state.notice.is_none());
}

/// A past day nobody has opened: it loads, then fills in under what's shown.
#[test]
fn a_past_day_fills_in() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    let (items, games) = (rt.state.tl.items.values().cloned().collect::<Vec<_>>(), rt.state.tl.games.values().cloned().collect::<Vec<_>>());
    let day = sportsline::timeline::shift_day(&rt.state.view.today, -5).expect("a day");
    alone(&mut rt);
    tap_state(&mut rt, |s| s.select_day(Some(day.clone())));
    slide(&mut rt);
    let query = rt.state.query.clone().expect("a query");
    let page = |n: usize| TimelinePage {
        scope: None,
        cursor: None,
        follows: String::new(),
        sports_day: day.clone(),
        items: items.iter().take(n).cloned().map(|i| sportsline::api::TimelineItem { sports_day: day.clone(), ..i }).collect(),
        next_before: None,
        setup: None,
        has_stakes: false,
        has_outlook: false,
    };
    let on: Vec<_> = games.iter().cloned().map(|g| sportsline::api::GameSummary { sports_day: day.clone(), ..g }).collect();
    let none = Response::Day { query: query.clone(), day: day.clone(), result: Ok((page(0), vec![])) };
    tap_state(&mut rt, |s| {
        s.apply(none);
    });
    assert!(said(&rt).contains("Loading…"), "the server is still getting it");
    answer(&mut rt, PhoneAnswer::Ensured { day: day.clone(), result: Ok(Ensured { games: 3, loading: true }) });
    assert!(rt.state.phone.ask.filling());
    answer(&mut rt, PhoneAnswer::Again { query: query.clone(), day: day.clone(), result: Ok((page(2), on.clone())) });
    assert_eq!((rt.state.tl.items.len(), rt.state.tl.games.len()), (2, on.len()));
    answer(&mut rt, PhoneAnswer::Again { query: query.clone(), day: day.clone(), result: Err(Error::Transport("offline".into())) });
    assert!(rt.state.tl.items.len() == 2 && rt.state.error.is_none(), "what's shown stays");
    // Another day's answer isn't this one's.
    tap_state(&mut rt, |s| s.select_day(None));
    slide(&mut rt);
    let had = rt.state.tl.items.len();
    answer(&mut rt, PhoneAnswer::Again { query: query.clone(), day: day.clone(), result: Ok((page(3), on)) });
    assert!(rt.state.tl.items.len() == had && !rt.state.phone.ask.filling());
    // A server without it: the day as it's stored, and nothing said.
    tap_state(&mut rt, |s| s.select_day(Some(day.clone())));
    slide(&mut rt);
    let none = Response::Day { query, day: day.clone(), result: Ok((page(0), vec![])) };
    tap_state(&mut rt, |s| {
        s.apply(none);
    });
    answer(&mut rt, PhoneAnswer::Ensured { day, result: Err(missing(404)) });
    assert!(said(&rt).contains("Nothing on this Sports Day.") && rt.state.notice.is_none());
}

fn kalshi_synced(rt: &Runtime<State>) -> bool {
    rt.state.phone.ask.busy()
}

/// The demo's lists as read again, with a Prediction made somewhere else in them.
fn with_one_more(rt: &Runtime<State>) -> Response {
    let (mut p, r) = rt.state.preds.ready().expect("read").clone();
    let mut new = p.predictions.iter().find(|p| p.status == "open").expect("an open one").clone();
    (new.id, new.title) = ("pr_new".into(), "Made on Kalshi".into());
    p.predictions.insert(0, new);
    Response::Predictions(Ok((p, r)))
}

/// The day shown, read again, with Stakes on its first Play.
fn riding(rt: &mut Runtime<State>) -> (PhoneAnswer, String) {
    let demo = demo(PHONE.0, PHONE.1, 1.0, false);
    let theirs = demo.state.tl.items.values().find_map(|i| i.stakes.clone().flatten()).expect("a Stake in the demo");
    // (A Scope may have no Play today: then one of the demo's.)
    if rt.state.tl.items.is_empty() {
        let i = demo.state.tl.items.values().next().expect("a Play").clone();
        rt.update(|s, _| {
            s.tl.items.insert(i.id.clone(), i);
        });
    }
    let id = rt.state.tl.ordered()[0].id.clone();
    rt.update(|s, _| s.tl.items.get_mut(&id).expect("held").stakes = Some(None));
    let s = &rt.state;
    let stakes = serde_json::json!({ "hasStakes": true, "items": [{ "id": id, "stakes": serde_json::to_value(&theirs).unwrap() }] });
    let page = TimelinePage { items: vec![], has_stakes: true, ..page(s) };
    let query = s.query.clone().expect("a Scope");
    let games = s.tl.games.values().cloned().collect();
    let day = s.view.sports_day().to_string();
    (PhoneAnswer::Shown { query, day, result: Ok((page, games, vec![serde_json::from_value(stakes).unwrap()])) }, id)
}

fn page(s: &State) -> TimelinePage {
    serde_json::from_value(serde_json::json!({
        "sportsDay": s.view.sports_day(), "follows": "", "scope": s.scope, "setup": null, "cursor": 1, "hasStakes": true, "items": [], "nextBefore": null
    }))
    .expect("a page")
}

/// Every Scope, a Game and a Play: one pull has the server read Kalshi and Fantasy, then what it
/// stored, then the Stakes. The light stays until all of it is in.
#[test]
fn a_pull_anywhere_refreshes_everything() {
    let (game, play) = {
        let rt = demo(PHONE.0, PHONE.1, 1.0, false);
        let i = rt.state.tl.items.values().find(|i| i.side.is_some()).expect("a Play");
        (i.game_id.clone(), i.id.clone())
    };
    for at in ["following", "all", "predictions", "fantasy", "a Game", "a Play"] {
        let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
        match at {
            "a Game" => open(&mut rt, Page::Game(game.clone())),
            "a Play" => open(&mut rt, Page::Play(play.clone())),
            _ => tap_state(&mut rt, |s| s.select_scope(at)),
        }
        tap_state(&mut rt, |s| {
            if s.preds.ready().is_none() {
                s.load_predictions();
            }
            if s.fantasy.ready().is_none() {
                s.load_fantasy();
            }
        });
        alone(&mut rt);
        tap_state(&mut rt, nav::refresh);
        let light = |rt: &Runtime<State>| rect(rt, "refreshing").is_some();
        assert!(kalshi_synced(&rt) && light(&rt), "{at}");
        let (query, day) = (rt.state.query.clone().unwrap(), rt.state.view.sports_day().to_string());
        if rt.state.page_loading {
            let games = rt.state.tl.games.values().cloned().collect();
            let items = rt.state.tl.items.values().cloned().collect();
            let page = TimelinePage { items, ..page(&rt.state) };
            tap_state(&mut rt, |s| {
                s.apply(Response::Day { query, day, result: Ok((page, games)) });
            });
        }
        assert!(light(&rt), "{at}: the Plays are in, what's riding on them isn't");
        answer(&mut rt, PhoneAnswer::Synced(Service::Kalshi, Ok(())));
        assert_eq!(rt.state.more.rereading, Some(true), "{at}");
        let lists = with_one_more(&rt);
        tap_state(&mut rt, |s| {
            s.apply(lists);
        });
        assert!(light(&rt), "{at}: Fantasy isn't in");
        answer(&mut rt, PhoneAnswer::Synced(Service::Fantasy, Ok(())));
        let all = rt.state.fantasy.ready().expect("read").clone();
        tap_state(&mut rt, |s| {
            s.apply(Response::Fantasy(Ok(all)));
        });
        assert!(light(&rt), "{at}: the Stakes aren't in");
        let (shown, id) = riding(&mut rt);
        answer(&mut rt, shown);
        assert!(rt.state.tl.items[&id].stakes.clone().flatten().is_some(), "{at}: the Play has its Stake");
        if at.starts_with("a ") {
            assert!(light(&rt), "{at}: its own answer isn't in");
            let failed = || Error::Transport("cut".into());
            let a = match at {
                "a Game" => EntityAnswer::Game(game.clone(), Err(failed())),
                _ => EntityAnswer::Play(play.clone(), Err(failed())),
            };
            tap_state(&mut rt, |s| {
                s.apply(Response::Entity(Box::new(a)));
            });
            assert!(rt.state.notice.is_some() && rect(&rt, "problem").is_none(), "{at}: it failed, and what's shown stays");
        } else {
            assert!(rt.state.notice.is_none(), "{at}");
        }
        assert!(!light(&rt), "{at}: all in");
        open(&mut rt, Page::Predictions);
        assert!(said(&rt).contains("Made on Kalshi"), "{at}: and Predictions has it");
    }
}

/// Opened or back in front, once `/live` is up: quietly, when the last was long enough ago, and only then.
#[test]
fn coming_back_refreshes_by_itself_but_not_again_at_once() {
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    tap_state(&mut rt, |s| {
        s.load_predictions();
        s.load_fantasy();
    });
    alone(&mut rt);
    rt.update(|s, _| (s.conn, s.phone.refreshing) = (Conn::Live, false));
    let ends = |rt: &mut Runtime<State>| {
        for service in Service::ALL {
            answer(rt, PhoneAnswer::Synced(service, Ok(())));
        }
        assert_eq!(rt.state.more.rereading, Some(false), "a failure would go unsaid");
        let (lists, all) = (with_one_more(rt), rt.state.fantasy.ready().expect("read").clone());
        tap_state(rt, |s| {
            s.apply(lists);
            s.apply(Response::Fantasy(Ok(all)));
        });
        let (shown, id) = riding(rt);
        answer(rt, shown);
        assert!(rt.state.tl.items[&id].stakes.clone().flatten().is_some());
        assert!(!rt.state.phone.refresh.going());
    };
    slide(&mut rt);
    assert!(!rt.state.phone.ask.busy(), "nothing runs by itself");
    tap_state(&mut rt, |s| s.phone.refresh.came_back());
    assert!(rt.state.phone.ask.busy() && rect(&rt, "refreshing").is_none(), "quietly");
    ends(&mut rt);
    tap_state(&mut rt, |s| s.phone.refresh.came_back());
    assert!(!rt.state.phone.ask.busy(), "a moment later there's nothing to do");
    // A pull still does it at once.
    tap_state(&mut rt, nav::refresh);
    assert!(rt.state.phone.ask.busy());
}

/// No answer: a pull says so; one by itself doesn't, and goes again when the connection is back.
#[test]
fn a_refresh_that_fails() {
    let lost = || Err(ActionError::Uncertain("cut".into()));
    let mut rt = demo(PHONE.0, PHONE.1, 1.0, false);
    tap_state(&mut rt, |s| {
        s.load_predictions();
        s.load_fantasy();
    });
    alone(&mut rt);
    rt.update(|s, _| s.conn = Conn::Live);
    tap_state(&mut rt, |s| s.phone.refresh.came_back());
    for service in Service::ALL {
        answer(&mut rt, PhoneAnswer::Synced(service, lost()));
    }
    assert!(rt.state.notice.is_none());
    tap_state(&mut rt, |s| {
        s.more.rereading = None;
        let all = s.fantasy.ready().expect("read").clone();
        s.apply(Response::Fantasy(Ok(all)));
    });
    let (shown, _) = riding(&mut rt);
    answer(&mut rt, shown);
    assert!(!rt.state.phone.refresh.going() && !rt.state.phone.ask.busy(), "not over and over");
    tap_state(&mut rt, |s| s.conn = Conn::Connecting);
    tap_state(&mut rt, |s| s.conn = Conn::Live);
    assert!(rt.state.phone.ask.busy(), "the connection is back");
    tap_state(&mut rt, nav::refresh);
    answer(&mut rt, PhoneAnswer::Synced(Service::Kalshi, lost()));
    assert!(rt.state.notice.take().is_some_and(|n| n.text.contains("Predictions")));
}
