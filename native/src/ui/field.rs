//! League visuals drawn from typed detail (api::detail): the MLB strike zone (catcher's view),
//! base diamond and outs, the NHL rink, and a live Game's Situation (count and bases, down and
//! distance, who's on the court, strength). They follow the web's `mlb/StrikeZone.tsx`,
//! `mlb/Bases.tsx` and `nhl/Rink.tsx`.

use rune::shape::LineCap;
use rune::{Color, El, Shape, canvas, col, el, row, text};

use super::charts::circle_points;
use super::entity::readout;
use super::format::num;
use super::theme::*;
use crate::api::GameDetail;
use crate::api::detail::{Pitch, SituationDetail, situation_detail};

const HALF_PLATE_FT: f64 = 17.0 / 12.0 / 2.0;
const X_RANGE: f64 = 2.0;
const Z_MAX: f64 = 4.6;
const ZONE_W: f32 = 180.0;
const ZONE_H: f32 = 220.0;
/// A pitch's marker, across.
const PITCH: f32 = 22.0;

fn sx(px: f64) -> f32 {
    (((px + X_RANGE) / (2.0 * X_RANGE)) * ZONE_W as f64) as f32
}

fn sz(pz: f64) -> f32 {
    (ZONE_H as f64 * (1.0 - pz / Z_MAX)) as f32
}

/// A pitch marker's colours (fill, number ink, ring), as the web's `pitchStyle`: in play lit,
/// strikes ink, balls hollow.
pub fn pitch_style(p: &Pitch, k: Sig) -> (Color, Color, Color) {
    if p.is_in_play {
        (signal(), rgb(0x121212), signal())
    } else if p.is_strike {
        (k.fg, k.bg, k.fg)
    } else {
        (k.surface, k.fg, k.muted)
    }
}

/// A pitch's number in its marker colours.
pub fn pitch_marker(p: &Pitch, i: usize, size: f32, k: Sig) -> El {
    let (fill, ink, stroke) = pitch_style(p, k);
    el().size(size, size)
        .radius(size / 2.0)
        .fill(fill)
        .border(1.25, stroke)
        .center()
        .child(text(num(p.number.unwrap_or(i as f64 + 1.0))).font(rune::tok::TextStyle::new(size * 0.42, 700.0)).color(ink))
}

/// Where a pitch's marker is drawn: one far outside (in the dirt, over the batter's head) stays on
/// the picture's edge rather than leaving it.
fn pitch_at(px: f64, pz: f64) -> [f32; 2] {
    let r = PITCH / 2.0;
    [sx(px).clamp(r, ZONE_W - r), sz(pz).clamp(r, ZONE_H - r)]
}

/// Every located pitch on the strike zone, numbered, from the catcher's view.
pub fn strike_zone(pitches: &[Pitch], k: Sig) -> El {
    let located: Vec<(usize, &Pitch)> = pitches.iter().enumerate().filter(|(_, p)| p.px.is_some() && p.pz.is_some()).collect();
    let top = located.iter().find_map(|(_, p)| p.zone_top).unwrap_or(3.4);
    let bottom = located.iter().find_map(|(_, p)| p.zone_bottom).unwrap_or(1.6);
    let (x0, x1, y0, y1) = (sx(-HALF_PLATE_FT), sx(HALF_PLATE_FT), sz(top), sz(bottom));
    let mut shape = Shape::new().view_box(ZONE_W, ZONE_H).rect([x0, y0, x1 - x0, y1 - y0], k.well);
    for i in 1..=2 {
        let gx = x0 + (x1 - x0) * i as f32 / 3.0;
        let gy = y0 + (y1 - y0) * i as f32 / 3.0;
        shape = shape.line([gx, y0], [gx, y1], 1.0, LineCap::Butt, k.border).line([x0, gy], [x1, gy], 1.0, LineCap::Butt, k.border);
    }
    shape = shape.stroke_with(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], true, 1.5, LineCap::Butt, k.muted);
    // Home plate, under the zone.
    let (pl, pr, pm) = (sx(-HALF_PLATE_FT), sx(HALF_PLATE_FT), sx(0.0));
    let py = ZONE_H - 14.0;
    shape = shape.fill(vec![[pl, py], [pr, py], [pr, py + 5.0], [pm, py + 10.0], [pl, py + 5.0]], k.border);
    let mut zone = el().key("strike-zone").size(ZONE_W, ZONE_H).child(canvas(shape).size(ZONE_W, ZONE_H));
    for (i, p) in &located {
        let [cx, cy] = pitch_at(p.px.unwrap_or(0.0), p.pz.unwrap_or(0.0));
        zone = zone.child(pitch_marker(p, *i, PITCH, k).absolute(cx - PITCH / 2.0, cy - PITCH / 2.0));
    }
    zone.role("img").label(format!("Strike zone with {} pitches, catcher's view", located.len()))
}

/// The base diamond: occupied bases filled (orange when `live`), empty ones outlined.
pub fn bases(first: bool, second: bool, third: bool, size: f32, live: bool, k: Sig) -> El {
    let on_color = if live { signal() } else { k.fg };
    let diamond = |shape: Shape, on: bool, cx: f32, cy: f32| {
        let h = 3.6;
        let pts = vec![[cx, cy - h], [cx + h, cy], [cx, cy + h], [cx - h, cy]];
        if on { shape.fill(pts, on_color) } else { shape.stroke_with(pts, true, 1.0, LineCap::Butt, k.muted) }
    };
    let shape = diamond(diamond(diamond(Shape::new().view_box(18.0, 13.0), third, 4.5, 8.5), second, 9.0, 4.2), first, 13.5, 8.5);
    let names: Vec<&str> =
        [(first, "first"), (second, "second"), (third, "third")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).collect();
    let label = if names.is_empty() { "Bases empty".to_string() } else { format!("Runners on {}", names.join(" and ")) };
    canvas(shape).size(size, size * 13.0 / 18.0).role("img").label(label)
}

/// Outs as three lights: ink for each out, unlit for the rest.
pub fn outs(n: f64, k: Sig) -> El {
    let mut r = row().gap(5.0).center_y().role("img").label(format!("{} {}", num(n), if n == 1.0 { "out" } else { "outs" }));
    for i in 0..3 {
        let e = el().size(9.0, 9.0).radius(4.5);
        r = r.child(if (i as f64) < n { e.fill(k.fg) } else { e.border(1.5, k.muted) });
    }
    r
}

/// An NHL event's place on the rink (feet from centre ice); `lit` for a goal in a live Game.
pub fn rink(x: f64, y: f64, lit: bool, k: Sig) -> El {
    const W: f32 = 200.0;
    const H: f32 = 85.0;
    let (fx, fy) = ((x as f32 + 100.0).clamp(2.0, W - 2.0), (42.5 - y as f32).clamp(2.0, H - 2.0));
    let mut s = Shape::new()
        .view_box(W, H)
        .fill_svg("M28 0 H172 A28 28 0 0 1 200 28 V57 A28 28 0 0 1 172 85 H28 A28 28 0 0 1 0 57 V28 A28 28 0 0 1 28 0 Z", k.well);
    s = s.stroke_svg(
        "M28 0.5 H172 A27.5 27.5 0 0 1 199.5 28 V57 A27.5 27.5 0 0 1 172 84.5 H28 A27.5 27.5 0 0 1 0.5 57 V28 A27.5 27.5 0 0 1 28 0.5 Z",
        1.0,
        LineCap::Butt,
        k.muted,
    );
    s = s.line([100.0, 0.0], [100.0, H], 1.2, LineCap::Butt, k.live.alpha(0.5));
    for bx in [75.0, 125.0] {
        s = s.line([bx, 0.0], [bx, H], 1.2, LineCap::Butt, k.fg.alpha(0.35));
    }
    for gx in [11.0f32, 189.0] {
        s = s.line([gx, 5.0], [gx, H - 5.0], 0.6, LineCap::Butt, k.live.alpha(0.45));
        let dir = if gx < 100.0 { 1.0 } else { -1.0 };
        s = s.fill(circle_points(gx + dir * 2.0, 42.5, 4.0, 24), k.border);
        for cy in [20.5f32, 64.5] {
            let cx = gx + dir * 20.0;
            s = s.stroke_with(circle_points(cx, cy, 15.0, 40), true, 0.6, LineCap::Butt, k.muted.alpha(0.5));
        }
    }
    s = s.stroke_with(circle_points(100.0, 42.5, 15.0, 40), true, 0.6, LineCap::Butt, k.muted.alpha(0.5));
    if lit {
        s = s.fill(circle_points(fx, fy, 7.0, 32), signal().alpha(0.22));
    }
    s = s.fill(circle_points(fx, fy, 3.4, 24), if lit { signal() } else { k.fg });
    s = s.stroke_with(circle_points(fx, fy, 3.4, 24), true, 1.0, LineCap::Butt, k.surface);
    canvas(s).key("rink").w_full().aspect_ratio(W / H).role("img").label("Where it happened on the rink")
}

/// A live Game's Situation, drawn: MLB's count, outs and bases; football's down and distance and
/// who has the ball; basketball's five (or more) on the court; hockey's strength.
pub fn situation(d: &GameDetail, k: Sig) -> Option<El> {
    let g = &d.game;
    let live = g.status == "live" || g.status == "delayed";
    if !live {
        return None;
    }
    let seg = g.situation.as_ref().map(|s| s.segment_label.clone()).unwrap_or_default();
    let wrap = |cells: Vec<El>| super::entity::readouts("situation", cells, k);
    let val = |t: String| super::entity::value(t, k);
    Some(match situation_detail(g)? {
        SituationDetail::Mlb(m) => {
            let mut cells = vec![readout("Inning", val(seg), k)];
            if let (Some(b), Some(s)) = (m.balls, m.strikes) {
                cells.push(readout("Count", val(format!("{}-{}", num(b), num(s))), k));
            }
            if let Some(o) = m.outs {
                cells.push(readout("Outs", outs(o, k).h(20.0), k));
            }
            cells.push(readout("Bases", bases(m.on_first, m.on_second, m.on_third, 30.0, true, k), k));
            let mut c = col().w_full().gap(6.0).child(wrap(cells));
            let ab: Vec<String> =
                [m.batter.map(|b| format!("AB {b}")), m.pitcher.map(|p| format!("P {p}"))].into_iter().flatten().collect();
            if !ab.is_empty() {
                c = c.child(text(ab.join(" · ").to_uppercase()).font(LABEL_LIGHT).color(k.muted).px(4.0));
            }
            c
        }
        SituationDetail::Nfl(f) | SituationDetail::Cfb(f) => {
            let mut cells = vec![readout("Clock", val(seg), k)];
            if let Some(p) = f.possession {
                cells.push(readout("Ball", val(format!("● {p}")), k));
            }
            cells.push(readout("Down", val(f.down_distance.unwrap_or_else(|| "–".into())).color(k.live), k));
            wrap(cells)
        }
        SituationDetail::Nba(b) | SituationDetail::Cbb(b) => {
            let names = |side: crate::api::Side| -> Vec<String> {
                let ids = &b.on_court;
                let mut out = vec![];
                for t in d.box_score.iter().flat_map(|bx| &bx.tables).filter(|t| t.side == side) {
                    for r in &t.rows {
                        if r.player.id.as_ref().is_some_and(|id| ids.contains(id)) && !out.contains(&r.player.name) {
                            out.push(r.player.name.clone());
                        }
                    }
                }
                out
            };
            let mut c =
                col().key("situation").w_full().gap(4.0).px(12.0).py(10.0).radius(18.0).fill(k.well).child(
                    row().gap(8.0).child(text("ON COURT").font(LABEL).color(k.muted)).child(text(seg).font(LABEL_LIGHT).color(k.muted)),
                );
            if b.on_court.is_empty() {
                c = c.child(text("Halftime").font(SMALL).color(k.muted));
            }
            for (team, side) in [(&g.away_team, crate::api::Side::Away), (&g.home_team, crate::api::Side::Home)] {
                let n = names(side);
                if !n.is_empty() {
                    c = c.child(
                        row()
                            .gap(8.0)
                            .w_full()
                            .min_w(0.0)
                            .child(text(team.abbreviation.clone()).font(LABEL).color(k.fg).w(36.0))
                            .child(text(n.join(", ")).font(SMALL).color(k.fg).wrap().shrink().min_w(0.0)),
                    );
                }
            }
            c
        }
        SituationDetail::Nhl(h) => {
            let strength = if h.intermission { "Intermission".to_string() } else { h.strength.unwrap_or_else(|| "Even strength".into()) };
            let power = strength.to_lowercase().contains("power play") || strength.to_lowercase().contains("pulled");
            wrap(vec![readout("Period", val(seg), k), readout("Strength", val(strength).color(if power { k.live } else { k.fg }), k)])
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The widest, highest and lowest pitches of a recorded Game (MLB's feed), past the picture's range.
    #[test]
    fn wild_pitches_stay_on_the_picture() {
        for (px, pz) in [(-2.15, 1.0), (2.24, 2.0), (0.4, 5.10), (-0.6, -1.45)] {
            let [x, y] = pitch_at(px, pz);
            let r = PITCH / 2.0;
            assert!(x >= r && x <= ZONE_W - r && y >= r && y <= ZONE_H - r, "({px}, {pz}) is drawn at ({x}, {y})");
        }
        assert_eq!(pitch_at(0.0, 2.5), [sx(0.0), sz(2.5)], "a pitch in the zone is where it crossed");
    }
}
