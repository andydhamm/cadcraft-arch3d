//! The opening a stair needs in the floor above it: the well, the hole it cuts in the room up
//! there, the Open Below room that fills it and the guard railing round it.

use crate::poly::{ensure_ccw, ring_area};
use crate::stair::{GUARD_HEIGHT, MIN_HEADROOM, StairPlan, well_guard_path, well_polygon};
use crate::stair_layout::stair_parts;
use cadcraft_doc::arch::{Railing, RailingHost, RoomType};
use cadcraft_doc::{ArchId, ArchModel, Room, Stair};
use cadcraft_geom::Vec2;

/// The well a stair needs and the guard path round it, open at the arrival.
#[derive(Clone, Debug, PartialEq)]
pub struct Well {
    /// The outline, counter-clockwise.
    pub ring: Vec<Vec2>,
    /// The guard's path: every side but the arrival.
    pub guard: Vec<Vec2>,
}

/// The well of `s`: from the first tread, climbing, with less than [`MIN_HEADROOM`] to the upper
/// floor's underside, up to the arrival. `None` when no tread is, or when the stair does not climb
/// to a higher level.
pub fn stair_well(model: &ArchModel, s: &Stair) -> Option<Well> {
    let (from, to) = (model.level(s.from_level)?, model.level(s.to_level)?);
    if to.elevation <= from.elevation {
        return None;
    }
    let slab_underside = to.elevation - to.structure;
    let parts = stair_parts(model, s)?;
    if !parts.turns() {
        let p = StairPlan::of(s);
        let ring = well_polygon(s, &p, from.elevation, slab_underside, MIN_HEADROOM)?;
        let guard = well_guard_path(s, &p, from.elevation, slab_underside, MIN_HEADROOM)?;
        return Some(Well { ring, guard });
    }
    let (flight, u) = parts.first_above(slab_underside - MIN_HEADROOM)?;
    let guard = parts.edge_from(flight, u);
    let ring = ensure_ccw(&guard);
    (ring.len() >= 4 && ring_area(&ring) > 1e-9 && ring.iter().all(|p| p.is_finite())).then_some(Well { ring, guard })
}

/// Make the opening above the stair `id` fit the stair as it is now: its stored well, the hole in
/// the upper room, the Open Below room and the guard. What stands there already is changed in place
/// and keeps its id, name and height; what was deleted from an existing well stays deleted. Areas
/// are the caller's to refresh. Returns whether the stair has a well.
pub fn fit_well(model: &mut ArchModel, id: ArchId) -> bool {
    let Some(pos) = model.stair_index(id) else { return false };
    let Some(stair) = model.stairs.get(pos).cloned() else { return false };
    let new = stair_well(model, &stair);
    let had = !stair.well.is_empty();
    drop_holes(model, &stair);
    let ring = new.as_ref().map(|w| w.ring.clone()).unwrap_or_default();
    if let Some(s) = model.stairs.get_mut(pos) {
        s.well = ring.clone();
    }
    let room = stair.well_room.filter(|r| model.room(*r).is_some_and(|r| r.room_type == RoomType::OpenBelow));
    let guard = model.railings.iter().find(|r| is_guard(r, &stair)).map(|r| r.id);
    let Some(well) = new else {
        if let Some(room) = room {
            model.remove_room(room);
        }
        model.railings.retain(|r| Some(r.id) != guard);
        return false;
    };
    cut_hole(model, stair.to_level, &ring);
    let mut fitted = room.and_then(|r| model.room(r).cloned()).unwrap_or_else(|| Room {
        name: "Open Below".into(),
        room_type: RoomType::OpenBelow,
        level: stair.to_level,
        ..Room::default()
    });
    fitted.polygon = ring.clone();
    fitted.interior_area = ring_area(&ring);
    fitted.standard_area = crate::area::standard_area(model, &fitted);
    if let Some(old) = room.and_then(|r| model.rooms.iter_mut().find(|x| x.id == r)) {
        *old = fitted;
    } else if !had {
        let made = model.push_room(fitted);
        if let Some(s) = model.stairs.get_mut(pos) {
            s.well_room = Some(made);
        }
    }
    if let Some(old) = guard.and_then(|g| model.railings.iter_mut().find(|r| r.id == g)) {
        old.path = well.guard;
    } else if !had {
        model.push_railing(Railing {
            path: well.guard,
            level: stair.to_level,
            height: GUARD_HEIGHT,
            follows: Some(id),
            layer: "A-RAIL".into(),
            ..Railing::default()
        });
    }
    true
}

/// Whether `r` is the guard of the well `s` has: it follows the stair and stands on the well's corners.
fn is_guard(r: &Railing, s: &Stair) -> bool {
    r.follows == Some(s.id) && r.host == RailingHost::Well && r.path.iter().all(|p| s.well.iter().any(|q| q.dist(*p) < 1e-6))
}

/// Take the stored well of `s` out of the rooms it is a hole of.
fn drop_holes(model: &mut ArchModel, s: &Stair) {
    let on_well = |p: &Vec2| s.well.iter().any(|q| q.dist(*p) < 1e-6);
    for r in model.rooms.iter_mut().filter(|r| r.level == s.to_level) {
        r.holes.retain(|h| h.len() != s.well.len() || !h.iter().all(on_well));
    }
}

/// Cut `ring` out of the room on `level` that holds it; no room is made to hold it. An Open Below
/// room, the well's own among them, is an opening itself.
fn cut_hole(model: &mut ArchModel, level: u32, ring: &[Vec2]) {
    let Some(at) = inner_point(ring) else { return };
    let holds = |r: &&mut Room| {
        r.level == level
            && r.room_type != RoomType::OpenBelow
            && cadcraft_geom::point_in_polygon(&r.polygon, at)
            && !r.holes.iter().any(|h| cadcraft_geom::point_in_polygon(h, at))
    };
    if let Some(room) = model.rooms.iter_mut().find(holds) {
        room.holes.push(ring.to_vec());
    }
}

/// A point inside `ring`: its centroid, or for an L or U outline that misses, a point just inside
/// the middle of an edge.
fn inner_point(ring: &[Vec2]) -> Option<Vec2> {
    let inside = |p: &Vec2| cadcraft_geom::point_in_polygon(ring, *p);
    let edges = ring.iter().zip(ring.iter().cycle().skip(1));
    cadcraft_geom::polygon_centroid(ring)
        .filter(inside)
        .or_else(|| edges.map(|(a, b)| (*a + *b) / 2.0 + (*b - *a).perp().normalized() * 0.01).find(inside))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::Level;
    use cadcraft_doc::arch::{StairShape, StairTurn};

    /// Two floors 2.7 m apart with a big room upstairs, and `stair` between them, fitted.
    fn house(stair: Stair) -> (ArchModel, ArchId) {
        let mut m = ArchModel::default();
        m.levels = vec![Level::default(), Level { index: 1, elevation: 2.7, ..Level::default() }];
        let corners = [(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)];
        m.push_room(Room { level: 1, polygon: corners.iter().map(|(x, y)| Vec2::new(*x, *y)).collect(), ..Room::default() });
        let id = m.push_stair(stair);
        fit_well(&mut m, id);
        (m, id)
    }

    fn stair(shape: StairShape) -> Stair {
        Stair { landing_depth: 1.0, ..Stair::default() }.with_shape(shape)
    }

    fn has(ring: &[Vec2], x: f64, y: f64) -> bool {
        let at = Vec2::new(x, y);
        cadcraft_geom::point_in_polygon(ring, at)
    }

    #[test]
    fn the_well_of_a_turned_stair_is_open_over_every_tread_that_needs_it() {
        let (m, id) = house(stair(StairShape::L));
        let well = &m.stair(id).unwrap().well;
        // The third tread on, the landing (x 1.778 to 2.778) and the second flight up to its end.
        assert!(has(well, 0.6, 0.0) && has(well, 2.3, 0.0) && has(well, 2.3, 2.2), "{well:?}");
        assert!(!has(well, 0.4, 0.0) && !has(well, 1.0, 1.0) && !has(well, 2.3, 2.4), "{well:?}");
        let (m, id) = house(Stair { turn: StairTurn::Right, ..stair(StairShape::U) });
        let well = &m.stair(id).unwrap().well;
        assert!(has(well, 0.6, 0.0) && has(well, 0.6, -0.55) && has(well, 0.1, -1.1), "both flights and the gap: {well:?}");
        assert!(!has(well, 0.1, 0.0) && !has(well, 0.6, 1.1), "{well:?}");
    }

    #[test]
    fn the_guard_leaves_the_arrival_open() {
        for shape in [StairShape::L, StairShape::U] {
            for split in [None, Some(4), Some(12)] {
                let (m, id) = house(Stair { split, ..stair(shape) });
                let parts = stair_parts(&m, m.stair(id).unwrap()).unwrap();
                let top = parts.last().unwrap();
                let arrival = top.at(top.line.run, 0.0);
                let guard = &m.railings.iter().find(|r| r.host == RailingHost::Well).unwrap().path;
                let clear = guard.windows(2).map(|w| crate::poly::point_segment_dist(arrival, w[0], w[1])).fold(f64::INFINITY, f64::min);
                assert!(clear >= 0.5 - 1e-9, "{shape:?} {split:?}: the guard crosses the arrival at {clear}");
            }
        }
    }

    #[test]
    fn a_landing_with_headroom_below_the_floor_starts_the_well_past_it() {
        // Climbing 5.4 m, the floor above clears the first flight and the landing of this split.
        let tall = Stair { rise: 5.4, risers: 32, treads: 31, split: Some(10), ..stair(StairShape::L) };
        let mut m = ArchModel::default();
        m.levels = vec![Level::default(), Level { index: 1, elevation: 5.4, ..Level::default() }];
        let well = stair_well(&m, &tall).unwrap();
        assert_eq!(well.ring.len(), 4, "a rectangle on the second flight: {well:?}");
        let parts = stair_parts(&m, &tall).unwrap();
        assert!(!has(&well.ring, parts.landings[0].centre().x, parts.landings[0].centre().y));
    }

    #[test]
    fn refitting_moves_the_same_hole_room_and_guard() {
        let (mut m, id) = house(stair(StairShape::Straight));
        let (room, guard) = (m.stair(id).unwrap().well_room.unwrap(), m.railings[0].id);
        m.rooms.iter_mut().find(|r| r.id == room).unwrap().name = "Stairwell".into();
        m.railings[0].height = 1.0;
        for shape in [StairShape::L, StairShape::U, StairShape::Straight] {
            m.stairs[0].shape = shape;
            assert!(fit_well(&mut m, id));
            let well = m.stairs[0].well.clone();
            assert_eq!(m.rooms.len(), 2);
            assert_eq!(m.rooms[0].holes, vec![well.clone()], "{shape:?}: one hole, the new one");
            let open = m.room(room).unwrap();
            assert_eq!((open.name.as_str(), &open.polygon), ("Stairwell", &well));
            assert!((open.interior_area - ring_area(&well)).abs() < 1e-9);
            assert_eq!((m.railings.len(), m.railings[0].id, m.railings[0].height), (1, guard, 1.0));
        }
        // What was deleted stays deleted.
        m.remove_room(room);
        m.railings.clear();
        m.stairs[0] = m.stairs[0].clone().with_shape(StairShape::U);
        assert!(fit_well(&mut m, id));
        assert!(m.railings.is_empty() && m.stairs[0].well_room.is_none());
        // With headroom to spare there is no well, and nothing of it is left.
        let (mut m, id) = house(stair(StairShape::U));
        m.levels[1].structure = -10.0;
        assert!(!fit_well(&mut m, id));
        assert!(m.stairs[0].well.is_empty() && m.rooms.len() == 1 && m.rooms[0].holes.is_empty() && m.railings.is_empty());
    }
}
