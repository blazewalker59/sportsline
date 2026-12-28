//! The scoreboards a Lineup shows that the Timeline's Scope doesn't follow. `/live` sends the
//! Scope's Games only, and a Matchup's Players can be in any: while one of those is on and the
//! Lineups are in view it's read again, so who's on the court is who's there now.

use std::time::{Duration, Instant};

use rune::Tx;

use crate::api::{Error, GameSummary};
use crate::app::{State, Tab};
use crate::backend::Request;
use crate::live::Conn;

const EVERY: Duration = Duration::from_secs(20);
/// Older than this, who's on the court isn't known.
const GOOD_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Boards {
    asked: Option<Instant>,
    read: Option<Instant>,
    pending: bool,
}

/// Whether `/live` with these Follows brings this Game's scoreboard (the server's `gameCovered`,
/// for a League; a Player or Fantasy Follow gets every Game's).
fn followed(g: &GameSummary, follows: &str) -> bool {
    follows.split(',').any(|f| f.starts_with("player:") || f.starts_with("fantasy:") || f.strip_prefix("league:") == Some(g.league.slug()))
}

impl State {
    /// Whether what's held of this Game is how it stands now.
    pub fn board_is_current(&self, g: &GameSummary) -> bool {
        match self.conn {
            Conn::Demo => true,
            Conn::Live => followed(g, &self.follows) || self.boards.read.is_some_and(|t| t.elapsed() < GOOD_FOR),
            _ => false,
        }
    }

    pub(super) fn tick_boards(&mut self, now: Instant, tx: &mut Tx) {
        let unheard = |s: &State| s.tl.games.values().any(|g| g.status == "live" && !followed(g, &s.follows));
        if self.tab != Tab::Fantasy || self.conn != Conn::Live || self.boards.pending || !unheard(self) {
            return;
        }
        let since = self.boards.asked.map_or(EVERY, |t| now.saturating_duration_since(t));
        if since < EVERY {
            tx.wake_after(EVERY - since);
            return;
        }
        self.boards.asked = Some(now);
        self.boards.pending = true;
        tx.wake_after(EVERY);
        self.request(Request::Boards);
    }

    pub(super) fn boards_read(&mut self, r: Result<Vec<GameSummary>, Error>) -> bool {
        self.boards.pending = false;
        match r {
            Ok(games) => {
                self.boards.read = Some(Instant::now());
                self.tl.apply_boards(games);
                true
            }
            Err(e) => {
                crate::log::warn("boards", format!("the other Games weren't read: {e}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_the_scope_leaves_out_is_current_only_once_read() {
        let mut s = State::new(crate::config::Config { base: "http://localhost:3000".into(), token: None, dev: Default::default() });
        let g = crate::demo::games().into_iter().find(|g| g.league.slug() == "nba").expect("one");
        s.tl = crate::timeline::Timeline::new(&g.sports_day);
        s.tl.with_games([g.clone()]);
        s.conn = Conn::Live;
        for (follows, current) in [("league:nba", true), ("league:nfl,league:nba", true), ("fantasy:pl_x", true), ("league:nfl", false)] {
            s.follows = follows.into();
            assert_eq!(s.board_is_current(&g), current, "{follows}");
        }
        assert!(!s.boards_read(Err(Error::Transport("offline".into()))));
        assert!(!s.board_is_current(&g));
        let mut moved = g.clone();
        moved.score.home += 2.0;
        let mut unheard = g.clone();
        unheard.id = "gm_unheard".into();
        assert!(s.boards_read(Ok(vec![moved.clone(), unheard])));
        assert!(s.board_is_current(&g));
        assert_eq!(s.tl.games[&g.id].score.home, moved.score.home);
        assert_eq!(s.tl.games.len(), 1, "none is added");
        s.conn = Conn::Reconnecting(1);
        s.follows = "league:nba".into();
        assert!(!s.board_is_current(&g), "what was known may be old");
    }
}
