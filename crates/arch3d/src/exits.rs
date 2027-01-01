//! Where one looks out of a building: the faces a line of sight from a room crosses on its way into the open
//! air. A window, an open doorway, a glass wall, a bay's panels, a dormer's window and a skylight each have
//! one just past their glass, as wide as the hole and not as the glass, so what shows beside a pane
//! is as much outside as what shows through it.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use cadcraft_arch::dormer::Built;
use cadcraft_arch::projection::{ProjectionSpec, outward_normal, projection_chain};
use cadcraft_arch::roof::Footprint;
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::curve::WallPath;
use cadcraft_doc::arch::{ArchModel, Opening, OpeningKind, OpeningTop, Wall, is_glass_type};
use cadcraft_geom::Vec2;

use crate::projecting::{PANEL_FRAME, PANEL_GLASS};
use crate::spaces::Space;

/// A flat face with four sides through which one looks out: a corner and the two sides from it. Outside is where
/// `along` x `up` points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Exit {
    pub corner: [f64; 3],
    pub along: [f64; 3],
    pub up: [f64; 3],
}

/// How far past the outer face of the glass, or of the wall where there is none (metres).
pub(crate) const PAST: f64 = 0.004;
/// How far past the edges of a hole or a glass wall, in the solid wall round it.
const ASIDE: f64 = 0.02;
/// How far off a wall's face its side is looked at.
const LOOK: f64 = 0.1;
/// Half the thickness of an opening's pane.
const HALF_PANE: f64 = 0.003;
/// A glass wall and a curved one are looked at every so far along.
const STEP: f64 = 0.25;
/// What is walled in all round and no deeper than this behind an opening is a closet and not the open air, though
/// it is no room of the document.
const CLOSET: f64 = 1.0;
/// Two walls side by side with no more than this between them are one double wall.
const DOUBLE: f64 = 0.2;

impl Exit {
    /// The face with a corner at `corner` and the next ones along its two sides at `next` and `over`.
    pub(crate) fn through(corner: [f64; 3], next: [f64; 3], over: [f64; 3]) -> Exit {
        let from = |p: [f64; 3]| [p[0] - corner[0], p[1] - corner[1], p[2] - corner[2]];
        Exit { corner, along: from(next), up: from(over) }
    }

    /// The upright face over `a`-`b` between the heights `z`; outside is on the right of that way.
    fn upright(a: Vec2, b: Vec2, z: [f64; 2]) -> Option<Exit> {
        let exit = Exit::through([a.x, a.y, z[0]], [b.x, b.y, z[0]], [a.x, a.y, z[1]]);
        ((b - a).len() > 1e-6 && z[1] - z[0] > 1e-6).then_some(exit).filter(Exit::is_finite)
    }

    fn is_finite(&self) -> bool {
        self.corner.iter().chain(&self.along).chain(&self.up).all(|v| v.is_finite())
    }
}

/// The ways out of a building, and the bays of its windows: the places before their panels are indoors, though
/// under no room's ceiling.
#[derive(Clone, Debug, Default)]
pub(crate) struct Outlook {
    pub exits: Vec<Exit>,
    pub bays: Vec<Space>,
}

/// The outlook of `model`, whose spaces under a ceiling are `rooms` and whose standing dormers are `dormers`.
pub(crate) fn of<'a>(model: &ArchModel, rooms: &[Space], dormers: impl Iterator<Item = &'a Built>) -> Outlook {
    let mut out = Outlook::default();
    if rooms.is_empty() {
        return out;
    }
    let plan = Plan { model, rooms, stretches: OnceCell::new(), straight: OnceCell::new(), footprints: RefCell::default() };
    for o in &model.openings {
        plan.opening(o, &mut out);
    }
    out.exits.extend(model.walls.iter().flat_map(|w| plan.glass_wall(w).unwrap_or_default()));
    out.exits.extend(dormers.filter_map(crate::dormer::exit).filter(Exit::is_finite));
    out
}

struct Plan<'a> {
    model: &'a ArchModel,
    rooms: &'a [Space],
    /// The walls, in straight stretches.
    stretches: OnceCell<Vec<Stretch>>,
    /// The model with its roofs in straight planes, and the footprint of each level, for walls that follow a roof.
    straight: OnceCell<Cow<'a, ArchModel>>,
    footprints: RefCell<BTreeMap<u32, Option<Footprint>>>,
}

/// A straight stretch of a wall: its centre line, half its thickness, and between which heights it stands.
struct Stretch {
    wall: ArchId,
    from: Vec2,
    run: Vec2,
    half: f64,
    z: [f64; 2],
}

impl Stretch {
    /// Whether it stands at all heights from `z[0]` to `z[1]`.
    fn stands(&self, z: [f64; 2]) -> bool {
        self.z[0] <= z[0] && self.z[1] >= z[1] - 0.01
    }

    /// Where the way from `p` in the direction `d` crosses the centre line: how far off, and how far along it, 0 to 1.
    fn crossed(&self, p: Vec2, d: Vec2) -> Option<(f64, f64)> {
        let across = d.cross(self.run);
        let to = self.from - p;
        (across.abs() > 1e-9).then(|| (to.cross(self.run) / across, to.cross(d) / across))
    }

    fn holds(&self, p: Vec2) -> bool {
        cadcraft_arch::poly::point_segment_dist(p, self.from, self.from + self.run) <= self.half
    }
}

/// What is beside a wall.
#[derive(Clone, Copy, PartialEq)]
enum Beside {
    Indoors,
    Outdoors,
    /// A wall that ends there, which says nothing about what is on its two sides.
    Wall,
}

/// A part of a wall one may look through: the wall, its thickness there, and the height at which its sides are
/// looked at with the height of its head.
struct Hole<'a> {
    wall: ArchId,
    path: &'a WallPath,
    thickness: f64,
    z: [f64; 2],
}

/// A face along a wall: the stretch of the wall, which side of it is outside (1 its left, -1 its right), how far
/// towards that side it is off the wall's centre line, and between which heights.
struct Face {
    from: f64,
    to: f64,
    side: f64,
    out: f64,
    z: [f64; 2],
}

impl Plan<'_> {
    fn stretches(&self) -> &[Stretch] {
        self.stretches.get_or_init(|| {
            let of = |w: &Wall| {
                let (path, (z0, z1)) = (w.path()?, crate::wall_span(self.model, w)?);
                let of = |ends: &[Vec2]| {
                    let (from, to) = (*ends.first()?, *ends.get(1)?);
                    Some(Stretch { wall: w.id, from, run: to - from, half: w.thickness / 2.0, z: [z0, z1] })
                };
                Some(path.points().windows(2).filter_map(of).collect::<Vec<_>>())
            };
            self.model.walls.iter().filter_map(of).flatten().filter(|s| s.run.len() > 1e-9).collect()
        })
    }

    /// Whether `p`, on the side of a wall that `out` points to, is in a closet that is no room of the document: walled
    /// in all round up to the head of the opening, which a railing or a garden fence is not.
    fn in_closet(&self, p: Vec2, z: [f64; 2], out: Vec2) -> bool {
        // Lines that end at each other's faces still meet.
        let hit = |s: &Stretch, d: Vec2, reach: f64| {
            let slack = 0.1 / s.run.len();
            s.crossed(p, d).is_some_and(|(t, u)| t > 0.0 && t <= reach && (-slack..=1.0 + slack).contains(&u))
        };
        let ahead = |d: Vec2, reach: f64| self.stretches().iter().any(|s| s.stands(z) && hit(s, d, reach));
        ahead(out, CLOSET) && (0..64).all(|k| ahead(Vec2::from_angle(f64::from(k) * std::f64::consts::PI / 32.0), 20.0))
    }

    /// What is `u` along a wall on its left (`side` 1) or its right (-1).
    fn beside(&self, hole: &Hole, u: f64, side: f64) -> Beside {
        let (middle, along) = hole.path.at(u);
        let (out, face) = (along.perp() * side, hole.thickness / 2.0);
        let p = middle + out * (face + LOOK);
        if self.rooms.iter().any(|r| r.holds(p, hole.z[0])) {
            return Beside::Indoors;
        }
        let others = || self.stretches().iter().filter(|s| s.wall != hole.wall);
        // Another wall right in front, as where each of two rooms has its own: what is past that is seen through a
        // hole in it, which has an exit of its own.
        let doubled = |s: &Stretch| {
            let parallel = along.cross(s.run).abs() < 0.25 * s.run.len();
            let before = |(t, u): (f64, f64)| t > face / 2.0 && t - s.half < face + DOUBLE && (0.0..=1.0).contains(&u);
            parallel && s.stands(hole.z) && s.crossed(middle, out).is_some_and(before)
        };
        if others().any(doubled) {
            Beside::Indoors
        } else if others().any(|s| s.stands([hole.z[0]; 2]) && s.holds(p)) {
            Beside::Wall
        } else if self.in_closet(p, hole.z, out) {
            Beside::Indoors
        } else {
            Beside::Outdoors
        }
    }

    /// Which side of a wall is outdoors `u` along it, the other being indoors: 1 its left, -1 its right, 0 none. `None`
    /// where a wall ends there.
    fn open_side(&self, hole: &Hole, u: f64) -> Option<f64> {
        match (self.beside(hole, u, 1.0), self.beside(hole, u, -1.0)) {
            (Beside::Wall, _) | (_, Beside::Wall) => None,
            (Beside::Indoors, Beside::Outdoors) => Some(-1.0),
            (Beside::Outdoors, Beside::Indoors) => Some(1.0),
            _ => Some(0.0),
        }
    }

    /// The stretches between `from` and `to` along a wall that lead outdoors, each with its open side. A stretch goes on
    /// past a wall that ends in the middle of it, and into the one it ends at; the first and the last reach
    /// `ends`.
    fn open_stretches(&self, hole: &Hole, [from, to]: [f64; 2], ends: [f64; 2]) -> Vec<[f64; 3]> {
        let steps = ((to - from) / STEP).ceil().clamp(4.0, 4000.0);
        let at = |k: u32| from + (f64::from(k) + 0.5) * (to - from) / steps;
        let seen: Vec<(f64, f64)> = (0..steps as u32).filter_map(|k| Some((at(k), self.open_side(hole, at(k))?))).collect();
        // Where what is at `is` ends on the way to `not`.
        let edge = |mut is: f64, mut not: f64, side: f64| {
            for _ in 0..12 {
                let middle = (is + not) / 2.0;
                if self.open_side(hole, middle) == Some(side) { is = middle } else { not = middle }
            }
            is + ASIDE.copysign(not - is)
        };
        let mut out = Vec::new();
        let mut before = None;
        let mut runs = seen.chunk_by(|a, b| a.1 == b.1).peekable();
        while let Some(run) = runs.next() {
            let (Some(&(first, side)), Some(&(last, _))) = (run.first(), run.last()) else { continue };
            if side != 0.0 {
                let next = runs.peek().and_then(|r| r.first());
                out.push([before.map_or(ends[0], |b| edge(first, b, side)), next.map_or(ends[1], |n| edge(last, n.0, side)), side]);
            }
            before = Some(last);
        }
        out
    }

    fn opening(&self, o: &Opening, out: &mut Outlook) -> Option<()> {
        if o.kind == OpeningKind::Niche || !(o.width > 0.0 && o.height > 0.0 && [o.width, o.height, o.offset, o.sill].iter().all(|v| v.is_finite())) {
            return None;
        }
        let wall = self.model.wall(o.host)?;
        let (base, top) = crate::opening_span(self.model, wall, o)?;
        let head = match o.top {
            OpeningTop::Roof => self.wall_top(wall, base, top),
            _ => (base + o.sill + o.height).min(top),
        };
        let z = [base + o.sill, head];
        let path = &wall.path()?;
        let hole = Hole { wall: wall.id, path, thickness: wall.thickness, z: [(z[0] + z[1]) / 2.0, head.min(top)] };
        // The hole in the wall is larger than the opening, and the frame does not fill it.
        let allowance = cadcraft_arch::opening::cut_allowance(o);
        let of = |half: f64| [o.offset - half, o.offset + half];
        let open = self.open_stretches(&hole, of(o.width / 2.0), of((o.width + allowance) / 2.0 + ASIDE));
        let panes = crate::opening_parts::panes(self.model, o);
        // A bay, box or bow stands out on the wall's right.
        if !panes.is_empty()
            && open.iter().any(|[.., side]| *side < 0.0)
            && let Some(spec) = crate::opening_parts::projection_spec(o)
        {
            out.exits.extend(panes.iter().filter_map(of_panel));
            out.bays.extend(bay(o, wall, &spec, z));
            return Some(());
        }
        let (middle, ahead) = path.at(o.offset);
        let face = wall.thickness / 2.0;
        for [from, to, side] in open {
            let off = |p: &crate::opening_parts::Pane| (Vec2::new(p.centre[0], p.centre[1]) - middle).dot(ahead.perp()) * side + HALF_PANE;
            let past = panes.iter().map(off).reduce(f64::max).unwrap_or(face).min(face) + PAST;
            out.exits.extend(along(path, &Face { from, to, side, out: past, z: [z[0] - ASIDE, z[1] + allowance + ASIDE] }));
        }
        Some(())
    }

    /// The highest place of a wall whose top follows the roof.
    fn wall_top(&self, wall: &Wall, base: f64, top: f64) -> f64 {
        if self.model.roofs.is_empty() {
            return top;
        }
        let straight = self.straight.get_or_init(|| cadcraft_arch::roof_parts::straight(self.model));
        let mut footprints = self.footprints.borrow_mut();
        let level = footprints.entry(wall.base_level).or_insert_with(|| cadcraft_arch::roof::level_footprint(self.model, wall.base_level));
        let line = crate::walls::roof_top_polyline_in(straight, level.as_ref(), wall, base, top);
        line.iter().flatten().map(|p| base + p.y).fold(top, f64::max)
    }

    fn glass_wall(&self, wall: &Wall) -> Option<Vec<Exit>> {
        let lower = is_glass_type(&wall.wall_type);
        if !lower && !wall.upper_is_glass() {
            return None;
        }
        let (base, top) = crate::wall_span(self.model, wall)?;
        let split = wall.split.as_ref();
        let thickness = split.map_or(wall.thickness, |s| if lower { s.upper_thickness.max(wall.thickness) } else { s.upper_thickness });
        let z = [if lower { base } else { base + split?.height }, self.wall_top(wall, base, top)];
        let path = &wall.path()?;
        let head = z[1].min(top);
        let hole = Hole { wall: wall.id, path, thickness, z: [(z[0] + head) / 2.0, head] };
        let (length, past) = (path.length(), thickness / 2.0 + PAST);
        // Walls that meet at a corner have no gap there.
        let open = self.open_stretches(&hole, [0.0, length], [-past, length + past]);
        let face = |[from, to, side]: [f64; 3]| Face { from, to, side, out: past, z: [z[0] - ASIDE, z[1] + ASIDE] };
        Some(open.into_iter().flat_map(|s| along(path, &face(s))).collect())
    }
}

/// The space before the panels of a window that stands out of `wall`, and in the hole behind it, between the heights `z`.
fn bay(o: &Opening, wall: &Wall, spec: &ProjectionSpec, z: [f64; 2]) -> Option<Space> {
    let (a, b) = crate::opening_parts::projection_ends(o, wall);
    let mut ring = projection_chain(spec, a, b)?;
    let back = outward_normal(a, b)? * -wall.thickness;
    ring.extend([b + back, a + back]);
    Space::new(ArchId::default(), &[&ring], z[0], [0.0, 0.0, z[1]])
}

/// The exits on `face`, one for a straight wall.
fn along(path: &WallPath, face: &Face) -> Vec<Exit> {
    let mut line = path.line(face.from, face.to, face.side * face.out);
    if face.side > 0.0 {
        line.reverse();
    }
    line.windows(2).filter_map(|w| Exit::upright(*w.first()?, *w.get(1)?, face.z)).collect()
}

/// The exit on a panel of a window that stands out of its wall.
fn of_panel(p: &crate::opening_parts::Pane) -> Option<Exit> {
    let out = Vec2::new(p.normal[0], p.normal[1]);
    let middle = Vec2::new(p.centre[0], p.centre[1]) + out * (PANEL_GLASS / 2.0 + PAST);
    let half = out.perp() * (p.width / 2.0 + ASIDE);
    let reach = p.height / 2.0 + PANEL_FRAME;
    Exit::upright(middle - half, middle + half, [p.centre[2] - reach, p.centre[2] + reach])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use cadcraft_doc::arch::curve::OvalArc;
    use cadcraft_doc::arch::{GLASS_THICKNESS, GLASS_WALL_TYPE, Level, Room, WallSplit};

    fn room(id: u32, x: [f64; 2], y: [f64; 2]) -> Room {
        let polygon = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| Vec2::new(x[i], y[j])).to_vec();
        Room { id: ArchId(id), polygon, ..Default::default() }
    }

    fn wall(id: u32, a: [f64; 2], b: [f64; 2]) -> Wall {
        let (start, end) = (Vec2::new(a[0], a[1]), Vec2::new(b[0], b[1]));
        Wall { id: ArchId(id), start, end, thickness: 0.2, height: 2.4, ..Default::default() }
    }

    /// Two rooms side by side, the first from x = 0 to 5 and the second to 10, both from y = 0 to 4, with walls round them.
    fn house() -> ArchModel {
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        m.rooms = vec![room(1, [0.0, 4.9], [0.0, 4.0]), room(2, [5.1, 10.0], [0.0, 4.0])];
        m.walls = vec![
            wall(1, [-0.1, -0.1], [10.1, -0.1]),
            wall(2, [10.1, -0.1], [10.1, 4.1]),
            wall(3, [10.1, 4.1], [-0.1, 4.1]),
            wall(4, [-0.1, 4.1], [-0.1, -0.1]),
            wall(5, [5.0, 0.0], [5.0, 4.0]),
        ];
        m
    }

    fn opening(host: u32, offset: f64, kind: OpeningKind) -> Opening {
        let id = ArchId(host * 100 + (offset * 10.0) as u32);
        Opening { id, host: ArchId(host), offset, width: 1.2, height: 1.4, sill: 0.8, kind, ..Default::default() }
    }

    fn exits(m: &ArchModel) -> Vec<Exit> {
        Scene3d::build(m).exits
    }

    /// Where the way from `a` to `b` leaves by `e`.
    fn leaves(e: &Exit, a: [f64; 3], b: [f64; 3]) -> bool {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (u, v, d) = (e.along, e.up, sub(b, a));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let t = dot(sub(e.corner, a), n) / dot(d, n);
        let q = [0, 1, 2].map(|k| a[k] + d[k] * t - e.corner[k]);
        let (s, r) = (dot(q, u) / dot(u, u), dot(q, v) / dot(v, v));
        dot(d, n) > 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&r)
    }

    fn out(m: &ArchModel, a: [f64; 3], b: [f64; 3]) -> bool {
        exits(m).iter().any(|e| leaves(e, a, b))
    }

    #[test]
    fn one_leaves_by_the_window_and_not_through_the_next_room() {
        for turned in [false, true] {
            let mut m = house();
            if turned {
                for w in &mut m.walls {
                    std::mem::swap(&mut w.start, &mut w.end);
                }
            }
            let x = if turned { 7.6 } else { 2.6 };
            m.openings = vec![opening(1, x, OpeningKind::Window), opening(5, 2.0, OpeningKind::Window), opening(3, 3.0, OpeningKind::Niche)];
            let found = exits(&m);
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(out(&m, [2.5, 2.0, 1.5], [2.5, -3.0, 1.5]) && !out(&m, [2.5, -3.0, 1.5], [2.5, 2.0, 1.5]), "outwards only: {found:?}");
            assert!(!out(&m, [2.0, 2.0, 1.5], [8.0, 2.0, 1.5]), "the next room");
            // Past the glass, within the wall, and over the whole hole, which is 6 cm wider to each side.
            let glass = crate::opening_parts::panes(&m, &m.openings[0]);
            let last = glass.iter().map(|p| p.centre[1]).fold(f64::INFINITY, f64::min);
            let at = found[0].corner[1];
            assert!(at < last - HALF_PANE && at > -0.2 - 2.0 * PAST, "{at}, and the glass is at {last}");
            for x in [1.85, 3.15] {
                assert!(out(&m, [x, -0.05, 1.5], [x, -3.0, 1.5]), "the edge of the hole at {x}");
            }
        }
    }

    /// Two corner windows give two exits that meet at the corner: light comes out of both walls,
    /// and not below the sill.
    #[test]
    fn corner_windows_have_two_exits_that_meet() {
        use cadcraft_doc::arch::{CornerWindow, WallEnd};
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        m.walls = vec![
            Wall {
                id: ArchId(0),
                start: Vec2::new(0.0, 0.0),
                end: Vec2::new(10.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Default::default()
            },
            Wall {
                id: ArchId(1),
                start: Vec2::new(10.0, 0.0),
                end: Vec2::new(10.0, 8.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Default::default()
            },
            Wall {
                id: ArchId(2),
                start: Vec2::new(10.0, 8.0),
                end: Vec2::new(0.0, 8.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Default::default()
            },
            Wall {
                id: ArchId(3),
                start: Vec2::new(0.0, 8.0),
                end: Vec2::new(0.0, 0.0),
                thickness: 0.2,
                height: 2.7,
                exterior: true,
                ..Default::default()
            },
        ];
        m.rooms = vec![Room {
            id: ArchId(0),
            polygon: vec![Vec2::new(0.1, 0.1), Vec2::new(9.9, 0.1), Vec2::new(9.9, 7.9), Vec2::new(0.1, 7.9)],
            ..Default::default()
        }];
        let mut a = Opening {
            id: ArchId(0),
            host: ArchId(0),
            offset: 9.4,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            corner: Some(Box::new(CornerWindow { other: ArchId(1), end: WallEnd::End, post: 0.0, ..Default::default() })),
            ..Default::default()
        };
        let mut b = Opening {
            id: ArchId(1),
            host: ArchId(1),
            offset: 0.6,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: OpeningKind::Window,
            corner: Some(Box::new(CornerWindow { other: ArchId(0), end: WallEnd::Start, post: 0.0, ..Default::default() })),
            ..Default::default()
        };
        a.style = "slider".into();
        b.style = "slider".into();
        m.openings = vec![a, b];
        let found = exits(&m);
        assert!(found.len() >= 2, "two exits for the corner pair: {found:?}");
        assert!(out(&m, [9.0, 1.0, 1.5], [11.0, -2.0, 1.5]), "out through the south window: {found:?}");
        assert!(out(&m, [9.0, 1.0, 1.5], [12.0, 1.5, 1.5]), "out through the east window: {found:?}");
        assert!(!out(&m, [9.0, 1.0, 0.5], [11.0, -2.0, 0.5]), "below the sill");
    }

    /// An open doorway has its exit on the outer face of the wall.
    #[test]
    fn an_opening_without_glass_ends_at_the_wall() {
        let mut m = house();
        m.openings = vec![Opening { sill: 0.0, height: 2.1, ..opening(1, 2.6, OpeningKind::CasedOpening) }];
        let found = exits(&m);
        assert!(found.len() == 1 && (found[0].corner[1] + 0.2 + PAST).abs() < 1e-9, "{found:?}");
    }

    /// Behind one glass wall there may be a room and, beside it, the garden; in a split wall the glass counts.
    #[test]
    fn a_glass_wall_is_an_exit_where_the_open_air_is_behind_it() {
        let mut m = house();
        m.rooms.push(room(3, [0.0, 4.9], [-3.0, -0.12]));
        let glass = |w: &Wall| Wall { wall_type: GLASS_WALL_TYPE.into(), thickness: GLASS_THICKNESS, ..w.clone() };
        m.walls[0] = glass(&m.walls[0]);
        assert!(!out(&m, [2.0, 2.0, 1.2], [2.0, -2.0, 1.2]) && out(&m, [8.0, 2.0, 1.2], [8.0, -2.0, 1.2]));
        assert_eq!(exits(&m).len(), 1, "one face for a straight stretch");
        let split =
            serde_json::from_value::<WallSplit>(serde_json::json!({"height": 1.0, "upper": GLASS_WALL_TYPE, "upperThickness": GLASS_THICKNESS}))
                .unwrap();
        m.walls[0] = Wall { split: Some(split), ..wall(1, [-0.1, -0.1], [10.1, -0.1]) };
        assert!(out(&m, [8.0, 2.0, 1.2], [8.0, -2.0, 1.2]) && !out(&m, [8.0, 2.0, 0.8], [8.0, -2.0, 0.8]));
    }

    /// A glass wall under a gable is an exit up to the ridge.
    #[test]
    fn a_glass_gable_is_an_exit_to_its_top() {
        use cadcraft_doc::arch::{Roof, RoofDirective};
        let mut m = house();
        m.rooms = vec![Room { flat_ceiling: false, ..room(1, [0.0, 10.0], [0.0, 4.0]) }];
        m.walls.pop();
        for (k, w) in m.walls.iter_mut().enumerate() {
            w.exterior = true;
            if k % 2 == 1 {
                (w.wall_type, w.thickness, w.roof_directive) = (GLASS_WALL_TYPE.into(), GLASS_THICKNESS, RoofDirective::Gable);
            }
        }
        let seed = Roof { pitch_rise: 12.0, pitch_run: 12.0, overhang: 0.3, thickness: 0.2, ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
        m.push_roof(roof);
        assert!(out(&m, [8.0, 2.0, 1.5], [14.0, 2.0, 5.0]), "{:?}", exits(&m));
        assert_eq!(exits(&m).len(), 2);
    }

    /// A curved glass wall and a window in a curved wall have their exits on the curve.
    #[test]
    fn exits_follow_a_curved_wall() {
        let on = |r: f64, a: f64| Vec2::from_angle(a) * r;
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        m.rooms =
            vec![Room { polygon: (0..48).map(|k| on(2.9, f64::from(k) * std::f64::consts::TAU / 48.0)).collect(), ..room(1, [0.0; 2], [0.0; 2]) }];
        let mut w = wall(1, [3.0, 0.0], [-3.0, 0.0]);
        assert!(w.set_arc(&OvalArc::through(on(3.0, 0.0), on(3.0, 1.5), on(3.0, 3.0)).unwrap()));
        m.walls = vec![w.clone()];
        let ways = |m: &ArchModel| -> Vec<bool> {
            (1..29).map(|k| f64::from(k) * 0.1).map(|a| (on(1.0, a), on(6.0, a))).map(|(p, q)| out(m, [p.x, p.y, 1.5], [q.x, q.y, 1.5])).collect()
        };
        assert!(ways(&m).iter().all(|w| !w));
        m.openings = vec![Opening { width: 3.0, ..opening(1, 4.5, OpeningKind::Window) }];
        // 3 m of the curve are an angle of 1 round its middle at 1.5.
        let through = ways(&m);
        assert!((0..28).all(|k| through[k] == (9..=19).contains(&k)), "{through:?} {:?}", exits(&m));
        m.openings.clear();
        for p in &mut m.rooms[0].polygon {
            *p = *p * (2.99 / 2.9);
        }
        m.walls = vec![Wall { wall_type: GLASS_WALL_TYPE.into(), thickness: GLASS_THICKNESS, ..w }];
        assert!(ways(&m).iter().all(|w| *w));
    }

    /// Walled in all round and not a metre deep, it is a closet; with an open end, or deeper, it is outdoors.
    #[test]
    fn a_closet_that_is_no_room_is_not_outdoors() {
        for (depth, end, want) in [(0.55, true, false), (0.55, false, true), (2.0, true, true)] {
            let mut m = house();
            let y = 4.1 + depth;
            m.walls.extend([wall(6, [1.0, 4.1], [1.0, y]), wall(7, [1.0, y], [4.0, y])]);
            if end {
                m.walls.push(wall(8, [4.0, y], [4.0, 4.1]));
            }
            m.openings = vec![opening(3, 7.6, OpeningKind::Door)];
            assert_eq!(out(&m, [2.5, 2.0, 1.5], [2.5, 4.4, 1.5]), want, "{depth} m deep, closed {end}: {:?}", exits(&m));
        }
        // What one sees through the closet's own window is outside.
        let mut m = house();
        m.walls.extend([wall(6, [1.0, 4.1], [1.0, 4.65]), wall(7, [1.0, 4.65], [4.0, 4.65]), wall(8, [4.0, 4.65], [4.0, 4.1])]);
        m.openings = vec![opening(3, 7.6, OpeningKind::CasedOpening), opening(7, 1.5, OpeningKind::Window)];
        assert!(out(&m, [2.5, 2.0, 1.5], [2.5, 7.0, 1.5]));
        assert_eq!(exits(&m).len(), 1);
    }

    /// The houses of the tests with a third room over the whole length on the other side of wall 3.
    fn three_rooms() -> ArchModel {
        let mut m = house();
        m.rooms.push(room(3, [0.0, 10.0], [4.2, 8.0]));
        m.walls.extend([wall(6, [10.1, 4.1], [10.1, 8.1]), wall(7, [10.1, 8.1], [-0.1, 8.1]), wall(8, [-0.1, 8.1], [-0.1, 4.1])]);
        m
    }

    /// Where a partition ends at the middle of an opening the rooms on its two sides count, and not the partition.
    #[test]
    fn a_partition_at_the_middle_of_an_opening_changes_nothing() {
        for kind in [OpeningKind::Window, OpeningKind::CasedOpening] {
            let mut m = house();
            m.openings = vec![Opening { width: 5.0, ..opening(1, 5.1, kind) }];
            for x in [2.6, 4.8, 5.2, 7.4] {
                assert!(out(&m, [x, 2.0, 1.5], [x, -3.0, 1.5]), "outdoors from both rooms, at {x}: {:?}", exits(&m));
            }
            assert_eq!(exits(&m).len(), 1);
            let mut m = three_rooms();
            m.openings = vec![Opening { width: 3.0, ..opening(3, 5.1, kind) }];
            assert_eq!(exits(&m), [], "from room to room");
        }
    }

    /// One opening may lead into a room and, beside that, into the open air.
    #[test]
    fn an_opening_is_an_exit_where_no_room_is_behind_it() {
        let mut m = house();
        m.rooms.push(room(3, [0.0, 4.9], [4.2, 8.0]));
        m.walls.extend([wall(6, [5.0, 4.1], [5.0, 8.1]), wall(7, [5.0, 8.1], [-0.1, 8.1]), wall(8, [-0.1, 8.1], [-0.1, 4.1])]);
        m.walls.remove(4);
        m.rooms[0] = room(1, [0.0, 10.0], [0.0, 4.0]);
        m.rooms.remove(1);
        m.openings = vec![Opening { width: 4.0, ..opening(3, 5.1, OpeningKind::CasedOpening) }];
        for x in [3.1, 4.0, 4.85, 5.12, 6.0, 6.9] {
            assert_eq!(out(&m, [x, 2.0, 1.5], [x, 7.0, 1.5]), x > 5.0, "at {x}: {:?}", exits(&m));
        }
    }

    /// A glass wall is an exit right up to the walls that meet it, however thick, and one between rooms is none.
    #[test]
    fn a_glass_wall_is_an_exit_up_to_the_walls_that_meet_it() {
        let glass = |w: &Wall| Wall { wall_type: GLASS_WALL_TYPE.into(), thickness: GLASS_THICKNESS, ..w.clone() };
        for (partition, end) in [(0.1, 0.2), (0.3, 0.6), (0.2, 1.1)] {
            let mut m = house();
            m.walls[0] = glass(&m.walls[0]);
            m.walls[4].thickness = partition;
            (m.walls[1].thickness, m.walls[3].thickness) = (end, end);
            m.rooms =
                vec![room(1, [end / 2.0 - 0.1, 5.0 - partition / 2.0], [-0.1, 4.0]), room(2, [5.0 + partition / 2.0, 10.1 - end / 2.0], [-0.1, 4.0])];
            for r in m.rooms.clone() {
                let (a, b) = (r.polygon[0].x, r.polygon[1].x);
                for k in 0..=200 {
                    let x = a + 0.002 + (b - a - 0.004) * f64::from(k) / 200.0;
                    assert!(out(&m, [x, 2.0, 1.2], [x, -2.0, 1.2]), "at {x} between {a} and {b}, walls of {partition} and {end}: {:?}", exits(&m));
                }
            }
            assert_eq!(exits(&m).len(), 1);
            let mut m = three_rooms();
            m.walls[2] = glass(&m.walls[2]);
            m.walls[4].thickness = partition;
            assert_eq!(exits(&m), [], "between rooms");
        }
    }

    /// Two rooms with walls of their own, on each other or with a gap between them: the way through both walls does
    /// not lead outdoors. Out of a double wall one gets at its outer side.
    #[test]
    fn a_double_wall_has_its_exit_on_the_outside() {
        for gap in [0.0, 0.05, 0.15] {
            let mut m = house();
            let x = 5.2 + gap;
            m.rooms[1] = room(2, [x + 0.1, 10.0], [0.0, 4.0]);
            m.walls[0].end.x = 5.0;
            m.walls[2].start.x = 5.0;
            m.walls.extend([wall(6, [x, 0.0], [x, 4.0]), wall(7, [x, -0.1], [10.1, -0.1]), wall(8, [10.1, 4.1], [x, 4.1])]);
            m.openings = [5, 6].map(|host| Opening { sill: 0.0, height: 2.1, ..opening(host, 2.0, OpeningKind::CasedOpening) }).to_vec();
            assert_eq!(exits(&m), [], "from room to room, {gap} m between the walls");

            let mut m = house();
            m.walls.push(wall(6, [-0.1, -0.3 - gap], [10.1, -0.3 - gap]));
            m.openings = [1, 6].map(|host| opening(host, 2.6, OpeningKind::CasedOpening)).to_vec();
            let found = exits(&m);
            assert!(found.len() == 1 && (found[0].corner[1] + 0.4 + gap + PAST).abs() < 1e-9, "{gap} m between the walls: {found:?}");
        }
    }

    /// What is no higher than a railing or a fence does not make a closet of the space behind an opening.
    #[test]
    fn a_balcony_and_a_fenced_yard_are_outdoors() {
        for (kind, sill, height, fence) in
            [(OpeningKind::Door, 0.0, 2.1, 1.07), (OpeningKind::Window, 0.9, 1.2, 1.8), (OpeningKind::Door, 0.0, 2.1, 2.0)]
        {
            let mut m = house();
            let low = |id: u32, a: [f64; 2], b: [f64; 2]| Wall { height: fence, thickness: 0.1, ..wall(id, a, b) };
            m.walls.extend([low(6, [1.0, 4.1], [1.0, 5.0]), low(7, [1.0, 5.0], [4.0, 5.0]), low(8, [4.0, 5.0], [4.0, 4.1])]);
            m.openings = vec![Opening { sill, height, ..opening(3, 7.6, kind) }];
            assert!(out(&m, [2.5, 2.0, 1.5], [2.5, 4.4, 1.5]), "{kind:?} behind {fence} m: {:?}", exits(&m));
        }
    }

    /// The panels of a bay are its exits: its seat and its frames stand before them.
    #[test]
    fn a_bay_ends_at_its_panels() {
        let mut m = house();
        m.openings = vec![Opening { width: 2.4, style: "bay".into(), ..opening(1, 2.6, OpeningKind::Window) }];
        let found = exits(&m);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(out(&m, [2.5, 2.0, 1.5], [2.5, -5.0, 1.5]) && !out(&m, [2.5, 2.0, 1.5], [2.5, -0.4, 1.5]), "the seat is in the bay");
        for k in 0..60 {
            // All round from the middle of the hole.
            let d = Vec2::from_angle(std::f64::consts::PI * (1.02 + 0.96 * f64::from(k) / 59.0)) * 6.0;
            assert!(out(&m, [2.5, -0.21, 1.5], [2.5 + d.x, -0.21 + d.y, 1.5]), "towards {d:?}");
        }
    }

    #[test]
    fn a_dormer_and_a_skylight_are_exits() {
        use cadcraft_doc::arch::{Dormer, DormerKind, Roof, RoofDirective};
        let mut m = house();
        m.rooms = vec![Room { flat_ceiling: false, ..room(1, [0.0, 10.0], [0.0, 12.0]) }];
        m.walls = vec![
            wall(1, [-0.1, -0.1], [10.1, -0.1]),
            wall(2, [10.1, -0.1], [10.1, 12.1]),
            wall(3, [10.1, 12.1], [-0.1, 12.1]),
            wall(4, [-0.1, 12.1], [-0.1, -0.1]),
        ];
        for w in &mut m.walls {
            w.exterior = true;
        }
        (m.walls[1].roof_directive, m.walls[3].roof_directive) = (RoofDirective::Gable, RoofDirective::Gable);
        let seed = Roof { pitch_rise: 9.0, pitch_run: 12.0, overhang: 0.5, thickness: 0.2, ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
        m.push_roof(roof);
        assert_eq!(exits(&m), []);
        m.push_dormer(Dormer { at: Vec2::new(2.5, 2.0), ..Dormer::of(DormerKind::Skylight) });
        m.push_dormer(Dormer { at: Vec2::new(7.0, 2.0), ..Dormer::of(DormerKind::Gable) });
        let scene = Scene3d::build(&m);
        assert_eq!(scene.exits.len(), 2, "{:?} {:?}", scene.exits, cadcraft_arch::dormer::standing_in(&m));
        let panes: Vec<_> = scene.meshes.iter().filter(|x| x.material.contains("glass")).map(|x| x.bounds()).collect();
        assert!(panes.len() >= 2);
        for p in panes {
            // From the room, below and north of the glass, straight on through its middle.
            let to = [0, 1, 2].map(|k| f64::from(p.min[k] + p.max[k]) / 2.0);
            let from = [to[0], to[1] + 0.6, to[2] - 0.6];
            let far = [0, 1, 2].map(|k| from[k] + 2.0 * (to[k] - from[k]));
            assert!(scene.exits.iter().any(|e| leaves(e, from, far)), "{p:?}");
            assert!(!scene.exits.iter().any(|e| leaves(e, from, [0, 1, 2].map(|k| from[k] + 0.9 * (to[k] - from[k])))), "before the glass: {p:?}");
        }
    }

    #[test]
    fn a_broken_opening_is_no_exit() {
        for (offset, width, height) in [(f64::NAN, 1.2, 1.4), (2.6, f64::INFINITY, 1.4), (2.6, 0.0, 1.4), (2.6, 1.2, f64::NAN), (2.6, 1.2, -1.0)] {
            let mut m = house();
            m.openings = vec![Opening { offset, width, height, ..opening(1, 2.6, OpeningKind::CasedOpening) }];
            assert_eq!(exits(&m), []);
        }
    }
}
