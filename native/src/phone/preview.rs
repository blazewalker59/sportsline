//! What's known before a Game starts (the web's GamePreview.tsx): when, where and on what, each
//! side's chance, how they've been playing, who leads them and who's in doubt.

use chrono::Local;
use rune::tok::TextStyle;
use rune::{Align, El, Tx, col, el, row, text};

use super::TOUCH;
use super::nav::{self, Page};
use crate::api::sharp::PriceDisplay;
use crate::api::{GameKalshi, GamePreview, GameSummary, PreviewLeader, PreviewSide};
use crate::app::State;
use crate::ui::format::{num, parse_instant, team_color};
use crate::ui::images;
use crate::ui::signal::*;
use crate::ui::theme::*;

const FIGURE: TextStyle = TextStyle::new(15.0, 600.0);

/// "Mon, Dec 28 · 7:30 PM", on this phone's clock.
fn when(starts_at: &str) -> Option<String> {
    Some(parse_instant(starts_at)?.with_timezone(&Local).format("%a, %b %-d · %-I:%M %p").to_string())
}

/// The home side's chance as a whole percent, never 0 or 100: it hasn't been played. The away
/// side's is what's left.
fn home_percent(chance: f64) -> f64 {
    100.0 - ((1.0 - chance) * 100.0).round().clamp(1.0, 99.0)
}

fn card(key: &'static str, k: Sig) -> El {
    panel(k).key(key).w_full().min_w(0.0).padding(16.0).gap(12.0)
}

fn note(t: &str, k: Sig) -> El {
    wrapping(t.to_string()).font(TEXT_SM).color(k.muted)
}

/// With what it costs on Kalshi, which says what the line would.
pub fn view(g: &GameSummary, p: &GamePreview, kalshi: Option<(&GameKalshi, PriceDisplay)>, k: Sig) -> El {
    let priced = kalshi.is_some_and(|(m, _)| m.winner.is_some() || m.spread.is_some() || m.total.is_some());
    let mut c = col()
        .key("preview")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(facts(g, p, !priced, k))
        .children(kalshi.map(|(m, shown)| super::lines::view(g, m, shown, k)));
    if let Some(chance) = p.home_chance {
        c = c.child(chances(g, home_percent(chance), k));
    }
    c = c.children(form(p, k));
    if !p.leaders.is_empty() {
        let mut list = card("preview-leaders", k);
        for (i, l) in p.leaders.iter().enumerate() {
            if i > 0 {
                list = list.child(el().w_full().h(1.0).fill(k.border.alpha(0.6)));
            }
            list = list.child(col().w_full().min_w(0.0).gap(6.0).child(label(l.label.clone(), k).w_full().align(Align::Center)).child(
                row().w_full().min_w(0.0).gap(12.0).child(leader(l.away.as_ref(), format!("leader-away-{i}"), false, k)).child(leader(
                    l.home.as_ref(),
                    format!("leader-home-{i}"),
                    true,
                    k,
                )),
            ));
        }
        c = c.child(section_label("Leaders", None, None, k)).child(list);
    }
    let hurt: Vec<_> = [(&g.away_team, &p.away), (&g.home_team, &p.home)].into_iter().filter(|(_, s)| !s.injuries.is_empty()).collect();
    if !hurt.is_empty() {
        let mut list = card("preview-injuries", k);
        for (i, (t, side)) in hurt.into_iter().enumerate() {
            if i > 0 {
                list = list.child(el().w_full().h(1.0).fill(k.border.alpha(0.6)));
            }
            let mut names = col().w(0.0).grow(1.0).min_w(0.0).gap(8.0);
            for who in &side.injuries {
                let name = match &who.position {
                    Some(at) => format!("{} · {at}", who.name),
                    None => who.name.clone(),
                };
                names = names.child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(10.0)
                        .child(wrapping(name).font(TEXT_SM).color(k.fg).w(0.0).grow(1.0))
                        .child(text(who.status.clone()).font(TEXT_SM).color(k.muted)),
                );
            }
            list = list.child(row().w_full().min_w(0.0).gap(12.0).child(images::team_logo(t, 20.0)).child(names));
        }
        c = c.child(section_label("Injuries", None, None, k)).child(list);
    }
    c
}

fn facts(g: &GameSummary, p: &GamePreview, line: bool, k: Sig) -> El {
    let mut c = card("preview-when", k).child(
        col()
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .children(when(&g.starts_at).map(|t| wrapping(t).font(TextStyle::new(18.0, 700.0).lh(24.0)).color(k.fg)))
            .children(p.venue.as_ref().map(|v| note(v, k)))
            .children((!p.channels.is_empty()).then(|| note(&p.channels.join(" · "), k))),
    );
    let odds: Vec<_> = [p.line.clone().map(|l| ("Line", l)), p.over_under.map(|o| ("Over/under", num(o)))].into_iter().flatten().collect();
    if line && !odds.is_empty() {
        c = c.child(el().w_full().h(1.0).fill(k.border.alpha(0.6))).child(row().w_full().min_w(0.0).gap(12.0).children(
            odds.into_iter().map(|(name, v)| {
                col()
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(label(name, k))
                    .child(wrapping(v).font(FIGURE.features("\"tnum\"")).color(k.fg))
            }),
        ));
    }
    c
}

fn chances(g: &GameSummary, home: f64, k: Sig) -> El {
    let away = 100.0 - home;
    // The Team's own color: `team_ink` is for words, and turns a white-trimmed Team white on dark.
    let ink = |t| readable(team_color(t), k.surface);
    let figure = |v: f64| text(format!("{v}%")).font(TextStyle::new(22.0, 700.0).features("\"tnum\"")).color(k.fg);
    let part = |v: f64, c| el().h(6.0).w(0.0).grow(v as f32).min_w(0.0).radius(3.0).fill(c);
    card("preview-chance", k)
        .role("group")
        .label(format!("{} {away}%, {} {home}%", g.away_team.abbreviation, g.home_team.abbreviation))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(figure(away))
                .child(label("Win chance", k))
                .child(figure(home)),
        )
        .child(row().w_full().gap(4.0).child(part(away, ink(&g.away_team))).child(part(home, ink(&g.home_team))))
}

/// Their records and last five, side by side, and who leads the season series.
fn form(p: &GamePreview, k: Sig) -> Option<El> {
    let figure = |v: &Option<String>| text(v.clone().unwrap_or("—".into())).font(FIGURE.features("\"tnum\"")).color(k.fg);
    let last = |s: &PreviewSide| {
        let said = s.form.iter().map(|f| f.result.clone()).collect::<Vec<_>>().join(" ");
        row().gap(2.0).role("img").label(said).children(s.form.iter().map(|f| {
            let ink = if f.result == "W" { plus(k) } else { k.muted };
            text(f.result.clone()).font(FIGURE).color(ink).w(16.0).align(Align::Center)
        }))
    };
    let mut rows: Vec<(&str, El, El)> = vec![];
    if p.away.record.is_some() || p.home.record.is_some() {
        rows.push(("Record", figure(&p.away.record), figure(&p.home.record)));
    }
    if p.away.venue_record.is_some() || p.home.venue_record.is_some() {
        rows.push(("Road / home", figure(&p.away.venue_record), figure(&p.home.venue_record)));
    }
    if !p.away.form.is_empty() || !p.home.form.is_empty() {
        rows.push(("Last 5", last(&p.away), last(&p.home)));
    }
    if rows.is_empty() && p.series.is_none() {
        return None;
    }
    let mut c = card("preview-form", k);
    for (name, a, h) in rows {
        c = c.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(row().w(0.0).grow(1.0).min_w(0.0).child(a))
                .child(label(name, k))
                .child(row().w(0.0).grow(1.0).min_w(0.0).justify_end().child(h)),
        );
    }
    Some(c.children(p.series.as_ref().map(|s| note(s, k).w_full().align(Align::Center))))
}

/// A side's leader: their face, figure and name, reading in from their own edge.
fn leader(l: Option<&PreviewLeader>, key: String, home: bool, k: Sig) -> El {
    let half = row().w(0.0).grow(1.0).min_w(0.0).gap(8.0).center_y();
    let Some(l) = l else { return half };
    let edge = if home { Align::End } else { Align::Start };
    let face = images::player_avatar(&l.name, l.headshot_url.as_deref(), None, 34.0, k);
    let said = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(l.value.clone()).font(TextStyle::new(17.0, 700.0).features("\"tnum\"")).color(k.fg).w_full().align(edge))
        .child(wrapping(l.name.clone()).font(TEXT_XS).color(k.muted).w_full().align(edge));
    let half = half.key(key).min_h(TOUCH);
    let half = if home { half.child(said).child(face) } else { half.child(face).child(said) };
    match l.player_id.clone() {
        Some(id) => half
            .role("button")
            .label(format!("{}, {}", l.name, l.value))
            .focusable(true)
            .press_scale(0.98)
            .on_press(move |s: &mut State, tx: &mut Tx| nav::open(s, Page::Player(id.clone()), tx)),
        None => half,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_side_is_sure_to_win() {
        assert_eq!(home_percent(0.999), 99.0);
        assert_eq!(home_percent(0.0), 1.0);
        assert_eq!(home_percent(0.7334), 73.0);
    }
}
