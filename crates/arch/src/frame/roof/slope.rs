//! The slopes of a roof as its rafters see them: the height of the underside, and what is along every side.

use cadcraft_doc::arch::{ArchId, LumberSize, RoofPlane};
use cadcraft_geom::Vec2;
use cadcraft_geom::bool2d::BoolOp;

use super::cut::sides;
use super::lines::Beam;
use super::{Rest, Stop};
use crate::frame::floor::area::combined;

/// Sides this near to one line lie on it, and corners this near are one (m).
pub(in crate::frame) const IN_LINE: f64 = 3e-3;
pub(in crate::frame) const ONE_CORNER: f64 = 0.02;
/// Sides that turn by less than this run the same way, as a sine.
pub(in crate::frame) const SAME_WAY: f64 = 0.02;
/// Rafters run along a side that turns by less than this from them, as a sine.
const ALONG: f64 = 4e-3;
/// The least stretch two slopes meet along (m).
const LEAST_SHARED: f64 = 0.02;
/// Slopes that rise as much as each other to this lie in one plane, and heights this near are one (m).
const ONE_PLANE: f64 = 2e-3;
/// A line that rises less than this is level.
pub(in crate::frame) const LEVEL: f64 = 0.01;
/// Below this a roof is flat, and its rafters run the short way.
const FLAT: f64 = 0.06;
/// Slopes further apart than this in height have nothing to do with each other (m).
const STEP: f64 = 0.6;
/// The most a flat roof between parapets lies over the plates of its walls (m).
const HIGHEST_POST: f64 = 1.6;
/// The least fold between two slopes that gets a board.
const LEAST_FOLD: f64 = 4e-3;

/// One slope, or several that go on in one another in one plane.
#[derive(Clone, Debug, Default)]
pub(in crate::frame) struct Slope {
    /// The planes of the roof it is made of, by index.
    pub planes: Vec<usize>,
    /// Its outline counter-clockwise, then holes in it clockwise.
    pub rings: Vec<Vec<Vec2>>,
    /// The way its rafters run: up the slope, or the short way on a flat roof.
    pub along: Vec2,
    /// The height of the underside: at the drawing's zero, and how it rises over the plan.
    pub z0: f64,
    pub grad: Vec2,
    pub thickness: f64,
    pub size: LumberSize,
    pub spacing: f64,
    pub flat: bool,
    /// Whether it lies between parapets.
    pub walled: bool,
    /// The roof it is of.
    pub roof: ArchId,
    pub sides: Vec<Vec<Side>>,
}

/// What stands along a side of a slope.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frame) enum What {
    /// The low edge.
    #[default]
    Eave,
    /// An edge the rafters run along.
    Rake,
    /// The high edge.
    Top,
    /// An edge at a slant to the rafters.
    Slant,
    /// The upright face of a wall, by its place in the list.
    Wall(usize),
    /// A board of its own, by its place in the list of lines.
    Line(usize),
    /// Another slope in the same plane.
    Seam,
}

/// A side of a slope, the slope on its left, and how far in the rafters end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frame) struct Side {
    pub a: Vec2,
    pub b: Vec2,
    pub what: What,
    pub inset: f64,
    /// Whether the roof ends there.
    pub outer: bool,
}

impl Side {
    pub fn dir(&self) -> Vec2 {
        (self.b - self.a).normalized()
    }

    pub fn len(&self) -> f64 {
        self.a.dist(self.b)
    }
}

/// How two slopes meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::frame) enum Fold {
    Ridge,
    /// A level line where the slope changes.
    Knee,
    Valley,
    Hip,
    /// A board along an edge at a slant.
    Edge,
    Ledger,
    /// The board round a roof between parapets.
    Rim,
    /// The board across the ends of the rafters.
    Fascia,
}

/// A line two slopes meet in, or a ledger along one.
#[derive(Clone, Debug)]
pub(in crate::frame) struct Meeting {
    pub fold: Fold,
    pub a: Vec2,
    pub b: Vec2,
    pub slopes: Vec<usize>,
}

impl Slope {
    pub fn new(plane: usize, p: &RoofPlane, size: LumberSize, spacing: f64) -> Option<Slope> {
        let [x0, y0, x1, y1] = p.base_edge;
        let up = (Vec2::new(x1, y1) - Vec2::new(x0, y0)).normalized().perp();
        let z0 = crate::ceiling::underside_z_of(p, Vec2::ZERO)?;
        let grad = up * (crate::ceiling::underside_z_of(p, up)? - z0);
        let ring = crate::poly::ensure_ccw(&p.ring);
        if up == Vec2::ZERO || !grad.is_finite() || crate::poly::ring_area(&ring) < 1e-3 || !(p.thickness > 0.0) {
            return None;
        }
        let along = if grad.dot(up) < 0.0 { -up } else { up };
        let flat = grad.len() < FLAT;
        let mut out =
            Slope { planes: vec![plane], rings: vec![ring], along, z0, grad, thickness: p.thickness, size, spacing, flat, ..Default::default() };
        if flat {
            let long = |d: Vec2| crate::panelling::extent(&out.rings[0], d);
            let (up, across) = (long(along), long(along.perp()));
            if across.1 - across.0 < 0.9 * (up.1 - up.0) {
                out.along = along.perp();
            }
        }
        Some(out)
    }

    /// Goes out to the edge of the parapets round it, which stand on the same walls.
    pub fn out_under(&mut self, parapets: &[Vec<Vec2>]) {
        let made = combined(&self.rings, parapets, BoolOp::Union);
        let largest = made.and_then(|m| m.into_iter().max_by(|a, b| crate::poly::ring_area(&a[0]).total_cmp(&crate::poly::ring_area(&b[0]))));
        if let Some(rings) = largest {
            (self.rings, self.walled) = (rings, true);
        }
    }

    /// The height of the underside over `p`.
    pub fn under(&self, p: Vec2) -> f64 {
        self.z0 + self.grad.dot(p)
    }

    /// How deep a rafter is, measured upright, and the roof.
    pub fn deep(&self) -> f64 {
        self.size.depth * self.grad.len().hypot(1.0)
    }

    pub fn whole_depth(&self) -> f64 {
        self.thickness * self.grad.len().hypot(1.0)
    }

    pub fn holds(&self, p: Vec2) -> bool {
        self.rings.iter().filter(|r| cadcraft_geom::point_in_polygon(r, p)).count() % 2 == 1
    }

    /// Its sides as if no board were in its `hips`.
    pub fn past_the_hips(&self, hips: &[&Beam]) -> Vec<Vec<Side>> {
        let on = |s: &Side| hips.iter().any(|h| crate::poly::point_segment_dist(s.a.mid(s.b), h.a, h.b) < ONE_CORNER);
        let bare = |s: &Side| if !s.outer && s.inset > 0.0 && on(s) { Side { inset: 0.0, ..*s } } else { *s };
        self.sides.iter().map(|r| r.iter().map(bare).collect()).collect()
    }

    /// Whether it is no wider than a few boards.
    pub fn is_sliver(&self) -> bool {
        let long = [self.along, self.along.perp()].into_iter().map(|d| self.rings.first().map_or((0.0, 0.0), |r| crate::panelling::extent(r, d)));
        let area = self.rings.first().map_or(0.0, |r| crate::poly::ring_area(r));
        area < 0.13 * long.map(|e| e.1 - e.0).fold(0.0, f64::max)
    }

    /// Whether `o` goes on in the plane of this one.
    fn goes_on_in(&self, o: &Slope) -> bool {
        let level = |r: &[Vec2]| r.iter().all(|p| (self.under(*p) - o.under(*p)).abs() < ONE_PLANE);
        let same = self.roof == o.roof && (self.thickness - o.thickness).abs() < 1e-6 && self.size == o.size && self.spacing == o.spacing;
        same && self.grad.dist(o.grad) < SAME_WAY && self.rings.iter().chain(&o.rings).all(|r| level(r))
    }
}

/// `slopes` with those that go on in one another in one plane joined.
pub(in crate::frame) fn joined(mut slopes: Vec<Slope>) -> Vec<Slope> {
    let mut k = 0;
    while k < slopes.len() {
        let touches = |a: &Slope, b: &Slope| shared(&a.rings, &b.rings).next().is_some();
        let next = (k + 1..slopes.len()).find(|j| slopes[k].goes_on_in(&slopes[*j]) && touches(&slopes[k], &slopes[*j]));
        let both = next.and_then(|j| {
            let made = combined(&slopes[k].rings, &slopes[j].rings, BoolOp::Union)?;
            <[_; 1]>::try_from(made).ok().map(|[rings]| (j, rings))
        });
        match both {
            Some((j, rings)) => {
                let other = slopes.remove(j);
                slopes[k].planes.extend(other.planes);
                slopes[k].rings = rings;
            }
            None => k += 1,
        }
    }
    slopes
}

/// The stretch of the side `a`-`b` that the side `c`-`d` of another outline, which runs the other way, lies on, by the
/// distance from `a`.
fn stretch((a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)) -> Option<(f64, f64)> {
    let len = a.dist(b);
    let dir = (b - a) / len.max(1e-12);
    let off = |p: Vec2| dir.cross(p - a);
    let (u, v) = ((d - a).dot(dir), (c - a).dot(dir));
    // Where they run apart a little, the middle of what they share counts.
    let mid = ((u.max(0.0) + v.min(len)) / 2.0 - u) / (v - u).max(1e-12);
    let near = (off(d) + (off(c) - off(d)) * mid).abs() < IN_LINE && dir.cross((c - d).normalized()).abs() < SAME_WAY && v > u;
    let both = (u.max(0.0), v.min(len));
    (near && both.1 - both.0 > LEAST_SHARED).then_some(both)
}

/// The stretches the outlines `a` and `b` share.
fn shared<'a>(a: &'a [Vec<Vec2>], b: &'a [Vec<Vec2>]) -> impl Iterator<Item = (Vec2, Vec2)> + 'a {
    let all = a.iter().flat_map(|r| sides(r)).flat_map(move |s| b.iter().flat_map(|r| sides(r)).map(move |t| (s, t)));
    all.filter_map(|(s, t)| {
        let (u, v) = stretch(s, t)?;
        let dir = (s.1 - s.0).normalized();
        Some((s.0 + dir * u, s.0 + dir * v))
    })
}

/// Takes off `slopes` what runs into one of `under`, or into a larger slope among themselves that lies over the same place:
/// there they end on its top.
pub(super) fn end_on(slopes: &mut Vec<Slope>, under: &[Slope]) {
    let area = |s: &Slope| s.rings.first().map_or(0.0, |r| crate::poly::ring_area(r));
    let all = slopes.clone();
    let mut out: Vec<Slope> = Vec::with_capacity(slopes.len());
    for (k, s) in slopes.drain(..).enumerate() {
        let larger = all.iter().enumerate().filter(|(i, o)| *i != k && (area(o), k) > (area(&s), *i)).map(|(_, o)| o);
        let mut pieces = vec![s.rings.clone()];
        for o in under.iter().chain(larger) {
            for zone in crossed(&s, o) {
                pieces = pieces.iter().filter_map(|p| combined(p, &[zone.clone()], BoolOp::Subtract)).flatten().collect();
            }
        }
        out.extend(pieces.into_iter().map(|rings| Slope { rings, ..s.clone() }));
    }
    *slopes = out;
}

/// Where the slope `s` lies in the thickness of the slope `o`.
fn crossed(s: &Slope, o: &Slope) -> Vec<Vec<Vec2>> {
    let (Some(a), Some(b)) = (s.rings.first(), o.rings.first()) else { return Vec::new() };
    if !super::boxes_meet(a, b) {
        return Vec::new();
    }
    let low = |p: Vec2| o.under(p) + o.whole_depth() - s.under(p);
    let high = |p: Vec2| s.under(p) + s.whole_depth() - o.under(p);
    // Slopes beside each other share a line.
    let deep = |p: &Vec2| low(*p) > 0.02 && high(*p) > 0.02;
    let both = combined(&s.rings, &o.rings, BoolOp::Intersect).unwrap_or_default();
    let within = both.into_iter().filter(|r| crate::poly::ring_area(&r[0]) > 0.02).flat_map(|r| r.into_iter().next());
    let parts = within.flat_map(|r| crate::roof_parts::part_where(&r, low)).flat_map(|r| crate::roof_parts::part_where(&r, high));
    parts.filter(|r| crate::poly::ring_area(r) > 0.01 && deep(&crate::poly::centre(r))).collect()
}

/// Whether some side of one of the outlines `a` lies along one of `b`.
pub(super) fn touch(a: &[Vec<Vec2>], b: &[Vec<Vec2>]) -> bool {
    shared(a, b).next().is_some()
}

/// How the slopes `i` and `j` meet along `a`-`b`, which has `i` on its left; `None` where they do not meet at one height
/// or go on in one plane.
fn fold(i: &Slope, j: &Slope, a: Vec2, b: Vec2) -> Option<Fold> {
    let dir = (b - a).normalized();
    let inward = dir.perp();
    let mid = a.mid(b);
    if (i.under(mid) - j.under(mid)).abs() > 0.5 * i.deep().min(j.deep()) {
        return None;
    }
    let (into_i, into_j) = (i.grad.dot(inward), -j.grad.dot(inward));
    let level = i.grad.dot(dir).abs().max(j.grad.dot(dir).abs()) < LEVEL;
    match into_i + into_j {
        s if s.abs() < LEAST_FOLD => None,
        _ if level && (into_i > 0.0) != (into_j > 0.0) => Some(Fold::Knee),
        s if s < 0.0 && level => Some(Fold::Ridge),
        s if s < 0.0 => Some(Fold::Hip),
        _ => Some(Fold::Valley),
    }
}

/// What a side of `s` that no other slope meets is.
fn free(s: &Slope, side: Side, stops: &[Stop]) -> Vec<Side> {
    let mut out = Vec::new();
    let (dir, len) = (side.dir(), side.len());
    let way = if dir.cross(s.along).abs() < ALONG {
        What::Rake
    } else if dir.dot(s.along).abs() > SAME_WAY {
        What::Slant
    } else if dir.cross(s.along) > 0.0 {
        What::Eave
    } else {
        What::Top
    };
    // Walls that stand up past the roof here.
    let mut walls: Vec<(f64, f64, usize)> = Vec::new();
    for (k, w) in stops.iter().enumerate() {
        let Some((u, v)) = stretch((side.a, side.b), (w.a, w.b)).or_else(|| stretch((side.a, side.b), (w.b, w.a))) else { continue };
        let z = s.under(side.a + dir * ((u + v) / 2.0));
        if w.z.0 < z + s.whole_depth() / 2.0 && w.z.1 > z + s.whole_depth() / 2.0 {
            walls.push((u, v, k));
        }
    }
    walls.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut at = 0.0;
    let mut add = |from: f64, to: f64, what: What| {
        if to - from > LEAST_SHARED {
            out.push(Side { a: side.a + dir * from, b: side.a + dir * to, what, inset: 0.0, outer: true });
        }
    };
    for (u, v, k) in walls {
        add(at, u, way);
        add(u.max(at), v, What::Wall(k));
        at = v.max(at);
    }
    add(at, len, way);
    out
}

/// Finds what is along the sides of every slope, and the lines they meet in; whether two lie beside each other there
/// without meeting at one height.
pub(in crate::frame) fn meet(slopes: &mut [Slope], stops: &[Stop]) -> (Vec<Meeting>, bool) {
    let mut lines: Vec<Meeting> = Vec::new();
    let mut all: Vec<Vec<Vec<Side>>> = Vec::new();
    let mut stepped = false;
    for (i, s) in slopes.iter().enumerate() {
        let mut rings = Vec::new();
        for ring in &s.rings {
            let mut out: Vec<Side> = Vec::new();
            for (a, b) in sides(ring).filter(|(a, b)| a.dist(*b) > 1e-6) {
                let dir = (b - a).normalized();
                let mut parts: Vec<(f64, f64, Option<Fold>, usize)> = Vec::new();
                for (j, o) in slopes.iter().enumerate().filter(|(j, _)| *j != i) {
                    for t in o.rings.iter().flat_map(|r| sides(r)) {
                        let Some((u, v)) = stretch((a, b), t) else { continue };
                        let (p, q) = (a + dir * u, a + dir * v);
                        let found = fold(s, o, p, q);
                        let seam = found.is_none() && (s.under(p.mid(q)) - o.under(p.mid(q))).abs() < 0.5 * s.deep();
                        if found.is_some() || seam {
                            parts.push((u, v, found, j));
                        } else {
                            // Not where one rises from the other, as over the skirt of a Dutch gable.
                            let (a, b) = (s.under(p) - o.under(p), s.under(q) - o.under(q));
                            stepped |= a.abs().max(b.abs()) < STEP && (a - b).abs() < 0.05;
                        }
                    }
                }
                parts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut at = 0.0;
                for (u, v, found, j) in parts {
                    if v <= at + LEAST_SHARED {
                        continue;
                    }
                    let u = u.max(at);
                    if u - at > LEAST_SHARED {
                        out.extend(free(s, Side { a: a + dir * at, b: a + dir * u, ..Default::default() }, stops));
                    }
                    let (p, q) = (a + dir * u, a + dir * v);
                    let what = found.map_or(What::Seam, |fold| What::Line(line(&mut lines, Meeting { fold, a: p, b: q, slopes: vec![i, j] })));
                    out.push(Side { a: p, b: q, what, ..Default::default() });
                    at = v;
                }
                let len = a.dist(b);
                if len - at > LEAST_SHARED || at == 0.0 {
                    out.extend(free(s, Side { a: a + dir * at, b, ..Default::default() }, stops));
                }
            }
            rings.push(whole(out));
        }
        all.push(rings);
    }
    for (s, sides) in slopes.iter_mut().zip(all) {
        s.sides = sides;
    }
    (lines, stepped)
}

/// The sides of a ring, those that go on in one another with the same thing along them as one.
fn whole(mut sides: Vec<Side>) -> Vec<Side> {
    let on = |a: &Side, b: &Side| {
        let same = a.what == b.what && !matches!(a.what, What::Line(_));
        same && a.b.dist(b.a) < 1e-3 && a.dir().cross(b.dir()).abs() < ALONG && a.dir().dot(b.dir()) > 0.0
    };
    // Begin at a corner.
    if let Some(first) = (0..sides.len()).find(|k| !on(&sides[(k + sides.len() - 1) % sides.len()], &sides[*k])) {
        sides.rotate_left(first);
    }
    let mut out: Vec<Side> = Vec::with_capacity(sides.len());
    for s in sides {
        match out.last_mut().filter(|last| on(last, &s)) {
            Some(last) => last.b = s.b,
            None => out.push(s),
        }
    }
    out
}

/// The place of `new` in `lines`: that of the same line seen from the other slope, or a new one.
fn line(lines: &mut Vec<Meeting>, new: Meeting) -> usize {
    let same = |l: &Meeting| {
        l.slopes.len() == 2
            && l.slopes[0] == new.slopes[1]
            && l.slopes[1] == new.slopes[0]
            && l.a.dist(new.b) < ONE_CORNER
            && l.b.dist(new.a) < ONE_CORNER
    };
    lines.iter().position(same).unwrap_or_else(|| {
        lines.push(new);
        lines.len() - 1
    })
}

/// The outline the rafters of `rings` end at: every side moved in by its inset.
pub(in crate::frame) fn inner(rings: &[Vec<Side>]) -> Vec<(Vec2, Vec2)> {
    let mut out = Vec::new();
    for ring in rings {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        let moved = |s: &Side| {
            let by = s.dir().perp() * s.inset;
            (s.a + by, s.b + by, s.dir())
        };
        let mut points: Vec<Vec2> = Vec::with_capacity(n + 2);
        for k in 0..n {
            let ((_, end, before), (start, _, dir)) = (moved(&ring[(k + n - 1) % n]), moved(&ring[k]));
            let turn = before.cross(dir);
            let apart = (ring[(k + n - 1) % n].inset - ring[k].inset).abs();
            // Two that hardly turn and are not moved alike meet far away: a step between them.
            if turn.abs() < SAME_WAY || (turn.abs() < 0.3 && apart / turn.abs() > 0.4 * ring[(k + n - 1) % n].len().min(ring[k].len())) {
                points.extend([end, start]);
            } else {
                points.push(end + before * ((start - end).cross(dir) / turn));
            }
        }
        out.extend(sides(&points).filter(|(a, b)| a.dist(*b) > 1e-9));
    }
    out
}

/// The wall that carries the roof beside the side `side` of `s`, which the rafters run along: how far in its studs begin
/// and end.
pub(in crate::frame) fn wall_beside(s: &Slope, side: &Side, rests: &[Rest]) -> Option<(f64, f64)> {
    let (dir, inward, len) = (side.dir(), side.dir().perp(), side.len());
    let beside = |r: &Rest| {
        let (u, v) = (crate::panelling::extent(&r.ring, dir), crate::panelling::extent(&r.ring, inward));
        let from = side.a.dot(dir);
        let over = u.1.min(from + len) - u.0.max(from);
        let (lo, hi) = (v.0 - side.a.dot(inward), v.1 - side.a.dot(inward));
        // Its top follows the slope, or lies level under a flat one.
        let mid = crate::poly::centre(&r.ring);
        let up = s.under(mid) - r.top(mid);
        // Between parapets the walls end level and the roof rises over them.
        let under = up.abs() < 0.15 || (s.walled && up > 0.0 && up < HIGHEST_POST);
        let runs = hi - lo < 0.5 && (u.1 - u.0) > (hi - lo);
        (runs && under && over > (0.5 * len).min(0.6) && lo > -0.06 && hi < 2.2).then_some((lo.max(0.0), hi))
    };
    rests.iter().filter_map(beside).min_by(|a, b| a.0.total_cmp(&b.0))
}
