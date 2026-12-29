//! The Viewer's own Reactions, wherever they were given (this Mac, the web, another device).
//!
//! Timeline pages and Game Detail carry them; `/live` and a Play's own read don't. So while a
//! Play or a Game is open, `/reactions` (the Viewer's own, newest first) is read again every
//! half minute, as the web does. One being saved here isn't changed by a read.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::Tx;

use super::entity::{Entity, Open};
use super::{Auth, State, Tab};
use crate::api::actions::{ActionError, MyReactions, new_key};
use crate::api::entity::EntityAnswer;
use crate::api::{Error, TimelineItem};
use crate::backend::{Act, Response};
use crate::log;

/// How often they're read again while a Play or Game is open.
pub const EVERY: Duration = Duration::from_secs(30);
/// How soon after the last read opening another reads them again.
const SOON: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Reactions {
    mine: HashMap<String, Given>,
    /// Being saved, by item.
    saving: HashMap<String, Saving>,
    /// Counts what this Mac sent and heard back: a read that began before is out of date.
    turn: u32,
    /// The read on its way or last made: when, and what was open.
    asked: Option<(Instant, Open)>,
    reading: bool,
}

/// What the Viewer gave a Play (None: nothing), and when, once `/reactions` has said.
#[derive(Clone, Debug, Default, PartialEq)]
struct Given {
    emoji: Option<String>,
    at: Option<String>,
}

struct Saving {
    sends: u32,
    /// What the server last had, to go back to if it refuses.
    was: Given,
}

impl Reactions {
    pub fn mine(&self, item_id: &str) -> Option<&str> {
        self.mine.get(item_id)?.emoji.as_deref()
    }

    /// Whether what the Viewer gave it, or that they gave nothing, has been read or chosen here.
    #[cfg(feature = "phone")]
    pub fn knows(&self, item_id: &str) -> bool {
        self.mine.contains_key(item_id)
    }

    /// Items as a page or Game Detail read them; those without Reactions say nothing.
    fn read_items(&mut self, items: &[TimelineItem]) {
        for it in items {
            let Some(r) = &it.reactions else { continue };
            if !self.saving.contains_key(&it.id) && self.mine(&it.id) != r.mine.as_deref() {
                self.mine.insert(it.id.clone(), Given { emoji: r.mine.clone(), at: None });
            }
        }
    }

    /// The newest page of `/reactions`. One given before but not on it was taken back, if the
    /// page goes back far enough to say.
    fn read_list(&mut self, list: MyReactions) {
        let oldest = list.next_before.as_ref().and(list.reactions.last()).map(|r| r.reacted_at.clone());
        let listed: HashMap<String, Given> =
            list.reactions.into_iter().map(|r| (r.item.id, Given { emoji: Some(r.emoji), at: Some(r.reacted_at) })).collect();
        let all = list.next_before.is_none();
        for (id, given) in &mut self.mine {
            let covered = all || given.at.as_ref().zip(oldest.as_ref()).is_some_and(|(at, oldest)| at > oldest);
            if covered && !listed.contains_key(id) && !self.saving.contains_key(id) {
                *given = Given::default();
            }
        }
        for (id, given) in listed {
            if !self.saving.contains_key(&id) {
                self.mine.insert(id, given);
            }
        }
    }

    fn give(&mut self, item_id: &str, emoji: &str) -> Option<String> {
        let was = self.mine.get(item_id).cloned().unwrap_or_default();
        let next = (was.emoji.as_deref() != Some(emoji)).then(|| emoji.to_string());
        self.saving.entry(item_id.to_string()).or_insert(Saving { sends: 0, was }).sends += 1;
        self.mine.insert(item_id.to_string(), Given { emoji: next.clone(), at: None });
        self.turn += 1;
        next
    }

    /// The answer to one sent: kept, or (refused) back to what the server had.
    fn settle(&mut self, item_id: &str, emoji: Option<String>, kept: bool) {
        self.turn += 1;
        let Some(s) = self.saving.get_mut(item_id) else { return };
        s.sends -= 1;
        if kept {
            s.was = Given { emoji, at: None };
        }
        if s.sends == 0
            && let Some(s) = self.saving.remove(item_id)
        {
            self.mine.insert(item_id.to_string(), s.was);
        }
    }
}

impl State {
    /// The Viewer's Reaction to a Play, given anywhere.
    pub fn my_reaction(&self, item_id: &str) -> Option<&str> {
        self.account.reactions.mine(item_id)
    }

    /// The Viewer's Reactions in items the phone read for itself.
    #[cfg(feature = "phone")]
    pub(crate) fn note_items(&mut self, items: &[TimelineItem]) {
        self.account.reactions.read_items(items);
    }

    /// React to a Play (the same emoji again clears it).
    pub fn react(&mut self, item_id: String, emoji: &str) {
        let next = self.account.reactions.give(&item_id, emoji);
        self.act(Act::React { key: new_key(), item_id, emoji: next });
    }

    pub(super) fn reacted(&mut self, item_id: &str, emoji: Option<String>, result: Result<(), ActionError>) {
        // No answer: shown as chosen; the next read says.
        let kept = matches!(result, Ok(()) | Err(ActionError::Uncertain(_)));
        self.account.reactions.settle(item_id, emoji, kept);
        if let (false, Err(e)) = (kept, result) {
            self.fail(&e);
        }
    }

    /// The Viewer's Reactions in whatever was just read.
    pub(super) fn note_reactions(&mut self, r: &Response) {
        let items = match r {
            Response::Booted(Ok(b)) => &b.page.items,
            Response::Page(_, Ok(p)) | Response::Older(_, Ok(p)) | Response::GapFilled(_, p, _) => &p.items,
            Response::Day { result: Ok((p, _)), .. } => &p.items,
            Response::Game(_, Ok(d)) => &d.items,
            Response::Entity(a) => match &**a {
                EntityAnswer::Game(_, Ok(d)) => &d.items,
                _ => return,
            },
            _ => return,
        };
        self.account.reactions.read_items(items);
    }

    pub(super) fn apply_reactions(&mut self, turn: u32, result: Result<MyReactions, Error>) -> bool {
        let r = &mut self.account.reactions;
        r.reading = false;
        match result {
            // Reacted here meanwhile: this may be from before. Read again.
            Ok(_) if r.turn != turn => r.asked = None,
            Ok(list) => {
                r.read_list(list);
                return true;
            }
            Err(e) => log::info("reactions", format!("not read ({e}); tried again")),
        }
        false
    }

    /// The Play or Game on screen, where Reactions show.
    fn reactions_shown(&self) -> Option<Open> {
        if self.tab != Tab::Timeline {
            return None;
        }
        match self.entity() {
            Some(e @ (Entity::Play { .. } | Entity::Game { .. })) => Some(e.open()),
            Some(_) => None,
            None => self.detail.as_ref().map(|d| Open::Game(d.id.clone())),
        }
    }

    /// Read them when a Play or Game opens, and every half minute while one is.
    pub fn tick_reactions(&mut self, now: Instant, tx: &mut Tx) {
        if let Some(wait) = self.reactions_due(now) {
            tx.wake_after(wait);
        }
    }

    /// Read them if it's time; else how long until it is (None: nothing to wait for).
    pub(super) fn reactions_due(&mut self, now: Instant) -> Option<Duration> {
        if !matches!(self.auth, Auth::SignedIn { .. }) {
            return None;
        }
        let shown = self.reactions_shown()?;
        let r = &mut self.account.reactions;
        // An answer wakes the app, and this runs again.
        if r.reading || !r.saving.is_empty() {
            return None;
        }
        if let Some((at, open)) = &r.asked {
            let every = if *open == shown { EVERY } else { SOON };
            let since = now.saturating_duration_since(*at);
            if since < every {
                return Some(every - since);
            }
        }
        r.asked = Some((now, shown));
        r.reading = true;
        let turn = r.turn;
        self.act(Act::Reactions { turn });
        Some(EVERY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ItemReactions, ReactionCount};

    fn demo() -> State {
        State::demo(crate::config::Config { base: "https://sportsline.dev".into(), token: None, dev: Default::default() })
    }

    /// `/reactions` as the server sends it.
    fn list(given: &[(&str, &str, &str)], next: Option<&str>) -> MyReactions {
        let item = serde_json::to_value(&crate::demo::items()[0]).unwrap();
        let reactions: Vec<_> = given
            .iter()
            .map(|(id, emoji, at)| {
                let mut item = item.clone();
                item["id"] = serde_json::json!(id);
                serde_json::json!({ "item": item, "emoji": emoji, "reactedAt": at })
            })
            .collect();
        serde_json::from_value(serde_json::json!({ "reactions": reactions, "nextBefore": next })).unwrap()
    }

    fn read(s: &mut State, l: MyReactions) {
        let turn = s.account.reactions.turn;
        s.apply(Response::Reactions { turn, result: Ok(l) });
    }

    fn game_with(s: &State, mine: Option<&str>) -> (String, crate::api::GameDetail) {
        let mut d = s.detail.as_ref().and_then(|d| d.load.ready()).expect("an open Game").clone();
        let it = &mut d.items[0];
        it.reactions = Some(ItemReactions { counts: vec![ReactionCount { emoji: "🔥".into(), count: 2 }], mine: mine.map(Into::into) });
        (it.id.clone(), d)
    }

    #[test]
    fn one_given_elsewhere_shows_from_the_game_and_the_page() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        let (id, d) = game_with(&s, Some("🔥"));
        s.apply(Response::Game(d.game.id.clone(), Ok(d)));
        assert_eq!(s.my_reaction(&id), Some("🔥"));
        // Changed on the phone, then read again.
        let (_, d) = game_with(&s, Some("🐐"));
        s.apply(Response::Entity(Box::new(EntityAnswer::Game(d.game.id.clone(), Ok(d)))));
        assert_eq!(s.my_reaction(&id), Some("🐐"));
        // A read that has none says so; one that doesn't carry them says nothing.
        let (_, mut d) = game_with(&s, None);
        d.items[0].reactions = None;
        s.apply(Response::Game(d.game.id.clone(), Ok(d)));
        assert_eq!(s.my_reaction(&id), Some("🐐"));
        let (_, d) = game_with(&s, None);
        s.apply(Response::Game(d.game.id.clone(), Ok(d)));
        assert_eq!(s.my_reaction(&id), None);
    }

    #[test]
    fn the_list_adds_changes_and_takes_back() {
        let mut s = demo();
        read(
            &mut s,
            list(&[("a", "🔥", "2026-12-05T03:00:00Z"), ("b", "😭", "2026-12-05T02:00:00Z"), ("c", "💀", "2026-12-05T01:00:00Z")], None),
        );
        assert_eq!((s.my_reaction("a"), s.my_reaction("b"), s.my_reaction("c")), (Some("🔥"), Some("😭"), Some("💀")));
        // `a` taken back and `b` changed elsewhere; `c` is older than this page goes, so it stays.
        read(&mut s, list(&[("b", "👏", "2026-12-05T04:00:00Z"), ("d", "🔥", "2026-12-05T01:30:00Z")], Some("more")));
        assert_eq!((s.my_reaction("a"), s.my_reaction("b"), s.my_reaction("c")), (None, Some("👏"), Some("💀")));
        read(&mut s, list(&[], None));
        assert_eq!((s.my_reaction("b"), s.my_reaction("c")), (None, None), "all of them, and none");
    }

    #[test]
    fn choosing_one_given_elsewhere_takes_it_back() {
        let mut s = demo();
        read(&mut s, list(&[("a", "🔥", "2026-12-05T03:00:00Z")], None));
        s.react("a".into(), "🔥");
        assert_eq!(s.my_reaction("a"), None);
        s.react("a".into(), "🐐");
        assert_eq!(s.my_reaction("a"), Some("🐐"));
    }

    #[test]
    fn a_read_leaves_one_being_saved_alone_and_a_refusal_goes_back() {
        let refused = || Err(ActionError::Refused { status: 404, code: "not_found".into(), message: "gone".into() });
        let mut s = demo();
        read(&mut s, list(&[("a", "🔥", "2026-12-05T03:00:00Z")], None));
        let turn = s.account.reactions.turn;
        // Two quick choices, neither answered yet.
        s.account.reactions.give("a", "🐐");
        s.account.reactions.give("a", "👏");
        s.account.reactions.read_list(list(&[], None));
        assert_eq!(s.my_reaction("a"), Some("👏"));
        // The first is kept, the second refused: the first is what the server has.
        s.apply(Response::Reacted { item_id: "a".into(), emoji: Some("🐐".into()), result: Ok(()) });
        assert_eq!(s.my_reaction("a"), Some("👏"));
        s.apply(Response::Reacted { item_id: "a".into(), emoji: Some("👏".into()), result: refused() });
        assert_eq!(s.my_reaction("a"), Some("🐐"));
        assert!(s.notice.is_some(), "and says so");
        // A list asked for before all that is dropped, and asked for again.
        assert!(!s.apply(Response::Reactions { turn, result: Ok(list(&[], None)) }));
        assert_eq!(s.my_reaction("a"), Some("🐐"));
        assert!(s.account.reactions.asked.is_none());
    }

    #[test]
    fn one_with_no_answer_stays_as_chosen() {
        let mut s = demo();
        s.account.reactions.give("a", "🔥");
        s.apply(Response::Reacted { item_id: "a".into(), emoji: Some("🔥".into()), result: Err(ActionError::Uncertain("lost".into())) });
        assert_eq!(s.my_reaction("a"), Some("🔥"));
    }

    #[test]
    fn they_are_read_while_a_play_or_game_is_open() {
        let mut s = demo();
        let t0 = Instant::now();
        s.select(Some("gm_nyy_bos".into()));
        assert_eq!(s.reactions_due(t0), None, "never in the demo");
        // Signed in, with the demo's (inline) answers.
        s.auth = Auth::SignedIn { from_env: true };
        s.select(None);
        assert_eq!(s.reactions_due(t0), None, "nothing open");
        s.select(Some("gm_nyy_bos".into()));
        assert_eq!(s.reactions_due(t0), Some(EVERY));
        assert_eq!(s.account.reactions.asked.as_ref().map(|a| a.0), Some(t0));
        let t = t0 + Duration::from_secs(4);
        assert_eq!(s.reactions_due(t), Some(EVERY - Duration::from_secs(4)));
        s.open_entity(Open::Play("mock-3".into()), None);
        assert_eq!(s.reactions_due(t), Some(Duration::from_secs(1)), "another opened: sooner");
        let t = t0 + SOON;
        assert_eq!(s.reactions_due(t), Some(EVERY));
        assert_eq!(s.account.reactions.asked.as_ref().map(|a| a.0), Some(t), "read again");
        s.go(Tab::Predictions);
        assert_eq!(s.reactions_due(t + EVERY), None, "not on another screen");
    }
}
