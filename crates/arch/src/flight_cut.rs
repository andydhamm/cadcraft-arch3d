//! Where a stair flight cuts the underside of a wall above it.
//!
//! A wall that runs under a flight stops at the flight's underside (`Stair.underside` below the
//! line through the tread nosings, measured vertically), and one under a landing at the landing's,
//! built like a gable clip: a polyline over the wall's length that the 3D builder takes the minimum
//! with the wall's top.

use crate::stair_geom::{Flight, NOSING};
use crate::stair_layout::{Landing, stair_parts};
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

/// A wall as the cuts read it.
struct Under<'a> {
    wall: &'a Wall,
    /// Its length in plan.
    len: f64,
    /// Its top (absolute).
    top: f64,
}

impl Under<'_> {
    /// The cut over `[w0, w1]` between two absolute heights, `None` where the wall is lower anyway.
    fn cut(&self, stair: ArchId, top: Vec<Vec2>) -> Option<FlightCut> {
        top.iter().any(|p| p.y < self.top).then_some(FlightCut { stair, top })
    }
}

/// Whether a wall over a stretch of a flight, given its least and most `u`, stands beside the
/// flight rather than under it.
struct Ends {
    /// The flight starts from the wall's own floor.
    foot: bool,
    /// The flight arrives at a floor the wall spans to.
    head: bool,
    /// Half the wall's thickness.
    reach: f64,
}

impl Ends {
    fn beside(&self, f: &Flight, u_min: f64, u_max: f64) -> bool {
        (self.foot && u_max <= self.reach) || (self.head && u_min >= f.line.run - self.reach)
    }
}

/// The flights and landings that cut `wall` from above, in stair order (at most
/// [`MAX_CUTS_PER_WALL`]).
pub fn flight_cuts(model: &ArchModel, wall: &Wall) -> Vec<FlightCut> {
    let mut out = Vec::new();
    if wall.divider || !(wall.start.is_finite() && wall.end.is_finite()) {
        return out;
    }
    let len = (wall.end - wall.start).len();
    if !(len.is_finite() && len >= 1e-6) {
        return out;
    }
    let top = wall.top_z(&model.levels);
    if !top.is_finite() {
        return out;
    }
    let under = Under { wall, len, top };
    for s in &model.stairs {
        if out.len() >= MAX_CUTS_PER_WALL {
            break;
        }
        let Some(parts) = stair_parts(model, s) else { continue };
        let on_level = wall.base_level == s.from_level || model.level(s.from_level).is_some_and(|l| wall.spans_level(l, &model.levels));
        if !on_level {
            continue;
        }
        // A wall the stair only starts from, or arrives at on the floor it spans to, is beside the
        // stair, not under it: cutting it there opens it from the floor to its top.
        let arrives = model.level(s.to_level).is_some_and(|l| wall.spans_level(l, &model.levels));
        let last = parts.flights.len().saturating_sub(1);
        for (i, f) in parts.flights.iter().enumerate() {
            let ends = Ends { foot: i == 0, head: arrives && i == last, reach: wall.thickness / 2.0 + 1e-6 };
            if f.line.is_curved() {
                curved_cuts(f, s.id, &under, &|lo, hi| ends.beside(f, lo, hi), &mut out);
            } else {
                out.extend(straight_cut(f, s.id, &under, &ends, parts.base));
            }
        }
        out.extend(parts.landings.iter().filter_map(|l| landing_cut(l, s.id, &under, parts.base)));
        out.truncate(MAX_CUTS_PER_WALL);
    }
    out
}

/// The cut of a straight flight; `floor` is the elevation of the stair's from-level.
fn straight_cut(f: &Flight, stair: ArchId, under: &Under, ends: &Ends, floor: f64) -> Option<FlightCut> {
    let len = under.len;
    // The wall's centre line in flight coordinates.
    let (u0, t0) = f.local(under.wall.start);
    let (u1, t1) = f.local(under.wall.end);
    let (du, dt) = (u1 - u0, t1 - t0);
    if ![u0, t0, du, dt].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    // An upper flight hangs from its landing's edge; its first nosing is over the landing.
    let first = if ends.foot { NOSING } else { 0.0 };
    let mid_u = (f.line.run - first) / 2.0;
    let half_u = (f.line.run + first) / 2.0;
    if !(clip_slab(u0 - mid_u, du, half_u, &mut lo, &mut hi) && clip_slab(t0, dt, f.width / 2.0, &mut lo, &mut hi)) {
        return None;
    }
    let (w0, w1) = (lo * len, hi * len);
    if !(w0.is_finite() && w1.is_finite()) || w1 - w0 < 1e-6 {
        return None;
    }
    let (ua, ub) = (u0 + du * (w0 / len), u0 + du * (w1 / len));
    if ends.beside(f, ua.min(ub), ua.max(ub)) {
        return None;
    }
    let uv = |w: f64| f.underside_v(u0 + du * (w / len));
    let (a, b) = (uv(w0), uv(w1));
    if !(a.is_finite() && b.is_finite()) {
        return None;
    }
    // The least height the wall keeps, measured from the flight's own floor.
    let base = f.line.base;
    let least = floor - base + MIN_CUT_HEIGHT;
    let z = |v: f64| base + v.max(least);
    let mut pts = vec![Vec2::new(w0, z(a))];
    if (a - least) * (b - least) < 0.0 {
        let wb = w0 + (w1 - w0) * (a - least) / (a - b);
        if wb > w0 && wb < w1 {
            pts.push(Vec2::new(wb, base + least));
        }
    }
    pts.push(Vec2::new(w1, z(b)));
    under.cut(stair, pts)
}

/// The cut of a landing: level at its underside; `floor` is the elevation of the from-level.
fn landing_cut(l: &Landing, stair: ArchId, under: &Under, floor: f64) -> Option<FlightCut> {
    let (u0, t0) = l.line.local(under.wall.start);
    let (u1, t1) = l.line.local(under.wall.end);
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut within = |a: f64, b: f64, (least, most): (f64, f64)| clip_slab(a - (least + most) / 2.0, b - a, (most - least) / 2.0, &mut lo, &mut hi);
    if !(within(u0, u1, l.u) && within(t0, t1, l.t)) {
        return None;
    }
    let (w0, w1, z) = (lo * under.len, hi * under.len, l.bottom().max(floor + MIN_CUT_HEIGHT));
    if !(w0.is_finite() && w1.is_finite() && z.is_finite()) || w1 - w0 < 1e-6 {
        return None;
    }
    under.cut(stair, vec![Vec2::new(w0, z), Vec2::new(w1, z)])
}

/// The cuts of a curved flight: the wall is walked in short steps, one cut for every stretch of it
/// that lies under the flight and is not `beside` it (given the stretch's least and most `u`).
fn curved_cuts(f: &Flight, stair: ArchId, under: &Under, beside: &dyn Fn(f64, f64) -> bool, out: &mut Vec<FlightCut>) {
    let (wall, len, top) = (under.wall, under.len, under.top);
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
    #![allow(clippy::unwrap_used)]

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
    fn a_wall_under_a_landing_and_an_upper_flight_is_cut() {
        use cadcraft_doc::arch::StairShape;
        let mut m = model();
        m.stairs[0] = m.stairs[0].clone().with_shape(StairShape::L);
        // Flight 1 runs x 1 to 2.778 at y 0.55 to 1.45, the landing on to 3.678 at 1.35, flight 2 up +y.
        let wall = |a: (f64, f64), b: (f64, f64)| Wall {
            start: Vec2::new(a.0, a.1),
            end: Vec2::new(b.0, b.1),
            thickness: 0.1,
            height: 2.7,
            ..Default::default()
        };
        let along = flight_cuts(&m, &wall((0.0, 1.0), (6.0, 1.0)));
        assert_eq!(along.len(), 2, "the flight and the landing: {along:?}");
        let (flight, landing) = (&along[0].top, &along[1].top);
        assert!((landing[0].x - 2.778).abs() < 1e-9 && (landing[1].x - 3.678).abs() < 1e-9, "{landing:?}");
        assert!((landing[0].y - landing[1].y).abs() < 1e-12);
        let end = flight.last().unwrap();
        assert!((end.x - landing[0].x).abs() < 1e-9 && (end.y - landing[0].y).abs() < 1e-9, "the underside runs on: {along:?}");
        // Across the second flight, a metre up from the landing's side.
        let across = flight_cuts(&m, &wall((2.0, 2.45), (6.0, 2.45)));
        assert_eq!(across.len(), 1);
        let f = stair_parts(&m, &m.stairs[0]).unwrap().flights[1];
        assert!((across[0].top[0].y - (1.35 + f.underside_v(1.0))).abs() < 1e-9, "{across:?}");
        // A wall just past the landing's side is under the second flight's foot, not beside it.
        assert_eq!(flight_cuts(&m, &wall((2.0, 1.46), (6.0, 1.46))).len(), 1);
        // The far side of the landing has nothing over it.
        assert!(flight_cuts(&m, &wall((3.8, 0.0), (3.8, 3.0))).is_empty());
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
