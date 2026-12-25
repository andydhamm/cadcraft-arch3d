//! Where a stair flight cuts the underside of a wall above it.
//!
//! A wall that runs under a flight stops at the flight's underside (`Stair.underside` below the
//! line through the tread nosings, measured vertically), built like a gable clip: a polyline over
//! the wall's length that the 3D builder takes the minimum with the wall's top.

use crate::stair_geom::{self, NOSING};
use crate::{ArchId, ArchModel, Wall};
use cadcraft_geom::Vec2;

/// Smallest height of wall left standing over a flight cut.
pub const MIN_CUT_HEIGHT: f64 = 0.05;

/// Most cuts one wall carries.
pub const MAX_CUTS_PER_WALL: usize = 64;

/// A polyline `(w, z)` along a wall: `w` is the distance along the wall's centre line from
/// `wall.start`, increasing; `z` is absolute. The wall stops at it over `[first w, last w]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlightCut {
    /// The stair that cuts.
    pub stair: ArchId,
    /// The `(w, z)` polyline.
    pub top: Vec<Vec2>,
}

/// Clip the parameter range `[lo, hi]` of `p(s) = a + s*d` against `-h <= p <= h`.
fn clip_slab(a: f64, d: f64, h: f64, lo: &mut f64, hi: &mut f64) -> bool {
    if d.abs() < 1e-12 {
        return a.abs() <= h;
    }
    let s0 = (-h - a) / d;
    let s1 = (h - a) / d;
    let (s0, s1) = if s0 <= s1 { (s0, s1) } else { (s1, s0) };
    *lo = lo.max(s0);
    *hi = hi.min(s1);
    *lo <= *hi
}

/// The flights that cut `wall` from above, in stair order (at most [`MAX_CUTS_PER_WALL`]).
pub fn flight_cuts(model: &ArchModel, wall: &Wall) -> Vec<FlightCut> {
    let mut out = Vec::new();
    if wall.divider || !(wall.start.is_finite() && wall.end.is_finite()) {
        return out;
    }
    let d = wall.end - wall.start;
    let len = d.len();
    if !(len.is_finite() && len >= 1e-6) {
        return out;
    }
    let top = wall.top_z(&model.levels);
    if !top.is_finite() {
        return out;
    }
    for s in &model.stairs {
        if out.len() >= MAX_CUTS_PER_WALL {
            break;
        }
        let Some(f) = stair_geom::flight(model, s) else { continue };
        let on_level = wall.base_level == s.from_level || model.level(s.from_level).is_some_and(|l| wall.spans_level(l, &model.levels));
        if !on_level {
            continue;
        }
        // A wall the flight only starts from, or arrives at on the floor it spans to, is beside the
        // flight, not under it: cutting it there opens it from the floor to its top.
        let reach = wall.thickness / 2.0 + 1e-6;
        let arrives = model.level(s.to_level).is_some_and(|l| wall.spans_level(l, &model.levels));
        let beside = |u_min: f64, u_max: f64| u_max <= reach || (arrives && u_min >= f.line.run - reach);
        if f.line.is_curved() {
            curved_cuts(&f, s.id, wall, len, top, &beside, &mut out);
            continue;
        }
        // The wall's centre line in flight coordinates.
        let (u0, t0) = f.local(wall.start);
        let (u1, t1) = f.local(wall.end);
        let (du, dt) = (u1 - u0, t1 - t0);
        if ![u0, t0, du, dt].iter().all(|v| v.is_finite()) {
            continue;
        }
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        let mid_u = (f.line.run - NOSING) / 2.0;
        let half_u = (f.line.run + NOSING) / 2.0;
        if !(clip_slab(u0 - mid_u, du, half_u, &mut lo, &mut hi) && clip_slab(t0, dt, f.width / 2.0, &mut lo, &mut hi)) {
            continue;
        }
        let (w0, w1) = (lo * len, hi * len);
        if !(w0.is_finite() && w1.is_finite()) || w1 - w0 < 1e-6 {
            continue;
        }
        let (ua, ub) = (u0 + du * (w0 / len), u0 + du * (w1 / len));
        if beside(ua.min(ub), ua.max(ub)) {
            continue;
        }
        let uv = |w: f64| f.underside_v(u0 + du * (w / len));
        let (a, b) = (uv(w0), uv(w1));
        if !(a.is_finite() && b.is_finite()) {
            continue;
        }
        let base = f.line.base;
        let z = |v: f64| base + v.max(MIN_CUT_HEIGHT);
        let mut pts = vec![Vec2::new(w0, z(a))];
        if (a - MIN_CUT_HEIGHT) * (b - MIN_CUT_HEIGHT) < 0.0 {
            let wb = w0 + (w1 - w0) * (a - MIN_CUT_HEIGHT) / (a - b);
            if wb > w0 && wb < w1 {
                pts.push(Vec2::new(wb, base + MIN_CUT_HEIGHT));
            }
        }
        pts.push(Vec2::new(w1, z(b)));
        if pts.iter().all(|p| p.y >= top) {
            continue;
        }
        out.push(FlightCut { stair: s.id, top: pts });
    }
    out
}

/// The cuts of a curved flight: the wall is walked in short steps, one cut for every stretch of it
/// that lies under the flight and is not `beside` it (given the stretch's least and most `u`).
fn curved_cuts(f: &stair_geom::Flight, stair: ArchId, wall: &Wall, len: f64, top: f64, beside: &dyn Fn(f64, f64) -> bool, out: &mut Vec<FlightCut>) {
    let steps = (len / 0.05).ceil().clamp(1.0, 4000.0) as usize;
    // Points of the stretch as (w, u, z).
    let mut run: Vec<(f64, f64, f64)> = Vec::new();
    let mut finish = |run: &mut Vec<(f64, f64, f64)>| {
        let pts = std::mem::take(run);
        let (lo, hi) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
        if pts.len() >= 2 && pts.iter().any(|p| p.2 < top) && !beside(lo, hi) && out.len() < MAX_CUTS_PER_WALL {
            out.push(FlightCut { stair, top: pts.iter().map(|p| Vec2::new(p.0, p.2)).collect() });
        }
    };
    for i in 0..=steps {
        let w = len * i as f64 / steps as f64;
        let (u, t) = f.local(wall.start + (wall.end - wall.start) * (w / len));
        let v = f.underside_v(u);
        if u >= -NOSING && u <= f.line.run && t.abs() <= f.width / 2.0 && v.is_finite() {
            run.push((w, u, f.line.base + v.max(MIN_CUT_HEIGHT)));
        } else {
            finish(&mut run);
        }
    }
    finish(&mut run);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Level, Stair};

    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.levels.push(Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Default::default() });
        m.stairs.push(Stair {
            id: ArchId(200),
            start: Vec2::new(1.0, 1.0),
            width: 0.9,
            from_level: 0,
            to_level: 1,
            rise: 2.7,
            risers: 16,
            riser_height: 0.16875,
            treads: 15,
            tread_depth: 0.254,
            run: 3.81,
            ..Default::default()
        });
        m
    }

    #[test]
    fn crossing_wall_gets_a_flat_cut() {
        let m = model();
        let w = Wall { start: Vec2::new(3.0, 0.0), end: Vec2::new(3.0, 3.0), thickness: 0.1, height: 2.7, ..Default::default() };
        let c = flight_cuts(&m, &w);
        assert_eq!(c.len(), 1);
        let t = &c[0].top;
        assert!((t[0].x - 0.55).abs() < 1e-9 && (t[1].x - 1.45).abs() < 1e-9);
        assert!((t[0].y - 1.2140994).abs() < 1e-4);
    }

    #[test]
    fn a_wall_at_the_foot_of_a_flight_is_not_cut() {
        let mut m = model();
        let at = |x: f64| Wall { start: Vec2::new(x, 0.0), end: Vec2::new(x, 3.0), thickness: 0.2, height: 5.0, ..Default::default() };
        // The flight starts at x = 1: a wall there holds its foot, one further in runs under it.
        assert!(flight_cuts(&m, &at(1.0)).is_empty());
        assert_eq!(flight_cuts(&m, &at(1.5)).len(), 1);
        // The same for a flight along an arc that sets off the same way.
        m.stairs[0].turn_radius = 6.0;
        assert!(flight_cuts(&m, &at(1.0)).is_empty());
        assert_eq!(flight_cuts(&m, &at(1.5)).len(), 1);
    }

    #[test]
    fn a_wall_under_a_curved_flight_is_cut_where_the_arc_passes() {
        let mut m = ArchModel::default();
        m.levels = vec![Level { index: 0, elevation: 0.0, ..Level::default() }, Level { index: 1, elevation: 2.7, ..Level::default() }];
        // Radius 3 to the left from the origin along +x: the quarter point is near (3, 3).
        m.push_stair(Stair { turn_radius: 3.0, run: 6.0, treads: 15, tread_depth: 0.4, ..Stair::default() });
        let across = Wall { start: Vec2::new(1.0, 2.0), end: Vec2::new(5.0, 2.0), thickness: 0.1, height: 2.7, ..Wall::default() };
        let cuts = flight_cuts(&m, &across);
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        let (first, last) = (cuts[0].top.first().map(|p| p.x), cuts[0].top.last().map(|p| p.x));
        // At y = 2 the ring of radii 2.5 to 3.5 about (0, 3) spans x = 2.29 to 3.35.
        assert!(first.is_some_and(|w| (w - 1.29).abs() < 0.06) && last.is_some_and(|w| (w - 2.35).abs() < 0.06), "{first:?} {last:?}");
    }

    #[test]
    fn clip_slab_cases() {
        // d > 0: a=0, d=2, h=1 -> the slab |2s| <= 1 gives s in [-0.5, 0.5], clipped to [0, 0.5].
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        assert!(super::clip_slab(0.0, 2.0, 1.0, &mut lo, &mut hi));
        assert!((lo - 0.0).abs() < 1e-12 && (hi - 0.5).abs() < 1e-12);
        // d < 0: a=2, d=-2, h=1 -> s in [0.5, 1.5], clipped to [0.5, 1.0].
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        assert!(super::clip_slab(2.0, -2.0, 1.0, &mut lo, &mut hi));
        assert!((lo - 0.5).abs() < 1e-12 && (hi - 1.0).abs() < 1e-12);
        // d = 0, a inside: passes.
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        assert!(super::clip_slab(0.5, 0.0, 1.0, &mut lo, &mut hi));
        // d = 0, a outside: fails.
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        assert!(!super::clip_slab(2.0, 0.0, 1.0, &mut lo, &mut hi));
        // No overlap: a=5, d=1, h=1 -> s in [4, 6], no overlap with [0, 1].
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        assert!(!super::clip_slab(5.0, 1.0, 1.0, &mut lo, &mut hi));
    }

    #[test]
    fn flight_cuts_no_stairs() {
        let m = model();
        // A wall far from the stair gets no cut.
        let w = Wall { start: Vec2::new(20.0, 0.0), end: Vec2::new(20.0, 3.0), thickness: 0.1, height: 2.7, ..Default::default() };
        assert!(flight_cuts(&m, &w).is_empty());
        // A wall on a different level gets no cut.
        let w = Wall { start: Vec2::new(3.0, 0.0), end: Vec2::new(3.0, 3.0), base_level: 1, thickness: 0.1, height: 2.7, ..Default::default() };
        assert!(flight_cuts(&m, &w).is_empty());
    }

    #[test]
    fn flight_cuts_divider_wall_is_skipped() {
        let m = model();
        let w = Wall { start: Vec2::new(3.0, 0.0), end: Vec2::new(3.0, 3.0), thickness: 0.1, height: 2.7, divider: true, ..Default::default() };
        assert!(flight_cuts(&m, &w).is_empty());
    }
}
