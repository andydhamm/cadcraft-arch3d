//! Door hardware meshes: the rendered boxes that sit on a hinged door leaf.
//!
//! The architectural layout (`cadcraft_arch::door_hardware::layout`) already gives the exact
//! handle, deadbolt and hinge centres; this builder turns each box into one closed `Mesh` so the
//! 3D probe can find the hardware at those points and the scene can render the metal finish.

use cadcraft_arch::door_hardware::layout as hardware_layout;
use cadcraft_doc::arch::{DoorHardware, OpeningKind};
use cadcraft_doc::{Opening, Wall};
use cadcraft_geom::{Vec2, Vec3};

use crate::Mesh;

/// One closed box mesh for each hardware box in the opening's layout.
///
/// `material` is `opening-hardware:<finish>` so the probe classifies it as the `hardware` part and
/// the render pipeline can look up the finish colour in `Scene3d::materials`.
pub fn hardware_meshes(wall: &Wall, o: &Opening, floor_z: f64) -> Vec<Mesh> {
    let Some(hw) = o.hardware.as_ref() else { return Vec::new() };
    if o.kind != OpeningKind::Door || o.style != "hinged" {
        return Vec::new();
    }
    let Some(layout) = hardware_layout(wall, o, floor_z) else { return Vec::new() };
    if cadcraft_doc::arch::finish_colour(&hw.finish).is_none() {
        return Vec::new();
    }

    let material = format!("opening-hardware:{}", hw.finish);
    let mut out = Vec::new();
    for box_ in layout.boxes {
        let mut mesh = Mesh::new(&material, o.id);
        mesh.level_elevation = floor_z;
        push_box(&mut mesh, box_.centre, box_.half, box_.along);
        if !mesh.positions.is_empty() {
            out.push(mesh);
        }
    }
    out
}

fn push_box(mesh: &mut Mesh, centre: Vec3, half: [f64; 3], along: Vec2) {
    let across = Vec2::new(-along.y, along.x);
    let x = Vec3::new(along.x, along.y, 0.0);
    let y = Vec3::new(across.x, across.y, 0.0);
    let p0 = centre + x * half[0] + y * half[1];
    let p1 = centre - x * half[0] + y * half[1];
    let p2 = centre - x * half[0] - y * half[1];
    let p3 = centre + x * half[0] - y * half[1];
    mesh.push_prism(
        &[Vec2::new(p0.x, p0.y), Vec2::new(p1.x, p1.y), Vec2::new(p2.x, p2.y), Vec2::new(p3.x, p3.y)],
        centre.z - half[2],
        centre.z + half[2],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::door_hardware::layout as hw_layout;
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::{DoorFunction, DoorHandle, DoorHardware, OpeningKind};
    use cadcraft_geom::Vec2;

    fn wall() -> Wall {
        Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, height: 2.5, ..Wall::default() }
    }

    fn opening() -> Opening {
        Opening {
            id: cadcraft_doc::ArchId(7),
            host: cadcraft_doc::ArchId(1),
            offset: 5.0,
            width: 0.9,
            height: 2.1,
            sill: 0.0,
            kind: OpeningKind::Door,
            style: "hinged".to_string(),
            hinge: cadcraft_doc::arch::Hinge::Left,
            ..Opening::default()
        }
    }

    fn hardware() -> DoorHardware {
        DoorHardware { handle: DoorHandle::Lever, function: DoorFunction::Passage, deadbolt: true, hinges: 3, finish: "satin-nickel".to_string() }
    }

    #[test]
    fn door_without_hardware_builds_the_same_meshes() {
        let w = wall();
        let o = opening();
        let a = crate::openings::opening_meshes_with(&std::iter::once((w.id, &w)).collect(), &o, Some((0.0, 2.5)), None);
        let b = crate::openings::opening_meshes_with(&std::iter::once((w.id, &w)).collect(), &o, Some((0.0, 2.5)), None);
        assert_eq!(a, b);
        assert_eq!(a, crate::openings::opening_meshes_with(&std::iter::once((w.id, &w)).collect(), &opening(), Some((0.0, 2.5)), None));
    }

    #[test]
    fn probe_finds_hardware_at_handle_deadbolt_and_hinges() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        let scene = crate::Scene3d { meshes: hardware_meshes(&w, &o, 0.0), ..Default::default() };
        let layout = hw_layout(&w, &o, 0.0).unwrap();
        for point in [layout.handle_at.unwrap(), layout.deadbolt_at.unwrap()].into_iter().chain(layout.hinges_at) {
            let hit = crate::probe::probe(&scene, point);
            assert_eq!(hit, Some(crate::probe::Hit { id: format!("o{}", o.id.0), part: "hardware".to_string(), level: 0.0 }));
        }
    }

    #[test]
    fn hardware_meshes_are_closed() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        let meshes = hardware_meshes(&w, &o, 0.0);
        for mesh in &meshes {
            println!("mesh material={} tris={} verts={} indices={}", mesh.material, mesh.triangle_count(), mesh.positions.len(), mesh.indices.len());
            println!("manifold={}", mesh.is_manifold());
            assert!(mesh.is_manifold(), "hardware mesh {} must be closed", mesh.material);
            assert!(mesh.triangle_count() > 0, "hardware mesh {} has no triangles", mesh.material);
        }
    }

    #[test]
    fn hardware_material_is_the_finish_metal() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        let mut model = ArchModel::default();
        model.walls.push(w.clone());
        model.openings.push(o.clone());
        let mut scene = crate::Scene3d::default();
        scene.meshes = hardware_meshes(&w, &o, 0.0);
        crate::fill_materials(&model, &mut scene);
        let def = scene.materials.get("opening-hardware:satin-nickel").expect("metal finish material");
        assert_eq!(def.metallic, 1.0);
        assert_eq!(def.roughness, 0.35);
        let rgb = cadcraft_doc::arch::finish_colour("satin-nickel").unwrap();
        let linear = |c: u8| {
            let s = f32::from(c) / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        let expect = [linear(rgb[0]), linear(rgb[1]), linear(rgb[2]), 1.0];
        assert_eq!(def.base_color, expect);
    }

    #[test]
    fn changing_hardware_rebuilds_the_opening() {
        let w = wall();
        let mut model = ArchModel::default();
        model.walls.push(w.clone());
        let mut o = opening();
        o.host = w.id;
        model.openings.push(o.clone());
        let mut cache = crate::SceneCache::new(&model).0;
        let mut edited = model.clone();
        edited.openings[0].hardware = Some(hardware());
        let changed = cache.update(&edited);
        assert!(changed.rebuilt > 0, "changing hardware should rebuild the opening");
        assert_eq!(cache.scene().digest(), crate::Scene3d::build(&edited).digest());
    }
}
