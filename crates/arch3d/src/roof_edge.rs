//! The edges of a roof: which sides of its planes are open, what stands behind them, and the bands along them
//! that the boards, the covering and the soffit lie in.
//!
//! The covering runs out to the edge of the roof as a thin sheet and ends [`LIP`] past the face of the board
//! that covers the edge. A roof without room for the board over its walls grows by what is missing, so that the
//! board stands in front of the wall.

use cadcraft_arch::ceiling::underside_z_of;
use cadcraft_arch::poly::{ensure_ccw, is_simple};
use cadcraft_arch::roof_parts::part_where;
use cadcraft_arch::roof_shape::shared;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{PlanePart, Roof, RoofPlane};
use cadcraft_geom::{Vec2, point_in_polygon};

/// How far the covering ends past the face of a board (metres).
pub(crate) const LIP: f64 = 0.012;
/// Thickness of a board (metres).
pub(crate) const BOARD: f64 = 0.025;
/// Thickness of the covering where it stands out over a board (metres).
pub(crate) const COVER: f64 = 0.02;
/// Shorter stretches of a side than this are no side (metres).
const LEAST: f64 = 1e-4;
/// A side that rises less than this over its length is level.
const LEVEL: f64 = 0.05;

/// What a side of a roof plane is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    /// Another plane, a wall or another roof goes on from it.
    #[default]
    Closed,
    /// The low edge the plane rises from.
    Eave,
    /// Another level edge: the high one of a shed roof, or one of a flat roof.
    Head,
    /// A sloping edge.
    Rake,
}

/// A side of a roof plane, from its first corner to that of the next side, the plane on its left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Side {
    pub from: Vec2,
    pub edge: Edge,
    /// How far inside the edge the wall under it starts, where one does.
    pub room: Option<f64>,
}

impl Side {
    /// How far the roof grows over this edge to have its board in front of the wall, with the boards and the lip
    /// at `scale`.
    pub(crate) fn out(&self, scale: f64) -> f64 {
        self.room.map_or(0.0, |r| ((LIP + BOARD) * scale - r).max(0.0))
    }
}

/// A straight wall under or beside a roof.
struct Stand {
    a: Vec2,
    dir: Vec2,
    len: f64,
    half: f64,
    base: f64,
    top: f64,
}

impl Stand {
    fn holds(&self, p: Vec2) -> bool {
        let d = p - self.a;
        let along = d.dot(self.dir);
        along > -self.half && along < self.len + self.half && self.dir.cross(d).abs() < self.half
    }
}

fn stands(model: &ArchModel, level: u32) -> Vec<Stand> {
    let walls = model.walls.iter().filter(|w| !w.is_curved() && !w.divider && crate::wall_reaches_level(w, level));
    walls
        .filter_map(|w| {
            let (base, top) = crate::wall_span(model, w)?;
            let len = w.start.dist(w.end);
            let sound = len.is_finite() && len > 1e-6 && w.thickness.is_finite() && w.thickness > 0.0;
            sound.then(|| Stand { a: w.start, dir: (w.end - w.start) / len, len, half: w.thickness / 2.0, base, top })
        })
        .collect()
}

/// The height of the slab of `plane` in the vertical.
fn lift(plane: &RoofPlane) -> f64 {
    plane.thickness * plane.slope.hypot(1.0)
}

/// What the sides of one roof are looked up in.
struct Around<'a> {
    roof: &'a Roof,
    others: Vec<&'a RoofPlane>,
    stands: Vec<Stand>,
}

fn over(plane: &RoofPlane, p: Vec2) -> Option<f64> {
    (plane.is_covering() && plane.ring.len() >= 3 && point_in_polygon(&plane.ring, p)).then(|| underside_z_of(plane, p)).flatten()
}

impl Around<'_> {
    /// Whether something stands against the slab of `plane` beyond the stretch `a`-`b`: a wall that goes higher, or
    /// another roof at the same height.
    fn against(&self, plane: &RoofPlane, a: Vec2, b: Vec2) -> bool {
        let out = -(b - a).normalized().perp() * 0.03;
        let hit = |t: f64| {
            let p = a + (b - a) * t;
            let Some(z) = underside_z_of(plane, p) else { return false };
            let (q, mid) = (p + out, z + lift(plane) / 2.0);
            let roof = |o: &RoofPlane| over(o, q).map(|u| (u, u + lift(o)));
            // A wall under a roof goes up to it.
            let covered =
                || self.roof.planes.iter().chain(self.others.iter().copied()).filter_map(roof).map(|(u, _)| u).fold(f64::NEG_INFINITY, f64::max);
            let wall = self.stands.iter().any(|w| w.holds(q) && w.base < mid && w.top.max(covered()) > mid);
            wall || self.others.iter().filter_map(|o| roof(o)).any(|(u, t)| u < mid && t > mid)
        };
        [0.2, 0.5, 0.8].into_iter().filter(|t| hit(*t)).count() >= 2
    }

    /// How far inside the stretch `a`-`b` the outer face of the first wall along it lies.
    fn room(&self, plane: &RoofPlane, a: Vec2, b: Vec2) -> Option<f64> {
        let (len, dir) = (a.dist(b), (b - a).normalized());
        let z = underside_z_of(plane, (a + b) * 0.5)?;
        let faces = self.stands.iter().filter(|w| w.base < z && w.dir.cross(dir).abs() < 0.01).filter_map(|w| {
            let (u, v) = ((w.a - a).dot(dir), (w.a + w.dir * w.len - a).dot(dir));
            let face = dir.cross(w.a - a) - w.half;
            let beside = u.max(v).min(len) - u.min(v).max(0.0);
            (beside > 0.1 && face > -1e-3).then_some(face.max(0.0))
        });
        faces.reduce(f64::min)
    }
}

/// The stretches of `a`-`b` that other planes of the roof meet, as `(from, to, room)`: no room where the slab goes
/// on there, some where this plane ends over a lower one.
fn met(roof: &Roof, plane: &RoofPlane, a: Vec2, b: Vec2) -> Vec<(f64, f64, Option<Side>)> {
    let dir = (b - a).normalized();
    let mut out = Vec::new();
    for o in roof.planes.iter().filter(|o| !std::ptr::eq(*o, plane) && o.part != PlanePart::Cap) {
        for (p, q) in shared(&[a, b], &o.ring) {
            let (s, e) = ((p - a).dot(dir), (q - a).dot(dir));
            if e <= s {
                continue;
            }
            let mid = (p + q) * 0.5;
            let above = underside_z_of(plane, mid).zip(underside_z_of(o, mid)).is_some_and(|(z, u)| o.is_covering() && z > u + lift(o) / 2.0);
            // Over the end slope of a Dutch gable the small gable's wall stands right under the edge.
            let room = (o.part == PlanePart::Skirt).then_some(0.0);
            out.push((s, e, above.then_some(Side { room, ..Side::default() })));
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// What the stretch `a`-`b` of a border of `plane` is, when nothing goes on from it.
fn open_edge(plane: &RoofPlane, a: Vec2, b: Vec2) -> Edge {
    let [x0, y0, x1, y1] = plane.base_edge;
    let along = (b - a).normalized().dot(Vec2::new(x1 - x0, y1 - y0).normalized()).abs();
    let at_base = [a, b].iter().all(|p| plane.distance(*p).is_some_and(|d| d.abs() < 1e-6));
    if at_base {
        Edge::Eave
    } else if along > 0.999 || (plane.profile.is_none() && plane.slope.abs() * (1.0 - along * along).max(0.0).sqrt() < LEVEL) {
        Edge::Head
    } else {
        Edge::Rake
    }
}

/// The sides of every plane of `roof`, a side cut where it is open on a part of it only; none for a plane that does
/// not cover or cannot be read. `model` gives the walls and the other roofs.
pub(crate) fn sides(model: Option<&ArchModel>, roof: &Roof) -> Vec<Vec<Side>> {
    let around = Around {
        roof,
        others: model.iter().flat_map(|m| &m.roofs).filter(|r| r.id != roof.id).flat_map(|r| &r.planes).collect(),
        stands: model.map(|m| stands(m, roof.level)).unwrap_or_default(),
    };
    roof.planes.iter().map(|p| plane_sides(&around, p)).collect()
}

fn plane_sides(around: &Around<'_>, plane: &RoofPlane) -> Vec<Side> {
    let sound = plane.is_covering() && plane.ring.len() >= 3 && plane.ring.iter().all(|p| p.is_finite());
    if !sound || plane.distance(Vec2::ZERO).is_none() || !plane.slope.is_finite() || !plane.thickness.is_finite() {
        return Vec::new();
    }
    let ring = ensure_ccw(&plane.ring);
    let mut out: Vec<Side> = Vec::with_capacity(ring.len());
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (len, dir) = (a.dist(*b), (*b - *a).normalized());
        if len < LEAST {
            continue;
        }
        let mut add = |s: f64, e: f64, side: Option<Side>| {
            if e - s < LEAST {
                return;
            }
            let from = if s < LEAST { *a } else { *a + dir * s };
            let to = if e > len - LEAST { *b } else { *a + dir * e };
            let side = side.map_or(Side { from, ..Side::default() }, |side| Side { from, edge: open_edge(plane, from, to), ..side });
            out.push(side);
        };
        let free = |s: f64, e: f64| {
            let (p, q) = (*a + dir * s, *a + dir * e);
            (e - s >= LEAST && !around.against(plane, p, q)).then(|| Side { room: around.room(plane, p, q), ..Side::default() })
        };
        let mut done = 0.0;
        for (s, e, side) in met(around.roof, plane, *a, *b) {
            add(done, s, free(done, s));
            add(s.max(done), e, side);
            done = f64::max(done, e);
        }
        add(done, len, free(done, len));
    }
    out
}

/// The outline with every side moved inwards by its own distance (out, for a negative one). A corner is the end of
/// the side before it and the start of the one after it, which differ only where a straight side goes on at another
/// distance.
#[derive(Clone, Debug)]
pub(crate) struct Inset(Vec<[Vec2; 2]>);

impl Inset {
    pub(crate) fn new(sides: &[Side], by: impl Fn(&Side) -> f64) -> Option<Inset> {
        let n = sides.len();
        let from = |i: usize| sides.get(i % n.max(1)).map(|s| s.from);
        let dir = |i: usize| Some((from(i + 1)? - from(i)?).normalized());
        let mut out = Vec::with_capacity(n);
        for (i, side) in sides.iter().enumerate() {
            let before = i + n - 1;
            let (p, q, d, e) = (dir(before)?, dir(i)?, by(sides.get(before % n)?), by(side));
            let turn = p.cross(q);
            out.push(if turn.abs() > 1e-4 {
                [side.from + (q * d - p * e) / turn; 2]
            } else if p.dot(q) > 0.0 {
                [side.from + p.perp() * d, side.from + q.perp() * e]
            } else {
                return None;
            });
        }
        let made = Inset(out);
        // Every side still runs the way it ran, and none crosses another.
        let kept = (0..n).all(|i| made.side(i).zip(dir(i)).is_some_and(|((a, b), d)| (b - a).dot(d) > LEAST / 2.0));
        (kept && is_simple(&made.ring())).then_some(made)
    }

    fn side(&self, i: usize) -> Option<(Vec2, Vec2)> {
        Some((self.0.get(i)?[1], self.0.get((i + 1) % self.0.len())?[0]))
    }

    pub(crate) fn ring(&self) -> Vec<Vec2> {
        let mut out: Vec<Vec2> = Vec::with_capacity(self.0.len());
        for p in self.0.iter().flatten() {
            if !out.last().is_some_and(|q| q.near(*p, 1e-7)) {
                out.push(*p);
            }
        }
        if out.len() > 1 && out.first().zip(out.last()).is_some_and(|(p, q)| p.near(*q, 1e-7)) {
            out.pop();
        }
        out
    }

    /// The bands from here to `inner`, each with the side it lies along.
    pub(crate) fn bands(&self, inner: &Inset) -> Vec<(usize, Vec<Vec2>)> {
        let band = |i: usize| {
            let ((a, b), (c, d)) = (self.side(i)?, inner.side(i)?);
            let wide = [(a, c), (b, d)].iter().any(|(p, q)| (*q - *p).cross((b - a).normalized()).abs() > 1e-6);
            let mut ring = vec![a, b, d, c];
            ring.dedup_by(|p, q| p.near(*q, 1e-7));
            (wide && ring.len() >= 3).then_some((i, ring))
        };
        (0..self.0.len()).filter_map(band).collect()
    }
}

/// The parts of `ring` that lie less than `reach` inside the line of a side, each with that side. For an outline
/// without corners that turn in.
pub(crate) fn along(ring: &[Vec2], sides: &[Side], reach: impl Fn(&Side) -> f64) -> Vec<(usize, Vec<Vec2>)> {
    let mut rest = vec![ring.to_vec()];
    let mut out = Vec::new();
    for (i, (side, next)) in sides.iter().zip(sides.iter().cycle().skip(1)).enumerate() {
        let (dir, d) = ((next.from - side.from).normalized(), reach(side));
        if d <= 0.0 {
            continue;
        }
        let inside = |p: Vec2| dir.cross(p - side.from) - d;
        out.extend(rest.iter().flat_map(|r| part_where(r, |p| -inside(p))).map(|r| (i, r)));
        rest = rest.iter().flat_map(|r| part_where(r, inside)).collect();
    }
    out.retain(|(_, r)| r.len() >= 3 && cadcraft_arch::poly::ring_area(r) > 1e-6);
    out
}

/// Whether the outline has no corner that turns in.
pub(crate) fn convex(sides: &[Side]) -> bool {
    let n = sides.len();
    let at = |i: usize| sides.get(i % n.max(1)).map(|s| s.from);
    (0..n).all(|i| at(i).zip(at(i + 1)).zip(at(i + 2)).is_some_and(|((a, b), c)| (b - a).cross(c - b) > -1e-9))
}
