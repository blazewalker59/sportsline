//! What the Viewer has riding on the Timeline (CONTEXT.md, "Stakes"): their Fantasy Starters
//! (and their opponents'), the Players and Games in their open Predictions, and their Follows.
//! Which plays move a stake, and which Games carry one. A port of src/lib/timeline/stakes.ts;
//! pure.

use std::collections::{HashMap, HashSet};

use crate::api::accounts::{FantasyLeague, Prediction, Progress};
use crate::api::{GameSummary, ItemKind, MeFollow, TimelineItem, ViewerFollow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Mine,
    Opponent,
}

/// A Leg whose Player a play names, with the Prediction it's in.
#[derive(Clone, Debug, PartialEq)]
pub struct LegStake {
    pub prediction_id: String,
    pub title: String,
    pub progress: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct StakeIndex {
    /// Our Player id → whose Starter they are (the Viewer's own win over the opponent's).
    pub starters: HashMap<String, Side>,
    /// Our Team ids with a Starter (either side) playing for them.
    pub starter_teams: HashSet<String>,
    /// Our Player id → the open Predictions' pending Legs on them.
    pub legs: HashMap<String, Vec<LegStake>>,
    /// Games an open Prediction's Leg depends on.
    pub prediction_games: HashSet<String>,
}

impl StakeIndex {
    /// Index the Viewer's Matchups and open Predictions by Player and Game.
    pub fn new(leagues: &[FantasyLeague], predictions: &[Prediction]) -> Self {
        let mut ix = StakeIndex::default();
        for l in leagues.iter().filter(|l| l.enabled) {
            let Some(m) = &l.matchup else { continue };
            // The opponent's first, so the Viewer's own win when a Player is on both sides.
            let sides =
                [(Side::Opponent, m.opponent.as_ref().map(|o| o.lineup.as_slice()).unwrap_or_default()), (Side::Mine, &m.mine.lineup)];
            for (side, lineup) in sides {
                for p in lineup.iter().filter(|p| p.starter) {
                    if let Some(id) = &p.player_id {
                        ix.starters.insert(id.clone(), side);
                    }
                    if let Some(t) = &p.team_id {
                        ix.starter_teams.insert(t.clone());
                    }
                }
            }
        }
        for p in predictions.iter().filter(|p| p.status == "open") {
            for leg in &p.legs {
                if let Some(g) = &leg.game {
                    ix.prediction_games.insert(g.id.clone());
                }
                let Some(player) = leg.player_id.as_ref().filter(|_| leg.status == "pending") else { continue };
                ix.legs.entry(player.clone()).or_default().push(LegStake {
                    prediction_id: p.id.clone(),
                    title: leg.title.clone(),
                    progress: leg.progress.as_ref().map(|Progress { current, target, .. }| (*current, *target)),
                });
            }
        }
        ix
    }

    /// Anything to tag plays with ("Affects me" is worth offering).
    pub fn any(&self) -> bool {
        !self.starters.is_empty() || !self.legs.is_empty()
    }
}

/// What a play did for the Viewer: whose Starters it named, and which Legs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemStakes {
    pub fantasy: Option<(Side, Vec<String>)>,
    pub legs: Vec<LegStake>,
}

impl ItemStakes {
    pub fn is_empty(&self) -> bool {
        self.fantasy.is_none() && self.legs.is_empty()
    }
}

/// A Player's name as a tag shows it: "Brunson", not "Jalen Brunson".
fn surname(name: &str) -> String {
    match name.split_once(' ') {
        Some((_, rest)) if !rest.is_empty() => rest.to_string(),
        _ => name.to_string(),
    }
}

pub fn item_stakes(item: &TimelineItem, ix: &StakeIndex) -> ItemStakes {
    if item.kind == ItemKind::Milestone {
        return ItemStakes::default();
    }
    let mut hits: Vec<(Side, String)> = vec![];
    let mut legs = vec![];
    for p in &item.players {
        if let Some(side) = ix.starters.get(&p.id) {
            hits.push((*side, surname(&p.name)));
        }
        legs.extend(ix.legs.get(&p.id).into_iter().flatten().cloned());
    }
    // The Viewer's own Starters lead; the opponent's only when there's none.
    let side = if hits.iter().any(|(s, _)| *s == Side::Mine) { Side::Mine } else { Side::Opponent };
    let mut names: Vec<String> = vec![];
    for (_, n) in hits.into_iter().filter(|(s, _)| *s == side) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    ItemStakes { fantasy: (!names.is_empty()).then_some((side, names)), legs }
}

/// Does a play move one of the Viewer's stakes ("Affects me")?
pub fn affects_viewer(item: &TimelineItem, ix: &StakeIndex) -> bool {
    let s = item_stakes(item, ix);
    matches!(s.fantasy, Some((Side::Mine, _))) || !s.legs.is_empty()
}

/// What the Viewer has riding on a Game, for its tile's marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameStake {
    Following,
    Prediction,
    Fantasy,
}

pub fn game_stakes(game: &GameSummary, ix: &StakeIndex, follows: &[MeFollow]) -> Vec<GameStake> {
    let mut out = vec![];
    if follows_game(game, follows) {
        out.push(GameStake::Following);
    }
    if ix.prediction_games.contains(&game.id) {
        out.push(GameStake::Prediction);
    }
    if ix.starter_teams.contains(&game.away_team.id) || ix.starter_teams.contains(&game.home_team.id) {
        out.push(GameStake::Fantasy);
    }
    out
}

/// Is this Game one the Viewer's Follows cover (a League, or either Team)?
pub fn follows_game(game: &GameSummary, follows: &[MeFollow]) -> bool {
    follows.iter().any(|f| match &f.follow {
        ViewerFollow::League { league } => *league == game.league,
        ViewerFollow::Team { team_id } => *team_id == game.away_team.id || *team_id == game.home_team.id,
        ViewerFollow::Player { .. } => false,
    })
}

/// A Game on now (live, or held up mid-game).
pub fn is_live(g: &GameSummary) -> bool {
    g.status == "live" || g.status == "delayed"
}

/// The board's order: live Games first, then those still to come by start, then the finished;
/// within each, Games carrying a stake first (otherwise as given).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    fn index() -> StakeIndex {
        let (preds, _) = demo::predictions().expect("demo predictions");
        let fantasy = demo::fantasy().expect("demo fantasy");
        StakeIndex::new(&fantasy.leagues, &preds.predictions)
    }

    fn named(item: &TimelineItem, ids: &[(&str, &str)]) -> TimelineItem {
        let mut it = item.clone();
        it.players =
            ids.iter().map(|(id, name)| crate::api::Player { id: (*id).into(), name: (*name).into(), role: "actor".into() }).collect();
        it
    }

    #[test]
    fn starters_and_legs_are_indexed() {
        let ix = index();
        assert_eq!(ix.starters.get("pl_hurts"), Some(&Side::Mine));
        assert_eq!(ix.starters.get("pl_mahomes"), Some(&Side::Opponent));
        assert_eq!(ix.starters.get("pl_allen"), None, "a bench Player isn't a Starter");
        assert!(ix.starter_teams.contains("tm_kc"));
        assert_eq!(ix.legs.get("pl_matthews").map(|l| l.len()), Some(1));
        assert!(ix.prediction_games.contains("gm_kc_buf"));
        assert!(!ix.legs.values().flatten().any(|l| l.title == "Los Angeles wins"), "a won Leg moves nothing");
    }

    #[test]
    fn a_play_says_whose_starter_it_named() {
        let ix = index();
        let base = &demo::items()[0];
        let both = named(base, &[("pl_mahomes", "Patrick Mahomes"), ("pl_kelce", "Travis Kelce")]);
        assert_eq!(item_stakes(&both, &ix).fantasy, Some((Side::Mine, vec!["Kelce".to_string()])), "the Viewer's own lead");
        let theirs = named(base, &[("pl_mahomes", "Patrick Mahomes")]);
        assert_eq!(item_stakes(&theirs, &ix).fantasy, Some((Side::Opponent, vec!["Mahomes".to_string()])));
        assert!(!affects_viewer(&theirs, &ix), "an opponent's Starter doesn't affect the Viewer");
        let leg = named(base, &[("pl_matthews", "Auston Matthews")]);
        assert_eq!(item_stakes(&leg, &ix).legs.len(), 1);
        assert!(affects_viewer(&leg, &ix));
        let mut milestone = both.clone();
        milestone.kind = ItemKind::Milestone;
        assert!(item_stakes(&milestone, &ix).is_empty());
    }

    #[test]
    fn games_carry_marks_and_staked_games_lead() {
        let ix = index();
        let games = demo::games();
        let kc = games.iter().find(|g| g.id == "gm_kc_buf").expect("demo game");
        assert_eq!(game_stakes(kc, &ix, &[]), vec![GameStake::Prediction, GameStake::Fantasy]);
        let refs: Vec<&GameSummary> = games.iter().collect();
        let order = board_order(&refs, |g| !game_stakes(g, &ix, &[]).is_empty());
        let first_plain = order.iter().position(|g| game_stakes(g, &ix, &[]).is_empty()).unwrap_or(order.len());
        assert!(order[first_plain..].iter().all(|g| game_stakes(g, &ix, &[]).is_empty()), "all live: staked first");
    }
}
