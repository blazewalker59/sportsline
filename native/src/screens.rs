//! Predictions and Fantasy, read-only and scrappy: roughly the web's main views
//! (src/components/predictions/PredictionsScreen.tsx, src/components/fantasy/FantasyScreen.tsx).

use super::*;
use crate::accounts::{FantasyLeague, Matchup, MatchupSide, Prediction};

fn pct(c: f64) -> String { format!("{}%", (c * 100.0).round()) }

fn money(d: f64) -> String { format!("${:.2}", d.abs()) }

fn signed(d: f64) -> String { format!("{}{}", if d >= 0.0 { "+" } else { "−" }, money(d)) }

fn tone(d: f64, k: Sig) -> Color { if d > 0.0 { rgb(0x2f9e5b) } else if d < 0.0 { k.live } else { k.muted } }

fn section(label: String, k: Sig) -> El { text(label).font(LABEL).color(k.muted).mt(10.0) }

fn card(k: Sig) -> El {
    col().w_full().padding(16.0).gap(8.0).radius(18.0).fill(k.surface).border(1.0, k.border).shadow(1.0, 0.0, k.highlight)
}

/// A segmented odds meter, like the web's `Meter`.
fn meter(chance: f64, k: Sig) -> El {
    let mut r = row().gap(2.0).w_full();
    for i in 0..20 {
        let lit = (i as f64) < (chance * 20.0).round();
        r = r.child(el().h(6.0).grow(1.0).radius(1.5).fill(if lit { SIGNAL() } else { k.well }));
    }
    r
}

fn scroll_page(key: &'static str, list: El) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).items_center().child(list).scroll(ScrollSpec::default())
}

fn page(key: &'static str) -> El {
    col().key(key).gap(12.0).px(20.0).pt(14.0).pb(40.0).max_w(680.0).w_full()
}

/// "Link it in the web app": the screen's page on the server, where linking lives.
fn link_card(s: &State, key: &'static str, title: &str, body: &str, path: &'static str, k: Sig) -> El {
    let url = format!("{}{path}", s.base);
    card(k).key(key)
        .child(text(title.to_string()).font(HEADLINE).color(k.fg).wrap())
        .child(text(body.to_string()).font(SMALL).color(k.muted).wrap())
        .child(row().child(button("open-web", &format!("Open {}", url.trim_start_matches("https://").trim_start_matches("http://")), true, k)
            .on_press_tx(move |_: &mut State, tx: &mut Tx| { let _ = tx.open_url(&url); })))
        .child(text("Linking stays in the web app: the Mac app only reads.".to_string()).font(LABEL_LIGHT).color(k.muted))
}

fn refresh(key: &'static str, f: fn(&mut State), k: Sig) -> El {
    text("REFRESH").key(key).role("button").font(LABEL).color(k.fg).px(10.0).py(6.0).radius(10.0)
        .fill(k.surface).border(1.0, k.border).on_press(move |s: &mut State| f(s))
}

fn loading_or_error<T>(load: &Load<T>, k: Sig) -> Option<El> {
    match load {
        Load::Idle | Load::Loading => Some(text("Loading…").font(SMALL).color(k.muted).padding(24.0)),
        Load::Failed(e) => Some(text(format!("Couldn't load: {e}")).font(SMALL).color(k.live).wrap().padding(16.0).radius(12.0).fill(k.well)),
        Load::Ready(_) => None,
    }
}

// ---------------------------------------------------------------- Predictions

pub fn predictions(s: &State, k: Sig) -> El {
    let mut list = page("predictions")
        .child(row().w_full().justify_between().center_y()
            .child(text("PREDICTIONS · KALSHI").font(LABEL).color(k.fg))
            .child(refresh("refresh-predictions", |s| s.load_predictions(), k)));
    if let Some(e) = loading_or_error(&s.preds, k) { return scroll_page("predictions-scroll", list.child(e)); }
    let Load::Ready((p, record)) = &s.preds else { unreachable!() };
    if !p.linked {
        list = list.child(link_card(s, "link-kalshi", "Link Kalshi in the web app",
            "Your Predictions come from a read-only Kalshi key. Add one on the Predictions page in Sportsline on the web, then refresh here.",
            "/predictions", k));
        return scroll_page("predictions-scroll", list);
    }
    if let Some(c) = &p.connection {
        if c.status == "error" {
            list = list.child(text(format!("Kalshi stopped answering: {}. Fix the key in the web app.", c.last_error.clone().unwrap_or_default()))
                .font(SMALL).color(k.live).wrap().padding(12.0).radius(12.0).fill(k.well));
        }
    }
    let open: Vec<&Prediction> = p.predictions.iter().filter(|p| p.status == "open").collect();
    let settled: Vec<&Prediction> = p.predictions.iter().filter(|p| p.status != "open").collect();
    let value: f64 = open.iter().filter_map(|p| p.value).sum();
    let cost: f64 = open.iter().map(|p| p.cost).sum();
    let r = record.summary();
    let stat = |label: &str, v: String, c: Color| col().gap(2.0).grow(1.0)
        .child(text(label.to_string()).font(LABEL_LIGHT).color(k.muted))
        .child(text(v).font(NUM_SM).color(c));
    list = list.child(card(k).key("portfolio")
        .child(row().w_full().gap(12.0)
            .child(stat("OPEN", open.len().to_string(), k.fg))
            .child(stat("WORTH NOW", money(value), k.fg))
            .child(stat("IF CASHED OUT", signed(value - cost), tone(value - cost, k)))
            .child(stat("RECORD", format!("{}–{}", r.won, r.lost), k.fg))
            .child(stat("NET", signed(r.pnl), tone(r.pnl, k)))));
    list = list.child(section(format!("OPEN · {}", open.len()), k));
    if open.is_empty() { list = list.child(text("Nothing open.").font(SMALL).color(k.muted)); }
    for p in open { list = list.child(prediction_card(p, k)); }
    list = list.child(section(format!("SETTLED · {}", settled.len()), k));
    for p in settled {
        let won = p.result.as_deref() == Some("won");
        let pnl = p.pnl.unwrap_or(0.0);
        list = list.child(row().key(format!("settled-{}", p.id)).w_full().gap(10.0).py(9.0).center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(p.result.clone().unwrap_or_else(|| p.status.clone()).to_uppercase()).font(LABEL).color(if won { rgb(0x2f9e5b) } else { k.muted }).w(52.0))
            .child(text(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)).font(SMALL).color(k.fg).grow(1.0).shrink().wrap())
            .child(text(signed(pnl)).font(LABEL).color(tone(pnl, k))));
    }
    scroll_page("predictions-scroll", list)
}

fn prediction_card(p: &Prediction, k: Sig) -> El {
    let game = p.legs.iter().find_map(|l| l.game.as_ref());
    let won = p.legs.iter().filter(|l| l.status == "won").count();
    let head = if p.kind == "combo" {
        format!("COMBO · {won}/{} HIT", p.legs.len())
    } else if let Some(g) = game {
        format!("{} · {} @ {} · {}", g.league.label(), g.away_team.abbreviation, g.home_team.abbreviation, game_status(g))
    } else { "PREDICTION".into() };
    let live = game.is_some_and(|g| g.status == "live");
    let mut c = card(k).key(format!("pred-{}", p.id))
        .child(row().gap(8.0).center_y().child(led(live)).child(text(head).font(LABEL).color(if live { k.live } else { k.muted })))
        .child(text(format!("{}{}", if p.side == "no" { "Not: " } else { "" }, p.title)).font(BODY_BOLD).color(k.fg).wrap());
    let profit = p.value.map(|v| v - p.cost);
    let mut nums = row().w_full().justify_between().items_end()
        .child(text(p.chance.map(pct).unwrap_or("—".into())).font(NUM).color(k.fg));
    let mut side = col().gap(2.0).items_end();
    if let Some(d) = profit {
        side = side.child(text(format!("{} {}", if d >= 0.0 { "▲" } else { "▼" }, signed(d))).font(LABEL).color(tone(d, k)));
    }
    if let (Some(c), Some(e)) = (p.chance, p.entry_chance) {
        let mv = ((c - e) * 100.0).round();
        side = side.child(text(format!("{} {} FROM {}", if mv >= 0.0 { "▲" } else { "▼" }, mv.abs(), pct(e))).font(LABEL_LIGHT).color(k.muted));
    }
    side = side.child(text(format!("PAYS {} · COST {}", money(p.contracts), money(p.cost))).font(LABEL_LIGHT).color(k.muted));
    nums = nums.child(side);
    c = c.child(nums);
    if let Some(ch) = p.chance { c = c.child(meter(ch, k)); }
    if p.kind == "single" {
        if let Some(pr) = p.legs.first().and_then(|l| l.progress.as_ref()) {
            c = c.child(text(format!("{} / {} {}", pr.current, pr.target, pr.label)).font(LABEL).color(k.fg));
        }
    } else {
        for l in &p.legs {
            let (g, col_) = match l.status.as_str() { "won" => ("●", rgb(0x2f9e5b)), "lost" => ("×", k.live), _ => ("○", k.muted) };
            c = c.child(row().gap(8.0).center_y()
                .child(text(g).font(SMALL).color(col_).w(12.0))
                .child(text(l.title.clone()).font(SMALL).color(k.fg).grow(1.0).shrink())
                .child(text(l.chance.map(pct).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted)));
        }
    }
    c
}

// ---------------------------------------------------------------- Fantasy

pub fn fantasy(s: &State, k: Sig) -> El {
    if let Some((id, load)) = &s.league { return league_page(s, id, load, k); }
    let mut list = page("fantasy")
        .child(row().w_full().justify_between().center_y()
            .child(text("FANTASY").font(LABEL).color(k.fg))
            .child(refresh("refresh-fantasy", |s| s.load_fantasy(), k)));
    if let Some(e) = loading_or_error(&s.fantasy, k) { return scroll_page("fantasy-scroll", list.child(e)); }
    let Load::Ready(f) = &s.fantasy else { unreachable!() };
    if !f.linked {
        list = list.child(link_card(s, "link-fantasy", "Link ESPN or Sleeper in the web app",
            "Your leagues, Matchups and Standings come from ESPN or Sleeper. Connect them on the Fantasy page in Sportsline on the web, then refresh here.",
            "/fantasy", k));
        return scroll_page("fantasy-scroll", list);
    }
    let mut links = vec![];
    if let Some(e) = &f.espn { links.push(format!("ESPN {}", if e.status == "ok" { "OK".into() } else { format!("ERROR: {}", e.last_error.clone().unwrap_or_default()) })); }
    if let Some(sl) = &f.sleeper { links.push(format!("SLEEPER @{} {}", sl.username, if sl.status == "ok" { "OK" } else { "ERROR" })); }
    list = list.child(text(links.join(" · ")).font(LABEL_LIGHT).color(k.muted));
    if f.leagues.is_empty() { list = list.child(text("No leagues yet.").font(SMALL).color(k.muted)); }
    for l in &f.leagues { list = list.child(league_card(l, k)); }
    scroll_page("fantasy-scroll", list)
}

fn side_score(side: &MatchupSide, right: bool, k: Sig) -> El {
    let mut c = col().gap(2.0).grow(1.0);
    c = if right { c.items_end() } else { c };
    c.child(text(side.name.clone()).font(BODY_BOLD).color(k.fg))
        .child(text(side.record.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
        .child(text(format!("{}", side.score)).font(NUM).color(k.fg))
        .child(text(side.projected.map(|p| format!("PROJ {p}")).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted))
}

fn matchup_hero(m: &Matchup, k: Sig) -> El {
    let mut r = row().w_full().center_y().gap(12.0).child(side_score(&m.mine, false, k));
    r = r.child(text("VS").font(LABEL).color(k.muted));
    r = match &m.opponent { Some(o) => r.child(side_score(o, true, k)), None => r.child(text("BYE").font(LABEL).color(k.muted)) };
    let mut c = col().gap(10.0).w_full().child(r);
    if let Some(cats) = &m.categories {
        for cat in cats {
            let lead = cat.leader.as_deref();
            c = c.child(row().w_full().justify_between()
                .child(text(cat.mine.clone()).font(LABEL).color(if lead == Some("mine") { k.fg } else { k.muted }))
                .child(text(cat.label.clone()).font(LABEL_LIGHT).color(k.muted))
                .child(text(cat.opponent.clone()).font(LABEL).color(if lead == Some("opponent") { k.fg } else { k.muted })));
        }
    }
    c
}

fn league_card(l: &FantasyLeague, k: Sig) -> El {
    let id = l.id.clone();
    let mut c = card(k).key(format!("league-{}", l.id)).role("button").label(l.name.clone()).focusable(true).press_scale(0.99)
        .child(row().w_full().justify_between()
            .child(text(format!("{} · {} · {}", l.provider.to_uppercase(), l.sport.to_uppercase(), l.name)).font(LABEL).color(k.fg))
            .child(text(if l.enabled { "OPEN ›" } else { "OFF" }).font(LABEL).color(k.muted)));
    if let Some(e) = &l.last_error { c = c.child(text(format!("Last sync failed: {e}")).font(SMALL).color(k.live).wrap()); }
    match &l.matchup {
        Some(m) => {
            c = c.child(text(format!("WEEK {} · {}", m.matchup_period, m.as_of.as_deref().map(ago).map(|a| format!("UPDATED {a} AGO")).unwrap_or_default())).font(LABEL_LIGHT).color(k.muted))
                .child(matchup_hero(m, k));
        }
        None => c = c.child(text("No Matchup this week.").font(SMALL).color(k.muted)),
    }
    c.on_press(move |s: &mut State| s.open_league(id.clone()))
}

fn lineup(side: &MatchupSide, k: Sig) -> El {
    let mut c = col().gap(0.0).grow(1.0).min_w(0.0)
        .child(text(side.name.to_uppercase()).font(LABEL).color(k.fg).pb(6.0));
    for p in side.lineup.iter().filter(|p| p.starter) {
        c = c.child(row().w_full().gap(8.0).py(6.0).center_y().border_sides([0.0, 0.0, 1.0, 0.0], k.border)
            .child(text(p.slot.clone()).font(LABEL_LIGHT).color(k.muted).w(36.0))
            .child(col().grow(1.0).shrink().min_w(0.0)
                .child(text(p.name.clone()).font(SMALL).color(k.fg))
                .child(text(format!("{}{}", p.team_abbrev.clone().unwrap_or_default(), p.injury.as_deref().map(|i| format!(" · {i}")).unwrap_or_default())).font(LABEL_LIGHT).color(k.muted)))
            .child(text(p.points.map(|v| format!("{v}")).unwrap_or("—".into())).font(LABEL).color(k.fg)));
    }
    c
}

fn league_page(s: &State, _id: &str, load: &Load<FantasyLeaguePage>, k: Sig) -> El {
    let back = text("‹ LEAGUES").key("league-back").role("button").font(LABEL).color(k.fg).px(10.0).py(6.0).radius(10.0)
        .fill(k.surface).border(1.0, k.border).on_press(|s: &mut State| s.league = None);
    let mut list = page("league").child(row().w_full().justify_between().center_y().child(back));
    let _ = s;
    if let Some(e) = loading_or_error(load, k) { return scroll_page("league-scroll", list.child(e)); }
    let Load::Ready(pg) = load else { unreachable!() };
    let l = &pg.league;
    list = list.child(text(l.name.clone()).font(HEADLINE).color(k.fg))
        .child(text(format!("{} · {} · {}", l.provider.to_uppercase(), l.sport.to_uppercase(), l.team_name.clone().unwrap_or_default())).font(LABEL_LIGHT).color(k.muted));
    if let Some(m) = &l.matchup {
        let mut lineups = row().w_full().gap(16.0).items_start().child(lineup(&m.mine, k));
        if let Some(o) = &m.opponent { lineups = lineups.child(lineup(o, k)); }
        list = list.child(section(format!("MATCHUP · WEEK {}", m.matchup_period), k))
            .child(card(k).child(matchup_hero(m, k)))
            .child(lineups);
    }
    if let Some(st) = &pg.standings {
        let mut t = card(k).key("standings").gap(0.0);
        let playoff = st.playoff_teams.unwrap_or(0.0);
        for r in &st.rows {
            let ink = if r.mine { k.fg } else { k.notable };
            t = t.child(row().w_full().gap(10.0).py(7.0).center_y()
                .border_sides([0.0, 0.0, if r.rank == playoff { 2.0 } else { 1.0 }, 0.0], if r.rank == playoff { k.muted } else { k.border })
                .child(text(format!("{}", r.rank)).font(LABEL).color(k.muted).w(20.0))
                .child(text(r.name.clone()).font(if r.mine { BODY_BOLD } else { SMALL }).color(ink).grow(1.0))
                .child(text(format!("{}-{}{}", r.wins, r.losses, if r.ties > 0.0 { format!("-{}", r.ties) } else { String::new() })).font(LABEL).color(ink).w(52.0))
                .child(text(r.points_for.map(|p| format!("{p:.1}")).unwrap_or_default()).font(LABEL_LIGHT).color(k.muted).w(60.0))
                .child(text(r.streak.clone().unwrap_or_default()).font(LABEL_LIGHT).color(k.muted).w(28.0)));
        }
        list = list.child(section("STANDINGS".into(), k)).child(t);
    }
    if let Some(ld) = &pg.leaders {
        let mut t = card(k).key("leaders").gap(0.0);
        for (i, p) in ld.players.iter().take(10).enumerate() {
            t = t.child(row().w_full().gap(10.0).py(7.0).center_y().border_sides([0.0, 0.0, 1.0, 0.0], k.border)
                .child(text(format!("{}", i + 1)).font(LABEL).color(k.muted).w(20.0))
                .child(col().grow(1.0)
                    .child(text(p.name.clone()).font(if p.mine { BODY_BOLD } else { SMALL }).color(k.fg))
                    .child(text(format!("{} · {}", p.team_abbrev.clone().unwrap_or_default(), p.fantasy_team)).font(LABEL_LIGHT).color(k.muted)))
                .child(text(format!("{}", p.points)).font(LABEL).color(k.fg)));
        }
        list = list.child(section(format!("SCORING LEADERS · PERIOD {}", ld.scoring_period), k)).child(t);
    }
    scroll_page("league-scroll", list)
}
