//! Fantasy extras (WS5) and local Alerts: what the Viewer can do with a league's race, days,
//! other Matchups, Activity, What-if and History, Who Has?, a claim's FAAB bid and their Alert
//! levels, and the one place their answers are folded in (`State::apply_extra`). Kept apart
//! from `app/mod.rs`, which only calls in here at a few marked points.

use std::collections::HashMap;

use super::{Load, State, Tab};
use crate::api::actions::{ActionError, MoveDraft, MovePlayer, new_key};
use crate::api::fantasy_extras::{
    ExtraAct, ExtraRequest, ExtraResponse, LeagueActivity, LeagueHistory, LeagueWhatIf, MatchupDay, MatchupView, RacePoint, WhoHasAnswer,
    WhoHasResponse,
};
use crate::api::{TimelineEvent, ViewerFollow};
use crate::backend::{Act, Request};
use crate::notify::{self, Notify, NotifyContext, OpenTarget, Permission, PredictionRef, Route, Side, Starter};
use crate::ui::ahead::Ahead;

/// Everything the extras keep, one `State` field.
#[derive(Default)]
pub struct Extras {
    pub leagues: HashMap<String, LeagueExtras>,
    pub who_has: WhoHas,
    pub notify: Notify,
    /// The Lineup Player keyboard focus is on (⌫ drops them): league and Player.
    pub focused: Option<(String, MovePlayer)>,
}

/// A league page's sections, as the web's tabs (Standings and Scoring leaders sit in Overview).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LeagueTab {
    #[default]
    Overview,
    Activity,
    WhatIf,
    History,
}

impl LeagueTab {
    pub const ALL: [LeagueTab; 4] = [LeagueTab::Overview, LeagueTab::Activity, LeagueTab::WhatIf, LeagueTab::History];

    pub fn label(self) -> &'static str {
        match self {
            LeagueTab::Overview => "OVERVIEW",
            LeagueTab::Activity => "ACTIVITY",
            LeagueTab::WhatIf => "WHAT-IF",
            LeagueTab::History => "HISTORY",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            LeagueTab::Overview => "overview",
            LeagueTab::Activity => "activity",
            LeagueTab::WhatIf => "what-if",
            LeagueTab::History => "history",
        }
    }
}

/// A table's sort: a column (by index) and its direction. None keeps the server's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub col: usize,
    pub desc: bool,
}

impl Sort {
    /// Return on a column header: sort by it (its natural direction), again flips.
    pub fn toggle(cur: Option<Sort>, col: usize, desc_first: bool) -> Option<Sort> {
        match cur {
            Some(s) if s.col == col => Some(Sort { col, desc: !s.desc }),
            _ => Some(Sort { col, desc: desc_first }),
        }
    }
}

/// One league's extras, read when the Viewer looks.
pub struct LeagueExtras {
    pub tab: LeagueTab,
    pub activity: Load<LeagueActivity>,
    pub what_if: Load<Option<LeagueWhatIf>>,
    pub history: Load<Option<LeagueHistory>>,
    /// The race (points leagues). Kept while a fresh read is on its way.
    pub race: Load<Vec<RacePoint>>,
    /// A category Matchup's day in view (None: today, the Matchup's current scoring period).
    pub day: Option<i64>,
    /// A category Matchup's whole matchup so far (the web's Summary) in place of a day.
    pub summary: bool,
    /// The day picker's choices are open (every day, and the Summary).
    pub days_open: bool,
    /// The categories show the day in view rather than the whole Matchup's totals.
    pub day_view: bool,
    /// The box score shows the opponent's Lineup (else the Viewer's side).
    pub box_opponent: bool,
    /// The Lineup cell whose breakdown is open ("starters-m3", "bench-t0").
    pub open_cell: Option<String>,
    /// Days read, by Matchup (None: the Viewer's; else another's left team) and day.
    pub days: HashMap<(Option<i64>, i64), Load<Option<MatchupDay>>>,
    /// Every day's Games, those to come too (the phone's).
    pub ahead: Load<Ahead>,
    /// Another Matchup open in the pane: its left team, and its read.
    pub other: Option<(i64, Load<MatchupView>)>,
    /// The league's other Matchups as last read, by left team, and when: the phone's, which swipes between them.
    #[cfg(feature = "phone")]
    pub beside: HashMap<i64, (Load<MatchupView>, std::time::Instant)>,
    pub what_if_sort: Option<Sort>,
    pub managers_sort: Option<Sort>,
}

impl Default for LeagueExtras {
    fn default() -> Self {
        LeagueExtras {
            tab: LeagueTab::Overview,
            activity: Load::Idle,
            what_if: Load::Idle,
            history: Load::Idle,
            race: Load::Idle,
            day: None,
            summary: false,
            days_open: false,
            day_view: false,
            box_opponent: false,
            open_cell: None,
            days: HashMap::new(),
            ahead: Load::Idle,
            other: None,
            #[cfg(feature = "phone")]
            beside: HashMap::new(),
            what_if_sort: None,
            managers_sort: None,
        }
    }
}

impl LeagueExtras {
    /// The Matchup in view's left team, when it isn't the Viewer's own.
    pub fn other_team(&self) -> Option<i64> {
        self.other.as_ref().map(|(t, _)| *t)
    }

    pub fn day_load(&self, day: i64) -> Option<&Load<Option<MatchupDay>>> {
        self.days.get(&(self.other_team(), day))
    }

    /// Back to a Matchup's opening view: today, its totals, the Viewer's side, nothing open.
    pub fn reset_view(&mut self) {
        self.day = None;
        self.summary = false;
        self.days_open = false;
        self.day_view = false;
        self.box_opponent = false;
        self.open_cell = None;
    }
}

/// Who Has? (CONTEXT.md): offered once each time the app opens; answered or closed, it's gone.
pub struct WhoHas {
    pub load: Load<WhoHasResponse>,
    pub state: WhoHasState,
    /// The last answer sent and its Idempotency-Key (a retry of the same answer reuses it).
    sent: Option<(Option<i64>, String)>,
}

impl Default for WhoHas {
    fn default() -> Self {
        WhoHas { load: Load::Idle, state: WhoHasState::Hidden, sent: None }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum WhoHasState {
    #[default]
    Hidden,
    /// The sheet is up, waiting for a pick (with what went wrong last time, if anything).
    Asking { error: Option<String> },
    /// A pick is on its way.
    Sending { pick: i64 },
    /// Who had them, and the record.
    Answered { pick: i64, answer: WhoHasAnswer },
    /// Answered, passed or closed: never offered again this run.
    Closed,
}

impl WhoHas {
    pub fn showing(&self) -> bool {
        matches!(self.state, WhoHasState::Asking { .. } | WhoHasState::Sending { .. } | WhoHasState::Answered { .. })
    }

    fn key_for(&mut self, pick: Option<i64>) -> String {
        match &self.sent {
            Some((p, k)) if *p == pick => k.clone(),
            _ => {
                let k = new_key();
                self.sent = Some((pick, k.clone()));
                k
            }
        }
    }
}

/// Is this a points Matchup (the race, What-if)?
pub fn points_league(scoring_type: &str) -> bool {
    scoring_type.contains("POINTS")
}

impl State {
    fn extra(&mut self, r: ExtraRequest) {
        for resp in self.backend.request(Request::Extra(r)) {
            self.apply(resp);
        }
    }

    fn extra_act(&mut self, a: ExtraAct) {
        self.act(Act::Extra(a));
    }

    pub fn league_extras(&mut self, id: &str) -> &mut LeagueExtras {
        self.fx.leagues.entry(id.to_string()).or_default()
    }

    // ------------------------------------------------------------ Answers

    /// Fold one extras answer into state. Whether anything on screen changed.
    pub(super) fn apply_extra(&mut self, r: ExtraResponse) -> bool {
        match r {
            ExtraResponse::Race(id, r) => {
                let e = self.league_extras(&id);
                // A failed refresh keeps the race already drawn.
                if r.is_ok() || !matches!(e.race, Load::Ready(_)) {
                    e.race = Load::from(r);
                }
            }
            ExtraResponse::Day { league_id, team_id, scoring_period, result } => {
                self.league_extras(&league_id).days.insert((team_id, scoring_period), Load::from(result));
            }
            ExtraResponse::Schedule(id, r) => {
                let sport = crate::ui::fantasy_extras::find_league(self, &id).map(|l| l.sport.clone()).unwrap_or_default();
                let e = self.league_extras(&id);
                // One that was read stays.
                if r.is_ok() || e.ahead.ready().is_none() {
                    e.ahead = Load::from(r.map(|r| Ahead::new(&sport, r)));
                }
            }
            ExtraResponse::Other { league_id, team_id, result } => {
                let e = self.league_extras(&league_id);
                #[cfg(feature = "phone")]
                match &result {
                    Ok(m) => {
                        e.beside.insert(team_id, (Load::Ready(m.clone()), std::time::Instant::now()));
                    }
                    // One that was read stays.
                    Err(_) => {
                        if let Some((load @ Load::Loading, _)) = e.beside.get_mut(&team_id) {
                            *load = Load::Failed(String::new());
                        }
                    }
                }
                match &mut e.other {
                    Some((t, load)) if *t == team_id => {
                        if result.is_ok() || !matches!(load, Load::Ready(_)) {
                            *load = Load::from(result);
                        }
                    }
                    _ => return false,
                }
            }
            ExtraResponse::Activity(id, r) => self.league_extras(&id).activity.settle(r),
            ExtraResponse::WhatIf(id, r) => self.league_extras(&id).what_if.settle(r),
            ExtraResponse::History(id, r) => self.league_extras(&id).history.settle(r),
            ExtraResponse::WhoHas(r) => {
                let w = &mut self.fx.who_has;
                w.load = Load::from(r);
                let offered = w.load.ready().is_some_and(|r| r.encounter.is_some());
                if offered && w.state == WhoHasState::Hidden {
                    w.state = WhoHasState::Asking { error: None };
                }
            }
            ExtraResponse::WhoHasAnswered { team_id, result, .. } => match (result, team_id) {
                (Ok(answer), Some(pick)) if matches!(self.fx.who_has.state, WhoHasState::Sending { pick: p } if p == pick) => {
                    self.fx.who_has.state = WhoHasState::Answered { pick, answer };
                }
                // A pass (sent as the sheet closed) or a late answer: nothing to show.
                (Ok(_), _) => return false,
                (Err(e), Some(_)) if matches!(self.fx.who_has.state, WhoHasState::Sending { .. }) => {
                    if matches!(e, ActionError::Unauthorized | ActionError::MissingScope { .. }) {
                        self.fx.who_has.state = WhoHasState::Closed;
                        self.fail(&e);
                    } else {
                        self.fx.who_has.state = WhoHasState::Asking { error: Some(e.user_message()) };
                    }
                }
                (Err(e), _) => {
                    crate::log::info("who-has", format!("pass: {e:?}"));
                    return false;
                }
            },
        }
        true
    }

    // ------------------------------------------------------------ Hooks from app/mod.rs

    /// After the boot: the Alert levels (WS4's, `more.alerts`: one copy for the Alerts screen
    /// and notifications), and (signed in) a Who Has? encounter once per run.
    pub(super) fn booted_extras(&mut self) {
        self.load_alerts();
        if !self.is_demo() && matches!(self.fx.who_has.load, Load::Idle) {
            self.fx.who_has.load = Load::Loading;
            self.extra(ExtraRequest::WhoHas);
        }
    }

    /// A Matchup opened in the pane: the Viewer's own in view, its race read afresh.
    pub(super) fn matchup_opened(&mut self, id: &str) {
        let points = self
            .fantasy
            .ready()
            .and_then(|f| f.leagues.iter().find(|l| l.id == id))
            .and_then(|l| l.matchup.as_ref())
            .is_some_and(|m| points_league(&m.scoring_type) && m.opponent.is_some());
        let e = self.league_extras(id);
        e.other = None;
        e.reset_view();
        if points {
            if !matches!(e.race, Load::Ready(_)) {
                e.race = Load::Loading;
            }
            self.extra(ExtraRequest::Race(id.to_string()));
        }
    }

    /// Esc: the Who Has? sheet first (closing it unanswered passes).
    pub(super) fn dismiss_extras(&mut self) -> bool {
        if self.fx.who_has.showing() {
            self.close_who_has();
            return true;
        }
        false
    }

    /// Esc or Close in the pane: another Matchup goes back to the Viewer's own first.
    pub fn close_other_matchup(&mut self) -> bool {
        let Some(id) = self.matchup_sel.clone() else { return false };
        let Some(e) = self.fx.leagues.get_mut(&id) else { return false };
        if e.other.take().is_some() {
            e.reset_view();
            return true;
        }
        false
    }

    // ------------------------------------------------------------ League page

    /// Choose a league page's section, reading its data the first time.
    pub fn select_league_tab(&mut self, id: &str, tab: LeagueTab) {
        let e = self.league_extras(id);
        e.tab = tab;
        let req = match tab {
            LeagueTab::Activity if !matches!(e.activity, Load::Ready(_) | Load::Loading) => {
                e.activity = Load::Loading;
                ExtraRequest::Activity(id.into())
            }
            LeagueTab::WhatIf if !matches!(e.what_if, Load::Ready(_) | Load::Loading) => {
                e.what_if = Load::Loading;
                ExtraRequest::WhatIf(id.into())
            }
            LeagueTab::History if !matches!(e.history, Load::Ready(_) | Load::Loading) => {
                e.history = Load::Loading;
                ExtraRequest::History(id.into())
            }
            _ => return,
        };
        self.extra(req);
    }

    /// The phone's Matchup screen: the Viewer's own, its race read. No roster moves with it.
    #[cfg(feature = "phone")]
    pub fn show_matchup(&mut self, id: &str) {
        self.matchup_sel = Some(id.to_string());
        self.matchup_opened(id);
    }

    /// The league's Matchups in the order they're swiped through: the Viewer's own (None), then the
    /// others by their left team, as the league lists them.
    #[cfg(feature = "phone")]
    pub fn matchups_of(&self, id: &str) -> Vec<Option<i64>> {
        let own = crate::ui::fantasy_extras::find_league(self, id).and_then(|l| l.matchup.as_ref());
        let others = own.and_then(|m| m.others.as_deref()).unwrap_or_default();
        std::iter::once(None).chain(others.iter().filter_map(|o| o.left.team_id).map(Some)).collect()
    }

    /// Read the Matchups either side of the one in view, unless they were a moment ago.
    #[cfg(feature = "phone")]
    pub fn read_beside(&mut self, id: &str) {
        const FRESH: std::time::Duration = std::time::Duration::from_secs(120);
        let all = self.matchups_of(id);
        let e = self.league_extras(id);
        let now = e.other_team();
        let Some(at) = all.iter().position(|t| *t == now) else { return };
        // They go round: before the first is the last.
        let mut near: Vec<i64> = [at + all.len() - 1, at + 1].into_iter().filter_map(|i| all[i % all.len()]).collect();
        near.retain(|t| Some(*t) != now);
        near.dedup();
        for team_id in near {
            let e = self.league_extras(id);
            let due = match e.beside.get(&team_id) {
                None | Some((Load::Failed(_), _)) => true,
                Some((_, read)) => read.elapsed() >= FRESH,
            };
            if !due {
                continue;
            }
            // What was read stays while it's read again.
            let (load, read) = e.beside.entry(team_id).or_insert_with(|| (Load::Loading, std::time::Instant::now()));
            *read = std::time::Instant::now();
            if matches!(load, Load::Failed(_)) {
                *load = Load::Loading;
            }
            self.extra(ExtraRequest::Other { league_id: id.into(), team_id });
        }
    }

    /// Put another of the league's Matchups in view (None: the Viewer's own), as it was last read.
    #[cfg(feature = "phone")]
    pub fn turn_to(&mut self, id: &str, to: Option<i64>) {
        let e = self.league_extras(id);
        // The one left is still in view as it goes.
        if let Some((team, load @ Load::Ready(_))) = e.other.take() {
            let read = e.beside.get(&team).map_or_else(std::time::Instant::now, |b| b.1);
            e.beside.insert(team, (load, read));
        }
        match to {
            None => {
                e.reset_view();
            }
            Some(team) => match e.beside.get(&team) {
                Some((Load::Ready(m), read)) => {
                    let old = read.elapsed() >= std::time::Duration::from_secs(30);
                    e.other = Some((team, Load::Ready(m.clone())));
                    e.reset_view();
                    if old {
                        self.extra(ExtraRequest::Other { league_id: id.into(), team_id: team });
                    }
                }
                _ => self.open_other(id, team),
            },
        }
        self.read_beside(id);
    }

    /// Read what a Matchup shows again, under what's shown: its race or the other Matchup, and a
    /// day that couldn't be.
    #[cfg(feature = "phone")]
    /// Every day's Games in this league's Matchup.
    pub fn read_schedule(&mut self, id: &str) {
        let e = self.league_extras(id);
        if matches!(e.ahead, Load::Idle) {
            e.ahead = Load::Loading;
        }
        self.extra(ExtraRequest::Schedule(id.into()));
    }

    pub fn reread_matchup(&mut self, id: &str) {
        let points =
            crate::ui::fantasy_extras::matchup_in_view(self, id).is_some_and(|m| points_league(&m.scoring_type) && m.opponent.is_some());
        let e = self.league_extras(id);
        let (other, day) = (e.other_team(), e.day);
        if let Some((_, load @ Load::Failed(_))) = &mut e.other {
            *load = Load::Loading;
        }
        match other {
            Some(team_id) => self.extra(ExtraRequest::Other { league_id: id.into(), team_id }),
            None if points => self.extra(ExtraRequest::Race(id.into())),
            None => {}
        }
        if day.is_some() {
            self.set_day(id, day);
        }
    }

    /// Read a league's section again, under what's shown.
    #[cfg(feature = "phone")]
    pub fn reread_league_tab(&mut self, id: &str, tab: LeagueTab) {
        self.extra(match tab {
            LeagueTab::Overview => return,
            LeagueTab::Activity => ExtraRequest::Activity(id.into()),
            LeagueTab::WhatIf => ExtraRequest::WhatIf(id.into()),
            LeagueTab::History => ExtraRequest::History(id.into()),
        });
    }

    /// Read the open section again (REFRESH).
    pub fn refresh_league_tab(&mut self, id: &str) {
        let e = self.league_extras(id);
        match e.tab {
            LeagueTab::Overview => {
                self.open_league(id.to_string());
                return;
            }
            LeagueTab::Activity => e.activity = Load::Idle,
            LeagueTab::WhatIf => e.what_if = Load::Idle,
            LeagueTab::History => e.history = Load::Idle,
        }
        let tab = e.tab;
        self.select_league_tab(id, tab);
    }

    pub fn sort_what_if(&mut self, id: &str, col: usize) {
        let e = self.league_extras(id);
        e.what_if_sort = Sort::toggle(e.what_if_sort, col, col != 0);
    }

    pub fn sort_managers(&mut self, id: &str, col: usize) {
        let e = self.league_extras(id);
        e.managers_sort = Sort::toggle(e.managers_sort, col, col != 0);
    }

    // ------------------------------------------------------------ Matchup pane

    /// Show a category Matchup's day (None: today), leaving the Summary.
    pub fn set_day(&mut self, id: &str, day: Option<i64>) {
        let today = crate::ui::fantasy_extras::matchup_in_view(self, id).and_then(|m| m.scoring_period);
        let e = self.league_extras(id);
        // Today is the Matchup as read: no day to fetch.
        let day = day.filter(|d| Some(*d) != today);
        e.day = day;
        e.summary = false;
        e.days_open = false;
        e.open_cell = None;
        let Some(d) = day else { return };
        let team = e.other_team();
        if matches!(e.days.get(&(team, d)), None | Some(Load::Failed(_))) {
            e.days.insert((team, d), Load::Loading);
            self.extra(ExtraRequest::Day { league_id: id.into(), team_id: team, scoring_period: d });
        }
    }

    /// The day before or after the one in view (`days` from the Matchup in view). The Summary
    /// isn't a day: from it neither steps (the web's arrows are off there too).
    pub fn step_day(&mut self, id: &str, days: &[i64], forward: bool) -> bool {
        let today = crate::ui::fantasy_extras::matchup_in_view(self, id).and_then(|m| m.scoring_period);
        let (cur, summary) = self.fx.leagues.get(id).map(|e| (e.day, e.summary)).unwrap_or_default();
        if summary {
            return false;
        }
        let next = step(days, cur, today, forward);
        if next == cur {
            return false;
        }
        self.set_day(id, next);
        true
    }

    /// The whole matchup so far (the web's Summary), from the day picker.
    pub fn show_summary(&mut self, id: &str) {
        let e = self.league_extras(id);
        e.day = None;
        e.summary = true;
        e.days_open = false;
        e.open_cell = None;
    }

    /// Open or close the day picker's choices.
    pub fn toggle_days(&mut self, id: &str) {
        let e = self.league_extras(id);
        e.days_open = !e.days_open;
    }

    /// The categories' toggle: the whole Matchup's totals, or the day in view.
    pub fn set_day_view(&mut self, id: &str, day: bool) {
        self.league_extras(id).day_view = day;
    }

    /// The box score's toggle: the Viewer's side or the opponent's.
    pub fn set_box_side(&mut self, id: &str, opponent: bool) {
        self.league_extras(id).box_opponent = opponent;
    }

    /// Open a Lineup cell's breakdown, or close it (one at a time, as the web's).
    pub fn toggle_cell(&mut self, id: &str, cell: &str) {
        let e = self.league_extras(id);
        e.open_cell = if e.open_cell.as_deref() == Some(cell) { None } else { Some(cell.to_string()) };
    }

    /// Open another Matchup in the pane (by its left team), read now.
    pub fn open_other(&mut self, id: &str, team: i64) {
        let e = self.league_extras(id);
        e.other = Some((team, Load::Loading));
        e.reset_view();
        self.extra(ExtraRequest::Other { league_id: id.into(), team_id: team });
    }

    /// Read the Matchup in view again (its race, or the other Matchup).
    pub fn refresh_matchup(&mut self, id: &str) {
        match self.fx.leagues.get(id).and_then(|e| e.other_team()) {
            Some(team) => self.extra(ExtraRequest::Other { league_id: id.into(), team_id: team }),
            None => self.matchup_opened(id),
        }
    }

    /// ⌘N in the pane: Available players, for an ESPN league with moves on.
    pub fn add_player_here(&mut self) -> bool {
        let Some(id) = self.matchup_sel.clone() else { return false };
        if !self.moves.get(&id).and_then(|m| m.ready()).is_some_and(|m| m.enabled) {
            return false;
        }
        self.browse_players(&id);
        true
    }

    /// ⌫ on a Lineup Player: the drop sheet (it asks before anything happens).
    pub fn drop_focused(&mut self) -> bool {
        let Some((league, focused)) = self.fx.focused.clone() else { return false };
        if self.move_sheet.is_some() {
            return false;
        }
        // The roster's own entry (its id is what a drop sends), by id, else by name.
        let player = self.moves.get(&league).and_then(|m| m.ready()).filter(|m| m.enabled).and_then(|m| {
            let by_id = m.roster.iter().find(|p| focused.espn_id != 0 && p.espn_id == focused.espn_id);
            by_id
                .or_else(|| m.roster.iter().find(|p| p.name == focused.name))
                .map(|p| MovePlayer { espn_id: p.espn_id, name: p.name.clone() })
        });
        let Some(player) = player else { return false };
        self.open_move(league, MoveDraft::Drop { player });
        true
    }

    /// The FAAB bid on an open claim, kept to the budget (`budget.minimum`…`budget.left`).
    pub fn set_bid(&mut self, bid: i64) {
        let Some(sheet) = &self.move_sheet else { return };
        let (lo, hi) = self.bid_range(&sheet.league_id).unwrap_or((0, i64::MAX));
        if let Some(sheet) = &mut self.move_sheet
            && let MoveDraft::Claim { bid: b, .. } = &mut sheet.draft
        {
            *b = Some(bid.clamp(lo, hi.max(lo)));
        }
    }

    pub fn step_bid(&mut self, by: i64) {
        let cur = match self.move_sheet.as_ref().map(|s| &s.draft) {
            Some(MoveDraft::Claim { bid, .. }) => bid.unwrap_or(0),
            _ => return,
        };
        self.set_bid(cur.saturating_add(by));
    }

    /// A budget league's bid range, whole dollars.
    pub fn bid_range(&self, league_id: &str) -> Option<(i64, i64)> {
        let b = self.moves.get(league_id)?.ready()?.budget.as_ref()?;
        Some((b.minimum.ceil() as i64, b.left.floor() as i64))
    }

    // ------------------------------------------------------------ Who Has?

    pub fn pick_who_has(&mut self, team: i64) {
        if !matches!(self.fx.who_has.state, WhoHasState::Asking { .. }) {
            return;
        }
        let Some(id) = self.fx.who_has.load.ready().and_then(|w| w.encounter.as_ref()).map(|e| e.id.clone()) else { return };
        let key = self.fx.who_has.key_for(Some(team));
        self.fx.who_has.state = WhoHasState::Sending { pick: team };
        self.extra_act(ExtraAct::AnswerWhoHas { key, id, team_id: Some(team) });
    }

    /// Close the sheet: unanswered, that passes (so it isn't offered again), as on the web.
    pub fn close_who_has(&mut self) {
        let unanswered = matches!(self.fx.who_has.state, WhoHasState::Asking { .. });
        self.fx.who_has.state = WhoHasState::Closed;
        if unanswered && let Some(id) = self.fx.who_has.load.ready().and_then(|w| w.encounter.as_ref()).map(|e| e.id.clone()) {
            let key = self.fx.who_has.key_for(None);
            self.extra_act(ExtraAct::AnswerWhoHas { key, id, team_id: None });
        }
    }

    /// Offer an encounter now (scenes; the app asks after boot).
    pub fn offer_who_has(&mut self, w: WhoHasResponse) {
        self.fx.who_has = WhoHas::default();
        self.apply_extra(ExtraResponse::WhoHas(Ok(w)));
    }

    // ------------------------------------------------------------ Alerts

    /// Events in (a `/live` frame, the open Game's socket, or a catch-up after a reconnect): the
    /// Alerts they bring, shown (or, the first time, asked for). A backlog can't flood: items
    /// older than `notify::STALE_MS` never alert, each item alerts once, and each Game is
    /// capped (`ALERTS_PER_WINDOW` per `ALERT_WINDOW_MS`), as the web's LiveGame. Pages read
    /// (a reset, older pages, a past day) never come here.
    pub(super) fn alert_on(&mut self, events: &[TimelineEvent]) {
        if !notify::ALERTS || !events.iter().any(|e| matches!(e, TimelineEvent::Upsert { .. })) {
            return;
        }
        // The account's levels as the Alerts screen has them (defaults until read).
        self.fx.notify.levels = self.more.alerts.ready().copied();
        let ctx = self.notify_context();
        let alerts = self.fx.notify.collect(events, &ctx, chrono::Utc::now().timestamp_millis());
        match self.fx.notify.route(alerts) {
            Route::Nothing => {}
            Route::Post(a) => notify::post(&a),
            Route::Ask if rune_notify::available() => notify::ask(),
            Route::Ask => {
                self.fx.notify.answered(Permission::Unavailable);
            }
        }
    }

    /// What Alerts match items against: Follows, open Predictions, both sides' Starters.
    pub fn notify_context(&self) -> NotifyContext {
        let mut ctx = NotifyContext::default();
        for f in &self.account.follows {
            match &f.follow {
                ViewerFollow::Team { team_id } => {
                    ctx.followed_teams.insert(team_id.clone());
                }
                ViewerFollow::Player { player_id } => {
                    ctx.followed_players.insert(player_id.clone());
                }
                _ => {}
            }
        }
        if let Some((preds, _)) = self.preds.ready() {
            for p in preds.predictions.iter().filter(|p| p.status == "open") {
                let title = match p.chance {
                    Some(c) => format!("{}: {}", p.title, crate::ui::format::pct(c)),
                    None => p.title.clone(),
                };
                for g in p.legs.iter().filter_map(|l| l.game.as_ref()) {
                    ctx.predictions.push(PredictionRef { game_id: g.id.clone(), id: p.id.clone(), title: title.clone() });
                }
            }
        }
        if let Some(f) = self.fantasy.ready() {
            for l in f.leagues.iter().filter(|l| l.enabled) {
                let Some(m) = &l.matchup else { continue };
                let name = m.league_name.clone().unwrap_or_else(|| l.name.clone());
                let line = m.opponent.as_ref().map(|o| format!("{name} {}–{}", notify::js_num(m.mine.score), notify::js_num(o.score)));
                let sides = [(Side::Mine, Some(&m.mine)), (Side::Opponent, m.opponent.as_ref())];
                for (side, team) in sides {
                    for p in team.into_iter().flat_map(|t| t.lineup.iter()).filter(|p| p.starter) {
                        if let Some(pid) = &p.player_id {
                            ctx.starters.push(Starter { player_id: pid.clone(), side, matchup: line.clone(), league_id: l.id.clone() });
                        }
                    }
                }
            }
        }
        ctx
    }

    /// A clicked notification: open what it was about.
    pub fn open_alert(&mut self, target: &OpenTarget) {
        match target {
            OpenTarget::Game { game_id, play_id } => {
                self.go(Tab::Timeline);
                if self.selected.as_deref() != Some(game_id) {
                    self.select(Some(game_id.clone()));
                }
                self.play_open = play_id.clone();
            }
            OpenTarget::Prediction { prediction_id } => {
                self.go(Tab::Predictions);
                self.pred_sel = Some(prediction_id.clone());
            }
            OpenTarget::Matchup { league_id } => {
                self.go(Tab::Fantasy);
                if self.matchup_sel.as_deref() != Some(league_id) {
                    self.select_matchup(league_id.clone());
                }
            }
        }
    }
}

/// The next day along: None (the whole Matchup) comes before the first day.
/// The day before or after `cur` (None: today) among the Matchup's days and today (the web's
/// MatchupDays, which lists today even before the first day). Today comes back as None; at
/// either end it stays where it is.
pub fn step(days: &[i64], cur: Option<i64>, today: Option<i64>, forward: bool) -> Option<i64> {
    let mut all: Vec<i64> = days.iter().copied().chain(today).collect();
    all.sort_unstable();
    all.dedup();
    let Some(at) = cur.or(today).and_then(|d| all.iter().position(|x| *x == d)) else {
        // No today to start from: the first day forward, nothing back.
        return if forward { all.first().copied().or(cur) } else { cur };
    };
    let next = if forward { all.get(at + 1) } else { at.checked_sub(1).and_then(|i| all.get(i)) };
    match next {
        Some(d) if Some(*d) == today => None,
        Some(d) => Some(*d),
        None => cur,
    }
}

pub(super) mod scenes;
#[cfg(test)]
mod tests;
