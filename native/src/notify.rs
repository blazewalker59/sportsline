//! Local notifications while the app runs. Remote push (APNs) needs an Apple Developer account,
//! so the app derives Alerts itself from the `/live` events it already receives, at the
//! Viewer's Alert levels (`GET /api/v1/alerts`), with the web's rules: which items alert
//! (`src/lib/push/alerts.ts`), who an item is for and which source wins (`deliver.ts`), and the
//! per-Game cap (`LiveGame.sendAlerts`). macOS asks for permission the first time there's
//! something to show; a click opens the item.
//!
//! The rules are pure and unit-tested. Posting goes through `rune-notify`, which delivers only
//! from the bundled `.app`: a `cargo run` build runs the rules but never shows a banner.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::api::actions::ActionError;
use crate::api::{Client, Error, ItemKind, ItemStatus, League, Significance, TimelineEvent, TimelineItem};

// ---------------------------------------------------------------- Levels (entitySchemas.ts)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FollowingLevel {
    Scores,
    Finals,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PredictionLevel {
    Key,
    Scores,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FantasyLevel {
    Key,
    Mine,
    Off,
}

/// How much each source sends (CONTEXT.md, "Alert level"): `alerts.response.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertLevels {
    pub following: FollowingLevel,
    pub predictions: PredictionLevel,
    pub fantasy: FantasyLevel,
}

impl Default for AlertLevels {
    /// The web's `DEFAULT_LEVELS`.
    fn default() -> Self {
        AlertLevels { following: FollowingLevel::Scores, predictions: PredictionLevel::Key, fantasy: FantasyLevel::Key }
    }
}

impl AlertLevels {
    /// Every source off: nothing to show, so nothing to ask permission for.
    pub fn all_off(&self) -> bool {
        self.following == FollowingLevel::Off && self.predictions == PredictionLevel::Off && self.fantasy == FantasyLevel::Off
    }
}

impl Client {
    /// The Viewer's Alert levels (the defaults until they change them).
    pub fn alert_levels(&self) -> Result<AlertLevels, Error> {
        self.get("/api/v1/alerts", &[])
    }

    /// Save all three levels (`account` scope; `key` is the action's Idempotency-Key).
    pub fn set_alert_levels(&self, key: &str, levels: AlertLevels) -> Result<AlertLevels, ActionError> {
        let body = serde_json::to_value(levels).map_err(|e| ActionError::Uncertain(e.to_string()))?;
        let v = crate::api::actions::post(self, "/api/v1/alerts", key, &body)?;
        let v = v.ok_or_else(|| ActionError::Uncertain("empty answer".into()))?;
        serde_json::from_value(v).map_err(|e| ActionError::Uncertain(format!("unreadable answer: {e}")))
    }
}

// ---------------------------------------------------------------- Which items alert (alerts.ts)

/// An item older than this when first seen is history, not news.
pub const STALE_MS: i64 = 15 * 60_000;
/// A gain this long by a Starter is a big play for Fantasy.
pub const BIG_GAIN_YARDS: f64 = 25.0;
/// The per-Game cap: at most this many Alerts…
pub const ALERTS_PER_WINDOW: usize = 6;
/// …in this long (Finals always go through).
pub const ALERT_WINDOW_MS: i64 = 15 * 60_000;

pub fn epoch_ms(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso).map(|t| t.timestamp_millis()).unwrap_or(0)
}

fn fresh(item: &TimelineItem, now_ms: i64) -> bool {
    now_ms - epoch_ms(&item.occurred_at) < STALE_MS
}

fn active_play(item: &TimelineItem, now_ms: i64) -> bool {
    item.kind == ItemKind::Play && item.status == ItemStatus::Active && fresh(item, now_ms)
}

/// `/^(?:Q4|H2|(?:\d+)?OT)\b/`: the NBA's fourth quarter, college's second half, or overtime.
fn late_segment(label: &str) -> bool {
    let word: String = label.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let ot = word.strip_suffix("OT").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
    word == "Q4" || word == "H2" || ot
}

/// Basketball lead changes only interrupt when it's close and late.
pub fn nba_clutch(item: &TimelineItem) -> bool {
    if item.league != League::Nba && item.league != League::Cbb {
        return true;
    }
    late_segment(&item.segment_label) && (item.score.away - item.score.home).abs() <= 5.0
}

/// A basketball milestone's label, by the part after `fantasy:` in a credit.
pub fn milestone_label(milestone: &str) -> Option<&'static str> {
    Some(match milestone {
        "points-20" => "20 points",
        "points-30" => "30 points",
        "points-40" => "40 points",
        "rebounds-10" => "Boardman (10 REB)",
        "assists-10" => "Feed machine (10 AST)",
        "steals-5" => "Steal machine (5 STL)",
        "blocks-4" => "Block monster (4 BLK)",
        "double-double" => "Double-double",
        "triple-double" => "Triple-double",
        _ => return None,
    })
}

/// The milestones `detail.credits` gives a Player (any Player when `player_id` is None).
pub fn basketball_milestone_labels(item: &TimelineItem, player_id: Option<&str>) -> Vec<String> {
    let Some(credits) = item.detail.get("credits").and_then(|c| c.as_array()) else { return vec![] };
    credits
        .iter()
        .filter_map(|c| {
            let id = c.get("id")?.as_str()?;
            let credit = c.get("credit")?.as_str()?;
            if player_id.is_some_and(|p| p != id) {
                return None;
            }
            milestone_label(credit.strip_prefix("fantasy:")?).map(str::to_string)
        })
        .collect()
}

/// For a Team or Player Follow: Scoring Plays, Overturns, Finals.
pub fn is_following_alertable(item: &TimelineItem, level: FollowingLevel, now_ms: i64) -> bool {
    if level == FollowingLevel::Off || !fresh(item, now_ms) {
        return false;
    }
    if item.kind == ItemKind::Milestone {
        return item.milestone.as_deref() == Some("final");
    }
    if level == FollowingLevel::Finals {
        return false;
    }
    if item.kind == ItemKind::Overturn {
        return nba_clutch(item);
    }
    item.significance == Some(Significance::Scoring) && item.status == ItemStatus::Active && nba_clutch(item)
}

/// At the "every score" level, a Prediction's Game's Scoring Plays.
pub fn is_prediction_play_alertable(item: &TimelineItem, level: PredictionLevel, now_ms: i64) -> bool {
    level == PredictionLevel::Scores && active_play(item, now_ms) && item.significance == Some(Significance::Scoring) && nba_clutch(item)
}

/// Roles that credit a Player with a play (not holders, tacklers). College football reads as
/// the NFL; college basketball has none (its milestones are the NBA's only).
fn credited(league: League) -> &'static [&'static str] {
    match league {
        League::Nfl | League::Cfb => &["passer", "rusher", "receiver", "returner", "scorer", "patScorer", "kicker"],
        League::Nba => &["shooter"],
        League::Mlb => &["batter"],
        _ => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Mine,
    Opponent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FantasyEventKind {
    Score,
    Big,
    Milestone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FantasyEvent {
    pub kind: FantasyEventKind,
    pub headline: String,
}

fn yards(item: &TimelineItem) -> f64 {
    item.detail.get("yards").and_then(|v| v.as_f64()).unwrap_or(0.0)
}

/// A Fantasy key event for this Starter: their score, an NBA milestone, or (the Viewer's own
/// Starter only) a big play. Kickers count for field goals, not extra points.
pub fn fantasy_event(item: &TimelineItem, player_id: &str, side: Side, level: FantasyLevel, now_ms: i64) -> Option<FantasyEvent> {
    if level == FantasyLevel::Off || (level == FantasyLevel::Mine && side == Side::Opponent) {
        return None;
    }
    if !active_play(item, now_ms) {
        return None;
    }
    if item.league == League::Nba {
        let labels = basketball_milestone_labels(item, Some(player_id));
        return (!labels.is_empty()).then(|| FantasyEvent { kind: FantasyEventKind::Milestone, headline: labels.join(" · ") });
    }
    let credited = credited(item.league);
    let roles: Vec<&str> =
        item.players.iter().filter(|p| p.id == player_id).map(|p| p.role.as_str()).filter(|r| credited.contains(r)).collect();
    if roles.is_empty() {
        return None;
    }
    let field_goal = item.play_type.as_deref().is_some_and(|t| t.to_ascii_lowercase().contains("field goal good"));
    if roles.iter().all(|r| *r == "kicker") && !field_goal {
        return None;
    }
    if item.significance == Some(Significance::Scoring) {
        return Some(FantasyEvent { kind: FantasyEventKind::Score, headline: headline(item) });
    }
    if side == Side::Opponent {
        return None;
    }
    let y = yards(item);
    (item.league == League::Nfl && y >= BIG_GAIN_YARDS)
        .then(|| FantasyEvent { kind: FantasyEventKind::Big, headline: format!("{} yards", js_num(y)) })
}

// ---------------------------------------------------------------- What they say (alerts.ts)

/// A number as JavaScript prints it (`${n}`): whole numbers bare, else as few digits as needed.
pub fn js_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

fn score_line(item: &TimelineItem) -> String {
    format!("{} {}–{} {}", item.away_team.abbreviation, js_num(item.score.away), js_num(item.score.home), item.home_team.abbreviation)
}

const MLB_HIT_SCORING: [(&str, &str); 11] = [
    ("single", "RBI single"),
    ("double", "RBI double"),
    ("triple", "RBI triple"),
    ("sac_fly", "Sac fly"),
    ("sac_bunt", "Sac bunt"),
    ("field_error", "Run scores on an error"),
    ("wild_pitch", "Run scores on a wild pitch"),
    ("passed_ball", "Run scores on a passed ball"),
    ("balk", "Run scores on a balk"),
    ("walk", "Run walks in"),
    ("hit_by_pitch", "Run scores, hit by pitch"),
];

/// A Scoring Play's or Overturn's big line (`scoringHeadline` in `src/lib/timeline/chat.ts`).
pub fn headline(item: &TimelineItem) -> String {
    if item.kind == ItemKind::Overturn {
        return "Overturned".into();
    }
    let t = item.play_type.as_deref().unwrap_or("");
    let lower = t.to_ascii_lowercase();
    let s = match item.league {
        League::Nfl | League::Cfb => match t {
            "Interception Return Touchdown" => "Pick six",
            _ if t.contains("Touchdown") => "Touchdown",
            "Field Goal Good" => "Field goal",
            "Safety" => "Safety",
            _ => "Score",
        },
        League::Mlb => {
            if t == "home_run" {
                "Home run"
            } else {
                MLB_HIT_SCORING.iter().find(|(k, _)| *k == t).map(|(_, v)| *v).unwrap_or("Run scores")
            }
        }
        League::Nhl => match item.detail.get("strength").and_then(|v| v.as_str()) {
            Some("power play") => "Power-play goal",
            Some("shorthanded") => "Shorthanded goal",
            Some("empty net") => "Empty-net goal",
            _ => "Goal",
        },
        League::Nba | League::Cbb => {
            let points = item.detail.get("points").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if lower.contains("free throw") {
                "Free throw"
            } else if points == 3.0 {
                "Three-pointer"
            } else if lower.contains("dunk") {
                "Dunk"
            } else if lower.contains("layup") || lower.contains("finger roll") {
                "Layup"
            } else {
                "Bucket"
            }
        }
    };
    s.to_string()
}

/// `clean` in `src/lib/timeline/format.ts`: NFL descriptions lose their leading formation tags,
/// eligibility reports and long-snapper credits.
pub fn clean(text: &str, league: League) -> String {
    if league != League::Nfl {
        return text.trim().to_string();
    }
    let mut s = text.trim_start();
    // ^(?:\s*\((…Shotgun|Huddle|formation|Pistol…)\))+\s*
    loop {
        let t = s.trim_start();
        let Some(rest) = t.strip_prefix('(') else { break };
        let Some(close) = rest.find(')') else { break };
        let inner = rest[..close].to_ascii_lowercase();
        if inner.contains('(') || !["shotgun", "huddle", "formation", "pistol"].iter().any(|w| inner.contains(w)) {
            break;
        }
        s = &rest[close + 1..];
    }
    let mut out = drop_eligible(s.trim_start());
    out = drop_snapper(&out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\'' | '.' | '-')
}

/// `(?:^|\s)[A-Z]\.[A-Za-z'.-]+ reported in as eligible\.\s*` → " ".
fn drop_eligible(s: &str) -> String {
    const TAIL: &str = " reported in as eligible.";
    let mut out = s.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find(TAIL).map(|i| i + from) {
        // Back over the name to the start or a space.
        let start = out[..at].rfind(|c: char| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
        let name = &out[start..at];
        let mut chars = name.chars();
        let ok = matches!((chars.next(), chars.next()), (Some(a), Some('.')) if a.is_ascii_uppercase())
            && name.len() > 2
            && name[2..].chars().all(is_name_char);
        if !ok {
            from = at + TAIL.len();
            continue;
        }
        let end = at + TAIL.len();
        let end = end + out[end..].len() - out[end..].trim_start().len();
        out.replace_range(start..end, " ");
        from = start;
    }
    out
}

/// `,\s*(?:Center|Holder)-[A-Z]\.[A-Za-z'-]+` → "".
fn drop_snapper(s: &str) -> String {
    let mut out = s.to_string();
    let mut from = 0;
    while let Some(comma) = out[from..].find(',').map(|i| i + from) {
        let after = out[comma + 1..].trim_start();
        let gap = out[comma + 1..].len() - after.len();
        let role = ["Center-", "Holder-"].iter().find(|r| after.starts_with(**r));
        let Some(role) = role else {
            from = comma + 1;
            continue;
        };
        let name = &after[role.len()..];
        let mut chars = name.chars();
        if !matches!((chars.next(), chars.next()), (Some(a), Some('.')) if a.is_ascii_uppercase()) {
            from = comma + 1;
            continue;
        }
        let rest_len =
            name[2..].chars().take_while(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '-')).map(char::len_utf8).sum::<usize>();
        if rest_len == 0 {
            from = comma + 1;
            continue;
        }
        let end = comma + 1 + gap + role.len() + 2 + rest_len;
        out.replace_range(comma..end, "");
        from = comma;
    }
    out
}

fn play_text(item: &TimelineItem) -> String {
    clean(item.description.strip_prefix("Overturned: ").unwrap_or(&item.description), item.league)
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Why an item matters to the Viewer (the web's `AlertReason`).
#[derive(Clone, Debug)]
pub enum Reason<'a> {
    Following,
    Prediction { id: &'a str, prediction: &'a str },
    Fantasy { side: Side, player: &'a str, matchup: Option<&'a str>, league_id: &'a str, event: Option<&'a FantasyEvent> },
}

/// What a click opens: each source its own view, as the web's Alert URLs do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    /// A Follow (or any Final): the Game, the Play over it.
    Game { game_id: String, play_id: Option<String> },
    /// The Prediction's pane.
    Prediction { prediction_id: String },
    /// The Matchup's pane.
    Matchup { league_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalAlert {
    /// The notification id: the Game's, so a newer Alert about it replaces the older one.
    pub tag: String,
    pub title: String,
    pub body: String,
    pub open: OpenTarget,
    pub final_: bool,
}

/// The web's `alertMessage`: the source and why it matters, then the score and the play.
pub fn alert_message(item: &TimelineItem, reason: &Reason<'_>) -> LocalAlert {
    let label = match reason {
        Reason::Following => "FOLLOWING",
        Reason::Prediction { .. } => "PREDICTION",
        Reason::Fantasy { .. } => "FANTASY",
    };
    if item.kind == ItemKind::Milestone {
        return LocalAlert {
            tag: item.game_id.clone(),
            title: format!("{label} · Final"),
            body: item.description.clone(),
            open: OpenTarget::Game { game_id: item.game_id.clone(), play_id: None },
            final_: true,
        };
    }
    let what = match reason {
        Reason::Fantasy { event: Some(e), .. } => e.headline.clone(),
        _ => headline(item),
    };
    let where_ = format!("{} · {}", score_line(item), item.segment_label);
    let (title, body, open) = match reason {
        Reason::Following => {
            let team =
                item.side.map(|s| if s == crate::api::Side::Home { &item.home_team.abbreviation } else { &item.away_team.abbreviation });
            let title = match team {
                Some(t) => format!("{label} · {t} {}", lower_first(&what)),
                None => format!("{label} · {what}"),
            };
            let open = OpenTarget::Game { game_id: item.game_id.clone(), play_id: Some(item.id.clone()) };
            (title, format!("{where_} · {}", play_text(item)), open)
        }
        Reason::Prediction { id, prediction } => (
            format!("{label} · {prediction}"),
            format!("{what} · {where_} · {}", play_text(item)),
            OpenTarget::Prediction { prediction_id: id.to_string() },
        ),
        Reason::Fantasy { side, player, matchup, league_id, .. } => {
            let who = if *side == Side::Mine { "Your" } else { "Opp." };
            let mut parts = vec![play_text(item), score_line(item)];
            parts.extend(matchup.map(str::to_string));
            parts.retain(|p| !p.is_empty());
            (format!("{label} · {who} {player} · {what}"), parts.join(" · "), OpenTarget::Matchup { league_id: league_id.to_string() })
        }
    };
    LocalAlert { tag: item.game_id.clone(), title, body, open, final_: false }
}

// ---------------------------------------------------------------- Who an item is for (deliver.ts)

/// What the Viewer's account has, to match items against: Follows, open Predictions' Games,
/// and the Starters on both sides of their Matchups.
#[derive(Default)]
pub struct NotifyContext {
    pub followed_teams: HashSet<String>,
    pub followed_players: HashSet<String>,
    /// Open Predictions resting on each Game, first first.
    pub predictions: Vec<PredictionRef>,
    pub starters: Vec<Starter>,
}

/// An open Prediction with a Leg in a Game, titled as its Alert names it ("Browns win: 63%").
pub struct PredictionRef {
    pub game_id: String,
    pub id: String,
    pub title: String,
}

/// A Starter in one of the Viewer's Matchups.
pub struct Starter {
    pub player_id: String,
    pub side: Side,
    /// "Sunday Scaries 98–87" (None on a bye).
    pub matchup: Option<String>,
    pub league_id: String,
}

impl NotifyContext {
    fn follows(&self, item: &TimelineItem) -> bool {
        self.followed_teams.contains(&item.away_team.id)
            || self.followed_teams.contains(&item.home_team.id)
            || item.players.iter().any(|p| self.followed_players.contains(&p.id))
    }
}

/// One Alert for an item, the most personal source first: a Starter (the Viewer's own before
/// their opponent's), then a Prediction, then a Follow.
pub fn evaluate(item: &TimelineItem, ctx: &NotifyContext, levels: AlertLevels, now_ms: i64) -> Option<LocalAlert> {
    if item.kind == ItemKind::Play && !item.players.is_empty() {
        let ids: HashSet<&str> = item.players.iter().map(|p| p.id.as_str()).collect();
        for side in [Side::Mine, Side::Opponent] {
            for s in ctx.starters.iter().filter(|s| s.side == side && ids.contains(s.player_id.as_str())) {
                let Some(event) = fantasy_event(item, &s.player_id, side, levels.fantasy, now_ms) else { continue };
                let name =
                    item.players.iter().find(|p| p.id == s.player_id).and_then(|p| p.name.split(' ').next_back()).unwrap_or("player");
                let reason =
                    Reason::Fantasy { side, player: name, matchup: s.matchup.as_deref(), league_id: &s.league_id, event: Some(&event) };
                return Some(alert_message(item, &reason));
            }
        }
    }
    if item.kind == ItemKind::Play
        && item.significance == Some(Significance::Scoring)
        && is_prediction_play_alertable(item, levels.predictions, now_ms)
        && let Some(p) = ctx.predictions.iter().find(|p| p.game_id == item.game_id)
    {
        return Some(alert_message(item, &Reason::Prediction { id: &p.id, prediction: &p.title }));
    }
    // A Final reaches a Player's followers through the Game's teams here (the web also asks
    // which followed Players took part, which the Mac doesn't know).
    if ctx.follows(item) && is_following_alertable(item, levels.following, now_ms) {
        return Some(alert_message(item, &Reason::Following));
    }
    None
}

// ---------------------------------------------------------------- The local client

/// What macOS says about notifications for the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Permission {
    /// Not asked yet: the first Alert asks.
    #[default]
    NotDetermined,
    /// Asked; waiting for the Viewer.
    Asking,
    Allowed,
    Denied,
    /// Not the bundled app (or not macOS): nothing can show.
    Unavailable,
}

impl Permission {
    pub fn from_system(p: rune_notify::Permission) -> Permission {
        match p {
            rune_notify::Permission::Allowed | rune_notify::Permission::Provisional => Permission::Allowed,
            rune_notify::Permission::NotDetermined => Permission::NotDetermined,
            rune_notify::Permission::Denied => Permission::Denied,
            _ => Permission::Unavailable,
        }
    }
}

/// How many items to remember as seen (an item alerts once, revised or not).
const SEEN_MAX: usize = 2048;
/// How many Alerts to hold while the Viewer answers the permission prompt.
const PENDING_MAX: usize = 8;

/// The app's local notifications: the levels, permission, and what's been shown.
#[derive(Default)]
pub struct Notify {
    /// None until `/api/v1/alerts` answers (the defaults until then).
    pub levels: Option<AlertLevels>,
    pub levels_error: Option<String>,
    /// A save on its way.
    pub saving: bool,
    pub permission: Permission,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    /// Alert times by Game, for the cap.
    sent: HashMap<String, Vec<i64>>,
    /// Alerts held while permission is asked (shown if it's granted).
    pub pending: Vec<LocalAlert>,
}

impl Notify {
    pub fn levels(&self) -> AlertLevels {
        self.levels.unwrap_or_default()
    }

    fn first_sight(&mut self, id: &str) -> bool {
        if !self.seen.insert(id.to_string()) {
            return false;
        }
        self.seen_order.push_back(id.to_string());
        if self.seen_order.len() > SEEN_MAX
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        true
    }

    /// The per-Game cap: at most `ALERTS_PER_WINDOW` in `ALERT_WINDOW_MS`, Finals always.
    fn allow(&mut self, game_id: &str, final_: bool, now_ms: i64) -> bool {
        let log = self.sent.entry(game_id.to_string()).or_default();
        log.retain(|t| now_ms - t < ALERT_WINDOW_MS);
        if !final_ && log.len() >= ALERTS_PER_WINDOW {
            return false;
        }
        log.push(now_ms);
        true
    }

    /// Every Alert these `/live` events bring, in order: one an item, never the same item
    /// twice, within the cap. Pure apart from what it remembers.
    pub fn collect(&mut self, events: &[TimelineEvent], ctx: &NotifyContext, now_ms: i64) -> Vec<LocalAlert> {
        let levels = self.levels();
        if levels.all_off() || matches!(self.permission, Permission::Denied | Permission::Unavailable) {
            return vec![];
        }
        let mut out = vec![];
        for e in events {
            let TimelineEvent::Upsert { item } = e else { continue };
            if !self.first_sight(&item.id) {
                continue;
            }
            if let Some(a) = evaluate(item, ctx, levels, now_ms)
                && self.allow(&a.tag, a.final_, now_ms)
            {
                out.push(a);
            }
        }
        out
    }

    /// What to do with new Alerts: post them, or (the first time) hold them and ask.
    pub fn route(&mut self, alerts: Vec<LocalAlert>) -> Route {
        if alerts.is_empty() {
            return Route::Nothing;
        }
        match self.permission {
            Permission::Allowed => Route::Post(alerts),
            Permission::NotDetermined => {
                self.permission = Permission::Asking;
                self.hold(alerts);
                Route::Ask
            }
            Permission::Asking => {
                self.hold(alerts);
                Route::Nothing
            }
            Permission::Denied | Permission::Unavailable => Route::Nothing,
        }
    }

    fn hold(&mut self, alerts: Vec<LocalAlert>) {
        self.pending.extend(alerts);
        let over = self.pending.len().saturating_sub(PENDING_MAX);
        self.pending.drain(..over);
    }

    /// The Viewer answered the prompt: what was held, to post if they allowed it.
    pub fn answered(&mut self, p: Permission) -> Vec<LocalAlert> {
        self.permission = p;
        let held = std::mem::take(&mut self.pending);
        if p == Permission::Allowed { held } else { vec![] }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Nothing,
    Post(Vec<LocalAlert>),
    /// Ask macOS for permission (the Alerts are held meanwhile).
    Ask,
}

// ---------------------------------------------------------------- Posting (rune-notify)

/// The user-info value a click reads back.
pub fn target_key(open: &OpenTarget) -> String {
    match open {
        OpenTarget::Game { game_id, play_id: Some(p) } => format!("game:{game_id}:{p}"),
        OpenTarget::Game { game_id, play_id: None } => format!("game:{game_id}"),
        OpenTarget::Prediction { prediction_id } => format!("prediction:{prediction_id}"),
        OpenTarget::Matchup { league_id } => format!("matchup:{league_id}"),
    }
}

pub fn parse_target(key: &str) -> Option<OpenTarget> {
    let (kind, rest) = key.split_once(':')?;
    Some(match kind {
        "game" => match rest.split_once(':') {
            Some((g, p)) => OpenTarget::Game { game_id: g.into(), play_id: Some(p.into()) },
            None => OpenTarget::Game { game_id: rest.into(), play_id: None },
        },
        "prediction" => OpenTarget::Prediction { prediction_id: rest.into() },
        "matchup" => OpenTarget::Matchup { league_id: rest.into() },
        _ => return None,
    })
}

/// Show Alerts in Notification Center, unless the app is in front (the Timeline shows them).
pub fn post(alerts: &[LocalAlert]) {
    if alerts.is_empty() || !rune_notify::available() || rune_notify::app_focused() {
        return;
    }
    for a in alerts {
        let n = rune_notify::Notification::new(&a.tag, &a.title).body(&a.body).info("open", target_key(&a.open)).sound(true);
        if !rune_notify::post(&n) {
            crate::log::info("notify", format!("couldn't post {}", a.tag));
        }
    }
}

/// At launch, in the bundled app: read the permission, and route clicks to the item.
pub fn install() {
    if !rune_notify::available() {
        crate::backend::on_ui(|s, _| s.fx.notify.permission = Permission::Unavailable);
        return;
    }
    rune_notify::permission(|p| {
        let p = Permission::from_system(p);
        crate::backend::on_ui(move |s, _| {
            if s.fx.notify.permission != Permission::Asking {
                s.fx.notify.permission = p;
            }
        });
    });
    rune_notify::on_click(|click| {
        let Some(target) = click.get("open").and_then(parse_target) else { return };
        crate::backend::on_ui(move |s, tx| {
            rune_notify::bring_to_front();
            s.open_alert(&target);
            tx.animated();
        });
    });
}

/// Ask macOS (the first Alert), then post what was held if the Viewer allows it.
pub fn ask() {
    rune_notify::request_permission(|p| {
        let p = Permission::from_system(p);
        crate::backend::on_ui(move |s, _| {
            let held = s.fx.notify.answered(p);
            post(&held);
        });
    });
}

#[cfg(test)]
mod tests;
