//! The spaces in a building: what is indoors, room by room, for lighting that must tell a room from
//! the open air. Rooms, their outlines and their floors are the document's; how high each reaches comes
//! from the regions its ceiling is made of ([`crate::ceiling`]), before lamps and skylights are cut
//! into it.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_arch::poly::point_segment_dist;
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ArchModel, Room, RoomType};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::ceiling::{CeilingIn, rough_pieces};
use crate::planar::{Piece, PlaneZ};

/// A part of a building under one ceiling: a room, the part of one under one slope of its ceiling, or
/// the passage a door or a window makes through a thick wall.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    /// The room whose ceiling is over it.
    pub room: ArchId,
    /// The outline in plan, `[ax, ay, bx, by]` an edge, in no order: a place is inside where a line from it
    /// crosses an odd number of them.
    pub edges: Vec<[f64; 4]>,
    /// The lowest place in it.
    pub low: f64,
    /// The height of its ceiling at (x, y): `a x + b y + c`.
    pub ceiling: [f64; 3],
}

/// How far a space reaches above its ceiling and an opening's past its head and sill: as far off a face
/// as a place on it is looked up.
const SLACK: f64 = 0.05;
/// The slack a ceiling plane carries above the ceiling it stands for (see [`SLACK`]); a grid of a room
/// takes its height from the ceiling, not from the slack.
pub(crate) const CEILING_SLACK: f64 = SLACK;
/// Walls up to this thick are bridged by the rooms on their sides ([`Space`]'s users add a margin).
const THIN_WALL: f64 = 0.2;

impl Space {
    /// The space over the outline `rings`; `None` for one that is not finite or has no area.
    pub fn new(room: ArchId, rings: &[&[Vec2]], low: f64, ceiling: [f64; 3]) -> Option<Space> {
        let sides = |r: &[Vec2]| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| [a.x, a.y, b.x, b.y]).collect::<Vec<_>>();
        let edges: Vec<[f64; 4]> = rings.iter().flat_map(|r| sides(r)).filter(|e| e[0] != e[2] || e[1] != e[3]).collect();
        Self::within(room, edges, low, ceiling)
    }

    fn within(room: ArchId, edges: Vec<[f64; 4]>, low: f64, ceiling: [f64; 3]) -> Option<Space> {
        let finite = edges.iter().flatten().chain(&ceiling).chain([&low]).all(|v| v.is_finite());
        (finite && edges.len() >= 3).then_some(Space { room, edges, low, ceiling })
    }

    /// Whether it holds `p` at the height `z`.
    pub fn holds(&self, p: Vec2, z: f64) -> bool {
        z > self.low && z < self.ceiling[0] * p.x + self.ceiling[1] * p.y + self.ceiling[2] && self.covers(p)
    }

    /// Whether `p` lies inside the outline.
    fn covers(&self, p: Vec2) -> bool {
        crosses(&self.edges, p)
    }
}

fn crosses(edges: &[[f64; 4]], p: Vec2) -> bool {
    edges.iter().filter(|e| (e[1] > p.y) != (e[3] > p.y) && p.x < e[0] + (p.y - e[1]) / (e[3] - e[1]) * (e[2] - e[0])).count() % 2 == 1
}

/// The spaces under a room's ceiling, their floor not known yet: one for a level ceiling, one for each
/// slope of any other.
pub(crate) fn under(i: &CeilingIn) -> Vec<Space> {
    let room = &i.room;
    // The rooms above are left out: what is open below them is theirs down to the floor.
    let bare = CeilingIn { cuts: Vec::new(), above: Vec::new(), ..i.clone() };
    let pieces = rough_pieces(&bare);
    if pieces.iter().all(|p| p.plane.is_flat()) {
        let top = pieces.iter().map(|p| p.plane.c).fold(f64::NEG_INFINITY, f64::max);
        let rings: Vec<&[Vec2]> = std::iter::once(&room.polygon).chain(&room.holes).map(Vec::as_slice).collect();
        return Space::new(room.id, &rings, 0.0, [0.0, 0.0, top + SLACK]).into_iter().collect();
    }
    slopes(&pieces).into_iter().filter_map(|(p, edges)| Space::within(room.id, edges, 0.0, [p.a, p.b, p.c + SLACK])).collect()
}

/// The spaces of `model`, given its rooms with a ceiling in the scene and what is [`under`] each. Any
/// other room is open to the sky.
pub(crate) fn of<'a>(model: &ArchModel, rooms: impl Iterator<Item = (&'a Room, &'a [Space])>) -> Vec<Space> {
    let mut out = Vec::new();
    for (room, under) in rooms {
        let low = lowest(model, room);
        out.extend(under.iter().filter(|_| low.is_finite()).map(|s| Space { low, ..s.clone() }));
    }
    let passages = passages(model, &out);
    out.extend(passages);
    out
}

fn elevation(model: &ArchModel, level: u32) -> Option<(f64, f64)> {
    let l = model.levels.iter().find(|l| l.index == level)?;
    Some((l.elevation, if l.structure.is_finite() { l.structure.max(0.0) } else { 0.0 }))
}

/// Where `room` begins: the underside of its floor, or of the lowest floor under a room that has none.
fn lowest(model: &ArchModel, room: &Room) -> f64 {
    let own = |r: &Room| elevation(model, r.level).map(|(z, structure)| z + cadcraft_arch::floor::room_offset(r).min(0.0) - structure);
    let at = own(room).unwrap_or(f64::NAN);
    if room.room_type != RoomType::OpenBelow {
        return at;
    }
    let inner = |r: &Room| cadcraft_geom::region::interior_point(&r.polygon);
    let over =
        |r: &Room| inner(room).is_some_and(|p| point_in_polygon(&r.polygon, p)) || inner(r).is_some_and(|p| point_in_polygon(&room.polygon, p));
    let below = model.rooms.iter().filter(|r| own(r).is_some_and(|z| z < at) && over(r));
    below.filter_map(own).fold(at, f64::min)
}

/// The planes of `pieces`, each with the outline of all the pieces under it.
fn slopes(pieces: &[Piece]) -> Vec<(PlaneZ, Vec<[f64; 4]>)> {
    let mut parts: Vec<(PlaneZ, Vec<&Piece>)> = Vec::new();
    for p in pieces {
        match parts.iter_mut().find(|(plane, _)| *plane == p.plane) {
            Some((_, list)) => list.push(p),
            None => parts.push((p.plane, vec![p])),
        }
    }
    parts.into_iter().map(|(plane, list)| (plane, outline(&list))).collect()
}

/// The corner at `p`: places a tenth of a millimetre apart are one.
fn corner(p: Vec2) -> [i64; 2] {
    [(p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64]
}

/// The edges of `pieces`, without those two of them share.
fn outline(pieces: &[&Piece]) -> Vec<[f64; 4]> {
    let mut seen: BTreeMap<[[i64; 2]; 2], ([Vec2; 2], bool)> = BTreeMap::new();
    for ring in pieces.iter().flat_map(|p| std::iter::once(&p.outer).chain(&p.holes)) {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let (ka, kb) = (corner(*a), corner(*b));
            if ka != kb {
                let e = seen.entry(if ka < kb { [ka, kb] } else { [kb, ka] }).or_insert(([*a, *b], false));
                e.1 = !e.1;
            }
        }
    }
    let edges = joined(seen.into_values().filter(|(_, odd)| *odd).map(|(e, _)| e).collect());
    edges.iter().map(|[a, b]| [a.x, a.y, b.x, b.y]).collect()
}

/// `edges` with those that run on in a straight line made one.
fn joined(mut edges: Vec<[Vec2; 2]>) -> Vec<[Vec2; 2]> {
    let mut at: BTreeMap<[i64; 2], Vec<usize>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        e.iter().for_each(|p| at.entry(corner(*p)).or_default().push(i));
    }
    let mut gone = BTreeSet::new();
    for k in at.keys().copied().collect::<Vec<_>>() {
        let Some(&[i, j]) = at.get(&k).map(Vec::as_slice) else { continue };
        let (Some(&[a, b]), Some(&[c, d])) = (edges.get(i), edges.get(j)) else { continue };
        let (from, mid) = if corner(a) == k { (b, a) } else { (a, b) };
        let to = if corner(c) == k { d } else { c };
        if corner(from) == corner(to) || point_segment_dist(mid, from, to) > 1e-5 {
            continue;
        }
        if let Some(e) = edges.get_mut(i) {
            *e = [from, to];
        }
        gone.insert(j);
        at.entry(corner(to)).or_default().iter_mut().filter(|n| **n == j).for_each(|n| *n = i);
    }
    edges.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, e)| e).collect()
}

/// What the openings in walls too thick for the rooms' margin add: the whole passage between two rooms,
/// and the inner half of an opening to the outside.
fn passages(model: &ArchModel, rooms: &[Space]) -> Vec<Space> {
    let mut out = Vec::new();
    for o in &model.openings {
        let Some(w) = model.walls.iter().find(|w| w.id == o.host).filter(|w| w.thickness > THIN_WALL) else { continue };
        // Where the opening is, a curved wall runs as this straight one.
        let w = w.straight_at(o.offset);
        let along = w.end - w.start;
        if !(along.len() > 1e-6 && o.width > 0.0 && o.height > 0.0) {
            continue;
        }
        let u = along * (1.0 / along.len());
        let across = Vec2::new(-u.y, u.x);
        let middle = w.start + u * o.offset;
        let sill = w.bottom_z(&model.levels) + o.sill;
        let side = |s: f64| {
            let p = middle + across * (s * (w.thickness / 2.0 + 0.05));
            let z = sill + o.height / 2.0;
            rooms.iter().find(|r| r.holds(p, z))
        };
        let (left, right) = (side(1.0), side(-1.0));
        let Some(room) = left.or(right) else { continue };
        let reach = |there: bool| if there { w.thickness / 2.0 } else { 0.0 };
        let (a, b) = (across * reach(left.is_some()), across * -reach(right.is_some()));
        let half = u * (o.width / 2.0);
        let ring = [middle - half + a, middle + half + a, middle + half + b, middle - half + b];
        out.extend(Space::new(room.room, &[&ring], sill - SLACK, [0.0, 0.0, sill + o.height + SLACK]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scene3d, incremental::SceneCache};
    use cadcraft_doc::arch::{Level, LightFixture, Opening, OpeningKind, RoomType, Wall};

    /// Every way of making a scene hands down the same spaces and the same exits.
    #[test]
    fn a_rebuilt_scene_has_the_spaces_of_a_new_one() {
        let ring = |x: f64| [(x, 0.0), (x + 4.0, 0.0), (x + 4.0, 5.0), (x, 5.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
        m.rooms = (0..3).map(|k| Room { id: ArchId(k), polygon: ring(f64::from(k) * 5.0), ..Default::default() }).collect();
        m.rooms[2].room_type = RoomType::Deck;
        let (mut cache, _) = SceneCache::new(&m);
        let first = cache.scene().clone();
        assert_eq!((first.spaces.len(), &first.spaces), (2, &Scene3d::build(&m).spaces));
        let before = Scene3d::build(&m);
        m.rooms[0].ceiling_height = Some(3.0);
        m.lights.push(LightFixture::new(ArchId(0), "Recessed pot light", Vec2::new(2.0, 2.0)));
        let full = Scene3d::build(&m);
        assert!((full.spaces[0].ceiling[2] - 3.0 - SLACK).abs() < 1e-9);
        cache.update(&m);
        assert_eq!(cache.scene().spaces, full.spaces);
        assert_eq!(Scene3d::build_dirty(&m, &BTreeSet::from([ArchId(0)]), &before).spaces, full.spaces);
        let (start, end) = (Vec2::new(0.0, -0.1), Vec2::new(4.0, -0.1));
        m.walls.push(Wall { id: ArchId(1), start, end, thickness: 0.2, ..Default::default() });
        m.openings.push(Opening {
            id: ArchId(1),
            host: ArchId(1),
            offset: 2.0,
            width: 1.0,
            height: 1.0,
            sill: 1.0,
            kind: OpeningKind::Window,
            ..Default::default()
        });
        let full = Scene3d::build(&m);
        cache.update(&m);
        assert_eq!((full.exits.len(), &cache.scene().exits), (1, &full.exits));
        assert_eq!(Scene3d::build_dirty(&m, &BTreeSet::from([ArchId(1)]), &before).exits, full.exits);
    }
}
