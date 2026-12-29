//! The Timeline's view, as `impl State` kept apart from app/mod.rs: the Sports Day picked,
//! Highlights and "Mine" (the server's Stakes), narrowing to a Prediction or Matchup (a
//! `scope=prediction:`/`matchup:` page of its own), Catch-up, the board's
//! layout, stepping through Scopes (keys and trackpad swipes), the open Game's own events,
//! reconnecting when the Mac wakes, and the screen's commands (`COMMANDS`): what its keys and
//! buttons run, for the app's keymap to bind (native-keyboard-spec.md).

use rune::{PointerButton, PowerEvent, Tx};

use super::{Detail, Load, State, Tab};
use crate::api::{GameSummary, ItemKind, Side, TimelineEvent, TimelineItem, TimelinePage, TimelineQuery};
use crate::backend::{self, Request, Response};
use crate::prefs;
use crate::timeline::{self, CatchUp, Narrow, Timeline, View};

/// A fresh view, with this Mac's saved preferences.
pub(super) fn fresh_view() -> View {
    view_from(prefs::load())
}

pub(super) fn view_from(p: prefs::Prefs) -> View {
    View {
        board_row: p.board_row,
        catchup_dismissed: p.catchup_dismissed,
        last_league: p.last_league,
        mine: p.games_mine,
        ..View::default()
    }
}

/// The Mac woke (or the Viewer came back to their session): the socket is asked to answer now, and
/// replaced if it doesn't, rather than waiting to notice it's dead.
pub(super) fn on_power(s: &mut State, ev: PowerEvent, _: &mut Tx) {
    if matches!(ev, PowerEvent::DidWake { .. } | PowerEvent::ScreenUnlocked | PowerEvent::SessionActive) {
        crate::live::nudge();
        // Asleep across days: today's page, so the Timeline (and the Matchup's Games) move on.
        s.check_clock(chrono::Utc::now());
    }
}

impl State {
    /// Someone to act as (Reactions and Follows need a Viewer, or the demo's).
    pub fn signed_in_or_demo(&self) -> bool {
        matches!(self.auth, super::Auth::SignedIn { .. } | super::Auth::Demo)
    }

    /// The Timeline's own keys; every other screen's stay as they are (one prefs.json).
    fn save_prefs(&self) {
        let (board_row, dismissed, last_league) = (self.view.board_row, self.view.catchup_dismissed.clone(), self.view.last_league.clone());
        prefs::update(move |p| {
            p.board_row = board_row;
            p.catchup_dismissed = dismissed;
            p.last_league = last_league;
        });
    }

    /// After boot: today's Sports Day, the Read Marker Catch-up counts from, Highlights' start,
    /// and the Predictions and Matchups that Stakes read.
    pub(super) fn booted_timeline(&mut self) {
        self.view.today = self.tl.sports_day.clone();
        if self.view.catchup_since.is_none() {
            self.view.catchup_since = self.account.read_at.clone();
        }
        // On when the Viewer sees every League (no Follows of their own), as on the web.
        self.view.highlights = self.account.follows.is_empty();
        if matches!(self.preds, Load::Idle) {
            self.load_predictions();
        }
        if matches!(self.fantasy, Load::Idle) {
            self.load_fantasy();
        }
    }

    /// Ask for the Scope's first page on the day shown (a Scope switch).
    pub(super) fn request_page(&mut self, query: TimelineQuery) {
        self.view.narrow = None;
        self.request_query(query);
    }

    /// Ask for `query`'s first page on the day shown.
    fn request_query(&mut self, query: TimelineQuery) {
        self.view.older_failed = false;
        // The Games tab returns to the filter last chosen.
        if timeline::is_games(&self.scope) && self.view.last_league.as_deref() != Some(&self.scope) {
            self.view.last_league = Some(self.scope.clone());
            self.save_prefs();
        }
        match self.view.day.clone() {
            Some(day) => {
                self.view.day_loading = true;
                self.request(Request::Day { query, day });
            }
            None => self.request(Request::Timeline(query)),
        }
    }

    /// ⌘R: the day shown again (its first page and Games), and the open Game.
    pub fn refresh_timeline(&mut self) {
        let Some(query) = self.query.clone() else { return };
        let day = self.view.sports_day().to_string();
        if day.is_empty() {
            return;
        }
        self.page_loading = true;
        self.request(Request::Day { query, day });
        if let Some(id) = self.selected.clone() {
            self.request(Request::Game(id));
        }
        if let Some(super::entity::Entity::Standings(league, _)) = self.entity() {
            self.read_standings(*league);
        }
    }

    /// Show a Sports Day (None, or today's: today, live again).
    pub fn select_day(&mut self, day: Option<String>) {
        let day = day.filter(|d| *d != self.view.today && !self.view.today.is_empty());
        if day == self.view.day {
            return;
        }
        self.view.day = day;
        self.view.catchup_open = false;
        self.view.older_failed = false;
        self.select(None);
        self.loading_older = false;
        let shown = self.view.sports_day().to_string();
        self.tl = Timeline::new(&shown);
        let Some(query) = self.query.clone() else { return };
        self.page_loading = true;
        self.view.day_loading = true;
        self.request(Request::Day { query, day: shown });
    }

    /// A Play from a later Sports Day (the Mac slept through the turn of the day, or several, or
    /// it passed while live): today moves on to the latest, and its page and Games are read. Only
    /// Plays: a Game of tomorrow's can change (a postponement) before its day begins. Only a day
    /// that has begun: tomorrow, or any up to the clock's (a far-off day is bad data, not today).
    pub(super) fn roll_on_events(&mut self, events: &[TimelineEvent]) {
        let Some(next) = timeline::shift_day(&self.view.today, 1) else { return };
        let clock = timeline::sports_day_of(chrono::Utc::now()).format("%Y-%m-%d").to_string();
        let latest = events
            .iter()
            .filter_map(|e| match e {
                TimelineEvent::Upsert { item } => Some(item.sports_day.as_str()),
                _ => None,
            })
            .filter(|d| *d == next || *d <= clock.as_str())
            .max();
        if let Some(day) = latest {
            self.roll_to(day.to_string());
        }
    }

    /// Today moves on to `day`, a later Sports Day than today's, while today shows: its page and
    /// Games are read. Whether it moved.
    pub(super) fn roll_to(&mut self, day: String) -> bool {
        if !self.view.is_today() || self.view.today.is_empty() || day <= self.view.today {
            return false;
        }
        self.view.today = day.clone();
        self.view.clock_asked = None;
        self.tl = Timeline::new(&day);
        if let Some(query) = self.query.clone() {
            self.page_loading = true;
            self.request(Request::Day { query, day });
        }
        true
    }

    /// The clock has passed into a later Sports Day than the Timeline's today (the Mac woke after
    /// days asleep, before any Play says so): ask the server for today's page, once a day; its
    /// answer moves today on (`Response::Page`). The server's day decides, not the Mac's clock.
    pub(crate) fn check_clock(&mut self, now: chrono::DateTime<chrono::Utc>) {
        if self.is_demo() || !self.view.is_today() || self.view.today.is_empty() {
            return;
        }
        let clock = timeline::sports_day_of(now).format("%Y-%m-%d").to_string();
        if clock <= self.view.today || self.view.clock_asked.as_deref() == Some(clock.as_str()) {
            return;
        }
        let Some(query) = self.query.clone() else { return };
        self.view.clock_asked = Some(clock);
        self.request(Request::Timeline(query));
    }

    /// A reset's page from a day after today's: today moves on.
    pub(super) fn roll_day(&mut self, page: &TimelinePage) {
        if self.view.is_today() && !self.view.today.is_empty() && page.sports_day > self.view.today {
            self.view.today = page.sports_day.clone();
            self.tl = Timeline::new(&page.sports_day);
            self.tl.next_before = page.next_before.clone();
        }
    }

    pub fn toggle_highlights(&mut self) {
        self.view.highlights = !self.view.highlights;
    }

    pub fn toggle_board(&mut self) {
        self.view.board_row = !self.view.board_row;
        self.save_prefs();
    }

    /// Narrow to one Prediction or Matchup; the same again (or None) widens back.
    pub fn narrow(&mut self, n: Option<Narrow>) {
        self.select(None);
        let next = if n == self.view.narrow { None } else { n };
        self.set_narrow(next);
    }

    /// What the feed is read with: the Scope, or the one Prediction or Matchup it's narrowed to,
    /// which the server covers (`prediction:<id>`, `matchup:<leagueId>`).
    pub fn timeline_scope(&self) -> String {
        match &self.view.narrow {
            Some(Narrow::Prediction(id)) => format!("prediction:{id}"),
            Some(Narrow::Matchup(id)) => format!("matchup:{id}"),
            None => self.scope.clone(),
        }
    }

    /// Narrow (or widen back): the feed is read again for it, and `/live` follows it.
    pub(super) fn set_narrow(&mut self, n: Option<Narrow>) {
        if n == self.view.narrow {
            return;
        }
        self.view.narrow = n;
        if self.query.is_none() {
            return; // not booted: the boot's page is the Scope's
        }
        let query = TimelineQuery::Scope(self.timeline_scope());
        self.query = Some(query.clone());
        self.tl = self.tl.rescoped(&self.tl.sports_day.clone());
        self.loading_older = false;
        self.page_loading = true;
        self.request_query(query);
    }

    /// What the Predictions or Fantasy Scope can be narrowed to, in order: the open Predictions,
    /// or the leagues with a Matchup (scopePages.ts). Empty under any other Scope, whose
    /// narrowing is the board's Games.
    pub fn narrow_options(&self) -> Vec<Narrow> {
        match self.scope.as_str() {
            "predictions" => self
                .preds
                .ready()
                .map(|(p, _)| p.predictions.iter().filter(|p| p.status == "open").map(|p| Narrow::Prediction(p.id.clone())).collect())
                .unwrap_or_default(),
            "fantasy" => self
                .fantasy
                .ready()
                .map(|f| f.leagues.iter().filter(|l| l.enabled && l.matchup.is_some()).map(|l| Narrow::Matchup(l.id.clone())).collect())
                .unwrap_or_default(),
            _ => vec![],
        }
    }

    /// The Games on the board for what the Timeline shows (the Scope's, or the narrowing's), in
    /// the board's order: the Viewer's stakes first, then by start. Narrowed, the Games its plays
    /// came from, and a Prediction's Legs' Games before any play.
    pub fn board_games(&self) -> Vec<&GameSummary> {
        let row: Vec<crate::api::League> = self.scopes.as_ref().map(|sc| sc.leagues.iter().map(|l| l.league).collect()).unwrap_or_default();
        let legs: Vec<&str> = match &self.view.narrow {
            Some(Narrow::Prediction(id)) => self
                .preds
                .ready()
                .and_then(|(p, _)| p.predictions.iter().find(|p| &p.id == id))
                .map(|p| p.legs.iter().filter_map(|l| l.game.as_ref().map(|g| g.id.as_str())).collect())
                .unwrap_or_default(),
            _ => vec![],
        };
        // Which Games have plays here, read once, and only if the Scope asks.
        let played = std::cell::OnceCell::new();
        let has_items = |id: &str| played.get_or_init(|| timeline::games_with_items(&self.tl.items)).contains(id);
        let mut games: Vec<&GameSummary> = self
            .tl
            .games
            .values()
            .filter(|g| match &self.view.narrow {
                Some(_) => legs.contains(&g.id.as_str()) || has_items(&g.id),
                None => timeline::in_scope_by(g, &self.scope, &row, &self.account.follows, has_items),
            })
            .collect();
        games.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
        timeline::board_order(&games, |g| !timeline::game_stakes(g).is_empty())
    }

    /// Step the narrowing (⇧] ⇧[): under Predictions and Fantasy through the cards, under the
    /// other Scopes through the board's Games (each opens beside the feed, as a tile does). The
    /// whole Scope is a stop between the last and the first. Whether there was anything to step.
    fn step_narrowing(&mut self, by: isize, tx: &mut Tx) -> bool {
        let options = self.narrow_options();
        if !options.is_empty() {
            let at = self.view.narrow.as_ref().and_then(|n| options.iter().position(|o| o == n));
            let next = step_stop(at, by, options.len()).map(|i| options[i].clone());
            self.select(None);
            self.set_narrow(next.clone());
            let key = match &next {
                Some(n) => narrow_key(n),
                None => options.first().map(narrow_key).unwrap_or_default(),
            };
            tx.scroll_into_view(key.clone());
            if self.ring(tx) {
                tx.focus(key, true);
            }
            return true;
        }
        let ids: Vec<String> = self.board_games().iter().map(|g| g.id.clone()).collect();
        if ids.is_empty() {
            return false;
        }
        let at = self.selected.as_ref().and_then(|g| ids.iter().position(|i| i == g));
        match step_stop(at, by, ids.len()) {
            Some(i) => {
                let key = format!("tile-{}", ids[i]);
                self.open_game(ids[i].clone(), Some(key.clone()));
                tx.scroll_into_view(key.clone());
                if self.ring(tx) {
                    tx.focus(key, true);
                }
            }
            None => self.select(None),
        }
        true
    }

    /// ⌘⌫ (and Esc in the cards): back to the whole Scope. Whether it was narrowed.
    pub fn clear_narrowing(&mut self) -> bool {
        if self.view.narrow.is_some() {
            self.set_narrow(None);
            return true;
        }
        if self.selected.is_some() && self.tab == Tab::Timeline {
            self.select(None);
            return true;
        }
        false
    }

    /// The Viewer has Stakes, as the server said.
    pub fn has_stakes(&self) -> bool {
        self.has_stakes
    }

    /// All or Mine is a question here: on Games, with Stakes. Everything on Predictions and
    /// Fantasy is the Viewer's already.
    pub fn offers_mine(&self) -> bool {
        self.has_stakes && timeline::is_games(&self.scope)
    }

    /// The feed shows only Mine: chosen on Games, and Games is what's shown.
    pub fn only_mine(&self) -> bool {
        self.view.mine && self.offers_mine()
    }

    /// Choose All or Mine for Games, kept for next time.
    pub fn set_mine(&mut self, mine: bool) {
        self.view.mine = mine;
        prefs::update(|p| p.games_mine = mine);
    }

    /// Catch-up, today only, until dismissed for this Read Marker.
    pub fn catch_up(&self) -> Option<CatchUp<'_>> {
        let since = self.view.catchup_since.as_deref().filter(|_| self.view.is_today())?;
        if self.view.catchup_dismissed.as_deref() == Some(since) {
            return None;
        }
        timeline::catch_up(self.tl.items.values(), since)
    }

    pub fn open_catch_up(&mut self) {
        self.select(None);
        self.view.catchup_open = true;
    }

    pub fn dismiss_catch_up(&mut self) {
        self.view.catchup_dismissed = self.view.catchup_since.clone();
        self.view.catchup_open = false;
        self.save_prefs();
    }

    /// What the Games tab goes back to.
    pub fn games_filter(&self) -> String {
        let leagues = self.scopes.as_ref().map_or(&[][..], |s| &s.leagues);
        timeline::games_filter(self.view.last_league.as_deref(), leagues, !self.account.follows.is_empty())
    }

    /// Where swiping and [ ] stop: the tabs, Games standing for its filter.
    pub fn scope_stops(&self) -> Vec<String> {
        let Some(sc) = &self.scopes else { return vec![] };
        sc.tabs
            .iter()
            .filter(|t| t.scope != "following")
            .map(|t| if t.scope == "all" { self.games_filter() } else { t.scope.clone() })
            .collect()
    }

    /// Step to the next (+1) or previous (-1) Scope. Not while a Game is open: that's a
    /// drill-in, not a view. Whether it moved.
    pub fn step_scope(&mut self, by: i32) -> bool {
        if self.tab != Tab::Timeline || self.selected.is_some() {
            return false;
        }
        let stops = self.scope_stops();
        let on_games = timeline::is_games(&self.scope);
        let Some(at) = stops.iter().position(|s| *s == self.scope || (on_games && timeline::is_games(s))) else {
            return false;
        };
        let Some(next) = at.checked_add_signed(by as isize).and_then(|i| stops.get(i)).cloned() else { return false };
        self.select_scope(&next);
        true
    }

    /// Whether focus moved by a command shows its ring: from a key, or while the keyboard drives.
    fn ring(&self, tx: &Tx) -> bool {
        self.view.by_key || tx.focus_visible()
    }

    /// The Plays on screen, in order: the Scope's (or narrowing's) items, through the open Game,
    /// Highlights and "Mine" (what the server said moves one of the Viewer's stakes).
    pub fn shown(&self) -> Vec<&TimelineItem> {
        let only_mine = self.only_mine();
        self.tl
            .ordered()
            .into_iter()
            .filter(|it| self.selected.as_ref().is_none_or(|g| g == &it.game_id))
            .filter(|it| !self.view.highlights || timeline::is_highlight(it))
            .filter(|it| !only_mine || it.stakes.as_ref().and_then(Option::as_ref).is_some_and(|s| s.affects_me))
            .collect()
    }

    /// `/live` upserts carry no Stakes: ask for the new ones naming a Player (today, while the
    /// Viewer has any).
    pub(super) fn ask_stakes(&mut self) {
        if !self.has_stakes || !self.view.is_today() {
            return;
        }
        let ids = self.tl.to_tag();
        if !ids.is_empty() {
            self.request(Request::Stakes(ids));
        }
    }

    /// Put the keyboard on a Play (its ring shows). With a Game open (the feed narrowed to it),
    /// closing the pane brings focus back to this Play.
    fn focus_item(&mut self, id: String, tx: &mut Tx) -> bool {
        if self.detail.is_some() {
            self.view.opener = Some(item_key(&id));
        }
        tx.focus(item_key(&id), self.ring(tx));
        self.view.cursor = Some(id);
        true
    }

    /// Move the keyboard `by` Plays (J/K); from nowhere, to the first.
    fn step_item(&mut self, by: isize, tx: &mut Tx) -> bool {
        let ids: Vec<String> = self.shown().iter().map(|i| i.id.clone()).collect();
        let at = self.view.cursor.as_ref().and_then(|c| ids.iter().position(|i| i == c));
        let next = match at {
            Some(i) => i.checked_add_signed(by).filter(|j| *j < ids.len()),
            None => (!ids.is_empty()).then_some(0),
        };
        match next {
            Some(j) => self.focus_item(ids[j].clone(), tx),
            None => {
                if by > 0 {
                    self.load_older(); // past the last: the next page
                }
                false
            }
        }
    }

    /// The next (or previous) Play from another Game (⌥↓ ⌥↑).
    fn step_game(&mut self, by: isize, tx: &mut Tx) -> bool {
        let shown = self.shown();
        let at = self.view.cursor.as_ref().and_then(|c| shown.iter().position(|i| &i.id == c)).unwrap_or(0);
        let Some(game) = shown.get(at).map(|i| i.game_id.clone()) else { return false };
        let found = if by > 0 {
            shown.iter().skip(at).find(|i| i.game_id != game).map(|i| i.id.clone())
        } else {
            // The first Play of the Game group before this one.
            let before: Vec<&&TimelineItem> = shown[..at].iter().rev().skip_while(|i| i.game_id == game).collect();
            let prev = before.first().map(|i| i.game_id.clone());
            before.iter().take_while(|i| Some(&i.game_id) == prev.as_ref()).last().map(|i| i.id.clone())
        };
        found.is_some_and(|id| self.focus_item(id, tx))
    }

    /// The first (or last, loading older) Play.
    fn edge_item(&mut self, last: bool, tx: &mut Tx) -> bool {
        let id = if last { self.shown().last().map(|i| i.id.clone()) } else { self.shown().first().map(|i| i.id.clone()) };
        if last {
            self.load_older();
        }
        id.is_some_and(|id| self.focus_item(id, tx))
    }

    /// N: the first Play the Read Marker had already covered ("new since you looked").
    fn jump_to_read_marker(&mut self, tx: &mut Tx) -> bool {
        let Some(read) = self.account.read_at.clone().filter(|_| self.view.is_today()) else { return false };
        let id = self.shown().iter().find(|it| it.occurred_at.as_str() <= read.as_str()).map(|i| i.id.clone());
        id.is_some_and(|id| self.focus_item(id, tx))
    }

    /// Open a Game in the pane, remembering what opened it (focus goes back there on close).
    pub fn open_game(&mut self, game: String, opener: Option<String>) {
        if self.selected.as_ref() != Some(&game) {
            self.select(Some(game));
        }
        self.view.opener = opener;
    }

    /// The Play under the keyboard.
    fn cursor_item(&self) -> Option<&TimelineItem> {
        self.view.cursor.as_ref().and_then(|c| self.tl.items.get(c))
    }

    /// Return / →: the focused Play's Game in the pane (focus stays in the list); ⌘Return
    /// moves focus into it.
    fn open_cursor(&mut self, into_pane: bool, tx: &mut Tx) -> bool {
        let Some((id, game)) = self.cursor_item().map(|i| (i.id.clone(), i.game_id.clone())) else { return false };
        self.open_game(game, Some(item_key(&id)));
        if into_pane {
            tx.focus("close-pane", self.ring(tx));
        }
        true
    }

    /// E: react to the focused Play (its Game opens with the Reactions, focus on them).
    fn react_cursor(&mut self, tx: &mut Tx) -> bool {
        let Some((id, game, kind)) = self.cursor_item().map(|i| (i.id.clone(), i.game_id.clone(), i.kind)) else { return false };
        if kind != ItemKind::Play || !self.signed_in_or_demo() {
            return false;
        }
        self.open_game(game, Some(item_key(&id)));
        self.play_open = Some(id.clone());
        tx.focus(format!("react-{id}-0"), self.ring(tx));
        true
    }

    /// F: follow (or unfollow) the focused Play's Player, else its acting Team.
    fn follow_cursor(&mut self) -> bool {
        let Some(it) = self.cursor_item() else { return false };
        let (league, target) = match (it.players.first(), it.side) {
            (Some(p), _) => (it.league, ("player", p.id.clone(), p.name.clone())),
            (None, Some(Side::Home)) => (it.league, ("team", it.home_team.id.clone(), it.home_team.abbreviation.clone())),
            (None, Some(Side::Away)) => (it.league, ("team", it.away_team.id.clone(), it.away_team.abbreviation.clone())),
            (None, None) => return false,
        };
        if !self.signed_in_or_demo() {
            return false;
        }
        let (kind, id, label) = target;
        self.toggle_follow(kind, id, label, league);
        true
    }

    /// D: the Sports Day picker, with the keyboard on the day shown (← → move through days).
    fn open_day_picker(&mut self, tx: &mut Tx) -> bool {
        if self.view.today.is_empty() {
            return false;
        }
        self.view.day_picker = !self.view.day_picker;
        if self.view.day_picker {
            let day = format!("day-{}", self.view.sports_day());
            tx.scroll_into_view(day.clone());
            if self.ring(tx) {
                tx.focus(day, true);
            }
        }
        true
    }

    /// Esc after sheets and the pane: the day picker closes, then a narrowing widens.
    pub(super) fn timeline_escape(&mut self) -> bool {
        if self.tab != Tab::Timeline {
            return false;
        }
        if self.view.day_picker {
            self.view.day_picker = false;
            return true;
        }
        if self.view.narrow.is_some() {
            self.set_narrow(None);
            return true;
        }
        false
    }

    /// A trackpad swipe (Rune delivers it as Back/Forward): fingers left, the next Scope.
    pub fn swipe(&mut self, b: PointerButton) -> bool {
        match b {
            PointerButton::Forward => self.step_scope(1),
            PointerButton::Back => self.step_scope(-1),
            _ => false,
        }
    }

    /// The Game in the pane gets all its events (today's; a past day's Games are over).
    pub(super) fn follow_open_game(&mut self) {
        if self.selected.is_some() {
            self.view.catchup_open = false;
        }
        self.backend.watch_game(self.selected.clone().filter(|_| self.view.is_today()));
    }

    /// `/live` events into the open Game Detail for its Game.
    pub(super) fn detail_events(&mut self, events: &[TimelineEvent]) {
        let Some(Detail { id, load: Load::Ready(d) }) = &mut self.detail else { return };
        for ev in events {
            match ev {
                TimelineEvent::Upsert { item } if &item.game_id == id => match d.items.iter_mut().find(|i| i.id == item.id) {
                    Some(slot) => {
                        // Live and catch-up upserts carry no reactions: keep the ones read.
                        let reactions = slot.reactions.take();
                        *slot = (**item).clone();
                        if slot.reactions.is_none() {
                            slot.reactions = reactions;
                        }
                    }
                    None => d.items.push((**item).clone()),
                },
                TimelineEvent::Remove { id: gone, .. } => d.items.retain(|i| &i.id != gone),
                TimelineEvent::Game { game } if &game.id == id => d.game = (**game).clone(),
                _ => {}
            }
        }
        d.items.sort_by(|a, b| a.sequence.total_cmp(&b.sequence));
    }

    /// The Timeline's answers that app/mod.rs hands over: a past day's page, an older page, the
    /// open Game's own events.
    pub(super) fn apply_timeline(&mut self, r: Response) -> bool {
        match r {
            Response::Day { query, day, result } => {
                if self.query.as_ref() != Some(&query) || day != self.view.sports_day() {
                    return false; // another Scope's, or another day's
                }
                self.page_loading = false;
                self.view.day_loading = false;
                match result {
                    Ok((page, games)) => {
                        self.error = None;
                        self.follows = backend::live_follows(&query, &page);
                        self.tl = Timeline::new(&day);
                        self.tl.next_before = page.next_before;
                        self.tl.with_items(page.items);
                        self.tl.with_games(games);
                        self.setup = page.setup;
                        self.has_stakes = page.has_stakes;
                        self.has_outlook = page.has_outlook;
                    }
                    Err(e) => self.error = Some(e.user_message()),
                }
            }
            Response::Older(query, r) => {
                if self.query.as_ref() != Some(&query) {
                    return false;
                }
                self.loading_older = false;
                match r {
                    Ok(page) => {
                        self.view.older_failed = false;
                        // Another day's (picked while it loaded) merges nothing: items are by day.
                        if page.sports_day == self.tl.sports_day {
                            self.tl.next_before = page.next_before;
                            self.tl.with_items(page.items);
                        }
                    }
                    Err(e) => {
                        self.view.older_failed = true;
                        self.error = Some(e.user_message());
                    }
                }
            }
            Response::GameLive(id, events) => {
                if self.detail.as_ref().is_none_or(|d| d.id != id) && !self.pane.has_game(&id) {
                    return false;
                }
                // Its plays may alert (each item once, so one also on `/live` alerts once).
                self.alert_on(&events);
                self.detail_events(&events);
                self.apply_entity_events(&events); // a Play or the Game open in the entity pane
                // The Game's score and Situation, for the board too; its plays stay out of a
                // Scope that doesn't cover them.
                let games: Vec<TimelineEvent> = events.into_iter().filter(|e| matches!(e, TimelineEvent::Game { .. })).collect();
                self.tl.apply(games);
            }
            // The gap after a (re)connect, through the same merge as `/live` frames (reactions
            // kept: changes don't carry them).
            // A reset: the first page and the Games again, in place of what was held (as a
            // fresh load: older pages come back as the feed scrolls).
            Response::GapFilled(query, page, games) => {
                if self.query.as_ref() != Some(&query) || !self.view.is_today() {
                    return false;
                }
                self.refetches += 1;
                self.roll_day(&page);
                if page.sports_day == self.tl.sports_day {
                    let reread = Timeline::new(&page.sports_day);
                    let old = std::mem::replace(&mut self.tl, reread);
                    self.tl.live_ids = old.live_ids;
                    self.tl.next_before = page.next_before;
                    self.tl.with_items(page.items);
                    self.tl.with_games(games);
                    self.has_stakes = page.has_stakes;
                    self.has_outlook = page.has_outlook;
                    self.loading_older = false;
                    self.view.older_failed = false;
                }
            }
            Response::Changes(query, events) => {
                if self.query.as_ref() != Some(&query) {
                    return false; // asked for an earlier Scope
                }
                self.refetches += 1;
                // What happened while away alerts as `/live` would have, within the web's rules:
                // only items under 15 minutes old, once each, capped per Game (notify.rs).
                self.alert_on(&events);
                return self.apply_events(events);
            }
            _ => return false,
        }
        true
    }
}

/// A Play's element key.
pub fn item_key(id: &str) -> String {
    format!("item-{id}")
}

/// A narrowing card's element key.
pub fn narrow_key(n: &Narrow) -> String {
    match n {
        Narrow::Prediction(id) | Narrow::Matchup(id) => format!("narrow-{id}"),
    }
}

/// From stop `at` (None: the whole Scope) `by` one, through `len` stops and the whole Scope
/// between the last and the first.
fn step_stop(at: Option<usize>, by: isize, len: usize) -> Option<usize> {
    match at {
        None if by > 0 => Some(0),
        None => len.checked_sub(1),
        Some(i) => i.checked_add_signed(by).filter(|j| *j < len),
    }
}

/// The Timeline's commands share the keymap's shape (registered in `keys::REGISTRY`, which binds
/// their keys, lists them in the menu bar and the ⌘/ help, and draws their keycap hints).
pub use crate::keys::Command;

/// Run the command `id` (a button's press). Whether it did anything.
pub fn run(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    crate::keys::run(s, id, tx)
}

pub fn command(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The Timeline's commands (docs: native-keyboard-spec.md, "Lists", "Timeline only").
pub const COMMANDS: &[Command] = &[
    Command { id: "timeline.next-play", name: "Next Play", keys: &["j", "down"], run: |s, tx| s.step_item(1, tx) },
    Command { id: "timeline.previous-play", name: "Previous Play", keys: &["k", "up"], run: |s, tx| s.step_item(-1, tx) },
    Command { id: "timeline.next-game", name: "Next Game's Plays", keys: &["alt+down"], run: |s, tx| s.step_game(1, tx) },
    Command { id: "timeline.previous-game", name: "Previous Game's Plays", keys: &["alt+up"], run: |s, tx| s.step_game(-1, tx) },
    Command { id: "timeline.first-play", name: "First Play", keys: &["mod+up", "home"], run: |s, tx| s.edge_item(false, tx) },
    Command { id: "timeline.last-play", name: "Last Play (loads older)", keys: &["mod+down", "end"], run: |s, tx| s.edge_item(true, tx) },
    Command { id: "timeline.open", name: "Open Game", keys: &["enter", "right"], run: |s, tx| s.open_cursor(false, tx) },
    Command { id: "timeline.open-focus", name: "Open Game and Go to It", keys: &["mod+enter"], run: |s, tx| s.open_cursor(true, tx) },
    Command { id: "timeline.close-pane", name: "Close Game", keys: &["left"], run: |s, _| s.close_pane() },
    Command { id: "timeline.new-since", name: "Go to New Since You Looked", keys: &["n"], run: |s, tx| s.jump_to_read_marker(tx) },
    Command { id: "timeline.next-scope", name: "Next Scope", keys: &["]", "ctrl+tab"], run: |s, _| s.step_scope(1) },
    Command { id: "timeline.previous-scope", name: "Previous Scope", keys: &["[", "ctrl+shift+tab"], run: |s, _| s.step_scope(-1) },
    Command {
        id: "timeline.next-narrowing",
        name: "Next Matchup, Prediction or Game",
        keys: &["shift+]"],
        run: |s, tx| s.step_narrowing(1, tx),
    },
    Command {
        id: "timeline.previous-narrowing",
        name: "Previous Matchup, Prediction or Game",
        keys: &["shift+["],
        run: |s, tx| s.step_narrowing(-1, tx),
    },
    Command { id: "timeline.clear-narrowing", name: "Show the Whole Scope", keys: &["mod+backspace"], run: |s, _| s.clear_narrowing() },
    Command {
        id: "timeline.highlights",
        name: "Highlights",
        keys: &["h"],
        run: |s, _| {
            s.toggle_highlights();
            true
        },
    },
    Command {
        id: "timeline.mine",
        name: "Only My Plays",
        keys: &["m"],
        run: |s, _| {
            let offered = s.offers_mine();
            if offered {
                s.set_mine(!s.view.mine);
            }
            offered
        },
    },
    Command { id: "timeline.sports-day", name: "Sports Day…", keys: &["d"], run: |s, tx| s.open_day_picker(tx) },
    Command {
        id: "timeline.today",
        name: "Today",
        keys: &["t"],
        run: |s, _| {
            let moved = !s.view.is_today();
            s.select_day(None);
            moved
        },
    },
    Command { id: "timeline.standings", name: "Standings", keys: &["s"], run: |s, tx| s.open_standings(tx) },
    Command { id: "timeline.react", name: "React", keys: &["e"], run: |s, tx| s.react_cursor(tx) },
    Command { id: "timeline.follow", name: "Follow Player or Team", keys: &["f"], run: |s, _| s.follow_cursor() },
    Command {
        id: "timeline.board-layout",
        name: "Board as Grid or Row",
        keys: &["g"],
        run: |s, _| {
            s.toggle_board();
            true
        },
    },
    Command {
        id: "timeline.catch-up",
        name: "Catch Up",
        keys: &[],
        run: |s, _| {
            let any = s.catch_up().is_some();
            if any {
                s.open_catch_up();
            }
            any
        },
    },
    Command {
        id: "timeline.dismiss-catch-up",
        name: "Dismiss Catch-up",
        keys: &[],
        run: |s, _| {
            s.dismiss_catch_up();
            true
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    use rune::Chord;

    #[test]
    fn every_command_has_a_unique_id_and_keys_that_parse() {
        let mut ids: Vec<&str> = COMMANDS.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len(), "ids are unique");
        for c in COMMANDS {
            assert!(c.id.starts_with("timeline."), "{}", c.id);
            for k in c.keys {
                assert!(Chord::parse(k).is_ok(), "{}: {k} doesn't parse", c.id);
            }
        }
        // No key bound twice.
        let mut keys: Vec<String> =
            COMMANDS.iter().flat_map(|c| c.keys.iter().filter_map(|k| Chord::parse(k).ok()).map(|ch| ch.to_string())).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n, "a key runs one command");
    }
}
