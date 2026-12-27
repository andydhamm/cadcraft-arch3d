//! The phase-17 rows of `arch.inspect`: stair, railing, room and opening detail fields.
//!
//! [`inspect_details`] walks the rows `run_inspect` already built, zipped with the model in model
//! order, and adds the phase-17 keys. Read-only.

use cadcraft_arch::railing::{built_path, post_points};
use cadcraft_arch3d::openings::glass_plane;
use cadcraft_doc::arch::{ArchModel, RailingHost, RoomType, room_label, stair_label};
use cadcraft_geom::Vec2;
use serde_json::{Map as JsonMap, Value, json};

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

fn positive_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { fallback }
}

/// One row per glass pane the 3D builder glazes, from [`opening_parts::panes`]: a sash window
/// reports one row per sash pane and a glazed door one, so the row list is the pane list.
fn pane_rows(model: &ArchModel, o: &cadcraft_doc::Opening) -> Vec<Value> {
    cadcraft_arch3d::opening_parts::panes(model, o)
        .iter()
        .map(|p| {
            json!({
                "center": [
                    finite_or(p.centre[0], 0.0),
                    finite_or(p.centre[1], 0.0),
                    finite_or(p.centre[2], 0.0)
                ],
                "normal": [finite_or(p.normal[0], 0.0), finite_or(p.normal[1], 1.0), 0.0],
                "width": positive_or(p.width, 0.05),
                "height": positive_or(p.height, 0.05),
            })
        })
        .collect()
}

/// One row per leaf solid [`opening_parts::leaf_boxes`] reads from the same leaf parts the mesh
/// builder extrudes, so a four-leaf bifold reports four boxes and each centre probes `leaf`.
fn leaf_box_rows(model: &ArchModel, o: &cadcraft_doc::Opening) -> Vec<Value> {
    cadcraft_arch3d::opening_parts::leaf_boxes(model, o)
        .iter()
        .map(|b| {
            json!({
                "center": [
                    finite_or(b.centre[0], 0.0),
                    finite_or(b.centre[1], 0.0),
                    finite_or(b.centre[2], 0.0)
                ],
                "normal": [finite_or(b.normal[0], 0.0), finite_or(b.normal[1], 1.0), 0.0],
                "width": positive_or(b.width, 0.05),
                "height": positive_or(b.height, 0.05),
                "thickness": positive_or(b.thickness, 0.01),
            })
        })
        .collect()
}

/// What an L or U stair adds to its row: `turn`, `risersToLanding` (risers before the landing), `landings`
/// (outline, walking surface and underside) and `flights` (foot, direction in degrees, elevation of
/// the foot, risers, treads, run and rise), lowest first.
fn landing_fields(model: &ArchModel, s: &cadcraft_doc::arch::Stair, obj: &mut JsonMap<String, Value>) {
    let Some(parts) = cadcraft_arch::stair_layout::stair_parts(model, s).filter(|p| p.turns()) else { return };
    let points = |ring: Vec<Vec2>| ring.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>();
    let flight = |f: &cadcraft_arch::stair_geom::Flight| {
        let l = &f.line;
        json!({
            "start": [l.origin.x, l.origin.y], "direction": l.dir.angle().to_degrees(), "elevation": l.base,
            "risers": l.treads + 1, "treads": l.treads, "run": l.run, "rise": l.rise,
        })
    };
    let landings: Vec<Value> =
        parts.landings.iter().map(|l| json!({ "polygon": points(l.ring()), "elevation": l.top, "underside": l.bottom() })).collect();
    obj.insert("turn".to_string(), json!(s.turn.name()));
    obj.insert("risersToLanding".to_string(), json!(cadcraft_arch::stair_layout::risers_before_landing(s)));
    obj.insert("landings".to_string(), Value::Array(landings));
    obj.insert("flights".to_string(), parts.flights.iter().map(flight).collect());
}

/// Add the phase-17 fields to the `stairs`, `railings`, `rooms` and `openings` rows in `out`.
pub(crate) fn inspect_details(model: &ArchModel, out: &mut JsonMap<String, Value>) {
    if let Some(Value::Array(rows)) = out.get_mut("stairs") {
        for (row, s) in rows.iter_mut().zip(model.stairs.iter()) {
            let Value::Object(obj) = row else { continue };
            obj.insert("openRisers".to_string(), json!(s.open_risers));
            obj.insert("stringers".to_string(), json!(s.stringers.name()));
            obj.insert("undersideDepth".to_string(), json!(s.underside));
            obj.insert("railLeft".to_string(), json!(s.rail_left.name()));
            obj.insert("railRight".to_string(), json!(s.rail_right.name()));
            obj.insert("planCutHeight".to_string(), json!(s.plan_cut));
            landing_fields(model, s, obj);
            // Only a curved flight carries `arc`: radius and sweep are signed, positive to the left.
            if s.turn_radius != 0.0 && s.turn_radius.is_finite() {
                let c = s.start + Vec2::from_angle(s.direction).perp() * s.turn_radius;
                let inner = s.tread_depth * (1.0 - s.width / 2.0 / s.turn_radius.abs());
                obj.insert(
                    "arc".to_string(),
                    json!({ "radius": s.turn_radius, "sweep": (s.run / s.turn_radius).to_degrees(), "center": [c.x, c.y], "innerGoing": inner }),
                );
            }
        }
    }
    if let Some(Value::Array(rows)) = out.get_mut("railings") {
        for (row, r) in rows.iter_mut().zip(model.railings.iter()) {
            let Value::Object(obj) = row else { continue };
            let posts: Vec<Value> = post_points(&built_path(&r.path, r.inset), r.post_spacing).iter().map(|p| json!([p.x, p.y])).collect();
            let follows = r.follows.map(|id| if r.host == RailingHost::Deck { room_label(id) } else { stair_label(id) });
            let host = r.follows.map(|_| r.host.name());
            let base_elevation = match r.host {
                RailingHost::Deck => r.follows.and_then(|id| model.room(id)).and_then(|room| {
                    let level_z = model.level(room.level).map_or(0.0, |lvl| lvl.elevation);
                    room.deck_height.map(|d| level_z + d)
                }),
                _ => model.level(r.level).map(|lvl| lvl.elevation + cadcraft_arch::floor::offset_beside(model, r.level, &r.path)),
            };
            obj.insert("postSpacing".to_string(), json!(r.post_spacing));
            obj.insert("inset".to_string(), json!(r.inset));
            obj.insert("host".to_string(), json!(host));
            obj.insert("baseElevation".to_string(), json!(base_elevation));
            obj.insert("auto".to_string(), json!(r.auto));
            obj.insert("posts".to_string(), Value::Array(posts));
            obj.insert("follows".to_string(), json!(follows));
        }
    }
    if let Some(Value::Array(rows)) = out.get_mut("rooms") {
        for (row, r) in rows.iter_mut().zip(model.rooms.iter()) {
            let Value::Object(obj) = row else { continue };
            if r.room_type != RoomType::Deck {
                continue;
            }
            let rails: Vec<&str> = r.deck_rails.iter().map(|s| s.name()).collect();
            obj.insert("boardDirection".to_string(), json!(r.deck_boards));
            obj.insert("rails".to_string(), json!(rails));
        }
    }
    if let Some(Value::Array(rows)) = out.get_mut("openings") {
        for (row, o) in rows.iter_mut().zip(model.openings.iter()) {
            let Value::Object(obj) = row else { continue };
            let grille = o.grille.map(|g| json!({"across": g.across, "down": g.down, "part": if g.top_only { "top" } else { "whole" }}));
            let glass = glass_plane(model, o);
            obj.insert("topShape".to_string(), json!(o.top.name()));
            obj.insert("topRise".to_string(), json!(o.top_rise));
            obj.insert("roofOffset".to_string(), json!(o.roof_offset));
            obj.insert("grille".to_string(), json!(grille));
            obj.insert("sillSides".to_string(), json!(o.sill_sides.name()));
            obj.insert("casingSides".to_string(), json!(o.casing_sides.name()));
            obj.insert("glassCenter".to_string(), json!(glass.map(|g| [g.centre.x, g.centre.y, g.centre.z])));
            obj.insert("glassNormal".to_string(), json!(glass.map(|g| [g.normal.x, g.normal.y])));
            obj.insert("panes".to_string(), Value::Array(pane_rows(model, o)));
            obj.insert("leafBoxes".to_string(), Value::Array(leaf_box_rows(model, o)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchId;
    use cadcraft_doc::arch::{Opening, OpeningKind, Railing, RailingHost, RailingStyle, Room, RoomType, Stair, Wall};
    use serde_json::json;

    fn make_out(stairs: bool, railings: bool, rooms: bool, openings: bool) -> JsonMap<String, Value> {
        let mut out = JsonMap::new();
        if stairs {
            out.insert("stairs".to_string(), Value::Array(vec![json!({"id": "s0"})]));
        }
        if railings {
            out.insert("railings".to_string(), Value::Array(vec![json!({"id": "ra0"})]));
        }
        if rooms {
            out.insert("rooms".to_string(), Value::Array(vec![json!({"id": "r0"})]));
        }
        if openings {
            out.insert("openings".to_string(), Value::Array(vec![json!({"id": "o0"})]));
        }
        out
    }

    #[test]
    fn inspect_details_empty_rows_no_crash() {
        let mut model = ArchModel::default();
        let mut out = JsonMap::new();
        out.insert("stairs".to_string(), Value::Array(vec![]));
        out.insert("railings".to_string(), Value::Array(vec![]));
        out.insert("rooms".to_string(), Value::Array(vec![]));
        out.insert("openings".to_string(), Value::Array(vec![]));
        inspect_details(&model, &mut out);
        assert_eq!(out["stairs"], json!([]));
        assert_eq!(out["railings"], json!([]));
        assert_eq!(out["rooms"], json!([]));
        assert_eq!(out["openings"], json!([]));
    }

    #[test]
    fn inspect_details_stair_defaults() {
        let mut model = ArchModel::default();
        model.push_stair(Stair {
            start: Vec2::new(0.0, 0.0),
            direction: 0.0,
            width: 1.0,
            from_level: 0,
            to_level: 1,
            rise: 2.7,
            risers: 16,
            riser_height: 0.16875,
            tread_depth: 0.254,
            treads: 15,
            run: 3.81,
            ..Stair::default()
        });
        let mut out = make_out(true, false, false, false);
        inspect_details(&model, &mut out);
        let s = &out["stairs"][0];
        assert_eq!(s["openRisers"], false);
        assert_eq!(s["stringers"], "two");
        assert_eq!(s["undersideDepth"], 0.3);
        assert_eq!(s["railLeft"], "auto");
        assert_eq!(s["railRight"], "auto");
        assert_eq!(s["planCutHeight"], 1.2);
    }

    #[test]
    fn inspect_details_railing_follows_none_host_null() {
        let mut model = ArchModel::default();
        model.push_railing(Railing {
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0)],
            level: 0,
            height: 0.914,
            style: RailingStyle::Balusters,
            thickness: 0.05,
            baluster_gap: 0.099,
            follows: None,
            ..Railing::default()
        });
        let mut out = make_out(false, true, false, false);
        inspect_details(&model, &mut out);
        let r = &out["railings"][0];
        assert!(r["host"].is_null(), "host should be null when follows is None");
        assert!(r["follows"].is_null());
        assert_eq!(r["auto"], false);
        assert_eq!(r["postSpacing"], 1.8);
        assert_eq!(r["inset"], 0.0);
        assert!(r["posts"].is_array());
    }

    #[test]
    fn inspect_details_deck_railing_host_is_room_label() {
        let mut model = ArchModel::default();
        model.push_room(Room {
            name: "Deck".into(),
            room_type: RoomType::Deck,
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            deck_height: Some(0.9),
            ..Room::default()
        });
        model.push_railing(Railing {
            path: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0)],
            level: 0,
            height: 0.914,
            style: RailingStyle::Balusters,
            thickness: 0.05,
            baluster_gap: 0.099,
            follows: Some(ArchId(0)),
            host: RailingHost::Deck,
            ..Railing::default()
        });
        let mut out = make_out(false, true, false, false);
        inspect_details(&model, &mut out);
        let r = &out["railings"][0];
        assert_eq!(r["host"], "deck");
        assert_eq!(r["follows"], "r0", "deck railing follows should be the room label");
    }

    #[test]
    fn inspect_details_opening_without_glass_has_null_glass_fields() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        model.push_opening(Opening::new(wid, 3.0, 0.9, 2.1, OpeningKind::Door));
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let o = &out["openings"][0];
        assert!(o["glassCenter"].is_null(), "door has no glass");
        assert!(o["glassNormal"].is_null());
        assert_eq!(o["topShape"], "square");
        assert_eq!(o["topRise"], 0.0);
        assert_eq!(o["roofOffset"], 0.15);
        assert!(o["grille"].is_null());
        assert_eq!(o["sillSides"], "right");
        assert_eq!(o["casingSides"], "right");
    }

    #[test]
    fn inspect_details_window_has_glass_fields() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        model.push_opening(Opening::new(wid, 4.0, 1.0, 1.5, OpeningKind::Window));
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let o = &out["openings"][0];
        assert!(o["glassCenter"].is_array(), "window should have glassCenter");
        assert!(o["glassNormal"].is_array());
        assert_eq!(o["glassCenter"].as_array().unwrap().len(), 3);
        assert_eq!(o["glassNormal"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn inspect_details_room_non_deck_gets_no_board_or_rail_keys() {
        let mut model = ArchModel::default();
        model.push_room(Room {
            name: "Living".into(),
            room_type: RoomType::Living,
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            ..Room::default()
        });
        let mut out = make_out(false, false, true, false);
        inspect_details(&model, &mut out);
        let r = &out["rooms"][0];
        assert!(r.get("boardDirection").is_none(), "non-deck room should not have boards key");
        assert!(r.get("rails").is_none(), "non-deck room should not have rails key");
    }

    #[test]
    fn inspect_details_deck_room_gets_boards_and_rails() {
        let mut model = ArchModel::default();
        model.push_room(Room {
            name: "Deck".into(),
            room_type: RoomType::Deck,
            level: 0,
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            deck_height: Some(0.9),
            deck_boards: Some(90.0),
            ..Room::default()
        });
        let mut out = make_out(false, false, true, false);
        inspect_details(&model, &mut out);
        let r = &out["rooms"][0];
        assert_eq!(r["boardDirection"], 90.0);
        assert_eq!(r["rails"], json!([]));
    }

    /// `arch.inspect` reads the pane and leaf lists from the same builders the 3D scene is built from,
    /// so a four-leaf bifold reports four leaf boxes and not one box over the whole door.
    #[test]
    fn inspect_reports_four_leaf_boxes_for_a_four_leaf_bifold() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let mut o = Opening::new(wid, 5.0, 1.8, 2.1, OpeningKind::Door);
        o.style = "bifold".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaves = 4;
            dt.leaves_set = true;
            o.door_type = Some(dt);
        }
        model.push_opening(o);
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let boxes = out["openings"][0]["leafBoxes"].as_array().map_or(Vec::new(), |a| a.to_vec());
        assert_eq!(boxes.len(), 4, "a four-leaf bifold reports four leaf boxes");
        for b in &boxes {
            assert_eq!(b["center"].as_array().map_or(0, |c| c.len()), 3);
            assert!(b["width"].as_f64().is_some_and(|w| w > 0.0), "a leaf box has a real width");
            assert!(b["thickness"].as_f64().is_some_and(|t| t > 0.0), "a leaf box has a real thickness");
        }
    }

    /// A double-hung window carries two sashes, so its row reports two panes, each on its own track.
    #[test]
    fn inspect_reports_two_panes_for_a_double_hung_window() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let o = Opening {
            kind: OpeningKind::Window,
            style: "double-hung".to_string(),
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            frame_width: 0.05,
            frame_depth: 0.1,
            ..Opening::new(wid, 4.0, 1.2, 1.5, OpeningKind::Window)
        };
        model.push_opening(o);
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let panes = out["openings"][0]["panes"].as_array().map_or(Vec::new(), |a| a.to_vec());
        assert_eq!(panes.len(), 2, "a double-hung window reports two panes");
        assert!(panes[0]["center"] != panes[1]["center"], "the two sashes are not on one plane");
    }

    /// The rows `arch.inspect` reports are the pane list `cadcraft_arch3d::opening_parts` answers, key
    /// for key and in order: one row per pane the builder glazes, reading that pane's own numbers
    /// rather than the opening's whole width and height.
    #[test]
    fn inspect_pane_rows_mirror_the_pane_list_the_builder_reports() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let o = Opening {
            kind: OpeningKind::Window,
            style: "double-hung".to_string(),
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            frame_width: 0.05,
            frame_depth: 0.1,
            ..Opening::new(wid, 4.0, 1.2, 1.5, OpeningKind::Window)
        };
        model.push_opening(o.clone());
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let rows = out["openings"][0]["panes"].as_array().map_or(Vec::new(), |a| a.to_vec());
        let listed = cadcraft_arch3d::opening_parts::panes(&model, &o);
        assert!(!rows.is_empty(), "a double-hung window glazes its panes");
        assert_eq!(rows.len(), listed.len(), "one row per pane the builder reports");
        for (row, p) in rows.iter().zip(&listed) {
            let centre = row["center"].as_array().map_or(Vec::new(), |a| a.to_vec());
            assert_eq!(centre.len(), 3, "a pane row names a three part centre");
            for (v, want) in centre.iter().zip(p.centre) {
                let got = v.as_f64().map_or(f64::NAN, |v| v);
                assert!((got - want).abs() < 1e-9, "pane centre {got} against the reported {}", want);
            }
            assert_eq!(row["width"].as_f64(), Some(p.width), "the row reads the pane's width");
            assert_eq!(row["height"].as_f64(), Some(p.height), "the row reads the pane's height");
            let normal = row["normal"].as_array().map_or(Vec::new(), |a| a.to_vec());
            assert_eq!(normal.len(), 3, "a pane row names a three part normal");
            assert_eq!(normal[2].as_f64(), Some(0.0), "a pane normal has no vertical part");
        }
    }

    /// `arch.inspect` reports two empty lists for an opening whose numbers are garbage and keeps the
    /// rest of its row: an opening is never dropped from the rows because a pane cannot be read from
    /// it, and no row carries a poisoned number.
    #[test]
    fn inspect_reports_empty_lists_for_a_hostile_opening() {
        for hostile in [f64::NAN, f64::INFINITY, 0.0] {
            let mut model = ArchModel::default();
            let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
            let o = Opening {
                width: hostile,
                kind: OpeningKind::Window,
                style: "fixed".to_string(),
                ..Opening::new(wid, 3.0, 1.2, 1.5, OpeningKind::Window)
            };
            model.push_opening(o);
            let mut out = make_out(false, false, false, true);
            inspect_details(&model, &mut out);
            let row = &out["openings"][0];
            let panes = row["panes"].as_array().map_or(Vec::new(), |a| a.to_vec());
            let leaves = row["leafBoxes"].as_array().map_or(Vec::new(), |a| a.to_vec());
            assert!(panes.is_empty(), "the panes of a hostile opening are empty: {row}");
            assert!(leaves.is_empty(), "a window has no leaf boxes: {row}");
            assert!(row.get("glassCenter").is_some(), "the row keeps its other keys: {row}");
            assert!(row.get("topShape").is_some(), "the row keeps its other keys: {row}");
        }
    }

    /// A four-leaf slider reports four leaf boxes with a thickness each, the rows being the boxes
    /// `cadcraft_arch3d::opening_parts` lists, and its pane row is the one pane it glazes.
    #[test]
    fn inspect_reports_leaf_rows_for_a_multi_leaf_door() {
        let mut model = ArchModel::default();
        let wid = model.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.7, ..Wall::default() });
        let mut o = Opening::new(wid, 5.0, 1.8, 2.1, OpeningKind::Door);
        o.style = "sliding".to_string();
        if let Some(mut dt) = o.door_type() {
            dt.leaves = 4;
            dt.leaves_set = true;
            o.door_type = Some(dt);
        }
        model.push_opening(o.clone());
        let mut out = make_out(false, false, false, true);
        inspect_details(&model, &mut out);
        let row = &out["openings"][0];
        let boxes = row["leafBoxes"].as_array().map_or(Vec::new(), |a| a.to_vec());
        let listed = cadcraft_arch3d::opening_parts::leaf_boxes(&model, &o);
        assert_eq!(listed.len(), 4, "a four-leaf slider has four leaves");
        assert_eq!(boxes.len(), listed.len(), "one row per leaf the builder makes");
        for (b, box_row) in listed.iter().zip(&boxes) {
            assert_eq!(b.centre.len(), 3);
            assert_eq!(box_row["thickness"].as_f64(), Some(b.thickness), "a leaf row reads its thickness");
            assert!(box_row["width"].as_f64().is_some_and(|w| w > 0.0), "a leaf row has a real width");
            assert!(box_row["height"].as_f64().is_some_and(|h| h > 0.0), "a leaf row has a real height");
        }
        let panes = row["panes"].as_array().map_or(Vec::new(), |a| a.to_vec());
        let pane_list = cadcraft_arch3d::opening_parts::panes(&model, &o);
        assert_eq!(panes.len(), pane_list.len(), "one row per pane the builder glazes");
        assert!(!panes.is_empty(), "a sliding door glazes");
    }

    #[test]
    fn inspect_details_stair_with_nan_direction() {
        let mut model = ArchModel::default();
        model.push_stair(Stair {
            start: Vec2::new(0.0, 0.0),
            direction: f64::NAN,
            width: 1.0,
            from_level: 0,
            to_level: 1,
            rise: 2.7,
            risers: 16,
            riser_height: 0.16875,
            tread_depth: 0.254,
            treads: 15,
            run: 3.81,
            ..Stair::default()
        });
        let mut out = make_out(true, false, false, false);
        inspect_details(&model, &mut out);
        let s = &out["stairs"][0];
        assert!(s.get("openRisers").is_some());
        assert!(s.get("stringers").is_some());
        assert!(s.get("undersideDepth").is_some());
    }
}
