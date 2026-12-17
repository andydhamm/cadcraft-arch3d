//! Door hardware meshes: the rendered boxes that sit on a hinged door leaf.
//!
//! The architectural layout (`cadcraft_arch::door_hardware::layout`) already gives the exact
//! handle, deadbolt and hinge centres; this builder turns each box into one closed `Mesh` so the
//! 3D probe can find the hardware at those points and the scene can render the metal finish.

use cadcraft_arch::door_hardware::layout as hardware_layout;
use cadcraft_doc::arch::{DoorHardware, DoorOperation, OpeningKind};
use cadcraft_doc::{Opening, Wall};
use cadcraft_geom::{Vec2, Vec3};

use crate::Mesh;

/// One closed box mesh for each hardware box in the opening's layout.
///
/// `material` is `opening-hardware:<finish>` so the probe classifies it as the `hardware` part and
/// the render pipeline can look up the finish colour in `Scene3d::materials`.
///
/// Returns an empty vector if the opening has no hardware, is not a hinged door, the layout fails,
/// or the finish colour is unknown.
pub fn hardware_meshes(wall: &Wall, o: &Opening, floor_z: f64) -> Vec<Mesh> {
    let Some(hw) = o.hardware.as_ref() else { return Vec::new() };
    let swings = o.door_type().is_some_and(|d| matches!(d.operation, DoorOperation::Swing | DoorOperation::DualSwing));
    if o.kind != OpeningKind::Door || !swings {
        return Vec::new();
    }
    let Some(layout) = hardware_layout(wall, o, floor_z) else { return Vec::new() };
    if cadcraft_doc::arch::finish_colour(&hw.finish).is_none() {
        return Vec::new();
    }

    let material = format!("opening-hardware:{}", hw.finish);
    let mut out = Vec::new();
    for box_ in layout.boxes {
        // Reject non-finite geometry early to avoid emitting invalid meshes.
        if !box_.centre.is_finite() || !box_.half.iter().all(|h| h.is_finite()) || !box_.along.is_finite() {
            continue;
        }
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
    // Ensure the direction vector is valid before use.
    if !along.is_finite() || along.len() < 1e-12 {
        return;
    }
    let across = Vec2::new(-along.y, along.x);
    let x = Vec3::new(along.x, along.y, 0.0);
    let y = Vec3::new(across.x, across.y, 0.0);
    let p0 = centre + x * half[0] + y * half[1];
    let p1 = centre - x * half[0] + y * half[1];
    let p2 = centre - x * half[0] - y * half[1];
    let p3 = centre + x * half[0] - y * half[1];

    // Check for non-finite results from arithmetic (overflow/NaN propagation)
    if !(p0.is_finite() && p1.is_finite() && p2.is_finite() && p3.is_finite()) {
        return;
    }
    if !(centre.z - half[2]).is_finite() || !(centre.z + half[2]).is_finite() {
        return;
    }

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

    /// The whole opening as the builder makes it: frame, casing, leaf, header and hardware.
    fn full_door(w: &Wall, o: &Opening) -> Vec<Mesh> {
        crate::openings::opening_meshes_with(&std::iter::once((w.id, w)).collect(), o, Some((0.0, 2.5)), None)
    }

    fn privacy_lever() -> DoorHardware {
        DoorHardware { handle: DoorHandle::Lever, function: DoorFunction::Privacy, deadbolt: true, hinges: 3, finish: "brass".to_string() }
    }

    #[test]
    fn probe_finds_hardware_in_the_full_door_scene() {
        use cadcraft_doc::arch::Hinge;
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        for (recess, hinge) in [(0.0, Hinge::Left), (0.05, Hinge::Left), (0.0, Hinge::Right)] {
            let mut o = opening();
            o.recess = recess;
            o.hinge = hinge;
            o.hardware = Some(privacy_lever());
            let scene = crate::Scene3d { meshes: full_door(&w, &o), ..Default::default() };
            let layout = hw_layout(&w, &o, 0.0).unwrap();
            assert_eq!(layout.hinges_at.len(), 3);
            for point in [layout.handle_at.unwrap(), layout.deadbolt_at.unwrap()].into_iter().chain(layout.hinges_at) {
                let part = crate::probe::probe(&scene, point).map(|hit| hit.part);
                assert_eq!(part.as_deref(), Some("hardware"), "recess {recess}, {hinge:?}, at {point:?}");
            }
        }
    }

    #[test]
    fn every_hardware_box_is_built() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        let mut o = opening();
        o.hardware = Some(privacy_lever());
        let built = full_door(&w, &o).iter().filter(|m| m.material.starts_with("opening-hardware:")).count();
        assert_eq!(built, hw_layout(&w, &o, 0.0).unwrap().boxes.len());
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

    #[test]
    fn hardware_meshes_empty_for_non_door() {
        let w = wall();
        let mut o = opening();
        o.kind = cadcraft_doc::arch::OpeningKind::Window;
        o.hardware = Some(hardware());
        assert!(hardware_meshes(&w, &o, 0.0).is_empty());
    }

    /// A pair of hinged leaves (a wide `hinged` door) carries its hardware in the full 3D build.
    #[test]
    fn a_hinged_pair_has_hardware_in_3d() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        let mut o = opening();
        o.width = 1.5;
        assert_eq!(o.door_type().map(|d| d.leaves), Some(2));
        o.hardware = Some(privacy_lever());
        let layout = hw_layout(&w, &o, 0.0).expect("a hinged pair takes hardware");
        let built = full_door(&w, &o);
        let n = built.iter().filter(|m| m.material.starts_with("opening-hardware:")).count();
        assert_eq!(n, layout.boxes.len());
        assert!(n > 0);
        let scene = crate::Scene3d { meshes: built, ..Default::default() };
        let part = crate::probe::probe(&scene, layout.handle_at.expect("a lever has a handle")).map(|h| h.part);
        assert_eq!(part.as_deref(), Some("hardware"));
    }

    #[test]
    fn hardware_meshes_empty_for_non_hinged_door() {
        let w = wall();
        let mut o = opening();
        o.style = "sliding".to_string();
        o.hardware = Some(hardware());
        assert!(hardware_meshes(&w, &o, 0.0).is_empty());
    }

    #[test]
    fn hardware_meshes_empty_for_unknown_finish() {
        let w = wall();
        let mut o = opening();
        let mut hw = hardware();
        hw.finish = "unknown-finish".to_string();
        o.hardware = Some(hw);
        assert!(hardware_meshes(&w, &o, 0.0).is_empty());
    }

    #[test]
    fn hardware_meshes_handles_nan_floor_z() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        // Layout might fail or produce NaN, but hardware_meshes should not panic.
        let meshes = hardware_meshes(&w, &o, f64::NAN);
        // Depending on layout implementation, this might be empty or contain meshes with NaN.
        // But push_box now guards against non-finite, so meshes should be empty or valid.
        for m in &meshes {
            assert!(m.positions.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()));
        }
    }

    #[test]
    fn hardware_meshes_handles_infinite_floor_z() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        let meshes = hardware_meshes(&w, &o, f64::INFINITY);
        for m in &meshes {
            assert!(m.positions.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()));
        }
    }

    /// Every handle kind builds every box in the layout as its own mesh, so the probe's crossing
    /// parity is per box and the built count never collapses by material.
    #[test]
    fn every_hardware_box_is_built_for_every_handle_kind() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        for handle in [DoorHandle::Knob, DoorHandle::Lever, DoorHandle::Handleset] {
            let mut o = opening();
            o.hardware = Some(DoorHardware { handle, function: DoorFunction::Passage, deadbolt: false, hinges: 2, finish: "brass".to_string() });
            let layout = hw_layout(&w, &o, 0.0).expect("a hinged door takes hardware");
            let built = full_door(&w, &o).iter().filter(|m| m.material.starts_with("opening-hardware:")).count();
            assert_eq!(built, layout.boxes.len());
            assert!(layout.boxes.len() >= 2, "a handle kind built nothing");
        }
    }

    /// A handleset door puts its plate on the outside face and its lever on the inside one, and the
    /// probe answers `hardware` at all four points in the full opening.
    #[test]
    fn probe_finds_hardware_for_a_handleset_door() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        let mut o = opening();
        o.recess = 0.05;
        o.hinge = cadcraft_doc::arch::Hinge::Right;
        o.hardware = Some(DoorHardware {
            handle: DoorHandle::Handleset,
            function: DoorFunction::Entry,
            deadbolt: true,
            hinges: 2,
            finish: "brass".to_string(),
        });
        let scene = crate::Scene3d { meshes: full_door(&w, &o), ..Default::default() };
        let layout = hw_layout(&w, &o, 0.0).expect("layout");
        for point in [layout.handle_at.expect("a handleset has a handle"), layout.deadbolt_at.expect("an entry door has a deadbolt")]
            .into_iter()
            .chain(layout.hinges_at)
        {
            let hit = crate::probe::probe(&scene, point);
            assert_eq!(hit.map(|h| h.part).as_deref(), Some("hardware"), "at {point:?}");
        }
    }

    /// A wall whose thickness is not finite takes no hardware at all, and the opening's meshes
    /// carry none either.
    #[test]
    fn no_hardware_meshes_for_a_hostile_wall() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        w.thickness = f64::NAN;
        let mut o = opening();
        o.hardware = Some(privacy_lever());
        assert!(hardware_meshes(&w, &o, 0.0).is_empty());
        assert!(full_door(&w, &o).iter().all(|m| !m.material.starts_with("opening-hardware:")));
    }

    /// The hinge cap in the layout reaches the built meshes: an absurd count builds `MAX_HINGES`
    /// hinges and nothing else is dropped.
    #[test]
    fn the_hinge_cap_reaches_the_built_meshes() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        let mut o = opening();
        let mut hw = privacy_lever();
        hw.hinges = 100;
        o.hardware = Some(hw);
        let layout = hw_layout(&w, &o, 0.0).expect("layout");
        assert_eq!(layout.hinges_at.len(), cadcraft_arch::door_hardware::MAX_HINGES);
        let built = full_door(&w, &o);
        assert_eq!(built.iter().filter(|m| m.material.starts_with("opening-hardware:")).count(), layout.boxes.len());
        for mesh in built.iter().filter(|m| m.material.starts_with("opening-hardware:")) {
            assert!(mesh.is_manifold(), "{} must be closed", mesh.material);
        }
    }

    /// Whatever the host wall's thickness and the door's recess, the full opening builds every box
    /// and a probe at the handle, the deadbolt and every hinge answers `hardware`.
    #[test]
    fn hardware_is_found_for_every_wall_thickness_and_recess() {
        use cadcraft_doc::arch::Hinge;
        for (thickness, recess, hinge) in
            [(0.2, 0.0, Hinge::Left), (0.2, 0.05, Hinge::Right), (0.3, 0.0, Hinge::Left), (0.25, -0.05, Hinge::Right), (0.15, 0.0, Hinge::Left)]
        {
            let mut w = wall();
            w.id = cadcraft_doc::ArchId(1);
            w.thickness = thickness;
            let mut o = opening();
            o.host = w.id;
            o.recess = recess;
            o.hinge = hinge;
            o.hardware = Some(privacy_lever());
            let built = full_door(&w, &o);
            let layout = hw_layout(&w, &o, 0.0).expect("a hinged door takes hardware");
            let meshes = built.iter().filter(|m| m.material.starts_with("opening-hardware:")).count();
            assert_eq!(meshes, layout.boxes.len(), "thickness {thickness}, recess {recess}, {hinge:?}");
            let scene = crate::Scene3d { meshes: built, ..Default::default() };
            let points =
                [layout.handle_at.expect("a lever door has a handle"), layout.deadbolt_at.expect("a deadbolt")].into_iter().chain(layout.hinges_at);
            for point in points {
                let part = crate::probe::probe(&scene, point).map(|hit| hit.part);
                assert_eq!(part.as_deref(), Some("hardware"), "thickness {thickness}, recess {recess}, {hinge:?}, at {point:?}");
            }
        }
    }

    /// Every box of every layout is built as its own closed mesh, and the hinge count the meshes
    /// carry is the capped one, whatever the leaf's width and the asked-for hinge count.
    #[test]
    fn every_hardware_box_is_built_for_a_range_of_doors() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        for (width, hinges) in [(0.7, 2), (0.9, 3), (1.2, 8), (1.8, 12)] {
            let mut o = opening();
            o.width = width;
            o.height = 2.1;
            o.hardware = Some(DoorHardware {
                handle: DoorHandle::Handleset,
                function: DoorFunction::Entry,
                deadbolt: true,
                hinges,
                finish: "brass".to_string(),
            });
            let layout = hw_layout(&w, &o, 0.0).expect("layout");
            assert_eq!(layout.hinges_at.len(), hinges.min(cadcraft_arch::door_hardware::MAX_HINGES as u8) as usize, "width {width}, hinges {hinges}");
            let built = full_door(&w, &o);
            let hardware: Vec<&Mesh> = built.iter().filter(|m| m.material.starts_with("opening-hardware:")).collect();
            assert_eq!(hardware.len(), layout.boxes.len(), "width {width}, hinges {hinges}");
            for m in &hardware {
                assert!(m.is_manifold(), "{} at width {width} must be closed", m.material);
            }
        }
    }

    #[test]
    fn hardware_meshes_are_deterministic() {
        let w = wall();
        let mut o = opening();
        o.hardware = Some(hardware());
        let m1 = hardware_meshes(&w, &o, 0.0);
        let m2 = hardware_meshes(&w, &o, 0.0);
        assert_eq!(m1.len(), m2.len());
        for (a, b) in m1.iter().zip(m2.iter()) {
            assert_eq!(a.material, b.material);
            assert_eq!(a.positions, b.positions);
            assert_eq!(a.normals, b.normals);
            assert_eq!(a.indices, b.indices);
        }
    }

    /// A recess far outside the wall clamps the leaf into the wall band, so every box the layout
    /// reports is still built, closed and finite.
    #[test]
    fn every_hardware_box_is_built_for_a_huge_recess() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        let mut o = opening();
        o.recess = 1.0e9;
        o.hardware = Some(privacy_lever());
        let layout = hw_layout(&w, &o, 0.0).expect("a clamped recess still lays out");
        let built = full_door(&w, &o);
        let hardware: Vec<&Mesh> = built.iter().filter(|m| m.material.starts_with("opening-hardware:")).collect();
        assert_eq!(hardware.len(), layout.boxes.len());
        for m in &hardware {
            assert!(m.is_manifold(), "{} must be closed", m.material);
            for p in &m.positions {
                assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "{} vertex {p:?}", m.material);
            }
        }
    }

    /// A host wall whose ends coincide has no direction, so its opening carries no hardware at
    /// all and the rest of the opening is untouched.
    #[test]
    fn no_hardware_meshes_for_a_degenerate_host_wall() {
        let mut w = wall();
        w.id = cadcraft_doc::ArchId(1);
        w.end = Vec2::new(0.0, 0.0);
        let mut o = opening();
        o.hardware = Some(privacy_lever());
        assert!(hardware_meshes(&w, &o, 0.0).is_empty());
        assert!(full_door(&w, &o).iter().all(|m| !m.material.starts_with("opening-hardware:")));
    }
}
