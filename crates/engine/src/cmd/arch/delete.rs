//! Deleting architectural objects: `wall.delete`, `opening.delete`, `room.delete`, `roof.delete`,
//! `stair.delete`, `railing.delete` and `plant.delete`, and what ERASE and the Delete key do to a
//! selected object of any kind.

use std::collections::HashSet;

use cadcraft_arch::ceiling::{reseat, seated_ceiling_items};
use cadcraft_arch::dormer::has_place;
use cadcraft_doc::arch::{ArchId, ArchModel, PlanKind, arch_object, backsplash_label, electrical_label, opening_label};
use cadcraft_doc::{Drawing, Handle, Wall};
use cadcraft_geom::point_in_polygon;
use serde_json::{Value, json};

use super::roofauto::{levels_with_roofs, refresh_auto_roofs_on};
use crate::cmd::{CommandSpec, bad, distinct, run_within};
use crate::{Result, Session};

/// The object `cmd` (`wall.delete`) names: `id` as a label or a number, else the one selected
/// object of its kind. Errors when the drawing has no such object, or its layer is locked.
fn named(s: &Session, cmd: &str, prefix: &str, p: &Value) -> Result<ArchId> {
    let kind = cmd.split('.').next().unwrap_or(cmd);
    let id = match p.get("id").filter(|v| !v.is_null()) {
        Some(v) => {
            let text = v.as_str().map_or_else(|| v.to_string(), |t| t.trim().to_ascii_lowercase());
            let digits = text.strip_prefix(prefix).unwrap_or(&text);
            digits.parse().map(ArchId).map_err(|_| bad(cmd, format!("unknown {kind} {v}: give a label such as \"{prefix}0\"")))?
        }
        None => {
            let mut found = s.selection().into_iter().filter_map(arch_object).filter(|o| o.kind == kind);
            match (found.next(), found.next()) {
                (Some(o), None) => o.id,
                _ => return Err(bad(cmd, format!("select one {kind}, or give its `id` (\"{prefix}0\")"))),
            }
        }
    };
    let d = s.doc()?;
    let layer = layer_of(&d.arch, kind, id).ok_or_else(|| bad(cmd, format!("unknown {kind} `{prefix}{}`", id.0)))?;
    if locked(d, layer) {
        return Err(bad(cmd, format!("layer {layer} is locked")));
    }
    Ok(id)
}

/// The layer the object draws on; `None` when the drawing has no such object.
fn layer_of<'a>(m: &'a ArchModel, kind: &str, id: ArchId) -> Option<&'a str> {
    let furnishing = m.furnishing(id).filter(|_| kind == "furnishing").map(cadcraft_arch::furnishing::furnishing_layer);
    furnishing.or_else(|| m.object_layer(kind, id))
}

/// The layer the object with proxy handle `h` draws on; `None` when the drawing has no such object.
pub(crate) fn layer_of_handle(m: &ArchModel, h: Handle) -> Option<&str> {
    let o = arch_object(h)?;
    layer_of(m, o.kind, o.id)
}

/// The layer of each house object of `m`, one entry an object, and once each other layer that a plan of the house draws on:
/// the contours of the terrain, tags, marks, the lines of a roof plan.
pub fn layers_of_objects(m: &ArchModel) -> Vec<String> {
    let mut out: Vec<String> = m.objects().into_iter().filter_map(|(kind, id)| layer_of(m, kind, id)).map(str::to_string).collect();
    let mut known: HashSet<String> = out.iter().map(|l| l.to_ascii_lowercase()).collect();
    for kind in [PlanKind::Floor, PlanKind::Roof, PlanKind::ReflectedCeiling] {
        let drawn = cadcraft_arch::plan::layers_in_use(m, kind);
        out.extend(drawn.into_iter().filter(|l| known.insert(l.to_ascii_lowercase())));
    }
    out
}

/// Whether the object `id` of `kind` draws on a locked layer.
pub(crate) fn on_locked_layer(d: &Drawing, kind: &str, id: ArchId) -> bool {
    layer_of(&d.arch, kind, id).is_some_and(|layer| locked(d, layer))
}

fn locked(d: &Drawing, layer: &str) -> bool {
    d.layer(layer).is_some_and(|l| l.locked)
}

/// Change the model with `f`, keeping what hangs from a ceiling on it.
pub(super) fn with_ceilings<T>(s: &mut Session, f: impl FnOnce(&mut Drawing) -> T) -> Result<T> {
    let d = s.doc_mut()?;
    let levels: Vec<u32> = d.arch.levels.iter().map(|l| l.index).collect();
    let seated: Vec<ArchId> = levels.iter().flat_map(|l| seated_ceiling_items(&d.arch, *l)).collect();
    let out = f(d);
    reseat(&mut d.arch, &seated);
    d.touch_arch();
    Ok(out)
}

/// The outside walls standing on `level`.
pub(crate) fn standing_walls(m: &ArchModel, level: u32) -> HashSet<ArchId> {
    let standing = m.walls.iter().filter(|w| w.exterior && !w.divider && cadcraft_arch::room::wall_on_level(m, w, level));
    standing.map(|w| w.id).collect()
}

/// The outside walls standing on `level`, and those of them round a closed outline.
pub(crate) fn outside_walls(m: &ArchModel, level: u32) -> (HashSet<ArchId>, HashSet<ArchId>) {
    let outline = cadcraft_arch::roof::level_footprint(m, level).into_iter().flat_map(|f| f.edges);
    (standing_walls(m, level), outline.map(|e| e.wall).collect())
}

/// Whether the automatic roof of `level` can follow the walls: none of the outside walls under it is left without a
/// closed outline, as those round a building are when one of them goes or moves off. A wall by itself elsewhere, in a
/// garden or inside a building, is none of the roof's.
pub(crate) fn roof_follows(m: &ArchModel, level: u32) -> bool {
    let standing = standing_walls(m, level);
    let buildings = cadcraft_arch::roof::outer_footprints(m, level);
    let outline: HashSet<ArchId> = buildings.iter().flat_map(|fp| fp.edges.iter().map(|e| e.wall)).collect();
    let loose: Vec<&Wall> = m.walls.iter().filter(|w| standing.contains(&w.id) && !outline.contains(&w.id)).collect();
    if loose.is_empty() {
        return true;
    }
    let roofs = m.roofs.iter().filter(|r| r.level == level && !r.manual && !r.hand_edited);
    let planes: Vec<_> = roofs.flat_map(|r| &r.planes).collect();
    let past = planes.iter().map(|p| p.overhang).fold(0.0, f64::max);
    !loose.iter().any(|w| {
        // One that starts at a corner of a building is under the overhang there.
        let least = if buildings.is_empty() { 0.0 } else { 2.0 * (past + w.thickness) };
        let places = (0..PLACES).map(|i| w.start + (w.end - w.start) * ((f64::from(i) + 0.5) / f64::from(PLACES)));
        let bare = places.filter(|p| !buildings.iter().any(|fp| point_in_polygon(&fp.outer, *p)));
        let under = bare.filter(|p| planes.iter().any(|q| point_in_polygon(&q.ring, *p))).count();
        under as f64 * w.start.dist(w.end) / f64::from(PLACES) > least
    })
}

/// At how many places along a wall [`roof_follows`] looks for the roof.
const PLACES: u32 = 64;

/// `level` and the ones above it: walls on any of them shape the roof of `level`, which ends where a higher storey
/// stands.
pub(crate) fn storeys_from(m: &ArchModel, level: u32) -> Vec<u32> {
    let base = m.level(level).map_or(f64::NEG_INFINITY, |l| l.elevation);
    m.levels.iter().filter(|l| l.index == level || l.elevation > base).map(|l| l.index).collect()
}

/// Delete `ids` and what is on them. The automatic roof of a level that lost outside walls follows
/// when those left under it stand round closed outlines (or none is left); with an outline open, its
/// own or that of a storey it ends at, it stays as it was, and the next wall drawn there rebuilds it.
fn delete_walls(s: &mut Session, ids: &[ArchId]) -> Result<Value> {
    let (gone, roofs) = with_ceilings(s, |d| {
        let mut levels = levels_with_roofs(&d.arch);
        levels.retain(|l| {
            let mut standing = storeys_from(&d.arch, *l).into_iter().map(|on| standing_walls(&d.arch, on));
            standing.any(|walls| ids.iter().any(|id| walls.contains(id)))
        });
        let placed: Vec<ArchId> = d.arch.dormers.iter().filter(|x| has_place(&d.arch, x)).map(|x| x.id).collect();
        let gone = d.arch.remove_walls(ids);
        let (levels, open): (Vec<u32>, Vec<u32>) = levels.into_iter().partition(|l| roof_follows(&d.arch, *l));
        let roofs = refresh_auto_roofs_on(d, |l| levels.contains(&l)).keep_open(d, &open);
        // A dormer goes with the roof and the building it was on.
        let lost: Vec<ArchId> = d.arch.dormers.iter().filter(|x| placed.contains(&x.id) && !has_place(&d.arch, x)).map(|x| x.id).collect();
        d.arch.dormers.retain(|x| !lost.contains(&x.id));
        (gone, roofs)
    })?;
    let list = |ids: &[ArchId], label: fn(ArchId) -> String| ids.iter().map(|id| label(*id)).collect::<Vec<_>>();
    let reply = json!({
        "openings": list(&gone.openings, opening_label),
        "electrical": list(&gone.electrical, electrical_label),
        "backsplashes": list(&gone.backsplashes, backsplash_label),
    });
    roofs.tell(s);
    Ok(reply)
}

fn run_wall_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let id = named(s, "wall.delete", "w", p)?;
    let mut reply = delete_walls(s, &[id])?;
    reply["deleted"] = json!(cadcraft_doc::wall_label(id));
    Ok(reply)
}

/// The run function of a delete command that takes one object out of the model.
macro_rules! run_delete {
    ($name:ident, $cmd:literal, $prefix:literal, $remove:expr) => {
        fn $name(s: &mut Session, p: &Value) -> Result<Value> {
            let id = named(s, $cmd, $prefix, p)?;
            with_ceilings(s, |d| $remove(&mut d.arch, id))?;
            Ok(json!({ "deleted": format!("{}{}", $prefix, id.0) }))
        }
    };
}

run_delete!(run_opening_delete, "opening.delete", "o", ArchModel::remove_opening);
run_delete!(run_room_delete, "room.delete", "r", ArchModel::remove_room);
run_delete!(run_roof_delete, "roof.delete", "r", ArchModel::remove_roof);
run_delete!(run_stair_delete, "stair.delete", "s", |m: &mut ArchModel, id| {
    m.remove_stair(id);
    cadcraft_arch::area::refresh_areas(m);
});
run_delete!(run_railing_delete, "railing.delete", "ra", ArchModel::remove_railing);
run_delete!(run_plant_delete, "plant.delete", "pl", |m: &mut ArchModel, id| m.plants.retain(|x| x.id != id));

/// Delete the architectural objects among `hs`, each through its kind's own delete command, and
/// return how many went. Handles of anything else, and objects on a locked layer, are left alone.
pub(crate) fn erase(s: &mut Session, hs: &[Handle]) -> Result<usize> {
    let d = s.doc()?;
    let mut found: Vec<_> = distinct(hs.iter().copied()).into_iter().filter_map(arch_object).collect();
    found.retain(|o| layer_of(&d.arch, o.kind, o.id).is_some_and(|layer| !locked(d, layer)));
    // Walls go together: a roof is rebuilt once, from the walls that are left.
    let walls: Vec<ArchId> = found.iter().filter(|o| o.kind == "wall").map(|o| o.id).collect();
    if !walls.is_empty() {
        delete_walls(s, &walls)?;
    }
    for o in &found {
        // Gone already when it was on something deleted before it.
        if s.doc()?.arch.object_layer(o.kind, o.id).is_none() {
            continue;
        }
        let (cmd, params) = match o.kind {
            "terrain.modifier" => ("terrain.modify.delete".to_string(), json!({ "id": o.label })),
            // A drawing has one terrain, so its command takes no id.
            "terrain" => ("terrain.delete".to_string(), json!({})),
            kind => (format!("{kind}.delete"), json!({ "id": o.label })),
        };
        run_within(s, &cmd, &params)?;
    }
    if !found.is_empty() {
        s.doc_mut()?.touch_arch();
        // OOPS brings back drawing objects only: after this it must not bring back an older erase's.
        s.state_mut()?.erased = Default::default();
    }
    Ok(found.len())
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall.delete", "Delete Wall", run_wall_delete).menu(&["Architecture", "Walls", "Delete Wall"]),
        CommandSpec::new("opening.delete", "Delete Opening", run_opening_delete).menu(&["Architecture", "Doors and Windows", "Delete Opening"]),
        CommandSpec::new("room.delete", "Delete Room", run_room_delete).menu(&["Architecture", "Rooms and Levels", "Delete", "Delete Room"]),
        CommandSpec::new("roof.delete", "Delete Roof", run_roof_delete).menu(&["Architecture", "Roof and Ceilings", "Roof", "Delete Roof"]),
        CommandSpec::new("stair.delete", "Delete Stair", run_stair_delete).menu(&["Architecture", "Stairs and Railings", "Delete Stair"]),
        CommandSpec::new("railing.delete", "Delete Railing", run_railing_delete).menu(&["Architecture", "Stairs and Railings", "Delete Railing"]),
        CommandSpec::new("plant.delete", "Delete Plant", run_plant_delete).menu(&["Architecture", "Site and Terrain", "Delete Plant"]),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use cadcraft_doc::arch::{arch_handle, handle_json, opening_handle, roof_handle, room_handle, stair_handle, terrain_handle};

    use super::*;

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn arch(s: &Session) -> ArchModel {
        s.doc().unwrap().arch.clone()
    }

    fn rect(s: &mut Session, x: f64, w: f64) {
        run(s, "wall", json!({ "points": [[x, 0], [x + w, 0], [x + w, 8], [x, 8]], "closed": true, "thickness": 0.2, "exterior": true }));
    }

    /// A 10 by 8 house: walls w0-w3, w4 across it with a door, an outlet and a switch, a window in w0.
    fn house() -> Session {
        let mut s = Session::new();
        rect(&mut s, 0.0, 10.0);
        run(&mut s, "wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1 }));
        run(&mut s, "door", json!({ "wall": "w4", "offset": 4.0, "width": 0.9 }));
        run(&mut s, "window", json!({ "wall": "w0", "offset": 2.0, "width": 1.0, "height": 1.2 }));
        run(&mut s, "roomdetect", json!({}));
        run(&mut s, "outlet", json!({ "kind": "duplex", "wall": "w4", "offset": 1.0, "side": "left" }));
        run(&mut s, "roofauto", json!({}));
        s
    }

    #[test]
    fn a_wall_goes_with_what_is_on_it_and_comes_back_with_undo() {
        let mut s = house();
        let was = arch(&s);
        assert_eq!((was.walls.len(), was.openings.len(), was.electrical.len()), (5, 2, 1));
        let r = run(&mut s, "wall.delete", json!({ "id": "w4" }));
        assert_eq!(r, json!({ "deleted": "w4", "openings": ["o0"], "electrical": ["el0"], "backsplashes": [] }));
        let mut now = arch(&s);
        assert_eq!((now.walls.len(), now.openings.len(), now.electrical.len()), (4, 1, 0));
        assert_eq!(now.validate(), Vec::<String>::new());
        assert_eq!(now.roofs, was.roofs, "an inside wall carries no roof");
        run(&mut s, "undo", json!({}));
        assert_eq!(arch(&s), was, "one undo step");
    }

    #[test]
    fn every_kind_of_object_has_a_delete_command() {
        let kinds: Vec<_> = (0..32).filter_map(|n| arch_object(Handle(cadcraft_doc::ARCH_HANDLE_BASE + n * 0x8000))).map(|o| o.kind).collect();
        assert!(kinds.len() > 20, "{kinds:?}");
        for kind in kinds {
            assert!(crate::cmd::find_command(&format!("{kind}.delete")).is_some(), "{kind} can be made but not deleted");
        }
    }

    #[test]
    fn erase_and_the_delete_key_take_every_kind() {
        for key in [false, true] {
            let mut s = house();
            run(&mut s, "post", json!({ "at": [20, 0] }));
            run(&mut s, "plant", json!({ "species": "Colorado Blue Spruce", "at": [20, 5] }));
            run(&mut s, "terrain", json!({ "boundary": [[-20, -20], [40, -20], [40, 40], [-20, 40]] }));
            run(&mut s, "terrain.modify", json!({ "hill": { "center": [30, 30], "height": 1, "radius": 4 } }));
            let line = run(&mut s, "line", json!({ "points": [[30, 0], [31, 0]] }))["handles"][0].as_str().and_then(Handle::parse_hex).unwrap();
            let m = arch(&s);
            let mut hs = vec![line, terrain_handle(None), arch_handle(ArchId(4)), opening_handle(ArchId(0)), opening_handle(ArchId(1))];
            hs.extend([room_handle(m.rooms[0].id), roof_handle(m.roofs[0].id)]);
            hs.extend([cadcraft_doc::arch::post_handle(ArchId(0)), cadcraft_doc::arch::plant_handle(ArchId(0))]);
            let n = if key {
                s.set_selection(hs.clone());
                run(&mut s, "erase.selection", json!({}))
            } else {
                run(&mut s, "erase", json!({ "handles": hs.iter().map(|h| h.hex()).collect::<Vec<_>>() }))
            };
            assert_eq!(n["erased"], hs.len(), "the door counts too, though it went with its wall");
            let mut now = arch(&s);
            assert_eq!((now.walls.len(), now.openings.len(), now.rooms.len(), now.roofs.len()), (4, 0, m.rooms.len() - 1, 0));
            assert!(now.posts.is_empty() && now.plants.is_empty() && now.terrain.is_none());
            assert_eq!(now.validate(), Vec::<String>::new());
            assert!(s.selection().is_empty());
            run(&mut s, "undo", json!({}));
            assert_eq!(arch(&s), m, "one undo step");
        }
    }

    #[test]
    fn erase_takes_the_handles_the_commands_report() {
        let mut s = house();
        let h = handle_json(arch_handle(ArchId(4)));
        assert_eq!(h, "a0000004");
        assert_eq!(run(&mut s, "erase", json!({ "handles": [h] }))["erased"], 1);
        assert!(arch(&s).wall(ArchId(4)).is_none());
    }

    #[test]
    fn an_automatic_roof_follows_whole_outlines_only() {
        let mut s = Session::new();
        rect(&mut s, 0.0, 10.0);
        rect(&mut s, 20.0, 6.0);
        run(&mut s, "roofauto", json!({}));
        let area = |s: &Session| arch(s).roofs.iter().flat_map(|r| r.planes.clone()).map(|p| p.projected_area).sum::<f64>();
        let both = area(&s);
        // One wall of the house: the outline is open, and the roof stays as it was.
        run(&mut s, "wall.delete", json!({ "id": "w1" }));
        assert!((area(&s) - both).abs() < 1e-9);
        run(&mut s, "undo", json!({}));
        // The whole second building: its roof goes, the house's stays.
        run(&mut s, "erase", json!({ "handles": (4..8).map(|n| arch_handle(ArchId(n)).hex()).collect::<Vec<_>>() }));
        assert!(area(&s) > 80.0 && area(&s) < both - 40.0, "{} of {both}", area(&s));
        run(&mut s, "undo", json!({}));
        // With the house's outline open, taking the second building leaves the whole roof alone.
        run(&mut s, "wall.delete", json!({ "id": "w1" }));
        run(&mut s, "erase", json!({ "handles": (4..8).map(|n| arch_handle(ArchId(n)).hex()).collect::<Vec<_>>() }));
        assert!((area(&s) - both).abs() < 1e-9);
        // And with no outside wall left it goes.
        run(&mut s, "erase", json!({ "handles": ([0, 2, 3].map(|n| arch_handle(ArchId(n)).hex())) }));
        assert!(arch(&s).roofs.is_empty());
    }

    #[test]
    fn a_locked_layer_keeps_its_objects_and_oops_brings_nothing_older_back() {
        let mut s = house();
        for (layer, h) in [("E-POWR", cadcraft_doc::arch::electrical_handle(ArchId(0))), ("A-ROOF", roof_handle(ArchId(0)))] {
            s.doc_mut().unwrap().ensure_layer(layer);
            s.doc_mut().unwrap().layer_mut(layer).unwrap().locked = true;
            assert_eq!(run(&mut s, "erase", json!({ "handles": [h.hex()] }))["erased"], 0, "{layer}");
        }
        let line = run(&mut s, "line", json!({ "points": [[30, 0], [31, 0]] }))["handles"][0].clone();
        run(&mut s, "erase", json!({ "handles": [line] }));
        run(&mut s, "erase", json!({ "handles": [arch_handle(ArchId(4)).hex()] }));
        assert_eq!(run(&mut s, "oops", json!({}))["restored"], 0);
    }

    #[test]
    fn a_cabinet_hands_its_backsplash_on_and_the_last_one_takes_it() {
        let mut s = house();
        for offset in [1.0, 1.6] {
            run(&mut s, "cabinet", json!({ "kind": "base", "wall": "w2", "offset": offset, "width": 0.6 }));
        }
        run(&mut s, "backsplash", json!({ "counter": "cb0" }));
        run(&mut s, "cabinet.delete", json!({ "id": "cb0" }));
        assert_eq!(arch(&s).backsplashes[0].counter, Some(cadcraft_doc::arch::CounterRef::Cabinet(ArchId(1))));
        run(&mut s, "cabinet.delete", json!({ "id": "cb1" }));
        assert!(arch(&s).backsplashes.is_empty());
    }

    #[test]
    fn a_stair_takes_its_railings_and_well() {
        let mut s = Session::new();
        rect(&mut s, 0.0, 10.0);
        run(&mut s, "level", json!({ "above": 0 }));
        run(&mut s, "room", json!({ "polygon": [[0.1, 0.1], [9.9, 0.1], [9.9, 7.9], [0.1, 7.9], [0.1, 0.1]], "level": 1 }));
        let was = arch(&s);
        run(&mut s, "stair", json!({ "start": [2, 4], "direction": 0.0, "fromLevel": 0, "toLevel": 1 }));
        assert!(!arch(&s).railings.is_empty() && arch(&s).rooms.len() > was.rooms.len());
        assert_eq!(arch(&s).rooms[0].holes.len(), 1, "the well cuts the floor above");
        s.set_selection(vec![stair_handle(ArchId(0))]);
        run(&mut s, "stair.delete", json!({}));
        let now = arch(&s);
        assert!(now.stairs.is_empty() && now.railings.is_empty());
        assert_eq!(now.rooms, was.rooms);
    }

    #[test]
    fn a_missing_or_locked_object_is_refused_without_an_undo_step() {
        let mut s = house();
        let was = arch(&s);
        for (cmd, id) in [("wall.delete", "w99"), ("wall.delete", "x"), ("opening.delete", "o9"), ("room.delete", "r9"), ("roof.delete", "r9")] {
            assert!(s.execute(cmd, &json!({ "id": id })).is_err(), "{cmd} {id}");
        }
        for cmd in ["wall.delete", "stair.delete", "railing.delete", "plant.delete"] {
            assert!(s.execute(cmd, &json!({})).is_err(), "{cmd} with nothing selected");
        }
        s.doc_mut().unwrap().ensure_layer("A-WALL");
        s.doc_mut().unwrap().layer_mut("A-WALL").unwrap().locked = true;
        assert!(s.execute("wall.delete", &json!({ "id": "w4" })).is_err());
        assert_eq!(run(&mut s, "erase", json!({ "handles": [arch_handle(ArchId(4)).hex()] }))["erased"], 0);
        assert_eq!(arch(&s), was);
    }
}
