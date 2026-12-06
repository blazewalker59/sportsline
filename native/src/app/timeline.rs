//! The Timeline's view, as `impl State` kept apart from app/mod.rs: the Sports Day picked,
//! Highlights and "Affects me", narrowing to a Prediction or Matchup, Catch-up, the board's
//! layout, stepping through Scopes (keys and trackpad swipes), the open Game's own socket,
//! reconnecting when the Mac wakes, and the screen's commands (`COMMANDS`): what its keys and
//! buttons run, for the app's keymap to bind (native-keyboard-spec.md).

use rune::{Chord, KeyEvent, PointerButton, PowerEvent, Tx};

use super::{Detail, Load, State, Tab};
use crate::api::{ItemKind, Side, TimelineEvent, TimelineItem, TimelinePage, TimelineQuery};
use crate::backend::{self, Request, Response};
use crate::prefs;
use crate::stakes::StakeIndex;
use crate::timeline::{self, CatchUp, Cover, Narrow, Timeline, View};

/// A fresh view, with this Mac's saved preferences.
pub(super) fn fresh_view() -> View {
    let p = prefs::load();
    View { board_row: p.board_row, catchup_dismissed: p.catchup_dismissed, last_league: p.last_league, ..View::default() }
}

/// The Mac woke (or the Viewer came back to their session): the sockets reconnect now and read
/// what they missed, rather than waiting to notice they're dead.
pub(super) fn on_power(_: &mut State, ev: PowerEvent, _: &mut Tx) {
    if matches!(ev, PowerEvent::DidWake { .. } | PowerEvent::ScreenUnlocked | PowerEvent::SessionActive) {
        crate::live::nudge();
    }
}

impl State {
    /// Someone to act as (Reactions and Follows need a Viewer, or the demo's).
    fn signed_in_or_demo(&self) -> bool {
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
        self.view.older_failed = false;
        // The All tab returns to the League row's choice.
        if (self.scope == "all" || self.scope.starts_with("league:")) && self.view.last_league.as_deref() != Some(&self.scope) {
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

    /// A Play from the next Sports Day (the Mac slept through the turn of the day, or it passed
    /// while live): today moves on, and the new day's page and Games are read. Only Plays: a
    /// Game of tomorrow's can change (a postponement) before its day begins.
    pub(super) fn roll_on_events(&mut self, events: &[TimelineEvent]) {
        if !self.view.is_today() || self.view.today.is_empty() {
            return;
        }
        let Some(next) = timeline::shift_day(&self.view.today, 1) else { return };
        let begun = events.iter().any(|e| matches!(e, TimelineEvent::Upsert { item } if item.sports_day == next));
        if !begun {
            return;
        }
        let day = next;
        self.view.today = day.clone();
        self.tl = Timeline::new(&day);
        let Some(query) = self.query.clone() else { return };
        self.page_loading = true;
        self.request(Request::Day { query, day });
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
        self.view.narrow = if n == self.view.narrow { None } else { n };
    }

    /// What the narrowing covers, if there is one to read.
    pub fn cover(&self) -> Option<Cover> {
        match self.view.narrow.as_ref()? {
            Narrow::Prediction(id) => self.preds.ready()?.0.predictions.iter().find(|p| &p.id == id).map(Cover::prediction),
            Narrow::Matchup(id) => self.fantasy.ready()?.leagues.iter().find(|l| &l.id == id).map(Cover::matchup),
        }
    }

    /// The Viewer's stakes, from their Matchups and open Predictions (empty until they load).
    pub fn stakes(&self) -> StakeIndex {
        let preds = self.preds.ready().map(|(p, _)| p.predictions.as_slice()).unwrap_or_default();
        let leagues = self.fantasy.ready().map(|f| f.leagues.as_slice()).unwrap_or_default();
        StakeIndex::new(leagues, preds)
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

    /// Where swiping and ⌘[ ⌘] stop: the tabs in the server's order, All standing for the
    /// League row's choice.
    pub fn scope_stops(&self) -> Vec<String> {
        let Some(sc) = &self.scopes else { return vec![] };
        let league = self.view.last_league.clone().filter(|l| l == "all" || sc.leagues.iter().any(|x| &x.scope == l));
        sc.tabs.iter().map(|t| if t.scope == "all" { league.clone().unwrap_or_else(|| "all".into()) } else { t.scope.clone() }).collect()
    }

    /// Step to the next (+1) or previous (-1) Scope. Not while a Game is open: that's a
    /// drill-in, not a view. Whether it moved.
    pub fn step_scope(&mut self, by: i32) -> bool {
        if self.tab != Tab::Timeline || self.selected.is_some() {
            return false;
        }
        let stops = self.scope_stops();
        let on_all_tab = self.scope == "all" || self.scope.starts_with("league:");
        let Some(at) = stops.iter().position(|s| *s == self.scope || (on_all_tab && (s == "all" || s.starts_with("league:")))) else {
            return false;
        };
        let Some(next) = at.checked_add_signed(by as isize).and_then(|i| stops.get(i)).cloned() else { return false };
        self.select_scope(&next);
        true
    }

    /// The Timeline's keys, from `COMMANDS` (on the Timeline, with nothing else taking them).
    pub(super) fn timeline_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.tab != Tab::Timeline {
            return false;
        }
        self.view.by_key = true;
        let done =
            COMMANDS.iter().filter(|c| c.keys.iter().any(|k| Chord::parse(k).is_ok_and(|ch| ch.matches(ev)))).any(|c| (c.run)(self, tx));
        self.view.by_key = false;
        done
    }

    /// Whether focus moved by a command shows its ring: from a key, or while the keyboard drives.
    fn ring(&self, tx: &Tx) -> bool {
        self.view.by_key || tx.focus_visible()
    }

    /// The Plays on screen, in order: the Scope's items, through the narrowing (a Game, a
    /// Prediction, a Matchup), Highlights and "Affects me".
    pub fn shown(&self) -> Vec<&TimelineItem> {
        let cover = self.cover();
        let stakes = self.view.mine.then(|| self.stakes());
        self.tl
            .ordered()
            .into_iter()
            .filter(|it| self.selected.as_ref().is_none_or(|g| g == &it.game_id))
            .filter(|it| cover.as_ref().is_none_or(|c| c.covers(it)))
            .filter(|it| !self.view.highlights || timeline::is_highlight(it))
            .filter(|it| stakes.as_ref().is_none_or(|ix| crate::stakes::affects_viewer(it, ix)))
            .collect()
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
            self.view.narrow = None;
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

    /// The Game in the pane gets its own socket (today's; a past day's Games are over).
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
                        self.follows = backend::live_follows(&query, &page);
                        self.tl = Timeline::new(&day);
                        self.tl.next_before = page.next_before;
                        self.tl.with_items(page.items);
                        self.tl.with_games(games);
                        self.setup = page.setup;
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
                if self.detail.as_ref().is_none_or(|d| d.id != id) {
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

/// One of the Timeline's commands: what its keys and buttons run. The app's keymap binds these
/// ids (the menu bar, the ⌘/ help, keycap hints); `keys` are suggestions in `rune::Chord`
/// syntax, the first the one to show.
pub struct Command {
    pub id: &'static str,
    pub name: &'static str,
    pub keys: &'static [&'static str],
    pub run: fn(&mut State, &mut Tx) -> bool,
}

/// Run the command `id` (a button's press). Whether it did anything.
pub fn run(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    COMMANDS.iter().find(|c| c.id == id).is_some_and(|c| (c.run)(s, tx))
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
        id: "timeline.highlights",
        name: "Highlights",
        keys: &["h"],
        run: |s, _| {
            s.toggle_highlights();
            true
        },
    },
    Command {
        id: "timeline.affects-me",
        name: "Only Plays That Affect Me",
        keys: &["m"],
        run: |s, _| {
            s.view.mine = !s.view.mine && s.stakes().any();
            true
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
