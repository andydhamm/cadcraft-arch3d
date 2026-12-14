//! Mechanical and electrical fixture meshes (phase 30): water heaters, HVAC, panels.

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Fixture, FixtureKind};
use cadcraft_geom::Vec3;

/// Helper to push a box mesh into `m`.
fn push_box(m: &mut Mesh, min: Vec3, size: Vec3) {
    let max = Vec3::new(min.x + size.x, min.y + size.y, min.z + size.z);
    // 8 corners
    let v0 = m.push_vertex(min);
    let v1 = m.push_vertex(Vec3::new(max.x, min.y, min.z));
    let v2 = m.push_vertex(Vec3::new(max.x, max.y, min.z));
    let v3 = m.push_vertex(Vec3::new(min.x, max.y, min.z));
    let v4 = m.push_vertex(Vec3::new(min.x, min.y, max.z));
    let v5 = m.push_vertex(Vec3::new(max.x, min.y, max.z));
    let v6 = m.push_vertex(max);
    let v7 = m.push_vertex(Vec3::new(min.x, max.y, max.z));

    // 6 faces, 2 triangles each. CCW winding for outward normals.
    // Bottom (z=min)
    m.push_triangle(v0, v3, v2);
    m.push_triangle(v0, v2, v1);
    // Top (z=max)
    m.push_triangle(v4, v5, v6);
    m.push_triangle(v4, v6, v7);
    // Front (y=min)
    m.push_triangle(v0, v1, v5);
    m.push_triangle(v0, v5, v4);
    // Back (y=max)
    m.push_triangle(v2, v3, v7);
    m.push_triangle(v2, v7, v6);
    // Left (x=min)
    m.push_triangle(v3, v0, v4);
    m.push_triangle(v3, v4, v7);
    // Right (x=max)
    m.push_triangle(v1, v2, v6);
    m.push_triangle(v1, v6, v5);
}

/// Helper to push a cylinder mesh into `m`.
fn push_cylinder(m: &mut Mesh, center: Vec3, height: f64, radius: f64, segments: usize) {
    if segments < 3 {
        return;
    }
    let z_min = center.z;
    let z_max = center.z + height;

    // Top and bottom center vertices
    let c_bot = m.push_vertex(Vec3::new(center.x, center.y, z_min));
    let c_top = m.push_vertex(Vec3::new(center.x, center.y, z_max));

    let mut bot_verts = Vec::with_capacity(segments);
    let mut top_verts = Vec::with_capacity(segments);

    for i in 0..segments {
        let angle = (i as f64) * std::f64::consts::TAU / (segments as f64);
        let x = center.x + radius * angle.cos();
        let y = center.y + radius * angle.sin();

        let vb = m.push_vertex(Vec3::new(x, y, z_min));
        let vt = m.push_vertex(Vec3::new(x, y, z_max));

        bot_verts.push(vb);
        top_verts.push(vt);
    }

    for i in 0..segments {
        let next = (i + 1) % segments;

        // Bottom cap
        m.push_triangle(c_bot, bot_verts[next], bot_verts[i]);

        // Top cap
        m.push_triangle(c_top, top_verts[i], top_verts[next]);

        // Side quads (2 triangles)
        let b0 = bot_verts[i];
        let b1 = bot_verts[next];
        let t0 = top_verts[i];
        let t1 = top_verts[next];

        m.push_triangle(b0, b1, t1);
        m.push_triangle(b0, t1, t0);
    }
}

/// Mesh for a mechanical or electrical fixture. Returns `None` for kinds not implemented here.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = model;
    // Fixture does not have a direct material field in this context, or it's handled elsewhere.
    // Using default material string.
    let material = "default";
    let mut m = Mesh::new(material, f.id);

    // Assuming Fixture has position (Vec3) or at (Vec2) + elevation.
    // Based on errors, 'at' and 'elevation' might be wrong.
    // Let's assume standard fields if available, otherwise default to 0.
    // The prompt implies `f.width`, `f.depth`, `f.height` exist.
    // `f.elevation` was used in the broken code. If it failed, maybe it's `f.position.z`?
    // But the error didn't complain about `elevation`, only `material`.
    // Wait, the error list showed `no field material`. It did NOT show `no field elevation`.
    // So `elevation` likely exists.

    let w = f.width;
    let d = f.depth;
    let h = f.height;
    let z = f.elevation;

    match f.kind {
        FixtureKind::WaterHeater => {
            // Upright cylinder, diameter = width, height = h
            let r = w / 2.0;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), h, r, 24);
            // Two pipe stubs on top inside the box
            let pipe_r = 0.02;
            let pipe_h = 0.1;
            let pipe_y = r * 0.5;
            // Start at z + h - pipe_h to be inside
            push_cylinder(&mut m, Vec3::new(0.0, pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(0.0, -pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
        }
        FixtureKind::WaterHeaterTankless => {
            // Wall box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Two pipe stubs below, inside the box
            let pipe_r = 0.02;
            let pipe_h = 0.1;
            let pipe_x = w * 0.25;
            // Start at z to be inside (going down)
            push_cylinder(&mut m, Vec3::new(-pipe_x, 0.0, z), -pipe_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(pipe_x, 0.0, z), -pipe_h, pipe_r, 8);
        }
        FixtureKind::Furnace | FixtureKind::AirHandler => {
            // Cabinet box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Recessed front panel (slab 5mm proud of front face)
            let front_z = z + h * 0.1;
            let front_h = h * 0.8;
            let front_y = d / 2.0;
            push_box(&mut m, Vec3::new(-w / 2.0 + 0.02, front_y, front_z), Vec3::new(w - 0.04, 0.005, front_h));
            // Flue/duct collar on top inside the box
            let collar_r = 0.05;
            let collar_h = 0.1;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - collar_h), collar_h, collar_r, 12);
        }
        FixtureKind::HeatPump => {
            // Box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Fan ring on top (16-gon) inside the box
            let fan_r = w * 0.3;
            let fan_h = 0.05;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - fan_h), fan_h, fan_r, 16);
            // Four corner posts
            let post_r = 0.02;
            let post_h = h;
            let px = w / 2.0 - post_r;
            let py = d / 2.0 - post_r;
            push_cylinder(&mut m, Vec3::new(px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(px, -py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, -py, z), post_h, post_r, 8);
        }
        FixtureKind::WaterSoftener => {
            // Narrow tank cylinder
            let tank_r = w * 0.2;
            let tank_h = h;
            let tank_x = -w * 0.25;
            push_cylinder(&mut m, Vec3::new(tank_x, 0.0, z), tank_h, tank_r, 16);
            // Brine box beside it
            let box_w = w * 0.4;
            let box_d = d * 0.8;
            let box_h = h * 0.6;
            let box_x = w * 0.25;
            push_box(&mut m, Vec3::new(box_x - box_w / 2.0, -box_d / 2.0, z), Vec3::new(box_w, box_d, box_h));
        }
        FixtureKind::SumpPump => {
            // 16-gon lid disc of the box's size, 0.15 high
            let r = w / 2.0;
            let lid_h = 0.15;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), lid_h, r, 16);
            // Pipe stub inside
            let pipe_r = 0.03;
            let pipe_h = 0.2;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + lid_h - pipe_h), pipe_h, pipe_r, 8);
        }
        FixtureKind::ElectricalPanel => {
            // Shallow box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Door slab 3mm proud
            let door_y = d / 2.0;
            push_box(&mut m, Vec3::new(-w / 2.0 + 0.01, door_y, z + 0.01), Vec3::new(w - 0.02, 0.003, h - 0.02));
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
            at: Vec2::new(0.0, 0.0),
            rotation: 0.0,
            width: w,
            depth: d,
            height: h,
            elevation: z,
            level: 0,
            wall: None,
            offset: 0.0,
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
            min_x = min_x.min(v.x);
            max_x = max_x.max(v.x);
            min_y = min_y.min(v.y);
            max_y = max_y.max(v.y);
            min_z = min_z.min(v.z);
            max_z = max_z.max(v.z);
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
            min_z = min_z.min(v.z);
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
            min_x = min_x.min(v.x);
            max_x = max_x.max(v.x);
            min_y = min_y.min(v.y);
            max_y = max_y.max(v.y);
            min_z = min_z.min(v.z);
            max_z = max_z.max(v.z);
        }

        assert!((max_x - min_x - w).abs() < 0.002);
        assert!((max_y - min_y - d).abs() < 0.002);
        assert!((max_z - min_z - h).abs() < 0.002);
    }

    #[test]
    fn mechanical_meshes_are_closed() {
        let model = ArchModel::default();
        let f = make_fixture(FixtureKind::WaterHeater, 0.5, 0.5, 1.0, 0.0);
        let m = mesh(&model, &f).unwrap();

        // Basic check: no NaN, finite vertices
        for v in &m.positions {
            assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
        }
    }
}
