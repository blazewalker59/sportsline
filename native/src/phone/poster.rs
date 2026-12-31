//! A win's or a cash out's image with its line (docs/design/iphone.md, "The Lead"): the server's words over the Game's own line, or how
//! the Odds went since they got in, and the hills it makes out to the edges. The Legs are rows under it. Where the
//! line isn't whole, or the server's image isn't laid out as this knows it, the image stays as it came.

use rune::Color;
use serde_json::{Value, json};

use super::kalshi;
use super::line::colour::{Kit, kits, on};
use super::line::series::Series;
use super::line::{odds, stage};
use crate::api::accounts::{Point, Prediction};
use crate::api::record::Poster;
use crate::app::{Load, State};
use crate::ui::format::pct;
use crate::ui::theme::rgb;

const GROUND: u32 = 0x050506;
const WIDE: f32 = 1080.0;
const EDGE: f32 = 72.0;
/// Between two points along the line.
const STEP: f32 = 4.0;

/// What's drawn between the words and the Legs.
pub struct Field {
    /// The lead at each point along it, over level or under.
    lead: Vec<f32>,
    kits: [Kit; 2],
    /// What's over level, and under it.
    names: [String; 2],
    /// Lead changes are marked in a Game, and not where Odds cross a price.
    knots: bool,
}

impl Field {
    fn new(series: &Series, kits: [Kit; 2], names: [String; 2], knots: bool) -> Field {
        let n = (WIDE / STEP) as usize;
        let (end, win) = (series.now, series.now * 0.014);
        let at = |i: i32| series.lead(end * (i.clamp(0, n as i32) as f32) / n as f32, win);
        let soft = |i: i32| (at(i - 2) + 2.0 * at(i - 1) + 3.0 * at(i) + 2.0 * at(i + 1) + at(i + 2)) / 9.0;
        Field { lead: (0..=n as i32).map(soft).collect(), kits, names, knots }
    }

    /// The one Game all of it was on, when all of that Game is known; else its Odds.
    pub fn of(s: &State, id: &str) -> Option<Field> {
        let p = kalshi::find(s, id)?;
        // One sold in full was over then, whatever its Game did next: only its Odds go as far as that.
        let game = if p.status == "closed" { None } else { Field::game(p) };
        game.or_else(|| {
            let Some(Load::Ready(d)) = s.more.odds.get(id) else { return None };
            Field::odds(&d.history, p.entry_chance?)
        })
    }

    fn game(p: &Prediction) -> Option<Field> {
        let g = p.legs.first()?.game.as_ref()?;
        if g.status != "final" || p.legs.iter().any(|l| l.game.as_ref().is_none_or(|x| x.id != g.id)) {
            return None;
        }
        let line = stage::whole(g)?;
        let names = [g.away_team.abbreviation.clone(), g.home_team.abbreviation.clone()];
        Some(Field::new(&line, kits(&g.away_team, &g.home_team, true), names, true))
    }

    fn odds(history: &[Point], entry: f64) -> Option<Field> {
        let points = odds::points(history);
        if points.len() < 8 {
            return None;
        }
        let line = Series::of_odds(&points, entry, false)?;
        Some(Field::new(&line, odds::kits(super::look::sig(true)), [format!("Odds from {}", pct(entry)), String::new()], false))
    }
}

fn hex(c: Color) -> String {
    // Rune's are linear.
    let part = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", part(c.r), part(c.g), part(c.b))
}

struct Said {
    name: String,
    detail: String,
    figure: String,
}

/// The Legs as the server's image has them: a box across it for each, and what's written on it.
fn legs(marks: &[Value]) -> Option<Vec<Said>> {
    let mut all: Vec<Said> = vec![];
    for m in marks {
        if m["kind"] == "box" {
            if m["x"].as_f64()? == 0.0 {
                all.push(Said { name: String::new(), detail: String::new(), figure: String::new() });
            }
            continue;
        }
        let said = all.last_mut()?;
        let text = m["text"].as_str()?.to_string();
        *match (m["align"] == "right", said.name.is_empty()) {
            (true, _) => &mut said.figure,
            (_, true) => &mut said.name,
            _ => &mut said.detail,
        } = text;
    }
    all.iter().all(|l| !l.name.is_empty()).then_some(all).filter(|l| !l.is_empty())
}

fn path(points: &[[f32; 2]], color: String, line: Option<f32>) -> Value {
    let round = |v: f32| (v * 10.0).round() / 10.0;
    let points: Vec<[f32; 2]> = points.iter().map(|p| [round(p[0]), round(p[1])]).collect();
    json!({ "kind": "path", "x": 0, "y": 0, "color": color, "points": points, "line": line })
}

fn words(text: &str, x: f32, y: f32, size: f32, weight: u32, color: String) -> Value {
    json!({ "kind": "text", "x": x, "y": y, "text": text, "face": "sans", "weight": weight, "size": size, "color": color,
        "align": "left", "tracking": -0.01, "middle": false, "maxWidth": WIDE - 2.0 * EDGE })
}

/// The server's image with the line in it.
pub fn with_line(p: &Poster, f: &Field) -> Option<Poster> {
    let first = p.marks.iter().position(|m| m["kind"] == "box" && m["x"] == 0.0 && m["width"].as_f64() == Some(f64::from(WIDE)))?;
    let (head, rest) = p.marks.split_at(first);
    let legs = legs(rest)?;
    let top = rest[0]["y"].as_f64()? as f32;
    // A story keeps clear of what's laid over its foot.
    let foot = p.height as f32 - if p.height > 1500 { 250.0 } else { 28.0 };
    let tall = ((foot - top - 300.0) / legs.len() as f32).clamp(80.0, 122.0);
    let under = foot - tall * legs.len() as f32;
    if under - top < 200.0 {
        return None;
    }
    let mut marks = vec![];
    f.draw(top, under, &mut marks);
    // The words are over the line, so nothing of it covers them.
    marks.extend(head.iter().cloned());
    let (ink, muted, hair) = ("#f1f0ec".to_string(), "#a9a8a3".to_string(), "#2a2a2f".to_string());
    for (i, l) in legs.iter().enumerate() {
        let y = under + tall * i as f32;
        if i > 0 {
            marks.push(
                json!({ "kind": "box", "x": EDGE, "y": y - 1.0, "width": WIDE - 2.0 * EDGE, "height": 2, "color": hair, "radius": 0 }),
            );
        }
        let size = (tall * 0.34).round();
        let room = WIDE - 2.0 * EDGE - if l.figure.is_empty() { 0.0 } else { 330.0 };
        let mut name = words(&l.name, EDGE, y + tall / 2.0, size, 750, ink.clone());
        name["middle"] = json!(true);
        name["maxWidth"] = json!(room);
        if !l.detail.is_empty() {
            name["then"] = json!({ "text": format!(" {}", l.detail), "weight": 450, "color": muted });
        }
        marks.push(name);
        if !l.figure.is_empty() {
            // Where a Leg stood ("Live") is smaller than a score.
            let figure = if l.figure.contains(|c: char| c.is_ascii_digit()) { 0.56 } else { 0.34 };
            let mut n = words(&l.figure, WIDE - EDGE, y + tall / 2.0, (tall * figure).round(), 800, ink.clone());
            n["align"] = json!("right");
            n["middle"] = json!(true);
            n["maxWidth"] = json!(300.0);
            marks.push(n);
        }
    }
    Some(Poster { width: p.width, height: p.height, background: hex(rgb(GROUND)), marks })
}

impl Field {
    fn draw(&self, top: f32, foot: f32, out: &mut Vec<Value>) {
        let ground = rgb(GROUND);
        let high = foot - top;
        let most = |sign: f32| self.lead.iter().map(|l| l * sign).fold(0.0, f32::max);
        let (up, down) = (most(1.0), most(-1.0));
        let all = (up + down).max(0.1);
        // Each side has room as it led, and always some.
        let share = ((up + all * 0.3) / (all * 1.6)).clamp(0.24, 0.76);
        let level = top + high * share;
        let scale = (high * share * 0.66 / up.max(0.01)).min(high * (1.0 - share) * 0.66 / down.max(0.01));
        for (kit, sign, room) in [(self.kits[0], 1.0, level - top), (self.kits[1], -1.0, foot - level)] {
            self.side(kit, sign, room, level, scale, ground, out);
        }
        out.push(path(&[[0.0, level], [WIDE, level]], hex(on(ground, Color::WHITE, 0.3)), Some(2.0)));
        if self.knots {
            let mut was = f32::MIN;
            let mut had = 0.0f32;
            for (i, l) in self.lead.iter().enumerate() {
                let x = i as f32 * STEP;
                if had * l < 0.0 && x - was > 30.0 {
                    was = x;
                    let dot = |r: f32, c: Color| json!({ "kind": "box", "x": x - r, "y": level - r, "width": 2.0 * r, "height": 2.0 * r, "color": hex(c), "radius": r });
                    out.extend([dot(10.0, ground), dot(6.0, Color::WHITE)]);
                }
                if *l != 0.0 {
                    had = *l;
                }
            }
        }
        for (name, kit, y) in [(&self.names[0], self.kits[0], top + 44.0), (&self.names[1], self.kits[1], foot - 24.0)] {
            if !name.is_empty() {
                let mut t = words(&name.to_uppercase(), EDGE, y, 30.0, 700, hex(on(kit.hi, Color::WHITE, 0.35)));
                t["face"] = json!("mono");
                t["tracking"] = json!(0.02);
                // On its own ground, so the hills never run through it.
                let wide = name.chars().count() as f32 * 18.8 + 24.0;
                out.push(json!({ "kind": "box", "x": EDGE - 12.0, "y": y - 32.0, "width": wide, "height": 42, "color": hex(ground), "radius": 0 }));
                out.push(t);
            }
        }
    }

    /// One side of level: the hills around the line, each softer and fainter than the one inside it, then the line.
    #[allow(clippy::too_many_arguments)]
    fn side(&self, kit: Kit, sign: f32, room: f32, level: f32, scale: f32, ground: Color, out: &mut Vec<Value>) {
        let body: Vec<f32> = self.lead.iter().map(|l| (l * sign).max(0.0) * scale).collect();
        let x = |i: usize| i as f32 * STEP;
        let mut hills: Vec<Vec<f32>> = vec![];
        let mut off = 0.0;
        let mut last = body.clone();
        // Until the lowest of the last one is past the edge.
        while hills.len() < 60 && last.iter().copied().fold(f32::MAX, f32::min) < room {
            let step = if hills.len().is_multiple_of(2) { 15.0 } else { 27.0 };
            off += step;
            let soft = blur(&body, 2 + hills.len());
            last = soft.iter().zip(&last).map(|(s, was)| (s + off).max(was + 6.0)).collect();
            hills.push(last.clone());
        }
        let n = hills.len().max(1) as f32;
        let area = |h: &[f32]| {
            let mut p: Vec<[f32; 2]> = h.iter().enumerate().map(|(i, v)| [x(i), level - sign * v.min(room)]).collect();
            p.extend([[WIDE, level], [0.0, level]]);
            p
        };
        let edge = |h: &[f32]| -> Vec<Vec<[f32; 2]>> {
            // Only what's inside its half.
            let mut all = vec![vec![]];
            for (i, v) in h.iter().enumerate() {
                if *v < room {
                    all.last_mut().expect("one").push([x(i), level - sign * v]);
                } else if !all.last().expect("one").is_empty() {
                    all.push(vec![]);
                }
            }
            all.retain(|r: &Vec<_>| r.len() > 1);
            all
        };
        for (i, h) in hills.iter().enumerate().rev() {
            let far = 1.0 - i as f32 / n;
            let shade = if i.is_multiple_of(2) { 0.42 } else { 0.17 } * (0.3 + 0.7 * far);
            let (fill, ink) = if kit.hollow { (0.05, 0.22) } else { (shade, 0.62) };
            out.push(path(&area(h), hex(on(ground, kit.base, fill)), None));
            for run in edge(h) {
                out.push(path(&run, hex(on(ground, kit.hi, ink * (0.25 + 0.75 * far))), Some(if i.is_multiple_of(2) { 3.0 } else { 1.5 })));
            }
        }
        if body.iter().all(|v| *v < 0.5) {
            return;
        }
        for (k, amount) in [(1.0, 0.84), (0.66, 0.71), (0.34, 0.5)] {
            let part: Vec<f32> = body.iter().map(|v| v * k).collect();
            out.push(path(&area(&part), hex(if kit.hollow { ground } else { on(ground, kit.base, amount) }), None));
        }
        let runs = |k: f32| {
            let mut all: Vec<Vec<[f32; 2]>> = vec![vec![]];
            for (i, v) in body.iter().enumerate() {
                if *v > 0.0 {
                    all.last_mut().expect("one").push([x(i), level - sign * v * k]);
                } else if !all.last().expect("one").is_empty() {
                    all.push(vec![]);
                }
            }
            all.retain(|r| r.len() > 1);
            all
        };
        for i in 1..8 {
            for run in runs(i as f32 / 8.0) {
                out.push(path(&run, hex(on(ground, kit.hi, 0.35 + 0.05 * i as f32)), Some(1.5)));
            }
        }
        for run in runs(1.0) {
            out.push(path(&run, hex(kit.hi), Some(9.0)));
        }
    }
}

/// `v` softened over `r` points each way, three times: as good as round.
fn blur(v: &[f32], r: usize) -> Vec<f32> {
    let mut out = v.to_vec();
    for _ in 0..3 {
        let was = out.clone();
        let mut sums = vec![0.0f32];
        for x in &was {
            sums.push(sums.last().expect("one") + x);
        }
        for (i, o) in out.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(was.len()));
            *o = (sums[b] - sums[a]) / (b - a) as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::record::Posters;

    fn posters() -> Posters {
        serde_json::from_str(include_str!("../demo/posters.json")).unwrap()
    }

    /// One cashed out says so, and where each Leg stood, with its line as without.
    #[test]
    fn a_cash_out_says_so() {
        let all: std::collections::HashMap<String, Posters> = serde_json::from_str(include_str!("../demo/posters-sold.json")).unwrap();
        for (of, label, stood) in [("sold", "CASHED OUT", "Live"), ("partly", "PARTLY CASHED OUT", "Lost")] {
            let p = &all[of];
            for (p, money) in [(&p.post, true), (&p.story, true), (&p.hidden_post, false), (&p.hidden_story, false)] {
                let words = with_line(p, &field(false)).expect("laid out as it's known").words();
                let has = |w: &str| words.split(", ").any(|x| x == w);
                assert!(has(label) && has(stood) && !words.to_lowercase().contains("won"), "{words}");
                assert_eq!((words.contains('$'), has("PROFIT")), (money, money), "{words}");
            }
        }
    }

    fn field(knots: bool) -> Field {
        let lead = (0..=270).map(|i| (i as f32 / 21.0).sin() * 9.0 + (i as f32 / 7.0).cos() * 3.0).collect();
        Field { lead, kits: odds::kits(crate::phone::look::sig(true)), names: ["BOS".into(), "NYK".into()], knots }
    }

    /// Every word the server wrote is still on it, whole, and off the line; and with amounts off there's no money on it.
    #[test]
    fn it_keeps_the_words() {
        let all = posters();
        for (p, money) in [(&all.post, true), (&all.story, true), (&all.hidden_post, false), (&all.hidden_story, false)] {
            let made = with_line(p, &field(true)).expect("laid out as it's known");
            for w in p.words().split(", ").filter(|w| !w.contains("DEC")) {
                let said = made.marks.iter().any(|m| {
                    let has = |v: &Value| v["text"].as_str().is_some_and(|t| t.trim() == w);
                    has(m) || has(&m["then"])
                });
                assert!(said || w.contains("2026"), "{w} in {}", made.words());
            }
            assert_eq!(made.words().contains('$'), money);
            for m in made.marks.iter().filter(|m| m["kind"] == "path") {
                for at in m["points"].as_array().unwrap() {
                    let y = at[1].as_f64().unwrap();
                    assert!(y >= 588.0 - 0.1 && y <= f64::from(p.height), "{y}");
                }
            }
        }
    }

    #[test]
    fn an_image_it_doesnt_know_stays_as_it_came() {
        let mut p = posters().post;
        p.marks.retain(|m| m["kind"] == "text");
        assert!(with_line(&p, &field(false)).is_none());
    }

    #[test]
    fn a_few_prices_are_no_line() {
        let point =
            |i: usize| serde_json::from_value(json!({ "at": format!("2026-12-29T20:{i:02}"), "chance": 0.5 + i as f64 / 100.0 })).unwrap();
        let some = |n: usize| (0..n).map(point).collect::<Vec<Point>>();
        assert!(Field::odds(&some(4), 0.5).is_none());
        let f = Field::odds(&some(30), 0.5).unwrap();
        assert!(!f.knots && f.names[0] == "Odds from 50%" && f.lead.iter().all(|l| *l > -0.5));
    }

    /// Writes one to look at: `POSTER_OUT=dir cargo test … -- --ignored a_poster_to_look_at`.
    #[test]
    #[ignore = "writes files"]
    fn a_poster_to_look_at() {
        let Ok(dir) = std::env::var("POSTER_OUT") else { return };
        let all = posters();
        let g = crate::demo::entities::game("gm_bos_nyk").unwrap();
        let (a, h) = (&g.game.away_team, &g.game.home_team);
        let mut f = field(true);
        f.kits = kits(a, h, true);
        for (name, p) in [("post", &all.post), ("story", &all.story), ("hidden", &all.hidden_post)] {
            std::fs::write(format!("{dir}/{name}.json"), serde_json::to_vec(&with_line(p, &f).unwrap()).unwrap()).unwrap();
        }
    }
}
