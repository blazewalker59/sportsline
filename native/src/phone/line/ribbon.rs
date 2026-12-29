//! The line's drawing: a body in the leader's colour between the line and level, strands hung through it that pinch to
//! nothing at each change of lead, and the line along its edge, heavier on a run. Every part has an edge: nothing glows
//! or fades. Colours are solid, mixed on the ground they stand on, so overlaps never muddy.

use rune::shape::LineCap;
use rune::{Color, Shape};

use super::colour::{Kit, on};
use super::series::Series;
use crate::ui::charts::{circle_points, dashed};
use crate::ui::theme::rgb;

/// What of the Game shows: from when to when, how far a lead reaches, and where level is (0 the top).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dom {
    pub a: f32,
    pub b: f32,
    pub m: f32,
    pub mid: f32,
}

#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub series: &'a Series,
    /// Away, home.
    pub kits: [Kit; 2],
    pub rect: [f32; 4],
    pub dom: Dom,
    /// Drawn up to here.
    pub t: f32,
    pub strands: usize,
    /// The line's least width, what a run adds, and a strand's.
    pub line: f32,
    pub run: f32,
    pub strand: f32,
    /// How many points a climb to a score takes, at most, and how many a crowded stretch is averaged over: basketball's
    /// scores are closer together than a tile's points.
    pub climb: f32,
    pub soft: f32,
    /// Seconds since a score sent a wave back along the strands.
    pub wave: Option<f32>,
    /// Seconds since the lead changed, and whether to the home Team.
    pub flash: Option<(f32, bool)>,
    pub knots: bool,
    /// How much of it shows over the ground: all of it, or a trace.
    pub shown: f32,
    pub ground: Color,
    pub dark: bool,
}

pub fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}
pub fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn rule(dark: bool) -> Color {
    rgb(if dark { 0x3b3b41 } else { 0xb4b3ab })
}

/// One sample: where, the lead there, and how fast it's moving.
#[derive(Clone, Copy)]
struct At {
    x: f32,
    l: f32,
    w: f32,
}

/// The line on `shape`; with where it ends.
pub fn draw(mut shape: Shape, o: &Look) -> (Shape, [f32; 2]) {
    let [x0, y0, w, h] = o.rect;
    let Dom { a, b, m, mid } = o.dom;
    let span = (b - a).max(0.01);
    let x_of = |t: f32| x0 + (t - a) / span * w;
    let level = y0 + h * mid;
    let scale = h * 0.5 / m.max(0.1);
    let t1 = o.t.min(b);
    let end = o.series.axis.end();
    let ink = |c: Color| on(o.ground, c, o.shown);
    let hair = ink(rule(o.dark));
    // Level: a line as far as the Game has gone, dots where it's still to come or was never known.
    let from = o.series.from();
    let dots = |mut s: Shape, p: f32, q: f32| {
        let (mut x, to) = (p.max(x0) + 2.0, q.min(x0 + w));
        while x < to {
            s = s.rect([x, level - 0.5, (to - x).min(2.0), 1.0], hair);
            x += 6.0;
        }
        s
    };
    shape = dots(shape, x_of(0.0), x_of(from));
    shape = dots(shape, x_of(t1), x_of(end));
    if t1 > from {
        let (p, q) = (x_of(from).max(x0), x_of(t1));
        shape = shape.rect([p, level - 0.5, (q - p).max(0.0), 1.0], hair);
    }
    // Drawn half a step past each end that's cut, so it runs off the edge.
    let ta = from.max(a - span * 0.01);
    let per = span / w;
    // A climb takes a few points of the screen, or a moment of the Game when zoomed in.
    let win = per * o.climb;
    let soft = per * o.soft;
    let mut at: Vec<At> = vec![];
    if t1 > ta {
        let n = ((x_of(t1) - x_of(ta)) / 1.5).ceil().clamp(2.0, 520.0) as usize;
        let lead = |t: f32| {
            // None of it at the live end, where it's the score, or at the start.
            let r = soft.min((t1 - t).max(0.0)).min((t - from).max(0.0));
            if r < per * 0.5 {
                return o.series.lead(t, win);
            }
            let (mut sum, mut of) = (0.0, 0.0);
            for i in -4i32..=4 {
                let k = i as f32 / 5.0;
                let w = 1.0 - k.abs();
                sum += o.series.lead(t + k * r, win) * w;
                of += w;
            }
            sum / of
        };
        // How steep it is decides how heavy: a run, not one basket.
        let near = end * 0.018;
        let base = m.max(1.0) / 9.0;
        for i in 0..=n {
            let t = ta + (t1 - ta) * i as f32 / n as f32;
            let slope = (lead((t + near).min(o.series.now)) - lead((t - near).max(from))).abs() / (2.0 * near) * (end / 48.0) / base;
            let now = At { x: x_of(t), l: lead(t), w: o.line + ((slope - 1.1) / 2.4).clamp(0.0, 1.0) * o.run };
            if let Some(p) = at.last().copied()
                && p.l * now.l < 0.0
            {
                let k = p.l / (p.l - now.l);
                at.push(At { x: p.x + (now.x - p.x) * k, l: 0.0, w: p.w + (now.w - p.w) * k });
            }
            at.push(now);
        }
    }
    // Where nothing's known in between: the body stops, and dashes join what is.
    let gaps: Vec<(f32, f32)> = o.series.gaps().into_iter().map(|(p, q)| (x_of(p), x_of(q))).collect();
    let known = |x: f32| !gaps.iter().any(|g| x > g.0 && x < g.1);
    let tip = at.last().copied().unwrap_or(At { x: x_of(t1.max(a)), l: o.series.lead(t1, win), w: o.line });
    let far = tip.x;
    let y_at = |s: &At, k: f32| {
        let mut v = s.l * scale * k;
        if let Some(age) = o.wave.filter(|age| *age < 1.5 && k < 1.0) {
            let d = far - s.x;
            v *= 1.0
                - 0.42
                    * (-age * 2.6).exp()
                    * (d * 0.045 - age * 13.0 + k * 5.0 + 1.6).sin().max(0.0)
                    * smooth((age * 420.0 - d) / 60.0 + 1.0)
                    * (-d / 190.0).exp();
        }
        level - v
    };
    // Stretches with one leader, each drawn whole in its colour.
    let mut runs: Vec<Vec<At>> = vec![];
    let mut cur: Vec<At> = vec![];
    for s in &at {
        if !known(s.x) {
            if cur.len() > 1 {
                runs.push(std::mem::take(&mut cur));
            }
            cur.clear();
            continue;
        }
        let side = cur.iter().rev().find(|p| p.l != 0.0).map(|p| p.l > 0.0);
        if s.l != 0.0 && side.is_some_and(|up| up != (s.l > 0.0)) {
            let last = *cur.last().expect("it has a side");
            runs.push(std::mem::take(&mut cur));
            cur.push(last);
        }
        cur.push(*s);
    }
    if cur.len() > 1 {
        runs.push(cur);
    }
    const BANDS: [(f32, f32, f32); 3] = [(0.0, 0.34, 0.5), (0.34, 0.66, 0.71), (0.66, 1.0, 0.835)];
    for r in &runs {
        let up = r.iter().map(|s| s.l).sum::<f32>() >= 0.0;
        let kit = o.kits[usize::from(!up)];
        let flat = r.iter().all(|s| s.l == 0.0);
        if !flat && !kit.hollow {
            for (k0, k1, amount) in BANDS {
                let c = ink(on(o.ground, kit.base, amount));
                let mut tris = Vec::with_capacity(r.len() * 6);
                for p in r.windows(2) {
                    let (a0, a1, b0, b1) =
                        ([p[0].x, y_at(&p[0], k0)], [p[0].x, y_at(&p[0], k1)], [p[1].x, y_at(&p[1], k0)], [p[1].x, y_at(&p[1], k1)]);
                    tris.extend([a0, a1, b1, a0, b1, b0]);
                }
                shape = shape.triangles(tris, vec![c]);
            }
        }
        if !flat {
            for i in 1..o.strands {
                let f = i as f32 / o.strands as f32;
                let k = f.powf(0.85);
                let body = if kit.hollow {
                    o.ground
                } else {
                    on(o.ground, kit.base, BANDS[if k < 0.34 { 0 } else { usize::from(k >= 0.66) + 1 }].2)
                };
                let (amount, tint) =
                    if o.dark { (if kit.hollow { 0.16 + f * 0.25 } else { 0.14 + f * 0.5 }, kit.hi) } else { (0.12 + f * 0.4, kit.hi) };
                let c = ink(on(body, tint, amount));
                let pts: Vec<[f32; 2]> = r.iter().map(|s| [s.x, y_at(s, k)]).collect();
                shape = if kit.hollow { dashed(shape, &pts, 3.0, 4.0, o.strand, c) } else { shape.stroke(pts, o.strand, c) };
            }
        }
        // The line itself, as wide as it's steep. Level, it's nobody's.
        let c = ink(if flat { on(o.ground, if o.dark { Color::WHITE } else { Color::BLACK }, 0.55) } else { kit.hi });
        let edge = |i: usize| {
            let (p, q) = (&r[i.saturating_sub(1)], &r[(i + 1).min(r.len() - 1)]);
            let (nx, ny) = (-(y_at(q, 1.0) - y_at(p, 1.0)), q.x - p.x);
            let half = r[i].w / 2.0 / nx.hypot(ny).max(1e-4);
            let y = y_at(&r[i], 1.0);
            ([r[i].x + nx * half, y + ny * half], [r[i].x - nx * half, y - ny * half])
        };
        let mut tris = Vec::with_capacity(r.len() * 6);
        let mut was = edge(0);
        for i in 1..r.len() {
            let now = edge(i);
            tris.extend([was.0, was.1, now.1, was.0, now.1, now.0]);
            was = now;
        }
        shape = shape.triangles(tris, vec![c]);
        // Its ends are round.
        for s in [&r[0], &r[r.len() - 1]] {
            shape = shape.fill(circle_points(s.x, y_at(s, 1.0), s.w / 2.0, 12), c);
        }
    }
    for (p, q) in o.series.gaps() {
        if q > a && p < t1 {
            let y = |t: f32| {
                let (away, home) = o.series.score(t);
                level - (away - home) as f32 * scale
            };
            shape = dashed(shape, &[[x_of(p), y(p)], [x_of(q), y(q)]], 3.0, 5.0, 1.5, hair);
        }
    }
    if let Some((age, home)) = o.flash.filter(|f| f.0 < 0.95) {
        // Along level, both ways from where the lead changed.
        let x = at.iter().rev().find(|s| s.l * tip.l <= 0.0).map_or(far, |s| s.x);
        let r = ease_out(age / 0.6) * w;
        let fade = 1.0 - smooth((age - 0.5) / 0.45);
        let (p, q) = ((x - r).max(x0), (x + r).min(x0 + w));
        shape = shape.rect([p, level - 1.5, q - p, 3.0], o.kits[usize::from(home)].hi.alpha(fade));
    }
    if o.knots {
        let (hole, dot) = if o.dark { (rgb(0x070708), Color::WHITE) } else { (o.ground, rgb(0x121212)) };
        let mut was = f32::MIN;
        for r in runs.windows(2).filter(|r| r[0].last().map(|s| s.x) == r[1].first().map(|s| s.x)) {
            let x = r[1][0].x;
            // Traded back and forth too fast to mark each: a string of them says no more.
            if x - was < 9.0 {
                continue;
            }
            was = x;
            shape = shape.fill(circle_points(x, level, 4.0, 18), hole).fill(circle_points(x, level, 2.2, 14), ink(dot));
        }
    }
    (shape, [far, y_at(&tip, 1.0)])
}

/// The lead as it stands and nothing of how it came: a line as far as the Game has gone, and a stem as tall as the lead.
pub fn stem(mut shape: Shape, o: &Look) -> (Shape, [f32; 2]) {
    let [x0, y0, w, h] = o.rect;
    let level = y0 + h * o.dom.mid;
    let x = x0 + (o.t - o.dom.a) / (o.dom.b - o.dom.a).max(0.01) * w;
    let lead = o.series.lead(o.series.now, 1e-3);
    let y = level - lead * h * 0.5 / o.dom.m.max(0.1);
    let hair = rule(o.dark);
    shape = shape.rect([x0, level - 0.5, (x - x0).max(0.0), 1.0], hair);
    let mut dots = x + 6.0;
    while dots < x0 + w {
        shape = shape.rect([dots, level - 0.5, 2.0, 1.0], hair);
        dots += 6.0;
    }
    if lead != 0.0 {
        let kit = o.kits[usize::from(lead < 0.0)];
        shape = shape.rect([x - 2.0, level.min(y), 4.0, (level - y).abs()], kit.hi);
    }
    (shape, [x, y])
}

/// Where the Game stands: orange while it's on, and nothing else is. `beat` is how far its ring has gone, 0 to 1.
pub fn dot(mut shape: Shape, at: [f32; 2], r: f32, colour: Color, hole: Color, beat: Option<f32>) -> Shape {
    let [x, y] = at;
    shape = shape.fill(circle_points(x, y, r + 3.0, 24), hole).fill(circle_points(x, y, r, 24), colour);
    if let Some(k) = beat {
        let ring = colour.alpha(1.0 - smooth(k));
        shape = shape.stroke_with(circle_points(x, y, r + 4.0 + ease_out(k) * 13.0, 36), true, 2.0, LineCap::Round, ring);
    }
    shape
}

/// A length of a path, rounded at its corners: what a stroke travels.
pub struct Track {
    pts: Vec<[f32; 2]>,
    along: Vec<f32>,
}

impl Track {
    pub fn new(corners: &[[f32; 2]], radius: f32) -> Track {
        let d = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let to = |p: [f32; 2], q: [f32; 2], k: f32| [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k];
        let mut pts = vec![];
        for (i, p) in corners.iter().enumerate() {
            let (Some(a), Some(b)) = (i.checked_sub(1).map(|j| corners[j]), corners.get(i + 1).copied()) else {
                pts.push(*p);
                continue;
            };
            let (la, lb) = (d(*p, a).max(1e-3), d(*p, b).max(1e-3));
            let q = radius.min(la / 2.0).min(lb / 2.0);
            let (s, e) = (to(*p, a, q / la), to(*p, b, q / lb));
            for k in 0..=6 {
                let t = k as f32 / 6.0;
                pts.push(to(to(s, *p, t), to(*p, e, t), t));
            }
        }
        let mut along = vec![0.0];
        for w in pts.windows(2) {
            along.push(along[along.len() - 1] + d(w[0], w[1]));
        }
        Track { pts, along }
    }

    pub fn length(&self) -> f32 {
        *self.along.last().unwrap_or(&0.0)
    }

    pub fn slice(&self, from: f32, to: f32) -> Vec<[f32; 2]> {
        let (from, to) = (from.max(0.0), to.min(self.length()));
        if to - from < 0.5 || self.pts.len() < 2 {
            return vec![];
        }
        let at = |s: f32| {
            let i = self.along.partition_point(|a| *a < s).clamp(1, self.pts.len() - 1);
            let k = (s - self.along[i - 1]) / (self.along[i] - self.along[i - 1]).max(1e-3);
            let (p, q) = (self.pts[i - 1], self.pts[i]);
            [p[0] + (q[0] - p[0]) * k.clamp(0.0, 1.0), p[1] + (q[1] - p[1]) * k.clamp(0.0, 1.0)]
        };
        let mut out = vec![at(from)];
        out.extend(self.pts.iter().zip(&self.along).filter(|(_, a)| **a > from && **a < to).map(|(p, _)| *p));
        out.push(at(to));
        out
    }
}

/// How a stroke goes: how long it takes, how long it is on the way and once there, and how wide.
#[derive(Clone, Copy)]
pub struct Going {
    pub time: f32,
    pub tail: f32,
    pub hold: f32,
    pub width: f32,
}

/// One stroke on its way: a run of colour along `track`, ending under what it changed (`hold` long) or running out.
pub fn stroke(mut shape: Shape, track: &Track, kit: Kit, age: f32, go: Going, dark: bool) -> Shape {
    let Going { time, tail, hold, width } = go;
    let u = age / time;
    let len = track.length();
    let head = ease(u) * len;
    let back = if hold > 0.0 {
        if u > 1.0 { len - hold * (1.0 - smooth((u - 1.0) / 0.5)) } else { head - head.min(tail + (hold - tail) * smooth(u)) }
    } else {
        head - tail * (std::f32::consts::PI * u.clamp(0.0, 1.0)).sin()
    };
    let back = back.max(0.0);
    let mut lay = |from: f32, c: Color| {
        let pts = track.slice(from, head);
        if pts.len() > 1 {
            shape = std::mem::take(&mut shape).stroke(pts, width, c);
        }
    };
    lay(back, kit.base);
    lay(back + (head - back) * 0.45, kit.hi);
    if u < 1.0 {
        lay((head - 12.0).max(0.0), if dark { Color::WHITE } else { rgb(0x121212) });
    }
    shape
}

/// How long a stroke is there for.
pub fn stroke_time(time: f32, hold: f32) -> f32 {
    if hold > 0.0 { time * 1.5 } else { time }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_as_long_as_its_corners_allow() {
        let t = Track::new(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]], 0.0);
        assert!((t.length() - 150.0).abs() < 0.5);
        let t = Track::new(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]], 16.0);
        assert!(t.length() < 150.0 && t.length() > 135.0);
        assert_eq!(t.slice(0.0, 10.0).last(), Some(&[10.0, 0.0]));
        assert!(t.slice(20.0, 20.1).is_empty());
    }
}
