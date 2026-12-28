//! Which rooms are garages. The floor of a garage is cement, concrete or gravel, never wood: it has no joists, and no
//! wood covers it.
//!
//! A room of type garage is one. A room nobody gave a type to counts as one when a garage door stands in a wall round
//! it; with any other type it is what that says. A garage door between two rooms makes none of the one behind a garage.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchId, Finish, MaterialRef, OpeningKind, Room, RoomType};
use cadcraft_geom::{Vec2, point_in_polygon};

/// How far past the face of a wall the room of a door in it is looked for (m).
const PROBE: f64 = 0.05;

/// The garage doors of a house: for each the level it opens on, and a point right behind and right in front of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GarageDoors(Vec<(u32, [Vec2; 2])>);

fn holds(room: &Room, p: Vec2) -> bool {
    point_in_polygon(&room.polygon, p) && !room.holes.iter().any(|h| point_in_polygon(h, p))
}

/// The doors of `all` that say of a room that it is a garage: not one between a garage and the room behind it.
fn telling(model: &ArchModel, all: Vec<(u32, [Vec2; 2])>) -> Vec<(u32, [Vec2; 2])> {
    let room_at = |level: u32, p: Vec2| model.rooms.iter().position(|r| r.level == level && holds(r, p));
    let mut inner: Vec<(usize, [usize; 2])> = Vec::new();
    let mut garages: Vec<usize> = (0..model.rooms.len()).filter(|k| model.rooms[*k].room_type == RoomType::Garage).collect();
    for (k, (level, sides)) in all.iter().enumerate() {
        match sides.map(|p| room_at(*level, p)) {
            [Some(a), Some(b)] if a != b => inner.push((k, [a, b])),
            [a, b] => garages.extend(a.or(b)),
        }
    }
    // The rooms one behind the other: the first of them is the garage.
    let mut silent: Vec<usize> = Vec::new();
    while let Some(at) = inner.iter().position(|(_, rooms)| rooms.iter().any(|r| garages.contains(r))) {
        let (door, rooms) = inner.swap_remove(at);
        silent.push(door);
        garages.extend(rooms);
    }
    all.into_iter().enumerate().filter(|(k, _)| !silent.contains(k)).map(|(_, d)| d).collect()
}

impl GarageDoors {
    pub fn of(model: &ArchModel) -> GarageDoors {
        let one = |o: &cadcraft_doc::arch::Opening| {
            let wall = model.wall(o.host).filter(|w| o.offset.is_finite() && w.thickness.is_finite())?;
            let (path, off) = (wall.path()?, wall.thickness / 2.0 + PROBE);
            Some((crate::floor::opening_level(model, wall, o), [off, -off].map(|n| path.point(o.offset, n))))
        };
        let all: Vec<_> = model.openings.iter().filter(|o| o.kind == OpeningKind::GarageDoor).filter_map(one).collect();
        GarageDoors(if all.is_empty() { all } else { telling(model, all) })
    }

    /// Whether the house has none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `room` is a garage.
    pub fn is_garage(&self, room: &Room) -> bool {
        room.room_type == RoomType::Garage || self.open_into(room)
    }

    /// Whether `room` is a garage only because one of the doors opens into it.
    pub fn open_into(&self, room: &Room) -> bool {
        room.room_type == RoomType::Other && self.on(room.level).any(|sides| sides.iter().any(|p| holds(room, *p)))
    }

    /// The points beside the doors on `level`.
    pub(crate) fn on(&self, level: u32) -> impl Iterator<Item = &[Vec2; 2]> {
        self.0.iter().filter(move |d| d.0 == level).map(|d| &d.1)
    }
}

/// Whether `room` is a garage.
pub fn is_garage(model: &ArchModel, room: &Room) -> bool {
    room.room_type == RoomType::Garage || (room.room_type == RoomType::Other && GarageDoors::of(model).open_into(room))
}

/// Words for wood and for boards made of it. So is every word that ends in `wood`.
const WOOD: [&str; 46] = [
    "wooden",
    "timber",
    "lumber",
    "laminate",
    "parquet",
    "parquetry",
    "plank",
    "planks",
    "planking",
    "floorboard",
    "floorboards",
    "veneer",
    "bamboo",
    "osb",
    "mdf",
    "chipboard",
    "particleboard",
    "fibreboard",
    "fiberboard",
    "ash",
    "beech",
    "birch",
    "cedar",
    "cherry",
    "chestnut",
    "douglas",
    "elm",
    "eucalyptus",
    "fir",
    "hickory",
    "hinoki",
    "iroko",
    "larch",
    "mahogany",
    "maple",
    "merbau",
    "oak",
    "okoume",
    "pine",
    "sapele",
    "spruce",
    "sycamore",
    "teak",
    "walnut",
    "wenge",
    "acacia",
];
/// Words for what a floor is made of when it only looks like wood.
const NO_WOOD: [&str; 33] = [
    "asphalt",
    "brick",
    "bricks",
    "carpet",
    "cement",
    "cemented",
    "ceramic",
    "cobblestone",
    "concrete",
    "epoxy",
    "fabric",
    "glass",
    "granite",
    "gravel",
    "limestone",
    "linoleum",
    "marble",
    "metal",
    "pebble",
    "pebbles",
    "plaster",
    "porcelain",
    "resin",
    "rubber",
    "slate",
    "steel",
    "stone",
    "terracotta",
    "terrazzo",
    "tile",
    "tiled",
    "tiles",
    "vinyl",
];
/// Colours that are called after a wood.
const COLOURS: [[&str; 2]; 4] = [["ash", "grey"], ["ash", "gray"], ["cherry", "red"], ["pine", "green"]];

/// Whether `word`, in small letters, says wood.
pub(crate) fn says_wood(word: &str) -> bool {
    word.ends_with("wood") || WOOD.contains(&word)
}

/// Whether a material of `class` called `name` is wood: by its class, or by a word for wood in its name unless another
/// one there says what else it is.
pub fn named_wood(class: &str, name: &str) -> bool {
    if ["wood", "laminate"].iter().any(|w| class.eq_ignore_ascii_case(w)) {
        return true;
    }
    let small = name.to_lowercase();
    let words: Vec<&str> = small.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let colour = |k: usize| words.get(k..k + 2).is_some_and(|two| COLOURS.iter().any(|c| c == two));
    words.iter().enumerate().any(|(k, w)| says_wood(w) && !colour(k)) && !words.iter().any(|w| NO_WOOD.contains(w))
}

/// Whether the material `m` of a surface of `model` is wood, as the drawing keeps it.
pub fn is_wood(model: &ArchModel, m: &MaterialRef) -> bool {
    match m {
        MaterialRef::Finish(f) => *f == Finish::Wood,
        MaterialRef::Item(id) => model
            .materials
            .get(id)
            .map_or_else(|| named_wood("", id), |spec| named_wood(&spec.class, if spec.name.is_empty() { id } else { &spec.name })),
        MaterialRef::Colour(_) => false,
    }
}

/// The parts of `level` that are enclosed by walls and have a garage door but no room: none where every door has one.
pub(crate) fn unroomed(model: &ArchModel, doors: &GarageDoors, level: u32, faces: impl FnOnce() -> Vec<Vec<Vec2>>) -> Vec<Vec<Vec2>> {
    let in_a_room = |p: &Vec2| model.rooms.iter().any(|r| r.level == level && holds(r, *p));
    let open: Vec<Vec2> = doors.on(level).filter(|sides| !sides.iter().any(in_a_room)).flatten().copied().collect();
    if open.is_empty() {
        return Vec::new();
    }
    // Where a room is drawn in a part of it, that room says what it is.
    let free = |ring: &Vec<Vec2>| {
        !model.rooms.iter().any(|r| r.level == level && !r.polygon.is_empty() && point_in_polygon(ring, crate::poly::centre(&r.polygon)))
    };
    faces().into_iter().filter(|ring| open.iter().any(|p| point_in_polygon(ring, *p)) && free(ring)).collect()
}

/// The rooms of `level` that are garages, with their outlines counter-clockwise.
pub(crate) fn rooms_of(model: &ArchModel, doors: &GarageDoors, level: u32) -> Vec<(ArchId, Vec<Vec2>)> {
    let usable = |r: &&Room| r.level == level && r.polygon.len() >= 3 && r.polygon.iter().all(|p| p.is_finite()) && doors.is_garage(r);
    model.rooms.iter().filter(usable).map(|r| (r.id, crate::poly::ensure_ccw(&r.polygon))).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::{MaterialSpec, Opening, Wall};

    /// Two rooms 6 m deep with a wall between them, and a garage door in front of the right one.
    fn house() -> ArchModel {
        let at = |x: f64, y: f64| Vec2::new(x, y);
        let mut m = ArchModel::default();
        for (a, b) in [((0.0, 0.0), (12.0, 0.0)), ((12.0, 0.0), (12.0, 6.0)), ((12.0, 6.0), (0.0, 6.0)), ((0.0, 6.0), (0.0, 0.0))] {
            m.push_wall(Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2));
        }
        m.push_wall(Wall { exterior: false, ..Wall::new(at(6.0, 0.0), at(6.0, 6.0), 0.12) });
        for (x, to) in [(0.1, 5.94), (6.06, 11.9)] {
            m.push_room(Room { polygon: vec![at(x, 0.1), at(to, 0.1), at(to, 5.9), at(x, 5.9)], ..Default::default() });
        }
        m.push_opening(Opening { host: ArchId(0), offset: 9.0, width: 2.6, height: 2.1, kind: OpeningKind::GarageDoor, ..Default::default() });
        m
    }

    #[test]
    fn a_room_is_a_garage_by_its_type_or_by_its_door_when_it_has_none() {
        let mut m = house();
        let garages = |m: &ArchModel| m.rooms.iter().map(|r| is_garage(m, r)).collect::<Vec<_>>();
        assert_eq!(garages(&m), [false, true]);
        let doors = GarageDoors::of(&m);
        assert!(m.rooms.iter().all(|r| doors.is_garage(r) == is_garage(&m, r)));
        // Given another type on purpose it is none, and a garage is one without a door.
        m.rooms[1].room_type = RoomType::Utility;
        m.rooms[0].room_type = RoomType::Garage;
        assert_eq!(garages(&m), [true, false]);
        // A door for people makes none, nor does one on another level.
        m = house();
        m.openings[0].kind = OpeningKind::Door;
        assert_eq!(garages(&m), [false, false]);
        m = house();
        m.rooms.iter_mut().for_each(|r| r.level = 1);
        assert_eq!(garages(&m), [false, false]);
        m.openings[0].offset = f64::NAN;
        assert_eq!(garages(&m), [false, false]);
    }

    /// A garage door between two rooms makes a garage of both only when neither is one without it.
    #[test]
    fn a_garage_door_inside_the_house_makes_no_garage_of_the_room_behind_a_garage() {
        let garages = |m: &ArchModel| m.rooms.iter().map(|r| is_garage(m, r)).collect::<Vec<_>>();
        let inner =
            |host: u32| Opening { host: ArchId(host), offset: 3.0, width: 2.6, height: 2.1, kind: OpeningKind::GarageDoor, ..Default::default() };
        let mut m = house();
        m.push_opening(inner(4));
        assert_eq!(garages(&m), [false, true]);
        assert!(GarageDoors::of(&m).open_into(&m.rooms[1]));
        // Without the door to the open air nothing says which of the two it is.
        m.openings.remove(0);
        assert_eq!(garages(&m), [true, true]);
        m.rooms[0].room_type = RoomType::Garage;
        assert_eq!(garages(&m), [true, false]);
        // One behind the other: the last room is no garage either.
        let mut m = house();
        let at = Vec2::new;
        m.push_wall(Wall { exterior: false, ..Wall::new(at(3.0, 0.0), at(3.0, 6.0), 0.12) });
        m.rooms[0].polygon = vec![at(3.06, 0.1), at(5.94, 0.1), at(5.94, 5.9), at(3.06, 5.9)];
        m.push_room(Room { polygon: vec![at(0.1, 0.1), at(2.94, 0.1), at(2.94, 5.9), at(0.1, 5.9)], ..Default::default() });
        m.push_opening(inner(5));
        m.push_opening(inner(4));
        assert_eq!(garages(&m), [false, true, false]);
        // A door on a wall that ends inside one room opens into that room alone.
        let mut m = house();
        m.openings.clear();
        m.push_wall(Wall { exterior: false, ..Wall::new(at(9.0, 0.0), at(9.0, 5.0), 0.12) });
        m.push_opening(inner(5));
        assert_eq!(garages(&m), [false, true]);
    }

    #[test]
    fn a_part_with_a_garage_door_and_no_room_is_found_by_its_walls() {
        let mut m = house();
        let found = |m: &ArchModel| {
            let faces = || crate::room::detect_rooms_at_level(m, 0).into_iter().map(|r| r.polygon).collect();
            unroomed(m, &GarageDoors::of(m), 0, faces)
        };
        assert!(found(&m).is_empty(), "its room says it");
        m.rooms.pop();
        let one = found(&m);
        assert!(one.len() == 1 && point_in_polygon(&one[0], Vec2::new(9.0, 3.0)) && !point_in_polygon(&one[0], Vec2::new(3.0, 3.0)));
        m.openings.clear();
        assert!(found(&m).is_empty());
    }

    #[test]
    fn wood_is_the_finish_and_every_material_of_boards() {
        let mut m = ArchModel::default();
        let of = |class: &str, name: &str| MaterialSpec { class: class.into(), name: name.into(), ..Default::default() };
        for (id, class, name) in [
            ("wood-oak", "wood", "Plain"),
            ("laminate-grey", "laminate", "Plain"),
            ("stone-gravel", "stone", ""),
            ("x", "other", "Oak"),
            ("oak", "other", "Slab"),
        ] {
            m.materials.insert(id.into(), of(class, name));
        }
        let wood = |s: &str| is_wood(&m, &MaterialRef::parse(s).unwrap());
        assert!(wood("wood") && wood("wood-oak") && wood("laminate-grey"));
        assert!(!wood("concrete") && !wood("stone-gravel") && !wood("#8b5a2b"));
        // By the name the drawing has for it, and by its key where it has none.
        assert!(wood("x") && !wood("oak") && wood("material:wood-ash") && wood("scan:brown_planks_03") && !wood("scan:clay_floor_001"));
    }

    #[test]
    fn a_name_says_wood_unless_it_says_what_else_the_material_is() {
        for name in [
            "Oak",
            "pine planks",
            "PARQUET, diagonal",
            "bamboo_veneer",
            "Rosewood",
            "Oriented strand board (OSB)",
            "wood_chip_path",
            "Ash",
            "Red cherry",
        ] {
            assert!(named_wood("other", name) && named_wood("", name), "{name}");
        }
        for name in [
            "",
            "Wood look tile",
            "wood_textured_concrete",
            "Vinyl plank",
            "Cherry red",
            "Ash grey",
            "Pine green epoxy",
            "Woodland",
            "Fire",
            "Spinel",
        ] {
            assert!(!named_wood("other", name), "{name}");
        }
        // The class says it alone.
        assert!(named_wood("Wood", "Tile") && named_wood("laminate", ""));
    }
}
