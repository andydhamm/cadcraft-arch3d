//! Stair flight geometry shared by every stair consumer (3D builder, railings, walls).
//! [`crate::stair_layout`] says which flights and landings a stair is made of.
//!
//! Flight coordinates: `u` along `direction` from `start`, `t` across (positive to the LEFT of
//! travel), `v` up from the from-level elevation. `start` is the centre of the bottom nosing line.
//! Tread `k` (1..=treads) has its top at `k * riser`, is [`TREAD_THICKNESS`] thick and spans
//! `u` in `[(k-1) * tread - NOSING, k * tread]`; riser `k` has its face at `u = (k-1) * tread`.

use cadcraft_doc::arch::{DEFAULT_UNDERSIDE, MAX_UNDERSIDE, MIN_UNDERSIDE};
use cadcraft_doc::{ArchModel, Level, Stair};
use cadcraft_geom::Vec2;
use std::f64::consts::{PI, TAU};

/// Thickness of a tread board (metres).
pub const TREAD_THICKNESS: f64 = 0.025;
/// How far a tread overhangs the riser below it.
pub const NOSING: f64 = 0.025;
/// Thickness of a riser board.
pub const RISER_THICKNESS: f64 = 0.019;
/// Thickness of a side stringer.
pub const STRINGER_THICKNESS: f64 = 0.038;
/// How far a stringer stands above the nosing line.
pub const STRINGER_ABOVE: f64 = 0.05;
/// Width of a centre stringer.
pub const CENTRE_STRINGER_WIDTH: f64 = 0.038;
/// Thickness of a skirt board against a wall.
pub const SKIRT_THICKNESS: f64 = 0.019;
/// How far a skirt board hangs below the nosing line.
pub const SKIRT_BELOW: f64 = 0.25;
/// How far a skirt board stands above the nosing line.
pub const SKIRT_ABOVE: f64 = 0.1;
/// How close a wall face must lie to a flight side for the side to be against the wall.
pub const AGAINST_TOL: f64 = 0.03;
/// Cap on the treads of one flight.
pub const MAX_FLIGHT_TREADS: usize = 1024;

/// The most one sampled step of a curved flight's plan lines turns, in radians.
const ARC_STEP: f64 = PI / 45.0;

/// `v` turned `a` radians counter-clockwise.
fn rotate(v: Vec2, a: f64) -> Vec2 {
    v * a.cos() + v.perp() * a.sin()
}

/// What a railing on a stair needs of the flight: no width, no underside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightLine {
    /// The centre of the bottom nosing line.
    pub origin: Vec2,
    /// Unit direction of travel.
    pub dir: Vec2,
    /// Elevation of the from-level.
    pub base: f64,
    /// Riser height.
    pub riser: f64,
    /// Tread depth.
    pub tread: f64,
    /// Number of treads.
    pub treads: usize,
    /// Horizontal run.
    pub run: f64,
    /// Total rise.
    pub rise: f64,
    /// Signed radius of the centre line ([`Stair::turn_radius`]); 0 is straight.
    pub turn: f64,
}

impl FlightLine {
    /// The unit vector to the left of travel.
    pub fn left(&self) -> Vec2 {
        self.dir.perp()
    }

    /// The line of `s` with `run`, for plan geometry only (no heights).
    pub fn plan(s: &Stair, run: f64) -> FlightLine {
        let dir = Vec2::from_angle(s.direction);
        FlightLine { origin: s.start, dir, run, turn: s.turn_radius, ..FlightLine::default() }
    }

    /// Whether the flight follows an arc.
    pub fn is_curved(&self) -> bool {
        self.turn != 0.0 && self.turn.is_finite()
    }

    /// How far the direction of travel has turned at `u`, in radians.
    pub fn turned(&self, u: f64) -> f64 {
        if self.is_curved() { u / self.turn } else { 0.0 }
    }

    /// The plan point at `(u, t)`: `u` along the centre line, `t` to its left.
    pub fn at(&self, u: f64, t: f64) -> Vec2 {
        if !self.is_curved() {
            return self.origin + self.dir * u + self.left() * t;
        }
        let center = self.origin + self.left() * self.turn;
        center - rotate(self.left(), self.turned(u)) * (self.turn - t)
    }

    /// The `(u, t)` of a plan point.
    pub fn local(&self, p: Vec2) -> (f64, f64) {
        if !self.is_curved() {
            let d = p - self.origin;
            return (d.dot(self.dir), d.dot(self.left()));
        }
        let side = self.turn.signum();
        let v = p - (self.origin + self.left() * self.turn);
        let across = v * -side;
        // The turn nearest the middle of the flight, so a long sweep stays in one piece.
        let mid = self.turned(self.run / 2.0);
        let raw = self.left().cross(across).atan2(self.left().dot(across));
        let angle = mid + (raw - mid + PI).rem_euclid(TAU) - PI;
        (angle * self.turn, self.turn - side * v.len())
    }

    /// The plan points of the line from `(u0, t0)` to `(u1, t1)`: its two ends when the flight is
    /// straight, sampled along the arc when it is curved.
    pub fn line(&self, u0: f64, t0: f64, u1: f64, t1: f64) -> Vec<Vec2> {
        if !self.is_curved() {
            return vec![self.at(u0, t0), self.at(u1, t1)];
        }
        let turn = (self.turned(u1) - self.turned(u0)).abs();
        let steps = if turn.is_finite() { (turn / ARC_STEP).ceil().clamp(1.0, 180.0) as usize } else { 1 };
        (0..=steps)
            .map(|i| {
                let f = i as f64 / steps as f64;
                self.at(u0 + (u1 - u0) * f, t0 + (t1 - t0) * f)
            })
            .collect()
    }

    /// Front `u` of tread `k` (nosing included).
    pub fn nosing_u(&self, k: usize) -> f64 {
        k.saturating_sub(1) as f64 * self.tread - NOSING
    }

    /// The height of the line through the tread nosings at `u`.
    pub fn nosing_v(&self, u: f64) -> f64 {
        if !self.riser.is_finite() || !self.tread.is_finite() || self.tread <= 0.0 || self.riser < 0.0 {
            return 0.0;
        }
        self.riser + (u + NOSING) * self.riser / self.tread
    }

    /// The walking surface under `u`: 0 before the flight, the rise past the run, else the highest
    /// tread top over `u`.
    pub fn surface_v(&self, u: f64) -> f64 {
        if u < -NOSING {
            return 0.0;
        }
        if u >= self.run {
            return self.rise;
        }
        let mut best = 0.0f64;
        for k in 1..=self.treads.min(MAX_FLIGHT_TREADS) {
            if self.nosing_u(k) <= u && u <= k as f64 * self.tread {
                best = best.max(k as f64 * self.riser);
            }
        }
        best
    }
}

impl Default for FlightLine {
    fn default() -> Self {
        Self { origin: Vec2::ZERO, dir: Vec2::new(1.0, 0.0), base: 0.0, riser: 0.16875, tread: 0.254, treads: 15, run: 3.81, rise: 2.7, turn: 0.0 }
    }
}

/// A whole flight: the line plus width and underside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flight {
    /// The line part.
    pub line: FlightLine,
    /// Flight width.
    pub width: f64,
    /// Depth of the underside below the nosing line.
    pub underside: f64,
}

impl Flight {
    /// The one flight `s` would be without a turn, standing on a from-level at elevation `base`;
    /// `None` for a stair that cannot be built (non-finite or non-positive numbers).
    pub fn new(s: &Stair, base: f64) -> Option<Flight> {
        let ok = s.start.is_finite()
            && s.direction.is_finite()
            && s.width.is_finite()
            && s.width > 0.0
            && s.riser_height.is_finite()
            && s.riser_height > 0.0
            && s.tread_depth.is_finite()
            && s.tread_depth > 0.0
            && s.rise.is_finite()
            && s.rise > 0.0
            && s.run.is_finite()
            && s.run >= 0.0
            && base.is_finite()
            && s.turn_radius.is_finite()
            && (s.turn_radius == 0.0 || s.turn_radius.abs() > s.width / 2.0);
        if !ok {
            return None;
        }
        let treads = (1..=s.treads.min(MAX_FLIGHT_TREADS)).take_while(|k| (*k as f64 - 1.0) * s.tread_depth < s.run - 1e-9).count();
        if treads < 1 {
            return None;
        }
        let underside =
            if s.underside.is_finite() && (MIN_UNDERSIDE..=MAX_UNDERSIDE).contains(&s.underside) { s.underside } else { DEFAULT_UNDERSIDE };
        let line = FlightLine {
            origin: s.start,
            dir: Vec2::new(s.direction.cos(), s.direction.sin()),
            base,
            riser: s.riser_height,
            tread: s.tread_depth,
            treads,
            run: s.run,
            rise: s.rise,
            turn: s.turn_radius,
        };
        Some(Flight { line, width: s.width, underside })
    }

    /// The underside at `u`.
    pub fn underside_v(&self, u: f64) -> f64 {
        self.line.nosing_v(u) - self.underside
    }

    /// Plan footprint, CCW: `u` in `[-NOSING, run]`, `t` in `[-width/2, width/2]`.
    pub fn footprint(&self) -> Vec<Vec2> {
        let h = self.width / 2.0;
        let mut ring = self.line.line(-NOSING, -h, self.line.run, -h);
        ring.extend(self.line.line(self.line.run, h, -NOSING, h));
        ring
    }

    /// See [`FlightLine::left`].
    pub fn left(&self) -> Vec2 {
        self.line.left()
    }
    /// See [`FlightLine::at`].
    pub fn at(&self, u: f64, t: f64) -> Vec2 {
        self.line.at(u, t)
    }
    /// See [`FlightLine::local`].
    pub fn local(&self, p: Vec2) -> (f64, f64) {
        self.line.local(p)
    }
    /// See [`FlightLine::nosing_u`].
    pub fn nosing_u(&self, k: usize) -> f64 {
        self.line.nosing_u(k)
    }
    /// See [`FlightLine::nosing_v`].
    pub fn nosing_v(&self, u: f64) -> f64 {
        self.line.nosing_v(u)
    }
    /// See [`FlightLine::surface_v`].
    pub fn surface_v(&self, u: f64) -> f64 {
        self.line.surface_v(u)
    }
}

/// Which sides of each flight of `s` lie against a wall: `[left (+t), right (-t)]`, in climbing
/// order; empty for a stair that cannot be built.
pub fn sides_against_walls(model: &ArchModel, s: &Stair) -> Vec<[bool; 2]> {
    let parts = crate::stair_layout::stair_parts(model, s);
    parts.iter().flat_map(|p| &p.flights).map(|f| flight_against_walls(model, s, f)).collect()
}

fn flight_against_walls(model: &ArchModel, s: &Stair, f: &Flight) -> [bool; 2] {
    let level = model.level(s.from_level);
    let h = f.width / 2.0;
    let mut out = [false, false];
    // No straight face runs alongside an arc; curved walls are not matched yet.
    if f.line.is_curved() {
        return out;
    }
    for w in &model.walls {
        if w.divider {
            continue;
        }
        let on_level = w.base_level == s.from_level || level.is_some_and(|l: &Level| w.spans_level(l, &model.levels));
        if !on_level {
            continue;
        }
        let Some(faces) = crate::join::face_lines(w) else { continue };
        for (a, b) in faces {
            let d = b - a;
            let len = d.len();
            if !(len.is_finite() && len > 1e-9) {
                continue;
            }
            // Parallel to the flight within 1e-3 rad.
            if d.cross(f.line.dir).abs() / len > 1e-3 {
                continue;
            }
            let (ua, ta) = f.local(a);
            let (ub, tb) = f.local(b);
            let overlap = ua.max(ub).min(f.line.run) - ua.min(ub).max(-NOSING);
            // At least half of the shorter of the face and the flight must run alongside.
            if overlap < len.min(f.line.run + NOSING) / 2.0 {
                continue;
            }
            for (i, side) in [h, -h].into_iter().enumerate() {
                if (ta - side).abs() <= AGAINST_TOL && (tb - side).abs() <= AGAINST_TOL {
                    if let Some(slot) = out.get_mut(i) {
                        *slot = true;
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::Wall;

    fn stair() -> Stair {
        Stair {
            start: Vec2::new(2.0, 1.0),
            direction: 0.0,
            width: 1.0,
            from_level: 0,
            to_level: 1,
            rise: 2.7,
            risers: 16,
            riser_height: 0.16875,
            tread_depth: 0.254,
            treads: 15,
            run: 3.81,
            ..Stair::default()
        }
    }

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        m.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        m
    }

    #[test]
    fn flight_numbers_match_the_brief() {
        let f = Flight::new(&stair(), 0.0).unwrap();
        assert_eq!(f.line.treads, 15);
        assert!((f.line.nosing_v(2.0) - 1.5141).abs() < 1e-4, "{}", f.line.nosing_v(2.0));
        assert!((f.line.nosing_u(1) + NOSING).abs() < 1e-12);
        assert!((f.underside - 0.3).abs() < 1e-12);
        assert!((f.underside_v(2.0) - 1.2141).abs() < 1e-4);
        let fp = f.footprint();
        assert!((fp[0].x - 1.975).abs() < 1e-9 && (fp[0].y - 0.5).abs() < 1e-9);
        assert!((fp[2].x - 5.81).abs() < 1e-9 && (fp[2].y - 1.5).abs() < 1e-9);
    }

    #[test]
    fn surface_v_steps() {
        let l = Flight::new(&stair(), 0.0).unwrap().line;
        assert_eq!(l.surface_v(-0.1), 0.0);
        assert_eq!(l.surface_v(l.run), l.rise);
        assert!((l.surface_v(0.1) - 0.16875).abs() < 1e-12);
        assert!((l.surface_v(0.3) - 2.0 * 0.16875).abs() < 1e-12);
        assert!((l.surface_v(0.254) - 2.0 * 0.16875).abs() < 1e-12);
        assert!((l.surface_v(0.5) - 3.0 * 0.16875).abs() < 1e-12);
    }

    #[test]
    fn local_and_at_round_trip() {
        let mut s = stair();
        s.direction = 0.7;
        let l = Flight::new(&s, 1.0).unwrap().line;
        let p = l.at(1.3, -0.4);
        let (u, t) = l.local(p);
        assert!((u - 1.3).abs() < 1e-12 && (t + 0.4).abs() < 1e-12);
        assert_eq!(l.base, 1.0);
    }

    #[test]
    fn a_curved_flight_maps_there_and_back_either_way_over_a_long_sweep() {
        for turn in [1.0, -1.0] {
            let l = Flight::new(&Stair { turn_radius: turn, run: 5.5, ..stair() }, 0.0).unwrap().line;
            for (u, t) in [(0.0, 0.4), (2.75, 0.0), (5.4, -0.4)] {
                let (u2, t2) = l.local(l.at(u, t));
                assert!((u - u2).abs() < 1e-9 && (t - t2).abs() < 1e-9, "{turn} {u} {t}: {u2} {t2}");
            }
        }
    }

    #[test]
    fn treads_in_run_respects_run() {
        let mut s = stair();
        s.run = 0.254 * 3.0;
        assert_eq!(Flight::new(&s, 0.0).unwrap().line.treads, 3);
        s.run = 0.0;
        assert!(Flight::new(&s, 0.0).is_none());
        s.run = 3.81;
        s.treads = 100_000;
        assert!(Flight::new(&s, 0.0).unwrap().line.treads <= MAX_FLIGHT_TREADS);
    }

    #[test]
    fn flight_refuses_nan_zero_and_huge() {
        let base = stair();
        let edits: [fn(&mut Stair); 8] = [
            |s| s.start = Vec2::new(f64::NAN, 0.0),
            |s| s.direction = f64::INFINITY,
            |s| s.width = 0.0,
            |s| s.riser_height = f64::NAN,
            |s| s.tread_depth = 0.0,
            |s| s.rise = -1.0,
            |s| s.run = f64::NAN,
            |s| s.treads = 0,
        ];
        for f in edits {
            let mut s = base.clone();
            f(&mut s);
            assert!(Flight::new(&s, 0.0).is_none());
        }
        assert!(Flight::new(&base, f64::NAN).is_none());
        let mut s = base.clone();
        s.width = 1e300;
        s.run = 1e300;
        s.tread_depth = 1e300;
        let _ = Flight::new(&s, 0.0).map(|f| (f.footprint(), f.line.surface_v(1.0)));
        let mut s = base;
        s.underside = f64::NAN;
        assert_eq!(Flight::new(&s, 0.0).unwrap().underside, DEFAULT_UNDERSIDE);
    }

    #[test]
    fn sides_against_walls() {
        let m = house();
        let mut s = stair();
        s.start = Vec2::new(2.0, 0.6);
        assert_eq!(super::sides_against_walls(&m, &s), [[false, true]]);
        s.start = Vec2::new(2.0, 1.0);
        assert_eq!(super::sides_against_walls(&m, &s), [[false, false]]);
        s.width = f64::NAN;
        assert!(super::sides_against_walls(&m, &s).is_empty());
    }

    #[test]
    fn each_flight_of_a_turned_stair_is_against_its_own_wall() {
        use cadcraft_doc::arch::StairShape;
        // Up along the south wall, then along the east one: 7 treads and the landing end at x = 9.9.
        let start = Vec2::new(9.9 - 1.0 - 7.0 * 0.254, 0.6);
        let s = Stair { start, shape: StairShape::L, ..stair() };
        assert_eq!(super::sides_against_walls(&house(), &s), [[false, true], [false, true]]);
        let s = Stair { shape: StairShape::U, ..s };
        assert_eq!(super::sides_against_walls(&house(), &s), [[false, true], [false, false]]);
    }

    #[test]
    fn surface_v_at_tread_overlap() {
        // At the overlap between two treads (due to nosing), the higher tread wins.
        let l = Flight::new(&stair(), 0.0).unwrap().line;
        // Tread 1 spans u in [-NOSING, tread], tread 2 spans u in [tread-NOSING, 2*tread].
        // At u = tread - NOSING/2, both cover it; tread 2 is higher.
        let u = l.tread - NOSING / 2.0;
        assert!((l.surface_v(u) - 2.0 * l.riser).abs() < 1e-12);
        // At u = -NOSING/2, only tread 1 covers it.
        assert!((l.surface_v(-NOSING / 2.0) - l.riser).abs() < 1e-12);
    }

    #[test]
    fn single_tread_flight() {
        let mut s = stair();
        s.treads = 1;
        s.risers = 2;
        s.run = 0.254;
        let f = Flight::new(&s, 0.0).unwrap();
        assert_eq!(f.line.treads, 1);
        assert!((f.line.nosing_v(0.1) - (s.riser_height + (0.1 + NOSING) * s.riser_height / s.tread_depth)).abs() < 1e-9);
        assert!((f.line.surface_v(0.1) - s.riser_height).abs() < 1e-12);
        assert!((f.line.surface_v(0.3) - s.rise).abs() < 1e-12);
    }

    #[test]
    fn nosing_v_at_zero_and_run() {
        let l = Flight::new(&stair(), 0.0).unwrap().line;
        // At u = 0 (the start line), the nosing line is at rh + NOSING * rh / td.
        assert!((l.nosing_v(0.0) - (l.riser + NOSING * l.riser / l.tread)).abs() < 1e-12);
        // At u = run, the nosing line is at the top (rise).
        let v = l.nosing_v(l.run);
        assert!(v >= l.rise - 1e-9);
    }
}
