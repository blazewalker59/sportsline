//! A Game on Kalshi (the web's KalshiLines.tsx): the way to its page, and what each side of its
//! winner, main spread and main total costs now.

use rune::tok::TextStyle;
use rune::{Align, El, col, row, text};

use super::kalshi::link_key;
use crate::api::sharp::{PriceDisplay, format_price};
use crate::api::{GameKalshi, GameSummary};
use crate::ui::format::num;
use crate::ui::signal::*;
use crate::ui::theme::*;

fn signed(line: f64) -> String {
    format!("{}{}", if line < 0.0 { "−" } else { "+" }, num(line.abs()))
}

/// A side's line, if it has one, and its price.
type Cell = (Option<String>, f64);

pub fn view(g: &GameSummary, kalshi: &GameKalshi, shown: PriceDisplay, k: Sig) -> El {
    let (a, h) = (&g.away_team.abbreviation, &g.home_team.abbreviation);
    let link = link_key("game-kalshi", "Open in Kalshi", &format!("Open {a} at {h} in Kalshi"), kalshi.url.clone(), k);
    let c = col().key("kalshi-lines").w_full().min_w(0.0).gap(8.0).child(section_label("Lines", None, Some(link), k));
    let mut columns: Vec<(&str, [Cell; 2])> = vec![];
    if let Some(w) = &kalshi.winner {
        columns.push(("Winner", [(None, w.away), (None, w.home)]));
    }
    if let Some(s) = &kalshi.spread {
        columns.push(("Spread", [(Some(signed(s.away.line)), s.away.price), (Some(signed(s.home.line)), s.home.price)]));
    }
    if let Some(t) = &kalshi.total {
        columns.push(("Total", [(Some(format!("O {}", num(t.line))), t.over), (Some(format!("U {}", num(t.line))), t.under)]));
    }
    if columns.is_empty() {
        return c;
    }
    let mut names = col().gap(8.0).child(label(" ", k));
    for t in [a, h] {
        names = names.child(text(t.clone()).font(TextStyle::new(15.0, 700.0).lh(38.0)).color(k.fg));
    }
    let mut table = row().w_full().min_w(0.0).gap(10.0);
    table = table.child(names);
    for (name, sides) in columns {
        let mut part = col().w(0.0).grow(1.0).min_w(0.0).gap(8.0).child(label(name, k).w_full().align(Align::End));
        for (line, price) in sides {
            let cost = text(format_price(price, shown)).font(TextStyle::new(16.0, 700.0).lh(20.0).features("\"tnum\"")).color(k.fg);
            // Its line over its price, so three fit beside each other at any size of text.
            let over = line.map(|l| text(l).font(TextStyle::new(12.5, 500.0).lh(18.0).features("\"tnum\"")).color(k.muted));
            part = part.child(col().w_full().h(38.0).items_end().justify_center().children(over).child(cost));
        }
        table = table.child(part);
    }
    c.child(panel(k).key("kalshi-table").role("table").label("Kalshi prices").padding(16.0).child(table))
}
