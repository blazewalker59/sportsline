//! What roster moves look like: the keys beside a Player, the Viewer's latest moves in a league, and
//! the sheet a move is confirmed on and comes out on (components/fantasy/MoveSheet.tsx).

use chrono::NaiveDate;
use rune::tok::TextStyle;
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};

use super::super::kalshi::link_key;
use super::super::nav::{small_key, trouble};
use super::super::next_game::{Days, Next};
use super::super::player::ruled;
use super::super::{Frame, TOUCH, icons, wide_key};
use super::record::{Kind, Move, Over};
use super::{Face, Stage, again, bid, bids, check_now, checking_now, close, confirm, kind, options, pick, ready, start, step_bid};
use crate::api::accounts::FantasyLeague;
use crate::api::actions::{AvailablePlayer, CLAIM_EFFECT, Counts, FantasyMove, MovePlayer};
use crate::app::{Load, State};
use crate::media::source::fantasy_headshot;
use crate::timeline::sports_day_of;
use crate::ui::format::{ago, num, parse_instant};
use crate::ui::images;
use crate::ui::matchup::{injury_color, injury_label, sports_today};
use crate::ui::signal::*;
use crate::ui::theme::*;

const GONE: &str = "That's no longer there.";

// ---------------------------------------------------------------- Keys

/// ADD, CLAIM or DROP. Dimmed while the league waits on another move, which it then shows.
fn act_key(s: &State, key: String, league_id: &str, kind: Kind, who: Face, k: Sig) -> El {
    let (name, verb) = match kind {
        Kind::Add => ("ADD", "Add"),
        Kind::Claim => ("CLAIM", "Claim"),
        Kind::Drop => ("DROP", "Drop"),
    };
    let cap = key_cap(row().w(52.0).h(34.0).center().radius(18.0), false, k);
    pressed(s, key, league_id, kind, verb, who).h(TOUCH).child(cap.child(text(name).font(LABEL_3XS_BOLD.tracking(0.2)).color(k.fg)))
}

fn pressed(s: &State, key: String, league_id: &str, kind: Kind, verb: &str, who: Face) -> El {
    let locked = s.phone.moves.lock(league_id).is_some();
    let id = league_id.to_string();
    row()
        .key(key)
        .role("button")
        .label(format!("{verb} {}", who.who.name))
        .focusable(true)
        .center()
        .opacity(if locked { 0.4 } else { 1.0 })
        .on_press(move |s: &mut State| start(s, &id, kind, Some(who.clone())))
}

/// Beside an available Player in the table, where moves can be made: a green plus for one who's
/// free, a clock for one a claim has to wait for.
pub fn table_key(s: &State, league_id: &str, p: &AvailablePlayer, k: Sig) -> El {
    // Someone's already: there's nothing to add.
    if p.rostered_by.is_some() {
        return rune::el();
    }
    let (kind, verb) = if p.waivers { (Kind::Claim, "Claim") } else { (Kind::Add, "Add") };
    let cap = row().size(30.0, 30.0).radius(15.0).center();
    let cap = match kind {
        Kind::Claim => cap.border(1.5, k.border).child(icon(&icons::CLOCK, 17.0).color(k.fg)),
        _ => cap.fill(plus(k).alpha(0.16)).child(icon(&icons::PLUS, 17.0).color(plus(k))),
    };
    pressed(s, format!("move-{}", p.espn_id), league_id, kind, verb, p.into()).size(TOUCH, TOUCH).child(cap)
}

/// Drop, beside the Viewer's team on a Player's own page.
pub fn player_key(s: &State, league_id: &str, espn_id: Option<i64>, k: Sig) -> Option<El> {
    let p = options(s, league_id)?.roster.iter().find(|p| Some(p.espn_id) == espn_id)?;
    Some(act_key(s, format!("drop-in-{league_id}"), league_id, Kind::Drop, p.into(), k))
}

/// "Drop", under a Player of the Viewer's own Lineup.
#[cfg(feature = "lineup")]
pub fn drop_key(s: &State, league_id: &str, espn_id: Option<i64>, k: Sig) -> Option<El> {
    let p = options(s, league_id)?.roster.iter().find(|p| Some(p.espn_id) == espn_id)?;
    let (id, who) = (league_id.to_string(), Face::from(p));
    Some(
        small_key("roster-drop", "Drop", k)
            .label(format!("Drop {}", p.name))
            .on_press(move |s: &mut State| start(s, &id, Kind::Drop, Some(who.clone()))),
    )
}

/// Leagues where a team already has the Player.
pub(super) fn matchups_with(s: &State, player_id: &str) -> Vec<String> {
    let screen = super::super::nav::player(s, player_id).and_then(|p| p.screen.ready());
    let on = |p: &crate::api::players::PlayerScreen| {
        p.fantasy.iter().map(|e| e.league.id.clone()).chain(p.rosters.teams.iter().map(|r| r.league.id.clone())).collect()
    };
    screen.map(on).unwrap_or_default()
}

/// The Viewer's leagues this Player is available in, a row each, for their own page.
pub fn found(s: &State, player_id: &str, k: Sig) -> Vec<El> {
    let on = matchups_with(s, player_id);
    let leagues = s.fantasy.ready().map(|f| f.leagues.as_slice()).unwrap_or_default();
    let mut rows = vec![];
    for l in leagues.iter().filter(|l| !on.contains(&l.id) && options(s, &l.id).is_some()) {
        let Some(Load::Ready(Some(p))) = s.phone.moves.finds.get(&(l.id.clone(), player_id.to_string())) else { continue };
        let kind = if p.waivers { Kind::Claim } else { Kind::Add };
        let words = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(wrapping(if p.waivers { "On waivers" } else { "Free agent" }).font(TEXT_SM_SEMI).color(k.fg))
            .child(wrapping(l.name.clone()).font(TEXT_XS).color(k.muted));
        rows.push(
            row()
                .role("listitem")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .px(14.0)
                .py(8.0)
                .children(crate::ui::matchup::sport_league(&l.sport).map(|x| images::league_logo(x, 20.0)))
                .child(words)
                .child(act_key(s, format!("add-in-{}", l.id), &l.id, kind, p.into(), k)),
        );
    }
    rows
}

// ---------------------------------------------------------------- Over the table

/// Which switch on the web keeps moves from being made here.
pub fn switched_off(s: &State, league_id: &str, k: Sig) -> Option<El> {
    let site = &s.config.base;
    match s.moves.get(league_id)? {
        Load::Ready(m) if !m.enabled => Some(off("Roster moves are off for ESPN", format!("{site}/fantasy"), k)),
        Load::Locked(_) => Some(off("Roster moves are off for this iPhone", format!("{site}/agents"), k)),
        _ => None,
    }
}

/// Drop, beside the filters.
pub fn drop_any(s: &State, l: &FantasyLeague, k: Sig) -> Option<El> {
    options(s, &l.id).filter(|m| !m.roster.is_empty())?;
    let id = l.id.clone();
    Some(
        small_key("drop-a-player", "Drop", k)
            .label("Drop a player")
            .opacity(if s.phone.moves.lock(&l.id).is_some() { 0.4 } else { 1.0 })
            .on_press(move |s: &mut State| start(s, &id, Kind::Drop, None)),
    )
}

/// The Viewer's moves that aren't over: one without an answer, and claims waiting for waivers; or
/// that moves are off, or couldn't be read.
pub fn waiting(s: &State, l: &FantasyLeague, k: Sig) -> Option<El> {
    if let Some(e) = switched_off(s, &l.id, k) {
        return Some(e);
    }
    if let Some(Load::Failed(why)) = s.moves.get(&l.id)
        && why != GONE
    {
        return Some(trouble("moves-error", "Couldn’t load your roster.", why, again, k));
    }
    let m = options(s, &l.id)?;
    let lock = s.phone.moves.lock(&l.id);
    let mut rows = vec![];
    if let Some(h) = lock {
        let id = h.mv.id.clone();
        let said = if h.stage == Stage::Sending { "Sending" } else { "No answer yet" };
        rows.push(
            line(moved(s, &l.id, &h.mv.add, &h.mv.drop, h.mv.bid, TEXT_SM_SEMI, k), &[], said, k.fg, k)
                .key("move-locked")
                .role("button")
                .label(format!("{said}. {}", h.mv.words()))
                .focusable(true)
                .press_fill(k.well)
                .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.muted))
                .on_press(move |s: &mut State| s.phone.moves.open = Some(id.clone())),
        );
    }
    let open = m.moves.iter().filter(|r| !over(r) && lock.is_none_or(|h| h.mv.id != r.id));
    rows.extend(open.map(|r| listed(s, l, r, k)));
    (!rows.is_empty()).then(|| list("your-moves", rows, k))
}

/// The ones that are over, behind a line that says how many.
pub fn finished(s: &State, l: &FantasyLeague, k: Sig) -> Option<El> {
    let lock = s.phone.moves.lock(&l.id);
    let done: Vec<_> = options(s, &l.id)?.moves.iter().filter(|r| over(r) && lock.is_none_or(|h| h.mv.id != r.id)).collect();
    if done.is_empty() {
        return None;
    }
    let open = s.phone.moves.all;
    let mut rows = vec![
        row()
            .key("all-moves")
            .role("button")
            .label(format!("Your moves, {}", done.len()))
            .expanded(open)
            .focusable(true)
            .w_full()
            .h(TOUCH)
            .px(14.0)
            .gap(8.0)
            .center_y()
            .press_fill(k.well)
            .child(text("YOUR MOVES").font(LABEL_3XS_BOLD).color(k.fg.alpha(0.8)))
            .child(label(done.len().to_string(), k).w(0.0).grow(1.0))
            .child(icon(if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN }, 14.0).color(k.muted))
            .on_press(|s: &mut State| s.phone.moves.all = !s.phone.moves.all),
    ];
    if open {
        rows.extend(done.into_iter().map(|r| listed(s, l, r, k)));
    }
    Some(list("finished-moves", rows, k))
}

/// Nothing more will come of it.
fn over(r: &FantasyMove) -> bool {
    matches!(r.status.as_str(), "done" | "lost" | "refused")
}

fn listed(s: &State, l: &FantasyLeague, r: &FantasyMove, k: Sig) -> El {
    let bid = r.bid.map(|b| b as i64).filter(|_| kind(r) == Kind::Claim);
    let (said, ink) = status(r, k);
    let under: Vec<String> = r.reason.clone().into_iter().chain(effect(r, Some(sports_today(s)), s.counts(&l.id))).collect();
    let what = moved(s, &l.id, &r.add, &r.drop, bid, TEXT_SM_SEMI, k);
    line(what, &under, &format!("{said} · {}", ago(&r.created_at)), ink, k).role("listitem")
}

fn list(key: &'static str, rows: Vec<El>, k: Sig) -> El {
    let n = rows.len();
    let rows = rows.into_iter().enumerate().map(|(i, e)| ruled(e, i + 1 == n, k));
    panel(k).key(key).role("list").label("Your moves").w_full().min_w(0.0).clip_rounded(18.0).children(rows)
}

/// When a listed move takes effect, until that day is over.
fn effect(r: &FantasyMove, today: Option<NaiveDate>, by: Counts) -> Option<String> {
    match (r.status.as_str(), kind(r)) {
        ("pending", Kind::Claim) => Some(CLAIM_EFFECT.into()),
        ("done" | "pending", Kind::Add | Kind::Drop) => {
            let lands = r.lands_on.as_ref()?;
            let day = || lands.date.or_else(|| parse_instant(&r.created_at).map(sports_day_of));
            // A day that has a date, or a week, is still to come while it isn't now's. One without was the day after.
            let ahead = !lands.is_now && (lands.date.is_some() || by.weeks);
            (ahead || day() == today).then(|| lands.effect(by))
        }
        _ => None,
    }
}

fn status(r: &FantasyMove, k: Sig) -> (&'static str, rune::Color) {
    match r.status.as_str() {
        "done" => ("Done", k.fg),
        "pending" => ("Waiting for waivers", k.muted),
        "lost" => ("Lost", k.negative),
        "refused" => ("Refused", k.negative),
        _ => ("No answer yet", k.muted),
    }
}

/// Who's added and who's dropped, a line each. `league`: for its sport.
fn moved(s: &State, league: &str, add: &Option<MovePlayer>, drop: &Option<MovePlayer>, bid: Option<i64>, font: TextStyle, k: Sig) -> El {
    let sport = super::super::fantasy::find(s, league).map_or("", |l| l.sport.as_str());
    let face = if font.size > 15.0 { 32.0 } else { 24.0 };
    let side = |plus: bool, p: &MovePlayer, name: String| {
        let url = fantasy_headshot(sport, Some(p.espn_id), None, None, None);
        let name = wrapping(name).font(font).color(k.fg).w(0.0).grow(1.0);
        let photo = images::player_avatar(&p.name, url.as_deref(), None, face, k);
        row().w_full().min_w(0.0).gap(8.0).center_y().child(move_sign(plus, font, k)).child(photo).child(name)
    };
    let bid = bid.map(|b| format!(" (${b})")).unwrap_or_default();
    let add = add.as_ref().map(|p| side(true, p, format!("{}{bid}", p.name)));
    let drop = drop.as_ref().map(|p| side(false, p, p.name.clone()));
    col().w_full().min_w(0.0).gap(4.0).children(add).children(drop)
}

fn line(what: El, under: &[String], said: &str, ink: rune::Color, k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(what)
        .children(under.iter().map(|w| wrapping(w.clone()).font(TEXT_XS).color(k.muted)).collect::<Vec<_>>())
        .child(wrapping(said.to_string()).font(TEXT_XS).color(ink));
    row().w_full().min_w(0.0).min_h(TOUCH).px(14.0).py(9.0).gap(10.0).center_y().child(words)
}

fn off(what: &str, url: String, k: Sig) -> El {
    well(row(), k)
        .key("moves-off")
        .role("status")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .px(14.0)
        .py(8.0)
        .radius(18.0)
        .child(wrapping(what.to_string()).font(TEXT_SM_SEMI).color(k.fg).w(0.0).grow(1.0))
        .child(link_key("moves-turn-on", "Turn on", "Turn on roster moves on the web", url, k))
}

// ---------------------------------------------------------------- The sheet

/// The move being put together, or the one that was sent.
pub fn sheet(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    let m = &s.phone.moves;
    let (name, body, effect, foot) = if let Some(h) = m.open.as_ref().and_then(|id| m.get(id)) {
        let (body, foot) = sent_sheet(s, h, f);
        (title(h.mv.kind, h.mv.drop.is_some()), body, None, foot)
    } else {
        let x = m.sheet.as_ref()?;
        if x.picking {
            ("Drop a player", picker(s, x, k), None, vec![])
        } else {
            let (body, key) = confirm_sheet(s, x, f);
            let effect = if x.kind == Kind::Claim {
                Some(CLAIM_EFFECT.into())
            } else {
                x.moved.clone().or_else(|| x.lands.as_ref().map(|l| l.effect(s.counts(&x.league_id))))
            };
            (title(x.kind, x.drop.is_some()), body, effect, vec![key])
        }
    };
    let back = m.open.is_none() && m.sheet.as_ref().is_some_and(|x| x.picking && (x.kind != Kind::Drop || x.drop.is_some()));
    let shut = el()
        .key("move-close")
        .role("button")
        .label(if back { "Back" } else { "Close" })
        .focusable(true)
        .size(TOUCH, TOUCH)
        .mr(-10.0)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(close);
    let league = m.open.as_ref().and_then(|id| m.get(id)).map(|h| &h.mv.league).or(m.sheet.as_ref().map(|x| &x.league));
    let names = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text(name).font(TITLE).color(k.fg))
        .children(league.map(|l| wrapping(l.clone()).key("move-league").font(TEXT_SM).color(k.muted).max_lines(2)));
    let head = row().w_full().min_w(0.0).items_start().child(names).child(shut);
    // The keys stay put; what's over them scrolls when a small phone or large text needs it.
    let said = effect.as_ref().map_or(0.0, |t: &String| (t.chars().count() as f32 * 7.5 / (f.width - 32.0)).ceil() * 20.0 + 12.0);
    let room = (f.height - f.top - f.bottom - 102.0 - said - foot.len() as f32 * 62.0).max(80.0);
    let feed = col().key("move-scroll").w_full().max_h(room).min_h(0.0).child(body).scroll(ScrollSpec::default());
    // A day that isn't the one that was confirmed stands out.
    let moved = m.sheet.as_ref().is_some_and(|x| x.moved.is_some());
    let effect = effect.map(|t| {
        let e = wrapping(t).key("move-effect").font(TEXT_SM_SEMI);
        if moved { e.color(k.negative).role("alert") } else { e.color(k.fg) }
    });
    let all = col().w_full().min_w(0.0).gap(12.0).child(head).child(feed).children(effect).children(foot);
    Some(super::super::sheet("move-sheet", name, f, all, close))
}

fn title(kind: Kind, drops: bool) -> &'static str {
    match kind {
        Kind::Add if drops => "Add/Drop",
        Kind::Add => "Add player",
        Kind::Claim => "Waiver claim",
        Kind::Drop => "Drop player",
    }
}

fn face(sport: &str, p: &Face, size: f32, k: Sig) -> El {
    let url = fantasy_headshot(sport, Some(p.who.espn_id), p.source.as_deref(), p.shot.as_deref(), p.logo.as_deref());
    images::player_avatar(&p.who.name, url.as_deref(), None, size, k)
}

/// A Player's name, whole, with their Team and what else is known under it.
fn who(sport: &str, p: &Face, next: Option<Next>, size: f32, k: Sig) -> [El; 2] {
    let mut under = [p.slot.clone(), p.team.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let mut spans = vec![];
    if let Some(i) = &p.injury {
        let at = under.len();
        under.push_str(&format!("{}{}", if under.is_empty() { "" } else { " · " }, injury_label(i)));
        spans.push(rune::Span { color: Some(injury_color(i, k)), ..rune::Span::new(at, under.len()).weight(600.0) });
    }
    if let Some(n) = next {
        let dot = if under.is_empty() { "" } else { " · " };
        let at = under.len() + dot.len();
        under.push_str(&format!("{dot}{} {}", n.day, n.against));
        if n.counts {
            spans.push(rune::Span { color: Some(k.fg), ..rune::Span::new(at, under.trim_end().len()).weight(700.0) });
        }
    }
    let under = under.trim_end().to_string();
    let mut words = col().w(0.0).grow(1.0).min_w(0.0).gap(1.0);
    words = words.child(wrapping(p.who.name.clone()).font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.fg));
    if !under.is_empty() {
        words = words.child(wrapping(under).font(TEXT_XS).color(k.muted).spans(spans));
    }
    [face(sport, p, size, k), words]
}

fn side(add: bool, body: El, k: Sig) -> El {
    let sign = move_sign(add, TextStyle::new(22.0, 700.0), k);
    row().w_full().min_w(0.0).px(14.0).py(12.0).gap(10.0).center_y().child(sign).child(body.w(0.0).grow(1.0))
}

fn confirm_sheet(s: &State, x: &super::Sheet, f: Frame) -> (El, El) {
    let k = f.k;
    let claim = x.kind == Kind::Claim;
    // A bid brings the keyboard up: smaller faces leave room for all of it on a small phone.
    let face = if claim { 32.0 } else { 40.0 };
    let mut card = panel(k).key("move-card").clip_rounded(18.0);
    if let Some(p) = &x.add {
        let next = p.listed.as_deref().and_then(|a| Days::landing(s, &x.league_id, &x.sport, x.lands.as_ref()).next(a));
        let r = row().key("move-in").w_full().min_w(0.0).gap(12.0).center_y().children(who(&x.sport, p, next, face, k));
        card = card.child(ruled(side(true, r, k), false, k));
    }
    let mut r = row().w_full().min_w(0.0).min_h(face).gap(12.0).center_y();
    r = match &x.drop {
        Some(p) => r.children(who(&x.sport, p, None, face, k)),
        None => r.child(wrapping("Drop a player").font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.muted).w(0.0).grow(1.0)),
    };
    let said = x.drop.as_ref().map_or("Drop a player".to_string(), |p| format!("Drop {}. Change", p.who.name));
    card = card.child(
        side(false, r.child(icon(&icons::CHEVRON_RIGHT, 16.0).color(k.muted)), k)
            .key("move-out")
            .role("button")
            .label(said)
            .focusable(true)
            .press_fill(k.well)
            .on_press(|s: &mut State, tx: &mut Tx| {
                tx.blur();
                if let Some(x) = &mut s.phone.moves.sheet {
                    x.picking = true;
                }
            }),
    );
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(card);
    let budget = options(s, &x.league_id).and_then(|m| m.budget.as_ref()).filter(|_| claim);
    let amount = bid(s, &x.league_id);
    if let (Some(b), Some((least, most))) = (budget, bids(s, &x.league_id)) {
        let typed = s.phone.moves.bid.text.trim().parse::<i64>().ok();
        let step = |key: &'static str, sign: &str, said: &str, by: i64, on: bool| {
            let e = key_cap(el().size(TOUCH, TOUCH).radius(22.0).center(), false, k)
                .key(key)
                .role("button")
                .label(said.to_string())
                .child(text(sign.to_string()).font(TextStyle::new(20.0, 600.0)).color(k.fg));
            if on { e.focusable(true).on_press(move |s: &mut State| step_bid(s, by)) } else { e.disabled(true).opacity(0.4) }
        };
        let field = well(row(), k)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .h(TOUCH)
            .px(14.0)
            .gap(2.0)
            .center_y()
            .radius(22.0)
            .child(text("$").font(TextStyle::new(18.0, 600.0)).color(k.muted))
            .child(
                rune::text_input(&s.phone.moves.bid, TextStyle::new(18.0, 700.0))
                    .key("move-bid")
                    .label("Bid in dollars")
                    .single_line()
                    .input_mode(rune::InputMode::Numeric)
                    .color(k.fg)
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .on_edit(|s: &mut State| &mut s.phone.moves.bid)
                    .on_submit(|_: &mut State, tx: &mut Tx| tx.blur()),
            );
        let left = format!("${} of ${} left", num(b.left), num(b.total));
        let head = row().w_full().min_w(0.0).gap(8.0).justify_between().flex_wrap().child(label("Bid", k)).child(label(left, k));
        let mut c = col().key("move-bidding").w_full().min_w(0.0).gap(6.0).child(head).child(
            row()
                .w_full()
                .gap(8.0)
                .child(step("bid-down", "−", "Bid less", -1, typed.is_some_and(|t| t > least)))
                .child(field)
                .child(step("bid-up", "+", "Bid more", 1, typed.is_none_or(|t| t < most))),
        );
        if amount.is_none() {
            let why = if most < least { "Not enough left to bid.".to_string() } else { format!("Bid ${least} to ${most}.") };
            c = c.child(wrapping(why).key("bid-wrong").role("alert").font(TEXT_SM).color(k.negative));
        }
        body = body.child(c);
    }
    if let Some(p) = x.add.as_ref().filter(|_| crate::phone::big_night::taken(s, x)) {
        let gone = format!("{} isn’t available any more.", p.who.name);
        body = body.child(wrapping(gone).key("move-taken").role("alert").font(TEXT_SM).color(k.negative));
    }
    if let Some(why) = &x.problem {
        body = body.child(wrapping(why.clone()).key("move-problem").role("alert").font(TEXT_SM).color(k.negative));
    }
    let name = match x.kind {
        Kind::Add if x.drop.is_some() => "Confirm add/drop".to_string(),
        Kind::Add => "Confirm add".to_string(),
        Kind::Claim => amount.map_or("Confirm claim".into(), |b| format!("Confirm claim · ${b}")),
        Kind::Drop => "Confirm drop".into(),
    };
    let e = wide_key("move-confirm", &name, true, k);
    let e = if ready(s) { e.on_press(confirm) } else { e.disabled(true).focusable(false).opacity(0.4) };
    (body, e)
}

/// The roster, one of them (or no one) chosen by a tap.
fn picker(s: &State, x: &super::Sheet, k: Sig) -> El {
    let roster = options(s, &x.league_id).map(|m| m.roster.as_slice()).unwrap_or_default();
    let mut rows = vec![];
    let choice = |key: String, name: &str, on: bool| {
        row()
            .key(key)
            .role("radio")
            .label(name.to_string())
            .checked(on)
            .focusable(true)
            .w_full()
            .min_w(0.0)
            .min_h(56.0)
            .px(14.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .press_fill(k.well)
            .fill(if on { k.well } else { rune::Color::TRANSPARENT })
    };
    if x.kind != Kind::Drop {
        let e = choice("drop-none".into(), "No one", x.drop.is_none());
        rows.push(
            e.child(wrapping("No one").font(TextStyle::new(16.0, 600.0).lh(20.0)).color(k.fg))
                .on_press(|s: &mut State, tx: &mut Tx| pick(s, None, tx)),
        );
    }
    for p in roster {
        let p = Face::from(p);
        let on = x.drop.as_ref().is_some_and(|d| d.who.espn_id == p.who.espn_id);
        let e = choice(format!("drop-{}", p.who.espn_id), &p.who.name, on).children(who(&x.sport, &p, None, 34.0, k));
        rows.push(e.on_press(move |s: &mut State, tx: &mut Tx| pick(s, Some(p.clone()), tx)));
    }
    let n = rows.len();
    let rows = rows.into_iter().enumerate().map(|(i, e)| ruled(e, i + 1 == n, k));
    panel(k).key("move-roster").role("radiogroup").label("Your roster").clip_rounded(18.0).children(rows)
}

// ---------------------------------------------------------------- Once it's sent

/// How it came out, in a head and a line.
pub fn words(mv: &Move, over: &Over, by: Counts) -> (&'static str, String) {
    match over {
        Over::Record(r) => match r.status.as_str() {
            "done" => {
                let what = match mv.kind {
                    Kind::Add if mv.drop.is_some() => "Added & dropped",
                    Kind::Add => "Added",
                    Kind::Claim => "Claim won",
                    Kind::Drop => "Dropped",
                };
                (what, r.lands_on.as_ref().map(|l| l.effect(by)).unwrap_or_default())
            }
            "pending" => ("Waiting on waivers", CLAIM_EFFECT.into()),
            "lost" => ("Another team won the claim", String::new()),
            _ => ("ESPN refused it", r.reason.clone().unwrap_or_else(|| "Nothing changed.".into())),
        },
        Over::Nothing(why) => ("Not made", why.clone()),
        Over::NoSwitch => ("Not sent", "Roster moves are off for this iPhone.".into()),
    }
}

fn sent_sheet(s: &State, h: &super::Held, f: Frame) -> (El, Vec<El>) {
    let k = f.k;
    let mut foot = vec![];
    let (head, line) = match &h.stage {
        Stage::Sending => ("Sending to ESPN…", String::new()),
        Stage::Checking => {
            let name = if checking_now(s, &h.mv.league_id) { "Checking…" } else { "Check now" };
            foot.push(wide_key("move-check", name, false, k).on_press(check_now));
            (
                "No answer from ESPN",
                "It may have gone through. You can’t make another move in this league until ESPN’s rosters show whether it did.".into(),
            )
        }
        Stage::Over(o) => {
            foot.push(wide_key("move-done", "Close", true, k).on_press(close));
            words(&h.mv, o, s.counts(&h.mv.league_id))
        }
    };
    let mut c = well(col(), k).key("move-outcome").role("status").w_full().min_w(0.0).padding(16.0).gap(6.0).radius(18.0);
    c = c.child(wrapping(head).font(TextStyle::new(17.0, 700.0).lh(22.0)).color(k.fg));
    if !line.is_empty() {
        c = c.child(wrapping(line).font(TEXT_SM).color(k.fg));
    }
    let bid = h.mv.bid.filter(|_| h.mv.kind == Kind::Claim);
    let what = moved(s, &h.mv.league_id, &h.mv.add, &h.mv.drop, bid, TextStyle::new(16.0, 600.0).lh(20.0), k).key("move-words");
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(what).child(c);
    if matches!(h.stage, Stage::Over(Over::NoSwitch)) {
        body = body.child(row().child(link_key(
            "moves-turn-on",
            "Turn on",
            "Turn on roster moves on the web",
            format!("{}/agents", s.config.base),
            k,
        )));
    }
    (body, foot)
}
