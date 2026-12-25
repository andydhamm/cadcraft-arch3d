//! Curved walls: the part of a circle or an oval that a wall's centre line follows.
//!
//! A [`WallCurve`] is stored in the wall's chord frame, where the wall's start is `(0, 0)` and its
//! end is `(1, 0)`. Whatever moves, turns or stretches a wall by its two ends therefore carries the
//! curve along, and a straight wall is simply one with no curve.
//!
//! [`WallPath`] is a wall's centre line as every consumer reads it: `u` is the distance along it
//! and `n` the distance to its left. A straight wall's path has two points; a curved one is sampled
//! finely enough to look smooth.

use cadcraft_geom::Vec2;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

use super::Wall;

/// The most one step of a curved wall's path turns, in radians.
const MAX_TURN: f64 = 4.0 * PI / 180.0;
/// Path steps of the tightest curve.
const MAX_STEPS: usize = 180;
/// The most of its circle or oval a wall may follow, in radians (its ends must stay apart).
pub const MAX_SWEEP: f64 = TAU - 0.05;
/// Points of the table that turns angle into length.
const TABLE: usize = 1024;

/// The arc of a circle or an oval a wall follows, in its chord frame.
///
/// The point at angle `t` is `center + axis cos t + perp(axis) ratio sin t`, with `perp` a quarter
/// turn counter-clockwise; the wall runs from `start` through `sweep` radians, counter-clockwise
/// when positive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallCurve {
    pub center: [f64; 2],
    /// Half the oval's first axis, as a vector.
    pub axis: [f64; 2],
    /// The second axis over the first; 1 is a circle.
    pub ratio: f64,
    /// The angle the wall starts at, in radians.
    pub start: f64,
    pub sweep: f64,
}

/// An oval arc in drawing coordinates, and where it starts and ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OvalArc {
    pub center: Vec2,
    pub axis: Vec2,
    pub ratio: f64,
    pub start: f64,
    pub sweep: f64,
}

impl OvalArc {
    /// The point at angle `t`.
    pub fn at(&self, t: f64) -> Vec2 {
        self.center + self.axis * t.cos() + self.axis.perp() * (self.ratio * t.sin())
    }

    /// The direction of travel at angle `t` (not normalised).
    fn tangent(&self, t: f64) -> Vec2 {
        (self.axis.perp() * (self.ratio * t.cos()) - self.axis * t.sin()) * self.sweep.signum()
    }

    /// The circle arc from `a` to `b` through `mid`; `None` when the three are on a line.
    pub fn through(a: Vec2, mid: Vec2, b: Vec2) -> Option<OvalArc> {
        let (p, q) = (mid - a, b - a);
        let d = 2.0 * p.cross(q);
        if !d.is_finite() || d.abs() < 1e-9 * (p.dot(p) + q.dot(q)).max(1e-9) {
            return None;
        }
        let (pp, qq) = (p.dot(p), q.dot(q));
        let center = a + Vec2::new(q.y * pp - p.y * qq, p.x * qq - q.x * pp) / d;
        let axis = a - center;
        let angle = |v: Vec2| axis.cross(v).atan2(axis.dot(v)).rem_euclid(TAU);
        let (to_mid, to_end) = (angle(mid - center), angle(b - center));
        let sweep = if to_mid <= to_end { to_end } else { to_end - TAU };
        Some(OvalArc { center, axis, ratio: 1.0, start: 0.0, sweep })
    }

    /// The arc of the oval centred at `center` with one axis ending at `tip` and the other as far
    /// out as `side` is, starting at `tip` and turning `sweep` radians towards `side`.
    pub fn from_axes(tip: Vec2, center: Vec2, side: Vec2, sweep: f64) -> Option<OvalArc> {
        let axis = tip - center;
        let len2 = axis.dot(axis);
        let across = axis.cross(side - center);
        if !len2.is_finite() || len2 < 1e-12 || !across.is_finite() || !sweep.is_finite() {
            return None;
        }
        let ratio = (across / len2).abs();
        (ratio > 1e-6).then_some(OvalArc { center, axis, ratio, start: 0.0, sweep: sweep * across.signum() })
    }

    /// How far round from the start the direction of `p` from the centre lies, in `[0, 2π)`,
    /// measured the way the arc turns.
    pub fn sweep_towards(&self, p: Vec2) -> f64 {
        let v = p - self.center;
        let t = (self.axis.cross(v) / self.ratio).atan2(self.axis.dot(v)) - self.start;
        (t * if self.sweep < 0.0 { -1.0 } else { 1.0 }).rem_euclid(TAU)
    }

    /// The smallest radius of curvature of the whole oval.
    pub fn tightest_radius(&self) -> f64 {
        let (a, b) = (self.axis.len(), self.axis.len() * self.ratio);
        let (long, short) = (a.max(b), a.min(b));
        short * short / long
    }

    /// The smallest radius of curvature between the arc's own ends.
    pub fn min_radius(&self) -> f64 {
        let (a, b) = (self.axis.len(), self.axis.len() * self.ratio);
        (0..=256)
            .map(|i| {
                let (sin, cos) = (self.start + self.sweep * f64::from(i) / 256.0).sin_cos();
                (a * a * sin * sin + b * b * cos * cos).powf(1.5) / (a * b)
            })
            .fold(f64::INFINITY, f64::min)
    }

    pub fn ends(&self) -> (Vec2, Vec2) {
        (self.at(self.start), self.at(self.start + self.sweep))
    }

    /// This arc in the chord frame of its own ends; `None` when the ends meet or a value is unusable.
    pub fn to_curve(&self) -> Option<WallCurve> {
        let (a, b) = self.ends();
        let d = b - a;
        let l2 = d.dot(d);
        if !l2.is_finite() || l2 < 1e-12 {
            return None;
        }
        let local = |v: Vec2| [v.dot(d) / l2, d.cross(v) / l2];
        let c = WallCurve { center: local(self.center - a), axis: local(self.axis), ratio: self.ratio, start: self.start, sweep: self.sweep };
        c.is_valid().then_some(c)
    }
}

impl WallCurve {
    pub fn is_valid(&self) -> bool {
        let [cx, cy] = self.center;
        let [ax, ay] = self.axis;
        [cx, cy, ax, ay, self.ratio, self.start, self.sweep].iter().all(|v| v.is_finite())
            && ax.hypot(ay) > 1e-9
            && self.ratio > 1e-6
            && self.ratio < 1e6
            && self.sweep.abs() > 1e-6
            && self.sweep.abs() <= MAX_SWEEP
    }

    /// The arc in drawing coordinates for a wall from `a` to `b`.
    pub fn placed(&self, a: Vec2, b: Vec2) -> OvalArc {
        let d = b - a;
        let v = |p: [f64; 2]| d * p[0] + d.perp() * p[1];
        OvalArc { center: a + v(self.center), axis: v(self.axis), ratio: self.ratio, start: self.start, sweep: self.sweep }
    }

    /// The same arc for the wall drawn the other way round.
    pub fn reversed(&self) -> WallCurve {
        let [cx, cy] = self.center;
        let [ax, ay] = self.axis;
        WallCurve { center: [1.0 - cx, -cy], axis: [-ax, -ay], ratio: self.ratio, start: self.start + self.sweep, sweep: -self.sweep }
    }

    /// The arc mirrored in the wall's chord (what a mirrored wall with the same ends order has).
    pub fn mirrored(&self) -> WallCurve {
        let [cx, cy] = self.center;
        let [ax, ay] = self.axis;
        WallCurve { center: [cx, -cy], axis: [ax, -ay], ratio: self.ratio, start: -self.start, sweep: -self.sweep }
    }
}

/// A wall's centre line, sampled. `points[i]` lies `i * step` along it.
#[derive(Clone, Debug, PartialEq)]
pub struct WallPath {
    points: Vec<Vec2>,
    /// The unit direction of travel at each point.
    dirs: Vec<Vec2>,
    step: f64,
}

impl WallPath {
    /// The path of `w`; `None` for a wall with no usable length.
    pub fn of(w: &Wall) -> Option<WallPath> {
        let len = w.start.dist(w.end);
        if !w.start.is_finite() || !w.end.is_finite() || !len.is_finite() || len < 1e-12 {
            return None;
        }
        match w.curve.filter(WallCurve::is_valid) {
            Some(c) => Self::sampled(&c.placed(w.start, w.end), w.start, w.end),
            None => {
                let d = (w.end - w.start) / len;
                Some(WallPath { points: vec![w.start, w.end], dirs: vec![d, d], step: len })
            }
        }
    }

    fn sampled(arc: &OvalArc, a: Vec2, b: Vec2) -> Option<WallPath> {
        // Length against angle, then points at equal lengths.
        let t_at = |i: usize| arc.start + arc.sweep * i as f64 / TABLE as f64;
        let mut lengths = Vec::with_capacity(TABLE + 1);
        let (mut total, mut last) = (0.0, arc.at(arc.start));
        lengths.push(0.0);
        for i in 1..=TABLE {
            let p = arc.at(t_at(i));
            total += p.dist(last);
            last = p;
            lengths.push(total);
        }
        if !total.is_finite() || total < 1e-9 {
            return None;
        }
        let steps = ((total / arc.tightest_radius() / MAX_TURN).ceil().clamp(2.0, MAX_STEPS as f64)) as usize;
        let (mut points, mut dirs) = (Vec::with_capacity(steps + 1), Vec::with_capacity(steps + 1));
        for k in 0..=steps {
            let want = total * k as f64 / steps as f64;
            let i = lengths.partition_point(|l| *l < want).clamp(1, TABLE);
            let (lo, hi) = (lengths.get(i - 1).copied().unwrap_or(0.0), lengths.get(i).copied().unwrap_or(total));
            let f = if hi - lo > 1e-15 { ((want - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
            let t = arc.start + arc.sweep * ((i - 1) as f64 + f) / TABLE as f64;
            points.push(if k == 0 {
                a
            } else if k == steps {
                b
            } else {
                arc.at(t)
            });
            dirs.push(arc.tangent(t).normalized());
        }
        let ok = points.iter().chain(&dirs).all(|p| p.is_finite());
        ok.then_some(WallPath { points, dirs, step: total / steps as f64 })
    }

    pub fn is_curved(&self) -> bool {
        self.points.len() > 2
    }

    /// The sampled points, first to last.
    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    /// The length between neighbouring points, measured along the path.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// Length along the centre line.
    pub fn length(&self) -> f64 {
        self.step * (self.points.len().saturating_sub(1)) as f64
    }

    /// The centre-line point `u` along and the unit direction there. Beyond an end the path runs on
    /// straight.
    pub fn at(&self, u: f64) -> (Vec2, Vec2) {
        let last = self.points.len().saturating_sub(1);
        let get = |i: usize| {
            let p = self.points.get(i).copied().unwrap_or(Vec2::ZERO);
            (p, self.dirs.get(i).copied().unwrap_or(Vec2::new(1.0, 0.0)))
        };
        let len = self.length();
        if u <= 0.0 || !u.is_finite() {
            let (p, d) = get(0);
            return (p + d * if u.is_finite() { u } else { 0.0 }, d);
        }
        if u >= len {
            let (p, d) = get(last);
            return (p + d * (u - len), d);
        }
        let i = ((u / self.step) as usize).min(last.saturating_sub(1));
        let f = u / self.step - i as f64;
        let ((p, d), (q, e)) = (get(i), get(i + 1));
        (p + (q - p) * f, (d * (1.0 - f) + e * f).normalized())
    }

    /// The point `u` along the wall and `n` to its left.
    pub fn point(&self, u: f64, n: f64) -> Vec2 {
        let (p, d) = self.at(u);
        p + d.perp() * n
    }

    /// Where `p` lies: `(u, n)` for the nearest point of the centre line, `u` within the wall.
    pub fn project(&self, p: Vec2) -> (f64, f64) {
        let mut best = (f64::INFINITY, 0.0, 0.0);
        for (i, w) in self.points.windows(2).enumerate() {
            let [a, b] = w else { continue };
            let d = *b - *a;
            let l2 = d.dot(d);
            if l2 < 1e-24 {
                continue;
            }
            let f = ((p - *a).dot(d) / l2).clamp(0.0, 1.0);
            let q = *a + d * f;
            let dist = q.dist(p);
            if dist < best.0 {
                let side = d.cross(p - *a);
                best = (dist, (i as f64 + f) * self.step, if side < 0.0 { -dist } else { dist });
            }
        }
        (best.1, best.2)
    }

    /// The points of the line `n` to the left of the centre line from `u0` to `u1`, following the
    /// curve between them.
    pub fn line(&self, u0: f64, u1: f64, n: f64) -> Vec<Vec2> {
        let mut out = vec![self.point(u0, n)];
        if self.is_curved() {
            let (lo, hi) = (u0.min(u1), u0.max(u1));
            let inner: Vec<Vec2> = (1..self.points.len() - 1)
                .map(|i| i as f64 * self.step)
                .filter(|u| *u > lo + 1e-9 && *u < hi - 1e-9)
                .map(|u| self.point(u, n))
                .collect();
            if u0 <= u1 {
                out.extend(inner);
            } else {
                out.extend(inner.into_iter().rev());
            }
        }
        out.push(self.point(u1, n));
        out
    }

    /// The closed ring (no repeated first point) of the band from `u0` to `u1` between `n0` and
    /// `n1` left of the centre line.
    pub fn band(&self, u0: f64, u1: f64, n0: f64, n1: f64) -> Vec<Vec2> {
        let mut ring = self.line(u0, u1, n0);
        ring.extend(self.line(u1, u0, n1));
        ring
    }
}

impl Wall {
    /// The wall's centre line (see [`WallPath`]).
    pub fn path(&self) -> Option<WallPath> {
        WallPath::of(self)
    }

    /// The wall as something at `u` along it sees it: itself when straight, otherwise a straight
    /// wall of the same length along the curve's direction at `u`, on which `u` is the same place.
    pub fn straight_at(&self, u: f64) -> std::borrow::Cow<'_, Wall> {
        let Some(path) = self.path().filter(WallPath::is_curved) else { return std::borrow::Cow::Borrowed(self) };
        let (p, d) = path.at(if u.is_finite() { u } else { 0.0 });
        let start = p - d * if u.is_finite() { u } else { 0.0 };
        std::borrow::Cow::Owned(Wall { start, end: start + d * path.length(), curve: None, ..self.clone() })
    }

    /// Whether the wall follows a circle or an oval.
    pub fn is_curved(&self) -> bool {
        self.curve.is_some_and(|c| c.is_valid())
    }

    /// Length along the centre line; 0 for a degenerate wall.
    pub fn length(&self) -> f64 {
        if self.is_curved() { self.path().map_or(0.0, |p| p.length()) } else { self.start.dist(self.end) }
    }

    /// Give the wall the arc `arc`, ends included.
    pub fn set_arc(&mut self, arc: &OvalArc) -> bool {
        let Some(curve) = arc.to_curve() else { return false };
        (self.start, self.end) = arc.ends();
        self.curve = Some(curve);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        a.dist(b) < 1e-6
    }

    fn wall(arc: &OvalArc) -> Wall {
        let mut w = Wall { thickness: 0.2, ..Wall::default() };
        assert!(w.set_arc(arc));
        w
    }

    #[test]
    fn a_quarter_circle_through_three_points() {
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let arc = OvalArc::through(Vec2::new(2.0, 0.0), Vec2::new(2.0 * h, 2.0 * h), Vec2::new(0.0, 2.0)).unwrap();
        assert!(close(arc.center, Vec2::ZERO) && (arc.sweep - PI / 2.0).abs() < 1e-9);
        let p = wall(&arc).path().unwrap();
        assert!((p.length() - PI).abs() < 1e-3, "{}", p.length());
        let (m, d) = p.at(p.length() / 2.0);
        assert!(m.dist(Vec2::new(2.0 * h, 2.0 * h)) < 2e-3 && d.dist(Vec2::new(-h, h)) < 1e-2);
        // Left of a counter-clockwise arc is its inside.
        assert!((p.point(0.0, 0.5).x - 1.5).abs() < 1e-9);
    }

    #[test]
    fn the_far_way_round_and_clockwise_arcs() {
        let (a, b) = (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0));
        let long = OvalArc::through(a, Vec2::new(-1.0, 0.0), b).unwrap();
        assert!((long.sweep + 1.5 * PI).abs() < 1e-9, "{}", long.sweep);
        assert!((wall(&long).path().unwrap().length() - 1.5 * PI).abs() < 3e-3);
        assert!(OvalArc::through(a, Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0)).is_none());
    }

    #[test]
    fn the_top_left_quarter_of_an_oval() {
        // 6 m wide, 4 m tall: from the left end up to the top.
        let arc = OvalArc::from_axes(Vec2::new(-3.0, 0.0), Vec2::ZERO, Vec2::new(0.4, 2.0), PI / 2.0).unwrap();
        let w = wall(&arc);
        assert!(close(w.start, Vec2::new(-3.0, 0.0)) && close(w.end, Vec2::new(0.0, 2.0)), "{:?}", w.end);
        let p = w.path().unwrap();
        for q in p.points() {
            assert!(((q.x / 3.0).powi(2) + (q.y / 2.0).powi(2) - 1.0).abs() < 1e-3 && q.x <= 1e-9 && q.y >= -1e-9);
        }
    }

    #[test]
    fn three_quarters_of_the_top_half_of_an_oval() {
        let arc = OvalArc::from_axes(Vec2::new(-3.0, 0.0), Vec2::ZERO, Vec2::new(0.0, 2.0), 0.75 * PI).unwrap();
        let w = wall(&arc);
        assert!(close(w.end, arc.at(-0.75 * PI)) && w.end.x > 0.0 && w.end.y > 0.0);
        let p = w.path().unwrap();
        assert!(p.points().iter().any(|q| q.y > 1.999), "it passes over the top");
        assert!((arc.sweep_towards(w.end) - 0.75 * PI).abs() < 1e-9);
    }

    #[test]
    fn the_curve_follows_its_ends() {
        let arc = OvalArc::from_axes(Vec2::new(-3.0, 0.0), Vec2::ZERO, Vec2::new(0.0, 2.0), 0.75 * PI).unwrap();
        let w = wall(&arc);
        let before = w.path().unwrap();
        // Turn the wall a quarter turn, double it and shift it: only the ends change.
        let f = |p: Vec2| p.perp() * 2.0 + Vec2::new(7.0, -4.0);
        let moved = Wall { start: f(w.start), end: f(w.end), ..w.clone() };
        let after = moved.path().unwrap();
        assert!((after.length() - 2.0 * before.length()).abs() < 1e-6);
        for (a, b) in before.points().iter().zip(after.points()) {
            assert!(close(f(*a), *b));
        }
    }

    #[test]
    fn reversed_and_mirrored_arcs_keep_the_shape() {
        let arc = OvalArc::from_axes(Vec2::new(1.0, 5.0), Vec2::new(4.0, 4.0), Vec2::new(4.5, 6.0), 2.0).unwrap();
        let w = wall(&arc);
        let p = w.path().unwrap();
        let back = Wall { start: w.end, end: w.start, curve: w.curve.map(|c| c.reversed()), ..w.clone() };
        let q = back.path().unwrap();
        for (a, b) in p.points().iter().zip(q.points().iter().rev()) {
            assert!(a.dist(*b) < 1e-6, "{a:?} {b:?}");
        }
        let flip = Wall { curve: w.curve.map(|c| c.mirrored()), ..w.clone() };
        let m = (w.end - w.start).normalized();
        for (a, b) in p.points().iter().zip(flip.path().unwrap().points()) {
            let v = *a - w.start;
            assert!((w.start + m * v.dot(m) - m.perp() * v.dot(m.perp())).dist(*b) < 1e-6);
        }
    }

    #[test]
    fn projecting_undoes_placing() {
        let arc = OvalArc::from_axes(Vec2::new(-3.0, 0.0), Vec2::ZERO, Vec2::new(0.0, 2.0), 2.5).unwrap();
        let p = wall(&arc).path().unwrap();
        for (u, n) in [(0.7, 0.1), (2.0, -0.1), (4.4, 0.0)] {
            let (u2, n2) = p.project(p.point(u, n));
            assert!((u - u2).abs() < 5e-3 && (n - n2).abs() < 3e-3, "{u} {n}: {u2} {n2}");
        }
    }

    #[test]
    fn a_straight_wall_has_a_two_point_path() {
        let w = Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2);
        let p = w.path().unwrap();
        assert!(!p.is_curved() && p.points().len() == 2);
        assert_eq!(p.band(1.0, 2.0, -0.1, 0.1), vec![Vec2::new(1.0, -0.1), Vec2::new(2.0, -0.1), Vec2::new(2.0, 0.1), Vec2::new(1.0, 0.1)]);
        assert_eq!(p.point(5.0, 0.0), Vec2::new(5.0, 0.0));
    }

    #[test]
    fn unusable_curves_are_ignored() {
        let mut w = Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2);
        w.curve = Some(WallCurve { center: [f64::NAN, 0.0], axis: [1.0, 0.0], ratio: 1.0, start: 0.0, sweep: 1.0 });
        assert!(!w.is_curved() && w.path().is_some_and(|p| !p.is_curved()));
        assert!(OvalArc { center: Vec2::ZERO, axis: Vec2::new(1.0, 0.0), ratio: 1.0, start: 0.0, sweep: TAU }.to_curve().is_none());
    }

    #[test]
    fn a_curved_wall_round_trips_through_json() {
        let w = wall(&OvalArc::through(Vec2::new(2.0, 0.0), Vec2::new(1.5, 1.4), Vec2::new(0.0, 2.0)).unwrap());
        let text = serde_json::to_string(&w).unwrap();
        assert_eq!(serde_json::from_str::<Wall>(&text).unwrap(), w);
        let straight = serde_json::to_string(&Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2)).unwrap();
        assert!(!straight.contains("curve"));
    }
}
