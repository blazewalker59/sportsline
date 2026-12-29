//! Client-side Timeline state: the HTTP backlog plus what `/live` delivered since, merged by id
//! (a port of src/lib/timeline/merge.ts); how the Viewer is looking at it (`View`); and the pure
//! rules over both: Highlights, Catch-up (src/lib/timeline/catchup.ts), the board's Games and
//! order (src/components/timeline/timelineScope.ts, src/lib/timeline/stakes.ts `boardOrder`), and
//! the Sports Days the picker offers. What a narrowing covers and what each play and Game has
//! riding on it are the server's (`scope=prediction:`/`matchup:`, `stakes`).

use std::collections::{HashMap, HashSet};

use crate::api::{GameStake, GameSummary, ItemKind, ItemStatus, MeFollow, Significance, TimelineEvent, TimelineItem, ViewerFollow};

/// Items asked for at once (`/timeline/stakes` takes up to 100).
const STAKES_BATCH: usize = 100;

#[derive(Default)]
pub struct Timeline {
    pub sports_day: String,
    pub items: HashMap<String, TimelineItem>,
    pub games: HashMap<String, GameSummary>,
    /// Cursor for the next older page; None once the last page is in (or never loaded).
    pub next_before: Option<String>,
    /// Ids that arrived over `/live` (not the backlog), for a "new" marker.
    pub live_ids: Vec<String>,
    /// Ids whose Stakes were asked for (`/timeline/stakes`), so each is asked once.
    pub stakes_asked: HashSet<String>,
    /// Another each time its Plays or Games change, across every Timeline there's been.
    pub rev: u64,
}

fn next_rev() -> u64 {
    static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Timeline {
    /// Another Scope's items on the same day: the day's Games stay, the items go.
    pub fn rescoped(&self, sports_day: &str) -> Self {
        let mut next = Timeline::new(sports_day);
        if sports_day == self.sports_day {
            next.games = self.games.clone();
            next.rev = next_rev();
        }
        next
    }

    pub fn new(sports_day: &str) -> Self {
        Timeline { sports_day: sports_day.into(), rev: next_rev(), ..Default::default() }
    }

    pub fn with_items(&mut self, items: impl IntoIterator<Item = TimelineItem>) {
        self.rev = next_rev();
        for item in items {
            if item.sports_day == self.sports_day {
                self.items.insert(item.id.clone(), item);
            }
        }
    }

    pub fn with_games(&mut self, games: impl IntoIterator<Item = GameSummary>) {
        self.rev = next_rev();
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
        self.rev = next_rev();
        for ev in events {
            match ev {
                TimelineEvent::Upsert { item } => {
                    if item.sports_day != self.sports_day {
                        continue;
                    }
                    let mut item = *item;
                    match self.items.get(&item.id) {
                        None => self.live_ids.push(item.id.clone()),
                        Some(had) => {
                            // `/live` upserts carry no Reactions or Stakes: keep the page's.
                            if item.reactions.is_none() {
                                item.reactions.clone_from(&had.reactions);
                            }
                            if item.stakes.is_none() {
                                item.stakes.clone_from(&had.stakes);
                            }
                        }
                    }
                    self.items.insert(item.id.clone(), item);
                    changed = true;
                }
                TimelineEvent::Remove { id, .. } => changed |= self.items.remove(&id).is_some(),
                TimelineEvent::Game { game } => {
                    if game.sports_day != self.sports_day {
                        continue;
                    }
                    let mut game = *game;
                    // A `/live` frame carries no Viewer's Stakes: keep the ones read.
                    if game.stakes.is_none()
                        && let Some(had) = self.games.get(&game.id)
                    {
                        game.stakes.clone_from(&had.stakes);
                    }
                    self.games.insert(game.id.clone(), game);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Games as they stand now, of the ones held.
    pub fn apply_boards(&mut self, games: Vec<GameSummary>) -> bool {
        let held = games.into_iter().filter(|g| self.games.contains_key(&g.id));
        let events = held.map(|g| TimelineEvent::Game { game: Box::new(g) }).collect();
        self.apply(events)
    }

    /// Items held without the Viewer's Stakes that could have some (a `/live` upsert naming a
    /// Player), not asked for yet: what to ask `/timeline/stakes` for.
    pub fn untagged(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .items
            .values()
            .filter(|i| i.stakes.is_none() && i.kind != ItemKind::Milestone && !i.players.is_empty())
            .filter(|i| !self.stakes_asked.contains(&i.id))
            .map(|i| i.id.clone())
            .collect();
        ids.sort();
        ids.truncate(STAKES_BATCH);
        ids
    }

    /// The untagged items to ask for now, each marked asked (a failed answer leaves them
    /// untagged, as read).
    pub fn to_tag(&mut self) -> Vec<String> {
        let ids = self.untagged();
        self.stakes_asked.extend(ids.iter().cloned());
        ids
    }

    /// Put the server's answer in (an item it didn't find is left untagged: it reads as nothing).
    pub fn with_stakes(&mut self, answer: crate::api::TimelineStakes) -> bool {
        let mut changed = false;
        for a in answer.items {
            if let Some(it) = self.items.get_mut(&a.id)
                && it.stakes.is_none()
            {
                it.stakes = Some(a.stakes);
                changed = true;
            }
        }
        changed
    }

    /// What's riding on this day now, on what's held: `/live` has the rest of it fresher than a page. Plays
    /// and Games that weren't here join it. Whether any Play did.
    #[cfg(feature = "phone")]
    pub fn with_what_rides(&mut self, page: Vec<TimelineItem>, games: Vec<GameSummary>, stakes: Vec<crate::api::TimelineStakes>) -> bool {
        let mut joined = false;
        self.rev = next_rev();
        for item in page.into_iter().filter(|i| i.sports_day == self.sports_day) {
            match self.items.get_mut(&item.id) {
                Some(had) => had.stakes = item.stakes,
                None => {
                    joined = true;
                    self.items.insert(item.id.clone(), item);
                }
            }
        }
        for a in stakes.into_iter().flat_map(|s| s.items) {
            if let Some(had) = self.items.get_mut(&a.id) {
                had.stakes = Some(a.stakes);
            }
        }
        for g in games.into_iter().filter(|g| g.sports_day == self.sports_day) {
            match self.games.get_mut(&g.id) {
                Some(had) => had.stakes = g.stakes,
                None => {
                    self.games.insert(g.id.clone(), g);
                }
            }
        }
        joined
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
    /// Today's Sports Day, as the server said at boot (moved on as later days begin).
    pub today: String,
    /// The clock's later Sports Day today's page was asked for (`check_clock`), so it's asked once.
    pub clock_asked: Option<String>,
    /// A past Sports Day picked (None: today, and live).
    pub day: Option<String>,
    pub day_picker: bool,
    /// Scoring and Notable Plays, and Milestones, only.
    pub highlights: bool,
    /// Mine was chosen on Games: only plays that move one of the Viewer's stakes. It counts only
    /// there (`State::only_mine`).
    pub mine: bool,
    /// The board as one row (else a grid at the top of the feed).
    pub board_row: bool,
    pub narrow: Option<Narrow>,
    /// The Read Marker as it was at launch: what Catch-up counts from.
    pub catchup_since: Option<String>,
    pub catchup_dismissed: Option<String>,
    pub catchup_open: bool,
    /// The filter the Games tab returns to: `all`, `following` or a League's Scope.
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

/// What the Viewer has riding on a Game, as the server said (none until it has).
pub fn game_stakes(g: &GameSummary) -> &[GameStake] {
    g.stakes.as_deref().unwrap_or_default()
}

/// The Scopes under the Games tab: every Game, the Viewer's Follows, or one League.
pub fn is_games(scope: &str) -> bool {
    matches!(scope, "all" | "following") || scope.starts_with("league:")
}

/// The filter to go back to, if it still means something; else every Game.
pub fn games_filter(kept: Option<&str>, leagues: &[crate::api::ScopeLeague], follows: bool) -> String {
    kept.filter(|k| (*k == "following" && follows) || leagues.iter().any(|l| l.scope == *k)).unwrap_or("all").to_string()
}

/// A Game on now (live, or held up mid-game).
pub fn is_live(g: &GameSummary) -> bool {
    g.status == "live" || g.status == "delayed"
}

/// The board's order (src/lib/timeline/stakes.ts `boardOrder`): live Games first, then those
/// still to come by start, then the finished; within each, Games carrying a stake first
/// (otherwise as given).
pub fn board_order<'a>(games: &[&'a GameSummary], staked: impl Fn(&GameSummary) -> bool) -> Vec<&'a GameSummary> {
    let rank = |g: &GameSummary| {
        if is_live(g) {
            0
        } else if g.status == "final" {
            2
        } else {
            1
        }
    };
    let mut v: Vec<(usize, &GameSummary)> = games.iter().copied().enumerate().collect();
    v.sort_by(|(ia, a), (ib, b)| {
        rank(a)
            .cmp(&rank(b))
            .then(staked(b).cmp(&staked(a)))
            .then(if rank(a) == 1 { a.starts_at.cmp(&b.starts_at) } else { std::cmp::Ordering::Equal })
            .then(ia.cmp(ib))
    });
    v.into_iter().map(|(_, g)| g).collect()
}

/// Is this Game one the Viewer's Follows cover (a League, or either Team)?
pub fn follows_game(game: &GameSummary, follows: &[MeFollow]) -> bool {
    follows.iter().any(|f| match &f.follow {
        ViewerFollow::League { league } => *league == game.league,
        ViewerFollow::Team { team_id } => *team_id == game.away_team.id || *team_id == game.home_team.id,
        ViewerFollow::Player { .. } => false,
    })
}

/// Does a Game belong on the board for `scope`? (timelineScope.ts `inScope`.) `row` is the
/// League row's Leagues. Under Predictions, the Games an open Prediction's Leg is on (the
/// server's `prediction` mark).
pub fn in_scope(
    g: &GameSummary,
    scope: &str,
    row: &[crate::api::League],
    follows: &[MeFollow],
    items: &HashMap<String, TimelineItem>,
) -> bool {
    in_scope_by(g, scope, row, follows, |id| items.values().any(|i| i.game_id == id))
}

/// `in_scope`, asking `has_items` whether a Game has plays here (only for the Scopes that need
/// it), so a board of many Games can answer from one set of ids (`games_with_items`) rather than
/// scanning every item for each Game.
pub fn in_scope_by(
    g: &GameSummary,
    scope: &str,
    row: &[crate::api::League],
    follows: &[MeFollow],
    has_items: impl Fn(&str) -> bool,
) -> bool {
    match scope {
        "all" => row.contains(&g.league),
        "predictions" => game_stakes(g).contains(&GameStake::Prediction),
        "fantasy" => has_items(&g.id),
        // Player Follows can't be judged from the Game alone: any Game with plays here.
        "following" => follows_game(g, follows) || has_items(&g.id),
        _ => match scope.split_once(':') {
            Some(("league", l)) => g.league.slug() == l,
            Some(("game", id)) => g.id == id,
            _ => has_items(&g.id),
        },
    }
}

/// The Games with plays here, by id.
pub fn games_with_items(items: &HashMap<String, TimelineItem>) -> HashSet<&str> {
    items.values().map(|i| i.game_id.as_str()).collect()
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

/// The Sports Day an instant falls on (src/lib/model/sportsDay.ts `sportsDayOf`): the Eastern
/// calendar day, rolling over at 6am, so a West Coast Game past midnight counts toward the evening
/// it started. Eastern is UTC−5, or UTC−4 from the second Sunday in March to the first Sunday in
/// November (2am local both ways), as the US has kept it since 2007.
pub fn sports_day_of(t: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDate {
    use chrono::{Datelike, NaiveDate, TimeZone, Utc};
    let year = t.year();
    // The `n`th Sunday of `month`, at `hour` UTC.
    let sunday = |month: u32, n: u32, hour: u32| {
        let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
        let to_sunday = (7 - first.weekday().num_days_from_sunday()) % 7;
        let day = first + chrono::Duration::days(i64::from(to_sunday + 7 * (n - 1)));
        Utc.from_utc_datetime(&day.and_hms_opt(hour, 0, 0).unwrap_or_default())
    };
    // 2am EST is 7:00 UTC; 2am EDT is 6:00 UTC.
    let summer = t >= sunday(3, 2, 7) && t < sunday(11, 1, 6);
    let offset = if summer { 4 } else { 5 };
    (t - chrono::Duration::hours(offset + 6)).date_naive()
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
mod sports_day_tests {
    use super::sports_day_of;

    fn at(t: &str) -> String {
        sports_day_of(chrono::DateTime::parse_from_rfc3339(t).unwrap().to_utc()).to_string()
    }

    #[test]
    fn the_sports_day_turns_at_6am_eastern() {
        // Winter (EST, UTC−5): 6am is 11:00 UTC.
        assert_eq!(at("2026-12-17T10:59:00Z"), "2026-12-16");
        assert_eq!(at("2026-12-17T11:00:00Z"), "2026-12-17");
        // Thursday night football, 8:30pm Eastern, is Thursday's.
        assert_eq!(at("2026-12-18T01:30:00Z"), "2026-12-17");
        // Summer (EDT, UTC−4): 6am is 10:00 UTC.
        assert_eq!(at("2026-07-01T09:59:00Z"), "2026-06-30");
        assert_eq!(at("2026-07-01T10:00:00Z"), "2026-07-01");
    }

    #[test]
    fn daylight_time_starts_and_ends_on_its_sundays() {
        // 2026: from Sunday 8 March, 2am EST (07:00 UTC), to Sunday 1 November, 2am EDT (06:00 UTC).
        assert_eq!(at("2026-03-09T10:30:00Z"), "2026-03-09", "6:30am EDT");
        assert_eq!(at("2026-03-07T10:30:00Z"), "2026-03-06", "5:30am EST");
        assert_eq!(at("2026-11-02T10:30:00Z"), "2026-11-01", "5:30am EST");
        assert_eq!(at("2026-10-31T10:30:00Z"), "2026-10-31", "6:30am EDT");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn games_opens_on_the_filter_kept_while_it_means_something() {
        let nfl = [crate::api::ScopeLeague { scope: "league:nfl".into(), label: "NFL".into(), league: crate::api::League::Nfl }];
        assert_eq!(games_filter(None, &nfl, true), "all", "every Game at first, whoever's followed");
        assert_eq!(games_filter(Some("following"), &nfl, true), "following");
        assert_eq!(games_filter(Some("following"), &nfl, false), "all");
        assert_eq!(games_filter(Some("league:nfl"), &nfl, false), "league:nfl");
        assert_eq!(games_filter(Some("league:nhl"), &nfl, false), "all", "a League hidden since");
    }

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
    fn the_board_shows_the_scopes_games() {
        let games = demo::games();
        let items: HashMap<String, TimelineItem> = demo::items().into_iter().map(|i| (i.id.clone(), i)).collect();
        let nfl = |scope: &str| games.iter().filter(|g| in_scope(g, scope, &[crate::api::League::Nfl], &[], &items)).count();
        assert_eq!(nfl("all"), 2, "All: the League row's Leagues");
        assert_eq!(nfl("league:nhl"), 2);
        assert_eq!(nfl("game:gm_kc_buf"), 1);
        assert_eq!(nfl("predictions"), 5, "the Games the server marked with a Prediction");
        let unmarked: Vec<GameSummary> = games
            .iter()
            .cloned()
            .map(|mut g| {
                g.stakes = None;
                g
            })
            .collect();
        assert_eq!(unmarked.iter().filter(|g| in_scope(g, "predictions", &[], &[], &items)).count(), 0, "none read yet");
    }

    /// A synthetic day: `games` Games, `plays` items spread over the first `with_plays` of them.
    fn synthetic(games: usize, plays: usize, with_plays: usize) -> (Vec<GameSummary>, HashMap<String, TimelineItem>) {
        let base_game = demo::games().remove(0);
        let base_item = demo::items().remove(0);
        let gs: Vec<GameSummary> = (0..games)
            .map(|k| {
                let mut g = base_game.clone();
                g.id = format!("g{k}");
                g
            })
            .collect();
        let items = (0..plays)
            .map(|k| {
                let mut i = base_item.clone();
                i.id = format!("i{k}");
                i.game_id = format!("g{}", k % with_plays.max(1));
                (i.id.clone(), i)
            })
            .collect();
        (gs, items)
    }

    #[test]
    fn the_board_answers_from_the_set_of_games_with_plays_as_from_the_plays() {
        let scopes = ["all", "predictions", "fantasy", "following", "league:nfl", "game:g3", "game:gm_kc_buf", "prediction:x", "matchup:y"];
        // A Team Follow (judged from the Game) and a Player Follow (any Game with plays).
        let home = demo::games().remove(0).home_team.id;
        let follow = |follow| MeFollow {
            follow,
            label: String::new(),
            detail: None,
            league: crate::api::League::Nfl,
            logo_url: None,
            headshot_url: None,
        };
        let follows = vec![follow(ViewerFollow::Team { team_id: home }), follow(ViewerFollow::Player { player_id: "p".into() })];
        let mut days = vec![(demo::games(), demo::items().into_iter().map(|i| (i.id.clone(), i)).collect())];
        days.extend([synthetic(10, 100, 3), synthetic(100, 1_000, 100), synthetic(12, 0, 1)]);
        for (games, items) in &days {
            let played = games_with_items(items);
            for scope in scopes {
                for g in games {
                    assert_eq!(
                        in_scope_by(g, scope, &[crate::api::League::Nfl], &follows, |id| played.contains(id)),
                        in_scope(g, scope, &[crate::api::League::Nfl], &follows, items),
                        "{scope} {}",
                        g.id
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "benchmark: cargo test --release -- --ignored --nocapture board_membership"]
    fn board_membership_benchmark() {
        use std::time::Instant;
        let follows: Vec<MeFollow> = vec![];
        for (games, plays, with_plays) in
            [(10, 100, 2), (10, 1_000, 2), (100, 100, 100), (100, 1_000, 100), (10, 100, 10), (100, 1_000, 10)]
        {
            let (gs, items) = synthetic(games, plays, with_plays);
            let reps = 2_000;
            let time = |f: &dyn Fn() -> usize| {
                let mut runs: Vec<f64> = (0..7)
                    .map(|_| {
                        let t = Instant::now();
                        let mut n = 0;
                        for _ in 0..reps {
                            n += std::hint::black_box(f());
                        }
                        std::hint::black_box(n);
                        t.elapsed().as_secs_f64() * 1e6 / reps as f64
                    })
                    .collect();
                runs.sort_by(|a, b| a.total_cmp(b));
                runs[3]
            };
            for scope in ["fantasy", "following"] {
                let scan = || gs.iter().filter(|g| in_scope(g, scope, &[], &follows, &items)).count();
                let set = || {
                    let played = std::cell::OnceCell::new();
                    let has = |id: &str| played.get_or_init(|| games_with_items(&items)).contains(id);
                    gs.iter().filter(|g| in_scope_by(g, scope, &[], &follows, has)).count()
                };
                assert_eq!(scan(), set());
                println!(
                    "{games} Games x {plays} Plays (plays on {with_plays} Games), {scope}: scan {:.2} us, set {:.2} us",
                    time(&scan),
                    time(&set)
                );
            }
        }
    }

    #[test]
    fn staked_games_lead_the_board_within_each_status() {
        let games = demo::games();
        let refs: Vec<&GameSummary> = games.iter().collect();
        let order = board_order(&refs, |g| !game_stakes(g).is_empty());
        let first_plain = order.iter().position(|g| game_stakes(g).is_empty()).unwrap_or(order.len());
        assert!(first_plain > 0 && order[first_plain..].iter().all(|g| game_stakes(g).is_empty()), "all live: staked first");
    }

    #[test]
    fn live_frames_keep_the_stakes_the_server_read() {
        let mut t = Timeline::new(demo::SPORTS_DAY);
        let mut item = demo::items().into_iter().find(|i| !i.players.is_empty()).expect("a play naming a Player");
        let stakes = Some(Some(crate::api::ItemStakes { affects_me: true, fantasy: None, legs: vec![] }));
        item.stakes = stakes.clone();
        t.with_items([item.clone()]);
        let game = demo::games().into_iter().find(|g| g.id == "gm_kc_buf").expect("demo Game");
        t.with_games([game.clone()]);
        let mut revised = item.clone();
        revised.stakes = None;
        let mut frame = game.clone();
        frame.stakes = None;
        let mut fresh = demo::live_pool(2);
        fresh.sports_day = demo::SPORTS_DAY.into();
        t.apply(vec![
            TimelineEvent::Upsert { item: Box::new(revised) },
            TimelineEvent::Game { game: Box::new(frame) },
            TimelineEvent::Upsert { item: Box::new(fresh.clone()) },
        ]);
        assert_eq!(t.items[&item.id].stakes, stakes, "a revision keeps its Stakes");
        assert_eq!(t.games["gm_kc_buf"].stakes, game.stakes, "a Game frame keeps its marks");
        assert_eq!(t.untagged(), vec![fresh.id.clone()], "only the new play naming a Player is asked for");
        let answer =
            crate::api::TimelineStakes { has_stakes: true, items: vec![crate::api::ItemStakesOf { id: fresh.id.clone(), stakes: None }] };
        assert!(t.with_stakes(answer));
        assert_eq!(t.items[&fresh.id].stakes, Some(None), "nothing riding on it, and not asked again");
        assert!(t.untagged().is_empty());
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
