//! What moves, and when. Each line on screen has a place here with its drawing (a `LiveShape`), so a frame of motion
//! redraws that line and nothing else: no view is built or laid out. `poll` reads the Games, starts what a score starts
//! and steps it; at rest it asks for no frames, but for the slow beat of a live Game that's open.
//!
//! One Game moves at a time. A score that comes while another's is playing waits its turn, and what happened while the
//! app was away, or the connection was, is simply there: never replayed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use rune::el::Phase;
use rune::tok::TextStyle;
use rune::{Color, Drag, El, Live, LiveShape, Shape, Tx, canvas_live, el, row, text};

use super::colour::{Kit, kits};
use super::ribbon::{self, Dom, Going, Look, Track, ease_out};
use super::series::{Reading, Series, moment, readings};
use crate::api::{Error, GameSummary, League, TimelineItem};
use crate::app::{Load, State};
use crate::live::Conn;
use crate::phone::ask::{GameLines, PhoneAsk};
use crate::phone::nav::{self, Page};
use crate::timeline::is_live;
use crate::ui::charts::circle_points;
use crate::ui::format::num;
use crate::ui::theme::{Sig, rgb, signal};

/// A stroke round a tile, and from the line to the score of the Game that's open.
const ROUND: f32 = 1.05;
const TO_SCORE: f32 = 0.6;
/// A changed figure rolls this long, and is orange this long.
const ROLL: f32 = 0.43;
const HOT: f32 = 1.3;
/// The live Game that's open: a ring from its dot this often.
const BEAT: f64 = 2.4;
const RING: f64 = 0.8;
/// A run's plate.
const NOTE: f64 = 2.4;
/// Back from a finger to now.
const BACK: f32 = 0.42;
/// Come back to, or connected again: what changes this soon after was already so.
const SETTLING: f64 = 3.0;
/// Scores waiting their turn, at most.
const QUEUE: usize = 2;
const NEVER: f64 = -1.0e9;

#[derive(Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
    k: f32,
    c: f32,
}

impl Spring {
    const fn new(k: f32, c: f32) -> Spring {
        Spring { x: 0.0, v: 0.0, k, c }
    }

    fn set(&mut self, x: f32) {
        (self.x, self.v) = (x, 0.0);
    }

    /// A step towards `to`; whether it's still on its way.
    fn step(&mut self, to: f32, dt: f32, near: f32) -> bool {
        let n = (dt / 0.006).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.v += ((to - self.x) * self.k - self.v * self.c) * h;
            self.x += self.v * h;
        }
        if (to - self.x).abs() < near && self.v.abs() < near * 8.0 {
            self.set(to);
            return false;
        }
        true
    }
}

/// What the open Game's line shows: it follows the Game, comes in for the end, and stands back once it's over.
struct Cam {
    a: Spring,
    b: Spring,
    m: Spring,
    q: Spring,
}

impl Cam {
    fn new() -> Cam {
        Cam { a: Spring::new(38.0, 12.4), b: Spring::new(38.0, 12.4), m: Spring::new(160.0, 25.0), q: Spring::new(110.0, 21.0) }
    }

    fn set(&mut self, d: Dom) {
        self.a.set(d.a);
        self.b.set(d.b);
        self.m.set(d.m);
        self.q.set(d.mid);
    }

    fn step(&mut self, d: Dom, dt: f32) -> bool {
        let on = [self.a.step(d.a, dt, 0.01), self.b.step(d.b, dt, 0.01), self.m.step(d.m, dt, 0.01), self.q.step(d.mid, dt, 0.001)];
        on.contains(&true)
    }

    fn dom(&self) -> Dom {
        Dom { a: self.a.x, b: self.b.x, m: self.m.x, mid: self.q.x }
    }
}

/// The least a line's height stands for, either way: a one-goal lead isn't a blowout.
fn least(league: League) -> f32 {
    match league {
        League::Nba | League::Cbb => 4.5,
        League::Nfl | League::Cfb => 5.5,
        League::Nhl => 1.3,
        League::Mlb => 1.7,
    }
}

/// The open Game's view of itself.
fn goal(s: &Series, league: League, at: Option<f32>) -> Dom {
    let end = s.axis.end();
    let n = s.now;
    // Stood back for a play from before the finish it's in on.
    // Only basketball has enough of a finish to come in for: a two-goal lead up close is a block.
    let close = matches!(league, League::Nba | League::Cbb);
    let late = close && s.live && n > end * 0.925 && at.is_none_or(|t| t > end * 0.86);
    let a = if late { end * 0.845 } else { 0.0 };
    let a = if late && s.from() > a { s.from().min(end * 0.9) } else { a };
    // Room past the end for its dot.
    let b = if late || n >= end * 0.75 { a + (end - a) * 1.045 } else { (n * 1.3).max(end * 0.23) };
    let (up, down) = s.reach(a, n);
    let floor = least(league) * if late { 0.67 } else { 1.0 };
    let edge = floor * 0.33;
    let (up, down) = (up.max(edge), down.max(edge));
    let m = ((up + down) * 1.08).max(floor * 2.0);
    Dom { a, b, m: m / 2.0, mid: ((up + (m - up - down) / 2.0) / m).clamp(0.12, 0.88) }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Tile,
    /// A Leg's Game, within its Prediction.
    Strip,
    Hero,
}

/// A segment's name under the line.
#[derive(Clone)]
struct Tick {
    t: f32,
    name: String,
    at: Live<[f32; 2]>,
    shown: Live<f32>,
}

struct Slot {
    kind: Kind,
    game: String,
    league: League,
    live: bool,
    drawing: LiveShape,
    size: [f32; 2],
    dark: bool,
    ground: Color,
    kits: [Kit; 2],
    series: Option<Rc<Series>>,
    print: u64,
    cam: Cam,
    /// The end of the line, on its way to where the Game is.
    head: f32,
    wave: f64,
    flash: (f64, bool),
    beat: f64,
    /// The stroke round a tile: when, whose.
    round: (f64, bool),
    note: (f64, String, bool),
    end: [f32; 2],
    /// The ticks' names go with the camera.
    ticks: Vec<Tick>,
    rect: Live<[f32; 4]>,
    seen: u64,
    moving: bool,
    /// A finger on the line, and letting go of it.
    scrub: Option<f32>,
    back: Option<(f64, f32)>,
    /// The plays to step through, by when they were; and the one stepped to, which the line stays at.
    plays: Vec<Stop>,
    pick: Option<String>,
    glide: Option<(f64, f32, f32)>,
}

/// A key play's place on the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub id: String,
    pub t: f32,
}

/// A figure whose digits roll.
struct Figure {
    shown: String,
    was: String,
    at: f64,
    hot: bool,
    /// Each digit's old face and new one.
    cols: Vec<[Live<[f32; 2]>; 2]>,
    height: f32,
    rect: Live<[f32; 4]>,
    up: bool,
    seen: u64,
}

impl Figure {
    fn age(&self, now: f64) -> f32 {
        (now - self.at) as f32
    }
}

/// A score that has yet to play.
struct Event {
    slot: String,
    home: bool,
    lead: Option<bool>,
    figures: Vec<(String, String)>,
}

/// A stroke over the open Game's screen, from its line to its score.
struct Stroke {
    at: f64,
    slot: String,
    figure: String,
    kit: Kit,
}

/// The light on the tab bar: its two ends go at their own pace, so it stretches on the way.
struct Pill {
    drawing: LiveShape,
    size: [f32; 2],
    cell: f32,
    to: usize,
    l: Spring,
    r: Spring,
    k: Option<Sig>,
    moving: bool,
}

impl Pill {
    fn step(&mut self, dt: f32, still: bool) -> bool {
        let (l, r) = (self.to as f32 * self.cell, (self.to + 1) as f32 * self.cell);
        if still || self.l.x == self.r.x {
            self.l.set(l);
            self.r.set(r);
            self.moving = true;
        }
        // The end in front is quick, the one behind it isn't.
        let right = l > self.l.x || r > self.r.x;
        let (fast, slow) = ((620.0, 44.0), (230.0, 27.0));
        ((self.l.k, self.l.c), (self.r.k, self.r.c)) = if right { (slow, fast) } else { (fast, slow) };
        let more = self.l.step(l, dt, 0.2) | self.r.step(r, dt, 0.2);
        if more || self.moving {
            self.moving = more;
            self.draw();
        }
        more
    }

    fn draw(&self) {
        let Some(k) = self.k else { return };
        let (x0, x1, y0, y1) = (self.l.x, self.r.x, 6.0, self.size[1] - 6.0);
        let r = (y1 - y0) / 2.0;
        let (face, dots) = if k.dark { (rgb(0x34343a), rgb(0x8b8d96)) } else { (rgb(0xdedcd5), rgb(0x8d8b83)) };
        self.drawing.update(|mut s| {
            let mut pts = vec![];
            for i in 0..=16 {
                let a = std::f32::consts::PI * (0.5 + i as f32 / 16.0);
                pts.push([x0 + r + r * a.cos(), y0 + r + r * a.sin()]);
            }
            for i in 0..=16 {
                let a = std::f32::consts::PI * (1.5 + i as f32 / 16.0);
                pts.push([x1 - r + r * a.cos(), y0 + r + r * a.sin()]);
            }
            s = s.fill(pts, face);
            // The halftone: rows of dots that get smaller, not fainter.
            for (row, size) in [1.25f32, 0.95, 0.6].into_iter().enumerate() {
                let y = y0 + 5.0 + row as f32 * 5.0;
                let half = (r * r - (y0 + r - y).powi(2)).max(0.0).sqrt();
                let (from, to) = (x0 + r - half + 4.0, x1 - r + half - 4.0);
                // Fixed to the bar, so the light passes over them.
                let mut x = (from / 5.0).ceil() * 5.0;
                while x <= to {
                    s = s.fill(crate::ui::charts::circle_points(x, y, size, 8), dots);
                    x += 5.0;
                }
            }
            s
        });
    }
}

/// The tab bar's light, on the `to`th of its keys.
pub fn pill(size: [f32; 2], cell: f32, to: usize, k: Sig) -> El {
    with(|st| {
        let p = &mut st.pill;
        let again = p.size != size || p.cell != cell || p.k.is_none_or(|was| was.dark != k.dark);
        (p.size, p.cell, p.to, p.k) = (size, cell, to, Some(k));
        if again {
            p.l.set(to as f32 * cell);
            p.r.set((to + 1) as f32 * cell);
            p.draw();
        }
        canvas_live(&p.drawing).key("dock-light").absolute(6.0, 0.0).size(size[0], size[1]).inert().a11y_hidden()
    })
}

/// What's known of a Game's score, by the Play that said it; None where it was taken back.
#[derive(Default)]
struct Book {
    read: HashMap<String, Option<Reading>>,
    /// Another each time it changes.
    rev: u64,
    last: Option<(f64, f64)>,
    /// How its scores went up to a Play, as the server told it: what's read of the same stretch adds nothing.
    told: Vec<Reading>,
    /// The demo's own.
    made: Vec<Reading>,
}

struct Stage {
    slots: HashMap<String, Slot>,
    figures: HashMap<String, Figure>,
    books: HashMap<String, Book>,
    day: String,
    queue: Vec<Event>,
    strokes: Vec<Stroke>,
    over: LiveShape,
    over_rect: Live<[f32; 4]>,
    /// The poll's clock, and when each thing that settles began to.
    now: f64,
    busy: f64,
    settled: f64,
    was_on: bool,
    still: bool,
    saving: bool,
    height: f32,
    seen: u64,
    /// The Timeline and open Game last read.
    read: (u64, u64),
    pill: Pill,
    ask: Asking,
    /// The Prediction on screen as last seen: what's won since is news.
    bet: Option<Bet>,
    lands: Vec<Land>,
    spots: HashMap<String, Live<[f32; 4]>>,
    spots_kit: Option<Kit>,
    dark: bool,
    fills: HashMap<String, Fill>,
    /// When the next bar may fill, and whether what changes now is news.
    filling: f64,
    news: bool,
}

/// How full a bar is: its fill, moved along from the left.
struct Fill {
    at: Live<[f32; 2]>,
    /// Where it's to be and where it's going.
    want: f32,
    going: f32,
    width: f32,
    seen: u64,
}

/// A bar fills as quickly as it's read, and never past its mark.
const FILLS: rune::Spring = rune::Spring::new(0.45, 0.0);
/// One bar at a time, seconds apart.
const FILL_EVERY: f64 = 0.4;

#[derive(PartialEq)]
struct Bet {
    id: String,
    won: Vec<bool>,
    all: bool,
}

/// A stroke in green: from a Leg that has just been won to what it all pays, or round the whole of it once that's won.
struct Land {
    at: f64,
    leg: Option<usize>,
}

/// Asking how the scores went of tiles whose Plays aren't all here: one request for all that show.
#[derive(Default)]
struct Asking {
    busy: bool,
    /// The server has no such address.
    missing: bool,
    /// When each Game was last asked for.
    at: HashMap<String, f64>,
}

/// As many Games as one answer has.
const LINES_AT_ONCE: usize = 40;
/// A Game still not whole is asked for again after this long, seconds.
const ASK_AGAIN: f64 = 120.0;

impl Stage {
    /// The bars whose count has changed fill to it, one after another; what isn't news is just there. True while some wait.
    fn fill(&mut self) -> bool {
        let mut due: Vec<&String> = self.fills.iter().filter(|(_, f)| f.want != f.going).map(|(k, _)| k).collect();
        due.sort();
        let due: Vec<String> = due.into_iter().cloned().collect();
        for key in due {
            let Some(f) = self.fills.get_mut(&key) else { continue };
            if !self.news || self.still {
                f.at.snap([f.want, 0.0]);
            } else if self.now < self.filling {
                return true;
            } else {
                f.at.set([f.want, 0.0]);
                self.filling = self.now + FILL_EVERY;
            }
            f.going = f.want;
        }
        false
    }

    /// The Prediction that's open, as it is now.
    fn bet(&mut self, s: &State, news: bool) {
        let bet = match s.phone.nav.top() {
            Page::Prediction(id) => crate::phone::kalshi::find(s, id).map(|p| Bet {
                id: id.clone(),
                won: p.legs.iter().map(crate::phone::legs::landed).collect(),
                all: p.result.as_deref() == Some("won"),
            }),
            _ => None,
        };
        if bet == self.bet {
            return;
        }
        if let (Some(was), Some(is)) = (&self.bet, &bet)
            && news
            && !self.still
            && was.id == is.id
        {
            if is.all && !was.all {
                self.lands = vec![Land { at: self.now, leg: None }];
            } else if is.won.len() > 1 {
                let new = (0..is.won.len()).filter(|i| is.won[*i] && was.won.get(*i) == Some(&false));
                self.lands.extend(new.enumerate().map(|(n, i)| Land { at: self.now + n as f64 * 0.7, leg: Some(i) }));
            }
        }
        self.bet = bet;
    }

    fn land(&self, mut shape: Shape, l: &Land, off: [f32; 4]) -> Shape {
        let age = (self.now - l.at) as f32;
        let rect = |name: &str| self.spots.get(name).map(Live::get).filter(|r| r[2] > 0.0);
        let dark = self.dark;
        let kit = match self.spots_kit {
            Some(k) => k,
            None => return shape,
        };
        let round = |[x, y, w, h]: [f32; 4]| {
            let (l, t, r, b) = (x - off[0] + 1.5, y - off[1] + 1.5, x + w - off[0] - 1.5, y + h - off[1] - 1.5);
            Track::new(&[[r, b - 30.0], [r, t], [l, t], [l, b], [r, b], [r, b - 30.0]], 17.0)
        };
        let going = Going { time: ROUND, tail: 190.0, hold: 0.0, width: 3.0 };
        let (track, going) = match l.leg {
            None => (rect("bet").map(round), going),
            Some(i) => {
                let (Some(leg), pays) = (rect(&format!("leg-{i}")), rect("pays")) else { return shape };
                match pays.filter(|p| p[1] > 110.0 && p[1] < leg[1]) {
                    Some(p) => {
                        let (r, y) = (leg[0] + leg[2] - off[0] - 2.0, leg[1] + 24.0 - off[1]);
                        let foot = p[1] + p[3] + 3.0 - off[1];
                        let track = Track::new(&[[r - 40.0, y], [r, y], [r, foot], [p[0] - off[0], foot]], 12.0);
                        (Some(track), Going { time: 0.75, tail: 120.0, hold: p[2], width: 3.5 })
                    }
                    // What it pays has gone by: round the Leg.
                    None => (Some(round(leg)), going),
                }
            }
        };
        if let Some(t) = track.filter(|_| age >= 0.0) {
            shape = ribbon::stroke(shape, &t, kit, age, going, dark);
        }
        shape
    }
}

impl Asking {
    /// Which of these to ask for now.
    fn next(&mut self, partial: impl Iterator<Item = String>, now: f64) -> Vec<String> {
        if self.busy || self.missing {
            return vec![];
        }
        let mut ids: Vec<String> = partial.filter(|id| self.at.get(id).is_none_or(|t| now - t > ASK_AGAIN)).collect();
        ids.sort();
        ids.truncate(LINES_AT_ONCE);
        self.busy = !ids.is_empty();
        self.at.extend(ids.iter().map(|id| (id.clone(), now)));
        ids
    }
}

thread_local! {
    /// How many times anything here was drawn.
    static DRAWN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static STAGE: RefCell<Stage> = RefCell::new(Stage::new());
}

impl Stage {
    fn new() -> Stage {
        Stage {
            slots: HashMap::new(),
            figures: HashMap::new(),
            books: HashMap::new(),
            day: String::new(),
            queue: vec![],
            strokes: vec![],
            over: LiveShape::default(),
            over_rect: Live::new([0.0; 4]),
            now: 0.0,
            busy: NEVER,
            settled: NEVER,
            was_on: false,
            still: false,
            saving: false,
            height: 0.0,
            seen: 0,
            read: (0, 0),
            pill: Pill {
                drawing: LiveShape::default(),
                size: [0.0; 2],
                cell: 0.0,
                to: 0,
                l: Spring::new(520.0, 38.0),
                r: Spring::new(520.0, 38.0),
                k: None,
                moving: false,
            },
            ask: Asking::default(),
            bet: None,
            lands: vec![],
            spots: HashMap::new(),
            spots_kit: None,
            dark: true,
            fills: HashMap::new(),
            filling: NEVER,
            news: false,
        }
    }
}

/// How the Games' scores went, answered. A server without it is asked no more until the app starts again.
pub fn told(r: Result<GameLines, Error>) -> bool {
    with(|st| {
        st.ask.busy = false;
        match r {
            Ok(lines) => {
                for g in lines.games {
                    let book = st.books.entry(g.game_id).or_default();
                    let one = |(order, label, away, home, plays): (f64, String, f64, f64, usize)| Reading {
                        label,
                        away,
                        home,
                        order,
                        plays: plays.max(1),
                    };
                    book.told = g.scores.into_iter().map(one).collect();
                    book.rev += 1;
                }
                true
            }
            Err(e) => {
                st.ask.missing = e.is_unsupported();
                crate::log::info("lines", format!("not read: {e}"));
                false
            }
        }
    })
}

/// Ask for the tiles that show with only part of their Game.
fn ask_for_lines(s: &mut State) {
    if !matches!(s.conn, Conn::Live) || s.page_loading || !matches!(s.phone.nav.top(), Page::Home | Page::Prediction(_)) {
        return;
    }
    let ids = with(|st| {
        let now = st.now;
        let partial = |v: &Slot| {
            let started = v.series.as_ref().is_some_and(|l| l.from() > 0.0 || !l.gaps().is_empty());
            v.kind != Kind::Hero && started
        };
        let ids: Vec<String> = st.slots.values().filter(|v| partial(v)).map(|v| v.game.clone()).collect();
        st.ask.next(ids.into_iter(), now)
    });
    if !ids.is_empty() {
        crate::phone::ask::ask(s, PhoneAsk::Lines(ids));
    }
}

fn with<R>(f: impl FnOnce(&mut Stage) -> R) -> R {
    STAGE.with(|s| f(&mut s.borrow_mut()))
}

/// Low Power Mode: no beat, no waves, half the frames.
fn saving() -> bool {
    #[cfg(target_os = "ios")]
    {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        // SAFETY: a class method and a property that take nothing and can be read from any thread.
        unsafe {
            let info: Option<Retained<AnyObject>> = msg_send![class!(NSProcessInfo), processInfo];
            info.is_some_and(|i| msg_send![&*i, isLowPowerModeEnabled])
        }
    }
    #[cfg(not(target_os = "ios"))]
    false
}

fn print(items: impl Iterator<Item = impl std::ops::Deref<Target = TimelineItem>>) -> u64 {
    let mut h = DefaultHasher::new();
    for i in items {
        (i.sequence.to_bits(), i.score.away.to_bits(), i.score.home.to_bits(), i.status as u8).hash(&mut h);
    }
    h.finish()
}

impl Stage {
    /// What the Plays held say, into each Game's book.
    fn learn(&mut self, s: &State) {
        if self.day != s.tl.sports_day {
            self.day.clone_from(&s.tl.sports_day);
            // The open Games' own stay: they may be another day's.
            let open: Vec<&str> =
                s.phone.nav.entries().iter().filter_map(|p| if let Page::Game(g) = p { Some(g.as_str()) } else { None }).collect();
            self.books.retain(|id, _| open.contains(&id.as_str()));
        }
        // An open Game has all its Plays: they're the whole book.
        if let Page::Game(id) = s.phone.nav.top()
            && let Some(Load::Ready(d)) = nav::game(s, id)
        {
            let p = print(d.items.iter());
            if self.read.1 != p {
                self.read.1 = p;
                let book = self.books.entry(id.clone()).or_default();
                book.told.clear();
                book.read = d.items.iter().map(|i| (i.id.clone(), readings([i]).pop())).collect();
                book.rev += 1;
                self.read.0 = 0; // and what the Timeline has since
            }
        }
        if self.read.0 != s.tl.rev {
            self.read.0 = s.tl.rev;
            for i in s.tl.items.values() {
                let book = self.books.entry(i.game_id.clone()).or_default();
                let says = readings([i]).pop();
                if book.read.get(&i.id) != Some(&says) {
                    book.read.insert(i.id.clone(), says);
                    book.rev += 1;
                }
            }
            // The Game's own score, kept as it goes by: a filter without its Plays still has a line from here on.
            for g in s.tl.games.values().filter(|g| is_live(g)) {
                let book = self.books.entry(g.id.clone()).or_default();
                let score = (g.score.away, g.score.home);
                if book.last.is_some_and(|l| l != score)
                    && let Some(sit) = &g.situation
                {
                    let order = book.read.values().flatten().map(|r| r.order).fold(0.0, f64::max) + 0.001;
                    let r = Reading { label: sit.segment_label.clone(), away: score.0, home: score.1, order, plays: 1 };
                    book.read.insert(format!("at {} {}", num(score.0), num(score.1)), Some(r));
                    book.rev += 1;
                }
                book.last = Some(score);
            }
        }
        // A development build can see how little the feed alone says.
        if s.is_demo() && !(cfg!(debug_assertions) && std::env::var_os("SPORTSLINE_FEED_ONLY").is_some()) {
            for g in s.tl.games.values() {
                let book = self.books.entry(g.id.clone()).or_default();
                if book.made.is_empty() {
                    let known = crate::demo::entities::game(&g.id).map(|d| readings(d.items.iter())).unwrap_or_default();
                    book.made = super::demo::history(g, &known);
                    book.rev += 1;
                }
            }
        }
    }

    fn print_of(&self, g: &GameSummary) -> u64 {
        let mut h = DefaultHasher::new();
        self.books.get(&g.id).map(|b| b.rev).hash(&mut h);
        (g.status.as_str(), g.score.away.to_bits(), g.score.home.to_bits()).hash(&mut h);
        if let Some(s) = &g.situation {
            s.segment_label.hash(&mut h);
            if let Some(crate::api::SituationDetail::Mlb(m)) = s.detail.as_deref() {
                m.outs.map(f64::to_bits).hash(&mut h);
            }
        }
        h.finish()
    }

    fn series_of(&self, g: &GameSummary) -> Option<Series> {
        let all = |b: &Book| {
            let upto = b.told.last().map_or(f64::MIN, |r| r.order);
            b.told.iter().chain(b.read.values().flatten().filter(|r| r.order > upto)).chain(&b.made).cloned().collect()
        };
        let read: Vec<Reading> = self.books.get(&g.id).map(all).unwrap_or_default();
        Series::new(g, &read)
    }

    /// A Game as it is now, on its line; what changed starts to move if it just happened.
    fn sync(&mut self, key: &str, g: &GameSummary, news: bool) {
        let p = self.print_of(g);
        let Some(slot) = self.slots.get(key) else { return };
        if slot.print == p {
            return;
        }
        let next = self.series_of(g).map(Rc::new);
        let now = self.now;
        let slot = self.slots.get_mut(key).expect("just read");
        slot.print = p;
        slot.live = is_live(g);
        slot.moving = true;
        let old = std::mem::replace(&mut slot.series, next.clone());
        if slot.kind == Kind::Hero
            && let Some(n) = &next
        {
            let ticks = n.axis.ticks();
            if ticks.len() != slot.ticks.len() {
                slot.ticks = ticks.into_iter().map(|(t, name)| Tick { t, name, at: Live::new([0.0; 2]), shown: Live::new(0.0) }).collect();
            }
        }
        let (Some(new), Some(old)) = (next, old) else {
            slot.settle();
            return;
        };
        let (was, is) = (old.score(old.now), new.score(new.now));
        let (da, dh) = (is.0 - was.0, is.1 - was.1);
        let news = news && !self.still && da >= 0.0 && dh >= 0.0;
        if (da, dh) == (0.0, 0.0) {
            if !news {
                slot.settle();
            }
            return;
        }
        // More than a Play or two at once is catching up.
        let fresh = new.marks.iter().filter(|m| m.t > old.now + 1e-3).count();
        let home = dh > da;
        let on_screen = slot.on_screen(self.height);
        let figures = match slot.kind {
            Kind::Tile | Kind::Strip => vec![(format!("{key}-0"), num(is.0)), (format!("{key}-1"), num(is.1))],
            Kind::Hero => vec![("score-away".into(), num(is.0)), ("score-home".into(), num(is.1))],
        };
        if !news || fresh > 2 || !on_screen {
            slot.settle();
            for (f, v) in figures {
                if let Some(f) = self.figures.get_mut(&f) {
                    f.put(&v);
                    if self.still && da + dh > 0.0 {
                        (f.at, f.hot) = (now, true);
                    }
                }
            }
            return;
        }
        let sign = |s: (f64, f64)| (s.0 - s.1).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal);
        let had = old.marks.iter().rev().map(|m| sign((m.away, m.home))).find(|o| o.is_ne());
        let lead = (sign(is).is_ne() && had.is_some_and(|h| h != sign(is))).then_some(sign(is).is_lt());
        if slot.kind == Kind::Hero
            && let Some((us, them, h)) = new.run()
            && us >= 10.0
            && h == home
            && slot.note.1 != run_words(us, them)
        {
            slot.note = (now + 0.35, run_words(us, them), h);
        }
        let ev = Event { slot: key.to_string(), home, lead, figures };
        if slot.kind == Kind::Hero {
            self.begin(ev);
        } else {
            self.queue.push(ev);
            while self.queue.len() > QUEUE {
                let late = self.queue.remove(0);
                self.skip(late);
            }
        }
    }

    /// A score that's no longer news: it's just there.
    fn skip(&mut self, ev: Event) {
        for (f, v) in ev.figures {
            if let Some(f) = self.figures.get_mut(&f) {
                f.put(&v);
            }
        }
        if let Some(s) = self.slots.get_mut(&ev.slot) {
            s.settle();
        }
    }

    fn begin(&mut self, ev: Event) {
        let now = self.now;
        let Some(slot) = self.slots.get_mut(&ev.slot) else { return };
        slot.wave = now;
        slot.moving = true;
        if let Some(home) = ev.lead {
            slot.flash = (now, home);
        }
        match slot.kind {
            Kind::Tile => {
                slot.round = (now, ev.home);
                self.busy = now + ROUND as f64 + 0.15;
            }
            Kind::Strip => {}
            Kind::Hero => self.strokes.push(Stroke {
                at: now,
                slot: ev.slot.clone(),
                figure: ev.figures[usize::from(ev.home)].0.clone(),
                kit: slot.kits[usize::from(ev.home)],
            }),
        }
        for (f, v) in ev.figures {
            if let Some(f) = self.figures.get_mut(&f) {
                f.roll(&v, now);
            }
        }
    }
}

fn run_words(us: f64, them: f64) -> String {
    format!("{}–{} run", num(us), num(them))
}

impl Figure {
    fn put(&mut self, v: &str) {
        self.shown = v.into();
        self.was = v.into();
        self.at = NEVER;
        self.hot = false;
    }

    fn roll(&mut self, v: &str, now: f64) {
        if v == self.shown {
            return;
        }
        self.was = std::mem::replace(&mut self.shown, v.into());
        self.up = v.parse::<f64>().unwrap_or(0.0) >= self.was.parse::<f64>().unwrap_or(0.0);
        self.at = now;
        self.hot = true;
        let n = self.shown.chars().count().max(self.was.chars().count());
        self.cols = (0..n).map(|_| [Live::new([0.0; 2]), Live::new([0.0, 1.0e4])]).collect();
        self.step(now);
    }

    /// Its digits where they are now; whether the view has something to change (it's done rolling, or cooled).
    fn step(&self, now: f64) {
        let p = ease_out(self.age(now) / ROLL);
        let way = if self.up { -1.0 } else { 1.0 };
        for (i, [old, new]) in self.cols.iter().enumerate() {
            let q = (p * 1.25 - i as f32 * 0.12).clamp(0.0, 1.0);
            let q = if p >= 1.0 { 1.0 } else { q };
            old.set([0.0, way * q * self.height * 1.05]);
            new.set([0.0, -way * (1.0 - q) * self.height * 1.05]);
        }
    }
}

impl Slot {
    fn on_screen(&self, height: f32) -> bool {
        let [_, y, _, h] = self.rect.get();
        h > 0.0 && y + h > 40.0 && y < height
    }

    /// Straight to where it is.
    fn settle(&mut self) {
        self.head = self.series.as_ref().map_or(0.0, |s| s.now);
        if let Some(s) = &self.series {
            self.cam.set(goal(s, self.league, self.pick.as_ref().and(self.scrub)));
        }
        self.moving = true;
    }

    /// A step, and its drawing if anything moved. Whether there's more to come.
    fn step(&mut self, now: f64, dt: f32, still: bool, saving: bool) -> bool {
        let Some(series) = self.series.clone() else {
            if std::mem::take(&mut self.moving) {
                self.drawing.set(self.unstarted());
            }
            return false;
        };
        let since = |t: f64| (now - t) as f32;
        let mut more = false;
        if self.head != series.now {
            if still || self.kind != Kind::Hero && since(self.round.0) > ROUND && since(self.wave) > 1.5 {
                self.head = series.now;
            } else {
                // Half the way every 90 ms or so: there before the stroke is.
                self.head += (series.now - self.head) * (1.0 - (-dt * 9.0).exp());
                if (series.now - self.head).abs() < series.axis.end() * 0.0006 {
                    self.head = series.now;
                } else {
                    more = true;
                }
            }
        }
        if self.kind == Kind::Hero {
            let at = self.pick.as_ref().and(self.glide.map(|g| g.2).or(self.scrub));
            let to = goal(&series, self.league, at);
            if still {
                let moved = self.cam.dom() != to;
                self.cam.set(to);
                self.moving |= moved;
            } else {
                more |= self.cam.step(to, dt);
            }
        }
        if let Some((at, from)) = self.back {
            let k = if still { 1.0 } else { ribbon::ease(since(at) / BACK) };
            if k >= 1.0 {
                (self.back, self.scrub) = (None, None);
                self.moving = true;
            } else {
                self.scrub = Some(from + (series.now - from) * k);
                more = true;
            }
        }
        if let Some((at, from, to)) = self.glide {
            let k = if still { 1.0 } else { ribbon::ease(since(at) / BACK) };
            self.scrub = Some(from + (to - from) * k);
            (self.glide, self.moving) = if k >= 1.0 { (None, true) } else { (self.glide, self.moving) };
            more |= k < 1.0;
        }
        let wave = !still && !saving && (0.0..1.5).contains(&since(self.wave));
        let on = |at: f64, long: f32| (0.0..long).contains(&since(at));
        more |=
            wave || on(self.flash.0, 0.95) || on(self.beat, RING as f32) || on(self.round.0, ROUND) || (since(self.note.0) < NOTE as f32);
        if more || self.moving {
            // One more once it stops, so it's drawn at rest.
            self.moving = more;
            self.draw(&series, now, wave);
        }
        more
    }

    /// Nothing to draw yet: level, all of it to come.
    fn unstarted(&self) -> Shape {
        let [w, h] = self.size;
        let hair = rgb(if self.dark { 0x3b3b41 } else { 0xb4b3ab });
        let y = if self.kind != Kind::Hero { h - 12.0 } else { h * 0.5 };
        let mut s = Shape::new();
        let mut x = 12.0;
        while x < w - 12.0 {
            s = s.rect([x, y - 0.5, 2.0, 1.0], hair);
            x += 6.0;
        }
        s
    }

    fn draw(&mut self, series: &Series, now: f64, wave: bool) {
        let [w, h] = self.size;
        if w <= 0.0 {
            return;
        }
        let since = |t: f64| (now - t) as f32;
        let hole = if self.dark { rgb(0x070708) } else { self.ground };
        let lit = if self.dark { rgb(0xff5a14) } else { signal() };
        let ink = if self.dark { Color::WHITE } else { rgb(0x121212) };
        let flash = (0.0..0.95).contains(&since(self.flash.0)).then(|| (since(self.flash.0), self.flash.1));
        let ring = (0.0..RING as f32).contains(&since(self.beat)).then(|| since(self.beat) / RING as f32);
        let close = matches!(self.league, League::Nba | League::Cbb);
        let look = |rect: [f32; 4], dom: Dom, t: f32| Look {
            series,
            kits: self.kits,
            rect,
            dom,
            t,
            strands: 5,
            line: 2.0,
            run: 2.5,
            strand: 0.9,
            climb: if close { 9.0 } else { 7.0 },
            soft: if close { 4.5 } else { 0.0 },
            wave: wave.then(|| since(self.wave)),
            flash,
            knots: false,
            shown: 1.0,
            ground: self.ground,
            dark: self.dark,
        };
        DRAWN.set(DRAWN.get() + 1);
        let mut end = self.end;
        let live = self.live;
        let (head, kind) = (self.head, self.kind);
        let (scrub, cam) = (self.scrub, self.cam.dom());
        let (round, kits) = (self.round, self.kits);
        let league = self.league;
        if kind == Kind::Hero {
            for Tick { t, at, shown, .. } in &self.ticks {
                let next = self.ticks.iter().map(|n| n.t).find(|n| n > t).unwrap_or(f32::MAX);
                let x = (t - cam.a) / (cam.b - cam.a) * w + if *t > 0.0 { 6.0 } else { 16.0 };
                // The one it's in keeps its name in sight, until the next one's pushes it off.
                let x = if x < 16.0 { 16.0f32.min((next - cam.a) / (cam.b - cam.a) * w - 28.0) } else { x };
                // One that's off either side is out of sight, not cut.
                at.set([x.clamp(0.0, w - 28.0), 0.0]);
                shown.set(if x > 4.0 && x < w - 28.0 { 1.0 } else { 0.0 });
            }
        }
        self.drawing.update(|mut s| {
            match kind {
                Kind::Tile | Kind::Strip => {
                    let strip = kind == Kind::Strip;
                    let line_h = if strip { h - 10.0 } else { 46.0 };
                    let (up, down) = series.reach(0.0, series.now);
                    let m = (up.max(down) * 1.2).max(least(league));
                    let dom = if strip {
                        // Level wherever leaves the least of it empty.
                        let edge = least(league) * 0.4;
                        let (up, down) = (up.max(edge), down.max(edge));
                        let m = ((up + down) * 1.12).max(least(league) * 1.6);
                        let mid = ((up + (m - up - down) / 2.0) / m).clamp(0.12, 0.88);
                        Dom { a: 0.0, b: series.axis.end(), m: m / 2.0, mid }
                    } else {
                        Dom { a: 0.0, b: series.axis.end(), m, mid: 0.5 }
                    };
                    let foot = if strip { 5.0 } else { 6.0 };
                    let look = look([0.0, h - line_h - foot, w, line_h], dom, head);
                    // Opened with only its last few Plays to go by: how far it's got and the lead, not a scrap of a line.
                    let far = series.axis.end();
                    let scrap = series.from() > far * 0.03 && head - series.from() < far * 0.12;
                    (s, end) = if scrap { ribbon::stem(s, &look) } else { ribbon::draw(s, &look) };
                    let at = [end[0].clamp(9.0, w - 9.0), end[1]];
                    if live {
                        s = ribbon::dot(s, at, 3.5, lit, self.ground, None);
                    }
                    let age = since(round.0);
                    if (0.0..ROUND).contains(&age) {
                        let (x, y) = (1.5, at[1].clamp(20.0, h - 15.0));
                        let (r, b) = (w - 1.5, h - 1.5);
                        let track = Track::new(&[at, [r, y], [r, x], [x, x], [x, b], [r, b], [r, y]], 17.0);
                        s = ribbon::stroke(
                            s,
                            &track,
                            kits[usize::from(round.1)],
                            age,
                            Going { time: ROUND, tail: 190.0, hold: 0.0, width: 3.0 },
                            self.dark,
                        );
                    }
                }
                Kind::Hero => {
                    let rect = [0.0, 14.0, w, h - 42.0];
                    let full = Look {
                        strands: 12,
                        line: 2.6,
                        run: 5.0,
                        strand: 1.1,
                        climb: if close { 24.0 } else { 11.0 },
                        soft: if close { 5.0 } else { 0.0 },
                        knots: true,
                        ..look(rect, cam, head)
                    };
                    for (t, name) in series.axis.ticks() {
                        let x = (t - cam.a) / (cam.b - cam.a) * w;
                        if x < -14.0 || x > w - 14.0 || name.is_empty() {
                            continue;
                        }
                        if t > 0.0 {
                            s = s.rect([x - 0.5, 10.0, 1.0, h - 34.0], rgb(if self.dark { 0x2a2a2f } else { 0xcfcec6 }));
                        }
                    }
                    // Basketball's are the changes of lead, which have their knots.
                    let stops: Vec<[f32; 2]> = if close {
                        vec![]
                    } else {
                        let (level, per) = (rect[1] + rect[3] * cam.mid, rect[3] * 0.5 / cam.m.max(0.1));
                        let at = |p: &Stop| {
                            let (a, h) = series.score(p.t);
                            [(p.t - cam.a) / (cam.b - cam.a) * w, level - (a - h) as f32 * per]
                        };
                        self.plays.iter().filter(|p| p.t < head).map(at).collect()
                    };
                    let mark = |mut s: Shape| {
                        for [x, y] in &stops {
                            s = s.fill(circle_points(*x, *y, 4.5, 18), hole).fill(circle_points(*x, *y, 2.6, 14), ink);
                        }
                        s
                    };
                    match scrub {
                        Some(t) => {
                            let t = t.min(head);
                            (s, _) = ribbon::draw(s, &Look { shown: 0.32, wave: None, flash: None, ..full });
                            (s, end) = ribbon::draw(s, &Look { t, wave: None, flash: None, ..full });
                            s = mark(s).rect([end[0] - 0.75, 6.0, 1.5, h - 30.0], ink);
                            s = ribbon::dot(s, end, 4.0, ink, hole, None);
                        }
                        None => {
                            (s, end) = ribbon::draw(s, &full);
                            s = ribbon::dot(mark(s), end, 5.5, if live { lit } else { ink }, hole, ring.filter(|_| live));
                        }
                    }
                }
            }
            s
        });
        self.end = end;
    }
}

// ---------------------------------------------------------------- What the views ask for

/// The Game's place here, made if it's new: then it's simply as it is, with nothing to play.
fn place(st: &mut Stage, s: &State, (kind, key): (Kind, &str), g: &GameSummary, size: [f32; 2], ground: Color, k: Sig) {
    st.learn(s);
    let seen = st.seen;
    let colours = kits(&g.away_team, &g.home_team, k.dark);
    let new = !st.slots.contains_key(key);
    let slot = st.slots.entry(key.to_string()).or_insert_with(|| Slot {
        kind,
        game: g.id.clone(),
        league: g.league,
        live: is_live(g),
        drawing: LiveShape::default(),
        size,
        dark: k.dark,
        ground,
        kits: colours,
        series: None,
        print: 0,
        cam: Cam::new(),
        head: 0.0,
        wave: NEVER,
        flash: (NEVER, false),
        beat: NEVER,
        round: (NEVER, false),
        note: (NEVER, String::new(), false),
        end: [0.0; 2],
        ticks: vec![],
        rect: Live::new([0.0; 4]),
        seen,
        moving: true,
        scrub: None,
        back: None,
        plays: vec![],
        pick: None,
        glide: None,
    });
    slot.seen = seen;
    if (slot.size, slot.dark, slot.ground, slot.kits) != (size, k.dark, ground, colours) {
        (slot.size, slot.dark, slot.ground, slot.kits, slot.moving) = (size, k.dark, ground, colours, true);
    }
    st.sync(key, g, false);
    let (now, still, saving) = (st.now, st.still, st.saving);
    let slot = st.slots.get_mut(key).expect("just made");
    if new || slot.moving {
        slot.step(now, 0.0, still, saving);
    }
}

/// A tile's line, over all of it (`size`): along its foot, with a score's stroke round its edge.
pub fn tile(s: &State, g: &GameSummary, size: [f32; 2], ground: Color, k: Sig) -> El {
    with(|st| {
        let key = format!("tile-{}", g.id);
        place(st, s, (Kind::Tile, &key), g, size, ground, k);
        let slot = &st.slots[&key];
        canvas_live(&slot.drawing).key("the-line").absolute(0.0, 0.0).size(size[0], size[1]).a11y_hidden().drawn_rect_into(&slot.rect)
    })
}

/// A Leg's Game as its line, `size` big; `name` tells it from another Leg's in the same Game.
pub fn strip(s: &State, name: &str, g: &GameSummary, size: [f32; 2], ground: Color, k: Sig) -> El {
    with(|st| {
        let key = format!("strip-{name}-{}", g.id);
        place(st, s, (Kind::Strip, &key), g, size, ground, k);
        let slot = &st.slots[&key];
        let name = |t: &crate::api::TeamRef| t.name.clone().unwrap_or_else(|| t.abbreviation.clone());
        let words = slot.series.as_ref().map(|s| s.words(&name(&g.away_team), &name(&g.home_team))).unwrap_or_default();
        el().key(key.clone())
            .role("img")
            .label(words)
            .size(size[0], size[1])
            .child(canvas_live(&slot.drawing).absolute(0.0, 0.0).size(size[0], size[1]).drawn_rect_into(&slot.rect))
    })
}

/// Where the fill of a bar `w` wide is, for one `share` full. A change that's news moves it there.
pub fn fill(key: &str, w: f32, share: f32) -> rune::live::Binding<[f32; 2]> {
    with(|st| {
        let seen = st.seen;
        let want = -w * (1.0 - share.clamp(0.0, 1.0));
        let f = st.fills.entry(key.to_string()).or_insert_with(|| Fill { at: Live::new([want, 0.0]), want, going: want, width: w, seen });
        if f.width != w {
            f.at.snap([want, 0.0]);
            (f.width, f.going) = (w, want);
        }
        (f.want, f.seen) = (want, seen);
        f.at.smooth(FILLS)
    })
}

/// A Game's line, when all of it is known.
pub fn whole(g: &GameSummary) -> Option<Series> {
    with(|st| st.series_of(g)).filter(|l| l.from() == 0.0 && l.gaps().is_empty())
}

/// How many drawings have been made so far, to tell what moves from what rests.
pub fn drawn() -> u64 {
    DRAWN.get()
}

/// The poll's own clock.
#[cfg(debug_assertions)]
pub fn clock() -> f64 {
    with(|st| st.now)
}

/// Where something a stroke runs to or from is, by name.
pub fn spot(name: &str) -> Live<[f32; 4]> {
    with(|st| st.spots.entry(name.to_string()).or_insert_with(|| Live::new([0.0; 4])).clone())
}

/// What a tile's line says, beyond the score.
pub fn tile_words(g: &GameSummary) -> String {
    with(|st| {
        let Some(series) = st.slots.get(&format!("tile-{}", g.id)).and_then(|s| s.series.as_ref()) else { return String::new() };
        let l = series.lead(series.now, 0.1);
        let of = |t: &crate::api::TeamRef| t.abbreviation.clone();
        match series.changes().last() {
            Some((t, _)) if l != 0.0 && series.live => {
                format!("{} ahead since {}", if l > 0.0 { of(&g.away_team) } else { of(&g.home_team) }, series.axis.label(*t))
            }
            _ => String::new(),
        }
    })
}

/// The open Game's line, `size` big: a finger along it reads the Game as it was.
pub fn hero(s: &State, g: &GameSummary, keys: &[&TimelineItem], size: [f32; 2], k: Sig) -> El {
    let key = format!("hero-{}", g.id);
    let (drawing, words, ticks) = with(|st| {
        place(st, s, (Kind::Hero, &key), g, size, k.bg, k);
        let slot = st.slots.get_mut(&key).expect("just placed");
        // Each where the line has its score, or by its clock where it doesn't.
        let when = |i: &TimelineItem| {
            let l = slot.series.as_ref()?;
            l.when(i.score.away, i.score.home).or_else(|| moment(&i.segment_label, i.league)).map(|t| t.min(l.now))
        };
        let stops: Vec<Stop> = keys.iter().filter_map(|i| Some(Stop { id: i.id.clone(), t: when(i)? })).collect();
        if slot.plays != stops {
            (slot.plays, slot.moving) = (stops, true);
        }
        let slot = &*slot;
        let name = |t: &crate::api::TeamRef| t.name.clone().unwrap_or_else(|| t.abbreviation.clone());
        let words = slot.series.as_ref().map(|s| s.words(&name(&g.away_team), &name(&g.home_team))).unwrap_or_default();
        let ticks: Vec<Tick> = slot.ticks.clone();
        (canvas_live(&slot.drawing).absolute(0.0, 0.0).size(size[0], size[1]).drawn_rect_into(&slot.rect), words, ticks)
    });
    let mut e = el().key("the-lead").role("img").label(words).size(size[0], size[1]).child(drawing);
    for Tick { name, at, shown, .. } in ticks {
        e = e.child(
            text(name)
                .font(TextStyle::new(11.0, 400.0).mono())
                .color(k.muted)
                .absolute(0.0, size[1] - 20.0)
                .live_offset(&at)
                .live_opacity(&shown)
                .a11y_hidden(),
        );
    }
    e = e.children(note(&key, size, k));
    e.claims_drag_axis(true).on_drag(move |_: &mut State, d: &mut Drag, tx: &mut Tx| {
        with(|st| st.finger(&key, d));
        tx.request_poll();
    })
}

/// "14–2 run", on a plate by the end of the line while it's news.
fn note(key: &str, size: [f32; 2], k: Sig) -> Option<El> {
    with(|st| {
        let now = st.now;
        let slot = st.slots.get(key)?;
        let age = now - slot.note.0;
        if !(0.0..NOTE).contains(&age) || slot.scrub.is_some() {
            return None;
        }
        let w = slot.note.1.chars().count() as f32 * 7.9 + 18.0;
        let y = slot.end[1] + if slot.note.2 { 22.0 } else { -46.0 };
        let plate = row()
            .key("run")
            .role("status")
            .absolute((slot.end[0] - w / 2.0).clamp(8.0, size[0] - w - 8.0), y.clamp(4.0, size[1] - 50.0))
            .size(w, 24.0)
            .radius(12.0)
            .center()
            .fill(k.fg)
            .transition(rune::Transition::offset(0.0, 0.0))
            .child(text(slot.note.1.clone()).font(TextStyle::new(12.0, 700.0).mono()).color(k.bg));
        Some(plate)
    })
}

impl Stage {
    fn finger(&mut self, key: &str, d: &Drag) {
        let now = self.now;
        let Some(slot) = self.slots.get_mut(key) else { return };
        let Some(series) = slot.series.clone() else { return };
        let dom = slot.cam.dom();
        let t = dom.a + d.x / d.w.max(1.0) * (dom.b - dom.a);
        let t = t.clamp(series.from(), series.now);
        slot.moving = true;
        match d.phase {
            Phase::Up => slot.back = Some((now, slot.scrub.unwrap_or(series.now))),
            _ => {
                (slot.back, slot.glide, slot.pick) = (None, None, None);
                slot.scrub = Some(t);
                self.strokes.clear();
            }
        }
    }
}

/// The key play the line stands at: the one stepped to, or the last before the finger; with none, the latest. And whether
/// the line is anywhere but now.
pub fn key_play(game: &str) -> Option<(String, bool)> {
    with(|st| {
        let slot = st.slots.get(&format!("hero-{game}"))?;
        let away = slot.scrub.is_some() && slot.back.is_none();
        let id = match (&slot.pick, slot.scrub.filter(|_| away)) {
            (Some(id), _) => id.clone(),
            (None, Some(t)) => slot.plays.iter().rev().find(|p| p.t <= t + 1e-3)?.id.clone(),
            _ => slot.plays.last()?.id.clone(),
        };
        Some((id, away))
    })
}

/// Take the line to a key play, and stay there; to None, back to now.
pub fn go(game: &str, play: Option<&str>) {
    with(|st| {
        let now = st.now;
        let Some(slot) = st.slots.get_mut(&format!("hero-{game}")) else { return };
        let Some(live) = slot.series.as_ref().map(|s| s.now) else { return };
        let from = slot.scrub.unwrap_or(live);
        let to = play.and_then(|id| slot.plays.iter().find(|p| p.id == id)).cloned();
        slot.moving = true;
        match to {
            Some(p) => (slot.pick, slot.glide, slot.back) = (Some(p.id), Some((now, from, p.t)), None),
            None => (slot.pick, slot.glide, slot.back) = (None, None, Some((now, from))),
        }
        st.strokes.clear();
    });
}

/// The score and clock under a finger on this Game's line.
pub fn past(game: &str) -> Option<((f64, f64), String)> {
    with(|st| {
        let slot = st.slots.get(&format!("hero-{game}"))?;
        let (series, t) = (slot.series.as_ref()?, slot.scrub?);
        Some((series.score(t), series.axis.label(t)))
    })
}

/// A figure whose digits roll when a score changes it, and which is orange until it cools: `name` finds it again.
pub fn figure(name: &str, value: String, font: TextStyle, ink: Color, k: Sig) -> El {
    with(|st| {
        let seen = st.seen;
        let height = (font.size * 1.12).round();
        // Its Game may have a score waiting to play: until then the old one stands.
        let waiting = st.queue.iter().any(|e| e.figures.iter().any(|f| f.0 == name));
        let now = st.now;
        let f = st.figures.entry(name.to_string()).or_insert_with(|| Figure {
            shown: value.clone(),
            was: value.clone(),
            at: NEVER,
            hot: false,
            cols: vec![],
            height,
            rect: Live::new([0.0; 4]),
            up: true,
            seen,
        });
        (f.seen, f.height) = (seen, height);
        if f.shown != value && !waiting {
            f.put(&value);
        }
        let hot = f.hot && f.age(now) < HOT;
        let ink = if hot { k.live } else { ink };
        let rolling = f.age(now) < ROLL && f.was != f.shown;
        let face = |c: char| text(c.to_string()).font(font).color(ink);
        let e = if rolling {
            let n = f.cols.len();
            let pad = |s: &str| format!("{s:>n$}").chars().collect::<Vec<_>>();
            let (a, b) = (pad(&f.was), pad(&f.shown));
            let mut r = row().h(height).clip_rounded(0.0).a11y_hidden();
            for (i, [old, new]) in f.cols.iter().enumerate() {
                r = r.child(match (a[i], b[i]) {
                    (p, q) if p == q => face(q),
                    (' ', q) => face(q).live_offset(new),
                    (p, ' ') => face(p).live_offset(old),
                    (p, q) => el().child(face(q).live_offset(new)).child(face(p).absolute(0.0, 0.0).live_offset(old)),
                });
            }
            r
        } else {
            text(f.shown.clone()).font(font).color(ink)
        };
        row().key(name.to_string()).drawn_rect_into(&f.rect).child(e)
    })
}

/// The strokes that cross the open Game's screen: over it, and out of every touch's way.
pub fn over(f: crate::phone::Frame) -> El {
    with(|st| {
        canvas_live(&st.over).key("strokes").absolute(0.0, 0.0).size(f.width, f.height).inert().a11y_hidden().drawn_rect_into(&st.over_rect)
    })
}

/// A view is about to be built: what it doesn't ask for again is gone from the screen.
pub fn begin(f: crate::phone::Frame) {
    with(|st| {
        st.seen += 1;
        st.height = f.height;
        st.still = f.still;
        st.dark = f.k.dark;
        st.spots_kit = Some(super::odds::kits(f.k)[0]);
    });
}

/// It's built.
pub fn end() {
    with(|st| {
        let seen = st.seen;
        st.slots.retain(|_, s| s.seen == seen);
        st.figures.retain(|_, f| f.seen == seen);
        st.fills.retain(|_, f| f.seen == seen);
        st.fill();
        let slots = &st.slots;
        st.queue.retain(|e| slots.contains_key(&e.slot));
    });
}

/// The app went behind another, or came back.
pub fn on_visibility(visible: bool) {
    with(|st| {
        st.queue.clear();
        st.strokes.clear();
        st.lands.clear();
        if visible {
            st.settled = NEVER;
            st.was_on = false;
        }
    });
}

/// The frame's part: what changed starts to move, and what's moving takes a step. True when the view has to be built
/// again (a figure has cooled, a plate is due or done).
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let visible = tx.window_visible();
    if visible {
        ask_for_lines(s);
    }
    with(|st| {
        let dt = ((now - st.now) as f32).clamp(0.0, 0.05);
        let was = st.now;
        st.now = now;
        if visible {
            let still = st.still;
            if st.pill.k.is_some() && st.pill.step(dt, still) {
                tx.wake_after(Duration::ZERO);
            }
        }
        if st.slots.is_empty() && st.figures.is_empty() && st.fills.is_empty() && !matches!(s.phone.nav.top(), Page::Prediction(_)) {
            st.bet = None;
            return false;
        }
        // Connected, in front and settled: only then is a score news.
        let on = visible && matches!(s.conn, Conn::Live | Conn::Demo) && !s.page_loading;
        if on && !st.was_on {
            st.settled = now;
            st.saving = saving();
        }
        st.was_on = on;
        let news = on && now - st.settled > if s.is_demo() { 0.5 } else { SETTLING };
        st.news = news;
        st.learn(s);
        st.bet(s, news);
        let top = s.phone.nav.top().clone();
        let shown = |slot: &Slot| match (&top, slot.kind) {
            (Page::Home, Kind::Tile) | (Page::Prediction(_), Kind::Strip) => true,
            (Page::Game(id), Kind::Hero) => *id == slot.game,
            _ => false,
        };
        let keys: Vec<(String, String, bool)> = st.slots.iter().map(|(k, v)| (k.clone(), v.game.clone(), shown(v))).collect();
        for (key, id, shown) in &keys {
            let read = nav::game(s, id).and_then(Load::ready).map(|d| &d.game);
            if let Some(g) = nav::fresh(s, id, read) {
                st.sync(key, g, news && *shown);
            }
        }
        if !visible {
            return false;
        }
        let mut again = false;
        if now >= st.busy && !st.queue.is_empty() {
            let ev = st.queue.remove(0);
            st.begin(ev);
            again = true;
        }
        let mut next: Option<f64> = None;
        let mut soon = |at: f64| next = Some(next.map_or(at, |n: f64| n.min(at)));
        if !st.queue.is_empty() {
            soon(st.busy);
        }
        if st.fill() {
            soon(st.filling);
        }
        let (still, saving, height) = (st.still, st.saving, st.height);
        for (key, _, shown) in &keys {
            let slot = st.slots.get_mut(key).expect("held");
            if slot.kind == Kind::Hero && *shown && slot.live && slot.on_screen(height) && slot.scrub.is_none() && !still && !saving {
                if now - slot.beat >= BEAT {
                    slot.beat = now;
                }
                soon(slot.beat + BEAT);
            }
            for at in [slot.note.0, slot.note.0 + NOTE] {
                again |= was < at && at <= now;
                if at > now {
                    soon(at);
                }
            }
            let held = slot.scrub.is_some();
            let gliding = slot.glide.is_some();
            if slot.step(now, dt, still, saving) && (*shown || slot.kind == Kind::Hero) {
                soon(now);
            }
            again |= held && slot.scrub.is_none() || slot.back.is_some() || gliding;
        }
        for f in st.figures.values_mut().filter(|f| f.hot) {
            let age = f.age(now);
            if age < ROLL && !still {
                f.step(now);
                soon(now);
            } else if age - dt < ROLL && !still || age >= HOT {
                again = true;
            }
            if age >= HOT {
                f.hot = false;
            } else {
                soon(f.at + if age < ROLL { ROLL } else { HOT } as f64);
            }
        }
        let long = |hold| ribbon::stroke_time(TO_SCORE, hold);
        let had = !st.strokes.is_empty() || !st.lands.is_empty();
        st.lands.retain(|l| ((now - l.at) as f32) < long(1.0).max(ROUND * 1.6));
        st.strokes.retain(|s| ((now - s.at) as f32) < long(1.0));
        if had {
            let off = st.over_rect.get();
            let dark = st.slots.values().next().is_none_or(|s| s.dark);
            let (strokes, slots, figures) = (&st.strokes, &st.slots, &st.figures);
            let st = &*st;
            DRAWN.set(DRAWN.get() + 1);
            st.over.update(|mut shape| {
                for l in &st.lands {
                    shape = st.land(shape, l, off);
                }
                for s in strokes {
                    let (Some(slot), Some(f)) = (slots.get(&s.slot), figures.get(&s.figure)) else { continue };
                    let (r, h) = (f.rect.get(), slot.rect.get());
                    if h[1] + h[3] < r[1] + r[3] || r[2] <= 0.0 {
                        continue;
                    }
                    let (x, y) = (h[0] + slot.end[0] - off[0], h[1] + slot.end[1] - 8.0 - off[1]);
                    let (l, w, foot) = (r[0] - off[0], r[2], r[1] + r[3] + 3.0 - off[1]);
                    let far = if x > l + w / 2.0 { l } else { l + w };
                    let track = Track::new(&[[x, y.max(foot + 1.0)], [x, foot], [far, foot]], 16.0);
                    shape = ribbon::stroke(
                        shape,
                        &track,
                        s.kit,
                        (now - s.at) as f32,
                        Going { time: TO_SCORE, tail: 90.0, hold: w, width: 3.5 },
                        dark,
                    );
                }
                shape
            });
            soon(now);
        }
        if let Some(at) = next {
            // Low Power Mode has half the frames.
            tx.wake_after(Duration::from_secs_f64((at - now).max(if saving { 1.0 / 30.0 } else { 0.0 })));
        }
        again
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_ask_together_and_not_again_at_once() {
        let mut a = Asking::default();
        let ids = || (0..50).map(|i| format!("gm_{i:02}"));
        assert_eq!(a.next(ids(), 0.0).len(), LINES_AT_ONCE);
        assert!(a.next(ids(), 1.0).is_empty(), "one on its way");
        a.busy = false;
        assert_eq!(a.next(ids(), 1.0).len(), 10, "the rest");
        a.busy = false;
        assert!(a.next(ids(), 2.0).is_empty() && !a.busy);
        assert_eq!(a.next(ids(), ASK_AGAIN + 0.5).len(), LINES_AT_ONCE);
        a.busy = false;
        a.missing = true;
        assert!(a.next(ids(), 1.0e6).is_empty(), "a server without it isn't asked again");
    }
}
