//! Predictions (predictions/PredictionsScreen.tsx, PredictionPortfolio.tsx): under the Predictions
//! Scope, its cards, the portfolio and the Sharp picks banner; and from the account, everything:
//! what's open, Sharp picks, the Record, the Kalshi connection, and what has settled. Read-only:
//! nothing here sells (docs/design/iphone.md, "Builds").

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Utc;
use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};

use super::ask::{self, Service};
use super::kalshi::*;
use super::nav::{self, Page};
use super::{Frame, TOUCH, icons, odds, record, sharp, timeline};
use crate::api::accounts::{Prediction, oldest_price};
use crate::api::entity::EntityRead;
use crate::api::sharp::PriceDisplay;
use crate::api::{GameDetail, GameSummary};
use crate::app::{Load, State};
use crate::backend::Request;
use crate::live::Conn;
use crate::timeline::{Narrow, is_live};
use crate::ui::format::*;
use crate::ui::signal::*;
use crate::ui::theme::*;
use crate::ui::{images, narrowing};

/// Odds change on the server each minute; ask a little more often (queries.ts `REFRESH_MS`).
const REFRESH: Duration = Duration::from_secs(30);
/// The Record and Sharp picks, when their screen is opened again after this long.
const RECORD_REFRESH: Duration = Duration::from_secs(300);
/// A live Game's box score, inside a Prediction.
const GAME_REFRESH: Duration = Duration::from_secs(20);

/// The Predictions screens, as the Viewer left them.
#[derive(Default)]
pub struct Look {
    /// Every open Prediction at once is up.
    pub portfolio: bool,
    /// The Sharp picks banner is open, and the slate it was last put away for.
    pub banner: bool,
    pub dismissed: Option<String>,
    /// A custom range's day being picked: its first (else its last), and the month shown.
    pub picking: Option<(bool, chrono::NaiveDate)>,
    /// The Games of the Predictions looked at.
    pub games: HashMap<String, Load<Box<GameDetail>>>,
    /// Which of a Prediction's Games is open, once the Viewer has chosen (None: all shut).
    pub open_game: HashMap<String, Option<String>>,
    /// The combo's Leg that's open: whose, and which.
    pub open_leg: Option<(String, usize)>,
    /// Each odds chart's window and the play picked on it.
    pub odds: HashMap<String, odds::View>,
    asked: Option<Instant>,
    record_asked: Option<Instant>,
    #[cfg(debug_assertions)]
    land: Option<f64>,
    game_asked: Option<(String, Instant)>,
}

impl Look {
    /// In front again: what's shown is old.
    pub fn look_again(&mut self) {
        self.asked = None;
    }

    /// Nothing of one Viewer's is left for the next.
    pub fn signed_out(&mut self) {
        if !self.games.is_empty() || !self.odds.is_empty() || self.portfolio || self.asked.is_some() {
            *self = Look { dismissed: self.dismissed.take(), ..Look::default() };
        }
    }
}

// ---------------------------------------------------------------- Reading

/// While something of Predictions is on screen: read what isn't here yet, and the odds again.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let top = s.phone.nav.top().clone();
    let here = match &top {
        Page::Home => s.scope == "predictions",
        Page::Predictions | Page::Prediction(_) => true,
        _ => false,
    };
    if !here || s.query.is_none() {
        return false;
    }
    let mut changed = false;
    // A development build's demo can win a Leg, then all of it, to look at how it moves.
    #[cfg(debug_assertions)]
    if s.is_demo() && std::env::var_os("SPORTSLINE_LAND").is_some() {
        let now = super::line::stage::clock();
        let secs = now - *s.phone.predictions.land.get_or_insert(now);
        tx.wake_after(Duration::from_millis(100));
        if let Load::Ready((p, _)) = &mut s.preds
            && let Some(p) = p.predictions.iter_mut().find(|p| p.id == "pr_3" && p.status == "open")
        {
            if secs > 3.0 && p.legs[1].status == "pending" {
                (p.legs[1].status, p.legs[1].chance, changed) = ("won".into(), None, true);
            }
            if secs > 6.0 {
                (p.legs[0].status, p.legs[0].chance, changed) = ("won".into(), None, true);
                (p.status, p.result, p.payout, p.pnl) = ("settled".into(), Some("won".into()), Some(60.0), Some(52.5));
            }
        }
    }
    if matches!(s.preds, Load::Idle) {
        s.load_predictions();
        changed = true;
    }
    if !matches!(top, Page::Prediction(_)) && matches!(s.more.slate, Load::Idle) {
        s.load_sharp();
        s.phone.predictions.record_asked = Some(Instant::now());
        changed = true;
    }
    if let Page::Prediction(id) = &top
        && find(s, id).is_some()
    {
        changed |= !s.more.odds.contains_key(id);
        s.read_life(id, false);
        changed |= read_game(s, id, tx);
    }
    if s.conn != Conn::Live {
        return changed;
    }
    if s.phone.predictions.asked.is_none() && s.preds.ready().is_none() {
        s.phone.predictions.asked = Some(Instant::now()); // the first read is on its way
    }
    let mut asked = s.phone.predictions.asked;
    if nav::due(&mut asked, REFRESH, tx) {
        s.reread_predictions(false);
        if let Page::Prediction(id) = &top {
            s.read_life(id, true);
        }
    }
    s.phone.predictions.asked = asked;
    if top == Page::Predictions {
        let mut asked = s.phone.predictions.record_asked;
        if nav::due(&mut asked, RECORD_REFRESH, tx) {
            s.reread_record();
        }
        s.phone.predictions.record_asked = asked;
    }
    changed
}

/// The Game open inside a Prediction: read when it opens, and its box score while it's live.
fn read_game(s: &mut State, prediction: &str, tx: &mut Tx) -> bool {
    let Some(id) = find(s, prediction).and_then(|p| open_game(s, p)) else { return false };
    let live = s.tl.games.get(&id).is_some_and(is_live);
    let known = s.phone.predictions.games.contains_key(&id);
    let mut at = s.phone.predictions.game_asked.as_ref().filter(|(g, _)| *g == id).map(|(_, at)| *at);
    if known && !(live && s.conn == Conn::Live && nav::due(&mut at, GAME_REFRESH, tx)) {
        return false;
    }
    s.phone.predictions.game_asked = Some((id.clone(), Instant::now()));
    s.phone.predictions.games.entry(id.clone()).or_insert(Load::Loading);
    s.request(Request::Entity(EntityRead::Game(id)));
    !known
}

/// A Prediction's Games, each once.
pub fn games(p: &Prediction) -> Vec<&GameSummary> {
    let mut all: Vec<&GameSummary> = vec![];
    for g in p.legs.iter().filter_map(|l| l.game.as_ref()) {
        if !all.iter().any(|x| x.id == g.id) {
            all.push(g);
        }
    }
    all
}

/// The one that's open: the Viewer's choice, else one being played, else the first.
pub fn open_game(s: &State, p: &Prediction) -> Option<String> {
    // A combo's is only read for the Leg that's open, for its Player's line.
    if p.kind == "combo" {
        let l = p.legs.get(super::legs::open_leg(s, p)?)?;
        return l.game.as_ref().filter(|_| l.player_id.is_some()).map(|g| g.id.clone());
    }
    if let Some(chosen) = s.phone.predictions.open_game.get(&p.id) {
        return chosen.clone();
    }
    let all = games(p);
    all.iter().find(|g| nav::fresh(s, &g.id, Some(g)).is_some_and(is_live)).or(all.first()).map(|g| g.id.clone())
}

/// Read what's stored again, for the screen that's up; `asked` for by a pull, a failure is said.
pub fn reread(s: &mut State, top: &Page, asked: bool) {
    s.phone.predictions.asked = Some(Instant::now());
    s.reread_predictions(asked);
    match top {
        Page::Prediction(id) => {
            s.read_life(id, true);
            s.phone.predictions.game_asked = None;
        }
        Page::Predictions => s.reread_record(),
        _ => {}
    }
}

/// Ask again for whatever of a screen couldn't be read.
pub fn retry(s: &mut State, page: &Page) {
    if matches!(s.preds, Load::Failed(_)) {
        s.load_predictions();
    }
    match page {
        Page::Prediction(id) => {
            s.read_life(&id.clone(), true);
            s.phone.predictions.games.retain(|_, l| !matches!(l, Load::Failed(_)));
        }
        Page::Predictions => {
            if matches!(s.more.slate, Load::Failed(_)) {
                s.load_sharp();
            } else if s.more.record.as_ref().is_some_and(|(_, l)| matches!(l, Load::Failed(_))) {
                s.load_record();
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- Under the Scope

/// The open Predictions as cards in a rail, and the portfolio. A tap narrows the feed to one; the
/// one it's narrowed to opens (LiveBoard's `onPick`).
pub fn board(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let page = col().key("board").w_full().min_w(0.0).gap(8.0);
    let all = match &s.preds {
        Load::Ready((p, _)) => p,
        Load::Failed(why) => {
            return Some(page.child(nav::trouble("predictions-error", "Couldn’t load your Predictions.", why, State::load_predictions, k)));
        }
        _ => return Some(page.child(nav::waiting("your Predictions", &[150.0], k))),
    };
    let options = s.narrow_options();
    if !all.linked || options.is_empty() {
        return None;
    }
    let portfolio = nav::small_key("portfolio-open", "Portfolio ›", k).label("Portfolio").on_press(|s: &mut State| {
        s.phone.predictions.portfolio = true;
    });
    let width = if options.len() == 1 { f.width - 32.0 } else { (f.width - 64.0).min(264.0) };
    let mut rail = row().key("cards").px(16.0).pb(20.0).mb(-20.0).gap(8.0).role("list").label("Narrow to a Prediction");
    let only = options.len() == 1;
    for n in options {
        let Some(card) = narrowing::phone_card(s, &n, width, k) else { continue };
        rail = rail.child(card.on_press(move |s: &mut State, tx: &mut Tx| {
            let Narrow::Prediction(id) = &n else { return };
            if only || s.view.narrow.as_ref() == Some(&n) {
                nav::open(s, Page::Prediction(id.clone()), tx);
            } else {
                tx.haptic(rune::Haptic::Selection);
                s.narrow(Some(n.clone()));
            }
        }));
    }
    Some(page.child(section_label("Predictions", None, Some(portfolio), k)).child(row().mx(-16.0).child(rail.scroll_x().w(0.0).grow(1.0))))
}

/// What the feed is narrowed to: open it, or go back to all of them.
pub fn narrowed(s: &State, k: Sig) -> Option<El> {
    let n = s.view.narrow.as_ref()?;
    let (page, name) = match n {
        Narrow::Prediction(id) => (Page::Prediction(id.clone()), "This Prediction"),
        Narrow::Matchup(id) => (Page::League(id.clone()), "This Matchup"),
    };
    let what = narrowing::summary(s, n).unwrap_or_else(|| name.into());
    Some(
        well(col(), k)
            .key("narrowed")
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .px(14.0)
            .pt(10.0)
            .pb(4.0)
            .radius(14.0)
            .child(label("Only", k))
            .child(wrapping(what).font(TEXT_SM_SEMI).color(k.fg))
            .child(
                row()
                    .gap(8.0)
                    .child(
                        nav::small_key("narrowed-open", "Open it ›", k)
                            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, page.clone(), tx)),
                    )
                    .child(nav::small_key("show-all", "Show all", k).on_press(|s: &mut State| s.narrow(None))),
            ),
    )
}

/// Where a Scope would be, before it's set up (timeline/ScopePrompt.tsx).
pub fn setup(s: &State, what: &str, k: Sig) -> Option<El> {
    match what {
        "predictions" => Some(link(s, "scope-setup", k)),
        "fantasy" => Some(super::fantasy::link(s, "scope-setup", k)),
        "fantasy-matchups" => Some(super::fantasy::no_matchups(k)),
        "following" => Some(
            panel(k).key("scope-setup").padding(16.0).gap(6.0).child(wrapping("Nothing followed yet").font(TITLE).color(k.fg)).child(
                row()
                    .gap(10.0)
                    .child(nav::small_key("setup-pick", "Pick Teams", k).on_press(super::following::open_picker))
                    .child(nav::small_key("setup-all", "All games ›", k).on_press(|s: &mut State| s.select_scope("all"))),
            ),
        ),
        _ => None,
    }
}

/// No Kalshi account yet. Linking takes a key made on Kalshi's site, so it stays on the web.
fn link(s: &State, key: &'static str, k: Sig) -> El {
    let site = format!("{}/predictions", s.config.base);
    panel(k)
        .key(key)
        .padding(16.0)
        .gap(8.0)
        .child(row().gap(8.0).center_y().child(icon(&icons::PREDICTIONS, 16.0).color(k.muted)).child(label("Not linked", k)))
        .child(wrapping("Link Kalshi").font(TITLE).color(k.fg))
        .child(row().child(link_key("link-kalshi", "Link on the web", "Open Predictions on the web", site, k)))
}

// ---------------------------------------------------------------- Everything

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let title = text("Predictions").font(TITLE).color(k.fg);
    let mut body = col().gap(24.0);
    body = body.children(reading_again(s, k));
    let done = |body: El| nav::screen("predictions", None, title, None, body, f, |e| e.on_scroll_offset(timeline::on_pull));
    let all = match &s.preds {
        Load::Ready((p, _)) => p,
        Load::Failed(why) => {
            return done(body.child(nav::trouble(
                "predictions-error",
                "Couldn’t load your Predictions.",
                why,
                |s| {
                    nav::retry_failed(s);
                },
                k,
            )));
        }
        _ => return done(body.child(nav::waiting("your Predictions", &[220.0, 120.0, 120.0, 120.0], k))),
    };
    if !all.linked {
        return done(body.child(link(s, "not-linked", k)));
    }
    let (open, past): (Vec<&Prediction>, Vec<&Prediction>) = all.predictions.iter().partition(|p| p.status == "open");
    if let Some(c) = all.connection.as_ref().filter(|c| c.status == "error") {
        let site = format!("{}/predictions", s.config.base);
        body = body.child(
            well(col(), k)
                .key("kalshi-error")
                .role("alert")
                .w_full()
                .padding(14.0)
                .gap(3.0)
                .radius(18.0)
                .child(wrapping("Kalshi isn’t answering").font(TEXT_SM_SEMI).color(k.fg))
                .children(c.last_error.clone().map(|why| wrapping(why).font(TEXT_XS).color(k.muted)))
                .child(row().pt(6.0).child(link_key("kalshi-fix", "Check the key", "Check the Kalshi key on the web", site, k))),
        );
    }
    #[cfg(feature = "cash-out")]
    {
        body = body.children(super::cash_out::rows(s, None, k));
    }
    if !open.is_empty() {
        body = body.child(summary(s, &open, f));
    }
    body = body.child(opened(s, &open, f)).children(sharp::section(s, f)).child(record::section(s, f)).child(connection(s, f));
    if !past.is_empty() {
        body = body.child(settled(&past, k));
    }
    done(body)
}

/// Said while a pull's answer is on its way.
pub fn reading_again(s: &State, k: Sig) -> Option<El> {
    (s.more.rereading == Some(true) || s.phone.ask.reading(Service::Kalshi)).then(|| timeline::reading_again(k))
}

struct Totals {
    staked: f64,
    worth: f64,
    pays: f64,
    profit: Option<Profit>,
}

fn totals(open: &[&Prediction]) -> Totals {
    let priced: Vec<(f64, f64)> = open.iter().filter_map(|p| Some((p.value?, p.cost))).collect();
    let worth = priced.iter().map(|p| p.0).sum();
    Totals {
        staked: open.iter().map(|p| p.cost).sum(),
        worth,
        pays: open.iter().map(|p| p.most()).sum(),
        profit: profit((!priced.is_empty()).then_some(worth), priced.iter().map(|p| p.1).sum()),
    }
}

/// How what they're worth moved over the last day, by their Odds' kept history.
fn day_change(open: &[&Prediction]) -> Option<f64> {
    let moved: Vec<f64> = open.iter().filter_map(|p| Some(p.contracts * (p.chance? - p.history.first()?.chance))).collect();
    (!moved.is_empty()).then(|| moved.iter().sum())
}

/// What cashing everything out would bring, how that moved today, and what's staked. It opens the
/// portfolio.
fn summary(s: &State, open: &[&Prediction], f: Frame) -> El {
    let k = f.k;
    let t = totals(open);
    let old = oldest_price(open.iter().copied(), Utc::now());
    let on = open.iter().filter(|p| live(p)).count();
    let light = if on > 0 { led_lit(8.0) } else { led_off(k) };
    let day = match day_change(open) {
        Some(d) => text(format!("{} {} today", arrow(d), money(d))).font(TextStyle::new(12.0, 700.0).mono()).color(money_ink(d, k)),
        None => label(if t.profit.is_some() { "Not priced today" } else { "Staked" }, k),
    };
    let count = if on > 0 { format!("{} open · {on} live", open.len()) } else { format!("{} open", open.len()) };
    let pl = match t.profit {
        Some(p) => text(p.text(s)).font(TEXT_SM_SEMI).color(money_ink(p.dollars, k)),
        None => text("—").font(TEXT_SM_SEMI).color(k.fg),
    };
    let fact = |d: f64| text(money(d)).font(TEXT_SM_SEMI).color(k.fg);
    panel(k)
        .key("portfolio")
        .role("button")
        .label("Your portfolio")
        .focusable(true)
        .press_scale(0.99)
        .padding(16.0)
        .gap(12.0)
        .on_press(|s: &mut State| s.phone.predictions.portfolio = true)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(light)
                        .child(label(old.map_or("Portfolio · Kalshi".into(), |age| format!("Portfolio · Kalshi · {age}")), k)),
                )
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted)),
        )
        .child(figure(money(if t.profit.is_some() { t.worth } else { t.staked }), 52.0, f.width - 66.0).key("portfolio-figure").color(k.fg))
        .child(row().w_full().gap(8.0).justify_between().flex_wrap().child(day).child(label(count, k)))
        .child(el().w_full().h(1.0).fill(k.border))
        .child(facts(vec![("Staked", fact(t.staked), None), ("P&L", pl, None), ("If all win", fact(t.pays), None)], f, k))
}

fn opened(s: &State, open: &[&Prediction], f: Frame) -> El {
    let k = f.k;
    let count = (!open.is_empty()).then(|| label(open.len().to_string(), k));
    let mut c = col().key("open-predictions").w_full().min_w(0.0).gap(10.0).child(section_label("Open", None, count, k));
    if open.is_empty() {
        return c.child(super::game::quiet("none-open", "No open Predictions.", k));
    }
    for p in open {
        c = c.child(open_panel(s, p, f));
    }
    c
}

fn opens(e: El, p: &Prediction, key: String) -> El {
    let id = p.id.clone();
    let not = if p.side == "no" { "Not: " } else { "" };
    e.key(key)
        .role("button")
        .label(format!("{not}{}", p.title))
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Prediction(id.clone()), tx))
}

fn open_panel(s: &State, p: &Prediction, f: Frame) -> El {
    let k = f.k;
    let game = lead_game(p).and_then(|g| nav::fresh(s, &g.id, Some(g)));
    let combo = p.kind == "combo";
    let what = match game {
        _ if combo => format!("Combo · {} legs", p.legs.len()),
        Some(g) => format!("Single · {}", g.league.label()),
        None => "Single".into(),
    };
    let mut head = row().w_full().min_w(0.0).gap(8.0).justify_between().center_y().child(label(what, k));
    if live(p) {
        let at = game.filter(|_| !combo).and_then(|g| g.situation.as_ref()).map_or("Live".into(), |x| x.segment_label.clone());
        head = head.child(row().gap(6.0).center_y().child(led_lit(8.0)).child(label(at, k)));
    }
    let mut worth = col().items_end().gap(4.0).child(text(p.chance.map_or("—".into(), pct)).font(num_style(20.0)).color(k.fg));
    if let Some(d) = profit(p.value, p.cost) {
        worth = worth.child(text(format!("{} {}", arrow(d.dollars), d.text(s))).font(TEXT_XS_SEMI).color(money_ink(d.dollars, k)));
    }
    let name = title(&p.side, &p.title, TextStyle::new(15.0, 600.0).lh(20.0), k).w(0.0).grow(1.0).max_lines(4);
    let mut c = opens(panel(k), p, format!("pred-{}", p.id))
        .press_scale(0.99)
        .padding(16.0)
        .gap(10.0)
        .child(head)
        .child(row().w_full().min_w(0.0).gap(12.0).child(name).child(worth));
    if combo {
        let won = p.legs.iter().filter(|l| l.state() == "won").count();
        c = c.child(leg_bar(&p.legs, 8.0, k)).child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .flex_wrap()
                .child(label(format!("{won} of {} in", p.legs.len()), k))
                .child(label(format!("{} to win {}", money(p.cost), money(p.most())), k)),
        );
    }
    c = c.children(odds_meter(p, f, k));
    match p.legs.first().and_then(|l| l.progress.as_ref()).filter(|_| !combo) {
        Some(pr) => c.child(progress(pr, &p.side, false, false, k)),
        None => c,
    }
}

/// Whether its title takes two lines on a card that wide.
pub(crate) fn wraps(p: &Prediction, width: f32) -> bool {
    // Near enough; a title it's wrong about still shows whole.
    let not = if p.side == "no" { "Not: " } else { "" };
    super::legs::width_of(&format!("{not}{}", p.title)) > width - 28.0
}

/// An open one as a card `width` across: what it is, where it stands, its Odds and what cashing out would make, and its
/// line along the foot. Every kind has the same rows; `long` is whether one beside it has a title of two lines.
pub(crate) fn card(p: &Prediction, width: f32, long: bool, k: Sig) -> El {
    let combo = p.kind == "combo";
    let game = lead_game(p).filter(|_| !combo);
    let what = match game {
        _ if combo => format!("Combo · {} legs", p.legs.len()),
        Some(g) => format!("{} @ {}", g.away_team.abbreviation, g.home_team.abbreviation),
        None => "Single".into(),
    };
    let at = game.map(|g| match g.situation.as_ref().filter(|_| is_live(g)) {
        Some(x) => x.segment_label.clone(),
        None => game_status(g),
    });
    let mut head = row().w_full().min_w(0.0).h(15.0).gap(7.0).center_y();
    if live(p) {
        head = head.child(led_lit(8.0));
    }
    head = head.child(label(what, k)).child(el().w(0.0).grow(1.0)).children(at.map(|t| label(t, k).truncate().shrink().min_w(0.0)));
    let up = profit(p.value, p.cost);
    let worth = match p.price_age(Utc::now()) {
        Some(age) => format!("Worth {} {age}", p.value.map_or("—".into(), money)),
        None => format!("Cash out {}", p.value.map_or("—".into(), money)),
    };
    // On a narrow phone with large text the two don't fit side by side, and an amount is never cut short.
    let narrow = width < 230.0;
    let chance = text(p.chance.map_or("—".into(), pct)).font(num_style(30.0)).color(k.fg);
    let made = up.map(|d| text(change(d.dollars)).font(TEXT_SM_SEMI).color(money_ink(d.dollars, k)));
    let worth = label(worth, k);
    let side = row().w_full().min_w(0.0).gap(8.0).items_end().justify_between().child(chance);
    let figures = if narrow {
        col().w_full().min_w(0.0).gap(4.0).child(side.children(made.map(|m| m.mb(4.0)))).child(worth.wrap().min_w(0.0))
    } else {
        side.child(col().items_end().min_w(0.0).gap(2.0).pb(2.0).children(made).child(worth))
    };
    // Where it stands: a combo's Legs, a Player's count, else the Game's score.
    let bar = |said: String, bar: El| {
        row()
            .w_full()
            .min_w(0.0)
            .h(15.0)
            .gap(10.0)
            .center_y()
            .child(label(said, k).shrink_by(0.0))
            .child(col().w(0.0).grow(1.0).min_w(0.0).child(bar))
    };
    let count = p.legs.first().and_then(|l| l.progress.as_ref()).filter(|_| !combo);
    let stands = match (count, game) {
        (Some(pr), _) => {
            let share = pr.current.max(0.0) / pr.target.max(1.0);
            let parts = if pr.target.fract() == 0.0 && (2.0..=12.0).contains(&pr.target) { pr.target as usize } else { 12 };
            Some(bar(count_words(pr), segmented_meter(share, parts, true, k)))
        }
        _ if combo => {
            let won = p.legs.iter().filter(|l| l.state() == "won").count();
            Some(bar(format!("{won} of {} in", p.legs.len()), leg_bar(&p.legs, 6.0, k)))
        }
        (_, Some(g)) if g.status != "scheduled" && g.status != "postponed" => {
            let said = format!("{} {} – {} {}", g.away_team.abbreviation, num(g.score.away), num(g.score.home), g.home_team.abbreviation);
            Some(row().h(15.0).center_y().child(label(said, k)))
        }
        _ => Some(row().h(15.0).center_y().child(label(format!("{} to win {}", money(p.cost), money(p.most())), k))),
    };
    let (lines, room) = if wraps(p, width) { (2, 0.0) } else { (1, if long { 20.0 } else { 0.0 }) };
    let name = title(&p.side, &p.title, TEXT_SM_SEMI.lh(20.0), k).max_lines(2).min_h(20.0 * lines as f32);
    let c = col().w_full().min_w(0.0).child(head).child(name.mt(8.0)).children(stands.map(|e| e.mt(4.0))).child(figures.mt(8.0));
    let ground = k.glass.map_or(k.surface, |g| g.bottom);
    match super::line::odds::line(p, [width, 48.0 + room], ground, live(p), k) {
        Some(l) => c.child(row().mx(-14.0).mt(6.0).mb(-12.0).child(l)),
        None => c,
    }
}

/// Settled ones as hairline rows, drawn as they come near.
fn settled(past: &[&Prediction], k: Sig) -> El {
    let mut list = panel(k).key("settled-list").role("list").label("Settled");
    for (i, p) in past.iter().enumerate() {
        let hit = p.legs.iter().filter(|l| l.status == "won").count();
        let combo = if p.kind == "combo" && !p.legs.is_empty() { format!("{hit}/{} legs · ", p.legs.len()) } else { String::new() };
        let mut right = col().items_end().gap(1.0).child(label(
            match p.outcome() {
                "Voided" => "Void",
                r => r,
            },
            k,
        ));
        if let Some(d) = p.pnl {
            right = right.child(text(change(d)).font(TEXT_SM_SEMI).color(money_ink(d, k)));
        }
        let e = opens(row(), p, format!("settled-{}", p.id))
            .w_full()
            .min_w(0.0)
            .min_h(60.0)
            .px(16.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .child(text(if p.result.as_deref() == Some("won") { "●" } else { "○" }).font(TEXT_XS).color(k.fg))
            .child(
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(title(&p.side, &p.title, TEXT_SM_SEMI, k).max_lines(2))
                    .child(label(format!("{combo}{} in", money(p.cost)), k)),
            )
            .child(right);
        list = list.child(super::player::ruled(e, i + 1 == past.len(), k));
    }
    col()
        .key("settled")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(section_label("Settled", None, Some(label(past.len().to_string(), k)), k))
        .child(list)
}

/// The Kalshi connection, and how its prices read.
fn connection(s: &State, f: Frame) -> El {
    let k = f.k;
    let c = s.preds.ready().and_then(|(p, _)| p.connection.as_ref());
    let ok = c.is_some_and(|c| c.status == "ok");
    let said = match c {
        Some(c) if !ok => c.last_error.clone().unwrap_or_else(|| "Last read failed".into()),
        Some(c) if c.synced_at.is_none() => "Reading…".into(),
        Some(_) => "Connected".into(),
        None => String::new(),
    };
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(wrapping("Kalshi").font(TEXT_SM_SEMI).color(k.fg))
        .child(wrapping(said).font(TEXT_XS).color(k.muted));
    let site = format!("{}/predictions", s.config.base);
    let account = panel(k).key("kalshi-account").child(
        row()
            .w_full()
            .min_w(0.0)
            .px(16.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(4.0).fill(if ok { k.gain } else { k.negative }))
            .child(words)
            .child(link_key("kalshi-manage", "Manage", "Manage the connection on the web", site, k)),
    );
    let shown = s.more.price_display;
    let prices = col().w_full().gap(8.0).child(text("Show prices as").font(TEXT_SM).color(k.fg)).child(choice(
        "price-display",
        "Show prices as",
        &[(PriceDisplay::Cents, "Cents"), (PriceDisplay::Multiplier, "Multiplier")],
        shown,
        State::set_price_display,
        k,
    ));
    let _ = f;
    let changes = s.phone.ask.can_save(Service::Kalshi).then(|| {
        col().w_full().gap(8.0).child(text("Show P&L as").font(TEXT_SM).color(k.fg)).child(choice(
            "change-display",
            "Show P&L as",
            &[(false, "Dollars"), (true, "Percent")],
            s.phone.ask.percent().unwrap_or_else(|| percent_saved(s)),
            ask::show_percent,
            k,
        ))
    });
    col()
        .key("kalshi")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(section_label("Kalshi", None, None, k))
        .child(account)
        .child(prices)
        .children(changes)
}

// ---------------------------------------------------------------- Sheets

/// The portfolio, or a day being picked for the Record.
pub fn sheets(s: &State, f: Frame) -> Option<El> {
    if s.phone.predictions.portfolio {
        return Some(super::sheet("portfolio-sheet", "Portfolio", f, portfolio(s, f), |s| s.phone.predictions.portfolio = false));
    }
    record::day_sheet(s, f)
}

fn portfolio(s: &State, f: Frame) -> El {
    let k = f.k;
    let open: Vec<&Prediction> =
        s.preds.ready().map(|(p, _)| p.predictions.iter().filter(|p| p.status == "open").collect()).unwrap_or_default();
    let t = totals(&open);
    let fact = |d: f64| text(money(d)).font(TextStyle::new(16.0, 600.0).features("\"tnum\"")).color(k.fg);
    let worth = if t.profit.is_some() { fact(t.worth) } else { text("—").font(TEXT_SM_SEMI).color(k.fg) };
    let up = t.profit.map(|p| text(p.text(s)).font(TEXT_XS_SEMI).color(money_ink(p.dollars, k)));
    let old = oldest_price(open.iter().copied(), Utc::now()).map_or("Cash out now".into(), |age| format!("Worth {age}"));
    let sums = facts(vec![("Staked", fact(t.staked), None), (old.as_str(), worth, up), ("If all win", fact(t.pays), None)], f, k);
    let mut list = col().key("portfolio-rows").w_full().min_w(0.0).role("list").label("Open Predictions");
    for (i, p) in open.iter().enumerate() {
        list = list.child(super::player::ruled(portfolio_row(s, p, k), i + 1 == open.len(), k));
    }
    let body =
        col().w_full().min_w(0.0).gap(12.0).pb(4.0).child(well(col(), k).w_full().padding(12.0).radius(14.0).child(sums)).child(list);
    let all = super::wide_key("portfolio-all", "Record and settled", false, k)
        .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::Predictions, tx));
    let room = f.height / f.zoom - f.top - f.bottom - 190.0;
    let rows = col().key("portfolio-scroll").w_full().max_h(room).min_h(0.0).child(body).scroll(ScrollSpec::default());
    let mut c = col().w_full().gap(12.0).child(text("Portfolio").font(TITLE).color(k.fg)).child(rows);
    if *s.phone.nav.top() != Page::Predictions {
        c = c.child(all);
    }
    c
}

fn portfolio_row(s: &State, p: &Prediction, k: Sig) -> El {
    let hit = p.legs.iter().filter(|l| l.status == "won").count();
    let mut said = String::new();
    if p.kind == "combo" {
        let lost = p.legs.iter().any(|l| l.status == "lost");
        said = format!("{}{hit}/{} legs · ", if lost { "Busted · " } else { "" }, p.legs.len());
    }
    said += &format!("{} in · pays {}", money(p.cost), money(p.most()));
    let mut words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(title(&p.side, &p.title, TEXT_SM_SEMI, k).max_lines(2))
        .child(wrapping(said).font(TEXT_XS).color(k.muted));
    if let Some(pr) = p.legs.first().and_then(|l| l.progress.as_ref()).filter(|_| p.kind != "combo") {
        words = words.child(progress(pr, &p.side, false, true, k));
    }
    let mut now = row().gap(6.0).center_y();
    if live(p) {
        now = now.child(led_lit(8.0));
    }
    let mut right = col()
        .items_end()
        .gap(1.0)
        .child(now.child(text(p.chance.map_or("—".into(), pct)).font(num_style(16.0)).color(k.fg)))
        .child(text(p.value.map_or("—".into(), money)).font(TEXT_XS).color(k.fg))
        .children(p.price_age(Utc::now()).map(|age| label(age, k)));
    if let Some(d) = profit(p.value, p.cost) {
        right = right.child(text(d.text(s)).font(TEXT_XS_SEMI).color(money_ink(d.dollars, k)));
    }
    let mut r = opens(row(), p, format!("portfolio-{}", p.id)).w_full().min_w(0.0).min_h(60.0).py(10.0).gap(10.0);
    if let Some((t, None)) = teams(&p.legs) {
        r = r.child(pip(t, k));
    }
    r.child(words).child(right)
}

// ---------------------------------------------------------------- Today's Sharp picks, under the Scope

pub fn banner(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let slate = s.more.slate.ready()?.as_ref()?;
    let look = &s.phone.predictions;
    if !s.view.is_today() || slate.day != s.view.today || look.dismissed.as_deref() == Some(&slate.day) {
        return None;
    }
    let sum = crate::api::sharp::slate_summary(&slate.picks);
    let mut said = format!("{} {}", sum.singles, plural(sum.singles as f64, "pick", "picks"));
    if sum.has_combo {
        said += " + combo";
    }
    if sum.strong > 0 {
        said += &format!(" · {} strong", sum.strong);
    }
    if let Some((best, edge)) = &sum.best {
        said += &format!(" · best {best} {}", crate::api::sharp::pts(*edge));
    }
    let day = slate.day.clone();
    let head = row()
        .key("picks-banner")
        .role("button")
        .label("Sharp picks available")
        .expanded(look.banner)
        .focusable(true)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .min_h(56.0)
        .pl(14.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .on_press(|s: &mut State| s.phone.predictions.banner = !s.phone.predictions.banner)
        .child(led_ink(k))
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Sharp picks available").font(TEXT_SM_BOLD).color(k.fg))
                .child(wrapping(said).font(TEXT_XS).color(k.muted)),
        )
        .child(icon(if look.banner { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 14.0).color(k.muted));
    let away = el()
        .key("picks-dismiss")
        .role("button")
        .label("Dismiss Sharp picks for today")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(move |s: &mut State| {
            let day = Some(day.clone());
            s.phone.predictions.dismissed = day.clone();
            crate::prefs::update(|p| p.sharp_dismissed = day);
        });
    let mut c = panel(k).key("sharp-banner").child(row().w_full().min_w(0.0).center_y().child(head).child(away));
    if look.banner {
        c = c.child(el().w_full().h(1.0).fill(k.border)).child(sharp::slate(s, slate, f)).child(
            row()
                .key("picks-all")
                .role("button")
                .label("Picks record")
                .focusable(true)
                .w_full()
                .h(TOUCH)
                .center()
                .border_sides([1.0, 0.0, 0.0, 0.0], k.border)
                .child(text("PICKS RECORD ›").font(LABEL_3XS_BOLD).color(k.fg))
                .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::Predictions, tx)),
        );
    }
    Some(c)
}

/// A Game in a line: its marks and score, and where it stands.
pub fn game_line(g: &GameSummary, size: f32, k: Sig) -> El {
    let started = g.status != "scheduled" && g.status != "postponed";
    let part = |t: String| text(t).font(TextStyle::new(size, 600.0).features("\"tnum\"")).color(k.fg);
    let team = |abbr: &str, score: f64, home: bool| match (started, home) {
        (false, _) => abbr.to_string(),
        (_, true) => format!("{} {abbr}", num(score)),
        _ => format!("{abbr} {}", num(score)),
    };
    row()
        .gap(5.0)
        .center_y()
        .child(images::team_logo(&g.away_team, size + 5.0))
        .child(part(team(&g.away_team.abbreviation, g.score.away, false)))
        .child(text("–").font(TEXT_XS).color(k.muted))
        .child(part(team(&g.home_team.abbreviation, g.score.home, true)))
        .child(images::team_logo(&g.home_team, size + 5.0))
}
