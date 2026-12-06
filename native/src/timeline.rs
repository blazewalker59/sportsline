//! Client-side Timeline state: the HTTP backlog plus what `/live` delivered since, merged by id.
//! A port of src/lib/timeline/merge.ts.

use std::collections::HashMap;

use crate::api::{GameSummary, TimelineEvent, TimelineItem};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ItemReactions, ReactionCount};

    #[test]
    fn an_upsert_without_reactions_keeps_the_pages() {
        let mut item = crate::demo::live_pool(0);
        let mut t = Timeline::new(&item.sports_day);
        let counts = ItemReactions { counts: vec![ReactionCount { emoji: "🔥".into(), count: 2 }], mine: Some("🔥".into()) };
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
        fresh.reactions = Some(ItemReactions::default());
        t.apply(vec![TimelineEvent::Upsert { item: Box::new(fresh) }]);
        assert_eq!(t.items[&item.id].reactions, Some(ItemReactions::default()), "a read one replaces it");
    }
}
