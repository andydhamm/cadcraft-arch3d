//! The trim of walls, the panelling of rooms, the beams under ceilings and the framing of walls and
//! floors.

use super::Ctx;
use crate::step::P;
use cadcraft_arch::plan::framing::NOTICE;

/// Per mesh of a wall's trim or a room's wainscot one `IfcCovering` (`.CLADDING.`), per mesh of a
/// room's ceiling beams one `IfcBeam`, per kind of framing member of a wall, a floor, a ceiling or a level one
/// `IfcMember`, each named as in glTF and placed in its object's storey.
pub(super) fn emit(ctx: &mut Ctx) {
    let walls = ctx.model.walls.iter().flat_map(|w| [("walltrim", w.id, w.base_level), ("wallframe", w.id, w.base_level)]);
    let rooms = ctx.model.rooms.iter().flat_map(|r| ["wainscot", "ceilingbeam", "floorframe", "ceilingframe"].map(|k| (k, r.id, r.level)));
    let levels = ctx.model.levels.iter().map(|l| ("levelframe", cadcraft_doc::ArchId(l.index), l.index));
    for (kind, id, level) in walls.chain(rooms).chain(levels) {
        for (i, mesh) in ctx.pieces.get(kind, id).to_vec().into_iter().enumerate() {
            let slot = ctx.storey_for(level);
            let name = crate::glb::board_name(&mesh.material, id).unwrap_or_default();
            let (class, ty) = match kind {
                "ceilingbeam" => ("IfcBeam", "BEAM"),
                "wallframe" | "floorframe" | "ceilingframe" | "levelframe" => ("IfcMember", member_type(&mesh.material)),
                _ => ("IfcCovering", "CLADDING"),
            };
            let about = if class == "IfcMember" { P::str(NOTICE) } else { P::Null };
            let text = [P::str(&name), about, P::Null];
            ctx.element_described(class, &format!("{kind}/{}/{i}", id.0), text, slot, &[mesh], vec![P::Null, P::Enum(ty)]);
        }
    }
}

/// The predefined type of the framing members in `material`.
pub(super) fn member_type(material: &str) -> &'static str {
    cadcraft_arch::frame::of_mesh(material).map_or("MEMBER", |(framed, role)| role.ifc_type(framed))
}

#[cfg(test)]
mod tests {
    use super::super::{IfcOptions, write_model};
    use cadcraft_arch3d::Scene3d;
    use cadcraft_doc::arch::{ArchModel, CeilingBeams, Opening, OpeningTrim, Room, RoomType, Wainscot, Wall, WallTrim};
    use cadcraft_geom::Vec2;

    #[test]
    fn boards_are_exported_under_their_own_names_and_an_openings_stay_with_it() {
        let mut m = ArchModel::default();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 3.1), (-0.1, 3.1)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            let mut w = Wall::new(c[i], c[(i + 1) % 4], 0.2);
            w.trim = Some(WallTrim { frieze: 0.2, material: Some("wood".into()), ..Default::default() });
            m.push_wall(w);
        }
        m.push_opening(Opening { offset: 2.0, trim: Some(OpeningTrim::default()), ..Default::default() });
        m.rooms.push(Room {
            polygon: [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)].map(|(x, y)| Vec2::new(x, y)).to_vec(),
            room_type: RoomType::Dining,
            wainscot: Some(Wainscot::default()),
            ceiling_beams: Some(CeilingBeams::default()),
            ..Default::default()
        });
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        let names = crate::glb::node_names(&scene);
        for (name, class) in [("wall-w0-trim-frieze", "IFCCOVERING("), ("wainscot-r0-rail", "IFCCOVERING("), ("ceiling-r0-beam", "IFCBEAM(")] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
            assert!(text.lines().any(|l| l.contains(&format!("'{name}'")) && l.contains(class)), "{name}");
        }
        assert!(names.iter().any(|n| n == "door-trim-left-o0"), "{names:?}");
        assert_eq!(text.matches("=IFCDOOR(").count(), 1);
    }

    /// The pieces of a roof and of a ceiling under it, by the names glTF gives them.
    #[test]
    fn rafters_and_ceiling_joists_are_members_of_their_own() {
        let mut m =
            ArchModel { frame: Some(cadcraft_doc::arch::FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        (0..4).for_each(|i| drop(m.push_wall(Wall { height: 2.7, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) })));
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, ceiling_height: Some(2.4), ..Default::default() });
        let shape = cadcraft_doc::arch::RoofShape { style: cadcraft_doc::arch::RoofStyle::Gable, ..Default::default() };
        let wish = cadcraft_doc::arch::Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &wish).unwrap();
        m.push_roof(roof);
        let scene = Scene3d::build(&m);
        let text = write_model(&m, &scene, &IfcOptions::default());
        let names = crate::glb::node_names(&scene);
        for name in [
            "roof-r0-frame-rafter",
            "roof-r0-frame-ridge",
            "roof-r0-frame-tie",
            "roof-r0-frame-lookout",
            "ceiling-r0-frame-joist",
            "ceiling-r0-frame-ledger",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
            let line = text.lines().find(|l| l.contains(&format!("'{name}'"))).unwrap_or_default();
            assert!(line.contains("IFCMEMBER(") && line.contains("'Drawing aid. Sizes are not calculated.'"), "{line}");
        }
        // The other formats say it once, and none does of the finished house.
        let glb = |s: &Scene3d| String::from_utf8_lossy(&crate::glb::write(s)).matches("Sizes are not calculated").count();
        let obj = |s: &Scene3d| crate::obj::write_obj(s, "x.mtl").matches("# Drawing aid. Sizes are not calculated.").count();
        assert_eq!((glb(&scene), obj(&scene)), (1, 1));
        m.frame = None;
        let bare = Scene3d::build(&m);
        assert_eq!((glb(&bare), obj(&bare)), (0, 0));
        assert!(!write_model(&m, &bare, &IfcOptions::default()).contains("Drawing aid"));
    }
}
