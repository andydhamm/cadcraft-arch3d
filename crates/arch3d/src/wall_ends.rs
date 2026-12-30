//! Where a wall ends at its corners. A wall's profile is drawn along its centre line, from end point to end point;
//! where it meets another wall its two faces end at different places, on the mitre of the corner or on the face of
//! the wall it runs into.

use cadcraft_arch::join::WallShape;
use cadcraft_geom::Vec2;

/// How near an end of the profile a vertex is at it (metres; the vertices are single precision).
const AT: f64 = 1e-5;

/// How far along the wall each face starts and ends: `(right face, left face)`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ends {
    start: (f64, f64),
    end: (f64, f64),
    half: f64,
    len: f64,
}

impl Ends {
    /// The ends of the solved ring of a straight wall; `None` for a ring that is not one.
    pub(crate) fn of(shape: &WallShape) -> Option<Ends> {
        let [right_start, right_end, left_end, left_start] = shape.polygon.as_slice() else { return None };
        let (a, b) = shape.centre;
        let dir = (b - a).normalized();
        let along = |p: &Vec2| (*p - a).dot(dir);
        let half = (*left_start - a).cross(dir).abs();
        let ends = Ends { start: (along(right_start), along(left_start)), end: (along(right_end), along(left_end)), half, len: a.dist(b) };
        // The right face lies right of the centre line, and both run forwards.
        let sound = (*right_start - a).dot(dir.perp()) < 0.0 && ends.start.0 < ends.end.0 && ends.start.1 < ends.end.1;
        (half > 1e-9 && sound && [ends.start.0, ends.start.1, ends.end.0, ends.end.1].iter().all(|v| v.is_finite())).then_some(ends)
    }

    /// Where the wall starts and ends `off` left of its centre line.
    pub(crate) fn at(&self, off: f64) -> (f64, f64) {
        let f = (off / self.half + 1.0) / 2.0;
        let mix = |(r, l): (f64, f64)| r + (l - r) * f;
        (mix(self.start), mix(self.end))
    }

    /// The ends of a wall as thick as this one, `left` left of it in the same corners.
    pub(crate) fn beside(self, left: f64) -> Ends {
        let ((right_start, right_end), (left_start, left_end)) = (self.at(left - self.half), self.at(left + self.half));
        Ends { start: (right_start, left_start), end: (right_end, left_end), ..self }
    }

    /// `u`, a place along the profile, `off` left of the centre line: the profile's ends go to the wall's, and what
    /// would lie past them is held there.
    fn moved(&self, u: f64, off: f64) -> f64 {
        let (start, end) = self.at(off);
        if u < AT {
            start
        } else if u > self.len - AT {
            end
        } else {
            u.max(start).min(end)
        }
    }
}

/// The top of a profile's `outer` ring, carried on past its ends.
pub(crate) struct Top<'a> {
    outer: &'a [Vec2],
    span: (f64, f64),
}

impl Top<'_> {
    pub(crate) fn of(outer: &[Vec2]) -> Top<'_> {
        let span = outer.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.x), hi.max(p.x)));
        Top { outer, span }
    }

    /// The highest point of the ring over `u`, inside its span.
    fn inside(&self, u: f64) -> f64 {
        let edges = self.outer.iter().zip(self.outer.iter().cycle().skip(1));
        let over = edges.filter(|(a, b)| (a.x - b.x).abs() > 1e-12 && a.x.min(b.x) <= u && u <= a.x.max(b.x));
        over.map(|(a, b)| a.y + (b.y - a.y) * (u - a.x) / (b.x - a.x)).fold(f64::NEG_INFINITY, f64::max)
    }

    fn at(&self, u: f64) -> f64 {
        let (lo, hi) = self.span;
        let step = ((hi - lo) / 4.0).min(1e-3);
        if u > lo + step && u < hi - step {
            return self.inside(u);
        }
        // Along the last stretch of the top, from two places just inside it.
        let (near, far) = if u < (lo + hi) / 2.0 { (lo + step, lo + 2.0 * step) } else { (hi - step, hi - 2.0 * step) };
        let (a, b) = (self.inside(near), self.inside(far));
        a + (b - a) * (u - near) / (far - near)
    }
}

/// The profile point `(u, v)`, `off` left of the centre line, on a wall with these `ends`: a point of the top stays on
/// the slope of the top.
pub(crate) fn place(ends: Option<&Ends>, top: &Top<'_>, (u, v): (f64, f64), off: f64) -> (f64, f64) {
    let Some(ends) = ends else { return (u, v) };
    let to = ends.moved(u, off);
    if (to - u).abs() < 1e-9 {
        return (u, v);
    }
    if (top.at(u) - v).abs() < 1e-4 { (to, top.at(to)) } else { (to, v) }
}
