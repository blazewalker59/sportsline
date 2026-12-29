//! Every League's Standings: read when they're opened or a Team's place is shown, and kept for
//! as long as the server keeps them. They open in the entity pane (`Open::Standings`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::entity::{Entity, Open};
use super::{Load, State};
use crate::api::entity::EntityRead;
use crate::api::standings::{Standing, Standings};
use crate::api::{Error, League};
use crate::backend::Request;
use crate::log;

/// The server reads them again only this often.
const FRESH: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Tables {
    read: HashMap<League, (Load<Standings>, Instant)>,
    /// The view last chosen for each, and a college League's conference.
    view: HashMap<League, usize>,
    conference: HashMap<League, String>,
}

impl Tables {
    pub fn of(&self, league: League) -> Option<&Load<Standings>> {
        self.read.get(&league).map(|(l, _)| l)
    }

    pub fn view(&self, league: League) -> usize {
        self.view.get(&league).copied().unwrap_or(0)
    }

    pub fn conference(&self, league: League) -> Option<&String> {
        self.conference.get(&league)
    }
}

impl State {
    /// The Standings of the League shown, or the open Team's: S, and the Timeline's button.
    pub fn open_standings(&mut self, tx: &mut rune::Tx) -> bool {
        let team = match self.entity() {
            Some(Entity::Team(t)) => t.load.ready().map(|p| (p.team.league, Some(p.team.id.clone()))),
            _ => None,
        };
        let Some((league, team)) = team.or_else(|| self.scope_league().map(|l| (l, None))) else { return false };
        self.open_entity(Open::Standings(league, team), Some(tx));
        true
    }

    /// Read, or being read, lately enough; a read that failed counts, so a screen that asks each frame
    /// doesn't ask again and again.
    pub fn standings_fresh(&self, league: League) -> bool {
        self.standings.read.get(&league).is_some_and(|(_, at)| at.elapsed() < FRESH)
    }

    /// Read them unless they just were; what's there stays up meanwhile.
    pub(super) fn want_standings(&mut self, league: League) {
        if self.standings.read.get(&league).is_none_or(|(l, at)| at.elapsed() >= FRESH || matches!(l, Load::Failed(_))) {
            self.read_standings(league);
        }
    }

    pub fn read_standings(&mut self, league: League) {
        let e = self.standings.read.entry(league).or_insert((Load::Loading, Instant::now()));
        e.1 = Instant::now();
        if matches!(e.0, Load::Failed(_)) {
            e.0 = Load::Loading;
        }
        self.request(Request::Entity(EntityRead::Standings(league)));
    }

    pub(super) fn standings_read(&mut self, league: League, r: Result<Box<Standings>, Error>) -> bool {
        let e = self.standings.read.entry(league).or_insert((Load::Loading, Instant::now()));
        match r {
            Ok(st) => e.0 = Load::Ready(*st),
            Err(why) => {
                log::info("standings", format!("{}: {why}", league.slug()));
                // A failed re-read keeps what's shown.
                if e.0.ready().is_none() {
                    e.0 = Load::Failed(why.user_message());
                }
            }
        }
        true
    }

    pub fn choose_standings_view(&mut self, league: League, at: usize) {
        self.standings.view.insert(league, at);
    }

    pub fn choose_conference(&mut self, league: League, name: String) {
        self.standings.conference.insert(league, name);
    }

    pub fn follows_standing(&self, t: &Standing) -> bool {
        t.team_id.as_deref().is_some_and(|id| self.is_following("team", id))
    }
}
