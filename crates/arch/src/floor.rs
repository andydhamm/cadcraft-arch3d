//! Where the floor of a room is.
//!
//! [`Room::floor_height`] is the room's floor above its level's floor: negative for a sunken room,
//! positive for a raised one. Everything that stands on a floor asks this module, never the level,
//! so the floor, the walls round it and the things on it agree.
//!
//! The rules:
//! - A porch, a deck and an Open Below room have no floor height of their own ([`room_offset`]).
//! - Heights measured from the floor (cabinets, fixtures, furnishings, outlets, wall and floor
//!   lights, base and chair moldings, railings) are measured from the room's own floor. Heights
//!   measured from a ceiling or from the wall (ceilings, ceiling lights, soffits, windows, niches,
//!   beams and the tops of walls and posts) are measured from the level's floor.
//! - A door stands on the higher of the two floors it joins, or on the only one it has
//!   ([`opening_offset`]).
//! - A wall reaches down to the lowest floor beside it ([`wall_drops`]), and down to the underside
//!   of that floor where there is a room below.

use cadcraft_doc::arch::curve::WallPath;
use cadcraft_doc::arch::{
    ArchId, ArchModel, Cabinet, Fixture, FixtureShape, Furnishing, FurnishingHost, LightFixture, LightMount, Opening, OpeningKind, Placement, Room,
    RoomType, StripFacing, Wall,
};
use cadcraft_geom::region::interior_point;
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::ceiling::room_at_point;
use crate::countertop::CounterOutline;
use crate::flight_cut::FlightCut;

/// The most a floor may be above or below its level's floor (m).
pub const MAX_FLOOR_OFFSET: f64 = 3.0;
/// Floors closer than this are at the same height (m).
const SAME: f64 = 1e-6;
/// How far past a wall's face a room is looked for (m).
const PROBE: f64 = 0.05;
/// How far a room edge may lie from a wall's body, or from another room's edge, and still be on it (m).
const ON: f64 = 1e-3;
/// The longest stretch of wall beside no room (a corner, the end of another wall) that takes the
/// floor of its neighbours (m).
const GAP: f64 = 0.6;
/// A wall reaching down less than this stays as it is (m).
const MIN_DROP: f64 = 2e-3;
/// How far a wall's drop reaches past the rough opening of a door in it (m).
const DOOR_MARGIN: f64 = 0.01;
/// Two elevations closer than this are the floor of the same level (m).
const AT_LEVEL: f64 = 0.05;

/// The room's floor above its level's floor: [`Room::floor_height`], at most [`MAX_FLOOR_OFFSET`]
/// either way. Zero without one and for a porch, a deck and an Open Below room.
pub fn room_offset(room: &Room) -> f64 {
    if !takes_floor_height(room.room_type) {
        return 0.0;
    }
    let h = room.floor_height.filter(|h| h.is_finite()).unwrap_or(0.0).clamp(-MAX_FLOOR_OFFSET, MAX_FLOOR_OFFSET);
    if h.abs() < SAME { 0.0 } else { h }
}

/// Whether a room of this type may have a floor height.
pub fn takes_floor_height(t: RoomType) -> bool {
    !matches!(t, RoomType::Porch | RoomType::Deck | RoomType::OpenBelow)
}

/// The elevation of the floor of level `level` (0 when the model has no such level).
pub fn level_floor(model: &ArchModel, level: u32) -> f64 {
    model.level(level).map_or(0.0, |l| l.elevation)
}

/// The elevation of `room`'s floor.
pub fn room_floor(model: &ArchModel, room: &Room) -> f64 {
    level_floor(model, room.level) + room_offset(room)
}

/// Whether some room of `level` has its floor off the level's.
pub fn is_uneven(model: &ArchModel, level: u32) -> bool {
    model.rooms.iter().any(|r| r.level == level && room_offset(r) != 0.0)
}

/// The floor at plan point `p` above the floor of `level`; 0 outside every room.
pub fn offset_at(model: &ArchModel, level: u32, p: Vec2) -> f64 {
    if !is_uneven(model, level) {
        return 0.0;
    }
    room_at_point(model, level, p).map_or(0.0, room_offset)
}

/// The elevation of the floor at plan point `p` on `level`.
pub fn floor_at(model: &ArchModel, level: u32, p: Vec2) -> f64 {
    level_floor(model, level) + offset_at(model, level, p)
}

/// The middle of a body `depth` deep standing with the middle of its back at `position`.
fn body_middle(position: Vec2, rotation: f64, depth: f64) -> Vec2 {
    position + Vec2::from_angle(rotation.to_radians()).perp() * (depth / 2.0)
}

/// The floor under cabinet `c`, above its level's floor.
pub fn cabinet_offset(model: &ArchModel, c: &Cabinet) -> f64 {
    offset_at(model, c.level, body_middle(c.position, c.rotation, c.depth))
}

/// The floor under casework fixture `f`, above its level's floor.
pub fn fixture_offset(model: &ArchModel, f: &Fixture) -> f64 {
    offset_at(model, f.level, body_middle(f.position, f.rotation, f.depth))
}

/// The floor under furnishing `f`, above its level's floor. A furnishing on a cabinet, between two
/// or on a sink goes with that; a ceiling item is measured from the level's floor (0).
pub fn furnishing_offset(model: &ArchModel, f: &Furnishing) -> f64 {
    if f.placement == Placement::Ceiling || !is_uneven(model, f.level) {
        return 0.0;
    }
    let cabinet = |id: ArchId| model.cabinets.iter().find(|c| c.id == id).map(|c| cabinet_offset(model, c));
    let host = match f.host {
        FurnishingHost::Cabinet { cabinet: id } => cabinet(id),
        FurnishingHost::Gap { left, right } => cabinet(left).or_else(|| cabinet(right)),
        FurnishingHost::Sink { furnishing } => match model.furnishings.iter().find(|s| s.id == furnishing).map(|s| (&s.host, s.at)) {
            Some((FurnishingHost::Cabinet { cabinet: id }, _)) => cabinet(*id),
            Some((_, at)) => Some(offset_at(model, f.level, Vec2::new(at[0], at[1]))),
            None => None,
        },
        FurnishingHost::None | FurnishingHost::Wall { .. } => None,
    };
    host.unwrap_or_else(|| offset_at(model, f.level, Vec2::new(f.at[0], f.at[1])))
}

/// The floor light `f`'s height is measured from, above its level's floor: the room's floor for a
/// wall light, a floor lamp and a strip facing down with a height; 0 for the lights that hang from a
/// ceiling or run round one.
pub fn light_offset(model: &ArchModel, f: &LightFixture) -> f64 {
    if f.shape == FixtureShape::Strip {
        return if f.facing == StripFacing::Down && f.height.is_some() { offset_at(model, f.level, f.position) } else { 0.0 };
    }
    match f.mount {
        LightMount::Ceiling => 0.0,
        LightMount::Floor => offset_at(model, f.level, f.position),
        LightMount::Wall => offset_at(model, f.level, f.position + Vec2::from_angle(f.rotation.to_radians()) * PROBE),
    }
}

/// The floor under counter `o`, above its level's floor: the floor of its first cabinet, else the
/// floor under its middle.
pub fn counter_offset(model: &ArchModel, o: &CounterOutline) -> f64 {
    if !is_uneven(model, o.level) {
        return 0.0;
    }
    let cabinet = o.cabinets.first().and_then(|id| model.cabinets.iter().find(|c| c.id == *id));
    match cabinet {
        Some(c) => cabinet_offset(model, c),
        None => interior_point(&o.ring).map_or(0.0, |p| offset_at(model, o.level, p)),
    }
}

/// The higher of the floors either side of the line `path` on `level`, above the level's floor: what
/// a railing or a molding line along it is measured from. A side in no room does not count.
pub fn offset_beside(model: &ArchModel, level: u32, path: &[Vec2]) -> f64 {
    if !is_uneven(model, level) {
        return 0.0;
    }
    let Some((a, b)) = path.windows(2).find_map(|w| match w {
        [a, b] if a.is_finite() && b.is_finite() && a.dist(*b) > SAME => Some((*a, *b)),
        _ => None,
    }) else {
        return 0.0;
    };
    let n = (b - a).normalized().perp() * PROBE;
    let mid = (a + b) * 0.5;
    [mid + n, mid - n].into_iter().filter_map(|p| standing_offset(model, level, p)).reduce(f64::max).unwrap_or(0.0)
}

/// The floor of the room at `p` to stand on, above the level's: `None` outside every room, over an
/// Open Below room and on a deck.
fn standing_offset(model: &ArchModel, level: u32, p: Vec2) -> Option<f64> {
    room_at_point(model, level, p).filter(|r| !matches!(r.room_type, RoomType::OpenBelow | RoomType::Deck)).map(room_offset)
}

/// Whether an opening of this kind stands on the floor.
fn stands(kind: OpeningKind) -> bool {
    matches!(kind, OpeningKind::Door | OpeningKind::GarageDoor | OpeningKind::CasedOpening)
}

/// The level opening `o` of `wall` opens on: the level a spanning wall passes whose floor is at the
/// opening's sill, else the wall's own.
fn opening_level(model: &ArchModel, wall: &Wall, o: &Opening) -> u32 {
    let z = wall.bottom_z(&model.levels) + o.sill;
    let at = |l: &&cadcraft_doc::Level| wall.spans_level(l, &model.levels) && (l.elevation - z).abs() <= AT_LEVEL;
    if wall.top_level.is_none() { wall.base_level } else { model.levels.iter().find(at).map_or(wall.base_level, |l| l.index) }
}

/// The floors on the left and the right of opening `o` of `wall`, above its level's floor; `None` on
/// a side with no floor to stand on.
fn sides(model: &ArchModel, wall: &Wall, o: &Opening, level: u32) -> [Option<f64>; 2] {
    let Some(path) = wall.path().filter(|_| o.offset.is_finite() && wall.thickness.is_finite()) else { return [None, None] };
    let off = wall.thickness / 2.0 + PROBE;
    [off, -off].map(|n| standing_offset(model, level, path.point(o.offset, n)))
}

/// What opening `o` of `wall` stands on, above its level's floor: for a door, a garage door and a
/// cased opening the higher of the floors it joins (the only one when the other side is outdoors),
/// 0 for a window or a niche. A raised door never reaches over the top of its wall.
pub fn opening_offset(model: &ArchModel, wall: &Wall, o: &Opening) -> f64 {
    let off = wanted_offset(model, wall, o);
    if off <= 0.0 {
        return off;
    }
    off.min(headroom(model, wall, o).max(0.0))
}

/// [`opening_offset`] whatever the height of the wall.
fn wanted_offset(model: &ArchModel, wall: &Wall, o: &Opening) -> f64 {
    if !stands(o.kind) {
        return 0.0;
    }
    let level = opening_level(model, wall, o);
    if !is_uneven(model, level) {
        return 0.0;
    }
    sides(model, wall, o, level).into_iter().flatten().reduce(f64::max).unwrap_or(0.0)
}

/// How far `o` could be raised under the top of `wall`.
fn headroom(model: &ArchModel, wall: &Wall, o: &Opening) -> f64 {
    let top = crate::molding_runs::wall_z_span(model, wall).map_or(0.0, |(b, t)| t - b);
    top - (o.sill + o.height + crate::opening::cut_allowance(o) + DOOR_MARGIN)
}

/// Whether the floor door `o` stands on (it need not be in `model`) is so high that it would reach over the
/// top of its wall.
pub fn over_its_wall(model: &ArchModel, o: &Opening) -> bool {
    model.wall(o.host).is_some_and(|w| {
        let off = wanted_offset(model, w, o);
        off > 0.0 && off > headroom(model, w, o) + SAME
    })
}

/// The doors the raised floors of `model` would push over the top of their walls.
pub fn doors_over_walls(model: &ArchModel) -> Vec<ArchId> {
    if !model.rooms.iter().any(|r| room_offset(r) > 0.0) {
        return Vec::new();
    }
    model.openings.iter().filter(|o| over_its_wall(model, o)).map(|o| o.id).collect()
}

/// A stretch of a wall reaching `depth` below its level's floor (or, for the walls under a sunken
/// floor, below their own top), from `u0` to `u1` along the wall's centre line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallStretch {
    pub u0: f64,
    pub u1: f64,
    pub depth: f64,
}

/// The greatest depth of `spans` along `[0, len]`: stretches in order, touching ones of one depth
/// made one, and the uncovered ones marked with a NaN depth.
fn deepest(spans: &[WallStretch], len: f64) -> Vec<WallStretch> {
    let mut cuts: Vec<f64> = spans.iter().flat_map(|s| [s.u0, s.u1]).chain([0.0, len]).map(|u| u.clamp(0.0, len)).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < SAME);
    let mut out: Vec<WallStretch> = Vec::new();
    for w in cuts.windows(2) {
        let [u0, u1] = *w else { continue };
        let mid = (u0 + u1) / 2.0;
        let depth = spans.iter().filter(|s| s.u0 <= mid && mid <= s.u1).map(|s| s.depth).reduce(f64::max).unwrap_or(f64::NAN);
        match out.last_mut() {
            Some(l) if (l.depth - depth).abs() < SAME || (l.depth.is_nan() && depth.is_nan()) => l.u1 = u1,
            _ => out.push(WallStretch { u0, u1, depth }),
        }
    }
    out
}

/// The stretches of `spans` along `[0, len]` with a depth, after every uncovered stretch no longer
/// than [`GAP`] has taken the greater depth of its neighbours.
fn filled(spans: &[WallStretch], len: f64) -> Vec<WallStretch> {
    let cells = deepest(spans, len);
    let depth = |i: Option<usize>| i.and_then(|i| cells.get(i)).map_or(f64::NAN, |c| c.depth);
    let full: Vec<WallStretch> = cells
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let gap = c.depth.is_nan() && c.u1 - c.u0 <= GAP;
            WallStretch { depth: if gap { depth(i.checked_sub(1)).max(depth(Some(i + 1))) } else { c.depth }, ..*c }
        })
        .collect();
    let some: Vec<WallStretch> = full.into_iter().filter(|c| c.depth > MIN_DROP).collect();
    deepest(&some, len).into_iter().filter(|c| c.depth > MIN_DROP).collect()
}

/// The edges of a room's rings of three finite points or more.
fn ring_edges(room: &Room) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    std::iter::once(&room.polygon)
        .chain(&room.holes)
        .filter(|r| r.len() >= 3 && r.iter().all(|p| p.is_finite()))
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| (*a, *b)))
}

/// The stretch of the wall along `path` that edge `a`-`b` lies on or in, or no further from than a door in it
/// looks for its floor.
fn edge_on_wall(path: &WallPath, half: f64, a: Vec2, b: Vec2) -> Option<(f64, f64)> {
    let len = path.length();
    let (start, d) = path.at(0.0);
    let place = |p: Vec2| if path.is_curved() { path.project(p) } else { ((p - start).dot(d), d.cross(p - start)) };
    let ((ua, na), (ub, nb), (_, nm)) = (place(a), place(b), place((a + b) * 0.5));
    // On the wall or right beside it, and along it rather than across it.
    if [na, nb, nm].iter().any(|n| n.abs() > half + PROBE) || (ub - ua).abs() <= (nb - na).abs() {
        return None;
    }
    let (lo, hi) = (ua.min(ub).max(0.0), ua.max(ub).min(len));
    (hi - lo > ON).then_some((lo, hi))
}

/// The stretches of `wall` that reach below their level's floor, in order. Each reaches the lowest
/// floor beside it, and where a room lies under that floor its underside too, so the sides of the
/// sunken floor are closed from below. A door's whole width takes one depth, and a door on a sunken floor
/// takes its wall down with it. Empty for a divider and a wall beside no sunken room; a retaining wall goes
/// down only at its doors.
pub fn wall_drops(model: &ArchModel, wall: &Wall) -> Vec<WallStretch> {
    if wall.divider || !wall.thickness.is_finite() || !is_uneven(model, wall.base_level) {
        return Vec::new();
    }
    let Some(path) = wall.path() else { return Vec::new() };
    let len = path.length();
    let structure = model.level(wall.base_level).map_or(0.0, |l| l.structure);
    let structure = if structure.is_finite() { structure.max(0.0) } else { 0.0 };
    let mut spans = Vec::new();
    for room in model.rooms.iter().filter(|r| !wall.retaining && r.level == wall.base_level && r.room_type.has_floor()) {
        let sunk = -room_offset(room).min(0.0);
        for (a, b) in ring_edges(room) {
            let Some((u0, u1)) = edge_on_wall(&path, wall.thickness / 2.0, a, b) else { continue };
            let below = sunk > 0.0 && over_a_room(model, room, a, b);
            spans.push(WallStretch { u0, u1, depth: if below { sunk + structure } else { sunk } });
        }
    }
    let mut drops = filled(&spans, len);
    for o in model.openings.iter().filter(|o| o.host == wall.id && stands(o.kind)) {
        let half = (o.width + crate::opening::cut_allowance(o)) / 2.0 + DOOR_MARGIN;
        let (u0, u1) = (o.offset - half, o.offset + half);
        let own = (-opening_offset(model, wall, o)).max(0.0);
        let beside = drops.iter().filter(|d| d.u0 < u1 && u0 < d.u1).map(|d| d.depth);
        let depth = beside.chain([own]).filter(|d| *d > MIN_DROP).reduce(f64::max);
        if let Some(depth) = depth.filter(|_| u0.is_finite() && u1.is_finite()) {
            drops.push(WallStretch { u0, u1, depth });
        }
    }
    deepest(&drops, len).into_iter().filter(|c| c.depth > MIN_DROP).collect()
}

/// Whether a room or a wall of a lower level lies under `room` along its edge `a`-`b`: the walls there stop
/// at the floor's underside ([`sunken_cuts`]).
fn over_a_room(model: &ArchModel, room: &Room, a: Vec2, b: Vec2) -> bool {
    let n = (b - a).normalized().perp() * PROBE;
    let floor = level_floor(model, room.level);
    let lower: Vec<u32> = model.levels.iter().filter(|l| l.elevation < floor - SAME).map(|l| l.index).collect();
    if lower.is_empty() {
        return false;
    }
    let walls: Vec<(WallPath, f64)> = model
        .walls
        .iter()
        .filter(|w| !w.divider && !w.retaining && w.thickness.is_finite() && lower.contains(&w.base_level))
        .filter_map(|w| Some((w.path()?, w.thickness / 2.0 + PROBE)))
        .collect();
    [0.1, 0.5, 0.9].into_iter().map(|t| a + (b - a) * t).any(|at| {
        let on_wall = walls.iter().any(|(path, reach)| path.point(path.project(at).0, 0.0).dist(at) <= *reach);
        let inside = [at + n, at - n].into_iter().find(|p| holds(room, *p));
        let over = |p: Vec2| lower.iter().any(|l| room_at_point(model, *l, p).is_some_and(|r| r.room_type.has_ceiling()));
        on_wall || inside.is_some_and(over)
    })
}

fn holds(room: &Room, p: Vec2) -> bool {
    room.polygon.len() >= 3 && point_in_polygon(&room.polygon, p) && !room.holes.iter().any(|h| h.len() >= 3 && point_in_polygon(h, p))
}

/// The underside of `room`'s floor structure (absolute z): under a sunken floor it goes down with
/// it, under a raised one it stays, so a raised floor is solid down to the level's structure.
pub fn underside(model: &ArchModel, room: &Room) -> f64 {
    let l = model.level(room.level);
    l.map_or(0.0, |l| l.elevation - l.structure) + room_offset(room).min(0.0)
}

/// Where the sunken floors above cut the top of `wall`: over each stretch under such a floor the wall
/// stops at the floor's underside.
pub fn sunken_cuts(model: &ArchModel, wall: &Wall) -> Vec<FlightCut> {
    if wall.divider || wall.retaining || !model.rooms.iter().any(|r| room_offset(r) < 0.0) {
        return Vec::new();
    }
    let (Some(path), Some((base, top))) = (wall.path(), crate::molding_runs::wall_z_span(model, wall)) else { return Vec::new() };
    let mut spans = Vec::new();
    for room in &model.rooms {
        let Some(l) = model.level(room.level) else { continue };
        if l.elevation <= base + SAME || wall.spans_level(l, &model.levels) || !room.room_type.has_floor() {
            continue;
        }
        let depth = if room_offset(room) < 0.0 { (top - underside(model, room)).max(0.0) } else { 0.0 };
        if depth.is_finite() {
            spans.extend(under_room(&path, wall.thickness / 2.0 + PROBE, room).into_iter().map(|(u0, u1)| WallStretch { u0, u1, depth }));
        }
    }
    let bottom = base + crate::flight_cut::MIN_CUT_HEIGHT;
    filled(&spans, path.length())
        .into_iter()
        .map(|s| {
            let z = (top - s.depth).max(bottom);
            FlightCut { stair: ArchId(u32::MAX), top: vec![Vec2::new(s.u0, z), Vec2::new(s.u1, z)], ..Default::default() }
        })
        .collect()
}

/// The stretches of the wall along `path` that lie under `room`: where its centre line or a line
/// `reach` to either side of it is in the room.
fn under_room(path: &WallPath, reach: f64, room: &Room) -> Vec<(f64, f64)> {
    let len = path.length();
    let (start, d) = path.at(0.0);
    let mut out = Vec::new();
    for n in [0.0, reach, -reach] {
        let mut cuts = vec![0.0, len];
        if path.is_curved() {
            cuts.extend((0..path.points().len()).map(|i| i as f64 * path.step()));
        } else {
            let o = start + d.perp() * n;
            for (a, b) in ring_edges(room) {
                let (ha, hb) = (d.cross(a - o), d.cross(b - o));
                if (ha > 0.0) != (hb > 0.0) {
                    cuts.push((a + (b - a) * (ha / (ha - hb)) - o).dot(d));
                }
            }
        }
        cuts.retain(|u| u.is_finite() && (0.0..=len).contains(u));
        cuts.sort_by(f64::total_cmp);
        out.extend(cuts.windows(2).filter_map(|w| match *w {
            [u0, u1] if u1 - u0 > SAME && holds(room, path.point((u0 + u1) / 2.0, n)) => Some((u0, u1)),
            _ => None,
        }));
    }
    out
}

/// A stretch where two rooms of one level meet with no wall between and their floors differ.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloorStep {
    pub a: Vec2,
    pub b: Vec2,
    /// The unit normal into the higher room.
    pub up: Vec2,
    /// The room with the higher floor, and that floor above the level's.
    pub high: ArchId,
    pub high_offset: f64,
    /// The room with the lower floor, and that floor above the level's.
    pub low: ArchId,
    pub low_offset: f64,
}

/// The steps between the rooms of `level` that meet with no wall between them.
pub fn floor_steps(model: &ArchModel, level: u32) -> Vec<FloorStep> {
    let mut out = Vec::new();
    if !is_uneven(model, level) {
        return out;
    }
    let raised_deck = |r: &Room| r.room_type == RoomType::Deck && r.deck_height.is_some_and(|h| h.is_finite() && h > 0.0);
    let rooms: Vec<&Room> = model.rooms.iter().filter(|r| r.level == level && r.room_type.has_floor() && !raised_deck(r)).collect();
    for high in &rooms {
        for low in rooms.iter().filter(|r| room_offset(r) < room_offset(high) - SAME) {
            for (a, b) in ring_edges(high) {
                let n = (b - a).normalized().perp();
                let mid = (a + b) * 0.5;
                let Some(up) = [n, n * -1.0].into_iter().find(|n| holds(high, mid + *n * PROBE)) else { continue };
                for (c, d) in ring_edges(low) {
                    let Some(shared) = overlap(a, b, c, d) else { continue };
                    out.extend(clear_of_walls(model, level, shared).into_iter().map(|(a, b)| FloorStep {
                        a,
                        b,
                        up,
                        high: high.id,
                        high_offset: room_offset(high),
                        low: low.id,
                        low_offset: room_offset(low),
                    }));
                }
            }
        }
    }
    out
}

/// The stretch segments `a`-`b` and `c`-`d` share when they lie on one line.
fn overlap(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(Vec2, Vec2)> {
    let len = a.dist(b);
    let u = (b - a).normalized();
    if len < ON || u.cross(c - a).abs() > ON || u.cross(d - a).abs() > ON {
        return None;
    }
    let (tc, td) = ((c - a).dot(u), (d - a).dot(u));
    let (lo, hi) = (tc.min(td).max(0.0), tc.max(td).min(len));
    (hi - lo > ON).then(|| (a + u * lo, a + u * hi))
}

/// The parts of segment `s` that lie in no wall of `level`.
fn clear_of_walls(model: &ArchModel, level: u32, s: (Vec2, Vec2)) -> Vec<(Vec2, Vec2)> {
    let (a, b) = s;
    let len = a.dist(b);
    let u = (b - a).normalized();
    let mut spans = Vec::new();
    for w in model.walls.iter().filter(|w| !w.divider && w.thickness > 0.0 && crate::room::wall_on_level(model, w, level)) {
        let Some(path) = w.path() else { continue };
        if let Some((u0, u1)) = edge_on_wall(&path, w.thickness / 2.0, a, b) {
            let t = |v: f64| (path.at(v).0 - a).dot(u);
            let (t0, t1) = (t(u0), t(u1));
            spans.push(WallStretch { u0: t0.min(t1), u1: t0.max(t1), depth: 1.0 });
        }
    }
    deepest(&spans, len).into_iter().filter(|c| c.depth.is_nan() && c.u1 - c.u0 > ON).map(|c| (a + u * c.u0, a + u * c.u1)).collect()
}

/// The line on which the floor steps in each doorway of `level` whose two floors differ, with the
/// room below the step: across the opening on the lower side's wall face, where the higher floor ends.
pub fn doorway_steps(model: &ArchModel, level: u32) -> Vec<(Vec2, Vec2, ArchId)> {
    if !is_uneven(model, level) {
        return Vec::new();
    }
    let step = |o: &Opening| {
        let wall = model.wall(o.host).filter(|w| stands(o.kind) && opening_level(model, w, o) == level)?;
        let [Some(left), Some(right)] = sides(model, wall, o, level) else { return None };
        if (left - right).abs() < SAME {
            return None;
        }
        let n = wall.thickness / 2.0 * if left < right { 1.0 } else { -1.0 };
        let path = wall.path()?;
        let (a, b) = (path.point(o.offset - o.width / 2.0, n), path.point(o.offset + o.width / 2.0, n));
        let low = room_at_point(model, level, path.point(o.offset, n + PROBE * n.signum()))?;
        Some((a, b, low.id))
    };
    model.openings.iter().filter_map(step).collect()
}

/// Why `room` (as it would be stored) cannot have its floor height, or `Ok`.
pub fn check(model: &ArchModel, room: &Room) -> Result<(), String> {
    let Some(h) = room.floor_height.filter(|h| *h != 0.0) else { return Ok(()) };
    if !h.is_finite() || h.abs() > MAX_FLOOR_OFFSET {
        return Err(format!("the floor height must be from -{MAX_FLOOR_OFFSET} to {MAX_FLOOR_OFFSET} m above the level's floor"));
    }
    if !takes_floor_height(room.room_type) {
        return Err("a porch, a deck and an Open Below room have no floor height of their own".to_string());
    }
    let floor = room_floor(model, room);
    if let Some(z) = crate::ceiling::flat_ceiling_z(model, room) {
        let ceiling = z - crate::ceiling::stack::thickness(&room.ceiling_stack);
        if floor >= ceiling - SAME {
            let above = ceiling - level_floor(model, room.level);
            return Err(format!("the floor height {h:.2} m must be below the room's ceiling at {above:.2} m"));
        }
    }
    let bottom = underside(model, room);
    let reaches = |r: &&Room| {
        r.level != room.level && r.room_type.has_ceiling() && level_floor(model, r.level) < level_floor(model, room.level) - SAME && {
            bottom < room_floor(model, r) + MIN_CLEAR && share_plan(room, r)
        }
    };
    if h < 0.0
        && let Some(r) = model.rooms.iter().find(reaches)
    {
        let left = (bottom - room_floor(model, r)).max(0.0);
        return Err(format!("at {h:.2} m the floor would leave only {left:.2} m of height in room r{} below it", r.id.0));
    }
    Ok(())
}

/// Whether two rooms cover a common part of the plan (more than a shared edge).
fn share_plan(a: &Room, b: &Room) -> bool {
    let inside = |a: &Room, b: &Room| interior_point(&a.polygon).is_some_and(|p| holds(b, p));
    // Edges that cross, each with its ends clearly on either side of the other.
    let apart = |p: Vec2, q: Vec2, c: Vec2, d: Vec2| {
        let u = (q - p).normalized();
        let (x, y) = (u.cross(c - p), u.cross(d - p));
        x.abs() > ON && y.abs() > ON && (x > 0.0) != (y > 0.0)
    };
    inside(a, b) || inside(b, a) || ring_edges(a).any(|(p, q)| ring_edges(b).any(|(c, d)| apart(p, q, c, d) && apart(c, d, p, q)))
}

/// The least height a sunken floor leaves in the room under it (m).
const MIN_CLEAR: f64 = 1.0;

/// Small houses for the tests of this crate.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    pub(crate) fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
        vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
    }

    /// Four outer walls 0.2 thick on the lines x = 0, x = 10, y = 0 and y = 4.
    fn shell() -> ArchModel {
        let mut m = ArchModel::default();
        for (a, b) in [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 4.0)), ((10.0, 4.0), (0.0, 4.0)), ((0.0, 4.0), (0.0, 0.0))] {
            m.push_wall(Wall { exterior: true, height: 2.4, ..Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2) });
        }
        m
    }

    /// The shell with a partition 0.1 thick on x = 5 (wall 4) with a 0.9 m door (opening 0) in its
    /// middle. Room 0 is on the west side with its floor at `west`, room 1 on the east.
    pub(crate) fn two_rooms(west: Option<f64>) -> ArchModel {
        let mut m = shell();
        let host = m.push_wall(Wall { height: 2.4, ..Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 4.0), 0.1) });
        m.push_opening(Opening::new(host, 2.0, 0.9, 2.0, OpeningKind::Door));
        m.push_room(Room { room_type: RoomType::Living, polygon: rect(0.1, 0.1, 4.95, 3.9), floor_height: west, ..Default::default() });
        m.push_room(Room { room_type: RoomType::Kitchen, polygon: rect(5.05, 0.1, 9.9, 3.9), ..Default::default() });
        m
    }

    /// The shell with a room divider on x = 5: room 0 is on the west side with its floor at `west`.
    pub(crate) fn divided(west: Option<f64>) -> ArchModel {
        let mut m = shell();
        m.push_wall(Wall { divider: true, ..Wall::new(Vec2::new(5.0, 0.1), Vec2::new(5.0, 3.9), 0.0) });
        m.push_room(Room { room_type: RoomType::Living, polygon: rect(0.1, 0.1, 5.0, 3.9), floor_height: west, ..Default::default() });
        m.push_room(Room { room_type: RoomType::Kitchen, polygon: rect(5.0, 0.1, 9.9, 3.9), ..Default::default() });
        m
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::fixtures::{divided, rect, two_rooms};
    use super::*;
    use cadcraft_doc::Level;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn wall(m: &ArchModel, n: u32) -> &Wall {
        m.wall(ArchId(n)).unwrap()
    }

    #[test]
    fn a_room_floor_is_its_height_above_the_level() {
        let mut m = two_rooms(Some(-0.4));
        m.levels[0].elevation = 1.0;
        assert!(near(room_floor(&m, &m.rooms[0]), 0.6) && near(room_floor(&m, &m.rooms[1]), 1.0));
        assert!(near(floor_at(&m, 0, Vec2::new(2.0, 2.0)), 0.6));
        assert!(near(floor_at(&m, 0, Vec2::new(7.0, 2.0)), 1.0));
        assert!(near(floor_at(&m, 0, Vec2::new(20.0, 2.0)), 1.0), "outside every room");
        for t in [RoomType::Porch, RoomType::Deck, RoomType::OpenBelow] {
            m.rooms[0].room_type = t;
            assert_eq!(room_offset(&m.rooms[0]), 0.0, "{t:?}");
        }
        m.rooms[0].room_type = RoomType::Garage;
        for (h, want) in [(f64::NAN, 0.0), (f64::INFINITY, 0.0), (99.0, MAX_FLOOR_OFFSET), (0.0, 0.0)] {
            m.rooms[0].floor_height = Some(h);
            assert_eq!(room_offset(&m.rooms[0]), want, "{h}");
        }
    }

    #[test]
    fn walls_round_a_sunken_room_reach_its_floor() {
        let m = two_rooms(Some(-0.4));
        let drops = |n| wall_drops(&m, wall(&m, n));
        // The south wall runs past both rooms: only the part beside the sunken one goes down, corner
        // and partition end included.
        let south = drops(0);
        assert_eq!(south.len(), 1, "{south:?}");
        assert!(near(south[0].u0, 0.0) && near(south[0].u1, 5.05) && near(south[0].depth, 0.4), "{south:?}");
        assert!(drops(1).is_empty(), "the east wall is beside the level room only");
        for n in [3, 4] {
            let d = drops(n);
            assert!(d.len() == 1 && near(d[0].u0, 0.0) && near(d[0].u1, 4.0) && near(d[0].depth, 0.4), "wall {n}: {d:?}");
        }
        // A raised floor and a level one move no wall.
        for h in [Some(0.3), Some(0.0), None] {
            let m = two_rooms(h);
            assert!(m.walls.iter().all(|w| wall_drops(&m, w).is_empty()), "{h:?}");
        }
    }

    #[test]
    fn a_door_stands_on_the_higher_floor() {
        let door = |m: &ArchModel| opening_offset(m, wall(m, 4), &m.openings[0]);
        assert_eq!(door(&two_rooms(None)), 0.0);
        assert_eq!(door(&two_rooms(Some(-0.4))), 0.0);
        assert!(near(door(&two_rooms(Some(0.2))), 0.2));
        let mut m = two_rooms(Some(-0.4));
        m.rooms[1].floor_height = Some(-0.3);
        assert!(near(door(&m), -0.3), "both rooms are sunken");
        // A door to the outside stands on the floor of its room; a window never moves.
        let mut m = two_rooms(Some(-0.4));
        let out = Opening::new(ArchId(0), 2.0, 0.9, 2.0, OpeningKind::GarageDoor);
        assert!(near(opening_offset(&m, wall(&m, 0), &out), -0.4));
        let window = Opening::new(ArchId(0), 2.0, 0.9, 1.0, OpeningKind::Window);
        assert_eq!(opening_offset(&m, wall(&m, 0), &window), 0.0);
        // Too high for the wall: the door goes up only as far as it fits, and is reported.
        m.rooms[0].floor_height = Some(1.0);
        assert_eq!(door_without_headroom(&m), Some(ArchId(0)));
        assert!(door(&m) < 0.4 && door(&m) >= 0.0);
        assert_eq!(door_without_headroom(&two_rooms(Some(0.2))), None);
    }

    #[test]
    fn rooms_meet_in_a_step_at_a_divider_and_not_at_a_wall() {
        let m = divided(Some(-0.4));
        let s = floor_steps(&m, 0);
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!((s[0].high, s[0].low), (ArchId(1), ArchId(0)));
        assert!(near(s[0].up.x, 1.0) && near(s[0].a.dist(s[0].b), 3.8), "{s:?}");
        assert!(floor_steps(&two_rooms(Some(-0.4)), 0).is_empty());
        // Rooms drawn to the middle of the partition meet inside it: still no step there.
        let mut m = two_rooms(Some(-0.4));
        m.rooms[0].polygon = rect(0.0, 0.0, 5.0, 4.0);
        m.rooms[1].polygon = rect(5.0, 0.0, 10.0, 4.0);
        assert!(floor_steps(&m, 0).is_empty());
        assert!(near(wall_drops(&m, wall(&m, 0))[0].u1, 5.0));
    }

    /// `two_rooms` on an upper level over one big lower room and its walls.
    fn over_a_lower_room(west: Option<f64>) -> ArchModel {
        let mut m = two_rooms(west);
        for w in &mut m.walls {
            w.base_level = 1;
        }
        for r in &mut m.rooms {
            r.level = 1;
        }
        m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
        let lower: Vec<Wall> = m.walls.iter().take(4).map(|w| Wall { base_level: 0, ..w.clone() }).collect();
        for w in lower {
            m.push_wall(w);
        }
        m.push_room(Room { room_type: RoomType::Family, polygon: rect(0.1, 0.1, 9.9, 3.9), ..Default::default() });
        m
    }

    #[test]
    fn a_sunken_floor_over_a_room_lowers_its_ceiling_and_cuts_its_walls() {
        let m = over_a_lower_room(Some(-0.4));
        let below = &m.rooms[2];
        let ceiling = |x| crate::ceiling::finished_ceiling_in(&m, below, Vec2::new(x, 2.0)).unwrap();
        assert!(near(ceiling(2.0), 2.0) && near(ceiling(7.0), 2.4), "{} {}", ceiling(2.0), ceiling(7.0));
        // The upper walls go down to the underside of the sunken floor, and the lower ones stop there.
        assert!(near(wall_drops(&m, wall(&m, 0))[0].depth, 0.7));
        let cuts = sunken_cuts(&m, wall(&m, 5));
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        let top = &cuts[0].top;
        assert!(near(top[0].x, 0.0) && near(top[1].x, 5.05) && near(top[0].y, 2.0) && near(top[1].y, 2.0), "{top:?}");
        assert!(sunken_cuts(&m, wall(&m, 0)).is_empty(), "nothing over the upper walls");
        let level = over_a_lower_room(None);
        assert!(level.walls.iter().all(|w| sunken_cuts(&level, w).is_empty()));
    }

    #[test]
    fn things_on_the_floor_follow_it_and_things_on_the_ceiling_do_not() {
        let m = two_rooms(Some(-0.4));
        let at = [2.0, 2.0];
        let chair = Furnishing { at, size: [0.5, 0.5, 0.9], ..Default::default() };
        assert!(near(furnishing_offset(&m, &chair), -0.4));
        let fan = Furnishing { placement: Placement::Ceiling, ..chair };
        assert_eq!(furnishing_offset(&m, &fan), 0.0);
        let light = |mount, shape| LightFixture { mount, shape, ..LightFixture::new(ArchId(0), "x", Vec2::new(2.0, 2.0)) };
        assert!(near(light_offset(&m, &light(LightMount::Floor, FixtureShape::Pendant)), -0.4));
        assert_eq!(light_offset(&m, &light(LightMount::Ceiling, FixtureShape::Pendant)), 0.0);
        // A wall light sits on the wall face, the edge of the room.
        let sconce = LightFixture { position: Vec2::new(0.1, 2.0), rotation: 0.0, ..light(LightMount::Wall, FixtureShape::Sconce) };
        assert!(near(light_offset(&m, &sconce), -0.4));
        assert!(near(offset_beside(&m, 0, &[Vec2::new(4.95, 1.0), Vec2::new(4.95, 3.0)]), -0.4), "a line on the wall face");
        let m = divided(Some(-0.4));
        assert_eq!(offset_beside(&m, 0, &[Vec2::new(5.0, 1.0), Vec2::new(5.0, 3.0)]), 0.0, "a railing at the edge stands on the higher floor");
    }

    #[test]
    fn rooms_that_only_partly_lie_over_each_other_are_checked_too() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 1, elevation: 2.7, ..Level::default() });
        let sunk = Room { level: 1, polygon: rect(0.0, 0.0, 10.0, 4.0), floor_height: Some(-2.0), ..Room::default() };
        for (x0, ok) in [(8.0, false), (10.0, true), (12.0, true)] {
            m.rooms.clear();
            m.push_room(Room { polygon: rect(x0, 1.0, 20.0, 3.0), ..Room::default() });
            assert_eq!(check(&m, &sunk).is_ok(), ok, "a lower room from {x0}");
        }
    }

    #[test]
    fn a_floor_height_is_checked() {
        let m = over_a_lower_room(None);
        let with = |h: f64, t: RoomType, level: u32| Room { floor_height: Some(h), room_type: t, level, ..m.rooms[0].clone() };
        for h in [0.0, -0.4, 0.3, 2.3] {
            assert_eq!(check(&m, &with(h, RoomType::Living, 1)), Ok(()), "{h}");
        }
        let says = |h, t, level, words: &str| {
            let e = check(&m, &with(h, t, level)).unwrap_err();
            assert!(e.contains(words), "{e}");
        };
        says(2.4, RoomType::Living, 1, "below the room's ceiling at 2.40 m");
        says(3.5, RoomType::Living, 1, "from -3 to 3 m");
        says(f64::NAN, RoomType::Living, 1, "from -3 to 3 m");
        says(-0.1, RoomType::Deck, 1, "no floor height of their own");
        says(-1.5, RoomType::Living, 1, "only 0.90 m of height in room r2");
        assert_eq!(check(&m, &with(-1.5, RoomType::Living, 0)), Ok(()), "nothing is under the lowest level");
        let mut thick = with(2.2, RoomType::Living, 1);
        thick.ceiling_stack = vec![cadcraft_doc::arch::CeilingLayer::new("tile", None, 0.3)];
        assert!(check(&m, &thick).is_err(), "the finished ceiling counts");
    }

    #[test]
    fn the_ground_is_cut_under_a_sunken_floor() {
        let mut m = two_rooms(Some(-0.4));
        m.terrain = Some(cadcraft_doc::arch::Terrain::default());
        let cut = |m: &ArchModel| {
            let on_room = |r: &crate::terrain::pad::PadRegion| r.ring.iter().any(|p| p.near(Vec2::new(4.95, 0.1), 1e-9));
            crate::terrain::pad::pad_regions(m).into_iter().find(on_room).map(|r| r.elevation)
        };
        assert!(near(cut(&m).unwrap(), -0.7));
        m.rooms[0].floor_height = Some(0.4);
        assert_eq!(cut(&m), None);
    }
}
