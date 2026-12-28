//! A roof that ends at a higher storey: the outlines it is made over, and whether what came of it is whole.
//!
//! The slopes are made over an outline a little wider than the roof. Where an eave goes on in line with the wall of
//! the storey, that wall is taken further back and a short eave turns the corner, square to the first. The slope that
//! rises from it goes up along the wall of the storey and meets the first in a valley at the corner, as at any inner
//! corner of a building. Without it the slope over the eave would end upright there. What lies past the real outline
//! is then cut off.

use crate::ceiling::underside_z_of;
use crate::poly::{is_simple, ring_area};
use crate::roof::{Footprint, FootprintEdge, RoofError};
use crate::roof_parts::part_where;
use crate::roof_shape::{Shaped, clean, common, join_rings, plane_edges};
use crate::roof_storeys::{regions, untangled};
use cadcraft_doc::RoofPlane;
use cadcraft_doc::arch::PlanePart;
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

/// Two walls run on in one line when the corner between them is no further off it than this (metres): coordinates are
/// often rounded to a millimetre, and an outline has two of them at each corner.
pub(crate) const IN_LINE: f64 = 3e-3;
/// The sine of the least angle at which the eave of one distance and that of another cross at a corner. At a smaller
/// one the crossing is far off, and a short side across joins them.
const SQUARE: f64 = 0.1;
/// Lengths this close are one (metres).
const SAME: f64 = 1e-9;
/// How far the wall of a storey is taken back past the eave in line with it (metres).
const BACK: f64 = 0.1;
/// Furthest that a corner of the eaves can be from the corner of the walls, in overhangs.
const FARTHEST: f64 = 3.0;
/// Highest step between two slopes that is none (metres).
const STEP: f64 = 0.01;
/// The least length of a border that is looked at (metres).
const SHORT: f64 = 2e-3;
/// The eaves of two parts closer to one another than this have to meet (metres).
const SLIT: f64 = 0.05;
/// Outlines that have no more than this in common only touch (m²).
const SLIVER: f64 = 1e-3;

pub(crate) type Rings = Vec<Vec<Vec2>>;

/// `a` and `b`, closed rings, put together by `op`.
///
/// Rings that touch in a point can defeat it for no other reason than how their coordinates round, so it is tried
/// again with all of them turned, and then on a grid too fine to see.
pub(crate) fn combine(a: &[Vec<Vec2>], b: &[Vec<Vec2>], op: BoolOp) -> Result<Rings, RoofError> {
    let origin = a.first().and_then(|r| r.first()).copied().unwrap_or_default();
    let put = |(turn, grid): (f64, f64)| {
        let (sin, cos) = turn.sin_cos();
        let on = |v: f64| if grid > 0.0 { (v / grid).round() * grid } else { v };
        let there = |p: &Vec2| {
            let q = Vec2::new(cos, sin) * (p.x - origin.x) + Vec2::new(-sin, cos) * (p.y - origin.y);
            Vec2::new(on(q.x), on(q.y))
        };
        let back = |p: Vec2| origin + Vec2::new(cos, -sin) * p.x + Vec2::new(sin, cos) * p.y;
        let lines = |rings: &[Vec<Vec2>]| -> Vec<Polyline> {
            rings.iter().map(|r| Polyline::from_points(&r.iter().map(there).collect::<Vec<_>>(), true)).collect()
        };
        let out = boolean_regions(&lines(a), &lines(b), op).ok()?;
        let rings = out.iter().map(|l| clean(l.vertices.iter().map(|v| back(v.p)).collect()));
        let hair = |r: &Vec<Vec2>| r.is_empty() || ring_area(r) < 4.0 * grid * crate::poly::ring_perimeter(r);
        Some(rings.filter(|r| !hair(r)).collect())
    };
    if let Some(out) = [(0.0, 0.0), (0.37, 0.0), (1.1, 0.0), (0.0, 1e-7), (0.37, 1e-6)].into_iter().find_map(put) {
        return Ok(out);
    }
    // Piece by piece: what is taken off one ring after the other, and each outline by itself.
    if let (BoolOp::Subtract, [_, _, ..]) = (op, b) {
        return b.iter().try_fold(a.to_vec(), |left, ring| combine(&left, std::slice::from_ref(ring), op));
    }
    let apart = regions(a.to_vec());
    if op == BoolOp::Union || apart.len() < 2 {
        return Err(RoofError::Skeleton);
    }
    let one = |(outer, holes): (Vec<Vec2>, Rings)| combine(&std::iter::once(outer).chain(holes).collect::<Vec<_>>(), b, op);
    Ok(apart.into_iter().map(one).collect::<Result<Vec<_>, _>>()?.concat())
}

/// One side of an outline, moved outwards by `by`.
struct Side {
    edge: FootprintEdge,
    dir: Vec2,
    by: f64,
    /// The edge of the walls' outline it stems from.
    from: usize,
    /// Whether it is the short eave that turns a corner.
    turn: bool,
}

impl Side {
    /// A point on it.
    fn at(&self) -> Vec2 {
        self.edge.a - self.dir.perp() * self.by
    }
}

fn nearly_straight(d: Vec2, g: Vec2) -> bool {
    d.dot(g) > 0.0 && d.cross(g).abs() < SQUARE
}

/// An outline with its eaves at their overhangs, and where its sides come from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Spread {
    pub fp: Footprint,
    /// For every edge the one of the walls' outline that it stems from.
    pub from: Vec<usize>,
    /// Whether the edge is a short eave that turns a corner.
    pub turn: Vec<bool>,
}

impl Spread {
    /// `fp`, whose edges stem from those of the walls' outline one by one.
    pub fn plain(fp: Footprint) -> Spread {
        let n = fp.edges.len();
        Spread { from: (0..n).collect(), turn: vec![false; n], fp }
    }

    /// The edge that stems from edge `k` of the walls' outline and lies along it.
    pub fn along(&self, k: usize) -> Option<&FootprintEdge> {
        let mut own = self.fp.edges.iter().zip(&self.from).zip(&self.turn);
        own.find(|((e, f), turn)| **f == k && !e.against && !**turn).map(|((e, _), _)| e)
    }
}

/// The sides of `fp`, edge `i` moved out by `by[i]`.
fn sides(fp: &Footprint, by: &[f64]) -> Option<Vec<Side>> {
    let made = fp.edges.iter().zip(by).enumerate();
    let out: Vec<Side> = made.map(|(from, (e, by))| Side { edge: e.clone(), dir: (e.b - e.a).normalized(), by: *by, from, turn: false }).collect();
    (out.len() == fp.edges.len() && out.iter().all(|s| s.dir != Vec2::ZERO && s.by.is_finite())).then_some(out)
}

/// The outline of `sides`, each running to where it meets the next; `None` when one would run backwards or two cross.
fn laid(sides: &[Side], holes: &[Vec<Vec2>]) -> Option<Spread> {
    let mut out = Spread::default();
    let (mut corners, mut dirs): (Vec<Vec2>, Vec<Vec2>) = Default::default();
    let mut push = |corner: Vec2, dir: Vec2, edge: FootprintEdge, from: usize, turn: bool| {
        corners.push(corner);
        dirs.push(dir);
        out.fp.edges.push(edge);
        out.from.push(from);
        out.turn.push(turn);
    };
    let befores = sides.iter().cycle().skip(sides.len().checked_sub(1)?);
    for (last, s) in befores.zip(sides) {
        let corner = match (nearly_straight(last.dir, s.dir), (last.by - s.by).abs() > SAME) {
            (true, true) => {
                // A short side across.
                let wall = if s.edge.against { s.edge.wall } else { last.edge.wall };
                let from = s.edge.a - last.dir.perp() * last.by;
                push(from, s.at() - from, FootprintEdge { wall, against: true, ..s.edge.clone() }, s.from, false);
                s.at()
            }
            (true, false) => {
                let (m, n) = (last.dir.perp(), s.dir.perp());
                s.edge.a - (m + n) * (s.by / (1.0 + m.dot(n)))
            }
            _ => crossing(last, s)?,
        };
        push(corner, s.dir, s.edge.clone(), s.from, s.turn);
    }
    let ends = corners.iter().cycle().skip(1);
    for ((e, a), b) in out.fp.edges.iter_mut().zip(&corners).zip(ends) {
        (e.a, e.b) = (*a, *b);
    }
    let forwards = out.fp.edges.iter().zip(&dirs).all(|(e, d)| (e.b - e.a).dot(*d) > 0.0);
    out.fp.outer = corners;
    out.fp.holes = holes.to_vec();
    (forwards && is_simple(&out.fp.outer)).then_some(out)
}

/// Where `last` and `s` meet, if that is near the corner of the walls.
fn crossing(last: &Side, s: &Side) -> Option<Vec2> {
    let turn = last.dir.cross(s.dir);
    let corner = last.at() + last.dir * ((s.at() - last.at()).cross(s.dir) / turn);
    (turn.abs() > SAME && corner.dist(s.edge.a) <= FARTHEST * last.by.max(s.by) + IN_LINE).then_some(corner)
}

/// `fp` with every eave moved out by its distance in `by`, the edges at a higher storey staying where they are. Where
/// an eave goes on in line with such an edge, a short side across joins the two.
pub(crate) fn moved(fp: &Footprint, by: &[f64]) -> Option<Spread> {
    laid(&sides(fp, by)?, &fp.holes)
}

/// The outline that the slopes of a roof over `fp` are made over: as [`moved`], but where an eave goes on in line with
/// a wall of the storey, a short eave turns the corner and the wall lies further back. The same when there is no
/// such place.
pub(crate) fn widened(fp: &Footprint, by: &[f64]) -> Option<Spread> {
    let mut all = sides(fp, by)?;
    let n = all.len();
    let runs_on: Vec<bool> = all.iter().zip(all.iter().cycle().skip(1)).map(|(e, f)| nearly_straight(e.dir, f.dir)).collect();
    // How far each wall goes back: past the eaves in line with it, and with the walls that run on from it.
    let mut back = vec![0.0f64; n];
    let mut more = true;
    while more {
        more = false;
        for i in runs_on.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i) {
            let pair = [i, (i + 1) % n];
            let behind = pair.map(|k| all.get(k).map_or(0.0, |s| if s.edge.against { back.get(k).copied().unwrap_or(0.0) } else { s.by + BACK }));
            let far = behind.into_iter().fold(0.0, f64::max);
            for (k, s) in pair.into_iter().filter_map(|k| Some((k, all.get(k)?))).filter(|(_, s)| s.edge.against) {
                if let Some(b) = back.get_mut(k).filter(|b| **b < far) {
                    more |= s.edge.against;
                    *b = far;
                }
            }
        }
    }
    for (s, b) in all.iter_mut().zip(&back).filter(|(s, _)| s.edge.against) {
        s.by = *b;
    }
    let turned = |own: &Side, at: Vec2, dir: Vec2| Side {
        edge: FootprintEdge { a: at, b: at + dir, ..own.edge.clone() },
        dir,
        by: own.by,
        from: own.from,
        turn: true,
    };
    let mut out: Vec<Side> = Vec::with_capacity(n);
    let firsts: Vec<(FootprintEdge, Vec2)> = all.iter().map(|s| (s.edge.clone(), s.dir)).collect();
    for (i, s) in all.into_iter().enumerate() {
        let next = firsts.get((i + 1) % n)?;
        let turn = match (runs_on.get(i), s.edge.against, next.0.against) {
            (Some(true), false, true) => Some(turned(&s, next.0.a, -s.dir.perp())),
            (Some(true), true, false) => {
                let own = Side { edge: next.0.clone(), dir: next.1, by: by.get((i + 1) % n).copied()?, from: (i + 1) % n, turn: false };
                Some(turned(&own, next.0.a, next.1.perp()))
            }
            _ => None,
        };
        out.push(s);
        out.extend(turn);
    }
    laid(&out, &fp.holes)
}

/// Holes that touch the outline have to stand a little apart from it for the slopes to be made round them.
pub(crate) fn apart(fp: Footprint) -> Result<Footprint, RoofError> {
    let near = |p: &Vec2| fp.edges.iter().any(|e| crate::poly::point_segment_dist(*p, e.a, e.b) < IN_LINE);
    if !fp.holes.iter().flatten().any(near) {
        return Ok(fp);
    }
    let less = |h: &Vec<Vec2>| cadcraft_geom::inset(&crate::poly::ensure_ccw(h), &[], 2.0 * IN_LINE).ok()?.into_iter().next();
    let holes = fp.holes.iter().map(|h| if h.iter().any(near) { less(h).map(|r| r.outer) } else { Some(h.clone()) }).collect::<Option<_>>();
    Ok(Footprint { holes: holes.ok_or(RoofError::Skeleton)?, ..fp })
}

/// A plane made over a widened outline, with the edge of the walls' outline it rises from and, when it rises from the
/// short eave that turns a corner, that corner and the way up from it.
pub(crate) struct Piece {
    pub plane: RoofPlane,
    pub of: usize,
    pub turn: Option<(Vec2, Vec2)>,
}

/// `planes`, each with the number of the edge of `wide` it rises from, as pieces to be cut off at `real`.
pub(crate) fn pieces(planes: Vec<(usize, RoofPlane)>, wide: &Spread, real: &Spread) -> Vec<Piece> {
    let piece = |(i, plane): (usize, RoofPlane)| {
        let (e, of) = (wide.fp.edges.get(i)?, *wide.from.get(i)?);
        if wide.turn.get(i) != Some(&true) {
            let base = real.along(of).map_or(plane.base_edge, |e| [e.a.x, e.a.y, e.b.x, e.b.y]);
            return Some(Piece { plane: RoofPlane { base_edge: base, ..plane }, of, turn: None });
        }
        let up = (e.b - e.a).normalized().perp();
        Some(Piece { turn: Some((e.a + up * plane.eave_offset(), up)), plane, of })
    };
    planes.into_iter().filter_map(piece).collect()
}

/// What of `pieces` lies over `real`. The slope that turns a corner starts at the wall: in front of it the slope of the
/// eave beside it goes on.
pub(crate) fn trimmed(pieces: Vec<Piece>, real: &Footprint) -> Result<Vec<Piece>, RoofError> {
    let mut out: Vec<Piece> = Vec::new();
    let mut fronts: Vec<(usize, Vec<Vec2>)> = Vec::new();
    for piece in pieces {
        for ring in over(&piece.plane.ring, real, uphill(&piece.plane))? {
            let Some((at, up)) = piece.turn else {
                out.push(Piece { plane: with_ring(&piece.plane, ring), ..piece });
                continue;
            };
            let far = |p: Vec2| (p - at).dot(up);
            fronts.extend(part_where(&ring, |p| -far(p)).into_iter().map(|r| (piece.of, r)));
            let behind = part_where(&ring, far).into_iter();
            out.extend(behind.map(|ring| Piece { plane: level_base(with_ring(&piece.plane, ring), up), ..piece }));
        }
    }
    for (of, front) in fronts.into_iter().filter(|(_, r)| ring_area(r) > 1e-9) {
        let beside = out.iter_mut().filter(|p| p.of == of && p.turn.is_none());
        let joined = beside.filter_map(|p| join_rings(&p.plane.ring, &front).map(|r| (p, r))).next();
        let (piece, ring) = joined.ok_or(RoofError::Skeleton)?;
        piece.plane = with_ring(&piece.plane, ring);
    }
    Ok(out)
}

/// The way `plane` rises.
fn uphill(plane: &RoofPlane) -> Vec2 {
    let [x0, y0, x1, y1] = plane.base_edge;
    Vec2::new(x1 - x0, y1 - y0).normalized().perp()
}

fn with_ring(plane: &RoofPlane, ring: Vec<Vec2>) -> RoofPlane {
    RoofPlane { projected_area: ring_area(&ring), ring, ..plane.clone() }
}

/// `plane` with its base edge as long as its outline: that of a slope which turns a corner is all but a point.
fn level_base(plane: RoofPlane, up: Vec2) -> RoofPlane {
    let a = Vec2::new(plane.base_edge[0], plane.base_edge[1]);
    let dir = -up.perp();
    let along = plane.ring.iter().map(|p| (*p - a).dot(dir));
    let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), u| (lo.min(u), hi.max(u)));
    let (p, q) = (a + dir * lo, a + dir * hi);
    RoofPlane { base_edge: [p.x, p.y, q.x, q.y], ..plane }
}

/// The parts of `ring` over `real`. One that goes round a hole is in two, on both sides of a line through it along
/// `up`.
fn over(ring: &[Vec2], real: &Footprint, up: Vec2) -> Result<Rings, RoofError> {
    let mut left = combine(&[ring.to_vec()], &[real.outer.clone()], BoolOp::Intersect)?;
    if !real.holes.is_empty() && !left.is_empty() {
        left = combine(&left, &real.holes, BoolOp::Subtract)?;
    }
    let left: Rings = left.into_iter().flat_map(untangled).filter(|r| ring_area(r) > 1e-6).collect();
    let within = |i: usize, r: &[Vec2]| {
        let mid = r.first().zip(r.get(1)).map(|(a, b)| (*a + *b) / 2.0);
        mid.is_some_and(|m| left.iter().enumerate().any(|(j, o)| j != i && point_in_polygon(o, m)))
    };
    if let Some((_, hole)) = left.iter().enumerate().find(|(i, r)| within(*i, r)) {
        let at = crate::poly::centre(hole);
        let halves = [1.0, -1.0].map(|way| part_where(ring, |p| way * up.cross(p - at)));
        // Each half has a side on the hole, so there is one hole less in every call.
        let area: f64 = halves.iter().flatten().map(|r| ring_area(r)).sum();
        if halves.iter().any(Vec::is_empty) || (area - ring_area(ring)).abs() > SLIVER {
            return Err(RoofError::Skeleton);
        }
        let parts = halves.iter().flatten().map(|half| over(half, real, up)).collect::<Result<Vec<_>, _>>()?;
        return Ok(parts.concat());
    }
    Ok(left.iter().map(|r| crate::poly::ensure_ccw(r)).collect())
}

/// `planes` cut off where they go past `real`. One that loses nothing stays as it is.
pub(crate) fn cut(planes: &[RoofPlane], real: &Footprint) -> Result<Vec<RoofPlane>, RoofError> {
    let mut out = Vec::new();
    for p in planes {
        let rings = over(&p.ring, real, uphill(p))?;
        match rings.as_slice() {
            [one] if (ring_area(one) - ring_area(&p.ring).abs()).abs() < 1e-9 => out.push(p.clone()),
            _ => out.extend(rings.into_iter().map(|ring| with_ring(p, ring))),
        }
    }
    Ok(out)
}

/// The roofs over the parts of one building, each with its outline, as one. Where the overhangs of two meet at an inner
/// corner, each ends at the valley between them; eaves that end side by side would leave a step or a slit there.
///
/// # Errors
/// [`RoofError::Skeleton`] when they do not meet there.
pub(crate) fn together(mut parts: Vec<(Shaped, Footprint)>, border: Border) -> Result<Shaped, RoofError> {
    let mut crossed = false;
    for j in 1..parts.len() {
        let (before, rest) = parts.split_at_mut(j);
        let Some(((later, _), over)) = rest.first_mut() else { break };
        for ((earlier, _), real) in before {
            if border == Border::Level && side_by_side(real, over) {
                return Err(RoofError::Skeleton);
            }
            if combine(&[real.outer.clone()], &[over.outer.clone()], BoolOp::Intersect)?.iter().any(|r| ring_area(r) > SLIVER) {
                crossed = true;
                part_at_valleys(earlier, later)?;
            }
        }
    }
    let outlines: Vec<Footprint> = parts.iter().map(|(_, real)| real.clone()).collect();
    let (planes, edges): (Vec<_>, Vec<_>) = parts.into_iter().map(|(shaped, _)| shaped).unzip();
    let (planes, edges) = (planes.concat(), edges.concat());
    if !crossed {
        return Ok((planes, edges));
    }
    let mut all: Rings = Vec::new();
    for fp in &outlines {
        all = combine(&all, &[fp.outer.clone()], BoolOp::Union)?;
        all.extend(fp.holes.iter().cloned());
    }
    let one = |(outer, holes): (Vec<Vec2>, Rings)| {
        let outer = crate::poly::ensure_ccw(&outer);
        Footprint::round(ring_edges(&outer).map(|(a, b)| FootprintEdge { a, b, ..FootprintEdge::default() }).collect(), holes)
    };
    let real: Vec<Footprint> = regions(all).into_iter().map(one).collect();
    if !is_whole(&planes, &real, border) {
        return Err(RoofError::Skeleton);
    }
    let outline = Footprint { edges: real.into_iter().flat_map(|fp| fp.edges).collect(), ..Footprint::default() };
    let edges = plane_edges(&outline, &planes);
    Ok((planes, edges))
}

/// Whether borders of `a` and `b` run side by side with hardly a gap.
pub(crate) fn side_by_side(a: &Footprint, b: &Footprint) -> bool {
    a.edges.iter().any(|e| b.edges.iter().any(|f| common(e.a, e.b, f.a, f.b, SLIT).is_some_and(|(p, q)| p.dist(q) > SLIT)))
}

/// Where planes of `a` and `b` lie over one another, leave each point to the one that is higher there.
fn part_at_valleys(a: &mut [RoofPlane], b: &mut [RoofPlane]) -> Result<(), RoofError> {
    for p in a.iter_mut() {
        for q in b.iter_mut() {
            for ring in combine(std::slice::from_ref(&p.ring), std::slice::from_ref(&q.ring), BoolOp::Intersect)? {
                // Like slopes are compared by how far in from the eave they are.
                let like = p.profile == q.profile && (p.slope - q.slope).abs() < SAME && (p.eave_z - q.eave_z).abs() < SAME;
                if !like && (p.profile.is_some() || q.profile.is_some()) {
                    return Err(RoofError::Skeleton);
                }
                let height = |s: &RoofPlane, at: Vec2| {
                    if like { s.distance(at).unwrap_or(0.0) - s.eave_offset() } else { underside_z_of(s, at).unwrap_or(0.0) }
                };
                let gives = |low: &RoofPlane, high: &RoofPlane| part_where(&ring, |at| height(high, at) - height(low, at));
                let (from_p, from_q) = (gives(p, q), gives(q, p));
                for (plane, off) in [(&mut *p, from_p), (&mut *q, from_q)] {
                    let left =
                        off.iter().try_fold(vec![plane.ring.clone()], |left, off| combine(&left, std::slice::from_ref(off), BoolOp::Subtract))?;
                    let [ring] = left.as_slice() else { return Err(RoofError::Skeleton) };
                    *plane = with_ring(plane, crate::poly::ensure_ccw(ring));
                }
            }
        }
    }
    Ok(())
}

/// What two slopes with a common border have to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Border {
    /// Meet at one height.
    Level,
    /// Nothing: the roof of the building has steps without any storey, as beside a gable at an inner corner.
    Any,
}

/// Whether `planes` are one whole roof over `real`: every part of it is covered once, all of them lie within it, and
/// neighbours do what `border` says.
pub(crate) fn is_whole(planes: &[RoofPlane], real: &[Footprint], border: Border) -> bool {
    let covering: Vec<&RoofPlane> = planes.iter().filter(|p| p.is_covering()).collect();
    let sound = |p: &&RoofPlane| p.eave_z.is_finite() && p.slope.is_finite() && is_simple(&p.ring);
    if covering.is_empty() || !covering.iter().all(sound) {
        return false;
    }
    if covering.len() < planes.len() {
        // A deck lies within its parapet, which was made from its outline.
        return true;
    }
    let floor: f64 = real.iter().map(|fp| ring_area(&fp.outer) - fp.holes.iter().map(|h| ring_area(h)).sum::<f64>()).sum();
    let roofed: f64 = covering.iter().map(|p| ring_area(&p.ring)).sum();
    let round: f64 = real.iter().flat_map(|fp| ring_edges(&fp.outer)).map(|(a, b)| a.dist(b)).sum();
    if (floor - roofed).abs() > IN_LINE * round {
        return false;
    }
    let outline: Vec<(Vec2, Vec2)> = real.iter().flat_map(|fp| std::iter::once(&fp.outer).chain(&fp.holes)).flat_map(|r| ring_edges(r)).collect();
    let boxes: Vec<[f64; 4]> = covering.iter().map(|p| bounds(&p.ring)).collect();
    let closed = |i: usize, p: &RoofPlane, (a, b): (Vec2, Vec2)| {
        let mut met: f64 = outline.iter().filter_map(|(r, s)| common(a, b, *r, *s, IN_LINE)).map(|(u, v)| u.dist(v)).sum();
        let near = |[x, y, z, w]: &[f64; 4]| {
            a.x.min(b.x) <= z + IN_LINE && a.x.max(b.x) + IN_LINE >= *x && a.y.min(b.y) <= w + IN_LINE && a.y.max(b.y) + IN_LINE >= *y
        };
        for (_, (q, _)) in covering.iter().zip(&boxes).enumerate().filter(|(j, (_, bounds))| *j != i && near(bounds)) {
            for (u, v) in ring_edges(&q.ring).filter(|(r, s)| (*s - *r).dot(b - a) < 0.0).filter_map(|(r, s)| common(a, b, r, s, IN_LINE)) {
                // A round slope can leave the other between the ends.
                let places = [0.0, 0.25, 0.5, 0.75, 1.0].map(|k| u + (v - u) * k);
                let at = if p.profile.is_some() || q.profile.is_some() { &places[..] } else { &[u, v][..] };
                if border == Border::Level && !at.iter().all(|at| meet(p, q, *at)) {
                    return false;
                }
                met += u.dist(v);
            }
        }
        met + 4.0 * SHORT > a.dist(b)
    };
    covering.iter().enumerate().all(|(i, p)| ring_edges(&p.ring).filter(|(a, b)| a.dist(*b) > SHORT).all(|e| closed(i, p, e)))
}

/// The least and the greatest x and y of `ring`: `[x0, y0, x1, y1]`.
pub(crate) fn bounds(ring: &[Vec2]) -> [f64; 4] {
    let none = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    ring.iter().fold(none, |[x, y, z, w], p| [x.min(p.x), y.min(p.y), z.max(p.x), w.max(p.y)])
}

fn ring_edges(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Whether the slopes `p` and `q` are at one height over `at`. Over the end slope of a Dutch gable stands a wall.
fn meet(p: &RoofPlane, q: &RoofPlane, at: Vec2) -> bool {
    if (p.part == PlanePart::Skirt) != (q.part == PlanePart::Skirt) {
        return true;
    }
    underside_z_of(p, at).zip(underside_z_of(q, at)).is_some_and(|(y, z)| (y - z).abs() < STEP)
}
