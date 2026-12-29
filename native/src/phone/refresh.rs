//! One refresh, wherever it's asked for: Kalshi and the Fantasy leagues are read again by the server,
//! then what it stored, then what of it the Timeline and the open Game or Play show (Stakes). A pull on
//! any screen starts one, and so does the app opening or coming back, when the last is old enough.
//! Nothing runs by itself in between.

use rune::Tx;

use super::ask::{self, PhoneAsk, Service};
use super::moves::record::{SECOND, now};
use super::nav::{self, Page};
use crate::api::entity::{EntityAnswer, EntityRead};
use crate::app::act::Notice;
use crate::app::{Auth, Load, State};
use crate::backend::{Act, Request};
use crate::live::Conn;

/// Opening or coming back reads a service again only this long after the last time. The server takes 4
/// a minute for each from all of a Viewer's devices: this leaves room for pulls.
const AGE: [i64; 2] = [30 * SECOND, 60 * SECOND];
/// One that hasn't finished by now stops showing.
const GIVE_UP: i64 = 90 * SECOND;
/// Plays whose Stakes are read again, newest first.
const STAKED: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Whether Kalshi and Fantasy are linked, if that isn't known yet.
    Lists,
    /// The server is reading them.
    Services,
    /// What it stored is being read.
    Stored,
    /// The Stakes on what's shown.
    Shown,
}

struct Round {
    /// Pulled for: its light shows, and a failure is said.
    asked: bool,
    services: Vec<Service>,
    stage: Stage,
    /// By the wall clock: the other one stops while the phone sleeps.
    since: i64,
    /// The Timeline's answer is on its way.
    timeline: bool,
    /// So is this Game's or Play's.
    page: Option<String>,
}

#[derive(Default)]
pub struct Refresh {
    round: Option<Round>,
    /// The app opened, or came back.
    due: bool,
    /// The last one by itself had no answer: it goes again once `/live` is back.
    failed: bool,
    was_live: bool,
    /// When the server last read each.
    read_at: [Option<i64>; 2],
}

impl Refresh {
    pub fn came_back(&mut self) {
        self.due = true;
    }

    /// The Viewer pulled, and it isn't all in.
    pub fn asked(&self) -> bool {
        self.round.as_ref().is_some_and(|r| r.asked)
    }

    pub fn going(&self) -> bool {
        self.round.is_some()
    }

    fn old(&self, service: Service, now: i64) -> bool {
        // A clock set back since counts as old.
        self.read_at[service as usize].is_none_or(|at| !(0..AGE[service as usize]).contains(&(now - at)))
    }

    /// The server read one. After a limit's wait no refresh may be going: what it changed is read all the same.
    pub fn read(&mut self, service: Service) {
        self.read_at[service as usize] = Some(now());
        if self.round.is_none() {
            self.round = Some(Round::new(false, vec![], Stage::Stored));
        }
    }

    pub fn unanswered(&mut self) {
        self.failed = true;
    }

    pub fn timeline_in(&mut self) {
        if let Some(r) = &mut self.round {
            r.timeline = false;
        }
    }
}

impl Round {
    fn new(asked: bool, services: Vec<Service>, stage: Stage) -> Round {
        Round { asked, services, stage, since: now(), timeline: false, page: None }
    }
}

/// The services a screen shows something of: a failure of these is said to who pulled there.
fn shown(top: &Page, service: Service) -> bool {
    match top {
        Page::Predictions | Page::Prediction(_) => service == Service::Kalshi,
        Page::Fantasy | Page::League(_) => service == Service::Fantasy,
        _ => true,
    }
}

/// A pull let go. The screen's own Plays and scores come first; what's riding on them follows.
pub fn pull(s: &mut State) {
    let top = s.phone.nav.top().clone();
    match &top {
        Page::Home => super::timeline::refresh(s),
        Page::Player(_) | Page::Team(_) | Page::Game(_) | Page::Play(_) => {
            s.phone.refreshing = true;
            read_page(s);
        }
        Page::Standings(league, _) => super::standings::read(s, *league),
        _ => {}
    }
    let page = page_id(s, &top);
    // One the server is still reading this for will do; past that, it's read again.
    let still = Service::ALL.into_iter().all(|x| !shown(&top, x) || s.phone.ask.syncing(x));
    if let Some(r) = s.phone.refresh.round.as_mut().filter(|r| r.stage == Stage::Lists || (r.stage == Stage::Services && still)) {
        (r.asked, r.since, r.page) = (true, now(), page);
        for service in Service::ALL.into_iter().filter(|x| shown(&top, *x)) {
            s.phone.ask.say(service);
        }
        return;
    }
    s.phone.refresh.round = Some(Round { page, ..Round::new(true, Service::ALL.to_vec(), Stage::Lists) });
    step(s);
}

/// The open Game or Play, once it has been read.
fn page_id(s: &State, top: &Page) -> Option<String> {
    match top {
        Page::Game(id) => nav::game(s, id).and_then(Load::ready).map(|_| id.clone()),
        Page::Play(id) => nav::play(s, id).and_then(Load::ready).map(|_| id.clone()),
        _ => None,
    }
}

fn read_page(s: &mut State) {
    let top = s.phone.nav.top().clone();
    match (&top, page_id(s, &top)) {
        (Page::Game(_), Some(id)) => s.request(Request::Entity(EntityRead::Game(id))),
        (Page::Play(_), Some(id)) => s.request(Request::Entity(EntityRead::Play(id))),
        (Page::Player(_) | Page::Team(_), _) => {
            s.reread_pane();
        }
        _ => {}
    }
}

/// An open Game or Play's answer. True: it failed, and what's shown stays.
pub fn page_in(s: &mut State, a: &EntityAnswer) -> bool {
    let (id, why) = match a {
        EntityAnswer::Game(id, r) => (id, r.as_ref().err()),
        EntityAnswer::Play(id, r) => (id, r.as_ref().err()),
        _ => return false,
    };
    let Some(r) = s.phone.refresh.round.as_mut().filter(|r| r.page.as_ref() == Some(id)) else { return false };
    r.page = None;
    let Some(e) = why else { return false };
    if r.asked {
        s.notice = Some(Notice { text: e.user_message(), scope: None });
    }
    true
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.auth, Auth::SignedIn { .. } | Auth::Demo) {
        s.phone.refresh = Refresh { due: true, ..Refresh::default() };
        return false;
    }
    let live = s.conn == Conn::Live;
    let f = &mut s.phone.refresh;
    if live && !f.was_live && std::mem::take(&mut f.failed) {
        f.due = true;
    }
    f.was_live = live;
    if f.due && live && s.query.is_some() && !s.page_loading && f.round.is_none() {
        f.due = false;
        let t = now();
        let services: Vec<Service> = Service::ALL.into_iter().filter(|x| f.old(*x, t)).collect();
        if !services.is_empty() {
            f.round = Some(Round::new(false, services, Stage::Lists));
        }
    }
    let had = s.phone.refresh.asked();
    while step(s) {}
    if s.phone.refresh.going() {
        tx.wake_after(std::time::Duration::from_secs(1));
    }
    had != s.phone.refresh.asked()
}

/// On to the next stage, if this one is done. Whether there may be more to do.
fn step(s: &mut State) -> bool {
    let Some(r) = &s.phone.refresh.round else { return false };
    let (asked, stage) = (r.asked, r.stage);
    if now() - r.since > GIVE_UP {
        s.phone.refresh.round = None;
        return false;
    }
    let unread = matches!(s.preds, Load::Loading) || matches!(s.fantasy, Load::Loading);
    let loading = unread || s.more.rereading.is_some() || s.phone.fantasy.rereading.is_some();
    let next = match stage {
        Stage::Lists => {
            if matches!(s.preds, Load::Idle) {
                s.load_predictions();
                return true;
            }
            if matches!(s.fantasy, Load::Idle) {
                s.load_fantasy();
                return true;
            }
            if unread {
                return false;
            }
            let (top, services) = (s.phone.nav.top().clone(), r.services.clone());
            for service in services {
                let failed = match service {
                    Service::Kalshi => failure(&s.preds),
                    Service::Fantasy => failure(&s.fantasy),
                };
                let say = asked && shown(&top, service);
                match failed {
                    // Whether it's linked isn't known, so it isn't asked for.
                    Some(text) if say && s.error.is_none() => s.notice = Some(Notice { text, scope: None }),
                    Some(_) => {}
                    None => ask::refresh(s, service, say),
                }
            }
            Stage::Services
        }
        Stage::Services if s.phone.ask.busy() => return false,
        Stage::Services => Stage::Stored,
        Stage::Stored if loading => return false,
        Stage::Stored => {
            read_page(s);
            let top = s.phone.nav.top().clone();
            let page = page_id(s, &top);
            let ids: Vec<String> = s.tl.ordered().into_iter().take(STAKED).map(|i| i.id.clone()).collect();
            let timeline = s.query.clone().filter(|_| !s.view.sports_day().is_empty());
            if let Some(r) = &mut s.phone.refresh.round {
                (r.stage, r.timeline, r.page) = (Stage::Shown, timeline.is_some(), page);
            }
            if let Some(query) = timeline {
                let day = s.view.sports_day().to_string();
                s.request(Request::Act(Act::Phone(PhoneAsk::Shown { query, day, ids })));
            }
            return true;
        }
        Stage::Shown => {
            if r.timeline || r.page.is_some() || nav::rereading(s) {
                return false;
            }
            s.phone.refresh.round = None;
            return false;
        }
    };
    if let Some(r) = &mut s.phone.refresh.round {
        r.stage = next;
    }
    true
}

fn failure<T>(l: &Load<T>) -> Option<String> {
    match l {
        Load::Failed(why) => Some(why.clone()),
        _ => None,
    }
}
