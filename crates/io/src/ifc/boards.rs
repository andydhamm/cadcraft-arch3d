//! The trim of walls, the panelling of rooms and the beams under ceilings.

use super::Ctx;
use crate::step::P;

/// Per mesh of a wall's trim or a room's wainscot one `IfcCovering` (`.CLADDING.`), per mesh of a
/// room's ceiling beams one `IfcBeam`, each named as in glTF and placed in its object's storey.
pub(super) fn emit(ctx: &mut Ctx) {
    let walls = ctx.model.walls.iter().map(|w| ("walltrim", w.id, w.base_level));
    let rooms = ctx.model.rooms.iter().flat_map(|r| [("wainscot", r.id, r.level), ("ceilingbeam", r.id, r.level)]);
    for (kind, id, level) in walls.chain(rooms) {
        for (i, mesh) in ctx.pieces.get(kind, id).to_vec().into_iter().enumerate() {
            let slot = ctx.storey_for(level);
            let name = crate::glb::board_name(&mesh.material, id).unwrap_or_default();
            let (class, ty) = if kind == "ceilingbeam" { ("IfcBeam", "BEAM") } else { ("IfcCovering", "CLADDING") };
            ctx.element(class, &format!("{kind}/{}/{i}", id.0), &name, slot, &[mesh], vec![P::Null, P::Enum(ty)]);
        }
    }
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
}
