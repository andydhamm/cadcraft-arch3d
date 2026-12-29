//! The frame of the flat ceilings under a roof: joists on the plates of the walls, on ledgers where these go higher, or
//! beside the rafters where the ceiling lies above the plates.
//!
//! Rooms with one ceiling height that inside walls part are framed together: [`plan`] finds them and the height of their
//! joists, at which the inside walls end, and [`lay`] lays the joists once the rafters are there.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cadcraft_doc::arch::{ArchId, ArchModel, LumberSize, Room, RoomFraming, RoomType, Wall};
use cadcraft_geom::Vec2;
use cadcraft_geom::bool2d::BoolOp;

use super::floor::area::{Along, Edge, Rings, combined, spread};
use super::floor::field::{Bay, Carrier, Field, Piece};
use super::held;
use super::member::{Framed, Host, Laid, Member, MemberRole, Members, Place, RoofNote};
use super::roof::Rest;
use super::roof::cut::{left_of, sides};
use super::roof::seat::{ON_PLATES, Slopes};
use super::roof::slope::Slope;
use super::storeys::Cap;
use super::{Joists, Timber, WallAt};
use crate::boards::{Board, Seat, Trim};

/// The least stretch of an outside wall with rooms on both sides that makes it an inside one (m).
const AT_A_CORNER: f64 = 0.3;
/// Ceilings nearer than this in height are one (m).
const ONE_HEIGHT: f64 = 2e-3;
/// A side of a room this near to the face of a wall lies on it (m).
const ON_FACE: f64 = 0.015;
/// The studs of an outside wall stand this far behind its inner face (m).
const BEHIND: f64 = 0.013;
/// A wall that ends this far under the joists does not reach them (m).
const SHORT: f64 = 0.35;
/// The least width of a strip beside a wall that gets short joists of its own, over the distance of the joists.
const STRIP: f64 = 1.0;
/// Joists that would run free further than this across the ridge go along it (m).
const FREE_SPAN: f64 = 4.9;
/// Sides that turn by less than this run the same way, as a sine.
const SAME_WAY: f64 = 0.02;
/// A roof that rises less than this lies level over the joists.
const FLAT: f64 = 0.06;
/// How much higher than the lowest plate another one can lie for the joists to be notched over it (m).
const NOTCH: f64 = 0.03;
/// The least height of the end of a joist cut along a rafter (m).
const LEAST_END: f64 = 0.05;
/// How far behind the face of a wall the rim of the floor it stands on lies at most (m).
const PAST_THE_FACE: f64 = 0.15;
/// The least length of a short joist beside a wall (m).
const LEAST_SHORT: f64 = 0.2;
/// The longest header between two joists for others that end short of a wall (m).
const LONGEST_HEADER: f64 = 2.0;
/// How far a joist keeps from where the rafters over it are as low as its top (m).
const CORNER: f64 = 0.04;
/// The heights of two boards beside each other this near do not touch (m).
const CLEAR: f64 = 1e-3;

/// How the joists of some rooms are carried at the outside walls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Held {
    /// On the plates.
    Plates,
    /// On ledgers: the plates are higher.
    #[default]
    Ledgers,
    /// Nailed to the rafters: the plates are lower.
    Rafters,
}

/// What a side of a room meets.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tag {
    a: Vec2,
    b: Vec2,
    along: Along,
    held: bool,
}

/// Rooms whose joists are laid out as one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CeilingIn {
    level: u32,
    /// With their outlines, for the joists to find the room they are over.
    rooms: Vec<(ArchId, Vec<Vec2>)>,
    outline: Vec<Vec<Vec2>>,
    tags: Vec<Tagged>,
    /// The middle of the timber of the walls under it, half its depth and whether they carry the joists.
    walls: Vec<(Vec2, Vec2, f64, Option<bool>)>,
    /// The timber of inside walls that go on up between the joists.
    blocks: Vec<Block>,
    /// The underside of the joists.
    foot: f64,
    held: Held,
    own: RoomFraming,
    /// The storeys over a part of it.
    over: Vec<Vec<Vec2>>,
    /// How far the floors of those may lie behind the outer faces of their walls.
    past: f64,
    slopes: Vec<SlopeIn>,
    /// The plates and beams at the height of the joists' feet.
    rests: Vec<Rest>,
    /// The boards of the roof, which the joists go beside.
    pub roofs: Vec<Members>,
    dormers: Vec<DormerIn>,
}

/// The room in a dormer over a ceiling, how high it is at least, and the wall at its front.
#[derive(Clone, Debug, PartialEq)]
struct DormerIn {
    inside: Vec<Vec2>,
    low: f64,
    front: Rest,
}

/// The timber of a wall that goes up past the joists.
#[derive(Clone, Debug, PartialEq)]
struct Block {
    /// With its last studs at a corner.
    ring: Vec<Vec2>,
    own: Vec<Vec2>,
}

type Tagged = (Vec2, Vec2, bool, bool);

/// The least and the most x, and y.
type Box2 = [(f64, f64); 2];

fn box_of(ring: &[Vec2]) -> Box2 {
    [crate::panelling::extent(ring, Vec2::X), crate::panelling::extent(ring, Vec2::Y)]
}

/// What a ceiling has to know of a slope over it.
#[derive(Clone, Debug, Default, PartialEq)]
struct SlopeIn {
    rings: Vec<Vec<Vec2>>,
    along: Vec2,
    z0: f64,
    grad: Vec2,
    deep: f64,
    spacing: f64,
}

impl SlopeIn {
    fn of(s: &Slope) -> SlopeIn {
        SlopeIn { rings: s.rings.clone(), along: s.along, z0: s.z0, grad: s.grad, deep: s.deep(), spacing: s.spacing }
    }

    fn under(&self, p: Vec2) -> f64 {
        self.z0 + self.grad.dot(p)
    }

    /// The part of it whose underside lies at `z` or higher, or lower.
    fn part(&self, z: f64, higher: bool) -> Vec<Vec<Vec2>> {
        let side = |p: Vec2| if higher { self.under(p) - z } else { z - self.under(p) };
        self.rings.first().map(|r| crate::roof_parts::part_where(r, side)).unwrap_or_default()
    }
}

/// The joists over some rooms.
#[derive(Clone, Debug, Default)]
pub(super) struct CeilingMade {
    pub rooms: BTreeMap<ArchId, Members>,
    pub joists: BTreeMap<ArchId, Joists>,
    pub notes: Vec<RoofNote>,
}

/// The ceilings under the roofs and where the inside walls under them end.
#[derive(Clone, Debug, Default)]
pub(super) struct Plan {
    pub ceilings: Vec<CeilingIn>,
    pub caps: BTreeMap<ArchId, Vec<Cap>>,
    /// The rooms whose ceiling is only in part under a roof or a storey.
    pub bare: Vec<ArchId>,
}

/// A flat ceiling with a roof over it.
struct Ceiled<'a> {
    room: &'a Room,
    height: f64,
    ring: Vec<Vec2>,
    /// What each of its sides lies on.
    sides: Vec<Option<OnWall<'a>>>,
    part: usize,
}

/// The walls with such a room on both sides, and those that are inside walls anyway.
struct Inner(BTreeSet<ArchId>);

impl Inner {
    fn of(rooms: &[Ceiled]) -> Inner {
        let mut on: BTreeMap<ArchId, Vec<&OnWall>> = BTreeMap::new();
        rooms.iter().flat_map(|c| c.sides.iter().flatten()).for_each(|s| on.entry(s.wall.wall.id).or_default().push(s));
        let share = |s: &OnWall, t: &OnWall| t.left != s.left && s.u.1.min(t.u.1) - s.u.0.max(t.u.0) > AT_A_CORNER.max(1.1 * s.wall.wall.thickness);
        let both = |l: &[&OnWall]| l.iter().any(|s| l.iter().any(|t| share(s, t)));
        Inner(on.into_iter().filter(|(_, l)| !l[0].wall.wall.exterior || both(l)).map(|(id, _)| id).collect())
    }

    fn has(&self, w: &WallAt) -> bool {
        !w.wall.exterior || self.0.contains(&w.wall.id)
    }
}

/// A wall a side of a room lies on: the stretch of it, and whether the room is on its left.
#[derive(Clone, Copy)]
struct OnWall<'a> {
    wall: &'a WallAt<'a>,
    u: (f64, f64),
    left: bool,
}

/// The wall of `walls` on `level` whose face the side `a`-`b` of a room lies on for the most part.
fn wall_at<'a>(walls: &[(&'a WallAt<'a>, Box2)], level: u32, (a, b): (Vec2, Vec2)) -> Option<OnWall<'a>> {
    let (x, y) = ((a.x.min(b.x), a.x.max(b.x)), (a.y.min(b.y), a.y.max(b.y)));
    let beside = |o: &Box2| x.0 < o[0].1 && x.1 > o[0].0 && y.0 < o[1].1 && y.1 > o[1].0;
    let len = a.dist(b);
    let dir = (b - a) / len.max(1e-9);
    let on = |w: &'a WallAt<'a>| {
        let wall = w.wall;
        if wall.is_curved() || !(wall.base_level == level || wall.top_level.is_some()) {
            return None;
        }
        let d = (wall.end - wall.start).normalized();
        let v = (a.mid(b) - wall.start).dot(d.perp());
        let on = (v.abs() - wall.thickness / 2.0).abs() < ON_FACE && d.cross(dir).abs() < SAME_WAY;
        let (p, q) = ((a - wall.start).dot(d), (b - wall.start).dot(d));
        let u = (p.min(q).max(-wall.thickness), p.max(q).min(wall.start.dist(wall.end) + wall.thickness));
        (on && u.1 - u.0 > 0.3 * len).then_some(OnWall { wall: w, u, left: v > 0.0 })
    };
    walls.iter().filter(|w| beside(&w.1)).filter_map(|w| on(w.0)).max_by(|x, y| (x.u.1 - x.u.0).total_cmp(&(y.u.1 - y.u.0)))
}

/// The outline `ring` of a room without what of it lies in the corner of walls of unlike thickness: the short sides whose
/// inner side is in a wall.
fn clear(walls: &[(&WallAt, Box2)], level: u32, ring: Vec<Vec2>) -> Vec<Vec2> {
    let in_a_wall = |a: Vec2, b: Vec2| {
        let p = a.mid(b) + (b - a).normalized().perp() * 0.01;
        walls.iter().filter(|(_, o)| p.x > o[0].0 && p.x < o[0].1 && p.y > o[1].0 && p.y < o[1].1).any(|(w, _)| {
            let (wall, d) = (w.wall, w.wall.end - w.wall.start);
            let (len, off) = (d.len(), p - wall.start);
            let u = off.dot(d.normalized());
            !wall.is_curved()
                && !wall.divider
                && wall.base_level == level
                && a.dist(b) < 2.0 * wall.thickness
                && u > 0.0
                && u < len
                && off.dot(d.normalized().perp()).abs() < wall.thickness / 2.0 - ON_FACE
        })
    };
    let n = ring.len();
    let gone: Vec<bool> = (0..n).map(|k| in_a_wall(ring[k], ring[(k + 1) % n])).collect();
    // A corner between two of them goes, the others stay.
    let left: Vec<Vec2> = (0..n).filter(|k| !(gone[*k] && gone[(*k + n - 1) % n])).map(|k| ring[k]).collect();
    if left.len() < 3 { ring } else { left }
}

/// Whether the outline `ring` of a room is all in one of `walls`.
fn is_in_a_wall(walls: &[(&WallAt, Box2)], level: u32, ring: &[Vec2]) -> bool {
    walls.iter().map(|(w, _)| w.wall).filter(|w| w.base_level == level && !w.divider && !w.is_curved()).any(|w| {
        let d = (w.end - w.start).normalized();
        let half = w.thickness / 2.0 + ON_FACE;
        let (len, within) = (w.start.dist(w.end), |v: f64, lo: f64, hi: f64| v > lo - half && v < hi + half);
        ring.iter().all(|p| within((*p - w.start).dot(d), 0.0, len) && within((*p - w.start).dot(d.perp()), 0.0, 0.0))
    })
}

/// The slopes over `level`.
fn over(roofs: &[Slopes], level: u32) -> impl Iterator<Item = &Slope> {
    roofs.iter().filter(move |(l, _)| *l == level).flat_map(|(_, s)| s)
}

/// The rooms that are framed, with the walls beside them; those that inside walls part have one number.
fn ceiled<'a>(
    model: &'a ArchModel,
    walls: &'a [WallAt<'a>],
    roofs: &[Slopes],
    storeys: &impl Fn(u32) -> Vec<Vec<Vec2>>,
) -> (Vec<Ceiled<'a>>, Vec<ArchId>) {
    let (mut out, mut bare): (Vec<Ceiled>, Vec<ArchId>) = Default::default();
    // Each wall with the box round it, as far as a side can lie on it.
    let round = |w: &WallAt| {
        let far = w.wall.thickness + ON_FACE;
        box_of(&[w.wall.start, w.wall.end]).map(|(lo, hi)| (lo - far, hi + far))
    };
    let boxed: Vec<(&WallAt, Box2)> = walls.iter().map(|w| (w, round(w))).collect();
    let levels: BTreeMap<u32, Vec<Vec<Vec2>>> = roofs.iter().filter(|(_, s)| !s.is_empty()).map(|(l, _)| (*l, storeys(*l))).collect();
    // A hole in a floor is a room too: where it lies in another one that has the ceiling.
    let in_another = |r: &Room| {
        let mid = crate::poly::centre(&r.polygon);
        let holds = |o: &Room| o.id != r.id && o.level == r.level && o.room_type.has_ceiling() && cadcraft_geom::point_in_polygon(&o.polygon, mid);
        r.room_type == RoomType::OpenBelow && model.rooms.iter().any(holds)
    };
    // By number: the frame is the same in whatever order the rooms are listed.
    let mut listed: Vec<&Room> = model.rooms.iter().collect();
    listed.sort_by_key(|r| r.id);
    for room in listed.into_iter().filter(|r| r.flat_ceiling && levels.contains_key(&r.level) && r.polygon.len() >= 3 && !in_another(r)) {
        let Some(height) = crate::ceiling::flat_ceiling_z(model, room) else { continue };
        // Over a tray the joists lie at its top.
        let lifts = room.polygon.iter().copied().chain([crate::poly::centre(&room.polygon)]).map(|p| crate::ceiling::tray::lift(model, room, p));
        let height = height + if model.trays.is_empty() { 0.0 } else { lifts.fold(0.0, f64::max) };
        // A roof or a storey is over all of it, and a roof over some.
        let roofed = |p: &Vec2| over(roofs, room.level).any(|s| s.rings.iter().any(|r| holds(r, *p)));
        let inside = |p: &Vec2| levels.get(&room.level).into_iter().flatten().any(|r| holds(r, *p));
        // Between the end of a roof and a storey may be a crack.
        let beside = |p: &Vec2| {
            let near = |r: &Vec<Vec2>| sides(r).any(|(a, b)| crate::poly::point_segment_dist(*p, a, b) < CRACK);
            over(roofs, room.level).any(|s| s.rings.iter().any(near)) || levels.get(&room.level).into_iter().flatten().any(near)
        };
        let under = |p: &Vec2| roofed(p) || inside(p) || beside(p);
        let some = room.polygon.iter().chain([&crate::poly::centre(&room.polygon)]).any(roofed);
        let covered = some && room.polygon.iter().all(under);
        if some && !covered {
            bare.push(room.id);
        }
        if covered && room.polygon.iter().all(|p| p.is_finite()) && !is_in_a_wall(&boxed, room.level, &room.polygon) {
            let ring = clear(&boxed, room.level, crate::poly::ensure_ccw(&room.polygon));
            let on = sides(&ring).map(|s| wall_at(&boxed, room.level, s)).collect();
            out.push(Ceiled { room, height, ring, sides: on, part: out.len() });
        }
    }
    let inner = Inner::of(&out);
    let beside = |a: &Ceiled, b: &Ceiled| {
        let inner = |s: &&OnWall| inner.has(s.wall);
        a.room.level == b.room.level
            && (a.height - b.height).abs() < ONE_HEIGHT
            && a.sides.iter().flatten().filter(inner).any(|s| {
                let same = |t: &OnWall| t.wall.wall.id == s.wall.wall.id && t.left != s.left && t.u.0 < s.u.1 - 0.05 && t.u.1 > s.u.0 + 0.05;
                b.sides.iter().flatten().any(same)
            })
    };
    for i in 0..out.len() {
        for j in 0..i {
            if out[i].part != out[j].part && beside(&out[i], &out[j]) {
                let (from, to) = (out[i].part.max(out[j].part), out[i].part.min(out[j].part));
                out.iter_mut().filter(|c| c.part == from).for_each(|c| c.part = to);
            }
        }
    }
    (out, bare)
}

/// Finds the ceilings to frame. `heads` are the heights the outside walls end at under the roofs, `storeys` the outlines
/// of what stands on a level.
pub(super) fn plan(
    model: &ArchModel,
    (walls, roofs, heads): (&[WallAt], &[Slopes], &BTreeMap<ArchId, Vec<Cap>>),
    storeys: &impl Fn(u32) -> Vec<Vec<Vec2>>,
) -> Plan {
    let mut out = Plan::default();
    let (rooms, bare) = ceiled(model, walls, roofs, storeys);
    out.bare = bare;
    let inner = Inner::of(&rooms);
    let parts: BTreeSet<usize> = rooms.iter().map(|c| c.part).collect();
    let mut feet: BTreeMap<usize, (f64, Held)> = BTreeMap::new();
    for part in &parts {
        let mine = || rooms.iter().filter(|c| c.part == *part);
        let height = mine().map(|c| c.height).fold(f64::INFINITY, f64::min);
        let plates = mine().flat_map(|c| c.sides.iter().flatten()).filter(|s| !inner.has(s.wall));
        let lowest = plates.filter_map(|s| head(heads, s)).fold(f64::INFINITY, f64::min);
        let foot = match lowest - height {
            gap if gap < -CLEAR => (height, Held::Rafters),
            gap if gap <= ON_PLATES + 1e-4 => (lowest.max(height), Held::Plates),
            _ => (height, Held::Ledgers),
        };
        feet.insert(*part, foot);
    }
    // Whether no room with a ceiling is on that side of a wall, or a vaulted one the wall does not go up into past `foot`.
    let is_open = |w: &WallAt, u: (f64, f64), left: bool, foot: f64| {
        let low = w.span.is_some_and(|(_, top)| top <= foot + 0.02);
        let d = (w.wall.end - w.wall.start).normalized();
        let off = d.perp() * ((w.wall.thickness / 2.0 + 0.05) * if left { 1.0 } else { -1.0 });
        let p = w.wall.start + d * ((u.0 + u.1) / 2.0) + off;
        crate::ceiling::room_at_point(model, w.wall.base_level, p).is_none_or(|r| !r.room_type.has_ceiling() || (low && !r.flat_ceiling))
    };
    out.caps = caps(&rooms, &inner, &feet, is_open);
    let usual = RoomFraming::default();
    let cover = |w: &WallAt| w.strips.iter().map(|s| (s.hi - s.lo).abs()).reduce(f64::min).map_or(0.0, |studs| w.wall.thickness - studs);
    let past = walls.iter().filter(|w| w.wall.exterior).map(cover).fold(PAST_THE_FACE, f64::max);
    for part in &parts {
        let mut left: Vec<&Ceiled> = rooms.iter().filter(|c| c.part == *part).collect();
        while let Some(first) = left.first() {
            let own = |c: &Ceiled| {
                let f = c.room.framing.as_deref().filter(|f| f.check().is_ok()).unwrap_or(&usual);
                let (way, size, spacing) = (f.ceiling_joist_direction, f.ceiling_joist.clone(), f.ceiling_joist_spacing);
                RoomFraming { ceiling_joist_direction: way, ceiling_joist: size, ceiling_joist_spacing: spacing, ..Default::default() }
            };
            let set = own(first);
            let (alike, others): (Vec<&Ceiled>, Vec<&Ceiled>) = left.iter().partition(|c| own(c) == set);
            left = others;
            let (foot, held) = feet[part];
            if let Some(mut ceiling) = joined(&alike, (foot, held, set), (&inner, heads, &out.caps)) {
                let level = ceiling.level;
                ceiling.slopes = over(roofs, level).map(SlopeIn::of).collect();
                ceiling.walls = carriers(walls, &ceiling, (&inner, &out.caps));
                ceiling.blocks = blocks(walls, &ceiling, (&inner, heads, &out.caps));
                ceiling.over = storeys(level);
                ceiling.past = past;
                out.ceilings.push(ceiling);
            }
        }
    }
    out
}

/// The height the wall of `s` ends at under the foot of a slope, along that stretch of it.
fn head(heads: &BTreeMap<ArchId, Vec<Cap>>, s: &OnWall) -> Option<f64> {
    most(heads.get(&s.wall.wall.id)?, s.u)
}

/// The height of the one of `caps` that is over most of the stretch `u`; `None` where that is less than half of it.
fn most(caps: &[Cap], u: (f64, f64)) -> Option<f64> {
    let over = |c: &Cap| c.stretch().1.min(u.1) - c.stretch().0.max(u.0);
    let best = caps.iter().max_by(|a, b| over(a).total_cmp(&over(b)))?;
    (over(best) > (u.1 - u.0) / 2.0).then(|| best.height())
}

/// Where inside walls end: under the joists of the ceilings on both sides of them.
fn caps(
    rooms: &[Ceiled],
    inner: &Inner,
    feet: &BTreeMap<usize, (f64, Held)>,
    is_open: impl Fn(&WallAt, (f64, f64), bool, f64) -> bool,
) -> BTreeMap<ArchId, Vec<Cap>> {
    let mut on: BTreeMap<ArchId, Vec<(&WallAt, (f64, f64), bool, f64)>> = BTreeMap::new();
    for (c, s) in rooms.iter().flat_map(|c| c.sides.iter().flatten().map(move |s| (c, s))) {
        let foot = feet[&c.part].0;
        let reaches = s.wall.span.is_some_and(|(_, top)| top > foot - SHORT) && s.wall.stud.is_some();
        if inner.has(s.wall) && reaches {
            on.entry(s.wall.wall.id).or_default().push((s.wall, s.u, s.left, foot));
        }
    }
    let mut out = BTreeMap::new();
    for (id, list) in on {
        let mut own: Vec<Cap> = Vec::new();
        // Beside a place that is no room, or one without a ceiling, it ends under the joists of its one room.
        for (w, u, left, foot) in &list {
            let there: Vec<(f64, f64)> = list.iter().filter(|x| x.2 != *left).map(|x| x.1).collect();
            let alone = super::storeys::without(vec![*u], &there).into_iter().filter(|u| u.1 - u.0 > 0.05);
            own.extend(alone.filter(|u| is_open(w, *u, !*left, *foot)).map(|u| Cap::new(u, *foot, w.wall.base_level)));
        }
        for (w, u, _, foot) in list.iter().filter(|x| x.2) {
            for (_, v, _, other) in list.iter().filter(|x| !x.2) {
                let both = (u.0.max(v.0), u.1.min(v.1));
                if both.1 - both.0 > 0.05 {
                    own.push(Cap::new(both, foot.max(*other), w.wall.base_level));
                }
            }
        }
        let len = list[0].0.wall.start.dist(list[0].0.wall.end);
        let own = Cap::beside(own, &[], len);
        if !own.is_empty() {
            out.insert(id, own);
        }
    }
    out
}

/// The inside walls, and the heights outside and inside walls end at.
type Under<'a> = (&'a Inner, &'a BTreeMap<ArchId, Vec<Cap>>, &'a BTreeMap<ArchId, Vec<Cap>>);

/// The rooms `alike` as one outline, out to what their joists end on at every side.
fn joined(alike: &[&Ceiled], (foot, held, own): (f64, Held, RoomFraming), under: Under) -> Option<CeilingIn> {
    let mut tags: Vec<Tag> = Vec::new();
    let mut wide: Vec<Vec<Vec2>> = Vec::with_capacity(alike.len());
    for c in alike {
        let mut out: Vec<f64> = Vec::with_capacity(c.ring.len());
        for ((a, b), on) in sides(&c.ring).zip(&c.sides) {
            let (by, along, held) = on.as_ref().map_or((0.0, Along::Nothing, false), |s| ends(s, foot, held, under));
            let off = (b - a).normalized().perp() * -by;
            tags.push(Tag { a: a + off, b: b + off, along, held });
            out.push(by);
        }
        wide.push(spread(&c.ring, &out)?);
    }
    let mut outline = match wide.split_at(1) {
        (one, []) => one.to_vec(),
        (one, others) => combined(one, others, BoolOp::Union)?.concat(),
    };
    let tags: Vec<Tagged> = merged(tags).into_iter().map(|t| (t.a, t.b, t.along == Along::Ledger, t.held)).collect();
    outline.iter_mut().for_each(|r| *r = bends(r, &tags));
    let first = alike.first()?;
    Some(CeilingIn {
        level: first.room.level,
        rooms: alike.iter().map(|c| (c.room.id, c.room.polygon.clone())).collect(),
        outline,
        tags,
        foot,
        held,
        own,
        ..Default::default()
    })
}

/// An outside wall shorter than this has no studs (m).
const STUB: f64 = 0.2;
/// The widest crack between the end of a roof and the storey beside it (m).
const CRACK: f64 = 0.1;
/// The widest wall two rooms along one side are parted by (m).
const WALL_BETWEEN: f64 = 0.6;

/// `tags` with those of one kind that go on from each other along one line as one.
fn merged(tags: Vec<Tag>) -> Vec<Tag> {
    let mut out: Vec<Tag> = Vec::new();
    for mut t in tags {
        let d = (t.b - t.a).normalized();
        while let Some(k) = out.iter().position(|o| {
            let line = |p: Vec2| d.cross(p - t.a).abs() < 3e-3;
            let (from, to) = (t.a.dot(d) - WALL_BETWEEN, t.b.dot(d) + WALL_BETWEEN);
            (o.along == t.along && o.held == t.held) && line(o.a) && line(o.b) && (o.b - o.a).dot(d) > 0.0 && o.a.dot(d) < to && o.b.dot(d) > from
        }) {
            let o = out.swap_remove(k);
            t.a = if o.a.dot(d) < t.a.dot(d) { o.a } else { t.a };
            t.b = if o.b.dot(d) > t.b.dot(d) { o.b } else { t.b };
        }
        out.push(t);
    }
    out
}

/// The one of `tags` that the edge `a`-`b` lies on.
fn tag_of(tags: &[Tagged], a: Vec2, b: Vec2) -> Option<&Tagged> {
    let on = tags.iter().filter(|(p, q, ..)| {
        let d = (*q - *p).normalized();
        let near = |x: Vec2| d.cross(x - *p).abs() < 3e-3;
        near(a) && near(b) && (b - a).dot(d) > 0.0 && (a.mid(b) - *p).dot(d) > -0.02 && (a.mid(b) - *q).dot(d) < 0.02
    });
    on.min_by(|s, t| s.0.dist(s.1).total_cmp(&t.0.dist(t.1)))
}

/// The corners of `ring` where it bends, or where what is along it changes: where an inside wall ended at an outside one
/// neither does, and the outline is the same whatever stood under it.
fn bends(ring: &[Vec2], tags: &[Tagged]) -> Vec<Vec2> {
    let n = ring.len();
    let off = |i: usize| {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        (b - a).cross(c - a).abs() / a.dist(c).max(1e-9)
    };
    let kind = |i: usize| tag_of(tags, ring[i % n], ring[(i + 1) % n]).map(|t| (t.2, t.3));
    let mut out: Vec<Vec2> = (0..n).filter(|i| off(*i) > 1e-6 || kind(i + n - 1) != kind(*i)).map(|i| ring[i]).collect();
    // From the same corner on.
    if let Some(first) = (0..out.len()).min_by(|i, j| out[*i].x.total_cmp(&out[*j].x).then(out[*i].y.total_cmp(&out[*j].y))) {
        out.rotate_left(first);
    }
    if out.len() < 3 { ring.to_vec() } else { out }
}

/// How far the joists over a room go on past the face of the wall `s` beside it, what stands along them there and whether
/// they rest on something.
fn ends(s: &OnWall, foot: f64, held: Held, (inner, heads, caps): Under) -> (f64, Along, bool) {
    let (w, thick) = (s.wall, s.wall.wall.thickness);
    let Some(strip) = w.strips.first() else { return (0.0, Along::Nothing, false) };
    if w.wall.divider {
        return (thick / 2.0, Along::Nothing, false);
    }
    // The studs seen from the room: how far behind the wall's face they begin and end.
    let (near, far) = if s.left { (thick / 2.0 - strip.hi, thick / 2.0 - strip.lo) } else { (thick / 2.0 + strip.lo, thick / 2.0 + strip.hi) };
    // One without studs, or too short for any, is whole up to its face.
    let near = if w.stud.is_none() || w.wall.start.dist(w.wall.end) < STUB { 0.0 } else { near };
    if !inner.has(w) || w.stud.is_none() {
        let plate = head(heads, s).filter(|_| w.stud.is_some());
        return match plate {
            Some(z) if z > foot - ONE_HEIGHT && z < foot + NOTCH => (far, Along::Nothing, true),
            // Past the plates they end beside the rafters.
            Some(z) if z < foot && held == Held::Rafters => (far, Along::Nothing, true),
            None if w.span.is_some_and(|(_, top)| (top - foot).abs() < ONE_HEIGHT) && w.stud.is_none() => (far, Along::Nothing, true),
            // One without a height of its own there follows the roof up.
            _ => (near.max(0.0), Along::Ledger, true),
        };
    }
    let cap = caps.get(&w.wall.id).and_then(|c| most(c, s.u));
    match cap {
        Some(z) if (z - foot).abs() < ONE_HEIGHT => ((near + far) / 2.0, Along::Nothing, true),
        Some(_) => (near, Along::Ledger, true),
        None if w.span.is_some_and(|(_, top)| top > foot + 0.02) => (near, Along::Ledger, true),
        None => ((near + far) / 2.0, Along::Nothing, w.span.is_some_and(|(_, top)| (top - foot).abs() < ONE_HEIGHT)),
    }
}

/// The inside walls under the ceiling `c` that end at its joists.
fn carriers(walls: &[WallAt], c: &CeilingIn, (inner, caps): (&Inner, &BTreeMap<ArchId, Vec<Cap>>)) -> Vec<(Vec2, Vec2, f64, Option<bool>)> {
    let mut out = Vec::new();
    for w in walls.iter().filter(|w| inner.has(w) && w.wall.base_level == c.level && w.stud.is_some()) {
        let ([strip], Some(caps)) = (w.strips.as_slice(), caps.get(&w.wall.id)) else { continue };
        let (a, b, half) = strip.timber();
        let (d, len) = ((b - a).normalized(), a.dist(b));
        for (u, v) in caps.iter().filter_map(|cap| cap.at(c.foot, ONE_HEIGHT)) {
            let (u, v) = (u.max(0.0), v.min(len));
            let within = |t: f64| c.outline.iter().any(|r| cadcraft_geom::point_in_polygon(r, a + d * (u + (v - u) * t)));
            if v - u > 0.05 && [0.1, 0.5, 0.9].into_iter().any(within) {
                out.push((a + d * u, a + d * v, half, super::own(w.wall).and_then(|f| f.bearing)));
            }
        }
    }
    out
}

/// The timber of the walls beside or in the ceiling `c` that go up past its joists.
fn blocks(walls: &[WallAt], c: &CeilingIn, (inner, heads, caps): Under) -> Vec<Block> {
    let mut out = Vec::new();
    for w in walls.iter().filter(|w| !w.wall.divider && w.wall.base_level == c.level) {
        let caps = if inner.has(w) { caps } else { heads };
        let ([strip], Some((base, top))) = (w.strips.as_slice(), w.span) else { continue };
        let (a, b, half) = strip.timber();
        let (d, len) = ((b - a).normalized(), a.dist(b));
        let ends = stretches(caps.get(&w.wall.id).map_or(&[][..], Vec::as_slice), top, len);
        let low = if inner.has(w) { CLEAR } else { NOTCH };
        for (u, v) in ends.into_iter().filter(|(_, z)| *z > c.foot + low && base < c.foot).map(|(u, _)| u) {
            let n = d.perp() * half;
            // At a corner its last studs stand in the wall it meets.
            let past = w.wall.thickness / 2.0;
            let wide = (if u < 0.01 { u - past } else { u }, if v > len - 0.01 { v + past } else { v });
            let of = |(u, v): (f64, f64)| vec![a + d * u - n, a + d * v - n, a + d * v + n, a + d * u + n];
            let (ring, own) = (of(wide), of((u, v)));
            if c.outline.iter().any(|o| near(o, &ring)) {
                out.push(Block { ring, own });
            }
        }
    }
    out
}

/// The stretches of a wall `len` long that ends at `top` where no cap is over it, with the heights they end at.
fn stretches(caps: &[Cap], top: f64, len: f64) -> Vec<((f64, f64), f64)> {
    let taken: Vec<(f64, f64)> = caps.iter().map(Cap::stretch).collect();
    let free = super::storeys::without(vec![(0.0, len)], &taken).into_iter().map(|u| (u, top));
    free.chain(caps.iter().map(|c| ((c.stretch().0.max(0.0), c.stretch().1.min(len)), c.height()))).filter(|(u, _)| u.1 - u.0 > 0.01).collect()
}

impl CeilingIn {
    /// The first of its rooms: it is called by that.
    pub fn id(&self) -> ArchId {
        self.rooms.first().map_or(ArchId(0), |r| r.0)
    }

    pub fn level(&self) -> u32 {
        self.level
    }

    /// Keeps those of `rests` its joists can lie on or end at.
    pub fn on(&mut self, rests: &[Rest]) {
        let there =
            |r: &&Rest| r.foot < self.foot && r.ring.iter().any(|p| r.top(*p) > self.foot - CLEAR) && self.outline.iter().any(|o| near(o, &r.ring));
        self.rests = rests.iter().filter(there).cloned().collect();
    }

    /// Keeps those of `dormers` its joists can go into: nailed to rafters they run on to the front wall.
    pub fn under(&mut self, dormers: &[&crate::dormer::Built]) {
        let rooms = dormers.iter().filter(|_| self.held == Held::Rafters).filter_map(|b| b.room());
        let rooms = rooms.filter(|(inside, ..)| self.outline.iter().any(|o| near(o, inside)));
        let one = |(inside, low, wall): (&[Vec2], f64, Vec<Vec2>)| DormerIn {
            inside: inside.to_vec(),
            low,
            front: Rest::new(wall, [0.0, 0.0, low], self.foot - 0.5),
        };
        self.dormers = rooms.map(one).collect();
    }

    /// The size its joists are asked to have.
    fn size(&self, timber: &Timber) -> LumberSize {
        LumberSize { plies: 1, ..self.own.ceiling_joist.clone().unwrap_or_else(|| timber.layout.ceiling_joist.clone()) }
    }

    /// The size they get: under a flat roof they are no deeper than there is room for under its rafters. `None` where none
    /// fit.
    fn fitting(&self, timber: &Timber) -> Option<LumberSize> {
        let flat = self.slopes.iter().filter(|s| s.grad.len() < FLAT && s.rings.iter().any(|r| self.outline.iter().any(|o| near(o, r))));
        let least = flat.flat_map(|s| self.outline.iter().flatten().map(|p| s.under(*p))).fold(f64::INFINITY, f64::min);
        self.size(timber).fitting(timber.standard, (least - self.foot).max(0.0))
    }

    /// The outline of its joists and the height they go up to; `None` where it gets none.
    pub fn place(&self, timber: &Timber) -> Option<(Vec<Vec<Vec2>>, f64)> {
        let top = self.foot + self.fitting(timber)?.depth;
        if self.held != Held::Rafters {
            return Some((self.outline.clone(), top));
        }
        // No joist stands where the rafters beside it are lower.
        let high = self.slopes.iter().flat_map(|s| s.part(top - s.deep, true));
        let within = |part: Vec<Vec2>| combined(&self.outline, &[part], BoolOp::Intersect).map(|r| r.concat());
        Some((high.filter_map(within).flatten().collect(), top))
    }
}

/// A piece of a ceiling whose joists run one way.
struct Patch {
    rings: Rings,
    way: Vec2,
    /// In a strip of short joists beside a wall, the least length of one.
    short: Option<f64>,
}

/// The joists of the ceiling `c`.
pub(super) fn lay(c: &CeilingIn, timber: &Timber) -> CeilingMade {
    let layout = &timber.layout;
    let size = c.size(timber);
    let spacing = c.own.ceiling_joist_spacing.unwrap_or(layout.ceiling_joist_spacing);
    let mut made =
        Made { c, timber, size, spacing, boards: Vec::new(), boxes: Vec::new(), notes: Vec::new(), far: false, unheld: false, taken: Vec::new() };
    made.all();
    made.done()
}

/// A board of a ceiling with its foot and its size.
type Laid1 = (Piece, f64, LumberSize);

struct Made<'a> {
    c: &'a CeilingIn,
    timber: &'a Timber,
    size: LumberSize,
    spacing: f64,
    boards: Vec<Laid1>,
    /// The boxes round them.
    boxes: Vec<Box2>,
    notes: Vec<String>,
    /// Whether joists run further than a board is long, with nothing under them where two meet.
    far: bool,
    /// Whether a place beside a rafter has no joist because nothing is beside its other end.
    unheld: bool,
    /// What stands at the height of the joists: boards of the roof, and the way they run.
    taken: Vec<(Vec<Vec2>, Vec2)>,
}

impl Made<'_> {
    fn top(&self) -> f64 {
        self.c.foot + self.size.depth
    }

    /// How high the ends of the joists are at least: on plates they are cut along the tops of the rafters beside them.
    fn least_top(&self) -> f64 {
        if self.c.held == Held::Rafters { self.top() } else { self.c.foot + LEAST_END.min(self.size.depth) }
    }

    /// Where the tops of the rafters over the joist `ring` along `d` cut its top.
    fn trims(&self, ring: &[Vec2], d: Vec2, top: f64) -> Vec<Trim> {
        let (lo, hi) = crate::panelling::extent(ring, d);
        let v = ring.iter().map(|p| p.dot(d.perp())).sum::<f64>() / ring.len().max(1) as f64;
        let mut out = Vec::new();
        for (end, sign) in [(lo, 1.0), (hi, -1.0)] {
            let p = d * (end + sign * 1e-3) + d.perp() * v;
            let over = self.c.slopes.iter().filter(|s| s.rings.iter().any(|r| holds(r, p)));
            let Some(s) = over.min_by(|a, b| a.under(p).total_cmp(&b.under(p))) else { continue };
            let rise = s.grad.dot(d) * sign;
            let at = s.z0 + s.deep + s.grad.dot(d * end + d.perp() * v);
            if at < top - 1e-4 && rise > 1e-3 && s.grad.cross(d).abs() < SAME_WAY {
                let u = end + sign * ((top - at) / rise).min((hi - lo) / 2.0);
                let g = d * s.grad.dot(d);
                out.push(Trim::new((end.min(u), end.max(u)), [g.x, g.y, at - g.dot(d * end)]));
            }
        }
        out
    }

    fn say(&mut self, text: String) {
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    /// The boards of the roof as far as they are as high as the joists.
    fn boards_of_the_roof(&self) -> Vec<(Vec<Vec2>, Vec2)> {
        let (lo, hi) = (self.c.foot + CLEAR, self.top() - CLEAR);
        let mut out = Vec::new();
        for m in self.c.roofs.iter().flat_map(|m| m.iter()).filter(|m| m.key.role != MemberRole::Tie && m.board.along != Vec2::ZERO) {
            let b = &m.board;
            let [foot, top] = b.tilt.unwrap_or([[0.0, 0.0, b.z.0], [0.0, 0.0, b.z.1]]);
            let ring = below(&b.ring, foot, hi);
            let ring = below(&ring, top.map(|v| -v), -lo);
            if ring.len() >= 3 && self.c.outline.iter().any(|o| near(o, &ring)) {
                out.push((ring, b.along.normalized()));
            }
        }
        out
    }

    /// Takes the size there is room for; whether any fits.
    fn fits(&mut self) -> bool {
        match self.c.fitting(self.timber) {
            Some(size) if size != self.size => {
                self.say(format!("the joists over its ceiling are {size}: {} does not fit under the roof", self.size));
                self.size = size;
                true
            }
            Some(_) => true,
            None => {
                self.say("its ceiling is fixed to the rafters: there is no room for joists of its own".to_string());
                false
            }
        }
    }

    fn all(&mut self) {
        if !self.fits() {
            return;
        }
        self.taken = self.boards_of_the_roof();
        // What stands up between them is in the way of all.
        let up = |b: &Block| (b.ring.clone(), (b.ring[1] - b.ring[0]).normalized());
        self.taken.extend(self.c.blocks.iter().map(up));
        let Some(region) = self.region() else {
            return self.say("the joists over its ceiling are not framed: its outline is too tangled".to_string());
        };
        let rafters = self.rafters_way();
        let ways = match self.c.own.ceiling_joist_direction {
            Some(way) => vec![Vec2::from_angle(way.to_radians())],
            None => vec![rafters, rafters.perp()],
        };
        // Across the ridge, unless that is much further than along it.
        let tried: Vec<(Vec<Patch>, f64)> = ways
            .iter()
            .map(|way| {
                let patches = self.patches(&region, *way);
                let far = patches.iter().filter(|p| p.short.is_none()).map(|p| self.bay(p).1.longest).fold(0.0, f64::max);
                (patches, far)
            })
            .collect();
        let best = match tried.as_slice() {
            [(_, a), (_, b)] if self.c.held != Held::Rafters && *a > FREE_SPAN && *b < 0.9 * a => 1,
            _ => 0,
        };
        let Some((patches, _)) = tried.into_iter().nth(best) else { return };
        for p in &patches {
            self.patch(p);
        }
    }

    /// The dormers with room for the joists.
    fn dormers(&self) -> impl Iterator<Item = &DormerIn> {
        self.c.dormers.iter().filter(|d| d.low > self.top() - CLEAR)
    }

    /// The way the rafters run over most of it.
    fn rafters_way(&self) -> Vec2 {
        let mut by: Vec<(Vec2, f64)> = Vec::new();
        for s in &self.c.slopes {
            let shared = |r: &Vec<Vec2>| self.c.outline.iter().map(|o| covered(o, r)).sum::<f64>();
            let area: f64 = s.rings.iter().take(1).map(shared).sum();
            match by.iter_mut().find(|(d, _)| d.cross(s.along).abs() < SAME_WAY) {
                Some(d) => d.1 += area,
                None => by.push((s.along, area)),
            }
        }
        let turned = |d: Vec2| if d.x < -1e-6 || (d.x.abs() <= 1e-6 && d.y < 0.0) { -d } else { d };
        by.into_iter()
            .max_by(|a, b| (a.1 * 100.0).round().total_cmp(&(b.1 * 100.0).round()).then(turned(a.0).x.total_cmp(&turned(b.0).x)))
            .map_or(Vec2::X, |d| turned(d.0))
    }

    /// Where joists can be: under the tops of the rafters, and beside a storey that stands over a part of it.
    fn region(&self) -> Option<Vec<Rings>> {
        let c = self.c;
        let mut region: Vec<Rings> = combined(&c.outline, &[], BoolOp::Union)?;
        let fits = |p: Vec2| c.slopes.iter().any(|s| s.rings.iter().any(|r| holds(r, p)) && s.under(p) + s.deep >= self.least_top() - 1e-6);
        let corners = c.slopes.iter().flat_map(|s| s.rings.iter().flatten()).filter(|p| c.outline.iter().any(|o| holds(o, **p)));
        if !c.outline.iter().flatten().chain(corners).all(|p| fits(*p)) {
            let mut under: Vec<Vec<Vec2>> = Vec::new();
            for part in c.slopes.iter().flat_map(|s| s.part(self.least_top() - s.deep, true)) {
                under = if under.is_empty() { vec![part] } else { combined(&under, &[part], BoolOp::Union)?.concat() };
            }
            // It goes on to the storey its rafters end at.
            for storey in &c.over {
                // The roof ends at the face of its wall, the floor behind that.
                let wide = spread(&crate::poly::ensure_ccw(storey), &vec![c.past; storey.len()])?;
                if !c.outline.iter().any(|o| near(o, &wide)) {
                    continue;
                }
                under = combined(&under, &[wide], BoolOp::Union)?.concat();
            }
            for d in self.dormers() {
                under = combined(&under, &[d.inside.clone()], BoolOp::Union)?.concat();
            }
            region = combined(&region.concat(), &under, BoolOp::Intersect)?;
        }
        for storey in c.over.iter().filter(|s| c.outline.iter().any(|o| near(o, s))) {
            region = combined(&region.concat(), &[storey.clone()], BoolOp::Subtract)?;
        }
        Some(region)
    }

    /// The `region` in pieces for joists along `way`: beside a wall that rafters come down to across them a strip of short
    /// ones goes the other way.
    fn patches(&self, region: &[Rings], way: Vec2) -> Vec<Patch> {
        let mut main: Vec<Rings> = region.to_vec();
        let mut out: Vec<Patch> = Vec::new();
        // The strip along the foot of `s` where its rafters are lower than the joists' tops, `more` wider, and past a hip on
        // to the wall of the next slope; so far in that the hips, too, are over the joists.
        let strip = |s: &SlopeIn, more: f64| -> Vec<Vec<Vec2>> {
            let low = s.part(self.top() + s.grad.len() * (CORNER + more), false);
            low.iter().flat_map(|r| past_the_hips(r, s.along)).collect()
        };
        let sloped = || self.c.slopes.iter().filter(|s| s.grad.len() > 1e-6);
        for s in sloped().filter(|s| s.along.cross(way).abs() > SAME_WAY) {
            let band = strip(s, 0.0);
            let Some(there) = combined(&region.concat(), &band, BoolOp::Intersect).filter(|t| !band.is_empty() && !t.is_empty()) else { continue };
            let Some(rest) = combined(&main.concat(), &band, BoolOp::Subtract) else { continue };
            main = rest;
            let wide = there.iter().map(|r| crate::panelling::extent(&r[0], s.along)).map(|e| e.1 - e.0).fold(0.0, f64::max);
            if wide < STRIP * self.spacing {
                continue;
            }
            // The short ones go in under the first long one, and not where the rafters of the next slope are as low.
            let mut short = combined(&region.concat(), &strip(s, 5.5 * self.size.width), BoolOp::Intersect).unwrap_or_default();
            for o in sloped().filter(|o| o.along.cross(s.along).abs() > SAME_WAY) {
                short = combined(&short.concat(), &strip(o, 0.0), BoolOp::Subtract).unwrap_or_default();
            }
            out.extend(short.into_iter().map(|rings| Patch { rings, way: s.along, short: Some(LEAST_SHORT) }));
        }
        out.extend(main.into_iter().map(|rings| Patch { rings, way, short: None }));
        out.reverse();
        out
    }

    /// The side of a room that the edge `a`-`b` of a piece lies on.
    fn on(&self, a: Vec2, b: Vec2) -> Option<&Tagged> {
        tag_of(&self.c.tags, a, b)
    }

    /// Whether the edge `a`-`b` lies along the floor of a storey over a part of the ceiling.
    fn at_a_storey(&self, a: Vec2, b: Vec2) -> bool {
        let near = |r: &Vec<Vec2>| sides(r).any(|(p, q)| [a, b].iter().all(|x| crate::poly::point_segment_dist(*x, p, q) < 3e-3));
        self.c.over.iter().any(near)
    }

    /// The edges of a piece with what is along them.
    fn edges(&self, p: &Patch) -> Vec<Vec<Edge>> {
        let edge = |(a, b): (Vec2, Vec2)| match self.on(a, b) {
            Some((.., ledger, held)) => Edge::new((a, b), if *ledger { Along::Ledger } else { Along::Nothing }, *held),
            // A ledger on its rim.
            None if self.at_a_storey(a, b) => Edge::new((a, b), Along::Ledger, true),
            None => Edge::new((a, b), Along::Nothing, true),
        };
        p.rings.iter().map(|r| sides(r).filter(|(a, b)| a.dist(*b) > 1e-6).map(edge).collect()).collect()
    }

    /// The field of a piece, and its joists before they are laid.
    fn bay(&self, p: &Patch) -> (Field, Reach) {
        let across = |(.., d): &&(Vec<Vec2>, Vec2)| d.cross(p.way).abs() > SAME_WAY;
        let field = Field {
            rings: self.edges(p),
            carriers: self.c.walls.iter().map(|(a, b, half, bears)| Carrier::new((*a, *b), *half, *bears)).collect(),
            beside: self.taken.iter().filter(across).map(|(r, _)| r.clone()).collect(),
            width: self.size.width,
            spacing: self.spacing,
            ..Default::default()
        };
        let longest = Bay::new(&field, p.way, self.start(p)).longest;
        (field, Reach { longest })
    }

    /// Where the joists of a piece are laid out from: its edge, or beside a rafter where fewer of them, with the ones that
    /// lap beside them, then stand in the place of one.
    fn start(&self, p: &Patch) -> f64 {
        let (n, w) = (p.way.perp(), self.size.width);
        let (lo, hi) = crate::panelling::extent(&p.rings[0], n);
        let there = self.taken.iter().filter(|(_, d)| d.cross(p.way).abs() <= SAME_WAY).map(|(r, _)| crate::panelling::extent(r, n));
        let rafters: Vec<(f64, f64)> = there.filter(|v| v.1 > lo && v.0 < hi).collect();
        let lap = if self.c.walls.is_empty() { 0.0 } else { w };
        let count = (((hi - lo) / self.spacing).ceil() as usize).min(super::MOST);
        let clash = |start: f64| {
            let first = start + ((lo - start) / self.spacing).ceil() * self.spacing;
            let hit = |mid: f64| rafters.iter().any(|v| mid - w / 2.0 < v.1 - 1e-6 && mid + w / 2.0 + lap > v.0 + 1e-6);
            (0..count).filter(|k| hit(first + self.spacing * *k as f64)).count()
        };
        let edge = lo + w / 2.0;
        let beside = rafters.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|v| [v.1 + w / 2.0, v.0 - w / 2.0 - lap]);
        let tried = std::iter::once(edge).chain(beside.into_iter().flatten().map(|s| s + 1e-5));
        tried.min_by_key(|s| clash(*s)).unwrap_or(edge)
    }

    /// The middles of the joists along those edges of a piece that lie beside nothing it can end on, and whether the piece
    /// is on their left.
    fn closing(&self, p: &Patch) -> Vec<(f64, bool)> {
        let n = p.way.perp();
        let open = |a: Vec2, b: Vec2| p.short.is_none() && self.on(a, b).is_none() && !self.at_a_storey(a, b);
        let along =
            p.rings.iter().flat_map(|r| sides(r)).filter(|(a, b)| a.dist(*b) > LEAST_SHORT && (*b - *a).normalized().cross(p.way).abs() < SAME_WAY);
        // Beside all of an edge that the last digits of its corners turn a little.
        let mid = |(a, b): (Vec2, Vec2)| {
            let (p, q) = (a.dot(n), b.dot(n));
            if (b - a).perp().dot(n) > 0.0 {
                (p.max(q) + self.size.width / 2.0 + 1e-5, true)
            } else {
                (p.min(q) - self.size.width / 2.0 - 1e-5, false)
            }
        };
        let mut out: Vec<(f64, bool)> = along.filter(|(a, b)| open(*a, *b)).map(mid).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Lays the joists of a piece.
    fn patch(&mut self, p: &Patch) {
        let (field, _) = self.bay(p);
        let (n, w) = (p.way.perp(), self.size.width);
        let mut bay = Bay::new(&field, p.way, self.start(p));
        let beside: Vec<(&Vec<Vec2>, (f64, f64), (f64, f64))> = self
            .taken
            .iter()
            .filter(|(_, d)| d.cross(p.way).abs() <= SAME_WAY)
            .map(|(r, _)| (r, crate::panelling::extent(r, n), crate::panelling::extent(r, p.way)))
            .collect();
        let hits = |mid: f64, span: (f64, f64)| {
            let across = (mid - w / 2.0 + 1e-6, mid + w / 2.0 - 1e-6);
            beside.iter().any(|(_, v, u)| v.0 < across.1 && v.1 > across.0 && u.0 < span.1 && u.1 > span.0)
        };
        let nailed = self.c.held == Held::Rafters;
        let headers = self.c.roofs.iter().flat_map(|m| m.iter()).filter(|m| nailed && m.key.role == MemberRole::Header).map(|m| held::Body::of(m));
        let faces: Vec<held::Body> = headers.chain(self.dormers().map(|d| held::Body::rest(&d.front))).collect();
        let studs: Vec<(f64, f64)> =
            self.c.blocks.iter().filter(|b| p.rings.iter().any(|r| near(r, &b.ring))).map(|b| crate::panelling::extent(&b.ring, n)).collect();
        // First those along the edges beside a strip of short ones.
        let mut places = self.closing(p);
        let layout = if nailed { beside_the_rafters(&beside, w) } else { bay.lines.iter().map(|l| l.0).collect() };
        places.extend(layout.into_iter().map(|mid| (mid, false)));
        let mut lines: Vec<(f64, Vec<_>)> = Vec::with_capacity(places.len());
        let mut open = false;
        // Room for one that laps beside its neighbour over a wall.
        let apart = if self.c.walls.is_empty() { w } else { 2.1 * w };
        for (mid, left) in places {
            let gaps_at = |mid: f64| bay.plan.gaps(p.way, (mid - w / 2.0, mid + w / 2.0));
            let free = |mid: f64| {
                let gaps = gaps_at(mid);
                (lines.iter().all(|l| (l.0 - mid).abs() >= apart - 1e-6) && !gaps.is_empty() && gaps.iter().all(|g| !hits(mid, (g.from, g.to))))
                    .then_some(gaps)
            };
            // Beside a rafter that comes down to the plate in its place: always on the side of the joist before it, so that
            // two that move do not move apart, and one along an edge into the piece.
            let moved = beside.iter().flat_map(|(_, v, _)| [v.0 - w / 2.0, v.1 + w / 2.0]).filter(|m| (m - mid).abs() < 2.0 * w);
            let mut tried: Vec<f64> = [mid].into_iter().chain(moved).collect();
            let away = |m: f64| if left { m < mid - 1e-6 } else { m > mid + 1e-6 };
            tried.sort_by(|a, b| away(*a).cmp(&away(*b)).then((a - mid).abs().total_cmp(&(b - mid).abs())));
            let studs = studs.iter().find_map(|v| past_the_studs(*v, mid, w)).filter(|_| !nailed);
            let Some((mid, mut gaps)) = studs.into_iter().chain(tried).find_map(|m| Some((m, free(m)?))) else { continue };
            if nailed {
                // Both ends beside a rafter, or on something else that is there.
                let by = |u: f64| {
                    beside
                        .iter()
                        .any(|(_, v, r)| (v.0 - mid - w / 2.0).abs().min((v.1 - mid + w / 2.0).abs()) < 2e-3 && r.0 < u + 0.05 && r.1 > u - 0.05)
                };
                // The headers of a hole, and the wall a dormer stands behind.
                let at_a_face = |u: f64| {
                    let (p, z) = (p.way * u + n * mid, (self.c.foot, self.top()));
                    faces.iter().any(|b| b.faces(p, z))
                };
                let before = gaps.len();
                let on_a_wall = |u: f64| {
                    let p = p.way * u + n * mid;
                    self.c.walls.iter().any(|(a, b, half, _)| crate::poly::point_segment_dist(p, *a, *b) < half + 0.06)
                };
                gaps.retain(|g| {
                    let ends = [(g.from, 1.0), (g.to, -1.0)];
                    ends.into_iter().all(|(u, inward)| by(u + 0.03 * inward) || on_a_wall(u + 0.03 * inward) || at_a_face(u - held::GAP * inward))
                });
                open |= gaps.len() < before;
            }
            if !gaps.is_empty() {
                lines.push((mid, gaps));
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(least) = p.short {
            // From the wall to the first long one, not past it.
            lines.iter_mut().for_each(|(_, gaps): &mut (f64, Vec<_>)| {
                gaps.sort_by(|a, b| a.from.total_cmp(&b.from));
                gaps.truncate(1);
                gaps.retain(|g| g.to - g.from > least);
            });
        }
        // Nothing is nailed to a stub of one.
        lines.iter_mut().for_each(|(_, gaps): &mut (f64, Vec<_>)| gaps.retain(|g| g.to - g.from > LEAST_SHORT));
        bay.lines = lines;
        bay.plan.avoid = beside.iter().map(|(r, ..)| (*r).clone()).collect();
        bay.joists(None::<fn(Vec2) -> bool>);
        if bay.full {
            self.say(format!("the joists over its ceiling stop at {} pieces", super::MOST));
        }
        self.unheld |= open;
        let far = bay.far.iter().map(|f| f.0).fold(0.0, f64::max);
        if far > 0.0 {
            self.far = true;
            self.say(format!("the joists over its ceiling run {far:.2} m with nothing under them, further than a board is long"));
        }
        let pieces = self.with_headers(p, std::mem::take(&mut bay.out));
        for piece in pieces {
            let long = (p.short.is_none() && piece.role == MemberRole::Joist).then(|| piece.ring.clone());
            let before = self.boards.len();
            self.board(piece);
            // The short ones beside it end at the long ones.
            self.taken.extend(long.filter(|_| self.boards.len() > before).map(|ring| (ring, p.way)));
        }
    }

    /// The boards `out` of the piece `p`: where joists end short of the wall under a valley, they end at a header between the
    /// next two that go on past them.
    fn with_headers(&mut self, p: &Patch, mut out: Vec<Piece>) -> Vec<Piece> {
        let (d, n, w) = (p.way, p.way.perp(), self.size.width);
        let at_nothing =
            |(a, b): &(Vec2, Vec2)| (*b - *a).normalized().cross(d).abs() > SAME_WAY && self.on(*a, *b).is_none() && !self.at_a_storey(*a, *b);
        let bare: Vec<(Vec2, Vec2)> = p.rings.iter().flat_map(|r| sides(r)).filter(at_nothing).collect();
        // Those beside rafters are nailed to them at their ends.
        if p.short.is_some() || bare.is_empty() || self.c.held == Held::Rafters {
            return out;
        }
        // Seen from the end in question: how far each joist goes, and where it lies across.
        for back in [1.0, -1.0] {
            let along = d * -back;
            let joists: Vec<Reaching> = (0..out.len())
                .filter(|k| out[*k].role == MemberRole::Joist)
                .map(|k| {
                    let (u, v) = (crate::panelling::extent(&out[k].ring, along), crate::panelling::extent(&out[k].ring, n));
                    let tip = along * u.1 + n * ((v.0 + v.1) / 2.0);
                    Reaching { k, u, v, loose: bare.iter().any(|(a, b)| crate::poly::point_segment_dist(tip, *a, *b) < w) }
                })
                .collect();
            for (cut, faces) in short_of_the_wall(&joists, w) {
                let Some((left, right)) = faces else { continue };
                let ring = |at: f64| [(at - w, left), (at - w, right), (at, right), (at, left)].map(|(u, v)| along * u + n * v).to_vec();
                let clear = |at: &f64| ring(*at).iter().chain(&[along * *at + n * ((left + right) / 2.0)]).all(|q| self.is_clear(*q));
                let nearest = cut.iter().map(|j| j.u.1).fold(f64::INFINITY, f64::min);
                let Some(at) = (0..80).map(|k| nearest - 0.02 * f64::from(k)).find(clear) else { continue };
                for j in cut {
                    let (from, to) = (j.u.0, at - w);
                    if to - from > LEAST_SHORT {
                        let ring = [(from, j.v.0), (from, j.v.1), (to, j.v.1), (to, j.v.0)].map(|(u, v)| along * u + n * v).to_vec();
                        out[j.k].ring = crate::poly::ensure_ccw(&ring);
                    }
                }
                out.push(Piece { ring: crate::poly::ensure_ccw(&ring(at)), role: MemberRole::Header, along: n });
            }
        }
        out
    }

    /// Whether a joist fits under all rafters at `p`.
    fn is_clear(&self, p: Vec2) -> bool {
        let on = self.c.slopes.iter().filter(|s| s.rings.iter().any(|r| holds(r, p)));
        on.map(|s| s.under(p)).fold(f64::INFINITY, f64::min) >= self.top()
    }

    /// One board of a piece at its height: a ledger no higher than the roof over it leaves room for, and beside the rafters
    /// that stand in its place.
    fn board(&mut self, piece: Piece) {
        let into = |r: &[Vec2]| super::floor::field::into(r, &piece.ring) > CLEAR;
        if piece.role != MemberRole::Ledger {
            // Two pieces of the ceiling can each put one in the same place where they meet.
            let b = box_of(&piece.ring);
            let near = |o: &Box2| b[0].0 < o[0].1 && b[0].1 > o[0].0 && b[1].0 < o[1].1 && b[1].1 > o[1].0;
            if self.boxes.iter().zip(&self.boards).any(|(o, there)| near(o) && into(&there.0.ring)) {
                return;
            }
            // A piece between two joists goes where no rafter and no stud stands.
            if piece.role == MemberRole::Blocking && self.taken.iter().any(|t| into(&t.0)) {
                return;
            }
            return self.lay((piece, self.c.foot, self.size.clone()));
        }
        let d = piece.along;
        let over = |p: &Vec2| {
            let on = self.c.slopes.iter().filter(|s| s.rings.iter().any(|r| holds(r, *p)));
            on.map(|s| s.under(*p) + if s.along.cross(d).abs() < SAME_WAY { s.deep } else { 0.0 }).fold(f64::INFINITY, f64::min)
        };
        let room = piece.ring.iter().map(over).fold(f64::INFINITY, f64::min) - self.c.foot;
        let Some(size) = self.size.fitting(self.timber.standard, room.max(0.0)) else { return };
        let span = crate::panelling::extent(&piece.ring, d);
        let mut free = vec![span];
        let ledgers = self.boards.iter().filter(|b| b.0.role == MemberRole::Ledger).map(|b| (&b.0.ring, b.0.along));
        for (r, _) in self.taken.iter().map(|t| (&t.0, t.1)).chain(ledgers).filter(|(r, way)| way.cross(d).abs() < SAME_WAY && into(r)) {
            free = super::storeys::without(free, &[crate::panelling::extent(r, d)]);
        }
        // The studs of a wall are in its way whichever way that runs.
        for b in self.c.blocks.iter().filter(|b| into(&b.own)) {
            free = super::storeys::without(free, &[crate::panelling::extent(&b.own, d)]);
        }
        let v = crate::panelling::extent(&piece.ring, d.perp());
        for u in free.into_iter().filter(|u| u.1 - u.0 > 0.1) {
            let ring = if u == span {
                piece.ring.clone()
            } else {
                [(u.0, v.0), (u.1, v.0), (u.1, v.1), (u.0, v.1)].map(|(u, v)| d * u + d.perp() * v).to_vec()
            };
            self.lay((Piece { ring, ..piece.clone() }, self.c.foot, size.clone()));
        }
    }

    fn lay(&mut self, board: Laid1) {
        self.boxes.push(box_of(&board.0.ring));
        self.boards.push(board);
    }

    /// The room `p` is in, else the nearest one; `boxes` are round the rooms.
    fn room_at(&self, p: Vec2, boxes: &[Box2]) -> Option<ArchId> {
        let mut best: Option<(ArchId, f64)> = None;
        for ((id, ring), b) in self.c.rooms.iter().zip(boxes) {
            let past = |v: f64, (lo, hi): (f64, f64)| (lo - v).max(v - hi).max(0.0);
            let least = past(p.x, b[0]).max(past(p.y, b[1]));
            if best.is_some_and(|b| least >= b.1) {
                continue;
            }
            let off = if least == 0.0 && holds(ring, p) {
                0.0
            } else {
                sides(ring).map(|(a, b)| crate::poly::point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min)
            };
            if best.is_none_or(|b| off < b.1) {
                best = Some((*id, off));
            }
        }
        best.map(|b| b.0)
    }

    /// Where the joist `p` is cut out over plates a little higher than its foot.
    fn seats(&self, p: &Piece) -> Vec<Seat> {
        let on = |r: &&Rest| r.is_level() && r.plane[2] > self.c.foot + CLEAR && r.plane[2] < self.c.foot + NOTCH;
        let cut = |r: &Rest| {
            let shared = super::roof::cut::common(&p.ring, &r.ring);
            (crate::poly::ring_area(&shared) > 1e-5).then(|| Seat::new(crate::panelling::extent(&shared, p.along), r.plane[2]))
        };
        let mut out: Vec<Seat> = self.c.rests.iter().filter(on).filter_map(cut).collect();
        out.sort_by(|a, b| a.from.total_cmp(&b.from));
        out
    }

    /// The boards as members of the room under their middle.
    fn done(mut self) -> CeilingMade {
        let mut out: BTreeMap<ArchId, Laid> = BTreeMap::new();
        let id = self.c.id();
        let boxes: Vec<Box2> = self.c.rooms.iter().map(|r| box_of(&r.1)).collect();
        for (piece, foot, size) in self.boards.clone() {
            let mid = crate::poly::centre(&piece.ring);
            let room = self.room_at(mid, &boxes).unwrap_or(id);
            let trims = if piece.role == MemberRole::Ledger { Vec::new() } else { self.trims(&piece.ring, piece.along, foot + size.depth) };
            let (z, material) = ((foot, foot + size.depth), self.timber.material.clone());
            let seats = if piece.role == MemberRole::Joist { self.seats(&piece) } else { Vec::new() };
            let board = Board { ring: piece.ring, z, along: piece.along, seats, trims, material, ..Default::default() };
            out.entry(room).or_insert_with(|| Laid::new(Framed::Ceiling, room)).add(piece.role, Place::At(mid), size, board);
        }
        let mut all: Vec<Member> = out.into_values().flat_map(Laid::done).collect();
        if self.far && self.ends_at_nothing(&all) {
            self.say("some joists over its ceiling end at nothing: the roof is too low there for a board to hold them".to_string());
        }
        if let Some(text) = self.left_out(&mut all) {
            self.say(text);
        }
        let laid = all.iter().any(|m| m.key.role == MemberRole::Joist);
        if self.unheld && (!laid || self.has_gaps(&all)) {
            self.say("some joists over its ceiling are left out: no rafter is beside their ends".to_string());
        }
        if laid && !self.far && !self.notes.iter().any(|n| n.contains("left out")) && self.has_gaps(&all) {
            self.say("some joists over its ceiling stand further apart than asked for: there is no room for one between them".to_string());
        }
        let mut rooms: BTreeMap<ArchId, Vec<Member>> = BTreeMap::new();
        for m in all {
            rooms.entry(m.key.host.id).or_default().push(m);
        }
        let rooms: BTreeMap<ArchId, Members> = rooms.into_iter().map(|(id, m)| (id, m.into_iter().collect())).collect();
        // Nailed to the rafters they stand as far apart as these.
        let beside = self.c.slopes.iter().map(|s| s.spacing).fold(0.0, f64::max);
        let spacing = if self.c.held == Held::Rafters { beside } else { self.spacing };
        let of = |members: &Members| {
            let long = members.iter().filter(|m| m.key.role == MemberRole::Joist).max_by(|a, b| a.length.total_cmp(&b.length))?;
            let direction = long.board.along.angle().to_degrees().rem_euclid(180.0);
            Some(Joists::new(self.size.clone(), spacing, direction, self.c.foot))
        };
        let joists = rooms.iter().filter_map(|(id, m)| Some((*id, of(m)?))).collect();
        let notes = self.notes.into_iter().map(|text| RoofNote::new(Host::new(Framed::Ceiling, id), text)).collect();
        CeilingMade { rooms, joists, notes }
    }
}

impl Made<'_> {
    /// Whether the joists stand further apart than asked for somewhere with room for them under the roof.
    fn has_gaps(&self, all: &[Member]) -> bool {
        let top = self.top() + CLEAR;
        // Beside a wall the ceiling is fixed to that.
        let at_a_wall =
            |p: Vec2| self.c.rests.iter().any(|r| sides(&r.ring).any(|(a, b)| crate::poly::point_segment_dist(p, a, b) < self.spacing / 2.0));
        let counts = |p: Vec2| {
            let mut over = self.c.slopes.iter().filter(|s| s.rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, p))).peekable();
            let storey = self.c.over.iter().any(|r| cadcraft_geom::point_in_polygon(r, p));
            over.peek().is_some() && over.all(|s| s.under(p) > top) && !storey && !at_a_wall(p)
        };
        // Those beside the rafters stand as these do.
        let nailed = self.c.slopes.iter().map(|s| s.spacing).filter(|_| self.c.held == Held::Rafters).fold(0.0, f64::max);
        super::gaps::is_open(&self.c.outline, all.iter().map(|m| &m.board), self.spacing.max(nailed), counts)
    }

    /// Whether nothing holds an end of one of the joists `all`.
    fn ends_at_nothing(&self, all: &[Member]) -> bool {
        self.beside(|beside| held::is_a_joist_loose(all, beside))
    }

    /// Gives `then` what holds the joists besides each other.
    fn beside<T>(&self, then: impl FnOnce(&[held::Body]) -> T) -> T {
        let roof = self.c.roofs.iter().flat_map(|m| m.iter()).map(|m| held::Body::of(m));
        let fronts = self.dormers().map(|d| held::Body::rest(&d.front));
        let beside: Vec<held::Body> = self.c.rests.iter().map(held::Body::rest).chain(roof).chain(fronts).collect();
        then(&beside)
    }

    /// Leaves the boards out that nothing holds; what there is to say about them.
    fn left_out(&self, all: &mut Vec<Member>) -> Option<String> {
        let counts = |m: &Member| match m.key.role {
            MemberRole::Joist => !self.far,
            role => matches!(role, MemberRole::Rim | MemberRole::Header | MemberRole::Trimmer),
        };
        let out = self.beside(|beside| held::prune(all, (beside, held::Kind::Joist), counts, |_| false));
        held::said(&out, "rest")
    }
}

/// A joist seen from one of its ends: how far it goes, where it lies across, and whether that end lies at nothing.
#[derive(Clone, Copy)]
struct Reaching {
    k: usize,
    u: (f64, f64),
    v: (f64, f64),
    loose: bool,
}

/// Those of `joists` that end at nothing, with the faces of the next two on both sides that go on past them, where there are
/// two.
fn short_of_the_wall(joists: &[Reaching], w: f64) -> Vec<(Vec<Reaching>, Option<(f64, f64)>)> {
    let mut out: Vec<(Vec<Reaching>, Option<(f64, f64)>)> = Vec::new();
    for j in joists.iter().filter(|j| j.loose) {
        let past = || joists.iter().filter(|o| !o.loose && o.u.0 < j.u.1 - 2.0 * w && o.u.1 > j.u.1 - 2.0 * w);
        let left = past().map(|o| o.v.1).filter(|v| *v < j.v.0 + 1e-6).fold(f64::NEG_INFINITY, f64::max);
        let right = past().map(|o| o.v.0).filter(|v| *v > j.v.1 - 1e-6).fold(f64::INFINITY, f64::min);
        let faces = (right - left < LONGEST_HEADER).then_some((left, right));
        match out.iter_mut().find(|(_, there)| *there == faces) {
            Some((own, _)) => own.push(*j),
            None => out.push((vec![*j], faces)),
        }
    }
    out
}

/// How far the joists of a piece run free at most.
struct Reach {
    longest: f64,
}

/// The places for joists nailed to rafters, `w` thick: on one side of each, the same one all along the house.
fn beside_the_rafters(rafters: &[(&Vec<Vec2>, (f64, f64), (f64, f64))], w: f64) -> Vec<f64> {
    let mut out: Vec<f64> = rafters.iter().filter(|(_, v, _)| (v.1 - v.0 - w).abs() < 0.02).map(|(_, v, _)| v.1 + w / 2.0).collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|b, a| *b - *a < w);
    out
}

/// The place beside the studs over `v` for a joist `w` thick at `mid` that they are a part of the way of.
fn past_the_studs(v: (f64, f64), mid: f64, w: f64) -> Option<f64> {
    let shared = v.1.min(mid + w / 2.0) - v.0.max(mid - w / 2.0);
    (shared > CLEAR && shared < w - CLEAR).then(|| if v.0 > mid - w / 2.0 { v.0 - w / 2.0 - 1e-5 } else { v.1 + w / 2.0 + 1e-5 })
}

/// What of the convex `ring` lies where the plane `z` = a x + b y + c is under `most`.
fn below(ring: &[Vec2], [a, b, c]: [f64; 3], most: f64) -> Vec<Vec2> {
    let g = Vec2::new(a, b);
    let long = g.dot(g);
    if ring.len() < 3 {
        return Vec::new();
    }
    if long < 1e-12 {
        return if c < most { ring.to_vec() } else { Vec::new() };
    }
    left_of(ring, g * ((most - c) / long), g.perp())
}

fn holds(ring: &[Vec2], p: Vec2) -> bool {
    cadcraft_geom::point_in_polygon(ring, p) || sides(ring).any(|(a, b)| crate::poly::point_segment_dist(p, a, b) < 2e-3)
}

/// The strip `ring` along the foot of a slope that rises along `up`, and beside each end where the slope narrows as it
/// goes up the corner next to it.
fn past_the_hips(ring: &[Vec2], up: Vec2) -> Vec<Vec<Vec2>> {
    let ring = crate::poly::ensure_ccw(ring);
    let mut out = vec![ring.clone()];
    for (a, b) in sides(&ring) {
        let outward = -(b - a).normalized().perp();
        if outward.dot(up) > SAME_WAY && outward.dot(up) < 1.0 - SAME_WAY {
            let (low, high) = if a.dot(up) < b.dot(up) { (a, b) } else { (b, a) };
            out.push(vec![low, high, low + up * (high - low).dot(up)]);
        }
    }
    out
}

/// Whether the boxes round two rings meet.
fn near(a: &[Vec2], b: &[Vec2]) -> bool {
    [Vec2::X, Vec2::Y].into_iter().all(|d| {
        let ((s, t), (u, v)) = (crate::panelling::extent(a, d), crate::panelling::extent(b, d));
        s < v && t > u
    })
}

/// How much of the slope `ring` lies over `outline`, near enough to choose by.
fn covered(outline: &[Vec2], ring: &[Vec2]) -> f64 {
    let ((x0, x1), (y0, y1)) = (crate::panelling::extent(outline, Vec2::X), crate::panelling::extent(outline, Vec2::Y));
    let mut hits = 0u32;
    for i in 0..20 {
        for k in 0..20 {
            let p = Vec2::new(x0 + (x1 - x0) * (f64::from(i) + 0.5) / 20.0, y0 + (y1 - y0) * (f64::from(k) + 0.5) / 20.0);
            hits += u32::from(cadcraft_geom::point_in_polygon(outline, p) && cadcraft_geom::point_in_polygon(ring, p));
        }
    }
    f64::from(hits) / 400.0 * (x1 - x0) * (y1 - y0)
}

/// One ceiling with what it was laid out from.
#[derive(Clone, Debug)]
pub(super) struct Part {
    pub input: CeilingIn,
    pub made: Arc<CeilingMade>,
}

pub(super) type Ceilings = BTreeMap<ArchId, Part>;

/// The frames of all `ceilings`; one of `old` with the same input is used again.
pub(super) fn made(ceilings: Vec<CeilingIn>, mut old: Ceilings, timber: &Timber) -> Ceilings {
    let one = |input: CeilingIn| {
        let id = input.id();
        let made = old.remove(&id).filter(|p| p.input == input).map_or_else(|| Arc::new(lay(&input, timber)), |p| p.made);
        (id, Part { input, made })
    };
    ceilings.into_iter().map(one).collect()
}
