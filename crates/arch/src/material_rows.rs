//! The materials a room, a storey or the whole house really shows, each once, for a schedule of swatches (phase 45).

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_doc::arch::{ArchId, ArchModel, CabinetPart, MaterialRef, Schedule, Side, Surface};
use cadcraft_geom::Vec2;

use crate::legend::{LegendRow, SWATCH_COLUMN};
use crate::paint::SurfaceInfo;
use crate::schedule::ScheduleRow;

/// Where a surface is, in the order of the rows, and what the `where` column calls it.
fn place_of(s: &Surface) -> (u8, &'static str) {
    match s {
        Surface::RoomFloor(_) => (0, "floor"),
        Surface::WallSide { .. } => (1, "walls"),
        Surface::RoomCeiling(_) => (2, "ceiling"),
        Surface::RoomMolding { .. } | Surface::MoldingLine(_) => (3, "moldings"),
        Surface::Cabinet { part: CabinetPart::Counter, .. } | Surface::Countertop(_) => (5, "counter"),
        Surface::Cabinet { .. } => (4, "cabinets"),
        Surface::Backsplash(_) => (6, "backsplash"),
        Surface::Fixture(_) => (7, "fixtures"),
        Surface::Furnishing { .. } => (8, "furniture"),
        Surface::Electrical(_) => (9, "plates"),
        Surface::Casing(_) | Surface::Opening { .. } => (10, "doors and windows"),
        Surface::Roof(_) | Surface::RoofPart { .. } => (11, "roof"),
        Surface::Terrain | Surface::Path(_) => (12, "ground"),
    }
}

/// The material a surface shows, when it is one with a name: a finish, an item of the library or a colour. The plain
/// look of a thing nobody chose a material for is none, nor is an item that is a thing itself, as a cabinet's pull.
fn named(model: &ArchModel, i: &SurfaceInfo) -> Option<MaterialRef> {
    let known = ["finish:", "item:", "colour:"].iter().any(|p| i.material.starts_with(p));
    known.then(|| MaterialRef::parse(&i.material)).flatten().filter(|m| match m {
        MaterialRef::Item(id) => model.materials.contains_key(id) || id.starts_with("material:"),
        MaterialRef::Finish(_) | MaterialRef::Colour(_) => true,
    })
}

/// How near to a wall's face the side of a room lies on it, metres.
const ON_FACE: f64 = 0.03;

/// Whether the wall side `s` shows in `room`: one of the room's sides lies on its face. A long wall runs past several rooms.
fn shows_in(model: &ArchModel, s: &Surface, room: ArchId) -> bool {
    let Surface::WallSide { wall, side } = s else { return false };
    let (Some(w), Some(r)) = (model.wall(*wall), model.room(room)) else { return false };
    let Some(d) = crate::wall::wall_dir(w).filter(|_| !w.is_curved() && crate::room::wall_on_level(model, w, r.level)) else { return false };
    let n = if *side == Side::Left { d.perp() } else { -d.perp() };
    let len = w.start.dist(w.end);
    let rings = std::iter::once(&r.polygon).chain(&r.holes);
    rings.flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1))).any(|(a, b)| {
        let at = |p: &Vec2| ((*p - w.start).dot(d), (*p - w.start).dot(n));
        let ((u0, v0), (u1, v1)) = (at(a), at(b));
        let on = |v: f64| (v - w.thickness / 2.0).abs() < ON_FACE;
        on(v0) && on(v1) && u0.max(u1).min(len) - u0.min(u1).max(0.0) > ON_FACE
    })
}

/// What a material is called: an item by its own name, a colour by its `#rrggbb`.
fn name_of(model: &ArchModel, m: &MaterialRef, tint: Option<[u8; 3]>) -> String {
    let name = match m {
        MaterialRef::Item(id) => match model.materials.get(id).map(|s| s.name.trim()).filter(|n| !n.is_empty()) {
            Some(name) => name.to_string(),
            None => id.rsplit(':').next().unwrap_or(id).to_string(),
        },
        MaterialRef::Finish(_) | MaterialRef::Colour(_) => crate::schedule::material_name(&m.key()),
    };
    match tint {
        Some([r, g, b]) => format!("{name}, tinted #{r:02x}{g:02x}{b:02x}"),
        None => name,
    }
}

struct Entry {
    key: String,
    name: String,
    surface: Surface,
    places: BTreeSet<(u8, &'static str)>,
    members: Vec<String>,
}

/// The rows of a schedule of materials: those of its room, else of its level, else of the house.
pub fn rows(model: &ArchModel, s: &Schedule) -> Vec<LegendRow> {
    let room = s.room.map(|r| model.room(r).map(|r| r.id));
    let wanted = |i: &SurfaceInfo| match room {
        // The room is gone, and with it what it showed.
        Some(None) => false,
        Some(Some(room)) => i.room == Some(room) || shows_in(model, &i.surface, room),
        None => s.level.is_none_or(|l| l == i.level),
    };
    let mut found: BTreeMap<(u8, String), Entry> = BTreeMap::new();
    let mut place_by_key: BTreeMap<String, (u8, String)> = BTreeMap::new();
    for i in crate::paint::surfaces(model).iter().filter(|i| wanted(i)) {
        let Some(material) = named(model, i) else { continue };
        let key = match i.tint {
            Some([r, g, b]) => format!("{} #{r:02x}{g:02x}{b:02x}", material.key()),
            None => material.key(),
        };
        let place = place_of(&i.surface);
        // A material stands where it is seen first, going from the floor up.
        let at = place_by_key.get(&key).cloned();
        let mut entry = at.and_then(|at| found.remove(&at)).unwrap_or_else(|| Entry {
            name: name_of(model, &material, i.tint),
            key: key.clone(),
            surface: i.surface.clone(),
            places: BTreeSet::new(),
            members: Vec::new(),
        });
        entry.places.insert(place);
        entry.members.push(i.surface.key());
        let first = entry.places.first().map_or(place.0, |p| p.0);
        place_by_key.insert(key.clone(), (first, key.clone()));
        found.insert((first, key), entry);
    }
    let mut rows: Vec<(u8, Entry)> = found.into_iter().map(|((place, _), e)| (place, e)).collect();
    rows.sort_by(|(pa, a), (pb, b)| (pa, a.name.to_lowercase(), &a.key).cmp(&(pb, b.name.to_lowercase(), &b.key)));
    rows.into_iter().map(|(_, e)| into_row(e, &s.columns)).collect()
}

fn into_row(e: Entry, columns: &[String]) -> LegendRow {
    let cells = columns
        .iter()
        .map(|c| match c.as_str() {
            // The text under the picture: what an export without pictures says.
            SWATCH_COLUMN => e.key.clone(),
            "name" => e.name.clone(),
            "where" => e.places.iter().map(|(_, name)| *name).collect::<Vec<_>>().join(", "),
            _ => String::new(),
        })
        .collect();
    let row = ScheduleRow::new(e.key, e.members, cells);
    LegendRow { row, swatch: Some(e.surface), ..LegendRow::default() }
}

/// The room a schedule of materials is about, when it is still there.
pub fn room_of(model: &ArchModel, s: &Schedule) -> Option<ArchId> {
    s.room.and_then(|r| model.room(r)).map(|r| r.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Cabinet, MaterialSpec, Paint, Room, RoomType, ScheduleKind, Wall};

    /// Two rooms on both sides of the wall w0.
    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        for (low, high, room_type) in [(0.1, 3.0, RoomType::Living), (-3.0, -0.1, RoomType::Bath)] {
            let polygon = [(0.0, low), (4.0, low), (4.0, high), (0.0, high)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            m.push_room(Room { polygon, room_type, ..Default::default() });
        }
        m
    }

    fn list(m: &ArchModel, room: Option<u32>) -> Vec<(String, String)> {
        let columns = ["name", "where"].map(String::from).to_vec();
        let s = Schedule { kind: ScheduleKind::Material, columns, room: room.map(ArchId), ..Schedule::default() };
        rows(m, &s).into_iter().map(|r| (r.row.cells[0].clone(), r.row.cells[1].clone())).collect()
    }

    fn paint(m: &mut ArchModel, s: Surface, material: &str, tint: Option<[u8; 3]>) {
        let mut paint = Paint { tint, ..Paint::default() };
        paint.material = MaterialRef::parse(material);
        m.paints.insert(s.key(), paint);
    }

    #[test]
    fn a_room_lists_what_it_shows_once_and_not_what_the_next_room_shows() {
        let mut m = model();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(list(&m, Some(0)), [pair("wood", "floor"), pair("drywall", "walls"), pair("plaster", "ceiling")]);
        paint(&mut m, Surface::RoomCeiling(ArchId(0)), "finish:drywall", None);
        paint(&mut m, Surface::WallSide { wall: ArchId(0), side: Side::Right }, "#c04020", None);
        assert_eq!(list(&m, Some(0)), [pair("wood", "floor"), pair("drywall", "walls, ceiling")]);
        assert_eq!(list(&m, Some(1)), [pair("tile", "floor"), pair("#c04020", "walls"), pair("plaster", "ceiling")]);
        assert_eq!(list(&m, None).len(), 5, "the whole house");
        assert!(list(&m, Some(9)).is_empty(), "a room that is gone");
    }

    /// Two rooms on one side of a wall 8 m long; its middle is in the right one.
    #[test]
    fn a_wall_that_runs_past_two_rooms_is_in_the_list_of_both() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), 0.2));
        for (x0, x1) in [(0.0, 2.9), (3.1, 8.0)] {
            let polygon = [(x0, 0.1), (x1, 0.1), (x1, 3.0), (x0, 3.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            m.push_room(Room { polygon, ..Default::default() });
        }
        paint(&mut m, Surface::WallSide { wall: ArchId(0), side: Side::Left }, "#c04020", None);
        paint(&mut m, Surface::WallSide { wall: ArchId(0), side: Side::Right }, "#0040c0", None);
        for room in [0, 1] {
            let names: Vec<String> = list(&m, Some(room)).into_iter().map(|r| r.0).collect();
            assert!(names.contains(&"#c04020".to_string()) && !names.contains(&"#0040c0".to_string()), "r{room}: {names:?}");
        }
    }

    #[test]
    fn a_pull_is_a_thing_and_no_material() {
        let mut m = ArchModel::default();
        m.push_cabinet(Cabinet { pull: Some("hardware:pull-bar-128".into()), ..Default::default() });
        assert!(list(&m, None).iter().all(|r| !r.0.contains("pull")), "{:?}", list(&m, None));
    }

    #[test]
    fn an_item_goes_by_its_name_and_a_tint_makes_another_swatch() {
        let mut m = model();
        m.materials.insert("material:oak".into(), MaterialSpec { name: "Oak boards".into(), ..Default::default() });
        paint(&mut m, Surface::RoomFloor(ArchId(0)), "item:material:oak", None);
        paint(&mut m, Surface::RoomFloor(ArchId(1)), "item:material:oak", Some([1, 2, 3]));
        paint(&mut m, Surface::RoomCeiling(ArchId(1)), "item:material:gone", None);
        let names: Vec<String> = list(&m, None).into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["Oak boards", "Oak boards, tinted #010203", "drywall", "gone", "plaster"]);
    }
}
