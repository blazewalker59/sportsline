//! Settings: the Leagues' order and which are hidden (follows/LeagueList.tsx), how Kalshi's prices read,
//! and light or dark. Each is saved as it's changed.

use rune::{El, col, text};

use super::kalshi::choice;
use super::order::{self, Item, Moving};
use super::{Frame, alerts, nav};
use crate::api::League;
use crate::api::actions::LeagueSettings;
use crate::api::sharp::PriceDisplay;
use crate::app::State;
use crate::ui::images;
use crate::ui::signal::*;

#[derive(Default)]
pub struct Look {
    moving: Option<Moving>,
}

pub fn view(s: &State, f: Frame) -> El {
    let k = f.k;
    let title = text("Settings").font(TITLE).color(k.fg);
    let part = |name: &str, body: El| col().w_full().min_w(0.0).gap(6.0).child(section_label(name, None, None, k)).child(body);
    let leagues = match &s.account.leagues {
        Some(l) => leagues(s, l, f),
        None => nav::waiting("your Leagues", &[360.0], k),
    };
    let prices = choice(
        "price-display",
        "Kalshi prices",
        &[(PriceDisplay::Cents, "Cents"), (PriceDisplay::Multiplier, "Multiplier")],
        s.more.price_display,
        State::set_price_display,
        k,
    );
    let look =
        choice("appearance", "Appearance", &[(None, "Auto"), (Some(false), "Light"), (Some(true), "Dark")], s.dark, State::set_dark, k);
    let body = col()
        .w_full()
        .min_w(0.0)
        .gap(24.0)
        .children(super::door::view::demo_note(s, k))
        .children(super::last_night::way_in(s, k))
        .child(part("Accounts", super::accounts::view::rows(s, k)))
        .children(alerts::settings(s, f).map(|a| part("Alerts", a)))
        .child(part("Leagues", leagues))
        .child(part("Kalshi prices", prices))
        .child(part("Appearance", look))
        .children(super::door::view::pages(s, k).map(|p| part("About", p)))
        .children(super::door::view::way_out(s, k));
    nav::screen("settings", title, None, body, f, |e| e)
}

fn leagues(s: &State, l: &LeagueSettings, f: Frame) -> El {
    // All needs a League to show: the last one can't be hidden.
    let last = l.order.iter().filter(|x| !l.hidden.contains(x)).count() <= 1;
    let items = l
        .order
        .iter()
        .map(|&league| {
            let on = !l.hidden.contains(&league);
            let flip: Box<dyn Fn(&mut State)> = Box::new(move |s| hide(s, league, on));
            Item {
                id: league.slug().into(),
                name: league.label().into(),
                mark: images::league_logo(league, 24.0),
                on,
                flip: (!on || !last).then_some(flip),
            }
        })
        .collect();
    order::list("league-order", "Leagues, in order", items, s.phone.settings.moving.as_ref(), |s| &mut s.phone.settings.moving, put, f)
}

fn hide(s: &mut State, league: League, hide: bool) {
    let Some(mut to) = s.account.leagues.clone() else { return };
    to.hidden.retain(|l| *l != league);
    if hide {
        to.hidden.push(league);
    }
    s.arrange_leagues(to);
}

fn put(s: &mut State, from: usize, to: usize) {
    let Some(mut all) = s.account.leagues.clone() else { return };
    if from == to || from.max(to) >= all.order.len() {
        return;
    }
    let league = all.order.remove(from);
    all.order.insert(to, league);
    s.arrange_leagues(all);
}
