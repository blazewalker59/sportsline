//! Cash out, as a state machine (docs/api-v1.md, "Cash out"; the web's CashOut.tsx): quote,
//! show it with a countdown, hold to confirm, sell, then the outcome. A single's quote is good
//! for 30 seconds; a Combo asks Kalshi's market makers and polls for their best quote (the
//! request lasts 5 minutes), and is cancelled when the Viewer leaves.
//!
//! Pure: events in, `Effect`s out (the app turns them into requests). Time is passed in.

use chrono::{DateTime, Utc};

use crate::api::actions::{ActionError, CashOut, CashOutQuote, MakerQuote, SingleQuote, new_key};

/// How long a Combo waits for a market maker's price before saying none came (the web's).
pub const QUOTE_WAIT_SECS: i64 = 45;
/// How often to read a Combo's quotes, or an order still on its way.
pub const POLL_SECS: f64 = 1.2;

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Quote {
        prediction_id: String,
        key: String,
        count: Option<f64>,
    },
    Poll {
        cash_out_id: String,
    },
    Sell {
        prediction_id: String,
        key: String,
        cash_out_id: String,
        quote_id: String,
        min_proceeds: f64,
    },
    Cancel {
        cash_out_id: String,
        key: String,
    },
    /// Sold: read the Predictions again.
    Refresh,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Asking for a quote.
    Quoting,
    /// A single's price, good until `expires`.
    Single { cash_out_id: String, count: f64, side: String, quote: SingleQuote, expires: DateTime<Utc> },
    /// A Combo: waiting for, or showing, the makers' best quote.
    Asking {
        cash_out_id: String,
        count: f64,
        side: String,
        quote: Option<MakerQuote>,
        since: DateTime<Utc>,
        expires: DateTime<Utc>,
        misses: u32,
    },
    /// The sale is on its way.
    Selling { cash_out_id: String },
    /// No trustworthy answer to the sale: reading the cash-out until it says.
    Checking { cash_out_id: String },
    /// The outcome (filled, partial, unfilled, failed; or accepted/unknown, still being read).
    Done(CashOut),
    /// The price moved or the quote expired before it sold: nothing was sent.
    Moved { message: String },
    /// The quote's time ran out on screen.
    Expired,
    /// A Combo: no market maker quoted in time.
    NoPrice,
    /// This Mac can't cash out: the Agents page switch.
    MissingScope(String),
    /// Refused, with why (nothing sold).
    Problem(String),
}

pub struct CashOutFlow {
    pub prediction_id: String,
    pub combo: bool,
    /// All held (None), or a number of contracts.
    pub count: Option<f64>,
    pub phase: Phase,
    quote_key: String,
    sell_key: Option<String>,
}

fn parse(t: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(t).ok().map(|d| d.with_timezone(&Utc))
}

fn in_words(e: &ActionError) -> String {
    match e {
        ActionError::Conflict { code, .. } if code == "price_moved" => "The price moved before it sold. Nothing was sold.".into(),
        ActionError::Conflict { code, .. } if code == "quote_expired" => "That price expired before it sold. Nothing was sold.".into(),
        other => other.user_message(),
    }
}

impl CashOutFlow {
    /// Open the sheet: ask for a quote for all of it.
    pub fn start(prediction_id: &str, combo: bool) -> (CashOutFlow, Vec<Effect>) {
        let f = CashOutFlow {
            prediction_id: prediction_id.into(),
            combo,
            count: None,
            phase: Phase::Quoting,
            quote_key: new_key(),
            sell_key: None,
        };
        let e = f.quote_effect();
        (f, vec![e])
    }

    fn quote_effect(&self) -> Effect {
        Effect::Quote { prediction_id: self.prediction_id.clone(), key: self.quote_key.clone(), count: self.count }
    }

    /// Whether its price was last asked for with this key.
    pub fn asked_with(&self, key: &str) -> bool {
        self.quote_key == key
    }

    /// A Combo's open request, if any (to cancel when leaving or asking again).
    fn open_request(&self) -> Option<String> {
        match &self.phase {
            Phase::Asking { cash_out_id, .. } => Some(cash_out_id.clone()),
            _ => None,
        }
    }

    /// Ask again (a moved price, an expired quote, another count): a new action, a new key.
    pub fn requote(&mut self, count: Option<f64>) -> Vec<Effect> {
        let mut out: Vec<Effect> = self.open_request().map(|id| Effect::Cancel { cash_out_id: id, key: new_key() }).into_iter().collect();
        self.count = count;
        self.quote_key = new_key();
        self.sell_key = None;
        self.phase = Phase::Quoting;
        out.push(self.quote_effect());
        out
    }

    /// Leaving the sheet: close a Combo's open request.
    pub fn close(&mut self) -> Vec<Effect> {
        self.open_request().map(|id| Effect::Cancel { cash_out_id: id, key: new_key() }).into_iter().collect()
    }

    /// Seconds left on the quote shown, if one is.
    pub fn seconds_left(&self, now: DateTime<Utc>) -> Option<i64> {
        match &self.phase {
            Phase::Single { expires, .. } => Some((*expires - now).num_seconds().max(0)),
            Phase::Asking { expires, quote: Some(_), .. } => Some((*expires - now).num_seconds().max(0)),
            _ => None,
        }
    }

    /// What the confirm key sells at, if it can sell now: (net, fees, price, count).
    pub fn offer(&self) -> Option<(f64, f64, f64, f64)> {
        match &self.phase {
            Phase::Single { quote, count, .. } => Some((quote.net, quote.fees, quote.price, *count)),
            Phase::Asking { quote: Some(q), count, .. } => Some((q.net, q.fees, q.price, *count)),
            _ => None,
        }
    }

    /// Whether the app should read the cash-out again soon.
    pub fn wants_poll(&self) -> Option<String> {
        match &self.phase {
            Phase::Asking { cash_out_id, .. } | Phase::Checking { cash_out_id } => Some(cash_out_id.clone()),
            Phase::Done(c) if c.in_flight() => Some(c.id.clone()),
            _ => None,
        }
    }

    /// Hold to confirm, held: sell at the quote shown. The sale's key is made once per quote.
    pub fn confirm(&mut self, now: DateTime<Utc>) -> Vec<Effect> {
        self.tick(now);
        let (cash_out_id, quote_id, min_proceeds) = match &self.phase {
            Phase::Single { cash_out_id, quote, .. } => (cash_out_id.clone(), quote.quote_id.clone(), quote.min_proceeds),
            // A Combo's maker quote, at no worse a price: count × price, unrounded.
            Phase::Asking { cash_out_id, quote: Some(q), count, .. } => (cash_out_id.clone(), q.id.clone(), count * q.price),
            _ => return vec![],
        };
        let key = self.sell_key.get_or_insert_with(new_key).clone();
        self.phase = Phase::Selling { cash_out_id: cash_out_id.clone() };
        vec![Effect::Sell { prediction_id: self.prediction_id.clone(), key, cash_out_id, quote_id, min_proceeds }]
    }

    /// Time passes: quotes run out, a Combo stops waiting.
    pub fn tick(&mut self, now: DateTime<Utc>) -> Vec<Effect> {
        match &self.phase {
            Phase::Single { expires, .. } if now >= *expires => self.phase = Phase::Expired,
            Phase::Asking { expires, .. } if now >= *expires => self.phase = Phase::Expired,
            Phase::Asking { quote: None, since, cash_out_id, .. } if (now - *since).num_seconds() >= QUOTE_WAIT_SECS => {
                let id = cash_out_id.clone();
                self.phase = Phase::NoPrice;
                return vec![Effect::Cancel { cash_out_id: id, key: new_key() }];
            }
            _ => {}
        }
        vec![]
    }

    pub fn quoted(&mut self, r: Result<CashOutQuote, ActionError>, now: DateTime<Utc>) -> Vec<Effect> {
        if self.phase != Phase::Quoting {
            return vec![];
        }
        let q = match r {
            Ok(q) => q,
            Err(ActionError::MissingScope { .. }) => {
                self.phase = Phase::MissingScope(NO_TRADE.into());
                return vec![];
            }
            Err(e) => {
                self.phase = Phase::Problem(in_words(&e));
                return vec![];
            }
        };
        if let Some(e) = q.error {
            self.phase = Phase::Problem(e);
            return vec![];
        }
        let expires = parse(&q.expires_at).unwrap_or(now);
        self.phase = match (q.kind.as_str(), q.quote) {
            ("combo", _) => Phase::Asking {
                cash_out_id: q.cash_out_id.clone(),
                count: q.count,
                side: q.side,
                quote: None,
                since: now,
                expires,
                misses: 0,
            },
            (_, Some(quote)) => Phase::Single { cash_out_id: q.cash_out_id, count: q.count, side: q.side, quote, expires },
            (_, None) => Phase::Problem("No one’s buying this right now, so there’s no price to sell at.".into()),
        };
        match &self.phase {
            Phase::Asking { cash_out_id, .. } => vec![Effect::Poll { cash_out_id: cash_out_id.clone() }],
            _ => vec![],
        }
    }

    /// The cash-out as it stands (a Combo's quotes, or a sale being read).
    pub fn status(&mut self, r: Result<CashOut, String>) -> Vec<Effect> {
        match (&mut self.phase, r) {
            (Phase::Asking { quote, misses, .. }, Ok(c)) => match c.status.as_str() {
                "quoting" => {
                    *misses = 0;
                    *quote = c.quote;
                }
                "expired" => self.phase = Phase::Expired,
                _ => self.phase = Phase::Problem(c.error.unwrap_or_else(|| "Kalshi closed the request. Nothing was sold.".into())),
            },
            (Phase::Asking { misses, quote: None, .. }, Err(_)) => {
                *misses += 1;
                if *misses >= 3 {
                    self.phase = Phase::Problem("Kalshi didn’t return its quotes. Nothing was sold.".into());
                }
            }
            (Phase::Checking { .. }, Ok(c)) | (Phase::Done(_), Ok(c)) => return self.outcome(c),
            _ => {}
        }
        vec![]
    }

    fn outcome(&mut self, c: CashOut) -> Vec<Effect> {
        let sold = matches!(c.status.as_str(), "filled" | "partial");
        let checking = c.in_flight();
        self.phase = Phase::Done(c);
        if sold && !checking { vec![Effect::Refresh] } else { vec![] }
    }

    pub fn sold(&mut self, r: Result<CashOut, ActionError>) -> Vec<Effect> {
        let Phase::Selling { cash_out_id } = &self.phase else { return vec![] };
        let id = cash_out_id.clone();
        match r {
            Ok(c) => self.outcome(c),
            Err(e @ ActionError::Conflict { .. }) => {
                self.phase = Phase::Moved { message: in_words(&e) };
                vec![]
            }
            // It may have sold: read it, never send it again with a new key.
            Err(ActionError::Uncertain(_)) => {
                self.phase = Phase::Checking { cash_out_id: id.clone() };
                vec![Effect::Poll { cash_out_id: id }]
            }
            Err(ActionError::MissingScope { .. }) => {
                self.phase = Phase::MissingScope(NO_TRADE.into());
                vec![]
            }
            Err(e) => {
                self.phase = Phase::Problem(in_words(&e));
                vec![]
            }
        }
    }
}

const NO_TRADE: &str = "Turn on “Can cash out” for this Mac on the web’s Agents page.";

/// The outcome in the Viewer's words (the web's Outcome): a head and a line.
pub fn outcome_words(c: &CashOut) -> (&'static str, String) {
    let filled = c.filled_count.unwrap_or(0.0);
    let n = crate::ui::format::num;
    let plural = crate::ui::format::plural;
    let at = c.avg_price_dollars.map(|p| format!(" at {}", cents(p))).unwrap_or_default();
    match c.status.as_str() {
        "filled" => ("Sold", format!("{} {}{at}.", n(filled), plural(filled, "contract", "contracts"))),
        "partial" => (
            "Partly sold",
            format!("{} of {} {}{at}. The rest are still yours.", n(filled), n(c.count), plural(c.count, "contract", "contracts")),
        ),
        "unfilled" => {
            ("Not sold", c.error.clone().unwrap_or_else(|| "The price moved before it filled, so nothing was sold. Look again.".into()))
        }
        "failed" => ("Couldn’t sell", c.error.clone().unwrap_or_else(|| "Kalshi refused it. Nothing was sold.".into())),
        "expired" => ("Not sold", "The request expired. Nothing was sold.".into()),
        _ => ("Checking with Kalshi", "Kalshi hasn’t confirmed yet. This Prediction updates within a few minutes either way.".into()),
    }
}

/// What a sale brought, after fees.
pub fn proceeds(c: &CashOut) -> Option<f64> {
    c.avg_price_dollars.map(|p| c.filled_count.unwrap_or(0.0) * p - c.fees_dollars.unwrap_or(0.0))
}

/// 61¢; under 10¢ to a tenth (the web's `cents`).
pub fn cents(dollars: f64) -> String {
    let c = dollars * 100.0;
    if c < 10.0 { format!("{c:.1}¢") } else { format!("{}¢", c.round()) }
}

#[cfg(test)]
mod tests;
