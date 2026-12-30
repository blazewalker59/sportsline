//! Last night (components/lastNight): its card at the top of Games in the morning, until × or the day's first Game,
//! and the recap it opens, which Settings always does too.

use rune::tok::TextStyle;
use rune::{El, Tx, col, el, icon, row, text};

use super::kalshi::money_ink;
use super::nav::{self, Page};
use super::{Frame, TOUCH, icons};
use crate::api::last_night::{LastNight, NightCategory, NightMatchup, NightPredictions, NightRow};
use crate::app::{Load, State};
use crate::timeline as tl;
use crate::ui::format::{money, signed};
use crate::ui::signal::*;
use crate::ui::theme::*;

/// Read it for its card in the morning (6 to noon Eastern: no card is up later), and while it's what's on screen.
pub fn poll(s: &mut State) {
    if !s.signed_in_or_demo() || s.query.is_none() {
        return;
    }
    let now = chrono::Utc::now();
    let morning = s.is_demo() || tl::sports_day_of(now - chrono::Duration::hours(6)) != tl::sports_day_of(now);
    if match s.phone.nav.top() {
        Page::Home => morning && tl::is_games(&s.scope),
        Page::LastNight | Page::Settings => true,
        _ => false,
    } {
        s.want_night();
    }
}

fn ahead(m: &NightMatchup) -> (bool, bool) {
    (m.mine.score > m.opponent.score, m.opponent.score > m.mine.score)
}

/// Both sides' scores on a line, whoever's behind dimmed.
fn score(m: &NightMatchup, font: TextStyle, k: Sig) -> El {
    let (mine, theirs) = ahead(m);
    let side = |n: f64, behind: bool| text(m.figure(n)).font(font).color(if behind { k.muted } else { k.fg });
    row()
        .gap(4.0)
        .shrink_by(0.0)
        .child(side(m.mine.score, theirs))
        .child(text("–").font(font).color(k.muted))
        .child(side(m.opponent.score, mine))
}

// ---------------------------------------------------------------- The card

pub fn card(s: &State, k: Sig) -> Option<El> {
    if !s.view.is_today() || !tl::is_games(&s.scope) || s.selected.is_some() || s.view.narrow.is_some() {
        return None;
    }
    let n = s.night_card()?;
    let total = n.predictions.as_ref().filter(|p| !p.rows.is_empty()).and_then(|p| p.total);
    let mut words = col().w(0.0).grow(1.0).min_w(0.0).gap(2.0).child(text("Last night").font(TextStyle::new(16.0, 600.0)).color(k.fg));
    if let Some(t) = total {
        let figure = text(signed(t)).key("night-total").font(TextStyle::new(38.0, 700.0).tracking(-1.0).features("\"tnum\""));
        words = words.child(figure.color(money_ink(t, k)).truncate().w_full());
    }
    let more = icon(&icons::CHEVRON_RIGHT, 18.0).color(k.muted);
    // Under the ×, or beside it.
    let more = if total.is_some() { more.mt(28.0) } else { more.mr(32.0) };
    let mut body = panel(k)
        .key("night-card")
        .role("button")
        .label(match total {
            Some(t) => format!("Last night, {}", signed(t)),
            None => "Last night".into(),
        })
        .focusable(true)
        .clip_rounded(18.0)
        .press_scale(0.98)
        .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::LastNight, tx))
        .child(row().w_full().min_w(0.0).px(16.0).pt(14.0).pb(12.0).center_y().child(words).child(more));
    let matchups = n.matchups.as_deref().unwrap_or_default();
    if !matchups.is_empty() {
        let mut tray = well(row(), k).w_full().min_w(0.0);
        for (i, m) in matchups.iter().take(2).enumerate() {
            if i > 0 {
                tray = tray.child(el().w(1.0).h_full().fill(k.border));
            }
            let name = label(m.league.clone(), k).truncate().w_full();
            tray = tray.child(col().w(0.0).grow(1.0).min_w(0.0).px(16.0).py(10.0).gap(1.0).child(name).child(score(
                m,
                TextStyle::new(16.0, 700.0),
                k,
            )));
        }
        body = body.child(tray);
    }
    let shut = el()
        .key("night-dismiss")
        .role("button")
        .label("Dismiss Last night")
        .focusable(true)
        .size(TOUCH, TOUCH)
        .center()
        .child(text("✕").font(TEXT_SM).color(k.muted))
        .on_press(State::dismiss_night);
    Some(col().key("night").w_full().child(body).child(row().absolute(0.0, 0.0).w_full().justify_end().child(shut)))
}

// ---------------------------------------------------------------- The recap

/// Settings' own way in, first in its list: there with Kalshi or a Fantasy league, card or no card.
pub fn way_in(s: &State, k: Sig) -> Option<El> {
    if s.more.night.ready().is_some_and(|n| !n.linked()) {
        return None;
    }
    let r = row()
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .center_y()
        .child(text("Last night").font(TextStyle::new(16.0, 600.0)).color(k.fg).w(0.0).grow(1.0))
        .child(icon(&icons::CHEVRON_RIGHT, 18.0).color(k.muted));
    Some(
        panel(k)
            .key("settings-night")
            .role("button")
            .label("Last night")
            .focusable(true)
            .press_scale(0.98)
            .child(r)
            .on_press(|s: &mut State, tx: &mut Tx| nav::open(s, Page::LastNight, tx)),
    )
}

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let body = match &s.more.night {
        Load::Ready(n) => recap(n, f),
        Load::Failed(why) => nav::trouble("night-error", "Can’t read last night.", why, retry, k),
        _ => nav::waiting("Last night", &[120.0, 180.0, 110.0], k),
    };
    nav::screen("last-night", None, text("Last night").font(TITLE).color(k.fg), None, body, f, |e| e)
}

pub fn retry(s: &mut State) {
    s.read_night();
}

/// Rows in one panel, a hairline between them.
fn list(rows: Vec<El>, k: Sig) -> El {
    let mut p = panel(k).clip_rounded(18.0);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            p = p.child(el().w_full().h(1.0).fill(k.border));
        }
        p = p.child(r);
    }
    p
}

fn recap(n: &LastNight, f: Frame) -> El {
    let k = f.k;
    let part = |name: &str, body: El| col().w_full().min_w(0.0).gap(6.0).child(section_label(name, None, None, k)).child(body);
    let mut page = col().w_full().min_w(0.0).gap(12.0);
    if let Some(p) = &n.predictions {
        page = page.child(settled(p, f));
        if !p.rows.is_empty() {
            page = page.child(list(p.rows.iter().map(|r| prediction(r, k)).collect(), k));
        }
    }
    let matchups = n.matchups.as_deref().unwrap_or_default();
    if !matchups.is_empty() {
        let still = |m: &&NightMatchup| m.moved == Some(false);
        let mut all = col().w_full().min_w(0.0).gap(12.0);
        for m in matchups.iter().filter(|m| !still(m)) {
            all = all.child(matchup(m, f));
        }
        let quiet: Vec<El> = matchups.iter().filter(still).map(|m| unmoved(m, k)).collect();
        if !quiet.is_empty() {
            all = all.child(list(quiet, k));
        }
        page = page.child(part("Matchups", all));
    }
    if !n.moments.is_empty() {
        let rows = n.moments.iter().map(|m| {
            let id = m.id.clone();
            let team = m.color.as_deref().and_then(nav::hex);
            let head = row()
                .gap(6.0)
                .center_y()
                .child(el().size(10.0, 10.0).radius(3.0).fill(team.unwrap_or(k.muted)))
                .child(text(m.team.clone()).font(LABEL_3XS_BOLD).color(k.fg))
                .child(label(format!("· {}", m.when), k));
            col()
                .key(format!("moment-{}", m.id))
                .role("button")
                .label(format!("{}, {}. {}", m.team, m.headline, m.line))
                .focusable(true)
                .w_full()
                .min_w(0.0)
                .px(16.0)
                .py(12.0)
                .gap(3.0)
                .child(head)
                .child(wrapping(m.headline.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg))
                .child(wrapping(m.line.clone()).font(TEXT_XS).color(k.fg))
                .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Play(id.clone()), tx))
        });
        page = page.child(part("What decided it", list(rows.collect(), k)));
    }
    page
}

fn settled(p: &NightPredictions, f: Frame) -> El {
    let k = f.k;
    let card = panel(k).key("night-money").px(16.0).py(14.0).gap(4.0);
    let head = |c: El| row().w_full().min_w(0.0).gap(10.0).justify_between().flex_wrap().child(label("Predictions", k)).child(c);
    let card = card.child(head(if p.rows.is_empty() { el() } else { label(format!("Staked {}", money(p.staked)), k) }));
    if p.rows.is_empty() {
        return card.child(text("None settled").font(TextStyle::new(17.0, 600.0)).color(k.fg));
    }
    let sum = |up: bool| p.rows.iter().map(|r| r.pnl).filter(|x| (*x > 0.0) == up).sum::<f64>();
    let (made, lost) = (sum(true), -sum(false));
    let figure = p.total.map(|t| {
        // Smaller where it's longer or there's less room, never cut.
        let said = signed(t);
        let size = ((f.width - 66.0) / (said.chars().count() as f32 * 0.63)).min(58.0).floor();
        text(said).font(TextStyle::new(size, 700.0).tracking(-1.5).features("\"tnum\"")).color(money_ink(t, k))
    });
    // What was made beside what was lost: the figure over it is the one less the other.
    let both = made + lost;
    let bar = (p.total.is_some() && both > 0.0).then(|| {
        let part = |w: f64, ink| el().h(6.0).w(0.0).grow((w / both) as f32).min_w(0.0).radius(2.0).fill(ink);
        let parts = [(made, k.gain), (lost, k.negative)].into_iter().filter(|(w, _)| *w > 0.0).map(|(w, ink)| part(w, ink));
        row().w_full().gap(2.0).mt(4.0).a11y_hidden().children(parts.collect::<Vec<_>>())
    });
    let side = |n: u32, what: &str, sum: f64| {
        let sum = if p.total.is_some() { format!(" {}", signed(sum)) } else { String::new() };
        (n > 0).then(|| label(format!("{n} {what}{sum}"), k).shrink_by(0.0))
    };
    let foot = row().w_full().min_w(0.0).gap(10.0).justify_between().flex_wrap().mt(2.0);
    card.children(figure).children(bar).child(foot.children(side(p.won, "won", made)).children(side(p.lost, "lost", -lost)))
}

fn prediction(r: &NightRow, k: Sig) -> El {
    let id = r.id.clone();
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(wrapping(r.title.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg).max_lines(3).w_full())
        .child(text(r.note.clone()).font(TEXT_XS).color(k.muted).truncate().w_full());
    let came = col()
        .items_end()
        .shrink_by(0.0)
        .child(label(r.outcome.clone(), k))
        .child(text(signed(r.pnl)).font(TextStyle::new(16.0, 700.0).features("\"tnum\"")).color(money_ink(r.pnl, k)));
    row()
        .key(format!("night-{}", r.id))
        .role("button")
        .label(format!("{}, {} {}", r.title, r.outcome, signed(r.pnl)))
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .min_h(58.0)
        .px(16.0)
        .py(9.0)
        .gap(10.0)
        .center_y()
        .child(words)
        .child(came)
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Prediction(id.clone()), tx))
}

fn to_league(e: El, m: &NightMatchup) -> El {
    let id = m.league_id.clone();
    e.key(format!("night-{}", m.league_id))
        .role("button")
        .label(format!("{}, {} to {}", m.league, m.figure(m.mine.score), m.figure(m.opponent.score)))
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::League(id.clone()), tx))
}

fn unmoved(m: &NightMatchup, k: Sig) -> El {
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(m.league.clone()).font(TextStyle::new(16.0, 600.0)).color(k.fg).truncate().w_full())
        .child(text("No change").font(TEXT_XS).color(k.muted));
    let r = row().w_full().min_w(0.0).min_h(58.0).px(16.0).py(9.0).gap(10.0).center_y().child(words);
    to_league(r.child(score(m, TextStyle::new(16.0, 700.0), k)), m)
}

fn matchup(m: &NightMatchup, f: Frame) -> El {
    let k = f.k;
    let (mine, theirs) = ahead(m);
    // Both scores whole, and one size.
    let long = [m.mine.score, m.opponent.score].map(|n| m.figure(n).chars().count()).into_iter().max().unwrap_or(1) as f32;
    let size = ((f.width - 76.0) / 2.0 / (long * 0.6)).min(32.0).floor();
    let side = |name: &str, n: f64, behind: bool, right: bool| {
        let ink = if behind { k.muted } else { k.fg };
        let c = col().w(0.0).grow(1.0).min_w(0.0);
        let c = if right { c.items_end() } else { c };
        c.child(text(m.figure(n)).font(TextStyle::new(size, 700.0).tracking(-0.8).features("\"tnum\"")).color(ink))
            .child(text(name.to_string()).font(TEXT_SM).color(ink).truncate())
    };
    let mut head = row().w_full().min_w(0.0).gap(12.0).child(label(m.league.clone(), k).truncate().w(0.0).grow(1.0));
    if let Some(w) = &m.was {
        head = head.child(label(format!("Was {} – {}", m.figure(w.mine), m.figure(w.opponent)), k).shrink_by(0.0));
    }
    let scores = row().w_full().min_w(0.0).gap(12.0).child(side(&m.mine.name, m.mine.score, theirs, false)).child(side(
        &m.opponent.name,
        m.opponent.score,
        mine,
        true,
    ));
    // As the Fantasy tab's cards have it.
    let all = m.mine.score + m.opponent.score;
    let bar = (all > 0.0).then(|| {
        let part = |n: f64, on: bool| {
            let ink = if on { k.fg } else { k.muted.alpha(if mine || theirs { 0.3 } else { 0.65 }) };
            el().h(6.0).w(0.0).grow((n / all).max(0.02) as f32).min_w(0.0).radius(2.0).fill(ink)
        };
        row().w_full().gap(3.0).mt(6.0).a11y_hidden().child(part(m.mine.score, mine)).child(part(m.opponent.score, theirs))
    });
    let mut p = panel(k)
        .clip_rounded(18.0)
        .press_scale(0.98)
        .child(col().w_full().min_w(0.0).px(16.0).py(14.0).gap(4.0).child(head).child(scores).children(bar));
    if let Some(c) = m.categories.as_deref().filter(|c| !c.is_empty()) {
        let mut line = row().px(8.0).py(10.0);
        for c in c {
            line = line.child(category(c, k));
        }
        p = p.child(well(col(), k).w_full().child(line.key(format!("night-cats-{}", m.league_id)).w_full().scroll_x()));
    }
    to_league(p, m)
}

fn category(c: &NightCategory, k: Sig) -> El {
    let (mine, theirs) = (c.leader.as_deref() == Some("mine"), c.leader.as_deref() == Some("opponent"));
    let cell = |t: &str, on: bool, size: f32| {
        text(t.to_string()).font(TextStyle::new(size, if on { 700.0 } else { 400.0 }).features("\"tnum\"")).color(if on {
            k.fg
        } else {
            k.muted
        })
    };
    let name = text(c.label.clone()).font(if mine { LABEL_3XS_BOLD } else { LABEL_3XS }).color(if mine { k.fg } else { k.muted });
    col().min_w(38.0).grow(1.0).items_center().gap(2.0).child(name).child(cell(&c.mine, mine, 13.0)).child(cell(&c.opponent, theirs, 13.0))
}
