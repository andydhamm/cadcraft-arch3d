//! Architecture command group.
use cadcraft_doc::arch::ArchId;
use serde_json::Value;

use crate::cmd::{CommandSpec, bad};

pub use cadcraft_doc::arch::{MAX_WALLS, MIN_WALL_LENGTH, MIN_WALL_THICKNESS};

/// Default exterior wall thickness (m).
pub const DEFAULT_EXT_THICKNESS: f64 = 0.2;

/// Default interior wall thickness (m).
pub const DEFAULT_INT_THICKNESS: f64 = 0.1;

/// Default wall height when the model has no level (the derived floor-to-floor of the default level).
pub const DEFAULT_WALL_HEIGHT: f64 = 2.7;

pub mod archdetect;
pub mod as_built;
pub mod autodim;
pub mod backdrop;
pub mod backsplash;
pub mod build3d;
mod cabinet_corner_inspect;
pub mod cabinet_face;
pub(crate) mod cabinet_fill;
pub(crate) mod cabinet_molding_inspect;
pub(crate) mod cabinet_opts;
pub mod casework;
pub mod connections;
pub mod countertop;
mod countertop_inspect;
pub mod deck;
mod deck_inspect;
pub(crate) mod defaults;
pub(crate) mod delete;
pub mod denoiser;
pub(crate) mod dim_inspect;
pub mod dimdrive;
pub mod dormer;
pub mod each;
pub mod electrical;
pub(crate) mod electrical_inspect;
pub mod electrical_view;
pub mod foundation;
pub mod frame;
mod frame_parts;
mod frame_roofs;
mod frame_rooms;
pub mod framing;
mod framing_views;
pub mod furnish;
pub(crate) mod garage_floors;
pub(crate) mod hardware_param;
pub mod illuminance;
pub mod inspect;
mod inspect_detail;
#[cfg(test)]
mod inspect_detail_tests;
pub mod ladder;
pub mod level;
pub(crate) mod level_ref;
pub mod library;
pub mod library_icon;
pub mod library_packs;
pub(crate) mod library_place;
pub mod library_user;
pub(crate) mod light_inspect;
pub mod lightfixture;
pub mod lightset;
pub mod look;
pub mod material;
pub mod material_new;
mod materials_inspect;
pub mod member;
pub mod member_tool;
pub mod modern;
pub mod moldingline;
pub mod next;
pub mod niche;
pub mod opening;
pub mod opening_center;
pub mod opening_corner;
pub mod opening_edit;
pub mod opening_join;
pub mod outlets_auto;
pub mod paint;
pub(crate) mod params;
pub mod pick;
pub(crate) mod picture_notes;
pub mod plan_inspect;
pub mod plant;
pub mod planview;
pub mod project;
pub mod project_edit;
pub(crate) mod project_order;
pub mod project_place;
pub mod project_seen;
pub mod railing;
pub mod render;
pub(crate) mod render_photo;
pub mod roofauto;
pub mod roofplane;
pub mod roofstyle;
pub mod room;
pub mod room_finish_inspect;
pub(crate) mod room_furnish;
pub mod room_moldings;
pub mod roomdetect;
pub mod roomlabel;
pub mod sample;
pub mod schedule;
pub mod sheet;
pub(crate) mod sheet_camera;
pub(crate) mod sheet_inspect;
pub mod sheets;
pub mod site;
pub(crate) mod site_inspect;
pub mod soffit;
pub mod stage_param;
pub mod stair;
pub mod status;
pub mod stretch;
pub mod sun;
pub mod sunangle;
pub mod sunstudy;
pub mod terrain;
pub mod terrain_modify;
pub mod terrain_query;
mod timber;
pub(crate) mod title_block;
pub mod tray;
pub mod trim;
pub(crate) mod units;
pub mod view;
pub mod view_notes;
pub mod views;
pub mod wall;
pub(crate) mod wall_clip;
pub mod wall_edit;
pub mod wall_length;
pub mod wall_split;
pub mod walltype;

/// Default layered wall band thicknesses for the given wall side.
///
/// The values are the *natural* band thicknesses in drawing units:
/// exterior = siding 0.02, sheathing 0.015, stud 0.09, drywall 0.013 (sum 0.138)
/// interior = drywall 0.013, stud 0.09, drywall 0.013 (sum 0.116)
///
/// The caller must scale these proportionally so the bands sum exactly to the
/// requested wall thickness (see `crates/arch/src/wall.rs::wall_layer_polygons`).
pub(crate) fn wall_layers(exterior: bool) -> Vec<(String, f64)> {
    if exterior {
        vec![("siding".to_string(), 0.02), ("sheathing".to_string(), 0.015), ("stud".to_string(), 0.09), ("drywall".to_string(), 0.013)]
    } else {
        vec![("drywall".to_string(), 0.013), ("stud".to_string(), 0.09), ("drywall".to_string(), 0.013)]
    }
}

/// The room a `room` or room `id` parameter names: a label such as `"r12"` (either case, the `r`
/// optional, spaces allowed) or a whole number. Whether the room exists is
/// for the caller to check.
pub(crate) fn parse_room_id(cmd: &str, v: &Value) -> crate::Result<ArchId> {
    let id = match v {
        Value::Number(n) => n.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f <= f64::from(u32::MAX)).map(|f| f as u32),
        Value::String(s) => {
            let s = s.trim();
            s.strip_prefix(['r', 'R']).unwrap_or(s).trim().parse::<u32>().ok()
        }
        _ => None,
    };
    id.map(ArchId).ok_or_else(|| bad(cmd, format!("unknown room {v}: give a room label such as \"r0\", or its number")))
}

/// Command specs for the architecture module.
pub fn specs() -> Vec<CommandSpec> {
    let mut v = Vec::new();
    v.extend(wall::specs());
    v.extend(wall_edit::specs());
    v.extend(wall_split::specs());
    v.extend(walltype::specs());
    v.extend(delete::specs());
    v.extend(opening::specs());
    v.extend(niche::specs());
    v.extend(opening_edit::specs());
    v.extend(room::specs());
    v.extend(room_moldings::specs());
    v.extend(moldingline::specs());
    v.extend(library::specs());
    v.extend(roomdetect::specs());
    v.extend(roomlabel::specs());
    v.extend(autodim::specs());
    v.extend(dimdrive::specs());
    v.extend(inspect::specs());
    v.extend(pick::specs());
    v.extend(level::specs());
    v.extend(stair::specs());
    v.extend(library_icon::specs());
    v.extend(library_packs::specs());
    v.extend(build3d::specs());
    v.extend(sample::specs());
    v.extend(stretch::specs());
    v.extend(furnish::specs());
    v.extend(view::specs());
    v.extend(electrical::specs());
    v.extend(outlets_auto::specs());
    v.extend(electrical_view::specs());
    v.extend(views::specs());
    v.extend(view_notes::specs());
    v.extend(roofauto::specs());
    v.extend(roofplane::specs());
    v.extend(roofstyle::specs());
    v.extend(dormer::specs());
    v.extend(trim::specs());
    v.extend(frame::specs());
    v.extend(modern::specs());
    v.extend(deck::specs());
    v.extend(library_user::specs());
    v.extend(railing::specs());
    v.extend(sun::specs());
    v.extend(sheet::specs());
    v.extend(sheets::specs());
    v.extend(project_place::specs());
    v.extend(picture_notes::specs());
    v.extend(room_furnish::specs());
    v.extend(paint::specs());
    v.extend(archdetect::specs());
    v.extend(site::specs());
    v.extend(terrain::specs());
    v.extend(backdrop::specs());
    v.extend(look::specs());
    v.extend(terrain_modify::specs());
    v.extend(terrain_query::specs());
    v.extend(plant::specs());
    v.extend(each::specs());
    v.extend(defaults::specs());
    v.extend(opening_center::specs());
    v.extend(project_order::specs());
    v.extend(opening_corner::specs());
    v.extend(opening_join::specs());
    v.extend(next::specs());
    v.extend(wall_length::specs());
    v.extend(lightfixture::specs());
    v.extend(lightset::specs());
    v.extend(connections::specs());
    v.extend(casework::specs());
    v.extend(cabinet_fill::specs());
    v.extend(material::specs());
    v.extend(material_new::specs());
    v.extend(illuminance::specs());
    v.extend(denoiser::specs());
    v.extend(render::specs());
    v.extend(ladder::specs());
    v.extend(sunstudy::specs());
    v.extend(sunangle::specs());
    v.extend(tray::specs());
    v.extend(foundation::specs());
    v.extend(soffit::specs());
    v.extend(framing::specs());
    v.extend(framing_views::specs());
    v.extend(member::specs());
    v.extend(countertop::specs());
    v.extend(backsplash::specs());
    v.extend(planview::specs());
    v.extend(project::specs());
    v.extend(cabinet_face::specs());
    v.extend(schedule::specs());
    v.extend(project_edit::specs());
    v.extend(title_block::specs());
    v.extend(status::specs());
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod room_id_tests {
    use serde_json::{Value, json};

    use crate::Session;

    fn room_session() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [0.0, 0.0]]})).unwrap();
        s.execute("roomdetect", &json!({})).unwrap();
        // A tray needs a roof over it.
        s.execute("roofauto", &json!({})).unwrap();
        s
    }

    /// The four commands that take a room read it the same way, but `outlets.auto` takes no number.
    #[test]
    fn every_command_reads_a_room_the_same_way() {
        let commands: [(&str, &str, Value); 4] = [
            ("room.edit", "id", json!({"name": "Den"})),
            ("tray", "room", json!({"inset": 0.3, "depth": 0.1})),
            ("outlets.auto", "room", json!({"dryRun": true})),
            ("lightfixture", "room", json!({"rows": 1, "cols": 1})),
        ];
        for (command, key, base) in commands {
            let run = |room: &Value| {
                let mut params = base.clone();
                params[key] = room.clone();
                room_session().execute(command, &params)
            };
            for room in [json!("r0"), json!("R0"), json!(" r 0 "), json!("0"), json!(0), json!(0.0)] {
                if command == "outlets.auto" && room.is_number() {
                    assert!(run(&room).is_err(), "{command} took {room}");
                    continue;
                }
                if let Err(e) = run(&room) {
                    panic!("{command} {room}: {e}");
                }
            }
            for room in [json!("x0"), json!("r"), json!("r-1"), json!("kitchen"), json!(-1), json!(0.5), json!(true), json!("")] {
                let e = run(&room).expect_err(&format!("{command} took {room}")).to_string();
                assert!(e.contains("room"), "{command} {room}: {e}");
            }
            // A number is a whole label, never one with its first character dropped.
            let e = run(&json!("10")).expect_err(command).to_string();
            assert!(e.contains("10"), "{command}: {e}");
        }
    }
}
