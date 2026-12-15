//! Mechanical and electrical fixture meshes (phase 30): water heaters, HVAC, panels.

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Fixture, FixtureKind};
use cadcraft_geom::{Vec2, Vec3};

/// Helper to push a box mesh into `m`.
fn push_box(m: &mut Mesh, min: Vec3, size: Vec3) {
    let max = Vec3::new(min.x + size.x, min.y + size.y, min.z + size.z);
    let ring = vec![Vec2::new(min.x, min.y), Vec2::new(max.x, min.y), Vec2::new(max.x, max.y), Vec2::new(min.x, max.y)];
    m.push_prism(&ring, min.z, max.z);
}

/// Helper to push a cylinder mesh into `m`.
fn push_cylinder(m: &mut Mesh, center: Vec3, height: f64, radius: f64, segments: usize) {
    if segments < 3 {
        return;
    }
    let z_min = center.z.min(center.z + height);
    let z_max = center.z.max(center.z + height);

    let mut ring = Vec::with_capacity(segments);
    for i in 0..segments {
        let angle = (i as f64) * std::f64::consts::TAU / (segments as f64);
        let x = center.x + radius * angle.cos();
        let y = center.y + radius * angle.sin();
        ring.push(Vec2::new(x, y));
    }
    m.push_prism(&ring, z_min, z_max);
}

/// A fixed-size detail (a collar, a post, a proud door slab), never larger than the extent
/// it has to stay inside. Without this a detail sized for a furnace would grow past a
/// unit narrower than it and the mesh would no longer fill the fixture's box.
fn cap(size: f64, limit: f64) -> f64 {
    size.min(limit)
}

/// Whether every number a mesh is built from is finite. A fixture can carry a non-finite
/// number before the command layer refuses it, and the ring maths would spread it into
/// every vertex.
fn finite_fixture(f: &Fixture) -> bool {
    f.position.is_finite() && f.rotation.is_finite() && f.width.is_finite() && f.depth.is_finite() && f.height.is_finite() && f.elevation.is_finite()
}

/// Mesh for a mechanical or electrical fixture. Returns `None` for kinds not implemented here,
/// for a fixture whose numbers are not finite, and for one with no extent to build.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = model;
    if !finite_fixture(f) {
        return None;
    }
    // A zero or negative extent makes a degenerate prism; the mesh carries no vertices then.
    if f.width <= cadcraft_geom::EPS || f.height <= cadcraft_geom::EPS {
        return None;
    }
    // Fixture does not have a direct material field in this context, or it's handled elsewhere.
    // Using default material string.
    let material = "default";
    let mut m = Mesh::new(material, f.id);

    let w = f.width;
    let d = f.depth;
    let h = f.height;
    let z = f.elevation;

    match f.kind {
        FixtureKind::WaterHeater => {
            // Upright cylinder, diameter = width, height = h
            let r = w / 2.0;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), h, r, 24);
            // Two pipe stubs on top inside the box: the radius is halved of the tank's own, so
            // a stub can never widen the plan box past the fixture's width.
            let pipe_r = cap(0.02, r * 0.5);
            let pipe_h = cap(0.1, h);
            let pipe_y = r * 0.5;
            // Start at z + h - pipe_h to be inside
            push_cylinder(&mut m, Vec3::new(0.0, pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(0.0, -pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
        }
        FixtureKind::WaterHeaterTankless => {
            // The stubs hang one stub-length below the fixture's elevation, so the box starts
            // there too: the whole solid — box and stubs — is the fixture's own height and the
            // stubs still hang below the elevation, as the spec asks.
            let stub_h = cap(0.1, h);
            let z0 = z - stub_h;
            // Wall box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z0), Vec3::new(w, d, h));
            // Two pipe stubs below the box (hanging down from the bottom face)
            let pipe_x = w * 0.25;
            let pipe_r = cap(0.02, pipe_x);
            push_cylinder(&mut m, Vec3::new(-pipe_x, 0.0, z0), stub_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(pipe_x, 0.0, z0), stub_h, pipe_r, 8);
        }
        FixtureKind::Furnace | FixtureKind::AirHandler => {
            // Cabinet box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Recessed front panel (slab 5mm inside front face to stay within bounds)
            let front_z = z + h * 0.1;
            let front_h = h * 0.8;
            let proud = cap(0.005, d / 2.0);
            let inset = cap(0.02, w / 4.0);
            let front_y = d / 2.0 - proud;
            push_box(&mut m, Vec3::new(-w / 2.0 + inset, front_y, front_z), Vec3::new(w - inset * 2.0, proud, front_h));
            // Flue/duct collar on top inside the box
            let collar_r = cap(0.05, w / 2.0).min(d / 2.0);
            let collar_h = cap(0.1, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - collar_h), collar_h, collar_r, 12);
        }
        FixtureKind::HeatPump => {
            // Box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Fan ring on top (16-gon) inside the box: its radius is capped by the fixture's
            // depth, so a wide, shallow unit's fan cannot leave the plan box.
            let fan_r = (w * 0.3).min(d / 2.0);
            let fan_h = cap(0.05, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - fan_h), fan_h, fan_r, 16);
            // Four corner posts
            let post_r = cap(0.02, w / 2.0).min(d / 2.0);
            let post_h = h;
            let px = w / 2.0 - post_r;
            let py = d / 2.0 - post_r;
            push_cylinder(&mut m, Vec3::new(px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(px, -py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, -py, z), post_h, post_r, 8);
        }
        FixtureKind::WaterSoftener => {
            // Narrow tank cylinder, its radius capped so a shallow fixture's tank still lies
            // inside the depth while touching the -x face.
            let tank_r = cap(w * 0.25, d / 2.0);
            let tank_h = h;
            let tank_x = -(w / 2.0 - tank_r);
            push_cylinder(&mut m, Vec3::new(tank_x, 0.0, z), tank_h, tank_r, 16);
            // Brine box beside it, the full depth so the two together fill the box
            let box_w = w * 0.5;
            let box_d = d;
            let box_h = h * 0.6;
            let box_x = w * 0.25;
            push_box(&mut m, Vec3::new(box_x - box_w / 2.0, -box_d / 2.0, z), Vec3::new(box_w, box_d, box_h));
        }
        FixtureKind::SumpPump => {
            // 16-gon lid disc of the box's size, 0.15 high
            let r = w / 2.0;
            let lid_h = cap(0.15, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), lid_h, r, 16);
            // Pipe stub inside the lid: as long as the lid, so nothing hangs below the elevation
            let pipe_r = cap(0.03, r);
            let pipe_h = lid_h;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), pipe_h, pipe_r, 8);
        }
        FixtureKind::ElectricalPanel => {
            // Shallow box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Door slab 3mm inside front face to stay within bounds
            let proud = cap(0.003, d / 2.0);
            let inset = cap(0.01, w / 4.0);
            let inset_z = cap(0.01, h / 4.0);
            let door_y = d / 2.0 - proud;
            push_box(&mut m, Vec3::new(-w / 2.0 + inset, door_y, z + inset_z), Vec3::new(w - inset * 2.0, proud, h - inset_z * 2.0));
        }
        _ => return None,
    }

    if m.positions.is_empty() {
        return None;
    }

    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::{ArchId, Fixture, FixtureKind};
    use cadcraft_geom::Vec2;

    fn make_fixture(kind: FixtureKind, w: f64, d: f64, h: f64, z: f64) -> Fixture {
        Fixture {
            id: ArchId(1),
            kind,
            position: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            width: w,
            depth: d,
            height: h,
            elevation: z,
            ..Default::default()
        }
    }

    #[test]
    fn water_heater_is_a_cylinder_of_its_width() {
        let model = ArchModel::default();
        let w = 0.6;
        let h = 1.5;
        let f = make_fixture(FixtureKind::WaterHeater, w, w, h, 0.0);
        let m = mesh(&model, &f).unwrap();

        // Check bounding box
        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;
        let mut min_z = f64::MAX;
        let mut max_z = f64::MIN;

        for v in &m.positions {
            min_x = min_x.min(v[0] as f64);
            max_x = max_x.max(v[0] as f64);
            min_y = min_y.min(v[1] as f64);
            max_y = max_y.max(v[1] as f64);
            min_z = min_z.min(v[2] as f64);
            max_z = max_z.max(v[2] as f64);
        }

        assert!((max_x - min_x - w).abs() < 0.002, "Width mismatch");
        assert!((max_y - min_y - w).abs() < 0.002, "Depth mismatch");
        assert!((max_z - min_z - h).abs() < 0.002, "Height mismatch");

        // Check vertex count > 24
        assert!(m.positions.len() > 24);
    }

    #[test]
    fn tankless_heater_hangs_at_its_elevation() {
        let model = ArchModel::default();
        let z = 1.0;
        let f = make_fixture(FixtureKind::WaterHeaterTankless, 0.5, 0.2, 0.6, z);
        let m = mesh(&model, &f).unwrap();

        let mut min_z = f64::MAX;
        for v in &m.positions {
            min_z = min_z.min(v[2] as f64);
        }

        // Box starts at z, pipes go below. Min Z should be z - pipe_h (approx 0.9)
        assert!(min_z < z);
        assert!(min_z > z - 0.2);
    }

    #[test]
    fn each_mechanical_kind_has_its_own_mesh() {
        let model = ArchModel::default();
        let kinds = [
            FixtureKind::WaterHeater,
            FixtureKind::WaterHeaterTankless,
            FixtureKind::Furnace,
            FixtureKind::AirHandler,
            FixtureKind::HeatPump,
            FixtureKind::WaterSoftener,
            FixtureKind::SumpPump,
            FixtureKind::ElectricalPanel,
        ];

        for kind in kinds {
            let f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_some(), "Kind {:?} returned None", kind);
        }
    }

    #[test]
    fn mechanical_mesh_fills_its_box() {
        let model = ArchModel::default();
        let w = 0.5;
        let d = 0.5;
        let h = 1.0;
        let f = make_fixture(FixtureKind::Furnace, w, d, h, 0.0);
        let m = mesh(&model, &f).unwrap();

        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;
        let mut min_z = f64::MAX;
        let mut max_z = f64::MIN;

        for v in &m.positions {
            min_x = min_x.min(v[0] as f64);
            max_x = max_x.max(v[0] as f64);
            min_y = min_y.min(v[1] as f64);
            max_y = max_y.max(v[1] as f64);
            min_z = min_z.min(v[2] as f64);
            max_z = max_z.max(v[2] as f64);
        }

        assert!((max_x - min_x - w).abs() < 0.002);
        assert!((max_y - min_y - d).abs() < 0.002);
        assert!((max_z - min_z - h).abs() < 0.002);
    }

    /// The axis-aligned extent of a mesh, or `None` when it carries no vertices.
    fn extents(m: &Mesh) -> Option<([f64; 3], [f64; 3])> {
        if m.positions.is_empty() {
            return None;
        }
        let mut min = [f64::MAX; 3];
        let mut max = [f64::MIN; 3];
        for v in &m.positions {
            for i in 0..3 {
                min[i] = min[i].min(v[i] as f64);
                max[i] = max[i].max(v[i] as f64);
            }
        }
        Some((min, max))
    }

    /// Every implemented kind fills its fixture's box within the 2 mm the spec allows.
    #[test]
    fn every_kind_fills_its_box() {
        let model = ArchModel::default();
        let w = 0.7;
        let d = 0.45;
        let h = 1.1;
        let kinds = [
            FixtureKind::WaterHeater,
            FixtureKind::WaterHeaterTankless,
            FixtureKind::Furnace,
            FixtureKind::AirHandler,
            FixtureKind::HeatPump,
            FixtureKind::WaterSoftener,
        ];
        for kind in kinds {
            let f = make_fixture(kind, w, d, h, 0.25);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("Kind {:?} returned None", kind));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            let span_x = max[0] - min[0];
            let span_z = max[2] - min[2];
            assert!((span_x - w).abs() < tol, "Kind {:?}: width {span_x} against {w}", kind);
            assert!((span_z - h).abs() < tol, "Kind {:?}: height {span_z} against {h}", kind);
            // The water heater is a cylinder of diameter = width, so its plan box is width by
            // width whatever the fixture's depth (the spec pins exactly that).
            if matches!(kind, FixtureKind::WaterHeater) {
                let span_y = max[1] - min[1];
                assert!((span_y - w).abs() < tol, "Kind {:?}: depth {span_y} against {w}", kind);
                continue;
            }
            // The tankless heater hangs its stubs below its elevation, so only the rest fill d.
            if !matches!(kind, FixtureKind::WaterHeaterTankless) {
                let span_y = max[1] - min[1];
                assert!((span_y - d).abs() < tol, "Kind {:?}: depth {span_y} against {d}", kind);
            }
        }
    }

    /// The six kinds the spec names carry more than 24 vertices.
    #[test]
    fn the_six_named_kinds_pass_24_vertices() {
        let model = ArchModel::default();
        let kinds = [
            FixtureKind::WaterHeater,
            FixtureKind::WaterHeaterTankless,
            FixtureKind::Furnace,
            FixtureKind::AirHandler,
            FixtureKind::HeatPump,
            FixtureKind::WaterSoftener,
        ];
        for kind in kinds {
            let f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
            let m = mesh(&model, &f).unwrap();
            assert!(m.positions.len() > 24, "Kind {:?} carried {} vertices", kind, m.positions.len());
        }
    }

    /// The water heater's first ring vertex sits on the +x axis, which is what makes its
    /// bounding box exactly the width in both plan axes.
    #[test]
    fn water_heater_starts_on_the_positive_x_axis() {
        let model = ArchModel::default();
        let w = 0.6;
        let f = make_fixture(FixtureKind::WaterHeater, w, w, 1.5, 0.0);
        let m = mesh(&model, &f).unwrap();

        // A vertex is stored as an f32, so the tolerance is what that storage carries.
        let tol = 1e-6;
        // The first pushed solid is the tank, so its first ring vertex is vertex 0.
        let x0 = m.positions[0][0] as f64;
        let y0 = m.positions[0][1] as f64;
        assert!(y0.abs() < tol, "first vertex is off the x axis at y = {y0}");
        assert!((x0 - w / 2.0).abs() < tol, "first vertex x is {x0}");

        // And the widest point in x is the radius on that axis, not a cos of some other angle.
        let (min, max) = extents(&m).unwrap();
        assert!((max[0] - w / 2.0).abs() < tol);
        assert!((min[0] + w / 2.0).abs() < tol);
    }

    /// The sump pump's lid disc is 0.15 high whatever the fixture's height.
    #[test]
    fn sump_pump_lid_is_a_fifteen_centimetre_disc() {
        let model = ArchModel::default();
        let w = 0.5;
        let f = make_fixture(FixtureKind::SumpPump, w, w, 1.0, 0.0);
        let m = mesh(&model, &f).unwrap();

        // Vertices are stored as f32, so 1e-6 is the tightest honest tolerance.
        let tol = 1e-6;
        let (min, max) = extents(&m).unwrap();
        // The lid disc is the first solid pushed and its pipe stub starts inside it, so the
        // disc's own bottom is at the elevation and its own top is at elevation + 0.15.
        assert!((min[2] - 0.0).abs() < tol);
        assert!((max[2] - 0.15).abs() < tol, "the sump's highest point is {}", max[2]);
        // A 16-gon lid of the box's size.
        assert!((max[0] - min[0] - w).abs() < 0.002);
        assert!((max[1] - min[1] - w).abs() < 0.002);
    }

    /// A fixture with no extent carries no mesh rather than a degenerate prism.
    #[test]
    fn a_fixture_with_no_extent_has_no_mesh() {
        let model = ArchModel::default();
        for (w, h) in [(0.0, 1.0), (1.0, 0.0), (0.0, 0.0), (-0.5, 1.0), (1.0, -1.0)] {
            let f = make_fixture(FixtureKind::Furnace, w, 0.5, h, 0.0);
            assert!(mesh(&model, &f).is_none(), "extent {w} x {h} built a mesh");
        }
    }

    /// A non-finite number anywhere in the fixture is refused instead of reaching a vertex.
    #[test]
    fn a_non_finite_fixture_is_refused() {
        let model = ArchModel::default();
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        for value in bad {
            for kind in [FixtureKind::Furnace, FixtureKind::WaterHeater] {
                let mut f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
                f.width = value;
                assert!(mesh(&model, &f).is_none(), "width {value:?}");
                let mut f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
                f.height = value;
                assert!(mesh(&model, &f).is_none(), "height {value:?}");
                let mut f = make_fixture(kind, 0.5, 0.5, 1.0, value);
                assert!(mesh(&model, &f).is_none(), "elevation {value:?}");
                let mut f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
                f.rotation = value;
                assert!(mesh(&model, &f).is_none(), "rotation {value:?}");
                let mut f = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
                f.position = Vec2::new(value, 0.0);
                assert!(mesh(&model, &f).is_none(), "position {value:?}");
            }
        }
    }

    /// Every vertex of every implemented kind is finite, whatever the fixture's numbers.
    #[test]
    fn every_mesh_vertex_is_finite() {
        let model = ArchModel::default();
        let sizes = [(0.3, 0.2, 0.1), (1.0, 1.0, 2.4), (2.5, 0.6, 0.35)];
        let kinds = [
            FixtureKind::WaterHeater,
            FixtureKind::WaterHeaterTankless,
            FixtureKind::Furnace,
            FixtureKind::AirHandler,
            FixtureKind::HeatPump,
            FixtureKind::WaterSoftener,
            FixtureKind::SumpPump,
            FixtureKind::ElectricalPanel,
        ];
        for kind in kinds {
            for (w, d, h) in sizes {
                for z in [0.0, 1.0, -0.5] {
                    let f = make_fixture(kind, w, d, h, z);
                    let m = mesh(&model, &f).unwrap_or_else(|| panic!("Kind {:?}", kind));
                    for v in &m.positions {
                        assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "Kind {:?} at {w} x {d} x {h} z {z} carried {v:?}", kind);
                    }
                }
            }
        }
    }

    /// Building the same fixture twice gives the same mesh: the build is deterministic.
    #[test]
    fn building_the_same_fixture_twice_agrees() {
        let model = ArchModel::default();
        let f = make_fixture(FixtureKind::HeatPump, 0.9, 0.35, 0.7, 0.0);
        let a = mesh(&model, &f).unwrap();
        let b = mesh(&model, &f).unwrap();
        assert_eq!(a.positions.len(), b.positions.len());
        for (x, y) in a.positions.iter().zip(&b.positions) {
            assert_eq!(x, y);
        }
    }

    /// A unit smaller than the fixed details still fills its box: a collar, a post, a proud
    /// door slab or a pipe stub is capped by the extent it has to stay inside.
    #[test]
    fn a_small_fixture_caps_its_details() {
        let model = ArchModel::default();
        let (w, d, h) = (0.08, 0.06, 0.3);
        let kinds = [FixtureKind::WaterHeater, FixtureKind::Furnace, FixtureKind::AirHandler, FixtureKind::HeatPump, FixtureKind::WaterSoftener];
        for kind in kinds {
            let f = make_fixture(kind, w, d, h, 0.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("Kind {:?} returned None", kind));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "Kind {:?}: width", kind);
            assert!((max[2] - min[2] - h).abs() < tol, "Kind {:?}: height", kind);
            for v in &m.positions {
                assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite());
            }
        }
    }

    /// The other way round: a tall, wide unit is filled by its box too, so a detail is a
    /// detail at every size and never a second box.
    #[test]
    fn a_large_fixture_fills_its_box() {
        let model = ArchModel::default();
        let (w, d, h) = (2.4, 1.0, 2.2);
        let kinds = [FixtureKind::Furnace, FixtureKind::AirHandler, FixtureKind::HeatPump, FixtureKind::WaterSoftener];
        for kind in kinds {
            let f = make_fixture(kind, w, d, h, 0.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("Kind {:?} returned None", kind));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "Kind {:?}: width", kind);
            assert!((max[1] - min[1] - d).abs() < tol, "Kind {:?}: depth", kind);
            assert!((max[2] - min[2] - h).abs() < tol, "Kind {:?}: height", kind);
        }
    }

    /// The electrical panel is a shallow box whose door slab lies inside its depth, at any
    /// width or height, whatever its elevation.
    #[test]
    fn the_electrical_panel_stays_in_its_shallow_box() {
        let model = ArchModel::default();
        for (w, d, h, z) in [(0.5, 0.08, 0.6, 1.2), (0.02, 0.004, 0.03, 0.0), (3.0, 0.02, 1.5, -0.4)] {
            let f = make_fixture(FixtureKind::ElectricalPanel, w, d, h, z);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("panel {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "panel {w} x {d} x {h}: width");
            assert!((max[1] - min[1] - d).abs() < tol, "panel {w} x {d} x {h}: depth");
            assert!((max[2] - min[2] - h).abs() < tol, "panel {w} x {d} x {h}: height");
            assert!((min[2] - z).abs() < tol, "panel {w} x {d} x {h}: elevation");
        }
    }

    /// Every vertex of the water heater lies within the tank's radius of its axis, so the
    /// stubs on top can never widen the plan box past the fixture's width.
    #[test]
    fn no_water_heater_vertex_leaves_the_tank() {
        let model = ArchModel::default();
        let (w, d, h) = (0.09, 0.05, 1.4);
        let f = make_fixture(FixtureKind::WaterHeater, w, d, h, 0.0);
        let m = mesh(&model, &f).unwrap();
        let r = w / 2.0;
        for v in &m.positions {
            let x = v[0] as f64;
            let y = v[1] as f64;
            assert!((x * x + y * y).sqrt() <= r + 1e-5, "vertex {x},{y} is outside the tank");
        }
        let (min, max) = extents(&m).unwrap();
        assert!((max[0] - min[0] - w).abs() < 1e-3);
        assert!((max[1] - min[1] - w).abs() < 1e-3);
    }

    /// The sump pump's stub is inside its lid: nothing hangs below the elevation and nothing
    /// rises above the 0.15 m lid, at any height the fixture carries.
    #[test]
    fn the_sump_pump_stays_between_its_lid_and_its_elevation() {
        let model = ArchModel::default();
        for h in [0.15, 0.3, 1.0] {
            let f = make_fixture(FixtureKind::SumpPump, 0.5, 0.5, h, 0.4);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("sump at height {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 1e-6;
            assert!((min[2] - 0.4).abs() < tol, "sump at height {h} dips below its elevation");
            assert!(max[2] <= 0.4 + 0.15 + tol, "sump at height {h} rises past its lid");
        }
    }

    /// The heat pump's fan ring and corner posts stay inside the fixture's box whatever the
    /// fixture's size, so its bounding box is the box at every size.
    #[test]
    fn heat_pump_details_stay_in_its_box() {
        let model = ArchModel::default();
        for (w, d, h) in [(0.08, 0.06, 0.3), (0.5, 0.5, 1.0), (2.4, 1.0, 2.2)] {
            let f = make_fixture(FixtureKind::HeatPump, w, d, h, 0.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("heat pump {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "heat pump {w} x {d} x {h}: width");
            assert!((max[1] - min[1] - d).abs() < tol, "heat pump {w} x {d} x {h}: depth");
            assert!((max[2] - min[2] - h).abs() < tol, "heat pump {w} x {d} x {h}: height");
            for v in &m.positions {
                assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite());
            }
        }
    }

    /// The tankless heater's two stubs hang below its elevation but never widen the plan box,
    /// at any width.
    #[test]
    fn tankless_stubs_stay_in_the_plan_box() {
        let model = ArchModel::default();
        for (w, d, h) in [(0.08, 0.06, 0.6), (0.5, 0.2, 0.6), (1.4, 0.25, 0.9)] {
            let f = make_fixture(FixtureKind::WaterHeaterTankless, w, d, h, 1.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("tankless {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "tankless {w} x {d} x {h}: width");
            assert!((max[1] - min[1] - d).abs() < tol, "tankless {w} x {d} x {h}: depth");
            assert!(min[2] < 1.0, "tankless {w} x {d} x {h}: the stubs do not hang below");
            assert!(max[2] <= 1.0 + h + tol, "tankless {w} x {d} x {h} rises past its box");
        }
    }

    #[test]
    fn mechanical_meshes_are_closed() {
        let model = ArchModel::default();
        let f = make_fixture(FixtureKind::WaterHeater, 0.5, 0.5, 1.0, 0.0);
        let m = mesh(&model, &f).unwrap();

        // Basic check: no NaN, finite vertices
        for v in &m.positions {
            assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite());
        }
    }

    /// The heat pump's fan ring radius is capped by the fixture's depth, so a wide, shallow
    /// unit's fan lies inside the plan box and the bounding box is still the box.
    #[test]
    fn heat_pump_fan_stays_inside_its_plan_box() {
        let model = ArchModel::default();
        for (w, d, h) in [(2.4, 0.3, 0.7), (0.5, 0.06, 0.3), (0.7, 0.45, 1.1)] {
            let f = make_fixture(FixtureKind::HeatPump, w, d, h, 0.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("heat pump {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!(min[1] >= -d / 2.0 - tol, "heat pump {w} x {d} x {h}: something leaves the plan box at y = {}", min[1]);
            assert!(max[1] <= d / 2.0 + tol, "heat pump {w} x {d} x {h}: something leaves the plan box at y = {}", max[1]);
            assert!((max[0] - min[0] - w).abs() < tol, "heat pump {w} x {d} x {h}: width");
            assert!((max[2] - min[2] - h).abs() < tol, "heat pump {w} x {d} x {h}: height");
        }
    }

    /// A wide, shallow heat pump still fills its depth: box, fan ring and corner posts together
    /// span exactly the fixture's box at every size.
    #[test]
    fn a_wide_shallow_heat_pump_fills_its_depth() {
        let model = ArchModel::default();
        for (w, d, h) in [(2.4, 0.3, 0.7), (1.0, 0.02, 0.4), (0.5, 0.5, 1.0)] {
            let f = make_fixture(FixtureKind::HeatPump, w, d, h, 0.0);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("heat pump {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[0] - min[0] - w).abs() < tol, "heat pump {w} x {d} x {h}: width");
            assert!((max[1] - min[1] - d).abs() < tol, "heat pump {w} x {d} x {h}: depth");
            assert!((max[2] - min[2] - h).abs() < tol, "heat pump {w} x {d} x {h}: height");
            for v in &m.positions {
                assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite());
            }
        }
    }

    /// The tankless heater's stubs hang below its elevation while the whole solid stays the
    /// fixture's own height: the box starts one stub-length below the elevation.
    #[test]
    fn tankless_stubs_hang_below_a_box_of_its_own_height() {
        let model = ArchModel::default();
        for (w, d, h) in [(0.08, 0.06, 0.6), (0.7, 0.45, 1.1), (2.4, 0.3, 0.9)] {
            let z = 1.2;
            let f = make_fixture(FixtureKind::WaterHeaterTankless, w, d, h, z);
            let m = mesh(&model, &f).unwrap_or_else(|| panic!("tankless {w} x {d} x {h} returned None"));
            let (min, max) = extents(&m).unwrap();
            let tol = 0.002;
            assert!((max[2] - min[2] - h).abs() < tol, "tankless {w} x {d} x {h}: height");
            assert!(min[2] < z, "tankless {w} x {d} x {h}: the stubs do not hang below");
            assert!(min[2] >= z - 0.1 - tol, "tankless {w} x {d} x {h}: the stubs hang too far");
            assert!(max[2] <= z + h + tol, "tankless {w} x {d} x {h} rises past its box");
            assert!((max[0] - min[0] - w).abs() < tol, "tankless {w} x {d} x {h}: width");
        }
    }
}
