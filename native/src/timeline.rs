//! Client-side Timeline state: the HTTP backlog plus what `/live` delivered since, merged by id
//! (a port of src/lib/timeline/merge.ts); how the Viewer is looking at it (`View`); and the pure
//! rules over both: Highlights, Catch-up (src/lib/timeline/catchup.ts), narrowing to a
//! Prediction or Matchup and the board's Games (src/components/timeline/timelineScope.ts), and
//! the Sports Days the picker offers.

use std::collections::{HashMap, HashSet};

use crate::api::accounts::{FantasyLeague, Prediction};
use crate::api::{GameSummary, ItemKind, ItemStatus, MeFollow, Significance, TimelineEvent, TimelineItem};

#[derive(Default)]
pub struct Timeline {
    pub sports_day: String,
    pub items: HashMap<String, TimelineItem>,
    pub games: HashMap<String, GameSummary>,
    /// Cursor for the next older page; None once the last page is in (or never loaded).
    pub next_before: Option<String>,
    /// Ids that arrived over `/live` (not the backlog), for a "new" marker.
    pub live_ids: Vec<String>,
}

impl Timeline {
    /// Another Scope's items on the same day: the day's Games stay, the items go.
    pub fn rescoped(&self, sports_day: &str) -> Self {
        let mut next = Timeline::new(sports_day);
        if sports_day == self.sports_day {
            next.games = self.games.clone();
        }
        next
    }

    pub fn new(sports_day: &str) -> Self {
        Timeline { sports_day: sports_day.into(), ..Default::default() }
    }

    pub fn with_items(&mut self, items: impl IntoIterator<Item = TimelineItem>) {
        for item in items {
            if item.sports_day == self.sports_day {
                self.items.insert(item.id.clone(), item);
            }
        }
    }

    pub fn with_games(&mut self, games: impl IntoIterator<Item = GameSummary>) {
        for g in games {
            if g.sports_day == self.sports_day {
                self.games.insert(g.id.clone(), g);
            }
        }
    }

    /// Upsert replaces in place (a Revision keeps its place: same id, same occurredAt);
    /// an Overturn is a new item plus an upsert of the original with status overturned;
    /// a Removal drops it. Returns whether anything visible changed.
    pub fn apply(&mut self, events: Vec<TimelineEvent>) -> bool {
        let mut changed = false;
        for ev in events {
            match ev {
                TimelineEvent::Upsert { item } => {
                    if item.sports_day != self.sports_day {
                        continue;
                    }
                    let mut item = *item;
                    match self.items.get(&item.id) {
                        None => self.live_ids.push(item.id.clone()),
                        // Upserts carry no Reactions: keep the page's.
                        Some(had) if item.reactions.is_none() => item.reactions.clone_from(&had.reactions),
                        Some(_) => {}
                    }
                    self.items.insert(item.id.clone(), item);
                    changed = true;
                }
                TimelineEvent::Remove { id, .. } => changed |= self.items.remove(&id).is_some(),
                TimelineEvent::Game { game } => {
                    if game.sports_day != self.sports_day {
                        continue;
                    }
                    self.games.insert(game.id.clone(), *game);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Newest first; ties broken by in-Game order.
    pub fn ordered(&self) -> Vec<&TimelineItem> {
        let mut v: Vec<&TimelineItem> = self.items.values().collect();
        v.sort_by(|a, b| b.occurred_at.cmp(&a.occurred_at).then(b.sequence.total_cmp(&a.sequence)));
        v
    }

    /// Live Games first, then upcoming by start time, then finished.
    pub fn ordered_games(&self) -> Vec<&GameSummary> {
        let rank = |s: &str| match s {
            "live" | "delayed" => 0,
            "scheduled" => 1,
            "final" => 2,
            "postponed" => 3,
            _ => 9,
        };
        let mut v: Vec<&GameSummary> = self.games.values().collect();
        v.sort_by(|a, b| rank(&a.status).cmp(&rank(&b.status)).then(a.starts_at.cmp(&b.starts_at)));
        v
    }
}

// ---------------------------------------------------------------- How the Viewer looks at it

/// What the Timeline is narrowed to inside its Scope (a Game narrows through `State::selected`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Narrow {
    /// One open Prediction (Predictions Scope): plays naming its Legs' Players, and the whole
    /// Game for every other Leg.
    Prediction(String),
    /// One league's Matchup (Fantasy Scope): plays naming either side's Starters.
    Matchup(String),
}

/// The Timeline's view: the day, the filters, the board. Kept apart from the items so a new
/// page or Scope never resets how the Viewer chose to look.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// Today's Sports Day, as the server said at boot.
    pub today: String,
    /// A past Sports Day picked (None: today, and live).
    pub day: Option<String>,
    pub day_picker: bool,
    /// Scoring and Notable Plays, and Milestones, only.
    pub highlights: bool,
    /// Only plays that move one of the Viewer's stakes.
    pub mine: bool,
    /// The board as one row (else a grid at the top of the feed).
    pub board_row: bool,
    pub narrow: Option<Narrow>,
    /// The Read Marker as it was at launch: what Catch-up counts from.
    pub catchup_since: Option<String>,
    pub catchup_dismissed: Option<String>,
    pub catchup_open: bool,
    /// The League Scope the All tab returns to.
    pub last_league: Option<String>,
    /// Loading an older page failed: the end of the feed offers to try again.
    pub older_failed: bool,
    /// A past day's page is on its way.
    pub day_loading: bool,
    /// The Play the keyboard is on (J/K move from it; E and F act on it).
    pub cursor: Option<String>,
    /// The element that opened the pane, which gets focus back when it closes.
    pub opener: Option<String>,
    /// The command running came from a key (its focus shows a ring), not a click.
    pub by_key: bool,
    /// How wide the narrowing cards' row is laid out (↑ ↓ move a row of cards).
    pub narrow_w: f32,
}

impl View {
    /// The Sports Day on screen.
    pub fn sports_day(&self) -> &str {
        self.day.as_deref().unwrap_or(&self.today)
    }

    pub fn is_today(&self) -> bool {
        self.day.is_none()
    }
}

/// Highlights: Scoring and Notable Plays, Overturns, and every Milestone.
pub fn is_highlight(it: &TimelineItem) -> bool {
    it.kind != ItemKind::Play || it.significance != Some(Significance::Routine)
}

/// What one Prediction covers: the Players its Legs are about, and the Games of the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cover {
    pub players: HashSet<String>,
    pub games: HashSet<String>,
    /// The Games of the Player Legs: on the board, though only their Players' plays show.
    pub player_games: HashSet<String>,
}

impl Cover {
    pub fn prediction(p: &Prediction) -> Self {
        let mut c = Cover::default();
        for leg in &p.legs {
            match (&leg.player_id, &leg.game) {
                (Some(pl), g) => {
                    c.players.insert(pl.clone());
                    if let Some(g) = g {
                        c.player_games.insert(g.id.clone());
                    }
                }
                (None, Some(g)) => {
                    c.games.insert(g.id.clone());
                }
                (None, None) => {}
            }
        }
        c
    }

    /// Either side's Starters (unmatched Starters can't be followed by play).
    pub fn matchup(l: &FantasyLeague) -> Self {
        let mut c = Cover::default();
        if let Some(m) = &l.matchup {
            let opp = m.opponent.as_ref().map(|o| o.lineup.as_slice()).unwrap_or_default();
            for p in m.mine.lineup.iter().chain(opp).filter(|p| p.starter) {
                if let Some(id) = &p.player_id {
                    c.players.insert(id.clone());
                }
            }
        }
        c
    }

    pub fn covers(&self, it: &TimelineItem) -> bool {
        self.games.contains(&it.game_id) || it.players.iter().any(|p| self.players.contains(&p.id))
    }

    /// The Games it reaches, of those the plays came from.
    pub fn covers_game(&self, g: &GameSummary, items: &HashMap<String, TimelineItem>) -> bool {
        self.games.contains(&g.id) || self.player_games.contains(&g.id) || items.values().any(|it| it.game_id == g.id && self.covers(it))
    }
}

/// Does a Game belong on the board for `scope`? (timelineScope.ts `inScope`.) `row` is the
/// League row's Leagues; `prediction_games` the open Predictions' Games.
pub fn in_scope(
    g: &GameSummary,
    scope: &str,
    row: &[crate::api::League],
    follows: &[MeFollow],
    items: &HashMap<String, TimelineItem>,
    prediction_games: &HashSet<String>,
) -> bool {
    let has_items = || items.values().any(|i| i.game_id == g.id);
    match scope {
        "all" => row.contains(&g.league),
        "predictions" => prediction_games.contains(&g.id),
        "fantasy" => has_items(),
        // Player Follows can't be judged from the Game alone: any Game with plays here.
        "following" => crate::stakes::follows_game(g, follows) || has_items(),
        _ => match scope.split_once(':') {
            Some(("league", l)) => g.league.slug() == l,
            Some(("game", id)) => g.id == id,
            _ => has_items(),
        },
    }
}

/// Catch-up: what happened while the Viewer was away, from the items past their Read Marker.
#[derive(Clone, Debug, PartialEq)]
pub struct CatchUp<'a> {
    /// Items past the Read Marker, of any kind.
    pub new_count: usize,
    /// Games that had anything happen.
    pub game_count: usize,
    /// Games that ended, newest first: one Final Milestone each.
    pub finals: Vec<&'a TimelineItem>,
    /// Scoring and Notable Plays, newest first (30 at most).
    pub key_plays: Vec<&'a TimelineItem>,
    pub scoring_count: usize,
}

const KEY_LIMIT: usize = 30;

/// The Catch-up since `read_at`, or None when there's nothing worth one.
pub fn catch_up<'a>(items: impl IntoIterator<Item = &'a TimelineItem>, read_at: &str) -> Option<CatchUp<'a>> {
    let mut fresh: Vec<&TimelineItem> =
        items.into_iter().filter(|i| i.occurred_at.as_str() > read_at && i.status == ItemStatus::Active).collect();
    fresh.sort_by(|a, b| b.occurred_at.cmp(&a.occurred_at));
    let finals: Vec<&TimelineItem> =
        fresh.iter().copied().filter(|i| i.kind == ItemKind::Milestone && i.milestone.as_deref() == Some("final")).collect();
    let key: Vec<&TimelineItem> = fresh
        .iter()
        .copied()
        .filter(|i| i.kind != ItemKind::Milestone && matches!(i.significance, Some(Significance::Scoring | Significance::Notable)))
        .collect();
    if finals.is_empty() && key.is_empty() {
        return None;
    }
    Some(CatchUp {
        new_count: fresh.len(),
        game_count: fresh.iter().map(|i| &i.game_id).collect::<HashSet<_>>().len(),
        scoring_count: key.iter().filter(|i| i.significance == Some(Significance::Scoring)).count(),
        finals,
        key_plays: key.into_iter().take(KEY_LIMIT).collect(),
    })
}

impl CatchUp<'_> {
    /// "3 finals · 12 scores · 5 big plays" (empty parts left out).
    pub fn line(&self) -> String {
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let notable = self.key_plays.len() - self.scoring_count.min(self.key_plays.len());
        [(self.finals.len(), "final", "finals"), (self.scoring_count, "score", "scores"), (notable, "big play", "big plays")]
            .into_iter()
            .filter(|(n, _, _)| *n > 0)
            .map(|(n, one, many)| plural(n, one, many))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// How far back the picker goes (src/lib/timeline/days.ts BACKFILL_DAYS).
pub const BACKFILL_DAYS: i64 = 30;

/// `day` moved by `by` days (`YYYY-MM-DD`); None if it isn't a date.
pub fn shift_day(day: &str, by: i64) -> Option<String> {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some((d + chrono::Duration::days(by)).format("%Y-%m-%d").to_string())
}

/// The picker's days, oldest first, ending at today.
pub fn picker_days(today: &str) -> Vec<String> {
    (-BACKFILL_DAYS..=0).filter_map(|by| shift_day(today, by)).collect()
}

/// A day as its chip says it: "Today", "Yest", or "Thu 3".
pub fn day_chip(day: &str, today: &str) -> String {
    if day == today {
        return "Today".into();
    }
    if shift_day(today, -1).as_deref() == Some(day) {
        return "Yest".into();
    }
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map(|d| d.format("%a %-d").to_string()).unwrap_or_else(|_| day.to_string())
}

/// A day in full, for the picker's button: "Today" or "Thu, Dec 3".
pub fn day_title(day: &str, today: &str) -> String {
    if day == today {
        return "Today".into();
    }
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map(|d| d.format("%a, %b %-d").to_string()).unwrap_or_else(|_| day.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn highlights_keep_scores_notables_overturns_and_milestones() {
        let items = demo::items();
        let kept: Vec<_> = items.iter().filter(|i| is_highlight(i)).collect();
        assert!(kept.len() < items.len());
        assert!(kept.iter().all(|i| i.significance != Some(Significance::Routine) || i.kind != ItemKind::Play));
    }

    #[test]
    fn catch_up_counts_what_happened_since_the_read_marker() {
        let mut items = demo::items();
        let mut fin = items[0].clone();
        fin.id = "fin".into();
        fin.kind = ItemKind::Milestone;
        fin.milestone = Some("final".into());
        items.push(fin);
        let oldest = items.iter().map(|i| i.occurred_at.clone()).min().unwrap_or_default();
        let c = catch_up(&items, &oldest).expect("a Catch-up");
        assert_eq!(c.finals.len(), 1);
        assert!(c.key_plays.iter().all(|i| i.significance != Some(Significance::Routine)));
        assert!(c.key_plays.windows(2).all(|w| w[0].occurred_at >= w[1].occurred_at), "newest first");
        assert!(c.key_plays.iter().all(|i| i.status == ItemStatus::Active), "an Overturned Play isn't news");
        assert!(c.line().starts_with("1 final · "), "{}", c.line());
        assert_eq!(catch_up(&items, "9999"), None, "nothing new: no Catch-up");
    }

    #[test]
    fn a_prediction_covers_its_players_and_its_other_legs_games() {
        let (preds, _) = demo::predictions().expect("demo");
        let combo = preds.predictions.iter().find(|p| p.legs.len() > 1).expect("a Combo");
        let c = Cover::prediction(combo);
        assert!(c.games.contains("gm_kc_buf") && c.players.is_empty());
        let items = demo::items();
        assert!(items.iter().filter(|i| c.covers(i)).all(|i| c.games.contains(&i.game_id)));
        let single = preds.predictions.iter().find(|p| p.legs.iter().any(|l| l.player_id.is_some())).expect("a Player Leg");
        let c = Cover::prediction(single);
        let hits: Vec<_> = items.iter().filter(|i| c.covers(i)).collect();
        assert!(!hits.is_empty() && hits.iter().all(|i| i.players.iter().any(|p| p.id == "pl_matthews")), "only plays naming the Player");
    }

    #[test]
    fn a_matchup_covers_both_sides_starters() {
        let f = demo::fantasy().expect("demo");
        let c = Cover::matchup(&f.leagues[0]);
        assert!(c.players.contains("pl_hurts") && c.players.contains("pl_mahomes"));
        assert!(!c.players.contains("pl_allen"), "the bench isn't covered");
    }

    #[test]
    fn the_board_shows_the_scopes_games() {
        let games = demo::games();
        let items: HashMap<String, TimelineItem> = demo::items().into_iter().map(|i| (i.id.clone(), i)).collect();
        let none = HashSet::new();
        let nfl = |scope: &str| games.iter().filter(|g| in_scope(g, scope, &[crate::api::League::Nfl], &[], &items, &none)).count();
        assert_eq!(nfl("all"), 2, "All: the League row's Leagues");
        assert_eq!(nfl("league:nhl"), 2);
        assert_eq!(nfl("game:gm_kc_buf"), 1);
        assert_eq!(nfl("predictions"), 0, "no open Prediction's Games given");
    }

    #[test]
    fn the_picker_reaches_back_thirty_days() {
        let days = picker_days("2026-12-05");
        assert_eq!(days.len(), 31);
        assert_eq!(days.first().map(String::as_str), Some("2026-11-05"));
        assert_eq!(days.last().map(String::as_str), Some("2026-12-05"));
        assert_eq!(day_chip("2026-12-04", "2026-12-05"), "Yest");
        assert_eq!(day_chip("2026-12-03", "2026-12-05"), "Thu 3");
        assert_eq!(day_title("2026-12-03", "2026-12-05"), "Thu, Dec 3");
        assert_eq!(shift_day("nonsense", 1), None);
        assert!(picker_days("nonsense").is_empty(), "no today from the server: no picker");
    }

    #[test]
    fn an_upsert_without_reactions_keeps_the_pages() {
        let mut item = crate::demo::live_pool(0);
        let mut t = Timeline::new(&item.sports_day);
        let counts = crate::api::ItemReactions {
            counts: vec![crate::api::ReactionCount { emoji: "🔥".into(), count: 2 }],
            mine: Some("🔥".into()),
        };
        item.reactions = Some(counts.clone());
        t.with_items([item.clone()]);

        let mut revised = item.clone();
        revised.reactions = None;
        revised.description = "Revised".into();
        assert!(t.apply(vec![TimelineEvent::Upsert { item: Box::new(revised) }]));
        let now = &t.items[&item.id];
        assert_eq!(now.description, "Revised");
        assert_eq!(now.reactions.as_ref(), Some(&counts));

        let mut fresh = item.clone();
        fresh.reactions = Some(crate::api::ItemReactions::default());
        t.apply(vec![TimelineEvent::Upsert { item: Box::new(fresh) }]);
        assert_eq!(t.items[&item.id].reactions, Some(crate::api::ItemReactions::default()), "a read one replaces it");
    }
}
