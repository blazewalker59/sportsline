//! Where the detail pane has been, for ⌘[ and ⌘] (back and forward, as a browser's) and for
//! ⌘\ to open again the pane it closed. Entity panes (a Play, a Player, a Team) add a
//! [`Place`] variant and how to open it; the history itself needs nothing else.

use crate::app::{State, Tab};

/// What a pane shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A Game beside the Timeline, with the Play opened in it, if any.
    Game {
        id: String,
        play: Option<String>,
    },
    CatchUp,
    Prediction(String),
    Matchup(String),
}

impl Place {
    /// The pane open now.
    pub fn of(s: &State) -> Option<Place> {
        match s.tab {
            Tab::Timeline => match (&s.detail, s.view.catchup_open) {
                (Some(d), _) => Some(Place::Game { id: d.id.clone(), play: s.play_open.clone() }),
                (None, true) => Some(Place::CatchUp),
                _ => None,
            },
            Tab::Predictions => s.pred_sel.clone().map(Place::Prediction),
            Tab::Fantasy => s.matchup_sel.clone().map(Place::Matchup),
            Tab::Settings => None,
        }
    }

    pub fn tab(&self) -> Tab {
        match self {
            Place::Game { .. } | Place::CatchUp => Tab::Timeline,
            Place::Prediction(_) => Tab::Predictions,
            Place::Matchup(_) => Tab::Fantasy,
        }
    }

    /// Show it (its screen, and the pane on it).
    pub fn open(&self, s: &mut State) {
        if s.tab != self.tab() {
            s.go(self.tab());
        }
        match self {
            Place::Game { id, play } => {
                s.open_game(id.clone(), None);
                s.play_open = play.clone();
            }
            Place::CatchUp => s.open_catch_up(),
            Place::Prediction(id) => s.open_prediction(id.clone()),
            Place::Matchup(id) => {
                if s.matchup_sel.as_deref() != Some(id) {
                    s.select_matchup(id.clone());
                }
            }
        }
    }
}

/// The places behind and ahead of the one shown.
#[derive(Debug, Default)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
    current: Option<Place>,
    /// The place shown before the pane last closed.
    closed: Option<Place>,
    /// Set while back/forward move, so the move isn't recorded as a new visit.
    walking: bool,
}

/// How far back the history reaches.
const DEPTH: usize = 50;

impl History {
    /// The pane shows `now` (called after every command and on every poll).
    pub fn observe(&mut self, now: Option<Place>) {
        if now == self.current {
            return;
        }
        let was = std::mem::replace(&mut self.current, now.clone());
        if self.walking {
            self.walking = false;
            return;
        }
        match (was, now) {
            (Some(a), Some(_)) => {
                self.back.push(a);
                if self.back.len() > DEPTH {
                    self.back.remove(0);
                }
                self.forward.clear();
            }
            (Some(a), None) => self.closed = Some(a),
            (None, Some(b)) => {
                // Reopening from closed: what was open before is one step back.
                if let Some(c) = self.closed.take().filter(|c| *c != b) {
                    self.back.push(c);
                    self.forward.clear();
                }
            }
            (None, None) => {}
        }
    }

    pub fn last_closed(&self) -> Option<&Place> {
        self.closed.as_ref()
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    fn step(&mut self, back: bool) -> Option<Place> {
        let to = if back { self.back.pop()? } else { self.forward.pop()? };
        if let Some(c) = self.current.clone().or_else(|| self.closed.take()) {
            if back { self.forward.push(c) } else { self.back.push(c) }
        }
        self.walking = true;
        Some(to)
    }
}

impl State {
    /// ⌘[ past the entity pane's own steps: the pane's previous place. Whether there was one.
    pub fn history_back(&mut self) -> bool {
        self.walk(true)
    }

    /// ⌘]: the place ⌘[ left.
    pub fn history_forward(&mut self) -> bool {
        self.walk(false)
    }

    fn walk(&mut self, back: bool) -> bool {
        let Some(to) = self.keys.history.step(back) else { return false };
        to.open(self);
        let now = self.place();
        self.keys.history.observe(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(id: &str) -> Option<Place> {
        Some(Place::Game { id: id.into(), play: None })
    }

    #[test]
    fn visits_go_back_and_forward_and_a_new_visit_drops_forward() {
        let mut h = History::default();
        h.observe(g("a"));
        h.observe(g("b"));
        h.observe(g("c"));
        assert_eq!(h.step(true), g("b"));
        h.observe(g("b"));
        assert_eq!(h.step(true), g("a"));
        h.observe(g("a"));
        assert!(!h.can_go_back());
        assert_eq!(h.step(false), g("b"));
        h.observe(g("b"));
        h.observe(g("d"));
        assert!(!h.can_go_forward(), "a new visit drops what was ahead");
        assert_eq!(h.step(true), g("b"));
    }

    #[test]
    fn closing_remembers_the_place_and_reopening_elsewhere_steps_back_to_it() {
        let mut h = History::default();
        h.observe(g("a"));
        h.observe(None);
        assert_eq!(h.last_closed(), g("a").as_ref());
        h.observe(g("b"));
        assert_eq!(h.step(true), g("a"));
    }
}
