//! The outlines floors are framed in: rings drawn in to the timber round them, joined and cut, and what is free in
//! them along a line.

use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::region::interior_point;
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

use crate::join::polygon_area;

/// Edges that turn by less than this go on in one another, as the sine of the angle.
const STRAIGHT: f64 = 0.02;
/// Points this near are one (m).
const SAME: f64 = 1e-6;
/// A strip is this much narrower than its board on both sides, so that what lies along it is beside it (m).
const BESIDE: f64 = 1e-5;
/// The longest a mitred end gets, by the thickness of the board.
const LONGEST_MITRE: f64 = 4.0;

/// What stands along an edge of a floor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::frame) enum Along {
    /// Nothing: what is framed beside it.
    #[default]
    Nothing,
    /// A rim.
    Rim,
    /// A board on the inner face of a wall that goes on up.
    Ledger,
    /// The double boards round a hole.
    Header,
}

/// An edge of a floor, the floor on its left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Edge {
    pub a: Vec2,
    pub b: Vec2,
    pub along: Along,
    /// Whether joists that end there rest on something.
    pub held: bool,
}

impl Edge {
    pub fn new((a, b): (Vec2, Vec2), along: Along, held: bool) -> Edge {
        Edge { a, b, along, held }
    }
}

/// The edges of `ring`, each from its corner to the next.
pub(super) fn sides(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// `ring` (counter-clockwise) with its edge `i` drawn in by `by[i]`, or out where that is below zero; beside every
/// corner the edge that starts there, `None` for a step between two edges in one line. `None` when nothing is left.
pub(super) fn inset(ring: &[Vec2], by: &[f64]) -> Option<Vec<(Vec2, Option<usize>)>> {
    let n = ring.len();
    if n < 3 || by.len() != n || !by.iter().all(|d| d.is_finite()) || !ring.iter().all(|p| p.is_finite()) {
        return None;
    }
    let line = |i: usize| {
        let (a, b) = (ring[i % n], ring[(i + 1) % n]);
        let dir = (b - a).normalized();
        (a + dir.perp() * by[i % n], b + dir.perp() * by[i % n], dir)
    };
    let mut out: Vec<(Vec2, Option<usize>)> = Vec::with_capacity(n + 2);
    for i in 0..n {
        let ((_, end, before), (start, _, dir)) = (line(i + n - 1), line(i));
        let turn = before.cross(dir);
        if turn.abs() < STRAIGHT {
            if end.dist(start) > 1e-3 {
                out.push((end, None));
            }
            out.push((start, Some(i)));
        } else {
            out.push((end + before * ((start - end).cross(dir) / turn), Some(i)));
        }
    }
    out.dedup_by(|b, a| a.0.dist(b.0) < SAME);
    let points: Vec<Vec2> = out.iter().map(|p| p.0).collect();
    (crate::poly::is_simple(&points) && polygon_area(&points) > 0.0).then_some(out)
}

/// A piece of floor: its outline counter-clockwise, then its holes clockwise.
pub(super) type Rings = Vec<Vec<Vec2>>;

fn turned(mut ring: Vec<Vec2>, left: bool) -> Vec<Vec2> {
    if (polygon_area(&ring) > 0.0) != left {
        ring.reverse();
    }
    ring
}

/// `a` and `b` joined, cut out of one another or what they have in common, piece by piece; `None` where that fails.
pub(super) fn combined(a: &[Vec<Vec2>], b: &[Vec<Vec2>], op: BoolOp) -> Option<Vec<Rings>> {
    let line = |rings: &[Vec<Vec2>]| rings.iter().map(|r| Polyline::from_points(r, true)).collect::<Vec<_>>();
    let loops = boolean_regions(&line(a), &line(b), op).ok()?;
    let mut rings: Vec<Vec<Vec2>> = Vec::new();
    for l in loops {
        let mut ring: Vec<Vec2> = l.vertices.iter().map(|v| v.p).collect();
        ring.dedup_by(|p, q| p.dist(*q) < SAME);
        while ring.len() > 1 && ring[0].dist(ring[ring.len() - 1]) < SAME {
            ring.pop();
        }
        if ring.len() >= 3 && polygon_area(&ring).abs() > 1e-4 {
            rings.push(ring);
        }
    }
    let at: Vec<Option<Vec2>> = rings.iter().map(|r| interior_point(r)).collect();
    let size = |i: &usize| polygon_area(&rings[*i]).abs();
    // The middle of a ring can lie in one of its own holes: only a larger ring is round it.
    let around = |k: usize| {
        let holds = |i: &usize| size(i) > size(&k) && at[k].is_some_and(|p| point_in_polygon(&rings[*i], p));
        (0..rings.len()).filter(|i| *i != k && holds(i)).collect::<Vec<usize>>()
    };
    // A ring in an even number of others is the outline of a piece.
    let outer: Vec<bool> = (0..rings.len()).map(|k| around(k).len() % 2 == 0).collect();
    let mut out: Vec<(usize, Rings)> = Vec::new();
    for k in (0..rings.len()).filter(|k| outer[*k]) {
        out.push((k, vec![turned(rings[k].clone(), true)]));
    }
    for k in (0..rings.len()).filter(|k| !outer[*k]) {
        let within = around(k).into_iter().filter(|i| outer[*i]).min_by(|p, q| size(p).total_cmp(&size(q)));
        if let Some(piece) = within.and_then(|i| out.iter_mut().find(|(o, _)| *o == i)) {
            piece.1.push(turned(rings[k].clone(), false));
        }
    }
    Some(out.into_iter().map(|(_, rings)| rings).collect())
}

/// A board that lies along an edge, as deep into the floor as `deep`; 0 where there is none.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Band {
    pub a: Vec2,
    pub b: Vec2,
    pub deep: f64,
    /// At a square corner the board with the higher rank runs through.
    pub rank: u8,
}

impl Band {
    pub fn new((a, b): (Vec2, Vec2), deep: f64, rank: u8) -> Band {
        Band { a, b, deep, rank }
    }

    fn dir(&self) -> Vec2 {
        (self.b - self.a).normalized()
    }

    /// Whether this one runs through at a corner with `other`: the same whichever way they are gone round.
    fn first(&self, other: &Band) -> bool {
        let (p, q) = (self.a.mid(self.b), other.a.mid(other.b));
        other.rank.cmp(&self.rank).then(p.x.total_cmp(&q.x)).then(p.y.total_cmp(&q.y)).is_lt()
    }

    /// How far short of its corner with `other` it ends: at its outer side, and how much more for each metre inwards.
    fn short(&self, other: &Band, at_end: bool) -> (f64, f64) {
        let (before, after) = if at_end { (self.dir(), other.dir()) } else { (other.dir(), self.dir()) };
        let (turn, on) = (before.cross(after), before.dot(after));
        if turn.abs() < STRAIGHT {
            return (0.0, 0.0);
        }
        if on.abs() < STRAIGHT {
            let first = self.first(other);
            let by = if turn > 0.0 && !first {
                other.deep
            } else if turn < 0.0 && first {
                -other.deep
            } else {
                0.0
            };
            return (by, 0.0);
        }
        let more = (other.deep - self.deep * on) / turn / self.deep;
        (0.0, if more.abs() <= LONGEST_MITRE { more } else { 0.0 })
    }
}

/// The board of the edge `k` of the closed ring `bands` between `from` and `to` into the floor.
pub(super) fn along_edge(bands: &[Band], k: usize, (from, to): (f64, f64)) -> Option<Vec<Vec2>> {
    let n = bands.len();
    let me = bands.get(k).filter(|b| b.deep > 0.0)?;
    let (dir, len) = (me.dir(), me.a.dist(me.b));
    let (start, end) = (me.short(&bands[(k + n - 1) % n], false), me.short(&bands[(k + 1) % n], true));
    let at = |u: f64, t: f64| me.a + dir * u + dir.perp() * t;
    let ends = |t: f64| (start.0 + start.1 * t, len - end.0 - end.1 * t);
    let ((a, b), (c, d)) = (ends(from), ends(to));
    (b - a > SAME && d - c > SAME && (b - a).max(d - c) > 0.03).then(|| vec![at(a, from), at(b, from), at(d, to), at(c, to)])
}

/// The stretch along `d` of what `shape` has between `lo` and `hi` across it.
fn stretch(shape: &[Vec2], d: Vec2, (lo, hi): (f64, f64)) -> Option<(f64, f64)> {
    let n = d.perp();
    let mut out = (f64::INFINITY, f64::NEG_INFINITY);
    let mut add = |u: f64| out = (out.0.min(u), out.1.max(u));
    for (p, q) in sides(shape) {
        let (s, t) = (p.dot(n), q.dot(n));
        if s.max(t) <= lo || s.min(t) >= hi {
            continue;
        }
        for (end, at) in [(p, s), (q, t)] {
            if at >= lo && at <= hi {
                add(end.dot(d));
            }
        }
        for edge in [lo, hi] {
            if (s > edge) != (t > edge) {
                add(p.lerp(q, (edge - s) / (t - s)).dot(d));
            }
        }
    }
    (out.0 <= out.1).then_some(out)
}

/// What is free along a line in a floor, and whether a joist rests on something at both its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gap {
    pub from: f64,
    pub to: f64,
    pub held: [bool; 2],
}

/// A floor while it is laid out: its edges, and what stands in it already.
#[derive(Clone, Debug, Default)]
pub(super) struct Plan {
    pub edges: Vec<Edge>,
    pub taken: Vec<(Vec<Vec2>, bool)>,
}

impl Plan {
    /// A floor with nothing in it, inside the closed ring `edges`.
    pub fn of(edges: impl Iterator<Item = (Vec2, Vec2)>) -> Plan {
        Plan { edges: edges.map(|e| Edge::new(e, Along::Nothing, false)).collect(), ..Default::default() }
    }

    /// Whether `p` is in the floor.
    pub fn contains(&self, p: Vec2) -> bool {
        let over = |e: &&Edge| (e.a.y > p.y) != (e.b.y > p.y) && p.x < (e.b.x - e.a.x) * (p.y - e.a.y) / (e.b.y - e.a.y) + e.a.x;
        self.edges.iter().filter(over).count() % 2 == 1
    }

    /// What is free of the strip along `d` from `across.0` to `across.1` left of the origin.
    pub fn gaps(&self, d: Vec2, across: (f64, f64)) -> Vec<Gap> {
        self.free(d, across, &[])
    }

    /// The same beside the shapes `more` too.
    pub fn free(&self, d: Vec2, across: (f64, f64), more: &[&[Vec2]]) -> Vec<Gap> {
        let strip = (across.0 + BESIDE, across.1 - BESIDE);
        let mid = d.perp() * ((across.0 + across.1) / 2.0);
        let mut taken: Vec<(f64, f64, bool)> = Vec::new();
        for e in &self.edges {
            taken.extend(stretch(&[e.a, e.b], d, strip).map(|(a, b)| (a, b, e.held)));
        }
        for (shape, held) in &self.taken {
            taken.extend(stretch(shape, d, strip).map(|(a, b)| (a, b, *held)));
        }
        for shape in more {
            taken.extend(stretch(shape, d, strip).map(|(a, b)| (a, b, true)));
        }
        taken.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut out = Vec::new();
        let mut last: Option<(f64, bool)> = None;
        for (a, b, held) in taken {
            if let Some((to, before)) = last
                && a - to > 1e-3
                && self.contains(mid + d * ((a + to) / 2.0))
            {
                out.push(Gap { from: to, to: a, held: [before, held] });
            }
            // Two that end at one place: it rests on something when one of them holds it.
            last = match last {
                Some((to, before)) if (to - b).abs() < SAME => Some((to.max(b), before || held)),
                Some((to, before)) if to > b => Some((to, before)),
                _ => Some((b, held)),
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, w: f64, h: f64) -> Vec<Vec2> {
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| Vec2::new(x, y)).to_vec()
    }

    #[test]
    fn a_ring_is_drawn_in_edge_by_edge_with_a_step_between_two_in_one_line() {
        let ring = [(0.0, 0.0), (4.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        let out = inset(&ring, &[0.1, 0.3, 0.1, 0.1, 0.1]).expect("a ring");
        let at: Vec<(f64, f64)> = out.iter().map(|(p, _)| ((p.x * 1e3).round() / 1e3, (p.y * 1e3).round() / 1e3)).collect();
        assert_eq!(at, [(0.1, 0.1), (4.0, 0.1), (4.0, 0.3), (7.9, 0.3), (7.9, 5.9), (0.1, 5.9)]);
        assert_eq!(out.iter().map(|p| p.1).collect::<Vec<_>>(), [Some(0), None, Some(1), Some(2), Some(3), Some(4)]);
        assert!(inset(&ring, &[4.0; 5]).is_none() && inset(&ring, &[f64::NAN; 5]).is_none() && inset(&ring[..2], &[0.0; 2]).is_none());
    }

    #[test]
    fn a_hole_and_a_cut_leave_pieces_with_their_holes() {
        let floor = [square(0.0, 0.0, 10.0, 6.0)];
        let with_hole = combined(&floor, &[square(2.0, 2.0, 1.0, 1.0)], BoolOp::Subtract).expect("cut");
        assert_eq!((with_hole.len(), with_hole[0].len()), (1, 2));
        assert!(polygon_area(&with_hole[0][0]) > 0.0 && polygon_area(&with_hole[0][1]) < 0.0);
        let halves = combined(&floor, &[square(4.0, -1.0, 1.0, 8.0)], BoolOp::Subtract).expect("cut");
        assert_eq!(halves.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
    }

    #[test]
    fn a_strip_ends_at_what_stands_in_it_and_is_beside_what_touches_it() {
        let edges = |ring: Vec<Vec2>| sides(&ring).map(|(a, b)| Edge { a, b, held: true, ..Default::default() }).collect::<Vec<_>>();
        let mut plan = Plan { edges: edges(square(0.0, 0.0, 10.0, 6.0)), ..Default::default() };
        plan.taken.push((square(4.0, 1.0, 0.5, 1.0), false));
        let found = |plan: &Plan, a: f64, b: f64| plan.gaps(Vec2::X, (a, b)).iter().map(|g| (g.from, g.to, g.held)).collect::<Vec<_>>();
        assert_eq!(found(&plan, 1.2, 1.3), [(0.0, 4.0, [true, false]), (4.5, 10.0, [false, true])]);
        assert_eq!(found(&plan, 2.0, 2.1), [(0.0, 10.0, [true, true])]);
        assert!(found(&plan, 5.95, 6.05).is_empty(), "half outside");
    }
}
