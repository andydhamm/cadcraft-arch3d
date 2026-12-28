//! Garages on a framed level. Their floor is concrete, so the wooden floor of the house ends at the wall beside them, as
//! it does at an outside wall, and the concrete goes out under the outside walls round them.

use cadcraft_doc::arch::{ArchId, ArchModel, Level, OpeningKind, Wall};
use cadcraft_geom::bool2d::BoolOp;
use cadcraft_geom::region::interior_point;
use cadcraft_geom::{Vec2, point_in_polygon};

use super::area::{combined, inset, sides};
use super::input::Strips;
use crate::frame::meet::{Bounds, bounds, near};
use crate::frame::storeys::{inside, without};
use crate::garage::GarageDoors;
use crate::join::polygon_area;
use crate::roof::{Footprint, FootprintEdge};

/// Two walls run alongside when the sine of the angle between them is under this.
const ALONGSIDE: f64 = 0.02;
/// How far past a wall what is behind it is looked for, and how much more than it is cut out of the outline (m).
const PAST: f64 = 0.05;
/// How far the edge of a room drawn by hand lies from the face of its wall at most (m).
const OFF_THE_FACE: f64 = 0.15;
/// The least floor beside a garage worth a frame (square metres), and the shortest stretch of an edge that counts (m).
const LEAST_FLOOR: f64 = 0.5;
/// How wide such a floor is at least: a strip under a wall is none (m).
const NARROWEST: f64 = 0.35;
const SHORTEST: f64 = 0.02;
/// A step in the edge of a floor beside a garage is taken off when it is less deep and shorter than this (m): the outside
/// wall that goes on from the wall between the two is thicker.
const STEP: (f64, f64) = (0.15, 0.5);
/// The longest edge at a corner that is only what walls of two thicknesses leave there (m).
const BURR: f64 = 0.06;
/// Points this near a line lie on it (m).
const ON: f64 = 1e-3;

/// What a piece of concrete is there for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConcretePart {
    /// The floor of a garage under the walls round it.
    #[default]
    Edge,
    /// A stem wall under the joists beside a garage, and its footing.
    Stem,
    Footing,
}

/// A piece of concrete beside a wooden floor that the finished house does not show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Concrete {
    pub part: ConcretePart,
    /// The garage, or the foundation it belongs to.
    pub of: ArchId,
    /// Its outline, and the height of its foot and its top.
    pub ring: Vec<Vec2>,
    pub z: (f64, f64),
}

/// A garage on a level whose floor is framed beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::frame) struct Garage {
    /// The room it is, where it has one.
    pub room: Option<ArchId>,
    /// Whether only the door in its wall says that it is one.
    pub by_door: bool,
    /// Its floor between the faces of its walls, and the same with what lies under the outside walls round it.
    pub ring: Vec<Vec2>,
    pub area: Vec<Vec<Vec2>>,
    /// The concrete under those walls.
    pub edge: Vec<Concrete>,
}

impl Garage {
    pub fn holds(&self, p: Vec2) -> bool {
        point_in_polygon(&self.ring, p)
    }
}

/// An edge of a floor, the floor on its left.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Beside {
    /// The outside wall it belongs to in the outline of the building.
    pub wall: Option<ArchId>,
    pub a: Vec2,
    pub b: Vec2,
    /// Whether a garage is on the other side of it.
    pub garage: bool,
}

/// A stretch of a side of a garage with the open air behind the wall there.
struct Open {
    a: Vec2,
    b: Vec2,
    wall: Option<ArchId>,
    thick: f64,
    /// Whether it goes on round the corner at its start and at its end: how thick the wall there is.
    round: [Option<f64>; 2],
}

/// The garages of `level`, and what their walls and the walls' outlines are looked up in.
pub(super) struct Garages<'a> {
    model: &'a ArchModel,
    strips: &'a Strips<'a>,
    level: &'a Level,
}

impl<'a> Garages<'a> {
    pub fn new(model: &'a ArchModel, strips: &'a Strips<'a>, level: &'a Level) -> Garages<'a> {
        Garages { model, strips, level }
    }

    /// Those of the level; `faces` gives the parts its walls enclose.
    pub fn find(&self, doors: &GarageDoors, prints: &[Footprint], faces: impl FnOnce() -> Vec<Vec<Vec2>>) -> Vec<Garage> {
        let level = self.level.index;
        let by_door = |id: ArchId| self.model.room(id).is_some_and(|r| doors.open_into(r));
        let rooms = crate::garage::rooms_of(self.model, doors, level).into_iter().map(|(id, ring)| (Some(id), by_door(id), ring));
        let others = crate::garage::unroomed(self.model, doors, level, faces).into_iter().map(|ring| (None, true, crate::poly::ensure_ccw(&ring)));
        let all: Vec<(Option<ArchId>, bool, Vec<Vec2>)> = rooms
            .chain(others)
            .filter(|r| crate::poly::is_simple(&r.2))
            .map(|(room, by_door, ring)| (room, by_door, self.between_walls(&ring)))
            .collect();
        let one = |(k, (room, by_door, ring)): (usize, &(Option<ArchId>, bool, Vec<Vec2>))| {
            // What lies under the wall between two garages belongs to the first of them.
            let next: Vec<&[Vec2]> = all[k + 1..].iter().map(|g| g.2.as_slice()).collect();
            let open = self.open_sides(ring, prints, &next);
            let edge = room.map(|id| self.concrete_under(id, &open)).unwrap_or_default();
            Garage { room: *room, by_door: *by_door, area: with_walls(ring, &open), ring: ring.clone(), edge }
        };
        all.iter().enumerate().map(one).collect()
    }

    /// The walls of the level along the edge from `a` to `b` of a ring that has them on its right: how much of it each is
    /// along, and how far off its near face is.
    fn walls_along(&self, (a, b): (Vec2, Vec2)) -> Vec<(f64, f64, &Wall)> {
        let (dir, len) = ((b - a).normalized(), a.dist(b));
        let mut found: Vec<(f64, f64, &Wall)> = Vec::new();
        for (w, list) in self.strips.values().filter(|(w, _)| super::input::on_level(w, self.level)) {
            for (p, q) in list.iter().map(|s| s.ends()) {
                let (u, v) = ((p - a).dot(dir), (q - a).dot(dir));
                let long = u.max(v).min(len) - u.min(v).max(0.0);
                let face = -(p.mid(q) - a).dot(dir.perp()) - w.thickness / 2.0;
                let along = dir.cross((q - p).normalized()).abs() < ALONGSIDE;
                if along && long > SHORTEST && (-w.thickness - ON..OFF_THE_FACE).contains(&face) {
                    found.push((long, face, *w));
                }
            }
        }
        found
    }

    /// The one that is along most of it.
    fn wall_along(&self, e: (Vec2, Vec2)) -> Option<(&Wall, f64)> {
        self.walls_along(e)
            .into_iter()
            .max_by(|x, y| x.0.total_cmp(&y.0).then(y.1.abs().total_cmp(&x.1.abs())).then(y.2.id.cmp(&x.2.id)))
            .map(|(_, face, w)| (w, face))
    }

    /// The floor in `ring` between the faces of the walls round it: an outline can go into the place where walls meet.
    fn between_walls(&self, ring: &[Vec2]) -> Vec<Vec2> {
        let round = bounds_of(ring);
        let beside = |w: &Wall| near(&round, &bounds(w.start, w.end, w.thickness));
        let walls = self.strips.values().filter(|(w, _)| !w.is_curved() && super::input::on_level(w, self.level) && beside(w));
        let bodies = walls.flat_map(|(w, list)| list.iter().map(|s| s.ends()).map(|(a, b)| body(a, b, w.thickness / 2.0)));
        let cut = |left: Vec<Vec<Vec2>>, body: Vec<Vec2>| -> Vec<Vec<Vec2>> {
            let one = |ring: Vec<Vec2>| {
                let left = combined(std::slice::from_ref(&ring), std::slice::from_ref(&body), BoolOp::Subtract);
                left.map_or_else(|| vec![ring], |all| all.into_iter().filter_map(|p| p.into_iter().next()).collect())
            };
            left.into_iter().flat_map(one).collect()
        };
        let mut left = bodies.fold(vec![ring.to_vec()], cut);
        left.sort_by(|a, b| polygon_area(b).abs().total_cmp(&polygon_area(a).abs()));
        // A wall right through it was drawn into the garage: its outline stays as it is.
        let whole = left.get(1).is_none_or(|r| polygon_area(r).abs() < LEAST_FLOOR);
        let clear = left.into_iter().next().filter(|_| whole).map(|r| crate::poly::ensure_ccw(&straightened(&r, ON)));
        let clear = clear.filter(|r| r.len() >= 3 && crate::poly::is_simple(r));
        self.to_the_faces(clear.as_deref().unwrap_or(ring))
    }

    /// `ring` with its edges on the faces of the walls along them: a room drawn by hand can end in the middle of those.
    fn to_the_faces(&self, ring: &[Vec2]) -> Vec<Vec2> {
        let by: Vec<f64> = sides(ring).map(|e| self.wall_along(e).map_or(0.0, |(_, face)| -face)).collect();
        if by.iter().all(|d| d.abs() < 1e-6) {
            return ring.to_vec();
        }
        inset(ring, &by).map_or_else(|| ring.to_vec(), |points| points.into_iter().map(|p| p.0).collect())
    }

    /// The stretches of the sides of `ring` that no wooden floor lies behind: the open air, the garage itself, or one of the
    /// garages `next`.
    fn open_sides(&self, ring: &[Vec2], prints: &[Footprint], next: &[&[Vec2]]) -> Vec<Open> {
        let all: Vec<(Vec2, Vec2)> = sides(ring).collect();
        let free = |&(a, b): &(Vec2, Vec2)| {
            // Past the outer face of every wall there: the outside wall can go on thicker from the one beside the house.
            let deep = self
                .walls_along((a, b))
                .iter()
                .map(|(_, face, w)| face + w.thickness)
                .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| m.max(d))));
            let dir = (b - a).normalized();
            let out = -dir.perp() * (deep.unwrap_or(0.0) + PAST);
            let behind = |ring: &[Vec2]| inside(ring, a + out, b + out);
            // A wall that ends in the garage has it on both sides: it counts for one of them.
            let own = (deep.is_some() && (dir.x > 1e-6 || (dir.x > -1e-6 && dir.y > 0.0))).then_some(ring);
            let garages: Vec<(f64, f64)> = next.iter().copied().chain(own).flat_map(behind).collect();
            let within = without(prints.iter().flat_map(|p| behind(&p.outer)).collect(), &garages);
            let mut open: Vec<(f64, f64)> = Vec::new();
            for (u, v) in without(vec![(0.0, a.dist(b))], &within).into_iter().filter(|s| s.1 - s.0 > SHORTEST) {
                match open.last_mut().filter(|o| u - o.1 < STEP.1) {
                    // A wall that ends there from the other side parts nothing.
                    Some(o) => o.1 = v,
                    None => open.push((u, v)),
                }
            }
            // Each with the wall on it, and how far off the outer face of that is.
            let with_wall = |(u, v): (f64, f64)| {
                let wall = self.wall_along((a + dir * u, a + dir * v)).map(|(w, face)| (w.id, face + w.thickness));
                (u, v, wall.map(|w| w.0), wall.map_or(0.0, |w| w.1))
            };
            open.into_iter().map(with_wall).collect::<Vec<_>>()
        };
        let stretches: Vec<Vec<(f64, f64, Option<ArchId>, f64)>> = all.iter().map(free).collect();
        let n = all.len();
        let mut out = Vec::new();
        for (k, (a, b)) in all.iter().enumerate() {
            let (dir, len) = ((*b - *a).normalized(), a.dist(*b));
            let (last, next) = ((k + n - 1) % n, (k + 1) % n);
            let way = |i: usize| (all[i].1 - all[i].0).normalized();
            // Round a corner that points out of the garage, with the open air on both sides of it.
            let before = stretches[last].iter().find(|s| s.1 > all[last].0.dist(all[last].1) - ON).filter(|_| way(last).cross(dir) > 0.3);
            let after = stretches[next].iter().find(|s| s.0 < ON).filter(|_| dir.cross(way(next)) > 0.3);
            for (u, v, wall, thick) in stretches[k].iter().copied() {
                let round = [before.filter(|_| u < ON).map(|s| s.3), after.filter(|_| v > len - ON).map(|s| s.3)];
                out.push(Open { a: *a + dir * u, b: *a + dir * v, wall, thick, round });
            }
        }
        out
    }

    /// The concrete under the walls that stand along `open` on the level, as thick as the floor is. Under a door that
    /// stands lower it ends lower.
    fn concrete_under(&self, of: ArchId, open: &[Open]) -> Vec<Concrete> {
        let floor = self.level.elevation;
        let sunk = self.model.room(of).map_or(0.0, |r| -crate::floor::room_offset(r).min(0.0));
        let foot = floor - self.level.structure.max(sunk);
        let mut out = Vec::new();
        for o in open.iter().filter(|o| o.thick > 0.0) {
            let Some(w) = o.wall.and_then(|id| self.model.wall(id)).filter(|w| w.base_level == self.level.index) else { continue };
            let (dir, len) = ((o.b - o.a).normalized(), o.a.dist(o.b) + o.round[1].unwrap_or(0.0));
            let along = |p: Vec2| (p - o.a).dot(dir);
            let (start, way) = (along(w.start), (w.end - w.start).normalized().dot(dir).signum());
            // From, to and the top of what lies lower than the walls' foot.
            let stands = |d: &&cadcraft_doc::arch::Opening| {
                d.host == w.id && matches!(d.kind, OpeningKind::GarageDoor | OpeningKind::Door | OpeningKind::CasedOpening)
            };
            let lower = |d: &cadcraft_doc::arch::Opening| {
                let (mid, by) = (start + way * d.offset, crate::floor::opening_offset(self.model, w, d) + d.sill);
                let span = ((mid - d.width / 2.0).max(0.0), (mid + d.width / 2.0).min(len));
                (by < -ON && span.1 - span.0 > SHORTEST).then_some((span.0, span.1, floor + by))
            };
            let mut doors: Vec<(f64, f64, f64)> = self.model.openings.iter().filter(stands).filter_map(lower).collect();
            doors.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut put = |u: f64, v: f64, top: f64| {
                let at = |u: f64, t: f64| o.a + dir * u - dir.perp() * t;
                if v - u > SHORTEST && top - foot > SHORTEST {
                    let ring = vec![at(u, o.thick), at(v, o.thick), at(v, 0.0), at(u, 0.0)];
                    out.push(Concrete { of, ring, z: (foot, top), ..Default::default() });
                }
            };
            let mut from = 0.0;
            for (u, v, top) in doors {
                put(from, u, floor);
                put(u.max(from), v, top);
                from = v.max(from);
            }
            put(from, len, floor);
        }
        out
    }
}

/// `ring` with the strips under the walls along `open`, and a little more.
fn with_walls(ring: &[Vec2], open: &[Open]) -> Vec<Vec<Vec2>> {
    let quad = |o: &Open| {
        let dir = (o.b - o.a).normalized();
        let more = |by: Option<f64>| by.map_or(0.0, |t| t + 2.0 * PAST);
        let (from, to) = (o.a - dir * more(o.round[0]), o.b + dir * more(o.round[1]));
        let (inner, outer) = (dir.perp() * (PAST / 5.0), -dir.perp() * (o.thick + 2.0 * PAST));
        // Only its own stretch goes in between the walls.
        vec![from + outer, to + outer, to, o.b, o.b + inner, o.a + inner, o.a, from]
    };
    let mut all = vec![ring.to_vec()];
    for o in open {
        let mut shape = quad(o);
        shape.dedup_by(|a, b| a.dist(*b) < 1e-9);
        if let Some(joined) = combined(&all, &[shape], BoolOp::Union) {
            all = joined.concat();
        }
    }
    all
}

/// What is left of the outline `print` beside `garages`: the outlines of the wooden floors, and the garages that lie
/// in the middle of one, with the house all round them.
pub(super) fn beside(print: &Footprint, garages: &[Garage]) -> (Vec<Vec<Beside>>, Vec<Vec<Vec2>>) {
    let whole = || print.edges.iter().map(|e| Beside { wall: Some(e.wall), a: e.a, b: e.b, ..Default::default() }).collect::<Vec<_>>();
    let here: Vec<&Garage> = garages.iter().filter(|g| interior_point(&g.ring).is_some_and(|p| point_in_polygon(&print.outer, p))).collect();
    if here.is_empty() {
        return (vec![whole()], Vec::new());
    }
    let cut = |left: Vec<Vec<Vec<Vec2>>>, g: &&Garage| {
        let one = |piece: &Vec<Vec<Vec2>>| combined(piece, &g.area, BoolOp::Subtract).unwrap_or_else(|| vec![piece.clone()]);
        left.iter().flat_map(one).collect::<Vec<_>>()
    };
    let pieces = here.iter().fold(vec![vec![print.outer.clone()]], cut);
    let mut inner = Vec::new();
    let mut out = Vec::new();
    for piece in pieces {
        let Some(outer) = piece.first().map(|r| without_burrs(straightened(r, ON))).filter(|r| is_a_floor(r)) else { continue };
        inner.extend(piece.iter().skip(1).map(|hole| crate::poly::ensure_ccw(hole)));
        out.push(without_steps(print, outer));
    }
    (out, inner)
}

/// Whether `ring` is more than what lies under a wall.
fn is_a_floor(ring: &[Vec2]) -> bool {
    let round: f64 = sides(ring).map(|(a, b)| a.dist(b)).sum();
    let area = polygon_area(ring);
    ring.len() >= 3 && area > LEAST_FLOOR && 2.0 * area / round > NARROWEST
}

fn bounds_of(ring: &[Vec2]) -> Bounds {
    let start = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    ring.iter().fold(start, |(a, b), p| (Vec2::new(a.x.min(p.x), a.y.min(p.y)), Vec2::new(b.x.max(p.x), b.y.max(p.y))))
}

/// The outline of a straight wall from `a` to `b`.
fn body(a: Vec2, b: Vec2, half: f64) -> Vec<Vec2> {
    let out = (b - a).normalized().perp() * half;
    vec![a - out, b - out, b + out, a + out]
}

/// `ring` without the points that lie on a straight line between those beside them, or no further off it than `off`.
fn straightened(ring: &[Vec2], off: f64) -> Vec<Vec2> {
    let mut out = ring.to_vec();
    let mut k = 0;
    while k < out.len() && out.len() > 3 {
        let (a, b, c) = (out[(k + out.len() - 1) % out.len()], out[k], out[(k + 1) % out.len()]);
        let on_line = (c - a).normalized().cross(b - a).abs() < off && (b - a).dot(c - b) > 0.0;
        if on_line || a.dist(b) < off {
            out.remove(k);
            k = k.saturating_sub(1);
        } else {
            k += 1;
        }
    }
    out
}

/// `ring` with one corner where two or three edges of a few centimetres stand between two sides: what the thicknesses of
/// the walls that meet there leave of them.
fn without_burrs(mut ring: Vec<Vec2>) -> Vec<Vec2> {
    let mut k = 0;
    while k < ring.len() && ring.len() > 5 {
        let n = ring.len();
        let at = |by: usize| ring[(k + by) % n];
        let small = |by: usize| at(by).dist(at(by + 1)) < BURR;
        let run = (1..4).take_while(|by| small(*by)).count();
        let ways = ((at(1) - at(0)).normalized(), (at(run + 2) - at(run + 1)).normalized());
        let turn = ways.0.cross(ways.1);
        let corner = at(1) + ways.0 * ((at(run + 1) - at(1)).cross(ways.1) / turn);
        if run < 2 || small(0) || small(run + 1) || turn.abs() < 0.3 || corner.dist(at(1)) > STEP.0 {
            k += 1;
            continue;
        }
        let gone: Vec<usize> = (2..=run + 1).map(|by| (k + by) % n).collect();
        ring[(k + 1) % n] = corner;
        ring = ring.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, p)| p).collect();
        k = 0;
    }
    ring
}

/// The edges of the floor `ring`, a piece of `print`, without the small steps beside a garage.
fn without_steps(print: &Footprint, mut ring: Vec<Vec2>) -> Vec<Beside> {
    let edges = |ring: &[Vec2]| sides(ring).flat_map(|e| of_print(print, e)).collect::<Vec<Beside>>();
    for _ in 0..ring.len() {
        let all = edges(&ring);
        let Some(less) = (0..all.len()).find_map(|k| without_step(&all, k)) else { break };
        ring = straightened(&less, ON);
    }
    edges(&ring)
}

/// `all` without the step at the edge `k`: of the two edges beside it that go the same way the short one that lies further
/// out moves in to the line of the other.
fn without_step(all: &[Beside], k: usize) -> Option<Vec<Vec2>> {
    let n = all.len();
    let at = |by: usize| all[(k + by) % n];
    let way = |e: &Beside| (e.b - e.a).normalized();
    let (last, step, next) = (at(n - 1), at(0), at(1));
    let deep = (step.b - step.a).dot(way(&last).perp());
    if n < 6 || !(step.garage && last.garage && next.garage) || deep.abs() > STEP.0 || way(&last).cross(way(&next)).abs() > ALONGSIDE {
        return None;
    }
    let short = |e: &Beside| e.a.dist(e.b) < STEP.1;
    // The corner at the far end of the short one goes to where the edge past it meets the other line.
    let (gone, corner, line) = if deep > ON && short(&last) {
        ([(k + n - 1) % n, k], at(n - 2), next)
    } else if deep < -ON && short(&next) {
        ([(k + 1) % n, (k + 2) % n], at(2), last)
    } else {
        return None;
    };
    let across = way(&corner).cross(way(&line));
    if across.abs() < 0.3 {
        return None;
    }
    let to = corner.a + way(&corner) * ((line.a - corner.a).cross(way(&line)) / across);
    let kept_corner = if deep > 0.0 { gone[0] } else { gone[1] };
    let on_line = if deep > 0.0 { gone[1] } else { gone[0] };
    Some((0..n).filter(|i| *i != on_line).map(|i| if i == kept_corner { to } else { all[i].a }).filter(|p| p.is_finite()).collect())
}

/// The line from `a` to `b` round a floor in edges: the stretches on the outline `print` of the building, each with its
/// wall, and between them those beside a garage. A stretch no longer than the end of a wall goes with the one before it.
fn of_print(print: &Footprint, (a, b): (Vec2, Vec2)) -> Vec<Beside> {
    let (dir, len) = ((b - a).normalized(), a.dist(b));
    let on_line = |p: Vec2| dir.cross(p - a).abs() < 2.0 * ON;
    let mut own: Vec<(f64, f64, ArchId)> = print
        .edges
        .iter()
        .filter(|e| on_line(e.a) && on_line(e.b) && (e.b - e.a).dot(dir) > 0.0)
        .map(|e| (at_least(e.a, a, dir), (e.b - a).dot(dir).min(len), e.wall))
        .filter(|(u, v, _)| v - u > STEP.1.min(len / 2.0))
        .collect();
    own.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut out: Vec<Beside> = Vec::new();
    let mut put = |wall: Option<ArchId>, u: f64, v: f64| {
        let end = |t: f64| {
            if t <= 0.0 {
                a
            } else if t >= len {
                b
            } else {
                a + dir * t
            }
        };
        out.push(Beside { wall, a: end(u), b: end(v), garage: wall.is_none(), ..Default::default() });
    };
    let mut from = 0.0;
    for (n, (u, v, wall)) in own.iter().enumerate() {
        let start = if u - from > STEP.1 { *u } else { from };
        if start > from {
            put(None, from, start);
        }
        let next = own.get(n + 1).map_or(len, |o| o.0);
        from = if next - v > STEP.1 { *v } else { next };
        put(Some(*wall), start, from);
    }
    if from < len {
        put(None, from, len);
    }
    out
}

fn at_least(p: Vec2, a: Vec2, dir: Vec2) -> f64 {
    (p - a).dot(dir).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_under_a_wall_is_no_floor_however_long_it_is() {
        let strip = |long: f64, wide: f64| [(0.0, 0.0), (long, 0.0), (long, wide), (0.0, wide)].map(|(x, y)| Vec2::new(x, y));
        assert!(!is_a_floor(&strip(4.6, 0.12)) && !is_a_floor(&strip(20.0, 0.3)) && !is_a_floor(&strip(0.6, 0.6)));
        assert!(is_a_floor(&strip(1.5, 0.9)) && is_a_floor(&strip(9.0, 0.6)));
    }

    #[test]
    fn a_corner_with_two_short_edges_is_one_corner() {
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (3.98, 3.0), (3.98, 3.02), (0.0, 3.02), (0.0, 2.0), (-1.0, 2.0), (-1.0, 0.0)];
        let out = without_burrs(ring.map(|(x, y)| Vec2::new(x, y)).to_vec());
        assert!(out.len() == 7 && out.iter().any(|p| p.dist(Vec2::new(4.0, 3.02)) < 1e-9), "{out:?}");
        // A step in one line and a corner of three long sides stay.
        let step = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (3.97, 2.0), (3.97, 3.0), (0.0, 3.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        assert_eq!(without_burrs(step.clone()), step);
    }
}
