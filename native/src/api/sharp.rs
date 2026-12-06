//! Sharp picks (docs/adr/0006): `GET /api/v1/sharp`, the latest slate (or null before the first
//! one), and `GET /api/v1/sharp/history`, every pick compactly for the track record. The types
//! are what the web's getSharpSlate / getSharpHistory return (src/lib/sharp/queries.ts, the
//! `sharp_picks` row); the record, the Kalshi link and the price display are ports of
//! src/lib/sharp/{record,view}.ts and src/lib/model/price.ts. Pure apart from the two reads.

use serde::{Deserialize, Serialize};

use crate::api::{Client, Error, League};

// ---------------------------------------------------------------- Price display

/// How the Viewer reads Kalshi prices (CONTEXT.md, "Price display"): what a contract costs
/// (54¢), or what $1 staked pays back after Kalshi's fee (1.79x). `/viewer`'s `priceDisplay`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PriceDisplay {
    #[default]
    Cents,
    Multiplier,
}

/// Kalshi's fee on one contract at `p`, rounded up to the cent (src/lib/sharp/engine.ts).
pub fn kalshi_fee(p: f64) -> f64 {
    (0.07 * p * (1.0 - p) * 100.0 - 1e-9).ceil() / 100.0
}

/// What one contract at `price` pays per $1, fee included, to 2 decimals.
pub fn payout_multiplier(price: f64) -> f64 {
    ((1.0 / (price + kalshi_fee(price))) * 100.0).round() / 100.0
}

/// "54¢" or "1.79x" (the web's formatPrice).
pub fn format_price(price: f64, display: PriceDisplay) -> String {
    match display {
        PriceDisplay::Multiplier => format!("{:.2}x", payout_multiplier(price)),
        PriceDisplay::Cents => format!("{}¢", (price * 100.0).round()),
    }
}

// ---------------------------------------------------------------- Types

/// single | combo
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickKind {
    Single,
    Combo,
}

/// How much edge a pick really has: Strong (3+ pts), Edge (1–3), Thin (under 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grade {
    Strong,
    Edge,
    Thin,
}

impl Grade {
    pub fn label(self) -> &'static str {
        match self {
            Grade::Strong => "Strong",
            Grade::Edge => "Edge",
            Grade::Thin => "Thin",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickResult {
    Won,
    Lost,
    Void,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub lean: f64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FairSource {
    pub source: String,
    pub prob: f64,
}

/// A combo's leg, stored as a single is (without its own id).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickLeg {
    pub market_ticker: String,
    pub side: String,
    pub title: String,
    pub game_label: String,
    #[serde(default)]
    pub game_title: Option<String>,
    pub league: League,
    pub starts_at: String,
    pub fair: f64,
    pub price: f64,
    #[serde(default)]
    pub form: Option<Form>,
    pub current_price: Option<f64>,
    pub closing_price: Option<f64>,
    pub result: Option<PickResult>,
}

/// One pick on a slate (the `sharp_picks` row).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharpPick {
    pub id: String,
    pub day: String,
    pub rank: f64,
    pub kind: PickKind,
    pub league: Option<League>,
    pub game_id: Option<String>,
    pub starts_at: String,
    pub market_ticker: Option<String>,
    pub side: Option<String>,
    /// moneyline | spread | total
    pub market_kind: Option<String>,
    pub title: String,
    pub game_label: String,
    #[serde(default)]
    pub game_title: Option<String>,
    /// Fair chance of the pick (the combo's: its legs multiplied).
    pub fair: f64,
    /// Kalshi's price when published.
    pub price: f64,
    pub fee: f64,
    pub edge: f64,
    pub ev_per_dollar: f64,
    pub grade: Grade,
    #[serde(default)]
    pub sources: Vec<FairSource>,
    #[serde(default)]
    pub legs: Option<Vec<PickLeg>>,
    #[serde(default)]
    pub form: Option<Form>,
    /// The combo: the most worth paying for it on Kalshi.
    #[serde(default)]
    pub worth_it_under: Option<f64>,
    #[serde(default)]
    pub current_price: Option<f64>,
    #[serde(default)]
    pub current_edge: Option<f64>,
    #[serde(default)]
    pub checked_at: Option<String>,
    #[serde(default)]
    pub closing_price: Option<f64>,
    pub result: Option<PickResult>,
    pub created_at: String,
}

/// The latest slate: its Sports Day and picks in rank order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slate {
    pub day: String,
    pub picks: Vec<SharpPick>,
}

/// A pick as the track record reads it (pickHistory).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickOutcome {
    pub id: String,
    pub day: String,
    pub kind: PickKind,
    pub grade: Grade,
    pub price: f64,
    pub fair: f64,
    pub closing_price: Option<f64>,
    pub result: Option<PickResult>,
}

impl Client {
    /// Today's slate, or the latest before it; `None` before the first slate.
    pub fn sharp_slate(&self) -> Result<Option<Slate>, Error> {
        self.get("/api/v1/sharp", &[])
    }

    pub fn sharp_history(&self) -> Result<Vec<PickOutcome>, Error> {
        self.get("/api/v1/sharp/history", &[])
    }
}

// ---------------------------------------------------------------- The record

/// One line of the track record (src/lib/sharp/record.ts `PickLine`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickLine {
    pub label: &'static str,
    pub picks: usize,
    /// With a closing price: how many beat it, and by how much on average.
    pub closed: usize,
    pub beat_close: usize,
    pub avg_clv: Option<f64>,
    pub won: usize,
    pub lost: usize,
    /// Profit per contract summed, over what those contracts cost.
    pub roi: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PicksRecord {
    pub all: PickLine,
    pub singles: PickLine,
    pub combos: PickLine,
    pub by_grade: Vec<PickLine>,
}

/// Profit per contract once settled: a win pays $1; both pay price + fee.
pub fn profit_per_contract(price: f64, won: bool) -> f64 {
    let fee = kalshi_fee(price);
    if won { 1.0 - price - fee } else { -(price + fee) }
}

fn line_of(label: &'static str, picks: &[&PickOutcome]) -> PickLine {
    let clvs: Vec<f64> = picks.iter().filter_map(|p| p.closing_price.map(|c| c - p.price)).collect();
    let decided: Vec<(&PickOutcome, bool)> = picks
        .iter()
        .filter_map(|p| match p.result {
            Some(PickResult::Won) => Some((*p, true)),
            Some(PickResult::Lost) => Some((*p, false)),
            _ => None,
        })
        .collect();
    let cost: f64 = decided.iter().map(|(p, _)| p.price).sum();
    PickLine {
        label,
        picks: picks.len(),
        closed: clvs.len(),
        beat_close: clvs.iter().filter(|c| **c > 0.0).count(),
        avg_clv: (!clvs.is_empty()).then(|| clvs.iter().sum::<f64>() / clvs.len() as f64),
        won: decided.iter().filter(|(_, w)| *w).count(),
        lost: decided.iter().filter(|(_, w)| !*w).count(),
        roi: (cost > 0.0).then(|| decided.iter().map(|(p, w)| profit_per_contract(p.price, *w)).sum::<f64>() / cost),
    }
}

pub fn picks_record(picks: &[PickOutcome]) -> PicksRecord {
    let all: Vec<&PickOutcome> = picks.iter().collect();
    let singles: Vec<&PickOutcome> = picks.iter().filter(|p| p.kind == PickKind::Single).collect();
    let combos: Vec<&PickOutcome> = picks.iter().filter(|p| p.kind == PickKind::Combo).collect();
    let by_grade = [Grade::Strong, Grade::Edge, Grade::Thin]
        .into_iter()
        .map(|g| line_of(g.label(), &singles.iter().copied().filter(|p| p.grade == g).collect::<Vec<_>>()))
        .collect();
    PicksRecord { all: line_of("All picks", &all), singles: line_of("Singles", &singles), combos: line_of("Combos", &combos), by_grade }
}

// ---------------------------------------------------------------- Kalshi links and the banner

/// "Morehead St. vs Dayton" → "morehead-st-vs-dayton" (accents dropped).
pub fn kalshi_slug(title: &str) -> String {
    let plain: String = title
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || *c == '-')
        .collect();
    let mut out = String::new();
    let mut gap = false;
    for c in plain.trim().chars() {
        if c.is_whitespace() || c == '-' {
            gap = true;
        } else {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

/// The Kalshi page for a market's Game (src/lib/sharp/view.ts `kalshiEventUrl`): the Game's
/// winner event, which opens on Kalshi's game view with spreads and totals beside it.
pub fn kalshi_event_url(market_ticker: &str, game_title: Option<&str>) -> String {
    let upper = market_ticker.to_uppercase();
    let mut parts = upper.split('-');
    let series = parts.next().unwrap_or_default();
    let date = parts.next();
    let game = series.strip_suffix("SPREAD").or_else(|| series.strip_suffix("TOTAL")).map(|s| format!("{s}GAME")).unwrap_or(series.into());
    let event = date.map(|d| format!("{game}-{d}")).unwrap_or_else(|| game.clone());
    let slug = game_title.map(kalshi_slug).filter(|s| !s.is_empty()).unwrap_or_else(|| "game".into());
    format!("https://kalshi.com/markets/{}/{slug}/{event}", game.to_lowercase())
}

/// What the slate holds, for its headline.
#[derive(Clone, Debug, PartialEq)]
pub struct SlateSummary {
    pub singles: usize,
    pub strong: usize,
    pub has_combo: bool,
    /// The single with the most edge.
    pub best: Option<(String, f64)>,
}

pub fn slate_summary(picks: &[SharpPick]) -> SlateSummary {
    let singles: Vec<&SharpPick> = picks.iter().filter(|p| p.kind == PickKind::Single).collect();
    let best = singles.iter().fold(None::<&SharpPick>, |b, p| if b.is_none_or(|b| p.edge > b.edge) { Some(p) } else { b });
    SlateSummary {
        singles: singles.len(),
        strong: singles.iter().filter(|p| p.grade == Grade::Strong).count(),
        has_combo: picks.iter().any(|p| p.kind == PickKind::Combo),
        best: best.map(|p| (p.title.clone(), p.edge)),
    }
}

/// "+2.4 pts" / "−0.6 pts".
pub fn pts(p: f64) -> String {
    format!("{}{:.1} pts", if p >= 0.0 { "+" } else { "−" }, (p * 100.0).abs())
}

/// "48.3%".
pub fn pct1(p: f64) -> String {
    format!("{:.1}%", p * 100.0)
}

/// A source's display name.
pub fn source_name(s: &str) -> &str {
    match s {
        "pinnacle" => "Pinnacle",
        "novig" => "Novig",
        "polymarket" => "Polymarket",
        "betonline" => "BetOnline",
        "draftkings" => "DraftKings",
        other => other,
    }
}

pub fn market_kind_name(k: &str) -> &str {
    match k {
        "moneyline" => "Winner",
        "spread" => "Spread",
        "total" => "Total",
        other => other,
    }
}

// ---------------------------------------------------------------- Demo

/// A sample slate and history (demo mode and tests), as the server would send them.
pub mod demo {
    use serde_json::json;

    use super::{PickOutcome, Slate};

    pub fn slate(day: &str, starts_at: &str) -> Slate {
        let single = |rank: u32, league: &str, ticker: &str, title: &str, game: &str, gt: &str, fair: f64, price: f64, grade: &str| {
            let fee = super::kalshi_fee(price);
            json!({
                "id": format!("{day}:{rank}"), "day": day, "rank": rank, "kind": "single", "league": league,
                "gameId": null, "startsAt": starts_at, "marketTicker": ticker, "side": "yes", "marketKind": "moneyline",
                "title": title, "gameLabel": game, "gameTitle": gt, "fair": fair, "price": price, "fee": fee,
                "edge": fair - price - fee, "evPerDollar": (fair - price - fee) / (price + fee), "grade": grade,
                "sources": [{ "source": "pinnacle", "prob": fair + 0.004 }, { "source": "novig", "prob": fair - 0.006 }],
                "legs": null, "form": { "lean": 0.12, "note": "Won 4 of the last 5, by 6.2 a game" },
                "worthItUnder": null, "currentPrice": price + 0.01, "currentEdge": null, "checkedAt": null,
                "closingPrice": null, "result": null, "createdAt": starts_at
            })
        };
        let picks = json!([
            single(1, "nba", "KXNBAGAME-26DEC05BOSNYK-NYK", "Knicks", "BOS @ NYK", "Boston vs New York", 0.585, 0.52, "strong"),
            single(2, "nhl", "KXNHLGAME-26DEC05COLVGK-COL", "Avalanche", "COL @ VGK", "Colorado vs Vegas", 0.47, 0.43, "edge"),
            single(3, "nfl", "KXNFLSPREAD-26DEC05KCBUF-KC3", "Chiefs +3.5", "KC @ BUF", "Kansas City vs Buffalo", 0.56, 0.53, "edge"),
            single(4, "mlb", "KXMLBGAME-26DEC05LADSF-LAD", "Dodgers", "LAD @ SF", "Los Angeles D vs San Francisco", 0.61, 0.59, "thin"),
            single(5, "nba", "KXNBATOTAL-26DEC05LALDEN-220", "Over 219.5", "LAL @ DEN", "Los Angeles L vs Denver", 0.53, 0.5, "thin"),
            {
                "id": format!("{day}:6"), "day": day, "rank": 6, "kind": "combo", "league": null, "gameId": null,
                "startsAt": starts_at, "marketTicker": null, "side": null, "marketKind": null, "title": "3-leg combo",
                "gameLabel": "BOS @ NYK · COL @ VGK · KC @ BUF", "gameTitle": null, "fair": 0.154, "price": 0.119,
                "fee": 0.01, "edge": 0.025, "evPerDollar": 0.19, "grade": "edge", "sources": [],
                "legs": [
                    { "marketTicker": "KXNBAGAME-26DEC05BOSNYK-NYK", "side": "yes", "title": "Knicks", "gameLabel": "BOS @ NYK", "gameTitle": "Boston vs New York", "league": "nba", "startsAt": starts_at, "fair": 0.585, "price": 0.52, "currentPrice": null, "closingPrice": null, "result": null },
                    { "marketTicker": "KXNHLGAME-26DEC05COLVGK-COL", "side": "yes", "title": "Avalanche", "gameLabel": "COL @ VGK", "gameTitle": "Colorado vs Vegas", "league": "nhl", "startsAt": starts_at, "fair": 0.47, "price": 0.43, "currentPrice": null, "closingPrice": null, "result": null },
                    { "marketTicker": "KXNFLSPREAD-26DEC05KCBUF-KC3", "side": "yes", "title": "Chiefs +3.5", "gameLabel": "KC @ BUF", "gameTitle": "Kansas City vs Buffalo", "league": "nfl", "startsAt": starts_at, "fair": 0.56, "price": 0.53, "currentPrice": null, "closingPrice": null, "result": null }
                ],
                "worthItUnder": 0.14, "currentPrice": null, "currentEdge": null, "checkedAt": null, "closingPrice": null,
                "result": null, "createdAt": starts_at
            }
        ]);
        let picks = serde_json::from_value(picks).unwrap_or_default();
        Slate { day: day.into(), picks }
    }

    /// Thirty days of picks: five singles a day and a combo, results and closes spread so the
    /// record and its calibration have something to say.
    pub fn history(today: &str) -> Vec<PickOutcome> {
        let mut out = vec![];
        let day0 = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d").unwrap_or_default();
        for d in 1..=30u32 {
            let day = (day0 - chrono::Duration::days(d as i64)).format("%Y-%m-%d").to_string();
            for rank in 1..=6u32 {
                let n = d * 7 + rank * 3;
                let combo = rank == 6;
                let fair = if combo { 0.12 + (n % 7) as f64 * 0.01 } else { 0.3 + (n % 11) as f64 * 0.045 };
                let price = fair - 0.01 - (n % 4) as f64 * 0.01;
                let grade = match n % 5 {
                    0 | 1 => "strong",
                    2 | 3 => "edge",
                    _ => "thin",
                };
                // Wins track the fair chance: deterministic, roughly calibrated.
                let won = ((n * 37) % 100) as f64 / 100.0 < fair;
                let close = price + [0.02, 0.01, -0.01, 0.03, 0.0][(n % 5) as usize];
                out.push(PickOutcome {
                    id: format!("{day}:{rank}"),
                    day: day.clone(),
                    kind: if combo { super::PickKind::Combo } else { super::PickKind::Single },
                    grade: serde_json::from_value(json!(grade)).unwrap_or(super::Grade::Edge),
                    price,
                    fair,
                    closing_price: Some(close),
                    result: Some(if won { super::PickResult::Won } else { super::PickResult::Lost }),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(kind: PickKind, grade: Grade, price: f64, close: Option<f64>, result: Option<PickResult>) -> PickOutcome {
        PickOutcome { id: "x".into(), day: "2026-12-01".into(), kind, grade, price, fair: price + 0.03, closing_price: close, result }
    }

    #[test]
    fn prices_read_as_cents_or_multipliers_like_the_web() {
        assert_eq!(kalshi_fee(0.54), 0.02);
        assert_eq!(kalshi_fee(0.5), 0.02);
        assert_eq!(kalshi_fee(0.05), 0.01);
        assert_eq!(format_price(0.54, PriceDisplay::Cents), "54¢");
        assert_eq!(format_price(0.54, PriceDisplay::Multiplier), "1.79x");
        assert_eq!(payout_multiplier(0.54), 1.79);
        assert_eq!(serde_json::from_str::<PriceDisplay>("\"multiplier\"").ok(), Some(PriceDisplay::Multiplier));
    }

    #[test]
    fn the_record_counts_closes_results_and_return_as_record_ts() {
        let picks = vec![
            outcome(PickKind::Single, Grade::Strong, 0.44, Some(0.47), Some(PickResult::Won)),
            outcome(PickKind::Single, Grade::Strong, 0.50, Some(0.48), Some(PickResult::Lost)),
            outcome(PickKind::Single, Grade::Thin, 0.60, None, None),
            outcome(PickKind::Combo, Grade::Edge, 0.12, Some(0.13), Some(PickResult::Void)),
        ];
        let r = picks_record(&picks);
        assert_eq!(r.all.picks, 4);
        let s = &r.singles;
        assert_eq!((s.picks, s.closed, s.beat_close, s.won, s.lost), (3, 2, 1, 1, 1));
        assert!((s.avg_clv.unwrap() - 0.005).abs() < 1e-9);
        // Won at 44¢ (+0.54 − 0.02 fee), lost at 50¢ (−0.52), over 0.94 staked.
        let expected = ((1.0 - 0.44 - 0.02) - (0.5 + 0.02)) / 0.94;
        assert!((s.roi.unwrap() - expected).abs() < 1e-9, "{:?}", s.roi);
        assert_eq!(r.by_grade.iter().map(|l| (l.label, l.picks)).collect::<Vec<_>>(), [("Strong", 2), ("Edge", 0), ("Thin", 1)]);
        assert_eq!(r.combos.roi, None, "a void isn't decided");
    }

    #[test]
    fn kalshi_links_open_the_games_winner_event() {
        assert_eq!(
            kalshi_event_url("KXNCAAFSPREAD-26OCT10INDNEB-IND7", Some("Indiana vs Nebraska")),
            "https://kalshi.com/markets/kxncaafgame/indiana-vs-nebraska/KXNCAAFGAME-26OCT10INDNEB"
        );
        assert_eq!(
            kalshi_event_url("kxnbagame-26dec05bosnyk-nyk", None),
            "https://kalshi.com/markets/kxnbagame/game/KXNBAGAME-26DEC05BOSNYK"
        );
        assert_eq!(kalshi_slug("Morehead St. vs Dayton"), "morehead-st-vs-dayton");
        assert_eq!(kalshi_slug("Atlético – Madrid"), "atletico-madrid");
    }

    /// Every field the schemas require is one these types read, under the same name.
    #[test]
    fn types_match_the_sharp_schemas() {
        let read = |n: &str| -> serde_json::Value {
            let p = format!("{}/tests/fixtures/schema/{n}.json", env!("CARGO_MANIFEST_DIR"));
            serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
        };
        let s = read("sharp.response");
        let pick = &s["$defs"]["SharpPick"];
        let ours = serde_json::to_value(&demo::slate("2026-12-05", "2026-12-06T00:00:00Z").picks[0]).unwrap();
        for f in pick["required"].as_array().unwrap() {
            assert!(ours.get(f.as_str().unwrap()).is_some(), "SharpPick.{f}");
        }
        let h = read("sharp-history.response");
        let item = &h["$defs"]["SharpHistory"]["items"];
        let row = serde_json::to_value(&demo::history("2026-12-05")[0]).unwrap();
        for f in item["required"].as_array().unwrap() {
            assert!(row.get(f.as_str().unwrap()).is_some(), "history.{f}");
        }
        assert_eq!(pick["properties"]["grade"]["$ref"].as_str().map(|r| r.ends_with("SharpGrade")), Some(true));
    }

    #[test]
    fn a_slate_and_history_decode_and_summarize() {
        let s = demo::slate("2026-12-05", "2026-12-06T00:00:00Z");
        assert_eq!(s.picks.len(), 6);
        let sum = slate_summary(&s.picks);
        assert_eq!((sum.singles, sum.strong, sum.has_combo), (5, 1, true));
        assert_eq!(sum.best.map(|b| b.0), Some("Knicks".to_string()));
        // The server's null slate.
        assert_eq!(serde_json::from_str::<Option<Slate>>("null").ok(), Some(None));
        let h = demo::history("2026-12-05");
        assert_eq!(h.len(), 180);
        let json = serde_json::to_string(&h).unwrap_or_default();
        assert_eq!(serde_json::from_str::<Vec<PickOutcome>>(&json).ok().map(|v| v.len()), Some(180));
        assert_eq!(pts(0.031), "+3.1 pts");
        assert_eq!(pts(-0.006), "−0.6 pts");
    }
}
