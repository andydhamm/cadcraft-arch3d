//! Which side of a wall is outside. The building says, not the direction the wall was drawn in.

use std::cell::RefCell;
use std::collections::BTreeMap;

use cadcraft_doc::arch::{Level, Side, Wall};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::point_in_polygon;

use crate::roof::{Footprint, level_footprint};

/// How far off a wall's face its side is looked at (metres).
const PROBE: f64 = 0.02;

/// The outer side of `wall`; `fp` is the footprint of its level. A wall that has no outside (an inside wall, a wall
/// by itself) has its right side here.
pub fn side_of(model: &ArchModel, fp: Option<&Footprint>, wall: &Wall) -> Side {
    if !wall.exterior {
        return Side::Right;
    }
    let by_edge = || edge_side(fp?, wall);
    let by_outline = || outline_side(fp?, wall);
    by_edge().or_else(by_outline).or_else(|| room_side(model, wall)).unwrap_or(Side::Right)
}

/// The outer side of `wall` in `model`.
pub fn outer_side(model: &ArchModel, wall: &Wall) -> Side {
    if !wall.exterior {
        return Side::Right;
    }
    LAST.with_borrow_mut(|last| side_of(model, last.of(model, wall.base_level), wall))
}

/// What `f` makes of the footprint of `level`.
pub(crate) fn with_footprint<T>(model: &ArchModel, level: u32, f: impl FnOnce(Option<&Footprint>) -> T) -> T {
    LAST.with_borrow_mut(|last| f(last.of(model, level)))
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::default();
}

/// The footprints that were asked for last, and what they were made from: one drawing's walls are asked about one by one.
#[derive(Default)]
struct Last {
    levels: Vec<Level>,
    walls: Vec<Wall>,
    made: BTreeMap<u32, Option<Footprint>>,
}

impl Last {
    fn of(&mut self, model: &ArchModel, level: u32) -> Option<&Footprint> {
        // A footprint is made from the outside walls and the curved ones.
        let walls = || model.walls.iter().filter(|w| (w.exterior && !w.divider) || w.is_curved());
        if self.levels != model.levels || !walls().eq(&self.walls) {
            *self = Last { levels: model.levels.clone(), walls: walls().cloned().collect(), made: BTreeMap::new() };
        }
        self.made.entry(level).or_insert_with(|| level_footprint(model, level)).as_ref()
    }
}

/// By the wall's own edges: the outline runs counter-clockwise, so outside is right of it.
fn edge_side(fp: &Footprint, wall: &Wall) -> Option<Side> {
    let run = wall.end - wall.start;
    let along: f64 = fp.edges.iter().filter(|e| e.wall == wall.id).map(|e| (e.b - e.a).dot(run)).sum();
    (along.abs() > 1e-9).then_some(if along > 0.0 { Side::Right } else { Side::Left })
}

/// By the outline, for a straight wall that shares its edge with another wall in line with it.
fn outline_side(fp: &Footprint, wall: &Wall) -> Option<Side> {
    if wall.curve.is_some() {
        return None;
    }
    let off = (wall.end - wall.start).normalized().perp() * (wall.thickness / 2.0 + PROBE);
    let mid = wall.start.mid(wall.end);
    match (point_in_polygon(&fp.outer, mid + off), point_in_polygon(&fp.outer, mid - off)) {
        (true, false) => Some(Side::Right),
        (false, true) => Some(Side::Left),
        _ => None,
    }
}

/// By the rooms, for a wall round a courtyard: outside is the side without one.
fn room_side(model: &ArchModel, wall: &Wall) -> Option<Side> {
    let room = |side| crate::paint::wall_side_room(model, wall, side).is_some();
    match (room(Side::Left), room(Side::Right)) {
        (true, false) => Some(Side::Right),
        (false, true) => Some(Side::Left),
        _ => None,
    }
}

/// The outer sides of many walls of one model: each level's footprint is made once, when it is first asked for.
pub(crate) struct OuterSides<'a> {
    model: &'a ArchModel,
    levels: RefCell<BTreeMap<u32, Option<Footprint>>>,
}

impl<'a> OuterSides<'a> {
    pub(crate) fn new(model: &'a ArchModel) -> Self {
        OuterSides { model, levels: RefCell::default() }
    }

    pub(crate) fn of(&self, wall: &Wall) -> Side {
        let mut levels = self.levels.borrow_mut();
        let fp = levels.entry(wall.base_level).or_insert_with(|| level_footprint(self.model, wall.base_level));
        side_of(self.model, fp.as_ref(), wall)
    }

    /// The outer side of the wall `id`; right for one that is not there.
    pub(crate) fn of_id(&self, id: ArchId) -> Side {
        self.model.wall(id).map_or(Side::Right, |w| self.of(w))
    }
}
