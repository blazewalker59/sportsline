//! Sharp picks on the phone (predictions/SharpPicks.tsx; CONTEXT.md, "Sharp pick"): the day's slate,
//! each pick opening for its price and sources, how picks work, and the picks' own record.

use chrono::{DateTime, Local, NaiveDate, Utc};
use rune::{Color, El, Tx, col, el, icon, row, text};

use super::kalshi::*;
use super::{Frame, icons, nav};
use crate::api::record::{Called, calibration};
use crate::api::sharp::{
    Grade, PickKind, PickLeg, PickOutcome, PickResult, PriceDisplay, SharpPick, Slate, format_price, kalshi_event_url, market_kind_name,
    pct1, picks_record, pts, source_name,
};
use crate::app::{Load, State};
use crate::ui::images;
use crate::ui::record::CalCopy;
use crate::ui::signal::*;
use crate::ui::theme::*;

const PICKS: CalCopy = CalCopy {
    x: "Fair chance at the pick",
    y: "How often it won",
    legend: "Picks, by fair chance",
    versus: "the fair price said",
    noun: "settled picks",
    footnote: "On the line, the fair prices were right.",
};

/// The slate, or what there is instead; nothing until it's read, as on the web.
pub fn section(s: &State, f: Frame) -> Option<El> {
    let k = f.k;
    if coming(&s.more.slate) {
        return None;
    }
    let day = s.more.slate.ready().and_then(Option::as_ref).and_then(|x| NaiveDate::parse_from_str(&x.day, "%Y-%m-%d").ok());
    let day = day.map(|d| label(d.format("%b %-d").to_string(), k));
    let mut c = col().key("sharp").w_full().min_w(0.0).gap(8.0).child(section_label("Sharp picks", None, day, k));
    c = c.child(match &s.more.slate {
        Load::Ready(Some(x)) => panel(k).key("slate").child(slate(s, x, f)),
        Load::Failed(why) => nav::trouble("slate-error", "Couldn’t load today’s Sharp picks.", why, State::load_sharp, k),
        _ => super::game::quiet("no-slate", "The first slate comes out at 10am Eastern.", k),
    });
    let on = s.more.explain;
    c = c.child(
        row().child(
            nav::small_key("how-picks", if on { "Hide how picks work" } else { "How picks work" }, k)
                .expanded(on)
                .on_press(|s: &mut State| s.more.explain = !s.more.explain),
        ),
    );
    if on {
        c = c.child(
            col()
                .key("how-picks-work")
                .w_full()
                .gap(8.0)
                .children(crate::ui::sharp::how_it_works(k).map(|e| row().w_full().min_w(0.0).child(e))),
        );
    }
    Some(c.children(s.more.history.ready().and_then(|h| track_record(h, f))))
}

/// A row for each pick, then the combo; a tap opens one.
pub fn slate(s: &State, x: &Slate, f: Frame) -> El {
    let k = f.k;
    let mut picks: Vec<&SharpPick> = x.picks.iter().filter(|p| p.kind == PickKind::Single).collect();
    picks.extend(x.picks.iter().find(|p| p.kind == PickKind::Combo));
    let mut c = col().w_full().min_w(0.0).role("list").label("Sharp picks");
    for (i, p) in picks.iter().enumerate() {
        c = c.child(super::player::ruled(pick(s, p, f), i + 1 == picks.len(), k));
    }
    c
}

fn clock(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map(|t| t.with_timezone(&Local).format("%-I:%M %p").to_string()).unwrap_or_default()
}

/// Its start, then live, then how it came out.
fn status(p: &SharpPick, k: Sig) -> El {
    let started = DateTime::parse_from_rfc3339(&p.starts_at).is_ok_and(|t| Utc::now() >= t);
    match p.result {
        Some(PickResult::Won) => text("● WON").font(LABEL_3XS_BOLD).color(k.gain),
        Some(PickResult::Lost) => text("○ LOST").font(LABEL_3XS_BOLD).color(k.negative),
        Some(PickResult::Void) => label("Void", k),
        None if started => row().gap(5.0).center_y().child(led_lit(8.0)).child(label("Live", k)),
        None => label(clock(&p.starts_at), k),
    }
}

/// The edge and its grade: Strong is inked, Thin reads faint.
fn edge(p: &SharpPick, k: Sig) -> El {
    let t = format!("{}{:.1} {}", if p.edge >= 0.0 { "+" } else { "−" }, (p.edge * 100.0).abs(), p.grade.label().to_uppercase());
    let cap = row().h(26.0).px(7.0).center().radius(7.0);
    let (cap, ink) = match p.grade {
        Grade::Strong => (cap.fill(k.fg), k.bg),
        Grade::Edge => (key_cap(cap, false, k), k.fg),
        Grade::Thin => (key_cap(cap, false, k), k.muted),
    };
    cap.child(text(t).font(LABEL_3XS_BOLD.tracking(0.2)).color(ink))
}

fn pick(s: &State, p: &SharpPick, f: Frame) -> El {
    let k = f.k;
    let shown = s.more.price_display;
    let combo = p.kind == PickKind::Combo;
    let open = s.more.open_picks.contains(&p.id);
    let legs = p.legs.as_deref().unwrap_or_default();
    let worth = format_price(p.worth_it_under.unwrap_or(0.0), shown);
    let many = shown == PriceDisplay::Multiplier;
    let (name, under, price) = if combo {
        let take = if many { format!("Take it at {worth} or more") } else { format!("Take it under {worth}") };
        ("Combo".to_string(), legs.iter().map(|l| l.title.as_str()).collect::<Vec<_>>().join(" + "), take)
    } else {
        (p.title.clone(), p.game_label.clone(), format!("Kalshi {}", format_price(p.price, shown)))
    };
    let mut top = row().w_full().min_w(0.0).gap(8.0);
    if let Some(l) = p.league {
        top = top.child(el().pt(3.0).child(images::league_logo(l, 14.0)));
    }
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(wrapping(name.clone()).font(TEXT_SM_BOLD).color(k.fg))
        .child(wrapping(under.to_uppercase()).font(LABEL_3XS.lh(15.0)).color(k.muted));
    let mut line = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(wrapping(format!("{price} · sharp books {}", pct1(p.fair))).font(TEXT_XS).color(k.muted).w(0.0).grow(1.0));
    if !combo || p.result.is_some() {
        line = line.child(status(p, k));
    }
    let id = p.id.clone();
    let head = col()
        .key(format!("pick-{}", p.id))
        .role("button")
        .label(format!("{name}, {under}"))
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .px(16.0)
        .py(12.0)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.toggle_pick(&id);
            tx.haptic(rune::Haptic::Selection);
        })
        .child(top.child(words).child(edge(p, k)))
        .child(line);
    let c = col().w_full().min_w(0.0).child(head);
    if !open {
        return c;
    }
    let more = col().key(format!("pick-more-{}", p.id)).w_full().min_w(0.0).gap(8.0).px(16.0).pb(12.0);
    c.child(if combo { combo_more(legs, shown, &worth, more, k) } else { single_more(p, more, k) })
}

fn single_more(p: &SharpPick, c: El, k: Sig) -> El {
    let cents = |v: f64| format!("{}¢", (v * 100.0).round());
    let mut what = vec![format!("{} + {} fee", cents(p.price), cents(p.fee))];
    what.extend(p.market_kind.as_deref().map(|m| market_kind_name(m).to_string()));
    what.extend(p.side.as_ref().map(|x| x.to_uppercase()));
    what.push(clock(&p.starts_at));
    let mut c = c.child(wrapping(what.join(" · ")).font(TEXT_XS).color(k.muted));
    if let Some(x) = &p.form {
        let lead = if x.lean > 0.05 {
            "▲ Form backs it"
        } else if x.lean < -0.05 {
            "▼ Form leans against"
        } else {
            "· Form is even"
        };
        let bold = rune::Span { color: Some(k.fg), ..rune::Span::new(0, lead.len()).weight(700.0) };
        c = c.child(wrapping(format!("{lead}: {}", x.note)).font(TEXT_XS).color(k.muted).spans(vec![bold]));
    }
    let mut books = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for b in &p.sources {
        let fair = if p.side.as_deref() == Some("no") { 1.0 - b.prob } else { b.prob };
        books = books.child(
            well(row(), k)
                .px(7.0)
                .py(3.0)
                .radius(6.0)
                .child(text(format!("{} {}", source_name(&b.source), pct1(fair))).font(TEXT_XS).color(k.fg)),
        );
    }
    c = c.child(books);
    match &p.market_ticker {
        Some(t) => {
            let url = kalshi_event_url(t, p.game_title.as_deref());
            c.child(row().child(link_key(
                format!("pick-kalshi-{}", p.id),
                "Open in Kalshi",
                &format!("Open {} in Kalshi", p.game_label),
                url,
                k,
            )))
        }
        None => c,
    }
}

fn combo_more(legs: &[PickLeg], shown: PriceDisplay, worth: &str, mut c: El, k: Sig) -> El {
    for (i, l) in legs.iter().enumerate() {
        let mark = match l.result {
            Some(PickResult::Won) => "● ",
            Some(PickResult::Lost) => "○ ",
            _ => "",
        };
        c = c.child(
            row()
                .key(format!("combo-leg-{i}"))
                .role("link")
                .label(format!("Open {} in Kalshi", l.game_label))
                .focusable(true)
                .w_full()
                .min_w(0.0)
                .min_h(super::TOUCH)
                .gap(8.0)
                .center_y()
                .on_press(go_to(kalshi_event_url(&l.market_ticker, l.game_title.as_deref())))
                .child(images::league_logo(l.league, 13.0))
                .child(
                    col()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(wrapping(format!("{} · {}", l.title, l.game_label)).font(TEXT_XS_SEMI).color(k.fg))
                        .child(text(format!("{mark}{} · {}", format_price(l.price, shown), pct1(l.fair))).font(TEXT_XS).color(k.muted)),
                )
                .child(label("Kalshi", k))
                .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(k.muted)),
        );
    }
    let rule = if shown == PriceDisplay::Multiplier { format!("paying {worth} or more") } else { format!("under {worth}") };
    c.child(wrapping(format!("Kalshi prices a combo when you build it. Any quote {rule} is worth taking.")).font(TEXT_XS).color(k.muted))
}

/// How the picks themselves have done: against the close first, then results.
fn track_record(rows: &[PickOutcome], f: Frame) -> Option<El> {
    let k = f.k;
    if rows.is_empty() {
        return None;
    }
    let r = picks_record(rows);
    let one = &r.singles;
    let roi =
        |v: Option<f64>| v.map_or("—".to_string(), |r| format!("{}{}%", if r >= 0.0 { "+" } else { "−" }, (r * 100.0).abs().round()));
    let clv = |v: Option<f64>| v.map_or("—".to_string(), pts);
    let beat = if one.closed > 0 { format!("{}%", (one.beat_close as f64 / one.closed as f64 * 100.0).round()) } else { "—".into() };
    let of = if one.closed > 0 { format!("{} of {}", one.beat_close, one.closed) } else { "after first starts".into() };
    let mut c = col()
        .key("picks-record")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(section_label("Picks record", None, Some(label(format!("{} picks", one.picks), k)), k))
        .child(stats(
            "picks-stats",
            vec![
                ("Beat the close", beat, k.fg, Some(of)),
                ("Avg vs close", clv(one.avg_clv), k.fg, Some("closing line value".into())),
                (
                    "Record",
                    format!("{}–{}", one.won, one.lost),
                    k.fg,
                    Some(if one.roi.is_none() { "none settled".into() } else { format!("{} return", roi(one.roi)) }),
                ),
            ],
            f,
            k,
        ));
    let wide = f.width >= 350.0;
    let mut heads = vec![("#", 30.0)];
    if wide {
        heads.push(("Close", 64.0));
    }
    heads.extend([("W–L", 50.0), ("Return", 52.0)]);
    let lines = r.by_grade.iter().chain([&r.combos]).map(|l| {
        let mut v: Vec<(String, Color)> = vec![(l.picks.to_string(), k.muted)];
        if wide {
            v.push((clv(l.avg_clv), k.fg));
        }
        v.push((format!("{}–{}", l.won, l.lost), k.fg));
        v.push((roi(l.roi), l.roi.map_or(k.fg, |r| money_ink(r, k))));
        (l.label.to_string(), v)
    });
    c = c.child(panel(k).padding(12.0).child(super::record::table("grade-table", "Grade", &heads, lines.collect(), k)));
    let called: Vec<Called> = rows
        .iter()
        .filter(|r| r.kind == PickKind::Single)
        .filter_map(|r| match r.result {
            Some(PickResult::Won) => Some(Called { chance: r.fair, won: true }),
            Some(PickResult::Lost) => Some(Called { chance: r.fair, won: false }),
            _ => None,
        })
        .collect();
    let cal = calibration(&called);
    Some(if cal.count >= 10 { c.children(super::record::calibration("picks-calibration", &cal, &PICKS, f)) } else { c })
}
