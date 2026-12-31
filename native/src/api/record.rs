//! The Viewer's Record over a range (CONTEXT.md, "Record") and one Prediction's odds over its
//! life: `GET /api/v1/predictions/record/summary` (built on the server by the web's own
//! src/lib/kalshi/record.ts) and `GET /api/v1/predictions/{id}?window=`. Types from
//! api/schema/prediction-record-summary.response.json and prediction-detail.response.json.
//!
//! `calibration` (the web's calibrationOf) also runs here: Sharp picks' calibration is drawn on
//! the device from `/sharp/history`, as the web does. `fake` builds a summary the same way for
//! demo mode and tests.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use super::accounts::{Point, RecordEntry};
use super::{Client, Error};

/// A Leg as the Record reads it: its series (the market's family) and whether it hit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordLeg {
    pub series: String,
    #[serde(default)]
    pub player_prop: bool,
    /// won | lost | pending
    pub status: String,
}

// ---------------------------------------------------------------- Ranges

/// The Record's range switch: the last 7 days (the default), 30 days, all time, or days picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RangeKey {
    #[default]
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "all")]
    All,
    #[serde(rename = "custom")]
    Custom,
}

impl RangeKey {
    pub const ALL: [(RangeKey, &'static str); 4] =
        [(RangeKey::Week, "7D"), (RangeKey::Month, "30D"), (RangeKey::All, "ALL"), (RangeKey::Custom, "CUSTOM")];

    pub fn param(self) -> &'static str {
        match self {
            RangeKey::Week => "7d",
            RangeKey::Month => "30d",
            RangeKey::All => "all",
            RangeKey::Custom => "custom",
        }
    }
}

// ---------------------------------------------------------------- The summary (schema types)

/// A group's volume and results.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub label: String,
    pub count: u32,
    pub staked: f64,
    /// Realized: settled Predictions only.
    pub pnl: f64,
    pub won: u32,
    pub lost: u32,
}

impl Line {
    fn new(label: &str) -> Line {
        Line { label: label.into(), ..Line::default() }
    }

    fn add(&mut self, e: &RecordEntry) {
        self.count += 1;
        self.staked += e.cost;
        if e.status != "open" {
            self.pnl += e.pnl.unwrap_or(0.0);
        }
        match e.result.as_deref() {
            Some("won") => self.won += 1,
            Some("lost") => self.lost += 1,
            _ => {}
        }
    }

    pub fn win_rate(&self) -> Option<f64> {
        (self.won + self.lost > 0).then(|| self.won as f64 / (self.won + self.lost) as f64)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    #[serde(flatten)]
    pub line: Line,
    pub open: u32,
    pub open_staked: f64,
    pub settled: u32,
    pub avg_stake: f64,
    pub roi: Option<f64>,
    pub best: Option<RecordEntry>,
    pub worst: Option<RecordEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Won,
    Lost,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Streak {
    pub kind: Outcome,
    pub length: u32,
}

#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Legs {
    pub won: u32,
    pub lost: u32,
    pub by_market: Vec<Line>,
}

/// A day of the trend: volume made that day, P&L settled that day.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DayPoint {
    /// The Viewer's day, YYYY-MM-DD.
    pub day: String,
    pub staked: f64,
    pub pnl: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Good,
    Bad,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Insight {
    pub tone: Tone,
    pub text: String,
}

/// What the Record shows for a range.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub totals: Totals,
    pub streak: Option<Streak>,
    pub longest_win: u32,
    pub by_sport: Vec<Line>,
    pub by_market: Vec<Line>,
    pub by_combo_size: Vec<Line>,
    pub legs: Legs,
    /// Combos lost by a single Leg.
    pub near_misses: u32,
    pub days: Vec<DayPoint>,
    pub insights: Vec<Insight>,
}

/// Bets bought in at a similar chance, and how often they won.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Bucket {
    pub from: f64,
    pub to: f64,
    /// The average chance they bought in at.
    pub implied: f64,
    /// How often they won.
    pub actual: f64,
    pub won: u32,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
pub struct Calibration {
    pub buckets: Vec<Bucket>,
    /// Wins above (or below) what the odds implied, as a share of bets.
    pub edge: Option<f64>,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Counted {
    pub key: RangeKey,
    /// The instants counted, `from` inclusive and `to` exclusive (null: open).
    pub from: Option<String>,
    pub to: Option<String>,
}

/// `GET /predictions/record/summary`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordSummary {
    pub linked: bool,
    pub range: Counted,
    pub time_zone: String,
    pub record: Record,
    pub calibration: Calibration,
}

/// What to ask the summary for: a range, a custom one's days (both included), the Mac's zone.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordQuery {
    pub range: RangeKey,
    pub custom: (NaiveDate, NaiveDate),
    pub tz: String,
}

impl RecordQuery {
    pub fn params(&self) -> Vec<(&'static str, String)> {
        let mut q = vec![("range", self.range.param().to_string()), ("tz", self.tz.clone())];
        if self.range == RangeKey::Custom {
            q.push(("from", self.custom.0.format("%Y-%m-%d").to_string()));
            q.push(("to", self.custom.1.format("%Y-%m-%d").to_string()));
        }
        q
    }
}

// ---------------------------------------------------------------- One Prediction's odds

/// A Scoring Play in one of a Prediction's Games: what moved its odds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PredictionMove {
    pub at: String,
    /// "Touchdown", "Home run".
    pub headline: String,
    pub description: String,
    /// The scoring team's abbreviation and colour, when the play has a side.
    pub team: Option<String>,
    pub color: Option<String>,
}

/// `GET /predictions/{id}`: its odds over the window and the plays that moved them.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PredictionDetail {
    /// The Viewer's side's chance, a point a minute, oldest first.
    pub history: Vec<Point>,
    pub entry_chance: Option<f64>,
    /// At most 60, oldest first.
    pub moves: Vec<PredictionMove>,
    /// Its image to share: a win's, or one's cashed out at a profit, when that's certain and none of it is left. An older server says nothing.
    #[serde(default)]
    pub share: Option<Posters>,
}

/// A Prediction that made money, to share, as a post and a story, with the amounts and without.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Posters {
    pub post: Poster,
    pub story: Poster,
    pub hidden_post: Poster,
    pub hidden_story: Poster,
}

/// An image as the marks that make it (src/lib/kalshi/poster.ts), handed on as they came to what draws them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Poster {
    pub width: u32,
    pub height: u32,
    pub background: String,
    pub marks: Vec<serde_json::Value>,
}

impl Poster {
    /// Everything written on it, for who can't see it.
    pub fn words(&self) -> String {
        let said: Vec<&str> = self.marks.iter().filter_map(|m| m.get("text")?.as_str()).filter(|t| !t.is_empty()).collect();
        said.join(", ")
    }
}

/// How far back the Prediction pane's odds chart reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OddsWindow {
    /// Since it was made (the web sheet's only view).
    #[default]
    Life,
    /// The last 24 hours: what `/predictions` sends with each card.
    Day,
}

impl OddsWindow {
    pub const ALL: [(OddsWindow, &'static str); 2] = [(OddsWindow::Life, "SINCE YOU GOT IN"), (OddsWindow::Day, "LAST DAY")];

    pub fn param(self) -> &'static str {
        match self {
            OddsWindow::Life => "life",
            OddsWindow::Day => "day",
        }
    }
}

impl Client {
    pub fn record_summary(&self, q: &RecordQuery) -> Result<RecordSummary, Error> {
        let params = q.params();
        let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.get("/api/v1/predictions/record/summary", &refs)
    }

    pub fn prediction_detail(&self, id: &str, window: OddsWindow) -> Result<PredictionDetail, Error> {
        self.get(&format!("/api/v1/predictions/{id}"), &[("window", window.param())])
    }
}

/// The Mac's IANA zone ("America/New_York"), from /etc/localtime; UTC when it can't be read.
/// An iPhone's link may not name its zone: the system is asked there.
pub fn local_zone() -> String {
    #[cfg(feature = "phone")]
    if let Ok(z) = iana_time_zone::get_timezone() {
        return z;
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| {
            let s = p.to_string_lossy().into_owned();
            s.split("zoneinfo/").nth(1).map(str::to_string)
        })
        .filter(|z| !z.is_empty() && z.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c)))
        .unwrap_or_else(|| "UTC".into())
}

// ---------------------------------------------------------------- Calibration (on the device)

/// One settled bet for calibration: the chance in, and whether it won.
pub struct Called {
    pub chance: f64,
    pub won: bool,
}

/// A bucket with fewer bets than this joins its neighbour.
const MIN_BUCKET: usize = 3;

/// "Are you beating the odds?" (the web's calibrationOf): settled won-or-lost bets bucketed by
/// tenths of the chance they were bought at, thin buckets merged forward (a thin last one into
/// the one before). Sure things (0 or 1) say nothing and are left out.
pub fn calibration(decided: &[Called]) -> Calibration {
    let decided: Vec<&Called> = decided.iter().filter(|c| c.chance > 0.0 && c.chance < 1.0).collect();
    if decided.is_empty() {
        return Calibration::default();
    }
    type Span<'a> = (f64, f64, Vec<&'a Called>);
    let mut tenths: Vec<Span> = (0..10).map(|i| (i as f64 / 10.0, (i + 1) as f64 / 10.0, vec![])).collect();
    for c in &decided {
        tenths[((c.chance * 10.0).floor() as usize).min(9)].2.push(c);
    }
    let mut merged: Vec<Span> = vec![];
    let mut open: Option<Span> = None;
    for t in tenths {
        if t.2.is_empty() && open.is_none() {
            continue;
        }
        let next = match open.take() {
            Some((from, _, mut e)) => {
                e.extend(t.2);
                (from, t.1, e)
            }
            None => t,
        };
        if next.2.len() >= MIN_BUCKET { merged.push(next) } else { open = Some(next) }
    }
    if let Some(o) = open.filter(|o| !o.2.is_empty()) {
        match merged.pop() {
            Some((from, _, mut e)) => {
                e.extend(o.2);
                merged.push((from, o.1, e));
            }
            None => merged.push(o),
        }
    }
    let buckets = merged
        .into_iter()
        .map(|(from, to, e)| {
            let won = e.iter().filter(|c| c.won).count();
            Bucket {
                from,
                to,
                implied: e.iter().map(|c| c.chance).sum::<f64>() / e.len() as f64,
                actual: won as f64 / e.len() as f64,
                won: won as u32,
                count: e.len() as u32,
            }
        })
        .collect();
    let edge = decided.iter().map(|c| if c.won { 1.0 } else { 0.0 } - c.chance).sum::<f64>() / decided.len() as f64;
    Calibration { buckets, edge: Some(edge), count: decided.len() as u32 }
}

// ---------------------------------------------------------------- Fake server (demo, tests)

/// The summary the server would send, built from entries by the same rules (record.ts), so
/// demo mode and tests have a Record without a server.
pub mod fake {
    use std::collections::BTreeMap;

    use super::*;

    /// Made at or after `from`, before `to`.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Range {
        pub from: Option<DateTime<Utc>>,
        pub to: Option<DateTime<Utc>>,
    }

    impl Range {
        /// recordRange: 7 or 30 days back from now, all, or whole custom days in `tz`.
        pub fn of<Tz: TimeZone>(key: RangeKey, now: DateTime<Utc>, custom: (NaiveDate, NaiveDate), tz: &Tz) -> Range {
            let start = |d: NaiveDate| {
                tz.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default()).earliest().map(|t| t.with_timezone(&Utc))
            };
            match key {
                RangeKey::Week => Range { from: Some(now - chrono::Duration::days(7)), to: None },
                RangeKey::Month => Range { from: Some(now - chrono::Duration::days(30)), to: None },
                RangeKey::All => Range::default(),
                RangeKey::Custom => Range { from: start(custom.0), to: custom.1.succ_opt().and_then(start) },
            }
        }

        fn holds(&self, at: &str) -> bool {
            let Some(t) = parse(at) else { return false };
            self.from.is_none_or(|f| t >= f) && self.to.is_none_or(|e| t < e)
        }
    }

    fn parse(t: &str) -> Option<DateTime<Utc>> {
        DateTime::parse_from_rfc3339(t).ok().map(|d| d.with_timezone(&Utc))
    }

    pub fn summary<Tz: TimeZone>(
        all: &[RecordEntry],
        key: RangeKey,
        now: DateTime<Utc>,
        custom: (NaiveDate, NaiveDate),
        tz: &Tz,
    ) -> RecordSummary {
        let range = Range::of(key, now, custom, tz);
        let called: Vec<Called> = all
            .iter()
            .filter(|e| range.holds(&e.made_at))
            .filter_map(|e| {
                let won = match e.result.as_deref() {
                    Some("won") => true,
                    Some("lost") => false,
                    _ => return None,
                };
                e.entry_chance.map(|chance| Called { chance, won })
            })
            .collect();
        RecordSummary {
            linked: true,
            range: Counted { key, from: range.from.map(|t| t.to_rfc3339()), to: range.to.map(|t| t.to_rfc3339()) },
            time_zone: "UTC".into(),
            record: build(all, range, tz),
            calibration: calibration(&called),
        }
    }

    pub fn sport_of(series: &str) -> &'static str {
        for (p, s) in [("KXNCAAF", "College football"), ("KXNFL", "NFL"), ("KXMLB", "MLB"), ("KXNBA", "NBA"), ("KXNHL", "NHL")] {
            if series.starts_with(p) {
                return s;
            }
        }
        "Other"
    }

    pub fn market_of(leg: &RecordLeg) -> &'static str {
        let mut s = leg.series.as_str();
        for p in ["KXNCAAF", "KXNFL", "KXMLB", "KXNBA", "KXNHL", "KXNPB"] {
            if let Some(rest) = s.strip_prefix(p) {
                s = rest;
                break;
            }
        }
        if s.ends_with("RFI") {
            "First inning"
        } else if s.contains("SPREAD") {
            "Spread"
        } else if s.contains("TOTAL") {
            "Total"
        } else if s == "GAME" || s == "MATCH" || leg.series.ends_with("MATCH") {
            "Winner"
        } else if leg.player_prop || ["TD", "TDS", "YDS", "REC", "KS", "GOAL", "HR", "HITS", "PTS"].iter().any(|x| s.ends_with(x)) {
            "Player prop"
        } else {
            "Other"
        }
    }

    fn group(entries: &[&RecordEntry], key: impl Fn(&RecordEntry) -> String) -> Vec<Line> {
        let mut lines: Vec<Line> = vec![];
        for e in entries {
            let k = key(e);
            match lines.iter_mut().find(|l| l.label == k) {
                Some(l) => l.add(e),
                None => {
                    let mut l = Line::new(&k);
                    l.add(e);
                    lines.push(l);
                }
            }
        }
        lines.sort_by(|a, b| b.staked.total_cmp(&a.staked));
        lines
    }

    pub fn build<Tz: TimeZone>(all: &[RecordEntry], range: Range, tz: &Tz) -> Record {
        let entries: Vec<&RecordEntry> = all.iter().filter(|e| range.holds(&e.made_at)).collect();
        let mut totals = Line::new("All");
        for e in &entries {
            totals.add(e);
        }
        let settled: Vec<&RecordEntry> = entries.iter().copied().filter(|e| e.status != "open").collect();
        let open: Vec<&RecordEntry> = entries.iter().copied().filter(|e| e.status == "open").collect();
        let settled_staked: f64 = settled.iter().map(|e| e.cost).sum();
        let best =
            settled.iter().filter(|e| e.pnl.is_some_and(|p| p > 0.0)).max_by(|a, b| a.pnl.unwrap_or(0.0).total_cmp(&b.pnl.unwrap_or(0.0)));
        let worst =
            settled.iter().filter(|e| e.pnl.is_some_and(|p| p < 0.0)).min_by(|a, b| a.pnl.unwrap_or(0.0).total_cmp(&b.pnl.unwrap_or(0.0)));

        let mut decided: Vec<&RecordEntry> =
            settled.iter().copied().filter(|e| matches!(e.result.as_deref(), Some("won") | Some("lost"))).collect();
        decided.sort_by(|a, b| a.settled_at.as_deref().unwrap_or(&a.made_at).cmp(b.settled_at.as_deref().unwrap_or(&b.made_at)));
        let (mut streak, mut longest_win, mut run) = (None::<Streak>, 0, 0);
        for e in decided {
            let kind = if e.result.as_deref() == Some("won") { Outcome::Won } else { Outcome::Lost };
            let length = streak.as_ref().filter(|s| s.kind == kind).map(|s| s.length + 1).unwrap_or(1);
            streak = Some(Streak { kind, length });
            run = if kind == Outcome::Won { run + 1 } else { 0 };
            longest_win = longest_win.max(run);
        }

        let combos: Vec<&RecordEntry> = entries.iter().copied().filter(|e| e.kind == "combo").collect();
        let legs: Vec<&RecordLeg> = entries.iter().flat_map(|e| &e.legs).collect();
        let mut leg_lines: Vec<Line> = vec![];
        for l in &legs {
            let k = market_of(l);
            let i = leg_lines.iter().position(|x| x.label == k).unwrap_or_else(|| {
                leg_lines.push(Line::new(k));
                leg_lines.len() - 1
            });
            leg_lines[i].count += 1;
            match l.status.as_str() {
                "won" => leg_lines[i].won += 1,
                "lost" => leg_lines[i].lost += 1,
                _ => {}
            }
        }
        leg_lines.sort_by_key(|l| std::cmp::Reverse(l.count));
        let near_misses = combos
            .iter()
            .filter(|e| e.result.as_deref() == Some("lost") && e.legs.iter().filter(|l| l.status == "lost").count() == 1)
            .count();

        let day = |at: &str| parse(at).map(|t| t.with_timezone(tz).date_naive());
        let mut days: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
        for e in &entries {
            if let Some(d) = day(&e.made_at) {
                days.entry(d).or_default().0 += e.cost;
            }
            if e.status != "open"
                && let (Some(p), Some(d)) = (e.pnl, day(e.settled_at.as_deref().unwrap_or(&e.made_at)))
            {
                days.entry(d).or_default().1 += p;
            }
        }
        let sport_key = |e: &RecordEntry| {
            let mut s: Vec<&str> = e.legs.iter().map(|l| sport_of(&l.series)).collect();
            s.sort();
            s.dedup();
            match s.len() {
                0 => "Other".to_string(),
                1 => s[0].to_string(),
                _ => "Mixed".to_string(),
            }
        };
        let market_key = |e: &RecordEntry| {
            if e.kind == "combo" { "Combo".to_string() } else { e.legs.first().map(market_of).unwrap_or("Other").to_string() }
        };
        let mut by_combo_size = group(&combos, |e| if e.legs.len() >= 6 { "6+ legs".into() } else { format!("{} legs", e.legs.len()) });
        by_combo_size
            .sort_by_key(|l| l.label.split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(99));
        let mut r = Record {
            totals: Totals {
                open: open.len() as u32,
                open_staked: open.iter().map(|e| e.cost).sum(),
                settled: settled.len() as u32,
                avg_stake: if entries.is_empty() { 0.0 } else { totals.staked / entries.len() as f64 },
                roi: (settled_staked > 0.0).then(|| totals.pnl / settled_staked),
                best: best.map(|e| (*e).clone()),
                worst: worst.map(|e| (*e).clone()),
                line: totals,
            },
            streak,
            longest_win,
            by_sport: group(&entries, sport_key),
            by_market: group(&entries, market_key),
            by_combo_size,
            legs: Legs {
                won: legs.iter().filter(|l| l.status == "won").count() as u32,
                lost: legs.iter().filter(|l| l.status == "lost").count() as u32,
                by_market: leg_lines,
            },
            near_misses: near_misses as u32,
            days: days.into_iter().map(|(d, (staked, pnl))| DayPoint { day: d.format("%Y-%m-%d").to_string(), staked, pnl }).collect(),
            insights: vec![],
        };
        r.insights = insights(&r);
        r
    }

    fn money(n: f64) -> String {
        format!("{}${:.*}", if n < 0.0 { "−" } else { "+" }, if n.abs() >= 100.0 { 0 } else { 2 }, n.abs())
    }

    fn pct(n: f64) -> String {
        format!("{}%", (n * 100.0).round())
    }

    fn insights(r: &Record) -> Vec<Insight> {
        let mut out = vec![];
        let decided = |l: &Line| l.won + l.lost >= 3;
        let mut single = Line::new("Singles");
        for l in r.by_market.iter().filter(|l| l.label != "Combo") {
            single.won += l.won;
            single.lost += l.lost;
            single.pnl += l.pnl;
        }
        let combo = r.by_market.iter().find(|l| l.label == "Combo");
        if let Some(c) = combo.filter(|c| decided(c) && decided(&single)) {
            let better = if c.pnl > single.pnl { "Combos" } else { "Singles" };
            let verdict = if c.pnl.max(single.pnl) > 0.0 {
                format!("{better} are doing more for you.")
            } else {
                format!("{better} are costing you less.")
            };
            out.push(Insight {
                tone: Tone::Neutral,
                text: format!(
                    "Singles hit {} ({}); combos {} ({}). {verdict}",
                    pct(single.win_rate().unwrap_or(0.0)),
                    money(single.pnl),
                    pct(c.win_rate().unwrap_or(0.0)),
                    money(c.pnl)
                ),
            });
        }
        let sports: Vec<&Line> = r.by_sport.iter().filter(|l| decided(l) && l.label != "Other" && l.label != "Mixed").collect();
        if sports.len() > 1 {
            let best = sports.iter().max_by(|a, b| a.pnl.total_cmp(&b.pnl)).copied();
            let worst = sports.iter().min_by(|a, b| a.pnl.total_cmp(&b.pnl)).copied();
            if let Some(b) = best.filter(|b| b.pnl > 0.0) {
                out.push(Insight {
                    tone: Tone::Good,
                    text: format!("{} is your best: {} on {} predictions.", b.label, money(b.pnl), b.count),
                });
            }
            if let Some(w) = worst.filter(|w| w.pnl < 0.0 && Some(w.label.as_str()) != best.map(|b| b.label.as_str())) {
                out.push(Insight { tone: Tone::Bad, text: format!("{} is costing you: {} on {}.", w.label, money(w.pnl), w.count) });
            }
        }
        if r.near_misses >= 2 {
            let lost = combo.map(|c| c.lost).unwrap_or(0);
            out.push(Insight { tone: Tone::Neutral, text: format!("{} of {lost} lost combos missed by a single leg.", r.near_misses) });
        }
        let leg_markets: Vec<&Line> = r.legs.by_market.iter().filter(|l| decided(l)).collect();
        if leg_markets.len() > 1
            && let Some(weak) = leg_markets.iter().min_by(|a, b| a.win_rate().unwrap_or(0.0).total_cmp(&b.win_rate().unwrap_or(0.0)))
        {
            out.push(Insight {
                tone: Tone::Bad,
                text: format!("{} legs hit least often: {} of {}.", weak.label, pct(weak.win_rate().unwrap_or(0.0)), weak.won + weak.lost),
            });
        }
        let sizes: Vec<&Line> = r.by_combo_size.iter().filter(|l| l.count >= 3).collect();
        if sizes.len() > 1
            && let Some(sweet) = sizes.iter().max_by(|a, b| a.pnl.total_cmp(&b.pnl))
        {
            out.push(Insight {
                tone: if sweet.pnl >= 0.0 { Tone::Good } else { Tone::Neutral },
                text: format!(
                    "Your best combo size is {}: {} of {} won, {}.",
                    sweet.label,
                    sweet.won,
                    sweet.won + sweet.lost,
                    money(sweet.pnl)
                ),
            });
        }
        out.truncate(5);
        out
    }

    /// Sixty-odd days of a Viewer's Predictions, across sports, markets and combo sizes.
    pub fn entries(now: DateTime<Utc>) -> Vec<RecordEntry> {
        let series = ["KXNBAGAME", "KXNFLSPREAD", "KXMLBGAME", "KXNHLGAME", "KXNBATOTAL", "KXNFLANYTD", "KXNCAAFGAME", "KXMLBRFI"];
        (0..90u32)
            .map(|i| {
                let n = i * 7 + 3;
                let made = now - chrono::Duration::hours((i as i64) * 15 + 2);
                let combo = i % 4 == 3;
                let open = i < 3;
                let chance = 0.18 + (n % 13) as f64 * 0.055;
                let won = ((n * 37) % 100) as f64 / 100.0 < chance + 0.04;
                let legs: Vec<RecordLeg> = (0..if combo { 2 + (i % 5) as usize } else { 1 })
                    .map(|j| {
                        let s = series[((n as usize) + j * 3) % series.len()];
                        let status = if open {
                            "pending"
                        } else if won || j > 0 {
                            "won"
                        } else {
                            "lost"
                        };
                        RecordLeg { series: s.into(), player_prop: s == "KXNFLANYTD", status: status.into() }
                    })
                    .collect();
                let cost = 5.0 + (n % 9) as f64 * 3.5;
                let entry_chance = if combo { chance * 0.4 } else { chance };
                RecordEntry {
                    id: format!("demo_{i}"),
                    kind: if combo { "combo" } else { "single" }.into(),
                    title: String::new(),
                    cost,
                    status: if open { "open" } else { "settled" }.into(),
                    result: (!open).then(|| if won { "won" } else { "lost" }.into()),
                    pnl: (!open).then(|| if won { cost * (1.0 / entry_chance - 1.0) * 0.97 } else { -cost }),
                    made_at: made.to_rfc3339(),
                    settled_at: (!open).then(|| (made + chrono::Duration::hours(4)).to_rfc3339()),
                    entry_chance: Some(entry_chance),
                    legs,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn entry(
        id: &str,
        kind: &str,
        cost: f64,
        result: Option<&str>,
        pnl: Option<f64>,
        made: &str,
        chance: f64,
        legs: &[(&str, &str)],
    ) -> RecordEntry {
        RecordEntry {
            id: id.into(),
            kind: kind.into(),
            title: String::new(),
            cost,
            status: if result.is_some() { "settled" } else { "open" }.into(),
            result: result.map(Into::into),
            pnl,
            made_at: made.into(),
            settled_at: result.map(|_| made.to_string()),
            entry_chance: Some(chance),
            legs: legs.iter().map(|(s, st)| RecordLeg { series: (*s).into(), player_prop: false, status: (*st).into() }).collect(),
        }
    }

    #[test]
    fn a_sale_counts_what_it_made() {
        let mut sold = entry("s", "single", 6.0, None, Some(3.4), "2026-12-04T15:00:00Z", 0.3, &[("KXNBAGAME", "pending")]);
        (sold.status, sold.settled_at) = ("closed".into(), Some(sold.made_at.clone()));
        let r = build(&[sold], Range::default(), &Utc);
        assert_eq!((r.totals.line.pnl, r.totals.line.won, r.totals.line.lost, r.totals.settled), (3.4, 0, 0, 1));
        assert_eq!(r.totals.roi, Some(3.4 / 6.0));
    }

    fn sample() -> Vec<RecordEntry> {
        vec![
            entry("a", "single", 10.0, Some("won"), Some(8.0), "2026-12-04T15:00:00Z", 0.55, &[("KXNBAGAME", "won")]),
            entry("b", "single", 20.0, Some("lost"), Some(-20.0), "2026-12-03T15:00:00Z", 0.6, &[("KXNFLSPREAD", "lost")]),
            entry("c", "combo", 5.0, Some("lost"), Some(-5.0), "2026-12-02T15:00:00Z", 0.1, &[("KXNBAGAME", "won"), ("KXNHLGAME", "lost")]),
            entry("d", "single", 7.0, None, None, "2026-12-05T15:00:00Z", 0.4, &[("KXMLBRFI", "pending")]),
            entry("old", "single", 99.0, Some("won"), Some(50.0), "2026-10-01T15:00:00Z", 0.5, &[("KXNBAGAME", "won")]),
        ]
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-05T20:00:00Z").unwrap().with_timezone(&Utc)
    }

    fn days(a: u32, b: u32) -> (NaiveDate, NaiveDate) {
        (NaiveDate::from_ymd_opt(2026, 12, a).unwrap(), NaiveDate::from_ymd_opt(2026, 12, b).unwrap())
    }

    fn schema(name: &str) -> serde_json::Value {
        let p = format!("{}/../api/schema/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn the_fake_counts_as_build_record_does() {
        let s = summary(&sample(), RangeKey::Week, now(), days(1, 5), &Utc);
        let t = &s.record.totals;
        assert_eq!((t.line.count, t.open, t.settled, t.line.won, t.line.lost), (4, 1, 3, 1, 2));
        assert_eq!((t.line.staked, t.line.pnl), (42.0, -17.0));
        assert!((t.roi.unwrap() - (-17.0 / 35.0)).abs() < 1e-9);
        assert_eq!(t.best.as_ref().map(|e| e.id.as_str()), Some("a"));
        assert_eq!(t.worst.as_ref().map(|e| e.id.as_str()), Some("b"));
        assert_eq!(s.record.streak, Some(Streak { kind: Outcome::Won, length: 1 }));
        assert_eq!(s.record.near_misses, 1);
        assert_eq!(s.record.by_market.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Spread", "Winner", "First inning", "Combo"]);
        assert_eq!(s.record.days.len(), 4);
        assert_eq!(summary(&sample(), RangeKey::All, now(), days(1, 5), &Utc).record.totals.line.count, 5);
        let custom = summary(&sample(), RangeKey::Custom, now(), days(3, 4), &Utc);
        assert_eq!(custom.record.totals.line.count, 2);
    }

    #[test]
    fn calibration_merges_thin_buckets_like_calibration_of() {
        let called = |c: f64, won: bool| Called { chance: c, won };
        let cal = calibration(&[
            called(0.05, false),
            called(0.12, true),
            called(0.15, false),
            called(0.55, true),
            called(0.52, true),
            called(0.58, false),
            called(0.95, true),
            called(1.0, true),
        ]);
        assert_eq!(cal.count, 7);
        assert_eq!(cal.buckets.iter().map(|b| (b.count, b.won)).collect::<Vec<_>>(), [(3, 1), (4, 3)]);
        assert_eq!((cal.buckets[0].from, cal.buckets[1].to), (0.0, 1.0));
        let edge = ((0.0 - 0.05) + (1.0 - 0.12) + (0.0 - 0.15) + (1.0 - 0.55) + (1.0 - 0.52) + (0.0 - 0.58) + (1.0 - 0.95)) / 7.0;
        assert!((cal.edge.unwrap() - edge).abs() < 1e-9);
        assert_eq!(calibration(&[]).edge, None);
    }

    #[test]
    fn markets_and_sports_from_series() {
        let leg = |s: &str| RecordLeg { series: s.into(), player_prop: false, status: "won".into() };
        assert_eq!(market_of(&leg("KXMLBRFI")), "First inning");
        assert_eq!(market_of(&leg("KXNFLSPREAD")), "Spread");
        assert_eq!(market_of(&leg("KXNBAGAME")), "Winner");
        assert_eq!(market_of(&leg("KXNFLANYTD")), "Player prop");
        assert_eq!(sport_of("KXNCAAFGAME"), "College football");
    }

    #[test]
    fn queries_say_what_the_server_takes() {
        let q = RecordQuery { range: RangeKey::Custom, custom: days(1, 5), tz: "America/New_York".into() };
        assert_eq!(
            q.params(),
            vec![("range", "custom".into()), ("tz", "America/New_York".into()), ("from", "2026-12-01".into()), ("to", "2026-12-05".into())]
        );
        let q = RecordQuery { range: RangeKey::Month, ..q };
        assert_eq!(q.params().len(), 2);
        let input = schema("prediction-record-summary.input");
        let keys: Vec<&str> = input["properties"]["range"]["enum"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(keys, RangeKey::ALL.iter().map(|(k, _)| k.param()).collect::<Vec<_>>());
        let windows = &schema("prediction-detail.input")["properties"]["window"]["enum"];
        assert_eq!(windows, &serde_json::json!(["life", "day"]));
        assert!(!local_zone().is_empty());
    }

    /// The fields read are the schema's, under the same names; and every field the schema
    /// requires is one these types read (or a RecordEntry's, read by accounts.rs).
    #[test]
    fn types_match_the_summary_and_detail_schemas() {
        let s = schema("prediction-record-summary.response");
        let d = &s["$defs"];
        // Sorted here: serde_json's maps keep insertion order when a dependency (tear-pbt, in
        // tests) turns on its preserve_order feature.
        let props = |v: &serde_json::Value| -> Vec<String> {
            let mut keys: Vec<String> = v["properties"].as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        fn sorted(mut v: Vec<&'static str>) -> Vec<&'static str> {
            v.sort();
            v
        }
        assert_eq!(props(&d["RecordSummary"]), sorted(vec!["linked", "range", "timeZone", "record", "calibration"]));
        let rec = props(&d["Record"]);
        for f in ["totals", "streak", "longestWin", "bySport", "byMarket", "byComboSize", "legs", "nearMisses", "days", "insights"] {
            assert!(rec.contains(&f.to_string()), "Record.{f}");
        }
        let totals = props(&d["Record"]["properties"]["totals"]);
        for f in ["label", "count", "staked", "pnl", "won", "lost", "open", "openStaked", "settled", "avgStake", "roi", "best", "worst"] {
            assert!(totals.contains(&f.to_string()), "totals.{f}");
        }
        let entry = props(&d["RecordEntry"]);
        for f in ["id", "kind", "title", "cost", "status", "result", "pnl", "madeAt", "settledAt", "entryChance", "legs"] {
            assert!(entry.contains(&f.to_string()), "RecordEntry.{f}");
        }
        let cal = props(&d["Calibration"]);
        assert_eq!(cal, sorted(vec!["buckets", "edge", "count"]));
        let detail = schema("prediction-detail.response");
        assert_eq!(props(&detail["$defs"]["PredictionDetail"]), sorted(vec!["history", "entryChance", "moves", "share"]));
        assert_eq!(props(&detail["$defs"]["PredictionMove"]), sorted(vec!["at", "headline", "description", "team", "color"]));
    }

    /// A summary as the server writes it decodes.
    #[test]
    fn a_server_summary_decodes() {
        let json = serde_json::json!({
            "linked": true,
            "range": { "key": "7d", "from": "2026-11-28T20:00:00.000Z", "to": null },
            "timeZone": "America/New_York",
            "record": {
                "totals": { "label": "All", "count": 2, "staked": 30, "pnl": -12, "won": 1, "lost": 1, "open": 0, "openStaked": 0,
                            "settled": 2, "avgStake": 15, "roi": -0.4,
                            "best": { "id": "a", "kind": "single", "title": "Knicks", "cost": 10, "status": "settled", "result": "won",
                                      "pnl": 8, "madeAt": "2026-12-04T15:00:00Z", "settledAt": null, "entryChance": 0.55,
                                      "legs": [{ "series": "KXNBAGAME", "playerProp": false, "status": "won" }] },
                            "worst": null },
                "streak": { "kind": "lost", "length": 1 }, "longestWin": 1,
                "bySport": [{ "label": "NBA", "count": 2, "staked": 30, "pnl": -12, "won": 1, "lost": 1 }],
                "byMarket": [], "byComboSize": [], "legs": { "won": 1, "lost": 1, "byMarket": [] },
                "nearMisses": 0, "days": [{ "day": "2026-12-04", "staked": 10, "pnl": 8 }],
                "insights": [{ "tone": "good", "text": "NBA is your best." }]
            },
            "calibration": { "buckets": [{ "from": 0.5, "to": 0.7, "implied": 0.57, "actual": 0.5, "won": 1, "count": 2 }], "edge": -0.07, "count": 2 }
        });
        let s: RecordSummary = serde_json::from_value(json).unwrap();
        assert_eq!(s.range.key, RangeKey::Week);
        assert_eq!(s.record.totals.line.label, "All");
        assert_eq!(s.record.totals.best.map(|b| b.legs.len()), Some(1));
        assert_eq!(s.record.insights[0].tone, Tone::Good);
        let d: PredictionDetail = serde_json::from_value(serde_json::json!({
            "history": [{ "at": "2026-12-05T19:00", "chance": 0.5 }], "entryChance": null,
            "moves": [{ "at": "2026-12-05T19:01:00Z", "headline": "Touchdown", "description": "…", "team": "KC", "color": "#e31837" }]
        }))
        .unwrap();
        assert_eq!(d.moves[0].team.as_deref(), Some("KC"));
    }

    #[test]
    fn the_demo_has_something_to_say() {
        let s = summary(&entries(now()), RangeKey::All, now(), days(1, 5), &Utc);
        assert!(s.record.totals.line.count == 90 && s.record.days.len() > 30);
        assert!(!s.record.insights.is_empty());
        assert!(s.calibration.count > 50 && s.calibration.buckets.len() >= 3);
    }
}
