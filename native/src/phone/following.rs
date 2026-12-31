//! Who the Viewer follows (follows/FollowsScreen.tsx): the list, with Unfollow; the search for any Team or
//! Player; whole Leagues; and the first-run picker (FirstRunFollows.tsx) for someone who follows nothing.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use rune::tok::TextStyle;
use rune::{El, KeyboardDismissMode, ScrollSpec, TextEdit, Transition, Tx, col, el, icon, row, text};

use super::ask::{PhoneAsk, ask};
use super::game::quiet;
use super::nav::{self, Page};
use super::player::ruled;
use super::{Frame, TOUCH, icons, pick_tab, wide_key};
use crate::api::{Error, League, MeFollow, ViewerFollow};
use crate::app::act::follow_target;
use crate::app::{Auth, Load, State};
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

/// Typing stops this long before the search is asked (FollowsScreen.tsx `useDebounced`).
const TYPED: Duration = Duration::from_millis(250);
/// What the server searches for: 2 letters or more, 60 at most.
const LETTERS: std::ops::RangeInclusive<usize> = 2..=60;
/// Past this many Teams (college), a filter box helps.
const FILTER_FROM: usize = 40;
/// A League's Teams shown before "All".
const AT_FIRST: usize = 30;

#[derive(Default)]
pub struct Look {
    pub query: TextEdit,
    /// What's typed, and when it was last different.
    typed: (String, Option<Instant>),
    /// What was searched for, and its answer. The last one stays while the next is on its way.
    pub found: Option<(String, Load<Vec<MeFollow>>)>,
    asking: Option<String>,
    /// Unfollowed on this visit, and where in the list: they stay, to be followed again.
    gone: Vec<(usize, MeFollow)>,
    pub picker: Option<Picker>,
    /// Whether to ask them to follow someone has been settled for this sign-in.
    settled: bool,
    /// They're being asked, over the Games.
    pub asked: bool,
}

/// The first-run picker: Leagues, then Teams from them.
#[derive(Default)]
pub struct Picker {
    pub picked: Vec<League>,
    /// The second step: its Leagues in the Viewer's order, and their Teams.
    pub teams: Option<(Vec<League>, Load<Vec<MeFollow>>)>,
    pub filter: TextEdit,
    /// Leagues whose every Team is shown.
    all: HashSet<League>,
}

/// Its screen has opened: what the web may have changed is read.
pub fn opened(s: &mut State) {
    let l = &mut s.phone.following;
    (l.query, l.typed, l.found, l.asking) = Default::default();
    l.gone.clear();
    reread(s);
}

pub fn reread(s: &mut State) {
    s.reread_viewer();
}

fn searched(l: &Look) -> Option<String> {
    let q = l.query.text.trim().to_string();
    LETTERS.contains(&q.chars().count()).then_some(q)
}

pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    offer(s);
    if *s.phone.nav.top() != Page::Following {
        return false;
    }
    let l = &mut s.phone.following;
    let Some(q) = searched(l) else {
        l.typed = Default::default();
        l.asking = None;
        return l.found.take().is_some();
    };
    if l.typed.0 != q {
        l.typed = (q, Some(Instant::now()));
        tx.wake_after(TYPED);
        return false;
    }
    let Some(at) = l.typed.1 else { return false };
    let since = at.elapsed();
    if since < TYPED {
        tx.wake_after(TYPED - since);
        return false;
    }
    l.typed.1 = None;
    search(s, q);
    true
}

fn search(s: &mut State, q: String) {
    let l = &mut s.phone.following;
    if !l.found.as_ref().is_some_and(|(_, r)| r.ready().is_some()) {
        l.found = Some((q.clone(), Load::Loading));
    }
    l.asking = Some(q.clone());
    ask(s, PhoneAsk::Search(q));
}

/// The search's answer; one that isn't the last asked for is let go.
pub fn found(s: &mut State, q: &str, r: Result<Vec<MeFollow>, Error>) -> bool {
    let l = &mut s.phone.following;
    if l.asking.as_deref() != Some(q) {
        return false;
    }
    l.asking = None;
    l.found = Some((q.into(), r.map_or_else(|e| Load::Failed(e.user_message()), Load::Ready)));
    true
}

pub fn failed(s: &State) -> bool {
    matches!(&s.phone.following.found, Some((_, Load::Failed(_))))
}

pub fn retry(s: &mut State) {
    if let Some(q) = searched(&s.phone.following) {
        search(s, q);
    }
}

// ---------------------------------------------------------------- Follow

fn toggle(s: &mut State, f: &MeFollow) {
    let (kind, target) = follow_target(&f.follow);
    let at = s.account.follows.iter().position(|x| follow_target(&x.follow) == (kind, target.clone()));
    let l = &mut s.phone.following;
    if let Some(i) = at
        && !l.gone.iter().any(|(_, x)| follow_target(&x.follow) == (kind, target.clone()))
    {
        // Its place among those shown, which counts the ones already let go above it.
        let i = l.gone.iter().filter(|(g, _)| *g <= i).count() + i;
        l.gone.push((i, f.clone()));
        l.gone.sort_by_key(|(i, _)| *i);
    }
    s.toggle_entry(f);
}

fn follow_key(s: &State, f: &MeFollow, k: Sig) -> El {
    let (kind, target) = follow_target(&f.follow);
    let on = s.is_following(kind, &target);
    let mut cap = key_cap(row().h(36.0).px(12.0).gap(6.0).center().radius(18.0), on, k);
    if on {
        cap = cap.child(led_ink(k));
    }
    let f = f.clone();
    row()
        .key(format!("follow-{target}"))
        .role("button")
        .label(format!("{} {}", if on { "Unfollow" } else { "Follow" }, f.label))
        .checked(on)
        .focusable(true)
        .h(TOUCH)
        .center_y()
        .shrink_by(0.0)
        .child(cap.child(text(if on { "FOLLOWING" } else { "FOLLOW" }).font(LABEL_3XS_BOLD).color(k.fg)))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.haptic(rune::Haptic::Selection);
            toggle(s, &f);
        })
}

/// A League as something to follow.
fn whole(league: League) -> MeFollow {
    MeFollow {
        follow: ViewerFollow::League { league },
        label: league.label().into(),
        detail: None,
        league,
        logo_url: None,
        headshot_url: None,
    }
}

// ---------------------------------------------------------------- The screen

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let l = &s.phone.following;
    let title = text("Following").font(TITLE).color(k.fg);
    let field = search_field(&l.query, "follow-search", "Search Teams and Players", |s| &mut s.phone.following.query, k);
    let pinned = row().w_full().px(16.0).pb(8.0).child(field);
    let body = match &l.found {
        Some((q, r)) => results(s, q, r, l.asking.is_some(), k),
        None => everyone(s, k),
    };
    nav::screen("following", title, Some(pinned), body, f, |e| e.keyboard_dismiss_mode(KeyboardDismissMode::OnDrag))
}

fn search_field(of: &TextEdit, key: &'static str, name: &'static str, at: fn(&mut State) -> &mut TextEdit, k: Sig) -> El {
    let input = rune::text_input(of, TextStyle::new(16.0, 400.0))
        .key(key)
        .label(name)
        .single_line()
        .placeholder(name, k.muted)
        .color(k.fg)
        .w_full()
        .h(TOUCH)
        .pl(14.0)
        .pr(TOUCH)
        .py(11.0)
        .radius(12.0)
        .fill(k.well)
        .border(1.0, k.border)
        .on_edit(at)
        .on_submit(|_: &mut State, tx: &mut Tx| tx.blur());
    let mut r = el().w_full().h(TOUCH).child(input);
    if !of.text.is_empty() {
        r = r.child(
            el().key(format!("{key}-clear"))
                .role("button")
                .label("Clear")
                .focusable(true)
                .pin(None, Some(0.0), Some(0.0), None)
                .size(TOUCH, TOUCH)
                .center()
                .child(text("✕").font(TEXT_SM).color(k.muted))
                .on_press(move |s: &mut State| *at(s) = TextEdit::new("")),
        );
    }
    r
}

fn results(s: &State, q: &str, r: &Load<Vec<MeFollow>>, asking: bool, k: Sig) -> El {
    match r {
        Load::Ready(all) if all.is_empty() => quiet("no-matches", &format!("Nothing matches “{q}”."), k),
        Load::Ready(all) => col().child(entries(s, "found", "Results", all.iter(), k).w_full().opacity(if asking { 0.5 } else { 1.0 })),
        Load::Failed(why) => col().child(nav::trouble("search-error", "Couldn’t search.", why, retry, k)),
        _ => nav::waiting("results", &[240.0], k),
    }
}

/// Everyone followed, with those let go on this visit where they were, then the Leagues.
fn everyone(s: &State, k: Sig) -> El {
    let l = &s.phone.following;
    let gone = |f: &MeFollow| l.gone.iter().any(|(_, x)| follow_target(&x.follow) == follow_target(&f.follow));
    let mut all: Vec<&MeFollow> = s.account.follows.iter().filter(|f| !gone(f)).collect();
    for (i, f) in &l.gone {
        all.insert((*i).min(all.len()), f);
    }
    let n = s.account.follows.len();
    let count = (n > 0).then(|| label(n.to_string(), k));
    let list = if all.is_empty() {
        panel(k)
            .key("no-follows")
            .padding(16.0)
            .gap(6.0)
            .child(wrapping("Nothing followed yet").font(TITLE).color(k.fg))
            .child(row().child(nav::small_key("pick-teams", "Pick Teams", k).on_press(open_picker)))
    } else {
        entries(s, "follow-list", "Following", all.into_iter(), k)
    };
    // A college League is followed by Team, not whole.
    let order = s.account.leagues.as_ref().map_or(League::ALL.to_vec(), |l| l.order.clone());
    let leagues: Vec<MeFollow> = order.into_iter().filter(|x| !x.is_college()).map(whole).filter(|f| !all_has(s, l, f)).collect();
    let mut c = col()
        .w_full()
        .min_w(0.0)
        .gap(24.0)
        .child(col().w_full().min_w(0.0).gap(6.0).child(section_label("Following", None, count, k)).child(list));
    if !leagues.is_empty() {
        let rows = entries(s, "league-follows", "Leagues", leagues.iter(), k);
        c = c.child(col().w_full().min_w(0.0).gap(6.0).child(section_label("Leagues", None, None, k)).child(rows));
    }
    c
}

/// It's in the list above already.
fn all_has(s: &State, l: &Look, f: &MeFollow) -> bool {
    let t = follow_target(&f.follow);
    s.account.follows.iter().chain(l.gone.iter().map(|(_, x)| x)).any(|x| follow_target(&x.follow) == t)
}

fn entries<'a>(s: &State, key: &'static str, name: &str, of: impl Iterator<Item = &'a MeFollow>, k: Sig) -> El {
    let of: Vec<&MeFollow> = of.collect();
    let n = of.len();
    let rows = of.into_iter().enumerate().map(|(i, f)| ruled(entry(s, f, k), i + 1 == n, k));
    panel(k).key(key).role("list").label(name.to_string()).clip_rounded(18.0).children(rows)
}

fn entry(s: &State, f: &MeFollow, k: Sig) -> El {
    let mut c =
        col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(text(f.label.clone()).font(TEXT_SM_SEMI).color(k.fg).truncate().min_w(0.0));
    if !matches!(f.follow, ViewerFollow::League { .. }) {
        let under = f.detail.clone().unwrap_or_else(|| f.league.label().into());
        c = c.child(
            row()
                .min_w(0.0)
                .gap(5.0)
                .center_y()
                .child(images::league_logo(f.league, 13.0))
                .child(label(under, k).truncate().shrink().min_w(0.0)),
        );
    }
    let who = row().w(0.0).grow(1.0).min_w(0.0).min_h(60.0).py(8.0).gap(10.0).center_y().child(images::follow_mark(f, 32.0, k)).child(c);
    let page = match &f.follow {
        ViewerFollow::Player { player_id } => Some(Page::Player(player_id.clone())),
        ViewerFollow::Team { team_id } => Some(Page::Team(team_id.clone())),
        ViewerFollow::League { .. } => None,
    };
    let (_, target) = follow_target(&f.follow);
    let who = match page {
        Some(page) => who
            .key(format!("open-{target}"))
            .role("button")
            .label(format!("{}, {}", f.label, f.league.label()))
            .focusable(true)
            .press_fill(k.well)
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, page.clone(), tx)),
        None => who,
    };
    row().w_full().min_w(0.0).pl(14.0).pr(10.0).gap(8.0).center_y().child(who).child(follow_key(s, f, k))
}

/// Following's own way in, on its Timeline: a few of them, and Edit.
pub fn way_in(s: &State, k: Sig) -> El {
    nav::small_key("edit-following", "Edit", k)
        .label(format!("Edit who you follow, {}", s.account.follows.len()))
        .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::Following, tx))
}

// ---------------------------------------------------------------- The first-run picker

/// Someone who follows nothing is asked to, over every Game, until they answer. Following anyone, here or on the web, puts it behind them;
/// so does Skip, on this phone (the web keeps its own Skip to itself).
fn offer(s: &mut State) {
    if s.phone.following.settled || s.query.is_none() || !matches!(s.auth, Auth::SignedIn { .. }) {
        return;
    }
    s.phone.following.settled = true;
    if s.account.follows.is_empty() && crate::prefs::load().picker_done != s.phone.moves.viewer {
        s.phone.following.asked = true;
    }
}

/// The asking: over the Games, which are there to look at first.
pub fn prompt(s: &State, k: Sig) -> Option<El> {
    if !s.phone.following.asked || !s.account.follows.is_empty() || s.scope != "all" {
        return None;
    }
    Some(
        panel(k).key("follow-prompt").padding(16.0).gap(6.0).child(wrapping("Follow your teams").font(TITLE).color(k.fg)).child(
            row()
                .gap(10.0)
                .child(nav::small_key("prompt-pick", "Pick Teams", k).on_press(open_picker))
                .child(nav::small_key("prompt-skip", "Not now", k).on_press(done)),
        ),
    )
}

fn done(s: &mut State) {
    s.phone.following.picker = None;
    s.phone.following.asked = false;
    let who = s.phone.moves.viewer.clone();
    crate::prefs::update(|p| p.picker_done = who);
}

pub fn open_picker(s: &mut State) {
    s.phone.following.picker = Some(Picker::default());
}

/// Its Teams have come.
pub fn teams(s: &mut State, leagues: &[League], r: Result<Vec<MeFollow>, Error>) -> bool {
    let Some((of, load)) = s.phone.following.picker.as_mut().and_then(|p| p.teams.as_mut()) else { return false };
    if of != leagues {
        return false;
    }
    *load = r.map_or_else(|e| Load::Failed(e.user_message()), Load::Ready);
    true
}

/// The Leagues picked, in the Viewer's own order, whatever order they were tapped in.
fn next(s: &mut State) {
    let order = shown_leagues(s);
    let Some(p) = &mut s.phone.following.picker else { return };
    let leagues: Vec<League> = order.into_iter().filter(|l| p.picked.contains(l)).collect();
    if leagues.is_empty() {
        return;
    }
    p.filter = TextEdit::new("");
    p.teams = Some((leagues.clone(), Load::Loading));
    ask(s, PhoneAsk::Teams(leagues));
}

fn shown_leagues(s: &State) -> Vec<League> {
    match &s.account.leagues {
        Some(l) => l.order.iter().copied().filter(|x| !l.hidden.contains(x)).collect(),
        None => League::ALL.to_vec(),
    }
}

/// Over everything, until it's finished or skipped.
pub fn picker(s: &State, f: Frame) -> Option<El> {
    let p = s.phone.following.picker.as_ref()?;
    let k = f.k;
    let teams = p.teams.is_some();
    let skip = nav::small_key("picker-skip", if s.account.follows.is_empty() { "Skip" } else { "Close" }, k).on_press(done);
    let head =
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(label(if teams { "2 of 2" } else { "1 of 2" }, k)).child(
                wrapping(if teams { "Pick your Teams" } else { "Which Leagues do you watch?" }).font(TITLE).color(k.fg).role("heading"),
            ))
            .child(skip);
    let mut top = col().w_full().px(16.0).pt(f.top + 8.0).pb(12.0).gap(12.0).child(head);
    let body = match &p.teams {
        None => leagues_step(s, p, f),
        Some((leagues, load)) => {
            if load.ready().is_some_and(|t| t.len() > FILTER_FROM) {
                top = top.child(search_field(&p.filter, "team-filter", "Find a Team", filter, k));
            }
            teams_step(s, p, leagues, load, f)
        }
    };
    let n = s.account.follows.len();
    let ready = if teams { n > 0 } else { !p.picked.is_empty() };
    let (key, name): (&'static str, String) = match (teams, n) {
        (false, _) => ("picker-next", "Next".into()),
        (true, 0) => ("picker-done", "Done".into()),
        (true, n) => ("picker-done", format!("Done · {n}")),
    };
    let forward = wide_key(key, &name, true, k).w(0.0).grow(2.0);
    let forward = if ready {
        forward.on_press(move |s: &mut State, tx: &mut Tx| {
            if !teams {
                return next(s);
            }
            done(s);
            pick_tab(s, "following", tx);
        })
    } else {
        forward.disabled(true).focusable(false).opacity(0.4)
    };
    let mut foot =
        row().w_full().px(16.0).pt(12.0).pb(f.bottom.max(f.keyboard) + 12.0).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], k.border);
    if teams {
        foot = foot.child(wide_key("picker-back", "Back", false, k).w(0.0).grow(1.0).on_press(|s: &mut State| {
            if let Some(p) = &mut s.phone.following.picker {
                p.teams = None;
            }
        }));
    }
    let feed = col()
        .key(if teams { "picker-teams" } else { "picker-leagues" })
        .w_full()
        .h(0.0)
        .grow(1.0)
        .min_h(0.0)
        .child(body.px(16.0).pt(4.0).pb(24.0))
        .scroll(ScrollSpec::default())
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .scroll_edge_fade(24.0);
    Some(
        col()
            .key("picker")
            .role("dialog")
            .label("Pick who to follow")
            // What's under it isn't pressed or read through it.
            .modal(false, done)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .raise()
            .fill(k.bg)
            .transition(Transition::offset(0.0, 60.0))
            .child(top)
            .child(feed)
            .child(foot.child(forward)),
    )
}

fn filter(s: &mut State) -> &mut TextEdit {
    match &mut s.phone.following.picker {
        Some(p) => &mut p.filter,
        // The field goes with the picker.
        None => &mut s.phone.following.query,
    }
}

fn leagues_step(s: &State, p: &Picker, f: Frame) -> El {
    let tiles = shown_leagues(s).into_iter().map(|league| {
        let on = p.picked.contains(&league);
        tile(format!("pick-{}", league.slug()), league.label(), images::league_logo(league, 32.0), on, f).on_press(
            move |s: &mut State, tx: &mut Tx| {
                tx.haptic(rune::Haptic::Selection);
                if let Some(p) = &mut s.phone.following.picker {
                    match on {
                        true => p.picked.retain(|l| *l != league),
                        false => p.picked.push(league),
                    }
                }
            },
        )
    });
    grid(tiles.collect(), f)
}

fn teams_step(s: &State, p: &Picker, leagues: &[League], load: &Load<Vec<MeFollow>>, f: Frame) -> El {
    let k = f.k;
    let all = match load {
        Load::Ready(all) => all,
        Load::Failed(why) => return col().w_full().child(nav::trouble("teams-error", "Couldn’t load Teams.", why, next, k)),
        _ => return col().w_full().child(nav::waiting("Teams", &[300.0, 300.0], k)),
    };
    let q = p.filter.text.trim().to_lowercase();
    let has = |t: &&MeFollow| {
        q.is_empty() || t.label.to_lowercase().contains(&q) || t.detail.as_ref().is_some_and(|d| d.to_lowercase().contains(&q))
    };
    let mut c = col().w_full().min_w(0.0).gap(20.0);
    for &league in leagues {
        let of: Vec<&MeFollow> = all.iter().filter(|t| t.league == league).filter(has).collect();
        let every =
            (!league.is_college()).then(|| row().gap(8.0).center_y().child(label("Every Game", k)).child(follow_key(s, &whole(league), k)));
        let mut part =
            col().key(format!("teams-{}", league.slug())).w_full().min_w(0.0).gap(8.0).child(section_label(league.label(), None, every, k));
        if of.is_empty() {
            part = part.child(quiet("no-teams", if q.is_empty() { "No Teams yet." } else { "No Teams match." }, k));
        }
        let n = of.len();
        let cut = n > FILTER_FROM && !p.all.contains(&league);
        let tiles = of.into_iter().take(if cut { AT_FIRST } else { n }).map(|t| {
            let (kind, target) = follow_target(&t.follow);
            let on = s.is_following(kind, &target);
            let entry = t.clone();
            tile(format!("pick-{target}"), &t.label, images::follow_mark(t, 32.0, k), on, f).on_press(move |s: &mut State, tx: &mut Tx| {
                tx.haptic(rune::Haptic::Selection);
                s.toggle_entry(&entry);
            })
        });
        part = part.child(grid(tiles.collect(), f));
        if cut {
            part = part.child(row().w_full().center().child(nav::small_key("all-teams", &format!("All {n}"), k).on_press(
                move |s: &mut State| {
                    if let Some(p) = &mut s.phone.following.picker {
                        p.all.insert(league);
                    }
                },
            )));
        }
        c = c.child(part);
    }
    c
}

/// Three across, two with large text on a small phone.
fn grid(tiles: Vec<El>, f: Frame) -> El {
    let across = if (f.width - 32.0 - 16.0) / 3.0 >= 92.0 { 3 } else { 2 };
    let mut c = col().w_full().min_w(0.0).gap(8.0);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let mut r = row().w_full().min_w(0.0).gap(8.0);
        for _ in 0..across {
            r = r.child(tiles.next().unwrap_or_else(|| el().w(0.0).grow(1.0).px(6.0)));
        }
        c = c.child(r);
    }
    c
}

/// A League or Team to pick: its mark over its name, ticked when picked.
fn tile(key: String, name: &str, mark: El, on: bool, f: Frame) -> El {
    let k = f.k;
    let cap = key_cap(col().w(0.0).grow(1.0).min_w(0.0).h(96.0).px(6.0).gap(7.0).center().radius(14.0), on, k);
    let face = TextStyle::new(12.0, if on { 700.0 } else { 500.0 }).lh(15.0);
    let mut t = cap
        .key(key)
        .role("button")
        .label(name.to_string())
        .checked(on)
        .focusable(true)
        .child(mark)
        .child(text(name.to_string()).font(face).color(k.fg).wrap().max_lines(2).align(rune::Align::Center).w_full().min_w(0.0));
    if on {
        t = t.child(el().pin(None, Some(7.0), Some(7.0), None).child(icon(&icons::CHECK, 14.0).color(k.fg)));
    }
    t
}

// ---------------------------------------------------------------- The demo's

/// The one of them with this id.
pub fn demo_named(target: &str) -> Option<MeFollow> {
    let whole = League::ALL.into_iter().map(whole);
    demo(&League::ALL, " ").into_iter().chain(whole).find(|f| follow_target(&f.follow).1 == target)
}

/// The demo's Teams and a few Players in these Leagues, whose names have `q` in them.
pub fn demo(leagues: &[League], q: &str) -> Vec<MeFollow> {
    const TEAMS: [(League, &str, &str); 34] = [
        (League::Nfl, "DAL", "Dallas Cowboys"),
        (League::Nfl, "DET", "Detroit Lions"),
        (League::Nfl, "KC", "Kansas City Chiefs"),
        (League::Nfl, "BUF", "Buffalo Bills"),
        (League::Nfl, "PHI", "Philadelphia Eagles"),
        (League::Nfl, "SF", "San Francisco 49ers"),
        (League::Nfl, "TB", "Tampa Bay Buccaneers"),
        (League::Nba, "BOS", "Boston Celtics"),
        (League::Nba, "DEN", "Denver Nuggets"),
        (League::Nba, "LAL", "Los Angeles Lakers"),
        (League::Nba, "MIN", "Minnesota Timberwolves"),
        (League::Nba, "NYK", "New York Knicks"),
        (League::Nba, "OKC", "Oklahoma City Thunder"),
        (League::Nba, "PHI", "Philadelphia 76ers"),
        (League::Nba, "POR", "Portland Trail Blazers"),
        (League::Mlb, "BOS", "Boston Red Sox"),
        (League::Mlb, "LAD", "Los Angeles Dodgers"),
        (League::Mlb, "NYY", "New York Yankees"),
        (League::Mlb, "PHI", "Philadelphia Phillies"),
        (League::Mlb, "SF", "San Francisco Giants"),
        (League::Nhl, "COL", "Colorado Avalanche"),
        (League::Nhl, "MTL", "Montreal Canadiens"),
        (League::Nhl, "TOR", "Toronto Maple Leafs"),
        (League::Nhl, "VGK", "Vegas Golden Knights"),
        (League::Cfb, "UGA", "Georgia Bulldogs"),
        (League::Cfb, "IND", "Indiana Hoosiers"),
        (League::Cfb, "OSU", "Ohio State Buckeyes"),
        (League::Cfb, "ORE", "Oregon Ducks"),
        (League::Cfb, "TEX", "Texas Longhorns"),
        (League::Cbb, "DUKE", "Duke Blue Devils"),
        (League::Cbb, "KU", "Kansas Jayhawks"),
        (League::Cbb, "LBSU", "Long Beach State Beach"),
        (League::Cbb, "SJU", "St. John’s Red Storm"),
        (League::Cbb, "CONN", "UConn Huskies"),
    ];
    const PLAYERS: [(League, &str, &str, &str); 6] = [
        (League::Mlb, "Aaron Judge", "NYY", "RF"),
        (League::Nba, "Jalen Brunson", "NYK", "PG"),
        (League::Nba, "Shai Gilgeous-Alexander", "OKC", "PG"),
        (League::Nfl, "Jalen Hurts", "PHI", "QB"),
        (League::Nfl, "Josh Allen", "BUF", "QB"),
        (League::Nhl, "Nathan MacKinnon", "COL", "C"),
    ];
    let q = q.to_lowercase();
    let entry = |follow, label: &str, detail: String, league, abbr: &str| MeFollow {
        follow,
        label: label.into(),
        detail: Some(detail),
        league,
        logo_url: crate::demo::logo_url(league, abbr),
        headshot_url: None,
    };
    let has = |league: League, words: &str| leagues.contains(&league) && words.to_lowercase().contains(&q);
    let teams = TEAMS.iter().filter(|(l, a, n)| has(*l, &format!("{n} {a}"))).map(|(l, a, n)| {
        let team_id = format!("tm_{}_{}", l.slug(), a.to_lowercase());
        entry(ViewerFollow::Team { team_id }, n, a.to_string(), *l, a)
    });
    let who = PLAYERS.iter().filter(|(l, n, ..)| !q.is_empty() && has(*l, n)).map(|(l, n, a, at)| {
        let player_id = format!("pl_{}", n.to_lowercase().replace([' ', '-'], "_"));
        entry(ViewerFollow::Player { player_id }, n, format!("{a} · {at}"), *l, a)
    });
    let mut all: Vec<MeFollow> = teams.collect();
    all.sort_by(|a, b| a.label.cmp(&b.label));
    all.extend(who);
    all
}
