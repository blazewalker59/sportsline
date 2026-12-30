//! What the Lineup looks like. A place that can be moved is a raised key; a locked one is cut into
//! the panel with a padlock. With someone picked up, only where they can go stays lit.

use rune::tok::TextStyle;
use rune::{El, Spring, Transition, Tx, col, icon, row, text};

use super::super::fantasy::source;
use super::super::nav::{self, Page, small_key};
use super::super::player::ruled;
use super::super::{Frame, TOUCH, icons, league};
use super::board::{Period, look_only};
use super::{Board, Held, Kind, Man, Row, Stage, Tab, again, go_on, sent, show, shown, tap};
use crate::api::accounts::FantasyLeague;
use crate::app::{Load, State};
use crate::ui::matchup::{
    ON_COURT, floor_bar, floor_tint, game_state, injury_abbrev, injury_color, injury_label, lineup_avatar, pts, short_name, sports_today,
};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// The days that can be set from here, counting today.
const DAYS: i64 = 14;
const SLIDE: Spring = Spring::new(0.42, 0.0);

pub fn view(s: &State, l: &FantasyLeague, body: El, f: Frame) -> El {
    let k = f.k;
    let wait = |body: El| body.child(nav::waiting("your roster", &[64.0, 420.0], k));
    let none = Tab::default();
    let t = s.phone.lineups.leagues.get(&l.id).unwrap_or(&none);
    let absent = l.provider != "espn" || t.absent;
    let days = if absent { None } else { days(l, t, k) };
    let b = if absent {
        let Some(b) = look_only(l) else { return body.child(super::super::game::quiet("no-lineups", "No Lineups yet.", k)) };
        b
    } else {
        match (t.boards.get(&t.period), shown(s, &l.id)) {
            (_, Some(b)) => b,
            (Some(Load::Failed(why)), _) => {
                let retry: fn(&mut State) = |s| {
                    if let nav::Page::League(id) = s.phone.nav.top().clone() {
                        again(s, &id);
                    }
                };
                return body.children(days).child(nav::trouble("roster-error", "Couldn’t load your roster.", why, retry, k));
            }
            _ => return wait(body.children(days)),
        }
    };
    let r = Rows { s, l, t, b: &b, sent: sent(s, &l.id), f };
    let body = body.gap(14.0).children(days);
    // A day comes in from its own side of the last one.
    let mut page = col().key(format!("roster-{}", t.period)).w_full().min_w(0.0).gap(14.0);
    page = page.transition(Transition::offset(if t.later { f.width } else { -f.width }, 0.0)).transition_motion(SLIDE, SLIDE);
    let day = b.periods.name(&b.period);
    let day = wrapping(day).key("roster-date").role("heading").font(TextStyle::new(17.0, 650.0)).color(k.fg);
    let quick = super::quick_view::key(s, l, &b, k);
    if !b.weekly() || quick.is_some() {
        page = page.child(row().w_full().min_w(0.0).gap(10.0).center_y().child(day.w(0.0).grow(1.0)).children(quick));
    }
    page = page.children(figures(&b, f));
    page = page.children(r.sent.and_then(|h| checking(h, t, l, k)));
    let off = (!absent).then(|| super::super::moves::switched_off(s, &l.id, k)).flatten();
    page = match (off, b.read_only_reason.as_deref().filter(|_| !b.editable)) {
        (Some(off), _) => page.child(off),
        (_, Some("season_over")) => page.child(read_only("Season over", k)),
        (_, Some("team_locked")) => page.child(read_only("ESPN has locked your team", k)),
        _ => page,
    };
    for (kind, name) in [(Kind::Starter, "Starters"), (Kind::Bench, "Bench"), (Kind::Ir, "IR")] {
        let key = kind.key();
        // Room on the bench is a place to go only while someone's picked up.
        let room = b.open_bench().filter(|p| kind == Kind::Bench && r.lit(p));
        let places: Vec<&Row> = b.of(kind).into_iter().chain(&room).collect();
        if places.is_empty() {
            continue;
        }
        let n = places.len();
        let rows: Vec<El> = places.iter().enumerate().map(|(i, p)| ruled(r.place(key, i, p), i + 1 == n, k)).collect();
        let list = panel(k).key(format!("roster-{key}")).role("list").label(name).clip_rounded(18.0).children(rows);
        page = page.child(col().w_full().min_w(0.0).gap(6.0).child(section_label(name, None, None, k)).child(list));
    }
    body.child(page)
}

fn read_only(what: &str, k: Sig) -> El {
    wrapping(what.to_string()).key("roster-read-only").role("status").font(TEXT_SM_SEMI).color(k.fg)
}

/// The days that can be set, today first; for a week's Lineup, only once it's another week's.
fn days(l: &FantasyLeague, t: &Tab, k: Sig) -> Option<El> {
    let p = t.boards.values().filter_map(|b| b.ready()).map(|b| &b.periods).max_by_key(|p| p.current.id)?;
    let weekly = p.unit == "week";
    if weekly && t.period == p.current.id {
        return None;
    }
    let mut keys = row().key("roster-days").role("tablist").label(if weekly { "Week" } else { "Day" }).gap(2.0).padding(4.0);
    let ahead = t.period - p.current.id;
    // Days without dates can't be told apart past tomorrow.
    let many = match p.current.date {
        _ if weekly => ahead + 1,
        Some(_) => DAYS,
        None => 2,
    };
    let past = (!weekly && p.current.date.is_none() && ahead >= many).then_some(ahead);
    for n in (0..many.min(p.last.id - p.current.id + 1)).chain(past) {
        let at = Period { id: p.current.id + n, date: p.current.date.map(|d| d + chrono::Duration::days(n)) };
        let (id, on) = (at.id, at.id == t.period);
        let name = p.short(&at);
        let ink = segment_ink(on, k);
        let league = l.id.clone();
        keys = keys.child(
            segment(col(), on, k)
                .key(format!("roster-day-{id}"))
                .role("tab")
                .label(at.date.filter(|_| n > 0).map_or(name.clone(), |d| d.format("%A, %B %-d").to_string()))
                .checked(on)
                .focusable(true)
                .shrink_by(0.0)
                .h(TOUCH)
                .px(12.0)
                .center()
                .gap(1.0)
                .radius(20.0)
                .child(text(name.to_uppercase()).font(LABEL_3XS_BOLD).color(ink))
                .children(at.date.map(|d| text(d.format("%b %-d").to_string()).font(LABEL_3XS).color(ink)))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    show(s, &league, id);
                    tx.haptic(rune::Haptic::Selection);
                }),
        );
    }
    let keys = keys.scroll_x().scroll_edge_fade(super::super::FADE).w(0.0).grow(1.0);
    Some(well(row().w_full().min_w(0.0), k).radius(24.0).clip_rounded(24.0).child(keys))
}

fn total(name: &str, t: String, k: Sig) -> El {
    col()
        .role("group")
        .label(format!("{name}, {t}"))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label(name, k))
        .child(text(t).font(TextStyle::new(20.0, 700.0).features("\"tnum\"")).color(k.fg))
}

/// What the Starters have and should score; and by the day, how many on the roster have a Game, beside
/// how many starting places have someone who plays. The day itself is the heading over it.
fn figures(b: &Board, f: Frame) -> Option<El> {
    let k = f.k;
    let (have, should) = b.totals();
    let pair = || row().w_full().min_w(0.0).gap(12.0);
    let with = |e: El, bar: El| col().w_full().min_w(0.0).gap(8.0).child(e).child(bar);
    let of = |share: f64, parts: Option<usize>| match parts {
        Some(n) => ink_meter(share, n, k),
        None => slim_bar(share, None, 4.0, k),
    };
    let scores = should.map(|x| {
        with(pair().child(total("Points", pts(Some(have)), k)).child(total("Projected", pts(Some(x)), k)), of(have / x.max(1.0), None))
    });
    // Nothing's said of who plays without the schedule.
    let games = b.with_a_game().filter(|_| !b.weekly() || should.is_none()).map(|n| {
        let men = format!("{n} player{}", if n == 1 { "" } else { "s" });
        let starts = format!("{} of {}", b.playing(), b.of(Kind::Starter).len());
        let all = b.of(Kind::Starter).len();
        with(
            pair().child(total(if f.width < 340.0 { "Playing" } else { "Starters playing" }, starts, k)).child(total(
                "With a game",
                men,
                k,
            )),
            of(b.playing() as f64 / all.max(1) as f64, Some(all)),
        )
    });
    let rows: Vec<El> = scores.into_iter().chain(games).collect();
    let well = well(col(), k).key("roster-figures").w_full().min_w(0.0).gap(10.0).px(14.0).py(10.0).radius(18.0);
    (!rows.is_empty()).then(|| well.children(rows))
}

/// ESPN hasn't said: nothing else can be moved until its rosters have.
fn checking(h: &Held, t: &Tab, l: &FantasyLeague, k: Sig) -> Option<El> {
    if h.stage != Stage::Checking {
        return None;
    }
    // Its rows say who, on its own day.
    let who = (h.kept.period != t.period).then(|| wrapping(h.kept.who.clone()).font(TEXT_XS).color(k.muted));
    Some(
        well(col(), k)
            .key("roster-checking")
            .role("status")
            .w_full()
            .padding(14.0)
            .gap(3.0)
            .radius(18.0)
            .child(wrapping(format!("No answer from {}", source(l))).font(TEXT_SM_SEMI).color(k.fg))
            .children(who),
    )
}

/// "No game" on a Starter: red enough to find, and quieter than Out.
fn quiet_red(k: Sig) -> rune::Color {
    readable(srgb_mix(k.muted, k.negative, 0.5), k.surface)
}

struct Rows<'a> {
    s: &'a State,
    l: &'a FantasyLeague,
    t: &'a Tab,
    b: &'a Board,
    sent: Option<&'a Held>,
    f: Frame,
}

/// A Player's Game: whose it is and against whom, how it stands, and whether it's on.
struct Match {
    what: String,
    status: String,
    live: bool,
    /// It has been played, or is over.
    over: bool,
    on_court: bool,
}

impl Rows<'_> {
    /// What's picked up can go here.
    fn lit(&self, p: &Row) -> bool {
        self.sent.is_none() && self.t.pick.as_ref().is_some_and(|x| self.b.change(x, &p.pick()).is_some())
    }

    fn game(&self, m: &Man) -> Option<Match> {
        let team = m.p.team_abbrev.clone().unwrap_or_default();
        let today = sports_today(self.s);
        // The demo's Games are all on its own today.
        let on = self.b.period.id - self.b.periods.current.id;
        // A later week, or a later day that has no date, has nothing on yet.
        let day = match self.b.period.date {
            _ if self.s.is_demo() => Some(today + chrono::Duration::days(on)),
            Some(d) => Some(d),
            None => (on == 0).then_some(today),
        };
        let on_now = day.and_then(|d| game_state(self.s, &self.l.sport, &m.p, Some(d)));
        if let Some(g) = on_now.filter(|g| !g.upcoming) {
            let score = &g.game.score;
            let (us, them) = if g.home { (score.home, score.away) } else { (score.away, score.home) };
            let other = if g.home { &g.game.away_team } else { &g.game.home_team };
            let what = format!("{team} {}–{} {}", crate::ui::format::num(us), crate::ui::format::num(them), other.abbreviation);
            return Some(Match { what, status: g.status(), live: g.live, over: !g.live, on_court: g.on_court() });
        }
        let games = m.games.as_ref()?;
        let g = games.first()?;
        let at = chrono::DateTime::from_timestamp_millis(g.starts_at)?.with_timezone(&chrono::Local);
        let status = match (m.locked(), g.tbd) {
            (true, _) => "Started".to_string(),
            (_, true) => "TBD".to_string(),
            _ if self.b.weekly() => at.format("%a %-I:%M %p").to_string(),
            _ => at.format("%-I:%M %p").to_string(),
        };
        let more = if games.len() > 1 { " (2)" } else { "" };
        let what = g.opponent.as_ref().map(|o| format!("{team} {} {o}{more}", if g.home { "vs" } else { "@" }).trim_start().to_string());
        Some(Match { what: what.unwrap_or(team), status, live: false, over: false, on_court: false })
    }

    /// On the bench by the day, with a Game still to come: worth a look. In football nearly all have one.
    fn could_start(&self, m: &Man, p: &Row) -> bool {
        p.kind == Kind::Bench && !self.b.weekly() && m.could_start() && self.game(m).is_some_and(|g| !g.live && !g.over)
    }

    fn place(&self, list: &str, i: usize, p: &Row) -> El {
        let (k, b) = (self.f.k, self.b);
        let man = p.player.as_ref();
        let picked = self.t.pick.as_ref() == Some(&p.pick());
        let lit = self.lit(p);
        let locked = man.is_some_and(|m| m.locked());
        let movable = b.editable && !locked;

        let waits = self.t.waits.as_ref().filter(|c| man.is_some_and(|m| c.moves.iter().any(|x| x.man == m.id())));
        let middle = match man {
            Some(m) => self.who(m, p),
            None => {
                let ink = if movable && p.kind == Kind::Starter { k.negative } else { k.muted };
                col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(text("Empty").font(TextStyle::new(15.0, 600.0)).color(ink))
            }
        };
        let end = match man {
            Some(m) => Some(self.figure(m)),
            None if p.kind == Kind::Starter && self.t.pick.is_none() && b.editable => {
                let (id, slot) = (self.l.id.clone(), p.slot.clone());
                Some(
                    small_key("roster-find", "Find", k)
                        .key(format!("roster-find-{i}"))
                        .label(format!("Find a {}", p.slot))
                        .on_press(move |s: &mut State, tx: &mut Tx| league::find_for(s, &id, &slot, tx)),
                )
            }
            None => None,
        };
        let small = self.f.width < 390.0;
        let face = if small { 32.0 } else { 36.0 };
        let line = row()
            .w_full()
            .min_w(0.0)
            .min_h(60.0)
            .gap(if small { 7.0 } else { 10.0 })
            .px(if small { 8.0 } else { 10.0 })
            .py(7.0)
            .center_y()
            .child(self.chip(p, locked, movable, picked, lit || waits.is_some()))
            .child(man.map_or_else(|| col().w(face).shrink_by(0.0), |m| lineup_avatar(&self.l.sport, &m.p, face, k)))
            .child(middle)
            .children(end);
        // As the MATCHUP's rows are.
        let on_court = !picked && waits.is_none() && man.and_then(|m| self.game(m)).is_some_and(|g| g.on_court);
        let tint = if picked || locked || waits.is_some() { k.well } else { k.surface.alpha(0.0) };
        // Everything that isn't a place to go steps back.
        let away = match &self.t.waits {
            Some(_) => waits.is_none(),
            None => self.t.pick.is_some() && self.sent.is_none() && !picked && !lit,
        };
        let mut item = col()
            .key(man.map_or_else(|| format!("{list}-empty-{i}"), |m| format!("man-{}", m.id())))
            .role("button")
            .label(self.said(p, picked, lit, waits.is_some()))
            .checked(picked)
            .focusable(true)
            .w_full()
            .min_w(0.0)
            .fill(tint)
            .opacity(if away { 0.35 } else { 1.0 })
            .press_fill(k.well)
            .child(line);
        if on_court {
            item = floor_bar(floor_tint(item, k), false);
        }
        if picked && let Some(m) = man {
            item = item.children(self.more(m));
        }
        // Under the one who was picked up: the only key there is.
        if let (Some(c), Some(m)) = (waits, man)
            && c.moves[0].man == m.id()
        {
            let id = self.l.id.clone();
            let when = self
                .t
                .moved
                .as_ref()
                .map(|l| l.now_effect(b.periods.counts()))
                .or_else(|| b.lands(c).map(|l| l.effect(b.periods.counts())))
                .unwrap_or_default();
            // The month and its day stay on one line.
            let drawn = match when.rsplit_once(' ') {
                Some((a, day)) => format!("{a}\u{a0}{day}"),
                None => when.clone(),
            };
            let ink = if self.t.moved.is_some() { k.negative } else { k.fg };
            let key = row()
                .key("roster-move")
                .role("button")
                .label(format!("Move {}. {when}", m.p.name))
                .focusable(true)
                .shrink_by(0.0)
                .h(TOUCH)
                .px(22.0)
                .center()
                .radius(12.0)
                .fill(k.fg)
                .press_scale(0.98)
                .child(text("Move").font(TextStyle::new(15.0, 700.0)).color(k.bg))
                .on_press(move |s: &mut State, tx: &mut Tx| go_on(s, &id, tx));
            let when = wrapping(drawn).key("roster-effect").label(when).role("status").font(TEXT_SM_SEMI).color(ink).w(0.0).grow(1.0);
            item = item.child(row().w_full().min_w(0.0).gap(12.0).center_y().px(10.0).pb(10.0).child(when).child(key));
        }
        let (id, here) = (self.l.id.clone(), p.pick());
        match man.and_then(|m| m.p.player_id.clone()).filter(|_| !movable) {
            // Nothing to move: their own page.
            Some(who) if self.t.pick.is_none() => {
                item.on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(who.clone()), tx))
            }
            _ => item.on_press(move |s: &mut State, tx: &mut Tx| tap(s, &id, here.clone(), tx)),
        }
    }

    /// The slot: raised where it can be moved, cut in under a padlock where it can't be any more, and
    /// solid where what's picked up can go, or has gone and waits.
    fn chip(&self, p: &Row, locked: bool, movable: bool, picked: bool, lit: bool) -> El {
        let k = self.f.k;
        let name = if p.kind == Kind::Bench { "BN".to_string() } else { p.slot.to_uppercase() };
        let e = col().size(46.0, 42.0).center().gap(1.0).radius(11.0).shrink_by(0.0);
        let e = match (lit, movable) {
            (true, _) => e.fill(k.fg),
            (_, true) => key_cap(e, picked, k),
            _ => e.border(1.0, k.border),
        };
        let ink = match (lit, locked) {
            (true, _) => k.bg,
            (_, true) => k.muted,
            _ => slot_tone(&p.slot, k).unwrap_or(k.muted),
        };
        let name = text(name).font(LABEL_3XS_BOLD.tracking(0.0)).color(ink);
        match lit {
            true => e.child(name).child(icon(&icons::SWAP, 13.0).color(k.bg)),
            _ if locked => e.child(icon(&icons::LOCK, 15.0).color(k.fg)).child(name),
            _ => e.child(name),
        }
    }

    fn who(&self, m: &Man, p: &Row) -> El {
        let k = self.f.k;
        let long = m.p.name.chars().count() > 20 && self.f.width < 390.0;
        let name = if self.f.width < 360.0 || long { short_name(&m.p) } else { m.p.name.clone() };
        let mut top = row().w_full().min_w(0.0).gap(6.0).center_y();
        top = top.child(text(name).font(TextStyle::new(15.0, 600.0)).color(k.fg).truncate().shrink().min_w(0.0));
        let problem = m.problem(self.b.weekly()).filter(|_| p.kind == Kind::Starter);
        // Not beside a word that says the same.
        if let Some(i) = m.p.injury.as_ref().filter(|_| !matches!(problem, Some("Out" | "Suspended"))) {
            top = top.child(text(injury_abbrev(i)).font(LABEL_3XS_BOLD).color(injury_color(i, k)));
        }
        let small = |t: String, ink| text(t).font(TextStyle::new(12.0, 500.0).features("\"tnum\"")).color(ink);
        let c = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(top);
        let sent = self.sent.filter(|x| x.kept.period == self.b.period.id && x.moves(m.id()));
        if let Some(x) = sent {
            let doing = if x.stage == Stage::Saving { "Saving…" } else { "Checking…" };
            return c.child(small(doing.into(), k.muted));
        }
        // Whole on two lines before it's cut on one.
        let mut under = row().w_full().min_w(0.0).gap(5.0).center_y().flex_wrap();
        if let Some(why) = problem {
            under = under.child(small(why.into(), if m.out() { k.negative } else { quiet_red(k) }).shrink_by(0.0));
        }
        let off = if self.b.weekly() { "Bye" } else { "No game" };
        let ink = if self.could_start(m, p) { plus(k) } else { k.muted };
        under = match self.game(m) {
            Some(g) => {
                under.child(wrapping(g.what).font(TextStyle::new(12.0, 500.0).features("\"tnum\"")).color(ink).shrink().min_w(0.0)).child(
                    row()
                        .gap(5.0)
                        .center_y()
                        .shrink_by(0.0)
                        .children(g.live.then(|| led_lit(6.0)))
                        .child(small(g.status, if g.live { k.live } else { ink })),
                )
            }
            None => {
                let team = m.p.team_abbrev.clone().unwrap_or_default();
                under.child(small(
                    if m.off() && problem != Some("Bye week") && problem != Some("No game") { format!("{team} · {off}") } else { team },
                    k.muted,
                ))
            }
        };
        // A category league's line for the day, whole.
        let line = m.p.day_line.as_ref().filter(|l| !l.is_empty()).map(|l| {
            let stats: Vec<String> = l.iter().map(|x| format!("{} {}", x.value, x.label)).collect();
            wrapping(stats.join(" · ")).font(TextStyle::new(12.0, 500.0).features("\"tnum\"")).color(k.fg)
        });
        let refused = self.t.refused.as_ref().filter(|(who, _)| *who == m.id()).map(|(_, why)| why.clone());
        c.child(under).children(line).children(refused.map(|why| wrapping(why).font(TEXT_XS).color(k.negative)))
    }

    /// Points, over what was projected; else what's projected, or their average.
    fn figure(&self, m: &Man) -> El {
        let k = self.f.k;
        let num = |t: String, size, weight, ink| text(t).font(TextStyle::new(size, weight).features("\"tnum\"")).color(ink);
        let small = |t: String| num(t, 11.0, 500.0, k.muted);
        let c = col().items_end().gap(2.0).shrink_by(0.0);
        let next = m.p.projected.map(|x| (x, "proj")).or(m.average.map(|x| (x, "avg")));
        match (m.p.points, next) {
            (Some(p), next) => {
                c.child(num(pts(Some(p)), 16.0, 700.0, k.fg)).children(next.map(|(x, what)| small(format!("{} {what}", pts(Some(x))))))
            }
            (None, Some((x, what))) => c.child(num(pts(Some(x)), 16.0, 500.0, k.muted)).child(small(what.into())),
            _ => c,
        }
    }

    /// Under who's picked up: their page, and Drop.
    fn more(&self, m: &Man) -> Option<El> {
        let k = self.f.k;
        let page = m.p.player_id.clone().map(|id| {
            small_key("roster-page", "Player", k)
                .label(format!("{}’s page", m.p.name))
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx))
        });
        let keys: Vec<El> = page.into_iter().chain(super::super::moves::drop_key(self.s, &self.l.id, m.p.espn_id, k)).collect();
        (!keys.is_empty()).then(|| row().w_full().min_w(0.0).gap(8.0).pl(66.0).pr(10.0).pb(6.0).children(keys))
    }

    fn said(&self, p: &Row, picked: bool, lit: bool, waits: bool) -> String {
        let man = p.player.as_ref();
        let who = man.map_or("empty", |m| m.p.name.as_str());
        if lit {
            let day = if self.b.period.id == self.b.periods.current.id {
                String::new()
            } else {
                format!(", {}", self.b.periods.name(&self.b.period))
            };
            return match man {
                Some(_) => format!("Swap with {who}, {}{day}", p.slot),
                None => format!("Move to {}, empty{day}", p.slot),
            };
        }
        let mut t = format!("{}, {who}", p.slot);
        if let Some(m) = man {
            if m.locked() {
                t += match m.lock.reason.as_deref() {
                    Some("game_started") => ", locked, the game has started",
                    Some("first_game") => ", locked, the first game has started",
                    _ => ", locked",
                };
            }
            if p.kind == Kind::Bench && !self.b.weekly() && m.off() {
                t += ", No game";
            } else if self.could_start(m, p) {
                t += ", has a game";
            }
            match m.problem(self.b.weekly()).filter(|_| p.kind == Kind::Starter) {
                Some(why) => t += &format!(", {why}"),
                None => {
                    if let Some(i) = &m.p.injury {
                        t += &format!(", {}", injury_label(i));
                    }
                }
            }
            if let Some(g) = self.game(m) {
                t += &format!(", {}, {}{}", g.what, g.status, if g.on_court { ON_COURT } else { "" });
            }
            if let Some(x) = m.p.points {
                t += &format!(", {} points", pts(Some(x)));
            }
            if let Some(x) = m.p.projected {
                t += &format!(", projected {}", pts(Some(x)));
            }
            for x in m.p.day_line.iter().flatten() {
                t += &format!(", {} {}", x.value, x.label);
            }
            if let Some(x) = self.sent.filter(|x| x.kept.period == self.b.period.id && x.moves(m.id())) {
                t += if x.stage == Stage::Saving { ", saving" } else { ", checking" };
            }
            if let Some((_, why)) = self.t.refused.as_ref().filter(|(who, _)| *who == m.id()) {
                t += &format!(", not moved, {why}");
            }
        }
        if picked {
            t += ", picked up";
        }
        if waits {
            t += ", not moved yet";
        }
        t
    }
}
