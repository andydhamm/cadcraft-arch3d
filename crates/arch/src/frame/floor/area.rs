//! The outlines floors are framed in: rings drawn in to the timber round them, joined and cut, and what is free in
//! them along a line.

use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::region::interior_point;
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

use crate::join::polygon_area;

/// Edges that turn by less than this go on in one another, as the sine of the angle.
pub(in crate::frame) const STRAIGHT: f64 = 0.02;
/// Edges that turn by less than this meet far from their corner when one of them is moved further than the other, as a
/// sine, and how far away is too far, by the length of the shorter one.
const SLIGHT: f64 = 0.3;
const FAR_AWAY: f64 = 0.4;
/// Points this near are one (m).
const SAME: f64 = 1e-6;
/// A strip is this much narrower than its board on both sides, so that what lies along it is beside it (m).
const BESIDE: f64 = 1e-5;
/// The longest a mitred end gets, by the thickness of the board.
const LONGEST_MITRE: f64 = 4.0;
const LONGEST_TAPER: f64 = 20.0;
/// The widest slot left between two sides of a room that go out to one wall, and how far they go into one another (m).
const SLOT: f64 = 0.05;
const MEETS: f64 = 5e-4;
/// The longest edge that only cuts a corner off (m).
const CUT_OFF: f64 = 0.1;
/// The shortest edge with a board along it (m).
const LEAST_EDGE: f64 = 0.03;
/// The shortest board (m).
pub(in crate::frame) const SHORTEST: f64 = 0.05;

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
pub(in crate::frame) struct Edge {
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
pub(in crate::frame) fn sides(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// `ring` (counter-clockwise) with its edge `i` drawn in by `by[i]`, or out where that is below zero; beside every
/// corner the edge that starts there, `None` for a step between two edges in one line. `None` when nothing is left.
pub(in crate::frame) fn inset(ring: &[Vec2], by: &[f64]) -> Option<Vec<(Vec2, Option<usize>)>> {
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
        // Where one of the two is drawn in further and they hardly turn, their lines meet far away.
        let apart = (by[(i + n - 1) % n] - by[i]).abs();
        let short = ring[(i + n - 1) % n].dist(ring[i]).min(ring[i].dist(ring[(i + 1) % n]));
        if turn.abs() < STRAIGHT || (turn.abs() < SLIGHT && apart / turn.abs() > short * FAR_AWAY) {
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

/// `ring` (counter-clockwise) with its side `i` moved out by `out[i]`. A slot between two sides that nearly meet then,
/// round something that stands in the ring, is filled. `None` where that fails.
pub(in crate::frame) fn spread(ring: &[Vec2], out: &[f64]) -> Option<Vec<Vec2>> {
    if ring.len() < 3 || out.len() != ring.len() || !out.iter().all(|d| d.is_finite()) || !ring.iter().all(|p| p.is_finite()) {
        return None;
    }
    let by: Vec<f64> = out.iter().map(|d| -d).collect();
    let mut far = out.to_vec();
    let all: Vec<(Vec2, Vec2)> = sides(ring).collect();
    let mut slot = false;
    for (i, (a, b)) in all.iter().enumerate() {
        let dir = (*b - *a).normalized();
        for (k, (c, d)) in all.iter().enumerate().filter(|(k, _)| *k != i) {
            let apart = (*c - *a).dot(-dir.perp());
            let over = (*c - *a).dot(dir).max((*d - *a).dot(dir)).min(a.dist(*b)) - (*c - *a).dot(dir).min((*d - *a).dot(dir)).max(0.0);
            let beside = dir.cross((*d - *c).normalized()).abs() < STRAIGHT && dir.dot(*d - *c) < 0.0 && over > SAME;
            // Both of them out to one wall between them.
            if beside && apart > 0.0 && out[i] > 0.0 && out[k] > 0.0 && out[i] + out[k] > apart - SLOT {
                far[i] = far[i].max(apart / 2.0 + MEETS);
                slot = true;
            }
        }
    }
    if !slot && let Some(points) = inset(ring, &by) {
        return Some(points.into_iter().map(|p| p.0).collect());
    }
    let n = ring.len();
    let dir = |i: usize| (all[i % n].1 - all[i % n].0).normalized();
    // How much longer a side is out there than in the ring, at its corner with the other one.
    let longer = |i: usize, other: usize, turn: f64| {
        if turn < STRAIGHT {
            0.0
        } else {
            ((far[other].max(0.0) - far[i] * dir(i).dot(dir(other))) / turn).min(LONGEST_MITRE * far[i].max(far[other]))
        }
    };
    let mut pieces = vec![vec![ring.to_vec()]];
    for (i, (a, b)) in all.iter().enumerate().filter(|(i, _)| far[*i] > 0.0) {
        let (d, last, next) = (dir(i), (i + n - 1) % n, (i + 1) % n);
        let side = d.perp() * far[i];
        let from = *a - side - d * longer(i, last, dir(last).cross(d));
        let to = *b - side + d * longer(i, next, d.cross(dir(next)));
        pieces = combined(&pieces.concat(), &[vec![*a, from, to, *b]], BoolOp::Union)?;
    }
    let largest = pieces.into_iter().max_by(|a, b| polygon_area(&a[0]).abs().total_cmp(&polygon_area(&b[0]).abs()))?;
    largest.into_iter().next()
}

/// A piece of floor: its outline counter-clockwise, then its holes clockwise.
pub(in crate::frame) type Rings = Vec<Vec<Vec2>>;

fn turned(mut ring: Vec<Vec2>, left: bool) -> Vec<Vec2> {
    if (polygon_area(&ring) > 0.0) != left {
        ring.reverse();
    }
    ring
}

/// `a` and `b` joined, cut out of one another or what they have in common, piece by piece; `None` where that fails.
pub(in crate::frame) fn combined(a: &[Vec<Vec2>], b: &[Vec<Vec2>], op: BoolOp) -> Option<Vec<Rings>> {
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

/// `pieces` without `hole`; where its edges are too near others to be cut it is taken a little larger. `None` where that
/// fails too.
pub(in crate::frame) fn without(pieces: Vec<Rings>, hole: &[Vec2]) -> Option<Vec<Rings>> {
    let cut = |piece: &Rings| {
        let whole = std::iter::once(Some(hole.to_vec())).chain([1e-3, 3e-3].map(|by| spread(hole, &vec![by; hole.len()])));
        whole.flatten().find_map(|h| combined(piece, &[h], BoolOp::Subtract))
    };
    pieces.iter().map(cut).collect::<Option<Vec<_>>>().map(|p| p.concat())
}

/// A board that lies along an edge, as deep into the floor as `deep`; 0 where there is none.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::frame) struct Band {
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
        // Along a corner cut off by a hand's width, or beside an edge too short for a board, it ends square.
        let short = other.a.dist(other.b);
        if turn.abs() < STRAIGHT || short < LEAST_EDGE || (other.deep == 0.0 && short < CUT_OFF) {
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
        // Beside an edge without a board, that of the next piece of floor, it is cut along that one.
        let most = if other.deep == 0.0 { LONGEST_TAPER } else { LONGEST_MITRE };
        (0.0, if more.abs() <= most { more } else { 0.0 })
    }
}

/// The board of the edge `k` of the closed ring `bands` between `from` and `to` into the floor.
pub(in crate::frame) fn along_edge(bands: &[Band], k: usize, (from, to): (f64, f64)) -> Option<Vec<Vec2>> {
    let n = bands.len();
    let me = bands.get(k).filter(|b| b.deep > 0.0)?;
    let (dir, len) = (me.dir(), me.a.dist(me.b));
    let (start, end) = (me.short(&bands[(k + n - 1) % n], false), me.short(&bands[(k + 1) % n], true));
    let at = |u: f64, t: f64| me.a + dir * u + dir.perp() * t;
    let ends = |t: f64| (start.0 + start.1 * t, len - end.0 - end.1 * t);
    let ((a, b), (c, d)) = (ends(from), ends(to));
    (b - a > SAME && d - c > SAME && (b - a).max(d - c) > LEAST_EDGE).then(|| vec![at(a, from), at(b, from), at(d, to), at(c, to)])
}

/// The stretch along `d` of what the lines `shape` have between `lo` and `hi` across it.
fn stretch(shape: impl Iterator<Item = (Vec2, Vec2)>, d: Vec2, (lo, hi): (f64, f64)) -> Option<(f64, f64)> {
    let n = d.perp();
    let mut out = (f64::INFINITY, f64::NEG_INFINITY);
    let mut add = |u: f64| out = (out.0.min(u), out.1.max(u));
    for (p, q) in shape {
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
pub(in crate::frame) struct Gap {
    pub from: f64,
    pub to: f64,
    pub held: [bool; 2],
}

impl Gap {
    pub fn new(from: f64, to: f64, held: [bool; 2]) -> Gap {
        Gap { from, to, held }
    }
}

/// A floor while it is laid out: its edges, and what stands in it already.
#[derive(Clone, Debug, Default)]
pub(in crate::frame) struct Plan {
    pub edges: Vec<Edge>,
    pub taken: Vec<(Vec<Vec2>, bool)>,
    /// What a board that is moved to lap beside another one must not run into.
    pub avoid: Vec<Vec<Vec2>>,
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

    /// What is left of the board `ring` beside everything that stands in the floor.
    pub fn parts_of(&self, ring: &[Vec2]) -> Vec<Vec<Vec2>> {
        let [a, b, c, e] = ring else { return Vec::new() };
        let d = (*b - *a).normalized();
        let (s, t) = (a.dot(d.perp()).min(c.dot(d.perp())), a.dot(d.perp()).max(c.dot(d.perp())));
        let (from, to) = (a.dot(d).max(e.dot(d)), b.dot(d).min(c.dot(d)));
        let at = |u: f64, v: f64| d * u + d.perp() * v;
        let left = self.gaps(d, (s, t)).into_iter().map(|g| (g.from.max(from), g.to.min(to))).filter(|(u, v)| v - u > SHORTEST);
        left.map(|(u, v)| vec![at(u, s), at(v, s), at(v, t), at(u, t)]).collect()
    }

    /// What is free of the strip along `d` from `across.0` to `across.1` left of the origin.
    pub fn gaps(&self, d: Vec2, across: (f64, f64)) -> Vec<Gap> {
        self.free(d, across, &[])
    }

    /// The same beside the shapes `more` too.
    pub fn free(&self, d: Vec2, across: (f64, f64), more: &[&[Vec2]]) -> Vec<Gap> {
        let strip = (across.0 + BESIDE, across.1 - BESIDE);
        let mid = d.perp() * ((across.0 + across.1) / 2.0);
        let mut taken: Vec<(f64, f64, bool)> = Vec::with_capacity(8);
        for e in &self.edges {
            taken.extend(stretch(std::iter::once((e.a, e.b)), d, strip).map(|(a, b)| (a, b, e.held)));
        }
        for (shape, held) in &self.taken {
            taken.extend(stretch(sides(shape), d, strip).map(|(a, b)| (a, b, *held)));
        }
        for shape in more {
            taken.extend(stretch(sides(shape), d, strip).map(|(a, b)| (a, b, true)));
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
    fn a_ring_is_spread_over_what_stands_in_it() {
        let ring = |points: &[(f64, f64)]| points.iter().map(|(x, y)| Vec2::new(*x, *y)).collect::<Vec<_>>();
        let area = |r: &Option<Vec<Vec2>>| polygon_area(r.as_deref().expect("a ring"));
        let plain = ring(&[(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]);
        assert!((area(&spread(&plain, &[0.1, 0.05, 0.0, 0.05])) - 8.1 * 6.1).abs() < 1e-9);
        // A partition from the front, 0.12 thick: whatever is left of the slot goes.
        let slot = ring(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (4.12, 3.0), (4.12, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]);
        for half in [0.06, 0.05, 0.07] {
            let out = spread(&slot, &[0.1, half, 0.0, half, 0.1, 0.1, 0.1, 0.1]);
            assert!((area(&out) - 8.2 * 6.2).abs() < 2e-3, "{half}: {out:?}");
        }
        // Two sides that nothing stands between stay as they are.
        let open = spread(&slot, &[0.1, 0.0, 0.0, 0.0, 0.1, 0.1, 0.1, 0.1]);
        assert!((area(&open) - (8.2 * 6.2 - 0.12 * 3.1)).abs() < 1e-6, "{open:?}");
        assert!(spread(&plain, &[f64::NAN; 4]).is_none() && spread(&plain[..2], &[0.1; 2]).is_none());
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
