//! The rafters asked for on one slope stay with that slope when an automatic roof is made again.

use cadcraft_doc::arch::{Roof, RoofPlane};
use cadcraft_geom::{Vec2, point_in_polygon};

/// How far apart the eave lines of one slope may lie before and after (m).
const SAME_LINE: f64 = 0.05;

/// A point well inside `p`.
pub fn point_in(p: &RoofPlane) -> Option<Vec2> {
    let ring = &p.ring;
    let n = ring.len();
    let edge = |q: Vec2| (0..n).map(|i| crate::poly::point_segment_dist(q, ring[i], ring[(i + 1) % n])).fold(f64::INFINITY, f64::min);
    let middle = ring.iter().fold(Vec2::ZERO, |a, q| a + *q) / n.max(1) as f64;
    let corners = (0..n).map(|i| (ring[i] + ring[(i + 1) % n] + ring[(i + 2) % n]) / 3.0);
    [middle].into_iter().chain(corners).filter(|q| point_in_polygon(ring, *q)).max_by(|a, b| edge(*a).total_cmp(&edge(*b)))
}

fn eave(p: &RoofPlane) -> (Vec2, Vec2) {
    let [x0, y0, x1, y1] = p.base_edge;
    (Vec2::new(x0, y0), Vec2::new(x1, y1))
}

/// Whether the slopes rise the same way.
fn same_way(a: &RoofPlane, b: &RoofPlane) -> bool {
    let along = |p: &RoofPlane| (eave(p).1 - eave(p).0).normalized();
    along(a).dot(along(b)) > 0.99
}

/// Whether the eaves of the slopes lie on one line and beside each other.
fn same_eave(a: &RoofPlane, b: &RoofPlane) -> bool {
    let ((a0, a1), (b0, b1)) = (eave(a), eave(b));
    let d = (a1 - a0).normalized();
    let (u0, u1) = ((b0 - a0).dot(d), (b1 - a0).dot(d));
    same_way(a, b) && d.cross(b0 - a0).abs() < SAME_LINE && u0.max(u1) > SAME_LINE && u0.min(u1) < a0.dist(a1) - SAME_LINE
}

/// Put what `now` says about single slopes, which it has from `was`, to the slopes of its own that stand over the same
/// eaves. How many had to go, their slopes being gone.
pub fn follow(was: &Roof, now: &mut Roof) -> usize {
    let Some(framing) = now.framing.as_deref_mut().filter(|f| !f.planes.is_empty()) else { return 0 };
    let mut taken = vec![false; now.planes.len()];
    let mut gone = 0;
    framing.planes.retain_mut(|own| {
        let old = was.planes.iter().find(|p| p.is_covering() && point_in_polygon(&p.ring, own.at));
        let walls_there = |w| now.planes.iter().any(|p| p.eave_wall == Some(w));
        let fits = |p: &RoofPlane| match old {
            None => point_in_polygon(&p.ring, own.at),
            Some(old) => match old.eave_wall {
                Some(w) if walls_there(w) => p.eave_wall == Some(w),
                _ => same_eave(old, p),
            },
        };
        let middle = |p: &RoofPlane| crate::poly::centre(&p.ring);
        let rank = |p: &RoofPlane| {
            let old = old.unwrap_or(p);
            (!same_way(old, p), old.part != p.part, middle(old).dist(middle(p)))
        };
        let free = now.planes.iter().enumerate().filter(|(k, p)| !taken[*k] && p.is_covering() && fits(p));
        let best = free.min_by(|(_, a), (_, b)| {
            let (a, b) = (rank(a), rank(b));
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        });
        let Some((k, at)) = best.and_then(|(k, p)| Some((k, point_in(p)?))) else {
            gone += 1;
            return false;
        };
        taken[k] = true;
        own.at = at;
        true
    });
    if *framing == Default::default() {
        now.framing = None;
    }
    gone
}
