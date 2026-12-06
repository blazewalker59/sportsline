use chrono::{Duration, TimeZone, Utc};

use super::*;
use crate::api::actions::{CashOut, CashOutQuote, MakerQuote, Scope, SingleQuote};

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 20, 0, 0).single().expect("time")
}

fn single_quote(expires_in: i64) -> CashOutQuote {
    CashOutQuote {
        kind: "single".into(),
        cash_out_id: "co_1".into(),
        prediction_id: "pr_1".into(),
        side: "yes".into(),
        count: 120.0,
        quote: Some(SingleQuote {
            quote_id: "q_1".into(),
            price: 0.61,
            limit_price: 0.59,
            gross: 73.2,
            fees: 2.0,
            net: 71.2,
            min_proceeds: 70.8,
        }),
        expires_at: (t0() + Duration::seconds(expires_in)).to_rfc3339(),
        error: None,
    }
}

fn combo_quote() -> CashOutQuote {
    CashOutQuote {
        kind: "combo".into(),
        quote: None,
        count: 60.0,
        expires_at: (t0() + Duration::minutes(5)).to_rfc3339(),
        ..single_quote(30)
    }
}

fn cash_out(status: &str) -> CashOut {
    CashOut {
        id: "co_1".into(),
        status: status.into(),
        kind: "single".into(),
        side: "yes".into(),
        count: 120.0,
        filled_count: Some(120.0),
        avg_price_dollars: Some(0.61),
        fees_dollars: Some(2.0),
        quote: None,
        error: None,
    }
}

fn maker(price: f64) -> MakerQuote {
    MakerQuote { id: "mq_1".into(), price, gross: 60.0 * price, fees: 1.0, net: 60.0 * price - 1.0 }
}

#[test]
fn a_single_quotes_counts_down_and_sells_with_the_quotes_terms() {
    let (mut f, effects) = CashOutFlow::start("pr_1", false);
    let Effect::Quote { key: quote_key, count: None, .. } = &effects[0] else { panic!("asks for a quote first: {effects:?}") };
    assert_eq!(quote_key.len(), 36);
    f.quoted(Ok(single_quote(30)), t0());
    assert_eq!(f.seconds_left(t0() + Duration::seconds(12)), Some(18));
    assert_eq!(f.offer(), Some((71.2, 2.0, 0.61, 120.0)));
    let sell = f.confirm(t0() + Duration::seconds(12));
    assert_eq!(
        sell,
        vec![Effect::Sell {
            prediction_id: "pr_1".into(),
            key: match &sell[0] {
                Effect::Sell { key, .. } => key.clone(),
                _ => unreachable!(),
            },
            cash_out_id: "co_1".into(),
            quote_id: "q_1".into(),
            min_proceeds: 70.8,
        }]
    );
    assert_eq!(f.sold(Ok(cash_out("filled"))), vec![Effect::Refresh], "sold: read the Predictions again");
    assert!(matches!(f.phase, Phase::Done(ref c) if c.status == "filled"));
}

#[test]
fn a_quote_that_runs_out_cant_be_confirmed() {
    let (mut f, _) = CashOutFlow::start("pr_1", false);
    f.quoted(Ok(single_quote(30)), t0());
    assert!(f.confirm(t0() + Duration::seconds(31)).is_empty());
    assert_eq!(f.phase, Phase::Expired);
    let again = f.requote(None);
    assert!(matches!(&again[..], [Effect::Quote { key, .. }] if key != "q_1"), "a new quote, a new key");
    assert_eq!(f.phase, Phase::Quoting);
}

#[test]
fn a_moved_price_offers_a_new_quote_and_sends_nothing() {
    let (mut f, _) = CashOutFlow::start("pr_1", false);
    f.quoted(Ok(single_quote(30)), t0());
    f.confirm(t0());
    let none = f.sold(Err(ActionError::Conflict { code: "price_moved".into(), message: "server".into() }));
    assert!(none.is_empty());
    assert_eq!(f.phase, Phase::Moved { message: "The price moved before it sold. Nothing was sold.".into() });
    f.requote(None);
    f.quoted(Ok(single_quote(30)), t0());
    f.confirm(t0());
    f.sold(Err(ActionError::Conflict { code: "quote_expired".into(), message: "server".into() }));
    assert_eq!(f.phase, Phase::Moved { message: "That price expired before it sold. Nothing was sold.".into() });
}

#[test]
fn a_lost_answer_reads_the_cash_out_instead_of_selling_again() {
    let (mut f, _) = CashOutFlow::start("pr_1", false);
    f.quoted(Ok(single_quote(30)), t0());
    f.confirm(t0());
    let next = f.sold(Err(ActionError::Uncertain("reset".into())));
    assert_eq!(next, vec![Effect::Poll { cash_out_id: "co_1".into() }]);
    assert_eq!(f.wants_poll().as_deref(), Some("co_1"));
    assert!(f.confirm(t0()).is_empty(), "no second sale while it's being checked");
    f.status(Ok(cash_out("unknown")));
    assert_eq!(f.wants_poll().as_deref(), Some("co_1"), "unknown: keep reading");
    assert_eq!(f.status(Ok(cash_out("filled"))), vec![Effect::Refresh]);
    assert_eq!(f.wants_poll(), None);
}

#[test]
fn a_combo_polls_for_makers_and_sells_at_count_times_price() {
    let (mut f, _) = CashOutFlow::start("pr_3", true);
    assert_eq!(f.quoted(Ok(combo_quote()), t0()), vec![Effect::Poll { cash_out_id: "co_1".into() }]);
    assert_eq!(f.offer(), None, "no price yet");
    assert!(f.confirm(t0()).is_empty());
    f.status(Ok(CashOut { status: "quoting".into(), quote: None, ..cash_out("quoting") }));
    f.status(Ok(CashOut { status: "quoting".into(), quote: Some(maker(0.19)), ..cash_out("quoting") }));
    assert_eq!(f.offer().map(|o| o.2), Some(0.19));
    // Makers requote: the newest is the one confirmed.
    f.status(Ok(CashOut { status: "quoting".into(), quote: Some(maker(0.2)), ..cash_out("quoting") }));
    let sell = f.confirm(t0() + Duration::seconds(20));
    let [Effect::Sell { quote_id, min_proceeds, .. }] = &sell[..] else { panic!("{sell:?}") };
    assert_eq!(quote_id, "mq_1");
    assert!((min_proceeds - 60.0 * 0.2).abs() < 1e-9);
}

#[test]
fn a_combo_with_no_quote_in_time_stops_and_cancels() {
    let (mut f, _) = CashOutFlow::start("pr_3", true);
    f.quoted(Ok(combo_quote()), t0());
    assert!(f.tick(t0() + Duration::seconds(30)).is_empty());
    let out = f.tick(t0() + Duration::seconds(QUOTE_WAIT_SECS));
    assert!(matches!(&out[..], [Effect::Cancel { cash_out_id, .. }] if cash_out_id == "co_1"));
    assert_eq!(f.phase, Phase::NoPrice);
}

#[test]
fn leaving_or_asking_again_cancels_a_combos_request() {
    let (mut f, _) = CashOutFlow::start("pr_3", true);
    f.quoted(Ok(combo_quote()), t0());
    assert!(matches!(&f.close()[..], [Effect::Cancel { cash_out_id, .. }] if cash_out_id == "co_1"));
    let again = f.requote(Some(30.0));
    assert!(matches!(&again[..], [Effect::Cancel { .. }, Effect::Quote { count: Some(c), .. }] if *c == 30.0));
    let (mut single, _) = CashOutFlow::start("pr_1", false);
    single.quoted(Ok(single_quote(30)), t0());
    assert!(single.close().is_empty(), "a single holds nothing open");
}

#[test]
fn a_combo_request_kalshi_closes_or_refuses_says_so() {
    let (mut f, _) = CashOutFlow::start("pr_3", true);
    f.quoted(Ok(combo_quote()), t0());
    f.status(Ok(cash_out("expired")));
    assert_eq!(f.phase, Phase::Expired);
    let (mut f, _) = CashOutFlow::start("pr_3", true);
    f.quoted(Ok(CashOutQuote { error: Some("Kalshi refused the request.".into()), ..combo_quote() }), t0());
    assert_eq!(f.phase, Phase::Problem("Kalshi refused the request.".into()));
}

#[test]
fn without_the_trade_scope_it_says_where_to_turn_it_on() {
    let (mut f, _) = CashOutFlow::start("pr_1", false);
    f.quoted(Err(ActionError::MissingScope { scope: Scope::Trade, message: "m".into() }), t0());
    assert_eq!(f.phase, Phase::MissingScope("Turn on “Can cash out” for this Mac on the web’s Agents page.".into()));
}

#[test]
fn outcomes_in_words() {
    assert_eq!(outcome_words(&cash_out("filled")), ("Sold", "120 contracts at 61¢.".to_string()));
    let partial = CashOut { filled_count: Some(40.0), ..cash_out("partial") };
    assert_eq!(outcome_words(&partial).1, "40 of 120 contracts at 61¢. The rest are still yours.");
    let one = CashOut { filled_count: Some(1.0), count: 1.0, ..cash_out("filled") };
    assert_eq!(outcome_words(&one).1, "1 contract at 61¢.");
    assert!((proceeds(&cash_out("filled")).unwrap_or(0.0) - (120.0 * 0.61 - 2.0)).abs() < 1e-9);
    assert_eq!(cents(0.055), "5.5¢");
}
