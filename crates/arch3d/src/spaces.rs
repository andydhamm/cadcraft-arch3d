//! The spaces in a building: what is indoors, room by room, for lighting that must tell a room from
//! the open air. Rooms, their outlines and their floors are the document's; how high each reaches is
//! read from the ceiling built for it.

use std::collections::BTreeMap;

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{ArchModel, Room, RoomType};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::Mesh;
use crate::probe::part_of;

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

/// A hole in a sloping ceiling smaller than this (square metres) is a lamp's.
const LAMP_HOLE: f64 = 2.0;
/// How far a space reaches above its ceiling and an opening's past its head and sill: as far off a face
/// as a place on it is looked up.
const SLACK: f64 = 0.05;
/// Walls up to this thick are bridged by the rooms on their sides ([`Space`]'s users add a margin).
const THIN_WALL: f64 = 0.2;

impl Space {
    /// The space over the outline `rings`; `None` for one that is not finite or has no area.
    pub fn new(room: ArchId, rings: &[&[Vec2]], low: f64, ceiling: [f64; 3]) -> Option<Space> {
        let sides = |r: &[Vec2]| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| [a.x, a.y, b.x, b.y]).collect::<Vec<_>>();
        let edges: Vec<[f64; 4]> = rings.iter().flat_map(|r| sides(r)).filter(|e| e[0] != e[2] || e[1] != e[3]).collect();
        let finite = edges.iter().flatten().chain(&ceiling).chain([&low]).all(|v| v.is_finite());
        (finite && edges.len() >= 3).then_some(Space { room, edges, low, ceiling })
    }

    /// Whether `p` lies inside the outline.
    fn covers(&self, p: Vec2) -> bool {
        crosses(&self.edges, p)
    }
}

fn crosses(edges: &[[f64; 4]], p: Vec2) -> bool {
    edges.iter().filter(|e| (e[1] > p.y) != (e[3] > p.y) && p.x < e[0] + (p.y - e[1]) / (e[3] - e[1]) * (e[2] - e[0])).count() % 2 == 1
}

/// The spaces of `model`, given the meshes its rooms were built as. A room without a ceiling is open to
/// the sky and has none.
pub fn of<'a>(model: &ArchModel, meshes: impl Iterator<Item = &'a Mesh>) -> Vec<Space> {
    let mut ceilings: BTreeMap<ArchId, Vec<&Mesh>> = BTreeMap::new();
    for m in meshes.filter(|m| part_of(m) == "ceiling") {
        ceilings.entry(m.object).or_default().push(m);
    }
    let mut out = Vec::new();
    for room in &model.rooms {
        let Some(over) = ceilings.get(&room.id) else { continue };
        let low = lowest(model, room);
        let slopes = slopes(over);
        if slopes.is_empty() {
            let top = over.iter().map(|m| f64::from(m.bounds().max[2])).fold(f64::NEG_INFINITY, f64::max);
            let rings: Vec<&[Vec2]> = std::iter::once(&room.polygon).chain(&room.holes).map(Vec::as_slice).collect();
            out.extend(Space::new(room.id, &rings, low, [0.0, 0.0, top + SLACK]));
        } else {
            out.extend(slopes.into_iter().map(|(plane, edges)| Space { room: room.id, edges, low, ceiling: plane }));
        }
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

/// The sloping parts of a room's ceiling: the plane of each and its outline without the holes of lamps.
/// Empty for a ceiling that is level everywhere.
fn slopes(ceiling: &[&Mesh]) -> Vec<([f64; 3], Vec<[f64; 4]>)> {
    let mut parts: BTreeMap<[i64; 3], ([f64; 3], Vec<[Vec2; 3]>)> = BTreeMap::new();
    let mut sloping = false;
    for m in ceiling {
        let down = |i: &u32| m.normals.get(*i as usize).is_some_and(|n| n[2] < -0.1);
        for t in m.indices.chunks_exact(3).filter(|t| t.iter().all(down)) {
            let corner = |i: &u32| m.positions.get(*i as usize).map(|p| p.map(f64::from));
            let Some([a, b, c]) = t.iter().map(corner).collect::<Option<Vec<_>>>().and_then(|v| <[[f64; 3]; 3]>::try_from(v).ok()) else { continue };
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let d = u[0] * v[1] - u[1] * v[0];
            if d.abs() < 1e-9 {
                continue;
            }
            let (x, y) = ((u[2] * v[1] - u[1] * v[2]) / d, (u[0] * v[2] - u[2] * v[0]) / d);
            sloping |= x.hypot(y) > 1e-3;
            let plane = [x, y, a[2] - x * a[0] - y * a[1] + SLACK];
            // One plane for the triangles that agree about it to a centimetre where they are.
            let key = [(x * 200.0).round() as i64, (y * 200.0).round() as i64, 0];
            let same =
                parts.range(key..=[key[0], key[1], i64::MAX]).find(|(_, (p, _))| (p[0] * a[0] + p[1] * a[1] + p[2] - a[2] - SLACK).abs() < 0.01);
            let key = same.map_or([key[0], key[1], parts.len() as i64], |(k, _)| *k);
            parts.entry(key).or_insert((plane, Vec::new())).1.push([a, b, c].map(|p| Vec2::new(p[0], p[1])));
        }
    }
    if !sloping {
        return Vec::new();
    }
    parts.into_values().map(|(plane, tris)| (plane, outline(&tris))).filter(|(_, e)| e.len() >= 3).collect()
}

/// The edges around `tris` that no two of them share, without the closed rings of lamps' holes.
fn outline(tris: &[[Vec2; 3]]) -> Vec<[f64; 4]> {
    type Key = [i64; 2];
    let key = |p: Vec2| -> Key { [(p.x * 1000.0).round() as i64, (p.y * 1000.0).round() as i64] };
    let mut seen: BTreeMap<[Key; 2], ([Vec2; 2], bool)> = BTreeMap::new();
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ka, kb) = (key(a), key(b));
            if ka != kb {
                let e = seen.entry(if ka < kb { [ka, kb] } else { [kb, ka] }).or_insert(([a, b], false));
                e.1 = !e.1;
            }
        }
    }
    let edges: Vec<[Vec2; 2]> = seen.into_values().filter(|(_, odd)| *odd).map(|(e, _)| e).collect();
    let mut at: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        e.iter().for_each(|p| at.entry(key(*p)).or_default().push(i));
    }
    let as_line = |e: &[Vec2; 2]| [e[0].x, e[0].y, e[1].x, e[1].y];
    let mut keep = vec![true; edges.len()];
    let mut done = vec![false; edges.len()];
    for first in 0..edges.len() {
        let Some(ring) = ring_from(first, &edges, &at, &key, &mut done) else { continue };
        let points: Vec<Vec2> = ring.iter().map(|(_, p)| *p).collect();
        let size = points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - a.y * b.x).sum::<f64>().abs() / 2.0;
        let rest: Vec<[f64; 4]> = edges.iter().enumerate().filter(|(i, _)| !ring.iter().any(|(k, _)| k == i)).map(|(_, e)| as_line(e)).collect();
        if size < LAMP_HOLE && points.first().is_some_and(|p| crosses(&rest, *p)) {
            ring.iter().filter_map(|(i, _)| keep.get_mut(*i).map(|k| *k = false)).count();
        }
    }
    edges.iter().zip(keep).filter(|(_, k)| *k).map(|(e, _)| as_line(e)).collect()
}

/// The closed ring edge `first` is of, as its edges and where each begins; `None` for one looked at
/// before, and where more than two edges meet.
fn ring_from(
    first: usize,
    edges: &[[Vec2; 2]],
    at: &BTreeMap<[i64; 2], Vec<usize>>,
    key: &dyn Fn(Vec2) -> [i64; 2],
    done: &mut [bool],
) -> Option<Vec<(usize, Vec2)>> {
    let mut ring = Vec::new();
    let (mut i, mut from) = (first, edges.get(first)?[0]);
    loop {
        let seen = done.get_mut(i)?;
        if *seen {
            return (i == first && ring.len() >= 3).then_some(ring);
        }
        *seen = true;
        ring.push((i, from));
        let e = edges.get(i)?;
        let to = if key(e[0]) == key(from) { e[1] } else { e[0] };
        let next = at.get(&key(to)).filter(|n| n.len() == 2)?;
        i = *next.iter().find(|n| **n != i)?;
        from = to;
    }
}

/// What the openings in walls too thick for the rooms' margin add: the whole passage between two rooms,
/// and the inner half of an opening to the outside.
fn passages(model: &ArchModel, rooms: &[Space]) -> Vec<Space> {
    let mut out = Vec::new();
    for o in &model.openings {
        let Some(w) = model.walls.iter().find(|w| w.id == o.host).filter(|w| w.thickness > THIN_WALL) else { continue };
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
            rooms.iter().find(|r| r.covers(p) && z > r.low && z < r.ceiling[0] * p.x + r.ceiling[1] * p.y + r.ceiling[2])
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
