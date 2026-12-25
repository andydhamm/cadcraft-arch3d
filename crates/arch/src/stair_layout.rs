//! A stair as its parts: the flights it climbs and the landings between them.
//!
//! A straight or curved stair is one flight and no landing. An L stair climbs to a landing, turns
//! a quarter and climbs on from the landing's side; a U stair turns a half and climbs back beside
//! its first flight, [`TURN_GAP`] away. Every flight is a [`Flight`] of its own: it starts at its
//! own floor (the from-level, or the landing), and its last riser reaches the next one. The landing
//! is one tread level, so the risers of the flights add up to the stair's.

use crate::stair_geom::{Flight, FlightLine, NOSING, TREAD_THICKNESS};
use cadcraft_doc::arch::StairShape;
use cadcraft_doc::{ArchModel, Stair};
use cadcraft_geom::Vec2;

/// Clear gap between the two flights of a U stair (metres), under the baluster limit.
pub const TURN_GAP: f64 = 0.1;
/// Fewest risers a stair needs to turn: two for each flight, so each has a tread.
pub const MIN_TURN_RISERS: usize = 4;
/// Two plan lengths closer than this are the same.
const EPS: f64 = 1e-6;

/// A flat rectangular landing between two flights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// The flight that climbs to it; `u` and `t` are along and across that flight.
    pub line: FlightLine,
    /// First and last `u`: the flight's end and the far edge.
    pub u: (f64, f64),
    /// Least and most `t`.
    pub t: (f64, f64),
    /// Absolute elevation of the walking surface.
    pub top: f64,
    /// Depth of the slab.
    pub thickness: f64,
}

impl Landing {
    /// The plan outline, counter-clockwise.
    pub fn ring(&self) -> Vec<Vec2> {
        let ((u0, u1), (t0, t1)) = (self.u, self.t);
        vec![self.line.at(u0, t0), self.line.at(u1, t0), self.line.at(u1, t1), self.line.at(u0, t1)]
    }

    /// The middle of the landing.
    pub fn centre(&self) -> Vec2 {
        self.line.at((self.u.0 + self.u.1) / 2.0, (self.t.0 + self.t.1) / 2.0)
    }

    /// Absolute elevation of the underside.
    pub fn bottom(&self) -> f64 {
        self.top - self.thickness
    }

    /// Distance from `p` to the landing in plan, 0 on it.
    fn dist(&self, p: Vec2) -> f64 {
        let (u, t) = self.line.local(p);
        outside(u, self.u.0, self.u.1).hypot(outside(t, self.t.0, self.t.1))
    }
}

/// How far `v` lies outside `[lo, hi]`.
fn outside(v: f64, lo: f64, hi: f64) -> f64 {
    (lo - v).max(v - hi).max(0.0)
}

/// One part of a stair, as [`StairParts::part_at`] finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StairPart<'a> {
    /// A flight.
    Flight(&'a Flight),
    /// A landing.
    Landing(&'a Landing),
}

/// A stair's flights in climbing order and the landings between them (one fewer).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StairParts {
    /// Elevation of the from-level.
    pub base: f64,
    /// The flights, lowest first.
    pub flights: Vec<Flight>,
    /// Landing `i` joins flight `i` to flight `i + 1`.
    pub landings: Vec<Landing>,
}

/// How many risers `s` climbs before its landing; `None` when it has none (a straight or curved
/// stair, one with fewer than [`MIN_TURN_RISERS`], or one stored as an L or U when those were still
/// built as one flight, which keeps its well and railings until it is edited). A stored split that would leave a flight
/// without a tread is moved to the nearest one that does not.
pub fn risers_before_landing(s: &Stair) -> Option<usize> {
    if s.shape == StairShape::Straight || s.turn_radius != 0.0 || s.risers < MIN_TURN_RISERS || s.runs_straight() {
        return None;
    }
    // An odd riser goes to the first flight, so a U stair does not run back past its own foot.
    Some(s.split.unwrap_or(s.risers.div_ceil(2)).clamp(2, s.risers - 2))
}

/// The parts of `s` in `model`; `None` for a stair that cannot be built.
pub fn stair_parts(model: &ArchModel, s: &Stair) -> Option<StairParts> {
    StairParts::new(s, model.level(s.from_level).map_or(0.0, |l| l.elevation))
}

impl StairParts {
    /// The parts of `s` standing on a from-level at elevation `base`; `None` for a stair that
    /// cannot be built.
    pub fn new(s: &Stair, base: f64) -> Option<StairParts> {
        let whole = Flight::new(s, base)?;
        let Some(split) = risers_before_landing(s) else {
            return Some(StairParts { base, flights: vec![whole], landings: Vec::new() });
        };
        let (riser, tread, width) = (whole.line.riser, whole.line.tread, whole.width);
        // The flight that climbs `risers` from `origin` at elevation `base`.
        let climb = |origin: Vec2, dir: Vec2, base: f64, risers: usize, rise: f64| {
            let treads = risers - 1;
            let run = treads as f64 * tread;
            let line = FlightLine { origin, dir, base, treads: treads.min(crate::stair_geom::MAX_FLIGHT_TREADS), run, rise, ..whole.line };
            Flight { line, ..whole }
        };
        let height = split as f64 * riser;
        let first = climb(whole.line.origin, whole.line.dir, base, split, height);
        let depth = if s.landing_depth.is_finite() { s.landing_depth.max(width) } else { width };
        let (side, half) = (s.turn.sign(), width / 2.0);
        let (near, far) = (first.line.run, first.line.run + depth);
        let (origin, dir, reach) = if s.shape == StairShape::U {
            (first.at(near, side * (width + TURN_GAP)), whole.line.dir * -1.0, half + TURN_GAP + width)
        } else {
            // Flush with the landing's far edge, so the outer side is one line.
            (first.at(far - half, side * half), whole.line.left() * side, half)
        };
        let second = climb(origin, dir, base + height, s.risers - split, s.rise - height);
        // The underside runs on level from the first flight's, and never below its floor.
        let hang = whole.underside - NOSING * riser / tread;
        let landing = Landing {
            line: first.line,
            u: (near, far),
            t: if side > 0.0 { (-half, reach) } else { (-reach, half) },
            top: base + height,
            thickness: hang.max(TREAD_THICKNESS).min(height),
        };
        let finite = second.line.rise > 0.0 && far.is_finite() && second.line.origin.is_finite() && second.line.run.is_finite();
        finite.then(|| StairParts { base, flights: vec![first, second], landings: vec![landing] })
    }

    /// The first (lowest) flight.
    pub fn first(&self) -> Option<&Flight> {
        self.flights.first()
    }

    /// The last (arriving) flight.
    pub fn last(&self) -> Option<&Flight> {
        self.flights.last()
    }

    /// Whether the stair turns at a landing.
    pub fn turns(&self) -> bool {
        !self.landings.is_empty()
    }

    /// Total horizontal run of the flights, without the landings.
    pub fn run(&self) -> f64 {
        self.flights.iter().map(|f| f.line.run).sum()
    }

    /// The part nearest `p` in plan; where two touch, the landing.
    pub fn part_at(&self, p: Vec2) -> Option<StairPart<'_>> {
        let landings = self.landings.iter().map(|l| (l.dist(p), StairPart::Landing(l)));
        let flights = self.flights.iter().map(|f| {
            let (u, t) = f.local(p);
            (outside(u, 0.0, f.line.run).hypot(outside(t.abs(), 0.0, f.width / 2.0)), StairPart::Flight(f))
        });
        landings.chain(flights).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, part)| part)
    }

    /// Where the walking line turns on the landings: one corner for a quarter turn, two for a half.
    pub fn corners(&self) -> Vec<Vec2> {
        let mut out = Vec::new();
        for (landing, next) in self.landings.iter().zip(self.flights.iter().skip(1)) {
            let (u, t) = landing.line.local(next.line.origin);
            if next.line.dir.dot(landing.line.dir).abs() < 0.5 {
                out.push(landing.line.at(u, 0.0));
            } else {
                let middle = (landing.u.0 + landing.u.1) / 2.0;
                out.push(landing.line.at(middle, 0.0));
                out.push(landing.line.at(middle, t));
            }
        }
        out
    }

    /// The plan outline, counter-clockwise, from the first nosing to the arrival; a U stair's gap
    /// is inside it.
    pub fn outline(&self) -> Vec<Vec2> {
        match self.flights.as_slice() {
            [only] => only.footprint(),
            _ => crate::poly::ensure_ccw(&self.edge_from(0, -NOSING)),
        }
    }

    /// The outline of the stair from `u` on flight `flight` up to the arrival, as an open path that
    /// goes round from one corner of the arrival to the other and leaves the arrival edge out.
    pub fn edge_from(&self, flight: usize, u: f64) -> Vec<Vec2> {
        let Some(f) = self.flights.get(flight) else { return Vec::new() };
        let half = f.width / 2.0;
        let (Some(landing), Some(next)) = (self.landings.get(flight), self.flights.get(flight + 1)) else {
            let mut path = f.line.line(f.line.run, half, u, half);
            path.extend(f.line.line(u, -half, f.line.run, -half));
            return path;
        };
        // Everything below is in the lower flight's (u, t), with t positive towards the turn.
        let (nu, nt) = f.local(next.line.origin);
        let side = if nt < 0.0 { -1.0 } else { 1.0 };
        let (far, run) = (landing.u.1, next.line.run);
        let points = if next.line.dir.dot(f.line.dir).abs() < 0.5 {
            vec![(far, half + run), (far, -half), (u, -half), (u, half), (nu - half, half), (nu - half, half + run)]
        } else {
            let (inner, outer, arrival) = (nt.abs() - half, nt.abs() + half, nu - run);
            // The strip between the flights is open as far as both flights are.
            let across = if arrival < u - EPS { inner } else { half };
            vec![(arrival, outer), (far, outer), (far, -half), (u, -half), (u, across), (arrival, across)]
        };
        tidy(points.into_iter().map(|(u, t)| f.at(u, side * t)).collect())
    }

    /// The left or right edge of the whole stair in climbing order, with a point wherever a flight
    /// or a landing begins or ends.
    pub fn side_line(&self, left: bool) -> Vec<Vec2> {
        let sign = if left { 1.0 } else { -1.0 };
        let mut out: Vec<Vec2> = Vec::new();
        for (i, f) in self.flights.iter().enumerate() {
            let t = sign * f.width / 2.0;
            out.push(f.at(0.0, t));
            out.push(f.at(f.line.run, t));
            let (Some(landing), Some(next)) = (self.landings.get(i), self.flights.get(i + 1)) else { continue };
            let (_, across) = f.local(next.line.origin);
            // The side away from the turn goes round the landing's far corners.
            if across * sign < 0.0 {
                let far = landing.u.1;
                out.push(f.at(far, t));
                if next.line.dir.dot(f.line.dir) < -0.5 {
                    out.push(f.at(far, if left { landing.t.0 } else { landing.t.1 }));
                }
            }
        }
        out.dedup_by(|a, b| a.dist(*b) < EPS);
        out
    }

    /// The first place, climbing, where the walking surface is above `z`: the flight and the `u` its
    /// tread starts at. The landing counts as the end of the flight below it. `None` when no
    /// tread is.
    pub fn first_above(&self, z: f64) -> Option<(usize, f64)> {
        let mut below = 0;
        for (i, f) in self.flights.iter().enumerate() {
            for k in 1..=f.line.treads + usize::from(i + 1 < self.flights.len()) {
                if self.base + (below + k) as f64 * f.line.riser > z {
                    return Some((i, (k - 1) as f64 * f.line.tread));
                }
            }
            below += f.line.treads + 1;
        }
        None
    }
}

/// `path` without repeated points and without inner points on the line through their neighbours.
fn tidy(path: Vec<Vec2>) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(path.len());
    for p in path {
        if out.last().is_some_and(|q| q.dist(p) < EPS) {
            continue;
        }
        if let [.., a, b] = out.as_slice() {
            let (d, e) = (*b - *a, p - *b);
            if d.cross(e).abs() <= EPS * d.len() * e.len() && d.dot(e) > 0.0 {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::StairTurn;

    /// 16 risers of 0.16875 over 2.7, treads of 0.25, 1 m wide, from (2, 1) along +x.
    fn stair(shape: StairShape, turn: StairTurn) -> Stair {
        Stair { start: Vec2::new(2.0, 1.0), turn, tread_depth: 0.25, landing_depth: 1.0, ..Stair::default() }.with_shape(shape)
    }

    fn near(a: Vec2, x: f64, y: f64) -> bool {
        a.dist(Vec2::new(x, y)) < 1e-9
    }

    fn area(ring: &[Vec2]) -> f64 {
        crate::join::polygon_area(ring)
    }

    #[test]
    fn a_stored_l_or_u_stair_made_as_one_flight_stays_one() {
        for shape in [StairShape::L, StairShape::U] {
            let old = Stair { shape, ..Stair::default() };
            assert_eq!(risers_before_landing(&old), None);
            assert_eq!(StairParts::new(&old, 0.0), StairParts::new(&Stair::default(), 0.0));
            assert_eq!(StairParts::new(&old.with_shape(shape), 0.0).unwrap().flights.len(), 2);
        }
    }

    #[test]
    fn a_straight_and_a_curved_stair_are_the_one_flight_they_were() {
        for s in [stair(StairShape::Straight, StairTurn::Left), Stair { turn_radius: 3.0, ..stair(StairShape::L, StairTurn::Right) }] {
            let p = StairParts::new(&s, 0.4).unwrap();
            assert_eq!(p.flights, vec![Flight::new(&s, 0.4).unwrap()]);
            assert!(p.landings.is_empty() && p.corners().is_empty() && !p.turns());
            assert_eq!(p.outline(), p.flights[0].footprint());
        }
    }

    #[test]
    fn the_flights_and_the_landing_climb_the_whole_rise() {
        for shape in [StairShape::L, StairShape::U] {
            for (risers, split) in [(16, None), (15, None), (4, None), (16, Some(2)), (16, Some(14)), (13, Some(5))] {
                let s =
                    Stair { risers, treads: risers - 1, riser_height: 2.7 / risers as f64, split, ..stair(shape, StairTurn::Left) }.with_shape(shape);
                let p = StairParts::new(&s, 1.0).unwrap();
                let [a, b] = p.flights.as_slice() else { panic!("two flights: {p:?}") };
                let l = p.landings[0];
                assert!(a.line.treads >= 1 && b.line.treads >= 1);
                assert_eq!(a.line.treads + b.line.treads + 1, s.treads, "the landing is one tread level");
                assert!((l.top - (1.0 + a.line.rise)).abs() < 1e-12 && (l.top - b.line.base).abs() < 1e-12);
                assert!((b.line.base + b.line.rise - 3.7).abs() < 1e-12, "arrives at the upper floor");
                assert!((b.line.rise - (b.line.treads + 1) as f64 * s.riser_height).abs() < 1e-9, "every riser is the same");
                if split.is_none() {
                    assert!(a.line.treads == b.line.treads || a.line.treads == b.line.treads + 1);
                }
            }
        }
    }

    #[test]
    fn an_l_stair_turns_a_quarter_to_its_side() {
        for (turn, y) in [(StairTurn::Left, 1.0), (StairTurn::Right, -1.0)] {
            let p = StairParts::new(&stair(StairShape::L, turn), 0.0).unwrap();
            // 7 treads of 0.25 from x = 2, then a landing 1 m deep.
            let ring = p.landings[0].ring();
            assert!(area(&ring) > 0.0 && (area(&ring) - 1.0).abs() < 1e-9);
            assert!(near(p.landings[0].centre(), 4.25, 1.0));
            let b = p.flights[1];
            assert!(near(b.line.origin, 4.25, 1.0 + 0.5 * y), "{:?}", b.line.origin);
            assert!(near(b.line.dir, 0.0, y));
            assert!(near(b.at(b.line.run, 0.0), 4.25, 1.0 + 2.25 * y));
            assert_eq!(p.corners().len(), 1);
            assert!(near(p.corners()[0], 4.25, 1.0));
        }
    }

    #[test]
    fn a_u_stair_comes_back_beside_its_first_flight() {
        for (turn, y) in [(StairTurn::Left, 1.0), (StairTurn::Right, -1.0)] {
            let p = StairParts::new(&stair(StairShape::U, turn), 0.0).unwrap();
            let b = p.flights[1];
            assert!(near(b.line.dir, -1.0, 0.0));
            assert!(near(b.line.origin, 3.75, 1.0 + 1.1 * y));
            // Equal flights: it arrives above the foot of the first.
            assert!(near(b.at(b.line.run, 0.0), 2.0, 1.0 + 1.1 * y));
            assert!((area(&p.landings[0].ring()) - 2.1).abs() < 1e-9, "the landing spans both flights");
            assert_eq!(p.corners().len(), 2);
            // Two flights 2.1 wide over all, the landing, and the first nosing.
            assert!((area(&p.outline()) - (2.1 * 2.75 + 0.025)).abs() < 1e-9, "{}", area(&p.outline()));
        }
    }

    #[test]
    fn a_turned_start_direction_carries_every_part() {
        for shape in [StairShape::L, StairShape::U] {
            let flat = StairParts::new(&stair(shape, StairTurn::Right), 0.0).unwrap();
            let turned = StairParts::new(&Stair { direction: 0.7, ..stair(shape, StairTurn::Right) }, 0.0).unwrap();
            let carry = |v: Vec2| {
                let d = v - Vec2::new(2.0, 1.0);
                Vec2::new(2.0, 1.0) + Vec2::from_angle(0.7) * d.x + Vec2::from_angle(0.7).perp() * d.y
            };
            for (a, b) in flat.outline().iter().zip(turned.outline()) {
                assert!(carry(*a).dist(b) < 1e-9);
            }
            assert!(carry(flat.flights[1].line.origin).dist(turned.flights[1].line.origin) < 1e-9);
        }
    }

    #[test]
    fn a_deeper_landing_keeps_the_second_flight_at_its_far_edge() {
        let s = Stair { landing_depth: 1.4, ..stair(StairShape::L, StairTurn::Left) };
        let p = StairParts::new(&s, 0.0).unwrap();
        assert!((p.landings[0].u.1 - p.landings[0].u.0 - 1.4).abs() < 1e-12);
        assert!(near(p.flights[1].line.origin, 2.0 + 1.75 + 0.9, 1.5));
        // A landing is never shallower than the stair is wide.
        let s = Stair { landing_depth: 0.2, ..s };
        assert!((StairParts::new(&s, 0.0).unwrap().landings[0].ring()[0].dist(Vec2::new(4.75, 0.5)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn edges_go_round_every_flight_and_leave_the_arrival_open() {
        let l = StairParts::new(&stair(StairShape::L, StairTurn::Left), 0.0).unwrap();
        let path = l.edge_from(0, 0.5);
        assert_eq!(path.len(), 6, "{path:?}");
        assert!(near(path[0], 4.75, 3.25) && near(path[5], 3.75, 3.25), "{path:?}");
        assert!((area(&path).abs() - (1.25 + 1.0 + 1.75)).abs() < 1e-9);
        // From the landing on, and from the second flight on.
        assert_eq!(l.edge_from(0, 1.75).len(), 4);
        assert!((area(&l.edge_from(1, 0.25)).abs() - 1.5).abs() < 1e-9);
        for split in [4, 8, 12] {
            let u = StairParts::new(&Stair { split: Some(split), ..stair(StairShape::U, StairTurn::Right) }, 0.0).unwrap();
            let path = u.edge_from(0, 0.5);
            let (first, last) = (path[0], path[path.len() - 1]);
            let end = u.flights[1].at(u.flights[1].line.run, 0.0);
            assert!((first.x - end.x).abs() < 1e-9 && (last.x - end.x).abs() < 1e-9, "both ends are at the arrival: {path:?}");
            assert!(path.windows(2).all(|w| w[0].dist(w[1]) > 0.05), "no short side: {path:?}");
            assert!(first.dist(last) < 1.0 + TURN_GAP + 1e-9);
        }
    }

    #[test]
    fn side_lines_follow_the_turn_with_a_point_at_every_part() {
        let l = StairParts::new(&stair(StairShape::L, StairTurn::Left), 0.0).unwrap();
        let (inner, outer) = (l.side_line(true), l.side_line(false));
        assert_eq!((inner.len(), outer.len()), (3, 5), "{inner:?} {outer:?}");
        assert!(near(inner[1], 3.75, 1.5) && near(outer[2], 4.75, 0.5) && near(outer[4], 4.75, 3.25));
        let u = StairParts::new(&stair(StairShape::U, StairTurn::Right), 0.0).unwrap();
        let (outer, inner) = (u.side_line(true), u.side_line(false));
        assert_eq!((inner.len(), outer.len()), (4, 6), "{inner:?} {outer:?}");
        assert!(near(outer[2], 4.75, 1.5) && near(outer[3], 4.75, -0.6), "{outer:?}");
        assert!((inner[1].dist(inner[2]) - TURN_GAP).abs() < 1e-9);
    }

    #[test]
    fn part_at_finds_the_flight_or_the_landing() {
        let p = StairParts::new(&stair(StairShape::U, StairTurn::Left), 0.0).unwrap();
        assert_eq!(p.part_at(Vec2::new(2.5, 1.2)), Some(StairPart::Flight(&p.flights[0])));
        assert_eq!(p.part_at(Vec2::new(2.5, 2.0)), Some(StairPart::Flight(&p.flights[1])));
        assert_eq!(p.part_at(Vec2::new(4.0, 1.55)), Some(StairPart::Landing(&p.landings[0])));
    }

    #[test]
    fn the_first_tread_above_a_height_counts_through_the_landing() {
        let p = StairParts::new(&stair(StairShape::L, StairTurn::Left), 0.0).unwrap();
        let rh = 0.16875;
        assert_eq!(p.first_above(-1.0), Some((0, 0.0)));
        assert_eq!(p.first_above(2.5 * rh), Some((0, 0.5)));
        // Riser 8 reaches the landing, riser 9 the first tread past it.
        assert_eq!(p.first_above(7.5 * rh), Some((0, 1.75)));
        assert_eq!(p.first_above(8.5 * rh), Some((1, 0.0)));
        assert_eq!(p.first_above(15.5 * rh), None);
    }

    #[test]
    fn odd_stored_numbers_never_panic_and_never_leave_a_flight_empty() {
        for split in [Some(0), Some(1), Some(15), Some(usize::MAX)] {
            let p = StairParts::new(&Stair { split, ..stair(StairShape::U, StairTurn::Left) }, 0.0).unwrap();
            assert!(p.flights.iter().all(|f| f.line.treads >= 1), "{split:?}");
        }
        // Too few risers to turn: one flight.
        let few = Stair { risers: 3, treads: 2, riser_height: 0.1, rise: 0.3, run: 0.5, ..stair(StairShape::L, StairTurn::Left) };
        assert_eq!(StairParts::new(&few, 0.0).unwrap().flights.len(), 1);
        let bad = [
            Stair { width: f64::NAN, ..stair(StairShape::L, StairTurn::Left) },
            Stair { rise: 0.5, ..stair(StairShape::L, StairTurn::Left) },
            Stair { tread_depth: 0.0, ..stair(StairShape::U, StairTurn::Left) },
        ];
        for s in bad {
            assert!(StairParts::new(&s, 0.0).is_none());
        }
        let huge = Stair { risers: usize::MAX, landing_depth: f64::INFINITY, ..stair(StairShape::L, StairTurn::Left) };
        let _ = StairParts::new(&huge, 0.0).map(|p| (p.outline(), p.first_above(1.0), p.side_line(true)));
    }
}
