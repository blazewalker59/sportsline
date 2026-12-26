//! What the Viewer does: Follows, Reactions, the Read Marker, League order (scope `account`);
//! cash out and Agents' trades (`trade`); roster moves (`roster`). Each starts an action with a
//! fresh Idempotency-Key (api/actions.rs); its answer comes back through `apply_action`. An
//! answer that never came (`ActionError::Uncertain`) is never taken as a failure: the state is
//! read again.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use chrono::Utc;
use rune::Tx;

use super::{Load, State, Tab};
use crate::api::actions::{
    ActionError, Counts, FantasyMove, FantasyPlayers, LeagueSettings, MoveDraft, PlayersQuery, Scope, TradeProposal, Trading, new_key,
};
use crate::api::{League, MeFollow, ViewerFollow};
use crate::backend::{Act, Request, Response};
use crate::cashout::{self, CashOutFlow, Effect};
use crate::log;

/// How long the Read Marker waits after the last item scrolls into view before it's saved.
pub const READ_DEBOUNCE: Duration = Duration::from_secs(3);
/// How long to hold the confirm key (the web's HoldKey).
pub const HOLD: Duration = Duration::from_millis(900);

/// A message about an action, over the screen until dismissed; with the Agents page when a
/// scope is missing.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub scope: Option<Scope>,
}

impl Notice {
    pub fn from_error(e: &ActionError) -> Notice {
        Notice { text: e.user_message(), scope: if let ActionError::MissingScope { scope, .. } = e { Some(*scope) } else { None } }
    }
}

/// The Viewer's own account, as `/viewer` says and their actions change it.
#[derive(Default)]
pub struct Account {
    pub follows: Vec<MeFollow>,
    pub leagues: Option<LeagueSettings>,
    /// The Read Marker the Timeline opened with (its "new since" divider stays put).
    pub read_at: Option<String>,
    /// The newest item seen since, and when to save it.
    pub seen: Option<String>,
    pub save_read_at: Option<Instant>,
    /// This Mac's Reactions this session, by item (the API doesn't serve tallies yet).
    pub reactions: HashMap<String, Option<String>>,
    /// Follows still to send, one at a time: each answer is the whole list, and two at once can come back
    /// in the other order.
    follow_queue: VecDeque<(&'static str, String, bool)>,
    follow_busy: bool,
    /// One failed: the list is read again once the rest are in.
    follow_reread: bool,
    /// Changes made to any of this, and how many there were when it was last read: an answer from
    /// before the latest one would put it back.
    edits: u32,
    edits_read: u32,
    /// The Leagues as arranged on the phone, on their way; and whether they've changed since.
    pub(crate) arranging: Option<bool>,
    /// A League settings draft, while the settings view is open.
    pub draft: Option<LeagueSettings>,
}

/// The cash-out sheet over a Prediction.
pub struct CashSheet {
    pub flow: CashOutFlow,
    /// Holding the confirm key since.
    pub hold: Option<Instant>,
    pub last_poll: Option<Instant>,
    /// What the count picker says: all, half, or a typed number (`State::more.cash_count`).
    pub count: super::extras::CountMode,
}

/// A roster move waiting for confirmation, or sent.
pub struct MoveSheet {
    pub league_id: String,
    /// Made when the sheet opens: a second send of the same move sends nothing.
    pub move_id: String,
    pub draft: MoveDraft,
    pub state: MoveState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MoveState {
    Confirm,
    Sending,
    Done(FantasyMove),
    Failed(String),
    /// No answer: the moves list is read again.
    Checking,
}

/// The Available players browser for a league.
pub struct Players {
    pub league_id: String,
    pub query: PlayersQuery,
    pub load: Load<FantasyPlayers>,
    /// Whom to drop with the next add.
    pub drop: Option<crate::api::actions::MovePlayer>,
}

/// Agents' trades: the one waiting on a confirm, and the outcome of the last decision.
#[derive(Default)]
pub struct TradeDesk {
    pub confirm: Option<String>,
    pub busy: Option<String>,
    pub outcome: Option<(String, String)>,
}

pub fn follow_target(f: &ViewerFollow) -> (&'static str, String) {
    match f {
        ViewerFollow::League { league } => ("league", league.slug().to_string()),
        ViewerFollow::Team { team_id } => ("team", team_id.clone()),
        ViewerFollow::Player { player_id } => ("player", player_id.clone()),
    }
}

impl State {
    pub(super) fn act(&mut self, a: Act) {
        for r in self.backend.request(Request::Act(a)) {
            self.apply(r);
        }
    }

    // ------------------------------------------------------------ Account

    /// Read who's followed, the Leagues and the price display as the server has them.
    pub fn reread_viewer(&mut self) {
        self.account.edits_read = self.account.edits;
        self.act(Act::Viewer);
    }

    /// The Viewer changed one of those.
    pub(crate) fn edited(&mut self) {
        self.account.edits = self.account.edits.wrapping_add(1);
    }

    pub fn is_following(&self, kind: &str, target: &str) -> bool {
        self.account.follows.iter().any(|f| {
            let (k, t) = follow_target(&f.follow);
            k == kind && t == target
        })
    }

    /// Follow or unfollow; the screen changes at once and settles with the answer.
    pub fn toggle_follow(&mut self, kind: &'static str, target: String, label: String, league: League) {
        let following = !self.is_following(kind, &target);
        // Optimistic: show it now; the answer replaces the list.
        let entry = following.then(|| {
            let follow = match kind {
                "league" => serde_json::json!({ "kind": "league", "league": target }),
                "team" => serde_json::json!({ "kind": "team", "teamId": target }),
                _ => serde_json::json!({ "kind": "player", "playerId": target }),
            };
            let entry = serde_json::json!({ "follow": follow, "label": label, "detail": null, "league": league, "logoUrl": null });
            serde_json::from_value(entry).ok()
        });
        self.set_follow(kind, target, entry.flatten());
    }

    /// The same, for one whose entry is at hand.
    pub fn toggle_entry(&mut self, f: &MeFollow) {
        let (kind, target) = follow_target(&f.follow);
        let entry = (!self.is_following(kind, &target)).then(|| f.clone());
        self.set_follow(kind, target, entry);
    }

    fn set_follow(&mut self, kind: &'static str, target: String, entry: Option<MeFollow>) {
        self.edited();
        let following = entry.is_some();
        match entry {
            Some(f) => self.account.follows.push(f),
            None => self.account.follows.retain(|f| follow_target(&f.follow) != (kind, target.clone())),
        }
        let q = &mut self.account.follow_queue;
        // Turned back before it was sent: there's nothing to send.
        if let Some(i) = q.iter().position(|(k, t, _)| *k == kind && *t == target) {
            q.remove(i);
        } else {
            q.push_back((kind, target, following));
        }
        self.send_follow();
    }

    /// Follows are still on their way.
    pub fn follows_unsaved(&self) -> bool {
        self.account.follow_busy || !self.account.follow_queue.is_empty()
    }

    fn send_follow(&mut self) {
        if self.account.follow_busy {
            return;
        }
        let Some((kind, target, following)) = self.account.follow_queue.pop_front() else { return };
        self.account.follow_busy = true;
        self.act(Act::Follow { key: new_key(), kind, target, following });
    }

    /// Arrange the Leagues: shown at once, saved behind it, one save at a time.
    pub fn arrange_leagues(&mut self, to: LeagueSettings) {
        if self.account.leagues.as_ref().is_some_and(|l| l.order == to.order && l.hidden == to.hidden) {
            return;
        }
        self.edited();
        self.account.leagues = Some(to.clone());
        if self.account.arranging.is_some() {
            self.account.arranging = Some(true);
            return;
        }
        self.account.arranging = Some(false);
        self.act(Act::LeagueOrder { key: new_key(), order: to.order, hidden: to.hidden });
    }

    /// The Leagues' save is answered. The next one goes if they've changed since.
    fn arranged(&mut self, r: Result<LeagueSettings, ActionError>) {
        let more = self.account.arranging.take() == Some(true);
        match r {
            Ok(_) if more => {
                if let Some(to) = self.account.leagues.take() {
                    self.arrange_leagues(to);
                }
            }
            Ok(saved) => {
                // All leaves a hidden League out: what's on screen is read again.
                let hidden = saved.hidden.iter().any(|l| self.scope == format!("league:{}", l.slug()));
                self.view.last_league =
                    self.view.last_league.take().filter(|s| !saved.hidden.iter().any(|l| *s == format!("league:{}", l.slug())));
                self.account.leagues = Some(saved);
                for r in self.backend.request(Request::Scopes) {
                    self.apply(r);
                }
                if hidden {
                    self.select_scope("all");
                } else if self.scope == "all" {
                    self.refresh_timeline();
                }
            }
            Err(e) => {
                self.fail(&e);
                self.reread_viewer();
            }
        }
    }

    /// React to a Play (the same emoji again clears it).
    pub fn react(&mut self, item_id: String, emoji: &str) {
        let mine = self.account.reactions.get(&item_id).cloned().flatten();
        let next = if mine.as_deref() == Some(emoji) { None } else { Some(emoji.to_string()) };
        self.account.reactions.insert(item_id.clone(), next.clone());
        self.act(Act::React { key: new_key(), item_id, emoji: next });
    }

    /// An item scrolled into view: the Read Marker moves up to it, saved a moment later.
    pub fn saw(&mut self, occurred_at: &str, tx: Option<&mut Tx>) {
        if !self.can_act() {
            return;
        }
        let newer = |than: &Option<String>| than.as_deref().is_none_or(|t| occurred_at > t);
        if newer(&self.account.seen) && newer(&self.account.read_at) {
            self.account.seen = Some(occurred_at.to_string());
            self.account.save_read_at = Some(Instant::now() + READ_DEBOUNCE);
            if let Some(tx) = tx {
                tx.wake_after(READ_DEBOUNCE);
            }
        }
    }

    /// Save the Read Marker if it's due. Whether it was.
    pub fn flush_read_marker(&mut self, now: Instant) -> bool {
        let (Some(due), Some(seen)) = (self.account.save_read_at, self.account.seen.clone()) else { return false };
        if now < due {
            return false;
        }
        self.account.save_read_at = None;
        self.act(Act::ReadMarker { key: new_key(), read_at: seen });
        true
    }

    pub fn open_settings(&mut self) {
        let row = self.scopes.as_ref().map(|s| s.leagues.iter().map(|l| l.league).collect()).unwrap_or_default();
        self.account.draft = self.account.leagues.clone().or_else(|| Some(LeagueSettings { order: row, hidden: vec![] }));
        self.tab = Tab::Settings;
    }

    pub fn move_league(&mut self, league: League, up: bool) {
        if let Some(d) = &mut self.account.draft
            && let Some(i) = d.order.iter().position(|l| *l == league)
        {
            let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < d.order.len()) };
            if let Some(j) = j {
                d.order.swap(i, j);
            }
        }
    }

    pub fn toggle_hidden(&mut self, league: League) {
        if let Some(d) = &mut self.account.draft {
            if d.hidden.contains(&league) {
                d.hidden.retain(|l| *l != league);
            } else {
                d.hidden.push(league);
            }
        }
    }

    pub fn save_settings(&mut self) {
        if let Some(d) = self.account.draft.clone() {
            self.act(Act::LeagueOrder { key: new_key(), order: d.order, hidden: d.hidden });
        }
    }

    fn can_act(&self) -> bool {
        matches!(self.auth, super::Auth::SignedIn { .. } | super::Auth::Demo)
    }

    // ------------------------------------------------------------ Cash out

    pub fn open_cash_out(&mut self, prediction_id: &str, combo: bool) {
        let (flow, effects) = CashOutFlow::start(prediction_id, combo);
        self.cash = Some(CashSheet { flow, hold: None, last_poll: None, count: Default::default() });
        self.more.cash_count = rune::TextEdit::new("");
        self.run_cash(effects);
    }

    pub fn close_cash_out(&mut self) {
        if let Some(mut sheet) = self.cash.take() {
            let effects = sheet.flow.close();
            self.run_cash(effects);
        }
    }

    /// A new price for the same count (a moved price, an expired quote).
    pub fn requote(&mut self) {
        let Some(sheet) = &mut self.cash else { return };
        let count = sheet.flow.count;
        let effects = sheet.flow.requote(count);
        self.run_cash(effects);
    }

    /// The confirm key went down (`true`) or up (`false`).
    pub fn hold_cash_out(&mut self, down: bool, tx: &mut Tx) {
        let blocked = self.sell_blocked().is_some();
        let Some(sheet) = &mut self.cash else { return };
        if down && !blocked && sheet.flow.offer().is_some() {
            sheet.hold = Some(Instant::now());
            tx.wake_after(Duration::from_millis(30));
        } else {
            sheet.hold = None;
        }
    }

    /// Held long enough: sell.
    pub fn confirm_cash_out(&mut self) {
        let blocked = self.sell_blocked().is_some();
        let Some(sheet) = &mut self.cash else { return };
        sheet.hold = None;
        if blocked {
            return;
        }
        let effects = sheet.flow.confirm(Utc::now());
        self.run_cash(effects);
    }

    pub fn run_cash(&mut self, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::Refresh => self.load_predictions(),
                other => self.act(Act::CashOut(other)),
            }
        }
    }

    /// The sheet's clock: holds, countdowns, polls. Whether it changed what's shown.
    pub fn tick_cash_out(&mut self, now: Instant, tx: &mut Tx) -> bool {
        let blocked = self.sell_blocked().is_some();
        let Some(sheet) = &mut self.cash else { return false };
        let was = std::mem::discriminant(&sheet.flow.phase);
        let mut effects = sheet.flow.tick(Utc::now());
        // A price that ran out asks for nothing, and still has to come off the screen.
        let mut changed = !effects.is_empty() || std::mem::discriminant(&sheet.flow.phase) != was;
        if let Some(t) = sheet.hold {
            changed = true;
            if blocked {
                sheet.hold = None;
            } else if now.duration_since(t) >= HOLD {
                sheet.hold = None;
                effects.extend(sheet.flow.confirm(Utc::now()));
            } else {
                tx.wake_after(Duration::from_millis(30));
            }
        }
        if let Some(id) = sheet.flow.wants_poll()
            && sheet.last_poll.is_none_or(|t| now.duration_since(t).as_secs_f64() >= cashout::POLL_SECS)
        {
            sheet.last_poll = Some(now);
            effects.push(Effect::Poll { cash_out_id: id });
        }
        // The countdown (or the wait for makers) redraws every second.
        if sheet.flow.seconds_left(Utc::now()).is_some() || sheet.flow.wants_poll().is_some() {
            tx.wake_after(Duration::from_millis(500));
            changed = true;
        }
        self.run_cash(effects);
        changed
    }

    // ------------------------------------------------------------ Trades

    pub fn load_trades(&mut self) {
        self.trades = Load::Loading;
        self.act(Act::Trades);
    }

    pub fn decide_trade(&mut self, id: String, approve: bool) {
        self.desk.confirm = None;
        self.desk.busy = Some(id.clone());
        self.act(Act::Decide { key: new_key(), id, approve });
    }

    // ------------------------------------------------------------ Roster

    pub fn load_moves(&mut self, league_id: &str) {
        self.moves.insert(league_id.to_string(), Load::Loading);
        self.act(Act::Moves(league_id.to_string()));
    }

    pub fn open_move(&mut self, league_id: String, draft: MoveDraft) {
        // A Claim starts at the budget's minimum (or 0), so a bare Confirm sends a valid bid.
        let mut draft = draft;
        if let MoveDraft::Claim { bid, .. } = &mut draft
            && bid.is_none()
        {
            let min =
                self.moves.get(&league_id).and_then(|m| m.ready()).and_then(|m| m.budget.as_ref()).map(|b| b.minimum as i64).unwrap_or(0);
            *bid = Some(min);
        }
        self.move_sheet = Some(MoveSheet { league_id, move_id: new_key(), draft, state: MoveState::Confirm });
    }

    pub fn send_move(&mut self) {
        let Some(sheet) = &mut self.move_sheet else { return };
        if !matches!(sheet.state, MoveState::Confirm | MoveState::Failed(_)) {
            return;
        }
        sheet.state = MoveState::Sending;
        let lands = self.moves.get(&sheet.league_id).and_then(|m| m.ready()).and_then(|m| m.lands_on.as_ref()).map(|l| l.period);
        let a = Act::Move {
            key: new_key(),
            league_id: sheet.league_id.clone(),
            move_id: sheet.move_id.clone(),
            draft: sheet.draft.clone(),
            lands,
        };
        self.act(a);
    }

    pub fn browse_players(&mut self, league_id: &str) {
        let query = self.players.as_ref().filter(|p| p.league_id == league_id).map(|p| p.query.clone()).unwrap_or_default();
        self.players = Some(Players { league_id: league_id.to_string(), query: query.clone(), load: Load::Loading, drop: None });
        self.act(Act::Players { league_id: league_id.to_string(), query });
    }

    /// Change the players query (search, position, span, sort, page) and read again.
    pub fn query_players(&mut self, f: impl FnOnce(&mut PlayersQuery)) {
        let Some(p) = &mut self.players else { return };
        f(&mut p.query);
        p.load = Load::Loading;
        let (league_id, query) = (p.league_id.clone(), p.query.clone());
        self.act(Act::Players { league_id, query });
    }

    // ------------------------------------------------------------ Answers

    /// Action answers into state. Whether the screen changed.
    pub(super) fn apply_action(&mut self, r: Response) -> bool {
        match r {
            Response::Followed(r) => {
                self.account.follow_busy = false;
                let list = match r {
                    Ok(list) => Some(list),
                    Err(e) => {
                        self.fail(&e);
                        // Lost or refused: read the Follows as they are.
                        self.account.follow_reread = true;
                        if matches!(e, ActionError::MissingScope { .. }) {
                            self.account.follow_queue.clear();
                        }
                        None
                    }
                };
                if !self.account.follow_queue.is_empty() {
                    self.send_follow();
                } else if std::mem::take(&mut self.account.follow_reread) {
                    self.reread_viewer();
                } else if let Some(list) = list {
                    self.account.follows = list;
                    // What Following covers has changed under it.
                    #[cfg(feature = "phone")]
                    if self.scope == "following" {
                        self.refresh_timeline();
                    }
                }
            }
            Response::Viewer(Ok(_)) if self.account.edits != self.account.edits_read => self.reread_viewer(),
            Response::Viewer(Ok(me)) => {
                self.more.price_display = me.price_display;
                // Not over what's still being saved.
                if !self.follows_unsaved() {
                    self.account.follows = me.follows;
                }
                if self.account.arranging.is_none() {
                    self.account.leagues = Some(LeagueSettings { order: me.leagues.order, hidden: me.leagues.hidden });
                }
            }
            Response::Viewer(Err(e)) => log::warn("account", e.to_string()),
            Response::Reacted { item_id, emoji, result } => match result {
                Ok(()) => {}
                Err(ActionError::Uncertain(_)) => {} // shown as chosen; settled when tallies are served
                Err(e) => {
                    if self.account.reactions.get(&item_id) == Some(&emoji) {
                        self.account.reactions.remove(&item_id);
                    }
                    self.fail(&e);
                }
            },
            Response::ReadMarked { read_at, result } => match result {
                Ok(()) => {}
                Err(ActionError::MissingScope { .. } | ActionError::Unauthorized) => {}
                Err(e) => {
                    log::info("read-marker", format!("not saved ({e:?}); next scroll tries again"));
                    if self.account.seen.as_deref() == Some(read_at.as_str()) {
                        self.account.save_read_at = Some(Instant::now() + READ_DEBOUNCE);
                    }
                    return false;
                }
            },
            Response::LeagueOrdered(r) if self.account.arranging.is_some() => self.arranged(r),
            Response::LeagueOrdered(Ok(settings)) => {
                self.account.draft = Some(settings.clone());
                self.account.leagues = Some(settings.clone());
                // The League row comes from the server: read the tabs again.
                for r in self.backend.request(Request::Scopes) {
                    self.apply(r);
                }
                self.notice = Some(Notice { text: "Saved. All shows the Leagues you left on, in this order.".into(), scope: None });
            }
            Response::LeagueOrdered(Err(e)) => self.fail(&e),
            Response::Quoted(key, r) => {
                // A price asked for from a sheet since closed, or for another count, isn't this one's.
                if let Some(sheet) = self.cash.as_mut().filter(|c| c.flow.asked_with(&key)) {
                    let effects = sheet.flow.quoted(r, Utc::now());
                    self.run_cash(effects);
                }
            }
            Response::CashOutStatus(r) => {
                let its = |c: &CashSheet| r.as_ref().map_or(true, |a| c.flow.wants_poll().as_deref() == Some(&a.id));
                if let Some(sheet) = self.cash.as_mut().filter(|c| its(c)) {
                    let effects = sheet.flow.status(r);
                    self.run_cash(effects);
                }
            }
            Response::Sold(r) => {
                if let Some(sheet) = &mut self.cash {
                    let effects = sheet.flow.sold(r);
                    self.run_cash(effects);
                }
            }
            Response::CashOutClosed => return false,
            Response::Trades(r) => {
                self.trades = match r {
                    Ok(t) => Load::Ready(t),
                    Err(e) if e.is_missing_scope() => Load::Locked(Scope::Trade),
                    Err(e) => Load::Failed(e.user_message()),
                }
            }
            Response::Decided { id, result } => {
                self.desk.busy = None;
                match result {
                    Ok(Some(t)) => {
                        self.desk.outcome = Some((id, trade_outcome(&t)));
                        self.load_trades();
                    }
                    Ok(None) => {
                        self.desk.outcome = Some((id, "It was no longer waiting.".into()));
                        self.load_trades();
                    }
                    Err(e @ ActionError::Uncertain(_)) => {
                        self.desk.outcome = Some((id, e.user_message()));
                        self.load_trades();
                    }
                    Err(e) => {
                        self.desk.outcome = Some((id, e.user_message()));
                        if let ActionError::MissingScope { .. } = e {
                            self.trades = Load::Locked(Scope::Trade);
                        }
                    }
                }
            }
            Response::Moves { league_id, result } => {
                let load = match result {
                    Ok(m) => Load::Ready(m),
                    Err(e) if e.is_missing_scope() => Load::Locked(Scope::Roster),
                    Err(e) => Load::Failed(e.user_message()),
                };
                // A move whose answer was lost settles from the list.
                if let (Load::Ready(m), Some(sheet)) = (&load, &mut self.move_sheet)
                    && sheet.league_id == league_id
                    && sheet.state == MoveState::Checking
                {
                    sheet.state = match m.moves.iter().find(|mv| mv.id == sheet.move_id) {
                        Some(mv) => MoveState::Done(mv.clone()),
                        None => MoveState::Failed("It didn’t go through. Nothing changed.".into()),
                    };
                }
                self.moves.insert(league_id, load);
            }
            Response::Players { league_id, query, result } => {
                if let Some(p) = &mut self.players
                    && p.league_id == league_id
                    && p.query == query
                {
                    p.load = Load::from(result);
                } else {
                    return false;
                }
            }
            Response::MoveMade { league_id, move_id, result } => {
                let Some(sheet) = self.move_sheet.as_mut().filter(|s| s.move_id == move_id) else { return false };
                match result {
                    Ok(mv) => {
                        sheet.state = MoveState::Done(mv);
                        self.load_moves(&league_id);
                        if self.players.as_ref().is_some_and(|p| p.league_id == league_id) {
                            self.query_players(|_| {});
                        }
                    }
                    Err(ActionError::Uncertain(_)) => {
                        sheet.state = MoveState::Checking;
                        self.load_moves(&league_id);
                    }
                    // Nothing was sent: the new day shows, to be confirmed again.
                    Err(ActionError::Landing { lands_on, .. }) => {
                        sheet.state = MoveState::Confirm;
                        if let Some(Load::Ready(m)) = self.moves.get_mut(&league_id) {
                            m.lands_on = Some(lands_on);
                        }
                    }
                    Err(ActionError::MissingScope { .. }) => {
                        sheet.state =
                            MoveState::Failed(ActionError::MissingScope { scope: Scope::Roster, message: String::new() }.user_message());
                        self.moves.insert(league_id, Load::Locked(Scope::Roster));
                    }
                    Err(e) => sheet.state = MoveState::Failed(e.user_message()),
                }
            }
            Response::More(a) => return self.apply_more(a),
            #[cfg(feature = "phone")]
            Response::Phone(a) => return self.apply_phone(a),
            _ => return false,
        }
        true
    }

    pub(crate) fn fail(&mut self, e: &ActionError) {
        log::info("action", format!("{e:?}"));
        if let ActionError::Unauthorized = e {
            self.signed_out(Some(e.user_message()));
            return;
        }
        self.notice = Some(Notice::from_error(e));
    }
}

/// A decided trade's outcome, as the web's history says it.
pub fn trade_outcome(t: &TradeProposal) -> String {
    let status = match t.status.as_str() {
        "pending" => "Waiting for you",
        "rejected" => "Rejected",
        "cancelled" => "Withdrawn by the agent",
        "expired" => "Expired",
        "placing" => "Placing…",
        "unknown" => "Checking with Kalshi…",
        "filled" => "Filled",
        "partial" => "Partly filled",
        "unfilled" => "Not filled at that price",
        "failed" => "Failed",
        other => other,
    };
    match &t.error {
        Some(e) if t.status == "failed" => format!("{status}: {e}"),
        _ => format!("{}: {status}", t.describe()),
    }
}

impl State {
    /// How a league counts its days or weeks, for saying when a move lands.
    pub fn counts(&self, league_id: &str) -> Counts {
        let listed = self.fantasy.ready().into_iter().flat_map(|f| &f.leagues).find(|l| l.id == league_id);
        let open = self.league.as_ref().filter(|(id, _)| id == league_id).and_then(|(_, l)| l.ready()).map(|p| &p.league);
        let both = [listed, open];
        let known = both.iter().flatten();
        Counts { weeks: known.clone().any(|l| l.sport == "football"), now: known.filter_map(|l| l.matchup.as_ref()?.scoring_period).max() }
    }
}

/// What a sent move did, in words.
pub fn move_outcome(m: &FantasyMove, by: Counts) -> String {
    let who = |p: &Option<crate::api::actions::MovePlayer>| p.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let what = match m.kind.as_str() {
        "drop" => format!("Dropped {}", who(&m.drop)),
        "claim" => format!("Claimed {}", who(&m.add)),
        _ if m.drop.is_some() => format!("Added {}, dropped {}", who(&m.add), who(&m.drop)),
        _ => format!("Added {}", who(&m.add)),
    };
    match m.status.as_str() {
        "done" => {
            let when = m.lands_on.as_ref().and_then(|l| l.later(by)).map(|t| format!(" {t}.")).unwrap_or_default();
            format!("{what}.{when}")
        }
        "pending" => format!("{what}: waiting on waivers."),
        "refused" => format!("ESPN said no{}.", m.reason.as_deref().map(|r| format!(": {r}")).unwrap_or_default()),
        "lost" => "It didn’t go through. Nothing changed.".into(),
        _ => "Sent; ESPN hasn’t answered. It settles at the league’s next sync.".into(),
    }
}

/// The proposals waiting on the Viewer.
pub fn pending(t: &Trading) -> Vec<&TradeProposal> {
    t.trades.iter().filter(|t| t.status == "pending").collect()
}
