//! ROOMDETECT: rebuild the model's rooms from the solved wall poché.
use cadcraft_doc::arch::{MAX_ROOMS, RoomType};
use serde_json::{Value, json};

use crate::cmd::{CommandSpec, Session, bad, bool_or};
use crate::{EngineError, Result};

/// Command specs for the `roomdetect` module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("roomdetect", "Room Detect", run_roomdetect)
            .menu(&["Architecture", "Rooms and Levels", "Room Detect"])
            .alias(&["rd"])
            .params("{level?: name|index, dryRun?: bool}"),
    ]
}

/// Human-readable name for a [`RoomType`].
fn room_type_name(t: RoomType) -> &'static str {
    match t {
        RoomType::Living => "living",
        RoomType::Bedroom => "bedroom",
        RoomType::Kitchen => "kitchen",
        RoomType::Bath => "bath",
        RoomType::Closet => "closet",
        RoomType::Utility => "utility",
        RoomType::Dining => "dining",
        RoomType::Family => "family",
        RoomType::Entry => "entry",
        RoomType::Laundry => "laundry",
        RoomType::Garage => "garage",
        RoomType::Porch => "porch",
        RoomType::Deck => "deck",
        RoomType::OpenBelow => "openBelow",
        RoomType::Other => "other",
    }
}

fn same_ring_vertices(a: &[cadcraft_geom::Vec2], b: &[cadcraft_geom::Vec2]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut used = vec![false; b.len()];
    for p in a {
        let mut match_idx = None;
        for (i, q) in b.iter().enumerate() {
            if used[i] || !p.near(*q, 1e-9) {
                continue;
            }
            match_idx = Some(i);
            break;
        }
        let Some(i) = match_idx else {
            return false;
        };
        used[i] = true;
    }
    true
}

/// Resolve the `level` JSON parameter to an optional level index.
///
/// Returns `Ok(None)` when `v` is absent or `Value::Null` (detect all levels),
/// otherwise an index into `arch.levels`.
fn resolve_level(arch: &cadcraft_doc::arch::ArchModel, v: &Value) -> Result<Option<u32>> {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Ok(n) = trimmed.parse::<u64>() {
                if n < arch.levels.len() as u64 {
                    return Ok(Some(n as u32));
                }
            }
            for (i, l) in arch.levels.iter().enumerate() {
                if l.name == trimmed {
                    return Ok(Some(i as u32));
                }
            }
            Err(bad("roomdetect", format!("unknown level `{s}`")))
        }
        Value::Number(n) => {
            if let Some(int) = n.as_i64() {
                if int >= 0 && int < arch.levels.len() as i64 {
                    return Ok(Some(int as u32));
                }
            }
            Err(bad("roomdetect", "`level` must be a level name or index"))
        }
        Value::Null => Ok(None),
        _ => Err(bad("roomdetect", "`level` must be a level name or index")),
    }
}

/// Build the JSON object for a single detected room.
fn room_json(level: u32, t: RoomType, interior: f64, standard: f64, polygon: &[cadcraft_geom::Vec2]) -> Value {
    json!({
        "level": level,
        "type": room_type_name(t),
        "interiorArea": interior,
        "standardArea": standard,
        "polygon": polygon
            .iter()
            .map(|p| json!([p.x, p.y]))
            .collect::<Vec<_>>()
    })
}

/// Run the `roomdetect` command: detect rooms from the solved poché and replace
/// the existing rooms for the targeted level(s).
fn run_roomdetect(s: &mut Session, p: &Value) -> Result<Value> {
    // Resolve the level filter before any mutation so a bad level leaves the doc untouched.
    let level_filter = resolve_level(&s.doc()?.arch, &p.get("level").cloned().unwrap_or(Value::Null))?;
    let dry = bool_or(p, "dryRun", false);

    if dry {
        // Dry run: read-only. Must not call `doc_mut()` or `touch_arch()`.
        let d = s.doc()?;
        let all = cadcraft_arch::room::detect_rooms(&d.arch);
        let detected: Vec<cadcraft_arch::Room> = match level_filter {
            Some(l) => all.into_iter().filter(|r| r.level == l).collect(),
            None => all,
        };
        let rooms: Vec<Value> = detected
            .iter()
            .map(|r| {
                room_json(r.level, r.room_type, cadcraft_arch::area::interior_area(r), cadcraft_arch::area::standard_area(&d.arch, r), &r.polygon)
            })
            .collect();
        Ok(json!({"rooms": rooms, "count": detected.len()}))
    } else {
        let d = s.doc_mut()?;
        let all = cadcraft_arch::room::detect_rooms(&d.arch);
        let mut detected: Vec<cadcraft_arch::Room> = match level_filter {
            Some(l) => all.into_iter().filter(|r| r.level == l).collect(),
            None => all,
        };

        let kept_open_below: Vec<cadcraft_doc::arch::Room> = d
            .arch
            .rooms
            .iter()
            .filter(|r| match level_filter {
                Some(l) => r.level == l,
                None => true,
            })
            .filter(|r| r.room_type == RoomType::OpenBelow)
            .cloned()
            .collect();
        let kept_ids: std::collections::HashSet<_> = kept_open_below.iter().map(|r| r.id).collect();
        detected.retain(|r| {
            let Some(pt) = cadcraft_arch::label::label_point(&r.polygon, &r.holes) else {
                return true;
            };
            !kept_open_below.iter().any(|o| {
                o.level == r.level
                    && o.room_type == RoomType::OpenBelow
                    && cadcraft_geom::point_in_polygon(&o.polygon, pt)
                    && (cadcraft_arch::poly::ring_area(&r.polygon) - cadcraft_arch::poly::ring_area(&o.polygon)).abs() <= 1e-6
            })
        });

        let old_rooms: Vec<cadcraft_arch::Room> = d
            .arch
            .rooms
            .iter()
            .filter(|r| match level_filter {
                Some(l) => r.level == l,
                None => true,
            })
            .filter(|r| !kept_ids.contains(&r.id))
            .cloned()
            .collect();
        let old_label_points: Vec<(cadcraft_doc::arch::ArchId, u32, cadcraft_geom::Vec2)> = old_rooms
            .iter()
            .filter_map(|o| {
                let p = cadcraft_arch::label::label_point(&o.polygon, &o.holes)?;
                Some((o.id, o.level, p))
            })
            .collect();
        let before = d.arch.rooms.len();
        d.arch.rooms.retain(|r| {
            let on_target = match level_filter {
                Some(l) => r.level == l,
                None => true,
            };
            !on_target || r.room_type == RoomType::OpenBelow
        });
        let replaced = before - d.arch.rooms.len();

        let cap = MAX_ROOMS.saturating_sub(d.arch.rooms.len());
        let truncated = detected.len() > cap;
        detected.truncate(cap);
        let count = detected.len();

        for mut r in detected {
            let mut kept = false;
            // The room that was there stays the same room, with its new outline; when a wall cut it in
            // two, the first part keeps its id and both keep everything else.
            if let Some(pt) = cadcraft_arch::label::label_point(&r.polygon, &r.holes)
                && let Some(o) = old_rooms
                    .iter()
                    .filter(|o| o.level == r.level)
                    .find(|o| cadcraft_geom::point_in_polygon(&o.polygon, pt) && !o.holes.iter().any(|h| cadcraft_geom::point_in_polygon(h, pt)))
            {
                r = cadcraft_arch::Room { polygon: r.polygon, holes: r.holes, interior_area: r.interior_area, ..o.clone() };
                kept = d.arch.room(o.id).is_none();
            }
            if kept {
                d.arch.rooms.push(r);
            } else {
                d.arch.push_room(r);
            }
        }

        for kept in &kept_open_below {
            if let Some(ip) = cadcraft_geom::region::interior_point(&kept.polygon) {
                let target = d.arch.rooms.iter().position(|r| {
                    r.level == kept.level
                        && r.room_type != RoomType::OpenBelow
                        && r.polygon.len() >= 3
                        && cadcraft_geom::point_in_polygon(&r.polygon, ip)
                        && !r.holes.iter().any(|h| h.len() >= 3 && cadcraft_geom::point_in_polygon(h, ip))
                });
                if let Some(host_idx) = target {
                    let host = &mut d.arch.rooms[host_idx];
                    if !host.holes.iter().any(|hole| same_ring_vertices(hole, &kept.polygon)) {
                        host.holes.push(kept.polygon.clone());
                    }
                }
            }
        }

        for tray in d.arch.trays.iter_mut() {
            if d.arch.rooms.iter().any(|r| r.id == tray.room) {
                continue;
            }
            let Some((_, level, pt)) = old_label_points.iter().find(|(old_id, old_level, _)| *old_id == tray.room && *old_level == tray.level) else {
                continue;
            };
            if let Some(room) = d
                .arch
                .rooms
                .iter()
                .filter(|r| r.level == tray.level)
                .find(|r| cadcraft_geom::point_in_polygon(&r.polygon, *pt) && !r.holes.iter().any(|h| cadcraft_geom::point_in_polygon(h, *pt)))
            {
                tray.room = room.id;
            }
        }
        cadcraft_arch::area::refresh_areas(&mut d.arch);
        d.touch_arch();

        let rooms: Vec<Value> = d
            .arch
            .rooms
            .iter()
            .filter(|r| match level_filter {
                Some(l) => r.level == l,
                None => true,
            })
            .map(|r| room_json(r.level, r.room_type, r.interior_area, r.standard_area, &r.polygon))
            .collect();

        Ok(json!({
            "rooms": rooms,
            "count": count,
            "replaced": replaced,
            "truncated": truncated
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    /// Building a 10×8 closed exterior wall must produce at least one room.
    fn build_test_wall(s: &mut Session) {
        let wall_params = json!({
            "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
            "closed": true,
            "thickness": 0.2,
            "exterior": true
        });
        s.execute("wall", &wall_params).expect("wall must succeed");
    }

    #[test]
    fn roomdetect_keeps_a_stair_wells_room_and_hole() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true,
                "level": 0,
            }),
        )
        .unwrap();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute(
            "wall",
            &json!({
                "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]],
                "thickness": 0.2,
                "height": 2.4,
                "exterior": true,
                "level": 1,
            }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("stair", &json!({"start": [2.0, 1.0], "direction": 90.0, "width": 1.0, "fromLevel": 0, "toLevel": 1})).unwrap();
        let well_id = s.doc().unwrap().arch.stairs[0].well_room.unwrap();
        let open_room = s.doc().unwrap().arch.rooms.iter().find(|r| r.id == well_id).unwrap();
        assert_eq!(open_room.room_type, RoomType::OpenBelow);
        let host = s.doc().unwrap().arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
        assert_eq!(host.holes.len(), 1);
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.stairs[0].well_room, Some(well_id));
        assert!(d.arch.rooms.iter().any(|r| r.id == well_id && r.room_type == RoomType::OpenBelow));
        let host = d.arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
        assert_eq!(host.holes.len(), 1);
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.stairs[0].well_room, Some(well_id));
        assert!(d.arch.rooms.iter().any(|r| r.id == well_id && r.room_type == RoomType::OpenBelow));
    }

    #[test]
    fn roomdetect_keeps_a_drawn_open_below_room() {
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]];
        s.execute("wall", &json!({ "points": ring, "level": 0, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": ring, "level": 1, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        s.execute(
            "room",
            &json!({ "points": [[6.0, 5.0], [8.0, 5.0], [8.0, 7.0], [6.0, 7.0], [6.0, 5.0]], "type": "openBelow", "level": "Level 2" }),
        )
        .unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.rooms.iter().filter(|r| r.level == 1 && r.room_type == RoomType::OpenBelow).count() >= 1);
        let host = d.arch.rooms.iter().find(|r| r.level == 1 && r.room_type != RoomType::OpenBelow).unwrap();
        assert!(host.holes.len() >= 1);
    }

    #[test]
    fn roomdetect_drops_a_face_that_is_a_kept_open_below_room() {
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute("wall", &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "level": 1, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let mut open = s.doc().unwrap().arch.rooms[0].clone();
        open.room_type = RoomType::OpenBelow;
        open.name = "well".into();
        let id = s.doc_mut().unwrap().arch.push_room(open);
        let kept = s.doc().unwrap().arch.rooms.iter().find(|r| r.id == id).unwrap().clone();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.rooms.iter().any(|r| r.id == kept.id && r.room_type == RoomType::OpenBelow));
        assert!(
            d.arch
                .rooms
                .iter()
                .filter(|r| r.level == 1 && r.room_type != RoomType::OpenBelow)
                .all(|r| !r.holes.iter().any(|h| same_ring_vertices(h, &kept.polygon)))
        );
    }

    /// Multiple Open Below rooms on the same level are all kept after re-detection.
    #[test]
    fn roomdetect_keeps_multiple_open_below_rooms() {
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]];
        s.execute("wall", &json!({ "points": ring, "level": 0, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": ring, "level": 1, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        s.execute(
            "room",
            &json!({ "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]], "type": "openBelow", "level": "Level 2" }),
        )
        .unwrap();
        s.execute(
            "room",
            &json!({ "points": [[6.0, 5.0], [7.0, 5.0], [7.0, 6.0], [6.0, 6.0], [6.0, 5.0]], "type": "openBelow", "level": "Level 2" }),
        )
        .unwrap();
        let ids: Vec<_> = s.doc().unwrap().arch.rooms.iter().filter(|r| r.level == 1 && r.room_type == RoomType::OpenBelow).map(|r| r.id).collect();
        assert_eq!(ids.len(), 2);
        s.execute("roomdetect", &json!({ "level": 1 })).unwrap();
        let d = s.doc().unwrap();
        let open_below: Vec<_> = d.arch.rooms.iter().filter(|r| r.level == 1 && r.room_type == RoomType::OpenBelow).collect();
        assert_eq!(open_below.len(), 2);
        for id in &ids {
            assert!(open_below.iter().any(|r| r.id == *id));
        }
    }

    /// Re-detecting all levels keeps Open Below rooms on every level.
    #[test]
    fn roomdetect_open_below_all_levels() {
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        s.execute("level", &json!({ "above": 1 })).unwrap();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]];
        for lvl in 0..3 {
            s.execute("wall", &json!({ "points": ring, "level": lvl, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        }
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("room", &json!({ "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]], "type": "openBelow", "level": "1" }))
            .unwrap();
        s.execute("room", &json!({ "points": [[6.0, 5.0], [7.0, 5.0], [7.0, 6.0], [6.0, 6.0], [6.0, 5.0]], "type": "openBelow", "level": "2" }))
            .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        let lvl1_open: Vec<_> = d.arch.rooms.iter().filter(|r| r.level == 1 && r.room_type == RoomType::OpenBelow).collect();
        let lvl2_open: Vec<_> = d.arch.rooms.iter().filter(|r| r.level == 2 && r.room_type == RoomType::OpenBelow).collect();
        assert_eq!(lvl1_open.len(), 1);
        assert_eq!(lvl2_open.len(), 1);
    }

    /// An Open Below room with no host room survives re-detection without crashing.
    #[test]
    fn roomdetect_open_below_no_host_room() {
        let mut s = Session::new();
        s.execute("room", &json!({ "points": [[1.5, 1.5], [2.5, 1.5], [2.5, 2.5], [1.5, 2.5], [1.5, 1.5]], "type": "openBelow" })).unwrap();
        let id = s.doc().unwrap().arch.rooms[0].id;
        s.execute("roomdetect", &json!({ "level": 0 })).unwrap();
        let d = s.doc().unwrap();
        assert!(d.arch.rooms.iter().any(|r| r.id == id && r.room_type == RoomType::OpenBelow));
    }

    /// Re-detecting rooms keeps each room's floor finish; fresh rooms have none.
    #[test]
    fn roomdetect_keeps_each_room_itself() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute("room", &json!({ "id": "r0", "name": "Kitchen", "type": "kitchen", "ceiling": 3.0, "floor": 0.1 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let same = |s: &Session| {
            let r = s.doc().unwrap().arch.rooms[0].clone();
            (r.id, r.name, r.room_type, r.ceiling_height, r.floor_height)
        };
        let want = (cadcraft_doc::ArchId(0), "Kitchen".to_string(), RoomType::Kitchen, Some(3.0), Some(0.1));
        assert_eq!(same(&s), want);
        // A wall across it makes two kitchens; the first keeps the id.
        s.execute("wall", &json!({ "points": [[4.0, 0.0], [4.0, 8.0]], "thickness": 0.1 })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let rooms = &s.doc().unwrap().arch.rooms;
        assert_eq!((rooms.len(), rooms[0].id), (2, cadcraft_doc::ArchId(0)));
        assert_ne!(rooms[1].id, rooms[0].id);
        assert!(rooms.iter().all(|r| r.name == "Kitchen" && r.floor_height == Some(0.1)));
        assert_eq!(s.doc_mut().unwrap().arch.validate(), Vec::<String>::new());
    }

    #[test]
    fn roomdetect_keeps_a_rooms_floor_finish() {
        use cadcraft_doc::arch::Finish;
        let mut s = Session::new();
        build_test_wall(&mut s);
        s.execute("roomdetect", &json!({})).unwrap();
        assert!(!s.doc().unwrap().arch.rooms.is_empty());
        assert!(s.doc().unwrap().arch.rooms.iter().all(|r| r.floor_finish.is_none()));

        for r in s.doc_mut().unwrap().arch.rooms.iter_mut() {
            r.floor_finish = Some(Finish::Wood);
        }
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.rooms.is_empty());
        assert!(d.arch.rooms.iter().all(|r| r.floor_finish == Some(Finish::Wood)));
    }

    /// Re-detecting rooms keeps each room's flat/vaulted ceiling and its finish stack (the
    /// floor-finish rule: from the replaced room holding the new room's label point).
    #[test]
    fn roomdetect_keeps_flat_ceiling_and_stack() {
        use cadcraft_doc::arch::CeilingLayer;
        let mut s = Session::new();
        build_test_wall(&mut s);
        s.execute("roomdetect", &json!({})).unwrap();
        assert!(!s.doc().unwrap().arch.rooms.is_empty());
        assert!(s.doc().unwrap().arch.rooms.iter().all(|r| r.flat_ceiling && r.ceiling_stack.is_empty()));
        let stack = vec![CeilingLayer::new("drywall", Some("drywall"), 0.0127)];
        for r in s.doc_mut().unwrap().arch.rooms.iter_mut() {
            r.flat_ceiling = false;
            r.ceiling_stack = stack.clone();
        }
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.rooms.is_empty());
        assert!(d.arch.rooms.iter().all(|r| !r.flat_ceiling && r.ceiling_stack == stack));
    }

    #[test]
    fn roomdetect_keeps_label_area() {
        use cadcraft_doc::arch::LabelArea;
        let mut s = Session::new();
        build_test_wall(&mut s);
        s.execute("roomdetect", &json!({})).unwrap();
        for r in s.doc_mut().unwrap().arch.rooms.iter_mut() {
            r.label_area = LabelArea::Standard;
        }
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        assert!(!d.arch.rooms.is_empty());
        assert!(d.arch.rooms.iter().all(|r| r.label_area == LabelArea::Standard));
    }

    /// A tray created in the NW room stays bound to the room that still contains
    /// its label point after the room set is rebuilt.
    #[test]
    fn roomdetect_remaps_tray_rooms() {
        let mut s = Session::new();
        let house = [
            json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2, "height": 2.4, "exterior": true}),
            json!({"points": [[0.0, 3.0], [10.0, 3.0]], "thickness": 0.1, "height": 2.4, "type": "interior"}),
            json!({"points": [[6.0, 3.0], [6.0, 8.0]], "thickness": 0.1, "height": 2.4, "type": "interior"}),
        ];
        for cmd in &house {
            s.execute("wall", cmd).unwrap();
        }
        s.execute("roomdetect", &json!({})).unwrap();
        s.execute(
            "roofauto",
            &json!({"pitchRise": 6, "pitchRun": 12, "walls": [{"wall": "w1", "directive": "gable"}, {"wall": "w3", "directive": "gable"}]}),
        )
        .unwrap();

        let nw_room = s
            .doc()
            .unwrap()
            .arch
            .rooms
            .iter()
            .find(|r| {
                let avg_x = r.polygon.iter().map(|p| p.x).sum::<f64>() / (r.polygon.len() as f64);
                let avg_y = r.polygon.iter().map(|p| p.y).sum::<f64>() / (r.polygon.len() as f64);
                avg_x < 5.0 && avg_y > 4.0
            })
            .cloned()
            .unwrap();
        let label_pt = cadcraft_arch::label::label_point(&nw_room.polygon, &nw_room.holes).unwrap();
        s.execute("tray", &json!({"room": cadcraft_doc::arch::room_label(nw_room.id), "inset": 0.6, "depth": 0.3})).unwrap();
        let tray_id = s.execute("arch.inspect", &json!({"trays": true})).unwrap()["trays"].as_array().unwrap()[0]["id"].as_str().unwrap().to_string();

        s.execute("roomdetect", &json!({})).unwrap();

        let trays = s.execute("arch.inspect", &json!({"trays": true})).unwrap();
        let rows = trays["trays"].as_array().unwrap();
        let row = rows.iter().find(|r| r["id"].as_str() == Some(tray_id.as_str())).unwrap();
        let rooms = s.execute("arch.inspect", &json!({"rooms": true})).unwrap();
        let matching_room = rooms["rooms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| {
                let poly = r["polygon"].as_array().unwrap();
                let pts = poly.iter().map(|p| cadcraft_geom::Vec2::new(p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect::<Vec<_>>();
                cadcraft_geom::point_in_polygon(&pts, label_pt)
            })
            .unwrap();
        assert_eq!(row["room"], matching_room["id"]);
        let edit = s.execute("tray.edit", &json!({"id": tray_id, "depth": 0.35})).unwrap();
        assert_eq!(edit["depth"], 0.35);
    }

    /// Two rooms with different finishes: each new room inherits the finish of
    /// the old room whose polygon contains its label point.
    #[test]
    fn roomdetect_keeps_different_finishes_per_room() {
        use cadcraft_doc::arch::Finish;
        let mut s = Session::new();
        // Build a house with two rooms (split by a wall)
        s.execute(
            "wall",
            &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2, "height": 2.4, "exterior": true}),
        )
        .unwrap();
        s.execute("wall", &json!({"points": [[5.0, 0.0], [5.0, 8.0]], "thickness": 0.1, "height": 2.4, "type": "interior"})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 2);

        // Give each room a different finish
        {
            let d = s.doc_mut().unwrap();
            for r in d.arch.rooms.iter_mut() {
                let avg_x = r.polygon.iter().map(|p| p.x).sum::<f64>() / (r.polygon.len() as f64);
                r.floor_finish = if avg_x < 5.0 { Some(Finish::Wood) } else { Some(Finish::Tile) };
            }
        }

        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.arch.rooms.len(), 2);
        for r in &d.arch.rooms {
            let avg_x = r.polygon.iter().map(|p| p.x).sum::<f64>() / (r.polygon.len() as f64);
            let expected = if avg_x < 5.0 { Some(Finish::Wood) } else { Some(Finish::Tile) };
            assert_eq!(r.floor_finish, expected, "room at x={:.1} should have {:?}", avg_x, expected);
        }
    }

    /// When a room splits into two, both new rooms inherit the old room's finish.
    #[test]
    fn roomdetect_inherits_finish_when_room_splits() {
        use cadcraft_doc::arch::Finish;
        let mut s = Session::new();
        // Start with one big room
        s.execute(
            "wall",
            &json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]], "thickness": 0.2, "height": 2.4, "exterior": true}),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().arch.rooms.len(), 1);

        // Set a finish on the single room
        {
            let d = s.doc_mut().unwrap();
            d.arch.rooms[0].floor_finish = Some(Finish::Carpet);
        }

        // Now add a wall that splits the room into two
        s.execute("wall", &json!({"points": [[5.0, 0.0], [5.0, 8.0]], "thickness": 0.1, "height": 2.4, "type": "interior"})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        let d = s.doc().unwrap();
        assert_eq!(d.arch.rooms.len(), 2, "split should produce two rooms");
        for r in &d.arch.rooms {
            assert_eq!(r.floor_finish, Some(Finish::Carpet), "both split rooms should inherit Carpet");
        }
    }

    /// A level-filtered roomdetect must not touch floor finishes on other levels.
    #[test]
    fn roomdetect_level_filter_keeps_finish_on_other_levels() {
        use cadcraft_doc::arch::Finish;
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]];
        s.execute("wall", &json!({ "points": ring, "level": 0, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": ring, "level": 1, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        // Set different finishes on each level
        {
            let d = s.doc_mut().unwrap();
            for r in d.arch.rooms.iter_mut() {
                r.floor_finish = if r.level == 0 { Some(Finish::Wood) } else { Some(Finish::Tile) };
            }
        }

        // Re-detect only level 0
        s.execute("roomdetect", &json!({ "level": 0 })).unwrap();

        let d = s.doc().unwrap();
        for r in &d.arch.rooms {
            let expected = if r.level == 0 { Some(Finish::Wood) } else { Some(Finish::Tile) };
            assert_eq!(r.floor_finish, expected, "level {} room should have {:?}", r.level, expected);
        }
    }

    /// A dry-run roomdetect must not mutate any floor finishes.
    #[test]
    fn roomdetect_dry_run_does_not_mutate_floor_finish() {
        use cadcraft_doc::arch::Finish;
        let mut s = Session::new();
        build_test_wall(&mut s);
        s.execute("roomdetect", &json!({})).unwrap();
        assert!(!s.doc().unwrap().arch.rooms.is_empty());

        // Set finishes
        for r in s.doc_mut().unwrap().arch.rooms.iter_mut() {
            r.floor_finish = Some(Finish::Wood);
        }

        // Dry run must not change anything
        let res = s.execute("roomdetect", &json!({"dryRun": true}));
        assert!(res.is_ok());

        let d = s.doc().unwrap();
        for r in &d.arch.rooms {
            assert_eq!(r.floor_finish, Some(Finish::Wood), "dry run must not change floor finish");
        }
    }

    /// `roomdetect` must be a single undo step: one revision bump, one labelled
    /// undo that restores both the rooms and the revision.
    #[test]
    fn roomdetect_is_one_undo_step() {
        let mut s = Session::new();
        build_test_wall(&mut s);

        let rev = s.doc().unwrap().arch_revision;
        let rooms_before = s.doc().unwrap().arch.rooms.len();

        let res = s.execute("roomdetect", &json!({}));
        assert!(res.is_ok(), "roomdetect on a valid model must succeed: {:?}", res);

        let rooms_after = s.doc().unwrap().arch.rooms.len();
        assert!(rooms_after > rooms_before, "rooms: {} -> {}", rooms_before, rooms_after);
        assert_eq!(s.doc().unwrap().arch_revision, rev + 1, "exactly one revision bump");

        let label = s.undo().unwrap();
        assert_eq!(label, Some("Room Detect".to_string()), "undo label must match the command name");

        assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "undo must restore the room count");
        assert_eq!(s.doc().unwrap().arch_revision, rev, "undo must restore the revision");
    }

    /// `roomdetect` must never panic on hostile or malformed parameters, and a
    /// bad `level` must leave the document state untouched.
    #[test]
    fn roomdetect_never_panics_on_garbage() {
        let garbage =
            [json!({}), json!({"level": "nope"}), json!({"level": 99}), json!({"level": []}), json!({"dryRun": "yes"}), json!({"dryRun": null})];
        for g in &garbage {
            let mut s = Session::new();
            let rev_before = s.doc().unwrap().arch_revision;
            let rooms_before = s.doc().unwrap().arch.rooms.len();

            // The execution must complete without panicking.
            let result = s.execute("roomdetect", g);
            let is_err = result.is_err();

            // On an empty model with no `level` key, must be Ok with count == 0.
            if g == &json!({}) {
                assert!(!is_err, "empty model, no level: expected Ok, got {:?}", result);
                let val = result.unwrap();
                assert_eq!(val["count"], 0, "expected count 0 on empty model");
            }
            // A bad `level` must be Err and must not mutate the document.
            else if g == &json!({"level": "nope"}) || g == &json!({"level": 99}) {
                assert!(is_err, "bad level {:?} must be Err", g);
                assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "rooms must be unchanged after Err");
                assert_eq!(s.doc().unwrap().arch_revision, rev_before, "arch_revision must be unchanged after Err");
            }
        }
    }

    /// `roomdetect` stores non-zero standard areas on the model's rooms.
    #[test]
    fn roomdetect_stores_standard_areas() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let res = s.execute("roomdetect", &json!({}));
        assert!(res.is_ok(), "roomdetect must succeed");
        let d = s.doc().unwrap();
        assert!(d.arch.rooms.len() > 0, "expected at least one room after detection");
        for r in &d.arch.rooms {
            assert!(r.standard_area > 0.0, "stored standard_area should be > 0, got {}", r.standard_area);
        }
        let val = res.unwrap();
        for room in val["rooms"].as_array().expect("rooms array").iter() {
            let standard = room["standardArea"].as_f64().unwrap();
            assert!(standard > 0.0, "reported standardArea should be > 0, got {}", standard);
        }
    }

    /// A dry-run `roomdetect` reports areas without mutating the model.
    #[test]
    fn roomdetect_dry_run_reports_areas_without_mutating() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let rooms_before = s.doc().unwrap().arch.rooms.len();
        let rev_before = s.doc().unwrap().arch_revision;
        let res = s.execute("roomdetect", &json!({"dryRun": true}));
        assert!(res.is_ok(), "dry-run roomdetect must succeed");
        assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "dry run must not add rooms");
        assert_eq!(s.doc().unwrap().arch_revision, rev_before, "dry run must not bump revision");
        let val = res.unwrap();
        for room in val["rooms"].as_array().expect("rooms array").iter() {
            let standard = room["standardArea"].as_f64().unwrap();
            assert!(standard > 0.0, "dry-run standardArea should be > 0, got {}", standard);
        }
    }

    /// Temporary diagnostic: prints rooms + holes + floor-mesh vertex counts.
    #[test]
    fn diag_loop_rooms_and_holes() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("wall", &json!({"points": [[0.0,3.0],[10.0,3.0]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[6.0,3.0],[6.0,8.0]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[2.5,1.0],[3.5,1.0],[3.5,2.0],[2.5,2.0],[2.5,1.0]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let d = s.doc().unwrap();
        eprintln!("rooms after roomdetect: {}", d.arch.rooms.len());
        for r in &d.arch.rooms {
            eprintln!("  room {:?} area={:.3} holes={} poly_verts={}", r.id, r.interior_area, r.holes.len(), r.polygon.len());
            eprintln!("    polygon: {:?}", r.polygon.iter().map(|p| (format!("{:.3}", p.x), format!("{:.3}", p.y))).collect::<Vec<_>>());
            for (i, h) in r.holes.iter().enumerate() {
                eprintln!("    hole[{}]: {:?}", i, h.iter().map(|p| (format!("{:.3}", p.x), format!("{:.3}", p.y))).collect::<Vec<_>>());
            }
        }
        // Build 3D and inspect floor mesh for room 0
        let scene = cadcraft_arch3d::build(&d.arch);
        for mesh in &scene.meshes {
            if mesh.material == "floor" {
                let in_loop = cadcraft_arch3d::probe::probe_mesh(mesh, cadcraft_geom::Vec3::new(3.0, 1.5, -0.15));
                let in_south = cadcraft_arch3d::probe::probe_mesh(mesh, cadcraft_geom::Vec3::new(1.0, 1.0, -0.15));
                eprintln!(
                    "  floor mesh obj={:?} verts={} tris={} probe(3,1.5)={} probe(1,1)={}",
                    mesh.object,
                    mesh.positions.len(),
                    mesh.indices.len() / 3,
                    in_loop,
                    in_south
                );
            }
        }
        // Not an assert — just diagnostics. Always "pass".
    }

    /// Regression (acceptance check 05 phase-3 block b3): a closed interior loop
    /// must yield its own room and its own floor slab, distinct from the surrounding
    /// south room's floor slab.
    ///
    /// Setup: 10×8 exterior, a horizontal split at y=3, a vertical split at x=6
    /// (south room = 0..10 × 0..3), plus a 1×1 closed loop at (2.5..3.5, 1..2).
    /// After `roomdetect` + `build3d`, two probe points — one inside the loop
    /// interior, one in the open south room — must each hit a floor slab but must
    /// hit *different* slabs (different `id` values).
    #[test]
    fn loop_room_slabs_have_distinct_owners() {
        let mut s = Session::new();
        // Phase-1 house: closed 10x8 exterior (0.2) plus two interior walls (0.1).
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("wall", &json!({"points": [[0.0,3.0],[10.0,3.0]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[6.0,3.0],[6.0,8.0]], "thickness": 0.1})).unwrap();
        // A closed 0.1 m loop inside the south room (centre lines 2.5..3.5 x 1.0..2.0).
        s.execute("wall", &json!({"points": [[2.5,1.0],[3.5,1.0],[3.5,2.0],[2.5,2.0],[2.5,1.0]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        let r = s.execute("build3d", &json!({"probe": [[3.0,1.5,-0.15],[1.0,1.0,-0.15]]})).unwrap();
        let probe = r["probe"].as_array().expect("probe array");
        assert_eq!(probe.len(), 2);
        let p0 = &probe[0];
        let p1 = &probe[1];
        assert!(p0.is_object() && p0["part"] == "floor", "inner-room probe should hit a floor: {p0:?}");
        assert!(p1.is_object() && p1["part"] == "floor", "south-room probe should hit a floor: {p1:?}");
        assert_ne!(p0["id"], p1["id"], "the loop interior and the south room must own different floor slabs: {probe:?}");
    }

    /// The slab hole is the loop wall's outer footprint (2.45..3.55 x 0.95..2.05).
    /// Probe points just outside the loop wall's outer faces must hit the south
    /// room's floor slab, not the inner room's.
    #[test]
    fn probe_at_hole_boundary_returns_floor() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("wall", &json!({"points": [[0.0,3.0],[10.0,3.0]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[6.0,3.0],[6.0,8.0]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[2.5,1.0],[3.5,1.0],[3.5,2.0],[2.5,2.0],[2.5,1.0]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        // Reference: open south room floor slab id.
        let ref_r = s.execute("build3d", &json!({"probe": [[1.0,1.0,-0.15]]})).unwrap();
        let ref_probe = ref_r["probe"].as_array().expect("probe array");
        let south_id = ref_probe[0]["id"].clone();

        // Points just outside the loop wall's outer faces (0.05 m clearance).
        let r = s.execute("build3d", &json!({"probe": [[2.40,1.5,-0.15],[3.60,1.5,-0.15],[3.0,0.90,-0.15],[3.0,2.10,-0.15]]})).unwrap();
        let probe = r["probe"].as_array().expect("probe array");
        assert_eq!(probe.len(), 4);
        for (i, p) in probe.iter().enumerate() {
            assert!(p.is_object() && p["part"] == "floor", "boundary probe {i} should hit a floor: {p:?}");
            assert_eq!(p["id"], south_id, "boundary probe {i} must hit the south room slab: {p:?} vs {south_id:?}");
        }
    }

    /// A probe inside a wall must return the wall, not the floor slab beneath.
    #[test]
    fn probe_inside_wall_returns_wall_not_floor() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        // Mid-height probe inside the left exterior wall (x=0.1, wall spans 0..0.2).
        let r = s.execute("build3d", &json!({"probe": [[0.1,4.0,1.0]]})).unwrap();
        let probe = r["probe"].as_array().expect("probe array");
        assert_eq!(probe.len(), 1);
        let p = &probe[0];
        assert!(p.is_object() && p["part"] == "wall", "probe inside wall should hit a wall: {p:?}");

        // Probe at floor level inside the same wall should still hit the wall.
        let r2 = s.execute("build3d", &json!({"probe": [[0.1,4.0,0.1]]})).unwrap();
        let probe2 = r2["probe"].as_array().expect("probe array");
        let p2 = &probe2[0];
        assert!(p2.is_object() && p2["part"] == "wall", "floor-level probe inside wall should hit a wall: {p2:?}");
    }

    /// A probe outside the house footprint must return null (no hit).
    #[test]
    fn probe_outside_house_returns_null() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        let r = s.execute("build3d", &json!({"probe": [[15.0,4.0,0.0],[-5.0,4.0,0.0],[5.0,12.0,0.0]]})).unwrap();
        let probe = r["probe"].as_array().expect("probe array");
        assert_eq!(probe.len(), 3);
        for (i, p) in probe.iter().enumerate() {
            assert!(p.is_null(), "outside probe {i} should be null: {p:?}");
        }
    }

    /// Two separate loops in the south room must each become their own room with
    /// their own floor slab, all distinct from the surrounding south room slab.
    #[test]
    fn two_loops_produce_three_distinct_floor_slabs() {
        let mut s = Session::new();
        s.execute(
            "wall",
            &json!({"points": [[0.0,0.0],[10.0,0.0],[10.0,8.0],[0.0,8.0],[0.0,0.0]], "thickness": 0.2, "height": 2.7, "exterior": true}),
        )
        .unwrap();
        s.execute("wall", &json!({"points": [[0.0,3.0],[10.0,3.0]], "thickness": 0.1})).unwrap();
        // Two 1x1 loops in the south room.
        s.execute("wall", &json!({"points": [[1.5,0.5],[2.5,0.5],[2.5,1.5],[1.5,1.5],[1.5,0.5]], "thickness": 0.1})).unwrap();
        s.execute("wall", &json!({"points": [[7.5,0.5],[8.5,0.5],[8.5,1.5],[7.5,1.5],[7.5,0.5]], "thickness": 0.1})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();

        // Probe: inside loop 1, inside loop 2, open south room.
        let r = s.execute("build3d", &json!({"probe": [[2.0,1.0,-0.15],[8.0,1.0,-0.15],[5.0,1.0,-0.15]]})).unwrap();
        let probe = r["probe"].as_array().expect("probe array");
        assert_eq!(probe.len(), 3);
        for p in probe.iter() {
            assert!(p.is_object() && p["part"] == "floor", "probe should hit a floor: {p:?}");
        }
        assert_ne!(probe[0]["id"], probe[1]["id"], "the two loops must own different slabs: {probe:?}");
        assert_ne!(probe[0]["id"], probe[2]["id"], "loop 1 and south room must differ: {probe:?}");
        assert_ne!(probe[1]["id"], probe[2]["id"], "loop 2 and south room must differ: {probe:?}");
    }

    /// Resolving `level` by integer index must detect rooms only on that level.
    #[test]
    fn roomdetect_level_by_index() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let res = s.execute("roomdetect", &json!({"level": 0}));
        assert!(res.is_ok(), "roomdetect by level index must succeed: {:?}", res);
        let val = res.unwrap();
        assert!(val["count"].as_u64().unwrap() > 0, "must detect at least one room");
    }

    /// Resolving `level` by a string that parses as an index must work.
    #[test]
    fn roomdetect_level_string_index() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let res = s.execute("roomdetect", &json!({"level": "0"}));
        assert!(res.is_ok(), "roomdetect by string index must succeed: {:?}", res);
        let val = res.unwrap();
        assert!(val["count"].as_u64().unwrap() > 0, "must detect at least one room");
    }

    /// A negative level index must be rejected with an error.
    #[test]
    fn roomdetect_negative_level_errors() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let rev_before = s.doc().unwrap().arch_revision;
        let rooms_before = s.doc().unwrap().arch.rooms.len();
        let res = s.execute("roomdetect", &json!({"level": -1}));
        assert!(res.is_err(), "negative level index must be an error: {:?}", res);
        assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "rooms must be unchanged after Err");
        assert_eq!(s.doc().unwrap().arch_revision, rev_before, "arch_revision must be unchanged after Err");
    }

    /// A non-integer level number must be rejected with an error.
    #[test]
    fn roomdetect_non_integer_level_errors() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let rev_before = s.doc().unwrap().arch_revision;
        let rooms_before = s.doc().unwrap().arch.rooms.len();
        let res = s.execute("roomdetect", &json!({"level": 1.5}));
        assert!(res.is_err(), "non-integer level number must be an error: {:?}", res);
        assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "rooms must be unchanged after Err");
        assert_eq!(s.doc().unwrap().arch_revision, rev_before, "arch_revision must be unchanged after Err");
    }

    /// Dry run with a level filter must not mutate the model and must report rooms.
    #[test]
    fn roomdetect_dry_run_with_level() {
        let mut s = Session::new();
        build_test_wall(&mut s);
        let rooms_before = s.doc().unwrap().arch.rooms.len();
        let rev_before = s.doc().unwrap().arch_revision;
        let res = s.execute("roomdetect", &json!({"level": 0, "dryRun": true}));
        assert!(res.is_ok(), "dry-run roomdetect with level must succeed: {:?}", res);
        assert_eq!(s.doc().unwrap().arch.rooms.len(), rooms_before, "dry run must not add rooms");
        assert_eq!(s.doc().unwrap().arch_revision, rev_before, "dry run must not bump revision");
        let val = res.unwrap();
        assert!(val["count"].as_u64().unwrap() > 0, "must detect at least one room");
    }

    /// A level-filtered roomdetect must not touch label_area on other levels.
    #[test]
    fn roomdetect_level_filter_keeps_label_area_on_other_levels() {
        use cadcraft_doc::arch::LabelArea;
        let mut s = Session::new();
        s.execute("level", &json!({ "above": 0 })).unwrap();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0], [0.0, 0.0]];
        s.execute("wall", &json!({ "points": ring, "level": 0, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("wall", &json!({ "points": ring, "level": 1, "thickness": 0.2, "height": 2.4, "exterior": true })).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        // Set label_area to Standard on level 1 only
        for r in s.doc_mut().unwrap().arch.rooms.iter_mut() {
            if r.level == 1 {
                r.label_area = LabelArea::Standard;
            }
        }
        // Re-detect only level 0
        s.execute("roomdetect", &json!({ "level": 0 })).unwrap();
        let d = s.doc().unwrap();
        for r in &d.arch.rooms {
            let expected = if r.level == 1 { LabelArea::Standard } else { LabelArea::Interior };
            assert_eq!(r.label_area, expected, "level {} room should have {:?}", r.level, expected);
        }
    }
}
