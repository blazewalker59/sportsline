//! Fantasy (fantasy/FantasyScreen.tsx): under the Fantasy Scope, a card for each league's Matchup;
//! from the account, the Viewer's leagues and what they're read from; and Who Has?. Read-only:
//! nothing here moves a roster (docs/design/iphone.md, "Builds").

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::ask::{self, Patch, Service};
use super::kalshi::link_key;
use super::nav::{self, Page};
use super::{Frame, TOUCH, icons, league, timeline};
use crate::api::GameSummary;
use crate::api::accounts::{Fantasy, FantasyLeague, Matchup};
use crate::app::act::Notice;
use crate::app::fantasy_extras::WhoHasState;
use crate::app::{Load, State};
use crate::backend::Request;
use crate::live::Conn;
use crate::timeline::Narrow;
use crate::ui::fantasy_extras as fx;
use crate::ui::matchup::{matchup_window, period_label, score_text, scoreboard, sport_league, sports_today, starters_in_play};
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{images, narrowing};

/// The scores held by the server, which reads ESPN and Sleeper every couple of minutes; as often as
/// Predictions.
const REFRESH: Duration = Duration::from_secs(30);
/// Today's Games, while the Timeline shows another day.
const GAMES_REFRESH: Duration = Duration::from_secs(60);
/// A Matchup's race, or another Matchup.
const MATCHUP_REFRESH: Duration = Duration::from_secs(120);
/// Let the screen settle before Who Has? comes up (WhoHas.tsx `POP_AFTER_MS`).
const POP_AFTER: Duration = Duration::from_millis(1200);

/// A league's row while the list is put in order.
const EDIT_ROW: f32 = 60.0;

/// The Fantasy screens, as the Viewer left them.
#[derive(Default)]
pub struct Look {
    /// The Games of a Lineup's other days, by Sports Day: the Timeline holds only the one it shows.
    pub games: HashMap<String, Load<Vec<GameSummary>>>,
    games_asked: HashMap<String, Instant>,
    /// Each league's screen, as it was left.
    pub leagues: HashMap<String, league::Look>,
    /// What was read of the leagues that aren't on screen, shown at once when one is again.
    pub kept: HashMap<String, league::Kept>,
    /// Waivers whose every claim is shown.
    pub claims: HashSet<String>,
    /// The list of leagues is being put in order, and the one under the finger.
    pub editing: bool,
    moving: Option<Moving>,
    /// Who Has? has waited its moment.
    pub who_has_up: bool,
    who_has_at: Option<Instant>,
    /// The leagues are being read again, and whether the Viewer asked.
    pub(super) rereading: Option<bool>,
    asked: Option<Instant>,
    league_asked: Option<Instant>,
    matchup_asked: Option<Instant>,
}

/// A league carried by its grip: which, from where, and how far it has gone in points.
#[derive(Clone)]
struct Moving {
    id: String,
    from: usize,
    dy: f32,
}

impl Moving {
    /// Where it would land among `n`.
    fn to(&self, n: usize) -> usize {
        (self.from as f32 + (self.dy / EDIT_ROW).round()).clamp(0.0, n.saturating_sub(1) as f32) as usize
    }
}

impl Look {
    pub fn look_again(&mut self) {
        (self.asked, self.league_asked, self.matchup_asked) = (None, None, None);
    }

    /// Nothing of one Viewer's is left for the next.
    pub fn signed_out(&mut self) {
        if self.asked.is_some() || self.who_has_at.is_some() || !self.leagues.is_empty() {
            *self = Look::default();
        }
    }

    pub fn held(&self) -> impl Iterator<Item = &GameSummary> + Clone {
        self.games.values().filter_map(Load::ready).flatten()
    }

    /// The leagues' answer is in; one asked for by hand says why it failed.
    pub fn answered(&mut self, failed: Option<String>, notice: &mut Option<Notice>) {
        if self.rereading.take() == Some(true)
            && let Some(why) = failed
        {
            *notice = Some(Notice { text: why, scope: None });
        }
    }
}

// ---------------------------------------------------------------- Reading

pub fn find<'a>(s: &'a State, id: &str) -> Option<&'a FantasyLeague> {
    fx::find_league(s, id)
}

/// Read a Matchup for its screen, from the Viewer's own: once its league is known (`poll`).
pub fn open_matchup(s: &mut State, id: &str) {
    s.matchup_sel = None;
    if find(s, id).is_some() {
        s.phone.fantasy.matchup_asked = Some(Instant::now());
        s.show_matchup(id);
    }
}

/// Said while a pull's answer is on its way.
pub fn reading_again(s: &State, k: Sig) -> Option<El> {
    (s.phone.fantasy.rereading == Some(true) || s.phone.ask.reading(Service::Fantasy)).then(|| timeline::reading_again(k))
}

/// Read the leagues again under what's shown; the first time, in place of nothing.
pub fn reread(s: &mut State, asked: bool) {
    s.phone.fantasy.asked = Some(Instant::now());
    if s.fantasy.ready().is_none() {
        s.load_fantasy();
        return;
    }
    if let Some(was) = &mut s.phone.fantasy.rereading {
        *was |= asked;
        return;
    }
    s.phone.fantasy.rereading = Some(asked);
    s.request(Request::Fantasy);
}

/// While something of Fantasy is on screen: read what isn't here yet, and the scores again.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = who_has_due(s, tx);
    let top = s.phone.nav.top().clone();
    let here = match &top {
        Page::Home => s.scope == "fantasy",
        Page::Fantasy | Page::League(_) => true,
        _ => false,
    };
    if !here || s.query.is_none() {
        return changed;
    }
    if matches!(s.fantasy, Load::Idle) {
        reread(s, false);
        changed = true;
    }
    if let Page::League(id) = &top
        && s.league.as_ref().is_none_or(|(open, _)| open != id)
    {
        s.phone.fantasy.league_asked = Some(Instant::now());
        league::swap(s, id);
        changed = true;
    }
    if let Page::League(id) = &top {
        changed |= league::read_ahead(s, id);
    }
    if let Page::League(id) = &top
        && s.matchup_sel.as_ref() != Some(id)
        && find(s, id).is_some()
    {
        open_matchup(s, id);
        changed = true;
    }
    changed |= read_games(s, &top, tx);
    if s.conn != Conn::Live {
        return changed;
    }
    let mut asked = s.phone.fantasy.asked;
    if nav::due(&mut asked, REFRESH, tx) {
        reread(s, false);
    }
    if let Page::League(id) = &top {
        let mut asked = s.phone.fantasy.league_asked;
        if nav::due(&mut asked, REFRESH, tx) {
            s.request(Request::League(id.clone()));
        }
        s.phone.fantasy.league_asked = asked;
    }
    if let Page::League(id) = &top
        && league::tab(s, id) == league::Tab::Matchup
    {
        let mut asked = s.phone.fantasy.matchup_asked;
        if nav::due(&mut asked, MATCHUP_REFRESH, tx) {
            s.reread_matchup(id);
        }
        s.phone.fantasy.matchup_asked = asked;
    }
    changed
}

/// The Sports Days of a Lineup shown on `day`: in football its whole week.
fn days_of(m: &Matchup, day: NaiveDate) -> Vec<NaiveDate> {
    let Some(league) = sport_league(&m.sport) else { return vec![] };
    let (from, to) = matchup_window(league, day);
    from.iter_days().take_while(|d| *d <= to).collect()
}

fn on_timeline(s: &State, day: &str) -> bool {
    s.query.is_some() && s.tl.sports_day == day
}

/// Every Game of the days a Lineup covers is here.
pub fn knows_games(s: &State, m: &Matchup, day: NaiveDate) -> bool {
    days_of(m, day)
        .iter()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .all(|d| on_timeline(s, &d) || s.phone.fantasy.games.get(&d).is_some_and(|l| l.ready().is_some()))
}

/// The Games of the Lineups on screen that the Timeline isn't showing: each day once, today's again
/// each minute.
fn read_games(s: &mut State, top: &Page, tx: &mut Tx) -> bool {
    let today = sports_today(s);
    let mut days: Vec<NaiveDate> = vec![];
    match top {
        Page::League(id) => {
            let (day, summary) = s.fx.leagues.get(id).map(|e| (e.day, e.summary)).unwrap_or_default();
            #[cfg(feature = "lineup")]
            let roster = league::tab(s, id) == league::Tab::Roster;
            #[cfg(not(feature = "lineup"))]
            let roster = false;
            if roster {
                #[cfg(feature = "lineup")]
                if let Some(m) = find(s, id).and_then(|l| l.matchup.as_ref())
                    && let Some(d) = super::lineup::day_shown(s, id, today)
                {
                    days = days_of(m, d);
                }
            } else if let Some(m) = fx::matchup_in_view(s, id).filter(|_| !summary) {
                days = days_of(m, day.map_or(today, |d| crate::ui::matchup::day_date(m, d, today)));
            }
        }
        _ => {
            for m in s.fantasy.ready().iter().flat_map(|f| &f.leagues).filter(|l| l.enabled).filter_map(|l| l.matchup.as_ref()) {
                days.extend(days_of(m, today));
            }
        }
    }
    days.sort_unstable();
    days.dedup();
    let mut changed = false;
    for d in days {
        let day = d.format("%Y-%m-%d").to_string();
        if on_timeline(s, &day) {
            continue;
        }
        let look = &mut s.phone.fantasy;
        let again = match look.games.get(&day) {
            None => true,
            Some(Load::Failed(_)) => true,
            Some(Load::Ready(_)) => d == today,
            Some(_) => false,
        };
        if !again {
            continue;
        }
        let mut asked = look.games_asked.get(&day).copied();
        if nav::due(&mut asked, GAMES_REFRESH, tx) {
            changed |= !look.games.contains_key(&day);
            look.games.entry(day.clone()).or_insert(Load::Loading);
            s.request(Request::Games(day.clone()));
        }
        if let Some(at) = asked {
            s.phone.fantasy.games_asked.insert(day, at);
        }
    }
    changed
}

/// A pull let go.
pub fn reread_all(s: &mut State, top: &Page, asked: bool) {
    reread(s, asked);
    if let Page::League(id) = top {
        s.request(Request::League(id.clone()));
        league::reread(s, id);
        #[cfg(feature = "lineup")]
        super::lineup::again(s, id);
    }
}

pub fn failed(s: &State, page: &Page) -> bool {
    let list = matches!(s.fantasy, Load::Failed(_));
    match page {
        Page::League(id) => {
            let e = s.fx.leagues.get(id);
            let day = e.and_then(|e| e.day_load(e.day?)).is_some_and(|l| matches!(l, Load::Failed(_)));
            let page = matches!(&s.league, Some((open, Load::Failed(_))) if open == id);
            let other = e.is_some_and(|e| matches!(e.other, Some((_, Load::Failed(_)))));
            (list && find(s, id).is_none()) || day || other || page || league::failed(s, id)
        }
        _ => list,
    }
}

/// Ask again for whatever of a screen couldn't be read.
pub fn retry(s: &mut State, page: &Page) {
    if matches!(s.fantasy, Load::Failed(_)) {
        reread(s, false);
    }
    if let Page::League(id) = page {
        if matches!(s.league, Some((_, Load::Failed(_)))) {
            s.open_league(id.clone());
        }
        league::retry(s, id);
        let e = s.fx.leagues.get(id);
        let day = e.and_then(|e| e.day_load(e.day?)).is_some_and(|l| matches!(l, Load::Failed(_)));
        if day || e.is_some_and(|e| matches!(e.other, Some((_, Load::Failed(_))))) {
            s.reread_matchup(id);
        }
    }
}

fn try_again(s: &mut State) {
    nav::retry_failed(s);
}

// ---------------------------------------------------------------- Under the Scope

/// Each league's Matchup as a card in a rail. A tap narrows the feed to one; the one it's narrowed
/// to opens.
pub fn board(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let page = col().key("board").w_full().min_w(0.0).gap(8.0);
    let all = match &s.fantasy {
        Load::Ready(all) => all,
        Load::Failed(why) => {
            return Some(page.child(nav::trouble("fantasy-error", "Couldn’t load your leagues.", why, try_again, k)));
        }
        _ => return Some(page.child(nav::waiting("your Matchups", &[190.0], k))),
    };
    if !all.linked {
        return None;
    }
    let options = s.narrow_options();
    let leagues = nav::small_key("leagues-open", "Leagues ›", k)
        .label("Your leagues")
        .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::Fantasy, tx));
    let title = if options.is_empty() { "Matchups".to_string() } else { format!("Matchups · {}", options.len()) };
    let page = page.child(section_label(title, None, Some(leagues), k));
    if options.is_empty() {
        return Some(page.child(super::game::quiet("no-matchups", "No Matchup this week.", k)));
    }
    let only = options.len() == 1;
    let width = if only { f.width - 32.0 } else { (f.width - 64.0).min(264.0) };
    let mut rail = row().key("cards").px(16.0).pb(20.0).mb(-20.0).gap(8.0).role("list").label("Narrow to a Matchup");
    for n in options {
        let Some(card) = narrowing::phone_card(s, &n, width, k) else { continue };
        rail = rail.child(card.on_press(move |s: &mut State, tx: &mut Tx| {
            let Narrow::Matchup(id) = &n else { return };
            if only || s.view.narrow.as_ref() == Some(&n) {
                nav::open(s, Page::League(id.clone()), tx);
            } else {
                tx.haptic(rune::Haptic::Selection);
                s.narrow(Some(n.clone()));
            }
        }));
    }
    Some(page.child(row().mx(-16.0).child(rail.scroll_x().w(0.0).grow(1.0))))
}

/// No fantasy account yet. ESPN takes a signed-in browser's cookies, so linking stays on the web.
pub fn link(s: &State, key: &'static str, k: Sig) -> El {
    let site = format!("{}/fantasy", s.config.base);
    panel(k)
        .key(key)
        .padding(16.0)
        .gap(8.0)
        .child(row().gap(8.0).center_y().child(icon(&icons::FANTASY, 16.0).color(k.muted)).child(label("Not linked", k)))
        .child(wrapping("Link ESPN or Sleeper").font(TITLE).color(k.fg))
        .child(row().child(link_key("link-fantasy", "Link on the web", "Open Fantasy on the web", site, k)))
}

/// Linked, with no Matchup for the feed to follow: the leagues are still there to look at.
pub fn no_matchups(k: Sig) -> El {
    panel(k).key("scope-setup").padding(16.0).gap(8.0).child(wrapping("No Matchup this week").font(TITLE).color(k.fg)).child(
        row().child(
            nav::small_key("setup-leagues", "Your leagues ›", k).on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::Fantasy, tx)),
        ),
    )
}

// ---------------------------------------------------------------- The leagues

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let title = text("Fantasy").font(TITLE).color(k.fg);
    let mut body = col().gap(24.0).children(reading_again(s, k));
    let done = |body: El| nav::screen("fantasy", None, title, None, body, f, |e| e.on_scroll_offset(timeline::on_pull));
    let all = match &s.fantasy {
        Load::Ready(all) => all,
        Load::Failed(why) => return done(body.child(nav::trouble("fantasy-error", "Couldn’t load your leagues.", why, try_again, k))),
        _ => return done(body.child(nav::waiting("your leagues", &[190.0, 240.0, 120.0], k))),
    };
    if !all.linked {
        return done(body.child(link(s, "not-linked", k)));
    }
    if let Some((l, m)) = all.leagues.iter().filter(|l| l.enabled).find_map(|l| Some((l, l.matchup.as_ref()?))) {
        body = body.child(hero(s, l, m, true, f));
    }
    done(body.child(leagues(s, all, f)).child(connections(s, all, k)))
}

pub fn source(l: &FantasyLeague) -> &'static str {
    if l.provider == "sleeper" { "Sleeper" } else { "ESPN" }
}

pub fn league_mark(sport: &str, size: f32) -> El {
    sport_league(sport).map_or_else(|| el().size(size, size), |l| images::league_logo(l, size))
}

/// The Viewer's Matchup, large (MatchupHero.tsx): it opens in full.
pub fn hero(s: &State, l: &FantasyLeague, m: &Matchup, name_league: bool, f: Frame) -> El {
    let k = f.k;
    let in_play = starters_in_play(s, m);
    let sport = sport_league(&m.sport).map_or("", |l| l.label());
    let from = format!("{} {sport}", source(l));
    let mut lead = row().gap(8.0).center_y().min_w(0.0).shrink();
    if in_play.0 > 0 {
        lead = lead.child(led_lit(8.0));
    }
    lead = lead.child(label(if name_league { format!("{} · {from}", l.name) } else { from }, k).truncate().shrink().min_w(0.0));
    let said = match &m.opponent {
        Some(o) => {
            format!("{}: {} {}, {} {}. Open the Matchup", l.name, m.mine.name, score_text(m, m.mine.score), o.name, score_text(m, o.score))
        }
        None => format!("{}: {}, bye week. Open the Matchup", l.name, m.mine.name),
    };
    let id = l.id.clone();
    panel(k)
        .key("matchup-hero")
        .role("button")
        .label(said)
        .focusable(true)
        .press_scale(0.99)
        .padding(16.0)
        .gap(14.0)
        .child(row().w_full().min_w(0.0).gap(8.0).justify_between().center_y().child(lead).child(label(period_label(m), k)))
        .child(scoreboard(m, true, Some(in_play), f.width < 350.0, None, k))
        .on_press(move |s: &mut State, tx: &mut Tx| league::show_own(s, &id, tx))
}

fn leagues(s: &State, all: &Fantasy, f: Frame) -> El {
    let k = f.k;
    let editing = s.phone.fantasy.editing && s.phone.ask.can_save(Service::Fantasy);
    let count = (!all.leagues.is_empty()).then(|| {
        let n = label(all.leagues.len().to_string(), k);
        if !s.phone.ask.can_save(Service::Fantasy) {
            return n;
        }
        let edit = nav::small_key("leagues-edit", if editing { "Done" } else { "Edit" }, k)
            .on_press(|s: &mut State| (s.phone.fantasy.editing, s.phone.fantasy.moving) = (!s.phone.fantasy.editing, None));
        row().gap(10.0).center_y().child(n).child(edit)
    });
    let c = col().key("leagues").w_full().min_w(0.0).gap(6.0).child(section_label("Your leagues", None, count, k));
    if all.leagues.is_empty() {
        return c.child(super::game::quiet("no-leagues", "No leagues yet.", k));
    }
    if editing {
        return c.child(edit_list(s, all, f));
    }
    let mut list = panel(k).key("league-list").role("list").label("Your leagues, in order");
    for (i, l) in all.leagues.iter().enumerate() {
        list = list.child(super::player::ruled(league_row(l, k), i + 1 == all.leagues.len(), k));
    }
    c.child(list)
}

/// The leagues to put in order, by the grip, and to hide or show (FantasyScreen.tsx `LeagueList`).
fn edit_list(s: &State, all: &Fantasy, f: Frame) -> El {
    let k = f.k;
    let n = all.leagues.len();
    let moving = s.phone.fantasy.moving.as_ref().filter(|m| all.leagues.get(m.from).is_some_and(|l| l.id == m.id));
    // As it would be, let go now; the one carried is under the finger, not in its place yet.
    let mut order: Vec<usize> = (0..n).collect();
    if let Some(m) = moving {
        let i = order.remove(m.from);
        order.insert(m.to(n), i);
    }
    let mut list = panel(k).key("league-edit").role("list").label("Your leagues, in order");
    for (at, i) in order.into_iter().enumerate() {
        let l = &all.leagues[i];
        let row = super::player::ruled(edit_row(l, i, n, f), at + 1 == n, k);
        let carried = moving.filter(|m| m.from == i);
        list = list.child(match carried {
            Some(m) => row
                .raise()
                .fill(k.surface)
                .radius(14.0)
                .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.22))
                .offset(0.0, m.dy - (at as f32 - i as f32) * EDIT_ROW)
                .offset_motion(rune::Anim::INSTANT),
            None => row,
        });
    }
    list
}

fn edit_row(l: &FantasyLeague, i: usize, n: usize, f: Frame) -> El {
    let k = f.k;
    let mut dots = col().gap(4.0);
    for _ in 0..3 {
        let dot = || el().size(3.5, 3.5).radius(1.75).fill(k.muted);
        dots = dots.child(row().gap(4.0).child(dot()).child(dot()));
    }
    let (id, zoom) = (l.id.clone(), f.zoom);
    let mut grip = row()
        .key(format!("grip-{}", l.id))
        .role("button")
        .label(format!("Move {}", l.name))
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(dots)
        .touch_drags_at_once()
        .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut Tx| {
            if d.phase == rune::Phase::Up {
                let Some(m) = s.phone.fantasy.moving.take() else { return };
                if !d.cancelled() {
                    put(s, m.from, m.to(n));
                }
                return;
            }
            let m = Moving { id: id.clone(), from: i, dy: d.dy / zoom };
            let to = m.to(n);
            let was = s.phone.fantasy.moving.replace(m).map_or(i, |m| m.to(n));
            if to != was {
                tx.haptic(rune::Haptic::Selection);
            }
        })
        .on_key(move |s: &mut State, e: &rune::KeyEvent, _| match e.key {
            rune::Key::Up if i > 0 => {
                put(s, i, i - 1);
                true
            }
            rune::Key::Down if i + 1 < n => {
                put(s, i, i + 1);
                true
            }
            _ => false,
        });
    if i > 0 {
        grip = grip.a11y_action("up", "Move up", move |s: &mut State, _| put(s, i, i - 1));
    }
    if i + 1 < n {
        grip = grip.a11y_action("down", "Move down", move |s: &mut State, _| put(s, i, i + 1));
    }
    let (id, on) = (l.id.clone(), l.enabled);
    let word = if on { "Hide" } else { "Show" };
    let toggle = row()
        .key(format!("show-{}", l.id))
        .role("button")
        .label(format!("{word} {}", l.name))
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .child(
            key_cap(row().h(36.0).px(12.0).center().radius(10.0), false, k)
                .child(text(word.to_uppercase()).font(LABEL_3XS_BOLD).color(if on { k.fg } else { k.muted })),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            ask::set_league(s, &id, Some(!on), None);
            tx.haptic(rune::Haptic::Selection);
        });
    let faded = if on { 1.0 } else { 0.5 };
    row()
        .key(format!("edit-{}", l.id))
        .w_full()
        .min_w(0.0)
        .h(EDIT_ROW)
        .pl(2.0)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .child(grip)
        .child(league_mark(&l.sport, 20.0).opacity(faded))
        .child(text(l.name.clone()).font(TEXT_SM_SEMI).color(k.fg).truncate().w(0.0).grow(1.0).min_w(0.0).opacity(faded))
        .child(toggle)
}

/// Move one league among them, and save the order.
fn put(s: &mut State, from: usize, to: usize) {
    let Some(all) = s.fantasy.ready() else { return };
    let mut ids: Vec<String> = all.leagues.iter().map(|l| l.id.clone()).collect();
    if from == to || from.max(to) >= ids.len() {
        return;
    }
    let id = ids.remove(from);
    ids.insert(to, id);
    ask::change_leagues(s, Patch { order: Some(ids), ..Patch::default() });
}

/// A league: it opens on its Matchup, or without one on the league.
fn league_row(l: &FantasyLeague, k: Sig) -> El {
    let record = l.matchup.as_ref().and_then(|m| m.mine.record.clone());
    let sleeper = (l.provider == "sleeper").then(|| "Sleeper".to_string());
    let (under, ink) = match &l.last_error {
        Some(e) => (e.clone(), k.negative),
        None => ([l.team_name.clone(), record, sleeper].into_iter().flatten().collect::<Vec<_>>().join(" · "), k.muted),
    };
    let id = l.id.clone();
    let mut said = format!("{}. {under}", l.name);
    if let Some(m) = l.matchup.as_ref().filter(|_| l.enabled) {
        said += &match &m.opponent {
            Some(o) => format!(". {} to {} against {}", score_text(m, m.mine.score), score_text(m, o.score), o.name),
            None => format!(". {}, bye week", score_text(m, m.mine.score)),
        };
    }
    let name = row().w(0.0).grow(1.0).min_w(0.0).min_h(60.0).py(8.0).gap(10.0).center_y().child(league_mark(&l.sport, 20.0)).child(
        col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(l.name.clone()).font(TEXT_SM_SEMI).color(k.fg).truncate().min_w(0.0))
            // What's wrong is said in full.
            .child(if l.last_error.is_some() { wrapping(under).font(TEXT_XS).color(ink) } else { label(under, k).truncate().min_w(0.0) }),
    );
    let r = row()
        .key(format!("league-{}", l.id))
        .role("button")
        .label(said)
        .focusable(true)
        .press_fill(k.well)
        .w_full()
        .min_w(0.0)
        .pl(14.0)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::League(id.clone()), tx));
    if !l.enabled {
        return r.child(name.opacity(0.5)).child(label("Hidden", k));
    }
    let r = r.child(name);
    match &l.matchup {
        Some(m) => r.child(league_score(m, k)),
        None => r.child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted)),
    }
}

/// "98.4 – 87.2", the leader's bold (the Viewer's lit), with ● ahead, ◐ level, ○ behind.
fn league_score(m: &Matchup, k: Sig) -> El {
    let theirs = m.opponent.as_ref();
    let ahead = theirs.map(|o| m.mine.score.total_cmp(&o.score));
    use std::cmp::Ordering::{Equal, Greater, Less};
    let (sm, bold) = (TEXT_SM.features("\"tnum\""), TEXT_SM_BOLD.features("\"tnum\""));
    let won = ahead == Some(Greater);
    let mut line = row().center_y().child(text(score_text(m, m.mine.score)).font(if won { bold } else { sm }).color(if won {
        k.live
    } else {
        k.fg.alpha(0.75)
    }));
    if let Some(o) = theirs {
        let lost = ahead == Some(Less);
        line = line
            .child(text(" – ").font(sm).color(k.muted))
            .child(text(score_text(m, o.score)).font(if lost { bold } else { sm }).color(if lost { k.fg } else { k.fg.alpha(0.75) }));
    }
    let versus = theirs.map_or("Bye".to_string(), |o| format!("vs {}", o.abbrev));
    let mut r = row().min_h(TOUCH).gap(8.0).center_y().child(col().items_end().gap(1.0).child(line).child(label(versus, k)));
    if let Some(o) = ahead {
        let glyph = match o {
            Greater => "●",
            Less => "○",
            Equal => "◐",
        };
        r = r.child(text(glyph).font(TEXT_XS).color(if o == Equal { k.muted } else { k.fg }));
    }
    r
}

/// What the leagues are read from. Connecting and leaving are the web's.
fn connections(s: &State, all: &Fantasy, k: Sig) -> El {
    let status = |status: &str, error: Option<&String>, at: Option<&String>| match (status, at) {
        ("error", _) => error.cloned().unwrap_or_else(|| "Last sync failed".into()),
        (_, Some(_)) => "Connected".into(),
        _ => "Syncing…".into(),
    };
    let espn = all.espn.as_ref().map(|c| (c.status == "ok", status(&c.status, c.last_error.as_ref(), c.synced_at.as_ref())));
    let sleeper = all
        .sleeper
        .as_ref()
        .map(|c| (c.status == "ok", format!("@{} · {}", c.username, status(&c.status, c.last_error.as_ref(), c.synced_at.as_ref()))));
    let one = |name: &str, c: Option<(bool, String)>| {
        let (light, said) = match c {
            Some((true, t)) => (el().size(8.0, 8.0).radius(4.0).fill(k.gain), t),
            Some((false, t)) => (el().size(8.0, 8.0).radius(4.0).fill(k.negative), t),
            None => (led_off(k), "Not connected".into()),
        };
        row().w_full().min_w(0.0).min_h(56.0).px(16.0).py(8.0).gap(12.0).center_y().child(light).child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name.to_string()).font(TEXT_SM_SEMI).color(k.fg))
                .child(wrapping(said).font(TEXT_XS).color(k.muted)),
        )
    };
    let site = format!("{}/fantasy", s.config.base);
    let manage = link_key("fantasy-manage", "Manage", "Manage your leagues and connections on the web", site, k);
    col()
        .key("connections")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(section_label("Connections", None, Some(manage), k))
        .child(panel(k).child(super::player::ruled(one("ESPN", espn), false, k)).child(one("Sleeper", sleeper)))
}

// ---------------------------------------------------------------- Who Has?

/// Who Has? comes up over the Timeline alone, once the screen has settled.
fn who_has_due(s: &mut State, tx: &mut Tx) -> bool {
    if s.phone.fantasy.who_has_up || !s.fx.who_has.showing() || s.query.is_none() {
        return false;
    }
    let since = s.phone.fantasy.who_has_at.get_or_insert_with(Instant::now).elapsed();
    if since < POP_AFTER {
        tx.wake_after(POP_AFTER - since);
        return false;
    }
    let p = &s.phone;
    if p.nav.can_pop() || p.account || p.live_list || s.view.catchup_open || p.predictions.portfolio || p.reacting.is_some() {
        return false;
    }
    s.phone.fantasy.who_has_up = true;
    true
}

/// The Player, the question and four teams; then who it was (WhoHas.tsx). Closing it unanswered
/// passes.
pub fn who_has(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let w = &s.fx.who_has;
    if !s.phone.fantasy.who_has_up || !w.showing() {
        return None;
    }
    let e = w.load.ready()?.encounter.as_ref()?;
    let (pick, answer) = match &w.state {
        WhoHasState::Answered { pick, answer } => (Some(*pick), Some(answer)),
        WhoHasState::Sending { pick } => (Some(*pick), None),
        _ => (None, None),
    };
    let still = pick.is_some();
    let mut body =
        col()
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .items_center()
            .child(
                row().w_full().center_y().child(text("Who has?").font(TITLE).color(k.fg).w(0.0).grow(1.0)).child(
                    nav::small_key("who-has-close", if answer.is_some() { "Done" } else { "Pass" }, k).on_press(State::close_who_has),
                ),
            )
            .child(fx::fantasy_avatar(&e.sport, &e.player, true, 72.0, k))
            .child(
                col()
                    .w_full()
                    .items_center()
                    .gap(3.0)
                    .child(centered(e.player.name.clone(), TextStyle::new(18.0, 700.0).lh(23.0), k.fg))
                    .child(text(fx::injury_news(&e.status).to_uppercase()).font(LABEL_3XS).color(k.negative)),
            )
            .child(centered(format!("Which team in {} has {}?", e.league_name, e.player.name), TEXT_SM, k.muted));
    let across = if f.width < 300.0 { 1 } else { 2 };
    let mut grid = col().key("who-has-options").role("group").label("Teams").w_full().gap(10.0);
    for run in e.options.chunks(across) {
        let mut r = row().w_full().gap(10.0);
        for o in run {
            let team = o.team_id;
            let owner = answer.is_some_and(|a| a.owner_team_id == team);
            let wrong = answer.is_some() && pick == Some(team) && !owner;
            let (glyph, said) = match (owner, wrong) {
                (true, _) => ("● ", ", has them"),
                (_, true) => ("○ ", ", your guess"),
                _ => ("", ""),
            };
            let quiet = (answer.is_some() && !owner) || (answer.is_none() && still && pick != Some(team));
            let b = row()
                .key(format!("who-has-{team}"))
                .role("button")
                .label(format!("{}{said}", o.name))
                .focusable(!still)
                .disabled(still)
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .min_h(56.0)
                .px(12.0)
                .py(8.0)
                .radius(12.0)
                .center()
                .press_scale(0.98);
            let b = if owner { b.fill(k.fg) } else { key_cap(b, false, k) };
            let ink = if owner {
                k.bg
            } else if quiet {
                k.muted
            } else {
                k.fg
            };
            let name = wrapping(format!("{glyph}{}", o.name)).font(TEXT_SM_SEMI).color(ink).align(rune::Align::Center);
            r = r.child(b.child(name).on_press(move |s: &mut State, tx: &mut Tx| {
                tx.haptic(rune::Haptic::Selection);
                s.pick_who_has(team);
            }));
        }
        if run.len() < across {
            r = r.child(el().w(0.0).grow(1.0));
        }
        grid = grid.child(r);
    }
    body = body.child(grid);
    body = match &w.state {
        WhoHasState::Asking { error: Some(why) } => {
            body.child(centered(why.clone(), TEXT_SM, k.negative).key("who-has-error").role("alert"))
        }
        WhoHasState::Sending { .. } => body.child(label("Checking…", k).key("who-has-sending").role("status")),
        WhoHasState::Answered { pick, answer } => {
            let owner = e.options.iter().find(|o| o.team_id == answer.owner_team_id).map_or("Another team", |o| o.name.as_str());
            let verdict = if *pick == answer.owner_team_id { "Right!".to_string() } else { format!("Not quite. {owner} has them.") };
            let said = format!("{verdict} You’re {} for {}.", answer.record.right, answer.record.answered);
            body.child(centered(said, TEXT_SM_SEMI, k.fg).key("who-has-result").role("status"))
        }
        _ => body,
    };
    Some(super::sheet("who-has-sheet", "Who has?", f, body, State::close_who_has))
}

fn centered(t: String, font: TextStyle, ink: rune::Color) -> El {
    wrapping(t).font(font).color(ink).align(rune::Align::Center).w_full()
}
