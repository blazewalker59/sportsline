//! The entity pane: Plays, Players, Teams and Games opened inside the Timeline's split pane, on
//! top of the Game that's open there (the base), with back and forward like a browser's
//! (Play → Player → Team → one of its Games). The web opens the same screens as sheets and
//! pages (src/components/games/PlayDetailScreen, players/*, teams/*).
//!
//! Keyboard (native-keyboard-spec.md): ⌘[ / ⌘] step back and forward, Esc and ← step back
//! (at the base, Esc closes the pane as before), F follows the shown Player or Team. Focus moves
//! to the new view's Back key when something opens and returns to the control that opened a view
//! when stepping back from it. Every pane control is bound to a command in `COMMANDS` (its name,
//! id and suggested key), which the app's keymap, menu and hint badges can be built from.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::Tx;

use crate::api::entity::{EntityAnswer, EntityRead};
use crate::api::players::{PlayerDetail, PlayerScreen};
use crate::api::plays::PlayView;
use crate::api::teams::{TeamGame, TeamPage};
use crate::api::{GameDetail, ItemKind, ItemStatus, League, Side, Significance, TimelineEvent, TimelineItem};
use crate::app::{Load, State, Tab};
use crate::backend::Request;

/// How often a Player's Source detail is re-read while their Game is live (as the web does).
pub const DETAIL_POLL: Duration = Duration::from_secs(30);

/// The key of the Back control every entity view leads with: focus lands there on opening.
pub const BACK_KEY: &str = "pane.back";

/// What can be opened in the pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Play(String),
    Player(String),
    Team(String),
    Game(String),
    /// A League's Standings, from one of its Teams or not.
    Standings(League, Option<String>),
}

/// A Player open in the pane: their screen and their Source detail, read apart.
#[derive(Debug)]
pub struct PlayerPane {
    pub id: String,
    pub screen: Load<PlayerScreen>,
    pub detail: Load<PlayerDetail>,
    /// When the detail was last asked for (paces the live re-read).
    pub detail_asked: Option<Instant>,
    pub detail_pending: bool,
    /// A page of older Plays is on its way.
    pub older_pending: bool,
    /// The whole screen is being read again.
    pub rereading: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamTab {
    Schedule,
    Roster,
}

/// A Team open in the pane, with its page's own controls.
#[derive(Debug)]
pub struct TeamPane {
    pub id: String,
    pub load: Load<TeamPage>,
    pub tab: TeamTab,
    pub all_results: bool,
    pub all_upcoming: bool,
    /// The schedule Game being stored before it opens (its `sourceGameId`), and the control
    /// that asked (focus returns there from the Game).
    pub opening: Option<String>,
    pub opening_from: Option<String>,
    /// The page is being read again.
    pub rereading: bool,
}

#[derive(Debug)]
pub enum Entity {
    /// Every pane's state is boxed: items carry typed details and Reactions, and the pane's
    /// history moves these around.
    Play {
        id: String,
        load: Load<Box<PlayView>>,
    },
    Player(Box<PlayerPane>),
    Team(Box<TeamPane>),
    Game {
        id: String,
        load: Load<Box<GameDetail>>,
    },
    /// What it shows is kept apart (`State::standings`): Teams show their place in it too.
    Standings(League, Option<String>),
}

impl Entity {
    fn new(open: &Open) -> Entity {
        match open.clone() {
            Open::Play(id) => Entity::Play { id, load: Load::Loading },
            Open::Player(id) => Entity::Player(Box::new(PlayerPane {
                id,
                screen: Load::Loading,
                detail: Load::Loading,
                detail_asked: None,
                detail_pending: true,
                older_pending: false,
                rereading: false,
            })),
            Open::Team(id) => Entity::Team(Box::new(TeamPane {
                id,
                load: Load::Loading,
                tab: TeamTab::Schedule,
                all_results: false,
                all_upcoming: false,
                opening: None,
                opening_from: None,
                rereading: false,
            })),
            Open::Game(id) => Entity::Game { id, load: Load::Loading },
            Open::Standings(league, team) => Entity::Standings(league, team),
        }
    }

    /// What it is, as `Open` names it.
    pub fn open(&self) -> Open {
        match self {
            Entity::Play { id, .. } => Open::Play(id.clone()),
            Entity::Player(p) => Open::Player(p.id.clone()),
            Entity::Team(t) => Open::Team(t.id.clone()),
            Entity::Game { id, .. } => Open::Game(id.clone()),
            Entity::Standings(league, team) => Open::Standings(*league, team.clone()),
        }
    }

    /// The reads that load it.
    fn reads(open: &Open) -> Vec<EntityRead> {
        match open.clone() {
            Open::Play(id) => vec![EntityRead::Play(id)],
            Open::Player(id) => vec![EntityRead::Player(id.clone()), EntityRead::PlayerDetail(id)],
            Open::Team(id) => vec![EntityRead::Team(id)],
            Open::Game(id) => vec![EntityRead::Game(id)],
            Open::Standings(..) => vec![], // `want_standings`: only when they aren't fresh
        }
    }
}

/// One step of the pane's history: what's shown and the control that opened it (focus goes back
/// there when stepping back).
#[derive(Debug)]
pub struct Entry {
    pub entity: Entity,
    pub opener: Option<String>,
}

/// A Game's view state in the pane (its flow chart's picked scoring play, its box score's team
/// and sorted column), kept per Game so stepping back finds it as it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameUi {
    /// The scoring play picked in the flow chart (an item id).
    pub flow_pick: Option<String>,
    pub box_view: Option<BoxView>,
    /// The box score's sorted column: (table key, column, flipped).
    pub box_sort: Option<(String, usize, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxView {
    Away,
    Teams,
    Home,
}

/// The pane's history above the base Game, newest last, and what Back stepped off (for ⌘]).
#[derive(Debug, Default)]
pub struct Pane {
    pub stack: Vec<Entry>,
    pub forward: Vec<Entry>,
    pub games: HashMap<String, GameUi>,
    /// Focus to move once a view opened by an answer (no `Tx` there) shows: its key and ring.
    focus_to: Option<(String, bool)>,
}

impl Pane {
    pub fn top(&self) -> Option<&Entity> {
        self.stack.last().map(|e| &e.entity)
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Entity> {
        self.stack.iter_mut().chain(self.forward.iter_mut()).map(|e| &mut e.entity)
    }

    /// Whether the Game is open somewhere in the history.
    pub fn has_game(&self, id: &str) -> bool {
        self.stack.iter().any(|e| matches!(&e.entity, Entity::Game { id: open, .. } if open == id))
    }

    /// Forget the history (a different Game opened, or signing out); view state stays per Game.
    pub fn reset(&mut self) {
        self.stack.clear();
        self.forward.clear();
    }
}

/// Scoring Plays in Game order: what the flow chart dots and its key-play panel steps through.
pub fn scoring_plays(items: &[TimelineItem]) -> Vec<&TimelineItem> {
    items
        .iter()
        .filter(|i| {
            i.kind == ItemKind::Play && i.status == ItemStatus::Active && i.significance == Some(Significance::Scoring) && i.side.is_some()
        })
        .collect()
}

impl State {
    /// The entity the pane shows above its base Game, if any.
    pub fn entity(&self) -> Option<&Entity> {
        self.pane.top()
    }

    /// The Game the pane shows: a Game opened inside it, else the base.
    pub fn shown_game(&self) -> Option<&GameDetail> {
        match self.entity() {
            Some(Entity::Game { load, .. }) => load.ready().map(|d| &**d),
            Some(_) => None,
            None => self.detail.as_ref().and_then(|d| d.load.ready()),
        }
    }

    pub fn game_ui(&self, game_id: &str) -> GameUi {
        self.pane.games.get(game_id).cloned().unwrap_or_default()
    }

    pub fn game_ui_mut(&mut self, game_id: &str) -> &mut GameUi {
        self.pane.games.entry(game_id.to_string()).or_default()
    }

    // ------------------------------------------------------------ Navigation

    /// Open `what` on top of the pane (on the Timeline, beside the feed). The control focused
    /// now is remembered so Back can return to it; focus moves to the new view's Back key.
    pub fn open_entity(&mut self, what: Open, tx: Option<&mut Tx>) {
        if self.entity().map(Entity::open).as_ref() == Some(&what) {
            return;
        }
        // The base Game itself: step back down to it (⌘] climbs back up).
        if matches!(&what, Open::Game(id) if self.detail.as_ref().is_some_and(|d| &d.id == id)) {
            self.back_to_base(tx);
            return;
        }
        let opener = tx.as_ref().and_then(|t| t.focused().map(str::to_string));
        self.tab = Tab::Timeline;
        self.pane.forward.clear();
        self.pane.stack.push(Entry { entity: Entity::new(&what), opener });
        for r in Entity::reads(&what) {
            self.request(Request::Entity(r));
        }
        if let Open::Standings(league, _) = &what {
            self.want_standings(*league);
        }
        if let Some(tx) = tx {
            let ring = tx.by_keys() || tx.focus_visible();
            tx.focus_when_shown(BACK_KEY, ring);
        }
    }

    /// Back one step; whether there was one. Focus returns to what opened the view left.
    pub fn pane_back(&mut self, tx: Option<&mut Tx>) -> bool {
        let Some(entry) = self.pane.stack.pop() else { return false };
        if let (Some(tx), Some(key)) = (tx, entry.opener.clone()) {
            let ring = tx.by_keys() || tx.focus_visible();
            tx.focus_when_shown(key, ring);
        }
        self.pane.forward.push(entry);
        true
    }

    /// Forward again (⌘]); whether there was a step to redo.
    pub fn pane_forward(&mut self, tx: Option<&mut Tx>) -> bool {
        let Some(entry) = self.pane.forward.pop() else { return false };
        self.pane.stack.push(entry);
        if let Some(tx) = tx {
            let ring = tx.by_keys() || tx.focus_visible();
            tx.focus_when_shown(BACK_KEY, ring);
        }
        // A Player stepped forward to resumes its live re-read on the next tick.
        true
    }

    /// Step all the way down to the base Game, keeping the steps for ⌘].
    fn back_to_base(&mut self, tx: Option<&mut Tx>) {
        let first_opener = self.pane.stack.first().and_then(|e| e.opener.clone());
        while let Some(e) = self.pane.stack.pop() {
            self.pane.forward.push(e);
        }
        if let (Some(tx), Some(key)) = (tx, first_opener) {
            tx.focus_when_shown(key, tx.by_keys() || tx.focus_visible());
        }
    }

    /// What F follows here: the shown Player or Team, or a Play's first Player (else its team).
    pub fn entity_follow(&self) -> Option<(&'static str, String, String, League)> {
        match self.entity()? {
            Entity::Player(p) => {
                let s = p.screen.ready()?;
                Some(("player", s.player.id.clone(), s.player.name.clone(), s.player.league))
            }
            Entity::Team(t) => {
                let t = &t.load.ready()?.team;
                Some(("team", t.id.clone(), t.abbreviation.clone(), t.league))
            }
            Entity::Play { load, .. } => {
                let d = load.ready()?;
                if let Some(p) = d.players.first() {
                    return Some(("player", p.player.id.clone(), p.player.name.clone(), d.item.league));
                }
                let team = if d.item.side == Some(Side::Home) { &d.game.home_team } else { &d.game.away_team };
                Some(("team", team.id.clone(), team.abbreviation.clone(), d.item.league))
            }
            Entity::Game { .. } | Entity::Standings(..) => None,
        }
    }

    /// Follow or unfollow what F follows; whether there was something.
    pub fn follow_shown(&mut self) -> bool {
        let Some((kind, target, label, league)) = self.entity_follow() else { return false };
        self.toggle_follow(kind, target, label, league);
        true
    }

    // ------------------------------------------------------------ Player and Team

    /// The next page of the shown Player's Plays.
    pub fn load_older_plays(&mut self) -> bool {
        let Some(Entity::Player(p)) = self.pane.stack.last_mut().map(|e| &mut e.entity) else { return false };
        let Some(before) = p.screen.ready().and_then(|s| s.next_before.clone()) else { return false };
        if p.older_pending {
            return false;
        }
        p.older_pending = true;
        let id = p.id.clone();
        self.request(Request::Entity(EntityRead::PlayerPlays { id, before }));
        true
    }

    /// The pane's clock: focus a view an answer opened, and re-read the shown Player's Source
    /// detail every 30 s while their Game is live.
    pub fn tick_player_detail(&mut self, now: Instant, tx: &mut Tx) -> bool {
        if let Some((key, ring)) = self.pane.focus_to.take() {
            tx.focus_when_shown(key, ring);
        }
        let Some(Entity::Player(p)) = self.pane.stack.last_mut().map(|e| &mut e.entity) else { return false };
        if p.detail_pending || !p.detail.ready().is_some_and(PlayerDetail::live) {
            return false;
        }
        let since = p.detail_asked.map_or(DETAIL_POLL, |t| now.saturating_duration_since(t));
        if since < DETAIL_POLL {
            tx.wake_after(DETAIL_POLL - since);
            return false;
        }
        p.detail_pending = true;
        p.detail_asked = Some(now);
        let id = p.id.clone();
        self.request(Request::Entity(EntityRead::PlayerDetail(id)));
        false
    }

    /// Open one of the shown Team's Games: a stored one at once, a played one once it's stored.
    pub fn open_team_game(&mut self, game: &TeamGame, tx: Option<&mut Tx>) {
        if let Some(id) = &game.game_id {
            self.open_entity(Open::Game(id.clone()), tx);
            return;
        }
        if !game.playable() {
            return;
        }
        let from = tx.and_then(|t| t.focused().map(str::to_string));
        let Some(Entity::Team(t)) = self.pane.stack.last_mut().map(|e| &mut e.entity) else { return };
        if t.opening.is_some() {
            return;
        }
        t.opening = Some(game.source_game_id.clone());
        t.opening_from = from;
        let read = EntityRead::OpenTeamGame {
            team_id: t.id.clone(),
            source_game_id: game.source_game_id.clone(),
            sports_day: game.sports_day.clone(),
        };
        self.request(Request::Entity(read));
    }

    /// Read the shown Player or Team again, keeping what's there until the answer. Whether it's one.
    pub fn reread_pane(&mut self) -> bool {
        let what = match self.pane.stack.last_mut().map(|e| &mut e.entity) {
            Some(Entity::Player(p)) if !p.rereading => {
                (p.rereading, p.detail_pending) = (true, true);
                Open::Player(p.id.clone())
            }
            Some(Entity::Team(t)) if !t.rereading => {
                t.rereading = true;
                Open::Team(t.id.clone())
            }
            _ => return false,
        };
        for r in Entity::reads(&what) {
            self.request(Request::Entity(r));
        }
        true
    }

    fn team_mut(&mut self, id: &str) -> Option<&mut TeamPane> {
        self.pane.all_mut().find_map(|e| match e {
            Entity::Team(t) if t.id == id => Some(&mut **t),
            _ => None,
        })
    }

    pub fn set_team_tab(&mut self, tab: TeamTab) {
        if let Some(Entity::Team(t)) = self.pane.stack.last_mut().map(|e| &mut e.entity) {
            t.tab = tab;
        }
    }

    pub fn show_all_team_games(&mut self, results: bool) {
        if let Some(Entity::Team(t)) = self.pane.stack.last_mut().map(|e| &mut e.entity) {
            if results {
                t.all_results = true;
            } else {
                t.all_upcoming = true;
            }
        }
    }

    // ------------------------------------------------------------ Game view state

    /// Step the shown Game's flow-chart pick through its scoring plays (`by` ±1, wrapping).
    pub fn step_flow_pick(&mut self, by: i32) -> bool {
        let Some(game) = self.shown_game() else { return false };
        let id = game.game.id.clone();
        let ids: Vec<String> = scoring_plays(&game.items).into_iter().map(|i| i.id.clone()).collect();
        if ids.is_empty() {
            return false;
        }
        let ui = self.game_ui_mut(&id);
        let at = ui.flow_pick.as_ref().and_then(|p| ids.iter().position(|i| i == p));
        let n = ids.len() as i32;
        let next = match at {
            Some(i) => (i as i32 + by).rem_euclid(n),
            None if by < 0 => n - 1,
            None => 0,
        };
        ui.flow_pick = Some(ids[next as usize].clone());
        true
    }

    pub fn set_box_view(&mut self, view: BoxView) -> bool {
        let Some(id) = self.shown_game().map(|g| g.game.id.clone()) else { return false };
        self.game_ui_mut(&id).box_view = Some(view);
        true
    }

    /// Sort a box-score table by `col`; the same column again flips it, a third time unsorts.
    pub fn sort_box(&mut self, game_id: &str, table: &str, col: usize) {
        let ui = self.game_ui_mut(game_id);
        ui.box_sort = match ui.box_sort.take() {
            Some((t, c, false)) if t == table && c == col => Some((t, c, true)),
            Some((t, c, true)) if t == table && c == col => None,
            _ => Some((table.to_string(), col, false)),
        };
    }

    // ------------------------------------------------------------ Reducer

    /// Fold an entity read's answer in, wherever its view is in the history.
    pub(super) fn apply_entity(&mut self, a: EntityAnswer) -> bool {
        match a {
            EntityAnswer::Play(id, r) => {
                let mut hit = false;
                for e in self.pane.all_mut() {
                    if let Entity::Play { id: open, load } = e
                        && *open == id
                    {
                        *load = Load::from(clone_result(&r));
                        hit = true;
                    }
                }
                hit
            }
            EntityAnswer::Player(id, r) => {
                let (mut hit, mut failed) = (false, false);
                for e in self.pane.all_mut() {
                    if let Entity::Player(p) = e
                        && p.id == id
                    {
                        let kept = p.rereading && r.is_err() && p.screen.ready().is_some();
                        p.rereading = false;
                        // A failed re-read keeps what's shown.
                        if !kept {
                            p.screen = Load::from(clone_result(&r));
                        }
                        failed |= kept;
                        hit = true;
                    }
                }
                if failed && let Err(e) = &r {
                    self.pane_error(e.user_message());
                }
                hit
            }
            EntityAnswer::PlayerDetail(id, r) => {
                let now = Instant::now();
                let mut hit = false;
                for e in self.pane.all_mut() {
                    if let Entity::Player(p) = e
                        && p.id == id
                    {
                        p.detail_pending = false;
                        p.detail_asked = Some(now);
                        match &r {
                            Ok(d) => p.detail = Load::Ready(d.clone()),
                            // A failed re-read keeps what's shown; the next one tries again.
                            Err(e) if p.detail.ready().is_some() => crate::log::warn("player", format!("detail re-read failed: {e}")),
                            Err(e) => p.detail = Load::Failed(e.user_message()),
                        }
                        hit = true;
                    }
                }
                hit
            }
            EntityAnswer::PlayerPlays(id, r) => {
                let mut hit = false;
                let mut error = None;
                for e in self.pane.all_mut() {
                    if let Entity::Player(p) = e
                        && p.id == id
                    {
                        p.older_pending = false;
                        hit = true;
                        match (&r, &mut p.screen) {
                            (Ok(page), Load::Ready(s)) => {
                                let known: std::collections::HashSet<String> = s.items.iter().map(|i| i.id.clone()).collect();
                                s.items.extend(page.items.iter().filter(|i| !known.contains(&i.id)).cloned());
                                s.next_before = page.next_before.clone();
                            }
                            (Err(e), _) => error = Some(e.user_message()),
                            _ => {}
                        }
                    }
                }
                if let Some(e) = error {
                    self.pane_error(e);
                }
                hit
            }
            EntityAnswer::Standings(league, r) => self.standings_read(league, r),
            EntityAnswer::Team(id, r) => {
                // Its page says where it stands.
                if let Ok(page) = &r {
                    self.want_standings(page.team.league);
                }
                let (mut hit, mut failed) = (false, false);
                for e in self.pane.all_mut() {
                    if let Entity::Team(t) = e
                        && t.id == id
                    {
                        let kept = t.rereading && r.is_err() && t.load.ready().is_some();
                        t.rereading = false;
                        if !kept {
                            t.load = Load::from(clone_result(&r));
                        }
                        failed |= kept;
                        hit = true;
                    }
                }
                if failed && let Err(e) = &r {
                    self.pane_error(e.user_message());
                }
                hit
            }
            EntityAnswer::Game(id, r) => self.game_reread(&id, &r),
            EntityAnswer::OpenedTeamGame { source_game_id, result } => {
                // Only the Team that asked, and only while it's still the one shown, opens it.
                let team_id = match self.entity() {
                    Some(Entity::Team(t)) if t.opening.as_deref() == Some(source_game_id.as_str()) => Some(t.id.clone()),
                    _ => None,
                };
                let Some(team_id) = team_id else {
                    for e in self.pane.all_mut() {
                        if let Entity::Team(t) = e
                            && t.opening.as_deref() == Some(source_game_id.as_str())
                        {
                            t.opening = None;
                        }
                    }
                    return true;
                };
                let from = self.team_mut(&team_id).and_then(|t| {
                    t.opening = None;
                    t.opening_from.take()
                });
                match result {
                    Ok(Some(game_id)) => {
                        self.open_entity(Open::Game(game_id), None);
                        if let Some(entry) = self.pane.stack.last_mut() {
                            entry.opener = from.clone();
                        }
                        // Focus follows into the Game, as when it opens at once.
                        if from.is_some() {
                            self.pane.focus_to = Some((BACK_KEY.to_string(), true));
                        }
                    }
                    Ok(None) => self.pane_error("That game can't be opened yet.".into()),
                    Err(e) => self.pane_error(e.user_message()),
                }
                true
            }
        }
    }

    /// Something asked for from a pane that couldn't be had. The Mac's error line is on every
    /// screen; the phone's is the Timeline's, so there it's a notice.
    fn pane_error(&mut self, why: String) {
        #[cfg(feature = "phone")]
        if self.phone.nav.can_pop() {
            self.notice = Some(super::act::Notice { text: why, scope: None });
            return;
        }
        self.error = Some(why);
    }

    /// A Game read (again), into every view of it in the history. A failed re-read keeps what's
    /// shown; the next one tries again.
    pub(super) fn game_reread(&mut self, id: &str, r: &crate::backend::Result<GameDetail>) -> bool {
        let mut hit = false;
        for e in self.pane.all_mut() {
            if let Entity::Game { id: open, load } = e
                && open == id
            {
                match r {
                    Err(e) if load.ready().is_some() => crate::log::warn("game", format!("re-read failed: {e}")),
                    _ => *load = Load::from(clone_result(r).map(Box::new)),
                }
                hit = true;
            }
        }
        // And into a Prediction's own list of its Games.
        #[cfg(feature = "phone")]
        if let Some(load) = self.phone.predictions.games.get_mut(id) {
            load.settle(clone_result(r).map(Box::new));
            hit = true;
        }
        hit
    }

    /// `/live` events into Games opened inside the pane (the base is kept by `apply_events`).
    pub(super) fn apply_entity_events(&mut self, events: &[TimelineEvent]) {
        for e in self.pane.all_mut() {
            if let Entity::Game { id, load: Load::Ready(d) } = e {
                keep_game(id, d, events);
            }
        }
        #[cfg(feature = "phone")]
        for (id, load) in &mut self.phone.predictions.games {
            if let Load::Ready(d) = load {
                keep_game(id, d, events);
            }
        }
    }
}

/// `/live` events into one Game that was read.
fn keep_game(id: &str, d: &mut GameDetail, events: &[TimelineEvent]) {
    let mut touched = false;
    for ev in events {
        match ev {
            TimelineEvent::Upsert { item } if item.game_id == id => {
                match d.items.iter_mut().find(|i| i.id == item.id) {
                    Some(slot) => {
                        // Upserts carry no reactions: keep the ones read.
                        let reactions = slot.reactions.take();
                        *slot = (**item).clone();
                        if slot.reactions.is_none() {
                            slot.reactions = reactions;
                        }
                    }
                    None => d.items.push((**item).clone()),
                }
                touched = true;
            }
            TimelineEvent::Remove { id: gone, game_id } if game_id == id => d.items.retain(|i| &i.id != gone),
            TimelineEvent::Game { game } if game.id == id => d.game = (**game).clone(),
            _ => {}
        }
    }
    if touched {
        d.items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
    }
}

/// Answers aren't `Clone` (their error isn't): copy one for each view showing the same entity.
fn clone_result<T: Clone>(r: &Result<T, crate::api::Error>) -> crate::backend::Result<T> {
    match r {
        Ok(v) => Ok(v.clone()),
        Err(crate::api::Error::Api { status, code, message }) => {
            Err(crate::api::Error::Api { status: *status, code: code.clone(), message: message.clone() })
        }
        Err(crate::api::Error::Transport(m)) => Err(crate::api::Error::Transport(m.clone())),
    }
}

// ---------------------------------------------------------------- Keys and commands

/// The pane's commands share the app keymap's shape and are registered there (`keys::REGISTRY`,
/// the Game pane's context): ⌘[ / ⌘] step back and forward (then through the panes opened
/// before), Esc and ← step back while there's a step (at the base, Esc closes the pane as
/// before), F follows the shown Player or Team (at the base Game, F falls through to the
/// Timeline's: the selected Play's). The keymap binds the keys, lists them in the menu bar and
/// the ⌘/ help, and draws their hint badges.
pub use crate::keys::Command;

/// Esc and ←: a step back while there's one; else the pane closes (Esc, as before; ← as the
/// Timeline's). Not while a notice or Who Has? is up: those close first (`State::dismiss`).
fn step_back_or_close(s: &mut State, tx: &mut Tx) -> bool {
    if s.notice.is_some() || s.fx.who_has.showing() {
        return false;
    }
    if !s.pane.stack.is_empty() {
        return s.pane_back(Some(tx));
    }
    s.close_pane()
}

pub const COMMANDS: &[Command] = &[
    // Back and Forward step the entity pane, then the panes opened before (keys/history.rs).
    Command { id: "pane.back", name: "Back", keys: &["mod+["], run: |s, tx| s.pane_back(Some(tx)) || s.history_back() },
    Command { id: "pane.forward", name: "Forward", keys: &["mod+]"], run: |s, tx| s.pane_forward(Some(tx)) || s.history_forward() },
    Command { id: "pane.close", name: "Back or Close Pane", keys: &["escape", "left"], run: step_back_or_close },
    Command { id: "entity.follow", name: "Follow or Unfollow", keys: &["f"], run: |s, _| s.follow_shown() },
    Command { id: "player.older-plays", name: "Earlier Plays", keys: &[], run: |s, _| s.load_older_plays() },
    Command {
        id: "team.schedule",
        name: "Team Schedule",
        keys: &[],
        run: |s, _| {
            s.set_team_tab(TeamTab::Schedule);
            true
        },
    },
    Command {
        id: "team.roster",
        name: "Team Roster",
        keys: &[],
        run: |s, _| {
            s.set_team_tab(TeamTab::Roster);
            true
        },
    },
    Command { id: "flow.previous", name: "Previous Scoring Play", keys: &[], run: |s, _| s.step_flow_pick(-1) },
    Command { id: "flow.next", name: "Next Scoring Play", keys: &[], run: |s, _| s.step_flow_pick(1) },
    Command { id: "box.away", name: "Box Score: Away Team", keys: &[], run: |s, _| s.set_box_view(BoxView::Away) },
    Command { id: "box.teams", name: "Box Score: Team Stats", keys: &[], run: |s, _| s.set_box_view(BoxView::Teams) },
    Command { id: "box.home", name: "Box Score: Home Team", keys: &[], run: |s, _| s.set_box_view(BoxView::Home) },
];

/// The command with this id (ids are the list's; a typo is a bug).
pub fn command(id: &str) -> &'static Command {
    COMMANDS.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no pane command {id}"))
}

// ---------------------------------------------------------------- Tooling scenes

/// A tooling scene: `game` open beside the feed, and `what` opened over it in the pane.
pub(super) fn scene(s: &mut State, game: &str, what: Option<Open>) {
    s.dark.get_or_insert(false);
    s.select(Some(game.to_string()));
    if let Some(w) = what {
        s.open_entity(w, None);
    }
}

pub(super) fn scene_dark(s: &mut State, game: &str, what: Option<Open>) {
    s.dark = Some(true);
    scene(s, game, what);
}

/// The box score's away team, sorted by its second column.
pub(super) fn scene_box(s: &mut State) {
    scene(s, "gm_kc_buf", None);
    s.set_box_view(BoxView::Away);
    s.sort_box("gm_kc_buf", "away-1", 1);
}

pub(super) fn scene_roster(s: &mut State) {
    scene(s, "gm_kc_buf", Some(Open::Team("tm_kc".into())));
    s.set_team_tab(TeamTab::Roster);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Dev};

    fn demo() -> State {
        let mut s = State::new(Config { base: "https://sportsline.dev".into(), token: None, dev: Dev::default() });
        s.start_demo();
        s
    }

    fn top(s: &State) -> Option<Open> {
        s.entity().map(Entity::open)
    }

    #[test]
    fn play_player_team_then_back_and_forward() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        s.open_entity(Open::Play("mock-3".into()), None);
        assert!(matches!(s.entity(), Some(Entity::Play { load: Load::Ready(_), .. })), "demo answers inline");
        s.open_entity(Open::Player("pl_devers".into()), None);
        s.open_entity(Open::Team("tm_bos".into()), None);
        assert_eq!(top(&s), Some(Open::Team("tm_bos".into())));
        assert!(s.pane_back(None));
        assert_eq!(top(&s), Some(Open::Player("pl_devers".into())));
        assert!(s.pane_back(None));
        assert!(s.pane_back(None));
        assert_eq!(top(&s), None, "the base Game again");
        assert!(!s.pane_back(None));
        assert!(s.pane_forward(None));
        assert_eq!(top(&s), Some(Open::Play("mock-3".into())));
        // Opening something new drops what's ahead.
        s.open_entity(Open::Team("tm_nyy".into()), None);
        assert!(!s.pane_forward(None));
        assert_eq!(s.pane.stack.len(), 2);
    }

    #[test]
    fn opening_what_is_shown_does_nothing_and_the_base_game_steps_down() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        s.open_entity(Open::Play("mock-3".into()), None);
        s.open_entity(Open::Play("mock-3".into()), None);
        assert_eq!(s.pane.stack.len(), 1);
        s.open_entity(Open::Game("gm_nyy_bos".into()), None);
        assert!(s.pane.stack.is_empty());
        assert!(s.pane_forward(None));
    }

    #[test]
    fn a_new_game_in_the_list_forgets_the_history() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        s.open_entity(Open::Player("pl_devers".into()), None);
        s.select(Some("gm_kc_buf".into()));
        assert!(s.pane.stack.is_empty() && s.pane.forward.is_empty());
    }

    #[test]
    fn esc_steps_back_through_the_pane_then_closes_it() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        s.open_entity(Open::Play("mock-3".into()), None);
        assert!(s.close_pane());
        assert!(s.entity().is_none() && s.detail.is_some());
        assert!(s.close_pane());
        assert!(s.detail.is_none());
    }

    #[test]
    fn a_team_game_not_stored_yet_is_stored_then_opened() {
        let mut s = demo();
        s.open_entity(Open::Team("tm_kc".into()), None);
        let game = match s.entity() {
            Some(Entity::Team(t)) => t.load.ready().unwrap().games.iter().find(|g| g.game_id.is_none() && g.playable()).cloned().unwrap(),
            _ => panic!("team"),
        };
        s.open_team_game(&game, None);
        let Some(Entity::Game { id, load }) = s.entity() else { panic!("opened the game: {:?}", top(&s)) };
        assert!(id.starts_with("gm_"));
        assert!(load.ready().is_some());
    }

    #[test]
    fn a_failed_reread_keeps_the_players_detail() {
        let mut s = demo();
        s.open_entity(Open::Player("pl_devers".into()), None);
        let shown = |s: &State| matches!(s.entity(), Some(Entity::Player(p)) if p.detail.ready().is_some());
        assert!(shown(&s));
        s.apply_entity(EntityAnswer::PlayerDetail("pl_devers".into(), Err(crate::api::Error::Transport("offline".into()))));
        assert!(shown(&s));
    }

    #[test]
    fn a_failed_reread_keeps_the_game() {
        let mut s = demo();
        s.open_entity(Open::Game("gm_nyy_bos".into()), None);
        let items = |s: &State| s.shown_game().map(|g| g.items.len());
        let before = items(&s);
        assert!(before.is_some_and(|n| n > 0) && s.pane.has_game("gm_nyy_bos"));
        assert!(s.game_reread("gm_nyy_bos", &Err(crate::api::Error::Transport("offline".into()))));
        assert_eq!(items(&s), before);
        assert!(!s.game_reread("gm_other", &Err(crate::api::Error::Transport("offline".into()))));
    }

    #[test]
    fn older_plays_page_in_once() {
        let mut s = demo();
        s.open_entity(Open::Player("pl_devers".into()), None);
        let count = |s: &State| match s.entity() {
            Some(Entity::Player(p)) => p.screen.ready().map(|x| (x.items.len(), x.next_before.is_some())),
            _ => None,
        };
        let (before, more) = count(&s).unwrap();
        assert!(more);
        assert!(s.load_older_plays());
        let (after, more) = count(&s).unwrap();
        assert!(after > before);
        assert!(!more);
        assert!(!s.load_older_plays(), "nothing further");
    }

    #[test]
    fn flow_pick_steps_and_wraps() {
        let mut s = demo();
        s.select(Some("gm_nyy_bos".into()));
        let ids: Vec<String> = scoring_plays(&s.shown_game().unwrap().items).iter().map(|i| i.id.clone()).collect();
        assert!(ids.len() >= 2);
        assert!(s.step_flow_pick(1));
        assert_eq!(s.game_ui("gm_nyy_bos").flow_pick.as_ref(), Some(&ids[0]));
        assert!(s.step_flow_pick(-1));
        assert_eq!(s.game_ui("gm_nyy_bos").flow_pick.as_ref(), ids.last());
    }

    #[test]
    fn box_sort_cycles_by_column() {
        let mut s = demo();
        s.sort_box("g", "away-0", 2);
        assert_eq!(s.game_ui("g").box_sort, Some(("away-0".into(), 2, false)));
        s.sort_box("g", "away-0", 2);
        assert_eq!(s.game_ui("g").box_sort, Some(("away-0".into(), 2, true)));
        s.sort_box("g", "away-0", 2);
        assert_eq!(s.game_ui("g").box_sort, None);
        s.sort_box("g", "away-0", 1);
        s.sort_box("g", "home-0", 1);
        assert_eq!(s.game_ui("g").box_sort, Some(("home-0".into(), 1, false)));
    }

    #[test]
    fn every_command_id_is_unique() {
        let mut ids: Vec<&str> = COMMANDS.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len());
        assert_eq!(crate::keys::key_label(command("pane.back").id).as_deref(), Some("⌘["));
    }
}
