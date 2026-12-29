//! The entity pane's reads, as one request/answer pair so the backend, the demo and the reducer
//! each carry them through a single variant (`Request::Entity`, `Response::Entity`).

use super::players::{PlayerDetail, PlayerPage, PlayerScreen};
use super::plays::PlayView;
use super::standings::Standings;
use super::teams::TeamPage;
use super::{Client, Error, GameDetail, League};

/// What the entity pane asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityRead {
    Play(String),
    /// A Player's screen (who, Plays, stakes); their Source detail is read apart.
    Player(String),
    /// A Player's Source detail: on opening, then every 30 s while their Game is live.
    PlayerDetail(String),
    /// The next page of a Player's Plays.
    PlayerPlays {
        id: String,
        before: String,
    },
    Team(String),
    Standings(League),
    /// A Game opened inside the pane (from a Team's schedule or a Play): `/games/{id}`.
    Game(String),
    /// Store a Team's scheduled Game so it can be opened.
    OpenTeamGame {
        team_id: String,
        source_game_id: String,
        sports_day: String,
    },
}

/// What came back, keyed as asked.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // one at a time, moved once: a message, not a store
pub enum EntityAnswer {
    Play(String, Result<Box<PlayView>, Error>),
    Player(String, Result<PlayerScreen, Error>),
    PlayerDetail(String, Result<PlayerDetail, Error>),
    PlayerPlays(String, Result<PlayerPage, Error>),
    Team(String, Result<TeamPage, Error>),
    Standings(League, Result<Box<Standings>, Error>),
    Game(String, Result<GameDetail, Error>),
    /// The stored Game's id; `None` when the Source can't place it.
    OpenedTeamGame {
        source_game_id: String,
        result: Result<Option<String>, Error>,
    },
}

impl Client {
    pub fn read_entity(&self, r: EntityRead) -> EntityAnswer {
        match r {
            EntityRead::Play(id) => {
                let r = self.play(&id).map(Box::new);
                EntityAnswer::Play(id, r)
            }
            EntityRead::Player(id) => {
                let r = self.player(&id);
                EntityAnswer::Player(id, r)
            }
            EntityRead::PlayerDetail(id) => {
                let r = self.player_detail(&id);
                EntityAnswer::PlayerDetail(id, r)
            }
            EntityRead::PlayerPlays { id, before } => {
                let r = self.player_plays(&id, &before);
                EntityAnswer::PlayerPlays(id, r)
            }
            EntityRead::Team(id) => {
                let r = self.team(&id);
                EntityAnswer::Team(id, r)
            }
            EntityRead::Standings(league) => EntityAnswer::Standings(league, self.standings(league).map(Box::new)),
            EntityRead::Game(id) => {
                let r = self.game(&id);
                EntityAnswer::Game(id, r)
            }
            EntityRead::OpenTeamGame { team_id, source_game_id, sports_day } => {
                let result = self.open_team_game(&team_id, &source_game_id, &sports_day);
                EntityAnswer::OpenedTeamGame { source_game_id, result }
            }
        }
    }
}
