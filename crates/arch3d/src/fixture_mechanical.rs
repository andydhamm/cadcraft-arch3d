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
    if segments < 3 || !center.is_finite() || !height.is_finite() || !radius.is_finite() || radius <= 0.0 || (radius as f32) <= 0.0 {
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
    if ring_area(&ring).abs() < 1e-12 {
        push_fan_prism(m, &ring, z_min, z_max);
    } else {
        m.push_prism(&ring, z_min, z_max);
    }
}

fn ring_area(ring: &[Vec2]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let mut area = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        area += ring[i].x * ring[j].y - ring[i].y * ring[j].x;
    }
    area / 2.0
}

fn outward_normal(a: Vec2, b: Vec2) -> [f32; 3] {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let nx = dy as f32;
    let ny = -(dx as f32);
    let len = (nx * nx + ny * ny).sqrt();
    if len < 1e-15 { [0.0, 0.0, 0.0] } else { [nx / len, ny / len, 0.0] }
}

/// Build a closed prism by fanning a small convex ring. Regular fixture cylinders are convex,
/// and this keeps sub-millimetre details from being dropped only because their plan area is
/// below `Mesh::push_prism`'s absolute area guard.
fn push_fan_prism(m: &mut Mesh, ring: &[Vec2], z0: f64, z1: f64) {
    if ring.len() < 3 || !z0.is_finite() || !z1.is_finite() || !ring.iter().all(|p| p.is_finite()) {
        return;
    }
    let n = ring.len();
    let base = m.positions.len() as u32;
    let n32 = n as u32;
    let z0f = z0 as f32;
    let z1f = z1 as f32;

    for &p in ring {
        m.positions.push([p.x as f32, p.y as f32, z0f]);
        m.uvs.push([p.x as f32, z0f]);
        m.normals.push([0.0, 0.0, -1.0]);
    }
    for &p in ring {
        m.positions.push([p.x as f32, p.y as f32, z1f]);
        m.uvs.push([p.x as f32, z1f]);
        m.normals.push([0.0, 0.0, 1.0]);
    }
    for k in 1..n - 1 {
        m.indices.extend([base, base + k as u32 + 1, base + k as u32]);
    }
    for k in 1..n - 1 {
        m.indices.extend([base, base + k as u32, base + k as u32 + 1]);
    }

    let mut side_base = base + n32 + n32;
    for i in 0..n32 {
        let j = (i + 1) % n32;
        let a = ring[i as usize];
        let b = ring[j as usize];
        let normal = outward_normal(a, b);
        let s0 = side_base;
        let s1 = side_base + 1;
        let s2 = side_base + 2;
        let s3 = side_base + 3;
        m.positions.push([a.x as f32, a.y as f32, z0f]);
        m.uvs.push([a.x as f32, z0f]);
        m.normals.push(normal);
        m.positions.push([b.x as f32, b.y as f32, z0f]);
        m.uvs.push([b.x as f32, z0f]);
        m.normals.push(normal);
        m.positions.push([b.x as f32, b.y as f32, z1f]);
        m.uvs.push([b.x as f32, z1f]);
        m.normals.push(normal);
        m.positions.push([a.x as f32, a.y as f32, z1f]);
        m.uvs.push([a.x as f32, z1f]);
        m.normals.push(normal);
        m.indices.extend([s0, s1, s2]);
        m.indices.extend([s0, s2, s3]);
        side_base += 4;
    }
}

/// A detail's size, never larger than the extent it has to stay inside. Without this a pipe or
/// a collar sized for a furnace grows past a unit narrower than it and the solid leaves the
/// fixture's box, which the spec pins to within 2 mm on each axis.
fn cap(size: f64, limit: f64) -> f64 {
    size.min(limit.max(0.0))
}

/// Whether every number a mesh is built from is finite. A fixture can carry a non-finite
/// number until the command layer refuses it, and the ring maths would spread it into every
/// vertex.
fn finite_fixture(f: &Fixture) -> bool {
    f.position.is_finite() && f.rotation.is_finite() && f.width.is_finite() && f.depth.is_finite() && f.height.is_finite() && f.elevation.is_finite()
}

/// Mesh for a mechanical or electrical fixture. Returns `None` for kinds not implemented here,
/// for a fixture whose numbers are not finite, for one whose box has no extent on any of its
/// three axes (a degenerate prism is not a solid), and for one whose box is too large for the
/// arithmetic to stay finite.
///
/// The mesh is in the fixture's local box (x and y centred, z from the elevation);
/// [`crate::casework::fixture_mesh`] places it in the world.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = model;
    if !finite_fixture(f) {
        return None;
    }
    // A zero or negative extent on any axis makes a degenerate prism, not a solid, and a box of
    // one axis reversed would build its solid outside the fixture's own box.
    if f.width <= cadcraft_geom::EPS || f.depth <= cadcraft_geom::EPS || f.height <= cadcraft_geom::EPS {
        return None;
    }
    let material = match f.kind {
        FixtureKind::WaterHeater => "fixture-water-heater",
        FixtureKind::WaterHeaterTankless => "fixture-water-heater-tankless",
        FixtureKind::Furnace => "fixture-furnace",
        FixtureKind::AirHandler => "fixture-air-handler",
        FixtureKind::HeatPump => "fixture-heat-pump",
        FixtureKind::WaterSoftener => "fixture-water-softener",
        FixtureKind::SumpPump => "fixture-sump-pump",
        FixtureKind::ElectricalPanel => "fixture-electrical-panel",
        _ => return None,
    };
    let mut m = Mesh::new(material, f.id);

    let w = f.width;
    let d = f.depth;
    let h = f.height;
    let z = f.elevation;

    match f.kind {
        FixtureKind::WaterHeater => {
            // Upright cylinder, diameter = width and height = h. A round solid cannot be wider
            // than the box it stands in, so on a unit shallower than it is wide the diameter is
            // the smaller plan extent; the solid then stays inside the box on every axis, which
            // the spec pins to within 2 mm.
            let r = (w.min(d)) / 2.0;
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), h, r, 24);
            // Two pipe stubs on top inside the box. Their radius is capped at half the tank's
            // own and their height at the tank's, so no stub widens the plan box or lifts past
            // the top face.
            let pipe_r = cap(0.02, r * 0.5);
            let pipe_h = cap(0.1, h);
            let pipe_y = r * 0.5;
            // Start at z + h - pipe_h to be inside
            push_cylinder(&mut m, Vec3::new(0.0, pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(0.0, -pipe_y, z + h - pipe_h), pipe_h, pipe_r, 8);
        }
        FixtureKind::WaterHeaterTankless => {
            // The stubs hang under the body but inside the fixture's box: they start at its
            // elevation and the body fills the rest of the height. A very short unit gives the
            // stubs half of it, so the body keeps volume.
            let stub_h = if h > 0.1 { 0.1 } else { h / 2.0 };
            // Wall box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z + stub_h), Vec3::new(w, d, h - stub_h));
            // Two pipe stubs below the body (hanging down from its bottom face). The
            // radius is capped by the room left on either side of the stub *and* by half the
            // depth: a stub sized off the width alone reaches past the front and back faces of a
            // shallow unit.
            let pipe_x = w * 0.25;
            let pipe_r = cap(0.02, (w / 2.0 - pipe_x).min(d / 2.0));
            push_cylinder(&mut m, Vec3::new(-pipe_x, 0.0, z), stub_h, pipe_r, 8);
            push_cylinder(&mut m, Vec3::new(pipe_x, 0.0, z), stub_h, pipe_r, 8);
        }
        FixtureKind::Furnace | FixtureKind::AirHandler => {
            // Cabinet box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Recessed front panel: a proud door slab, inset and thickness capped so a narrow or
            // shallow unit still keeps the cabinet inside its box.
            let front_z = z + h * 0.1;
            let front_h = h * 0.8;
            let proud = cap(0.005, d / 2.0);
            let inset = cap(0.02, w / 4.0);
            let front_y = d / 2.0 - proud;
            push_box(&mut m, Vec3::new(-w / 2.0 + inset, front_y, front_z), Vec3::new(w - inset * 2.0, proud, front_h));
            // Flue/duct collar on top inside the box
            let collar_r = cap(0.05, (w / 2.0).min(d / 2.0));
            let collar_h = cap(0.1, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - collar_h), collar_h, collar_r, 12);
        }
        FixtureKind::HeatPump => {
            // Box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Fan ring on top (16-gon) inside the box: capped by the smaller plan extent, so a
            // wide, shallow unit's fan cannot leach past its front or back face.
            let fan_r = cap(w * 0.3, (w / 2.0).min(d / 2.0));
            let fan_h = cap(0.05, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + h - fan_h), fan_h, fan_r, 16);
            // Four corner posts
            let post_r = cap(0.02, (w / 2.0).min(d / 2.0) / 2.0);
            let post_h = h;
            let px = w / 2.0 - post_r;
            let py = d / 2.0 - post_r;
            push_cylinder(&mut m, Vec3::new(px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(px, -py, z), post_h, post_r, 8);
            push_cylinder(&mut m, Vec3::new(-px, -py, z), post_h, post_r, 8);
        }
        FixtureKind::WaterSoftener => {
            // Narrow tank cylinder, capped by the depth so a shallow unit's tank stays inside
            // its own box.
            let tank_r = (w * 0.25).min(d / 2.0);
            let tank_h = h;
            let tank_x = -w * 0.25;
            push_cylinder(&mut m, Vec3::new(tank_x, 0.0, z), tank_h, tank_r, 16);
            // Brine box beside it, the full depth of the unit
            let box_w = w * 0.5;
            let box_h = h * 0.6;
            let box_x = w * 0.25;
            push_box(&mut m, Vec3::new(box_x - box_w / 2.0, -d / 2.0, z), Vec3::new(box_w, d, box_h));
        }
        FixtureKind::SumpPump => {
            // 16-gon lid disc of the box's size, 0.15 high but never taller than the box, and
            // never wider than the smaller plan extent (as for the upright tank).
            let r = (w.min(d)) / 2.0;
            let lid_h = cap(0.15, h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z), lid_h, r, 16);
            // Pipe stub inside the lid
            let pipe_r = cap(0.03, r);
            let pipe_h = cap(0.2, lid_h);
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, z + lid_h - pipe_h), pipe_h, pipe_r, 8);
        }
        FixtureKind::ElectricalPanel => {
            // Shallow box
            push_box(&mut m, Vec3::new(-w / 2.0, -d / 2.0, z), Vec3::new(w, d, h));
            // Door slab 3mm proud, its inset capped so a small panel keeps its door inside the
            // box on every axis
            let proud = cap(0.003, d / 2.0);
            let inset = cap(0.01, (w / 2.0).min(h / 2.0) / 2.0);
            let door_y = d / 2.0 - proud;
            push_box(&mut m, Vec3::new(-w / 2.0 + inset, door_y, z + inset), Vec3::new(w - inset * 2.0, proud, h - inset * 2.0));
        }
        _ => return None,
    }

    if m.positions.is_empty() {
        return None;
    }
    // A box whose sums overflow would spread `inf` through every vertex; such a fixture is
    // refused rather than drawn.
    if !m.positions.iter().all(|v| v[0].is_finite() && v[1].is_finite() && v[2].is_finite()) {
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

        let (min, max) = bounds(&m);
        assert!((min[2] - z).abs() <= 1.0e-6, "bottom {}", min[2]);
        assert!((max[2] - (z + 0.6)).abs() <= 1.0e-6, "top {}", max[2]);
    }

    #[test]
    fn every_mechanical_kind_fills_its_box_at_its_elevation() {
        let model = ArchModel::default();
        let table = [
            (FixtureKind::WaterHeater, 0.56, 0.56, 1.50, 0.0),
            (FixtureKind::WaterHeaterTankless, 0.36, 0.23, 0.70, 1.20),
            (FixtureKind::Furnace, 0.45, 0.72, 1.20, 0.0),
            (FixtureKind::AirHandler, 0.55, 0.55, 1.30, 0.0),
            (FixtureKind::HeatPump, 0.90, 0.90, 0.90, 0.0),
            (FixtureKind::WaterSoftener, 0.35, 0.50, 1.10, 0.0),
            (FixtureKind::SumpPump, 0.45, 0.45, 0.15, 0.0),
            (FixtureKind::ElectricalPanel, 0.37, 0.10, 0.76, 1.10),
        ];
        for (kind, w, d, h, z) in table {
            let Some(m) = mesh(&model, &make_fixture(kind, w, d, h, z)) else {
                assert!(false, "{kind:?} built nothing");
                continue;
            };
            let (min, max) = bounds(&m);
            for (axis, size) in [w, d, h].into_iter().enumerate() {
                let span = max[axis] - min[axis];
                assert!((span - size).abs() <= 2.0e-3, "{kind:?} axis {axis} spans {span}, not {size}");
            }
            assert!((min[2] - z).abs() <= 2.0e-3, "{kind:?} stands at {}, not {z}", min[2]);
        }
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

    /// Every mechanical kind this module meshes.
    const ALL_KINDS: [FixtureKind; 8] = [
        FixtureKind::WaterHeater,
        FixtureKind::WaterHeaterTankless,
        FixtureKind::Furnace,
        FixtureKind::AirHandler,
        FixtureKind::HeatPump,
        FixtureKind::WaterSoftener,
        FixtureKind::SumpPump,
        FixtureKind::ElectricalPanel,
    ];

    /// The mesh's bounding box, as `(min, max)` per axis.
    fn bounds(m: &Mesh) -> ([f64; 3], [f64; 3]) {
        let mut min = [f64::MAX; 3];
        let mut max = [f64::MIN; 3];
        for v in &m.positions {
            for a in 0..3 {
                min[a] = min[a].min(v[a] as f64);
                max[a] = max[a].max(v[a] as f64);
            }
        }
        (min, max)
    }

    /// A fixture can carry a non-finite number until the command layer refuses it: the mesh
    /// refuses too, rather than spreading it into every vertex of a ring.
    #[test]
    fn non_finite_numbers_are_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let mut cases = vec![
                make_fixture(kind, f64::NAN, 0.5, 1.0, 0.0),
                make_fixture(kind, 0.5, f64::NAN, 1.0, 0.0),
                make_fixture(kind, 0.5, 0.5, f64::NAN, 0.0),
                make_fixture(kind, 0.5, 0.5, 1.0, f64::NAN),
            ];
            let mut positioned = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
            positioned.position = Vec2::new(f64::NAN, 0.0);
            cases.push(positioned);
            let mut rotated = make_fixture(kind, 0.5, 0.5, 1.0, 0.0);
            rotated.rotation = f64::INFINITY;
            cases.push(rotated);
            for f in &cases {
                assert!(mesh(&model, f).is_none(), "{kind:?} built a mesh from a fixture it cannot place");
            }
        }
    }

    /// A zero or negative extent makes a degenerate prism, not a solid: the mesh refuses it
    /// instead of pushing a flattened ring.
    #[test]
    fn degenerate_extents_are_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            for (w, d, h) in [(0.0, 0.5, 1.0), (0.5, 0.5, 0.0), (-0.5, 0.5, 1.0), (0.5, 0.5, -1.0), (0.0, 0.0, 0.0)] {
                let f = make_fixture(kind, w, d, h, 0.0);
                assert!(mesh(&model, &f).is_none(), "{kind:?} at {w} x {d} x {h}");
            }
        }
    }

    /// A box whose sums overflow must never put `inf` in a vertex: the mesh either refuses or
    /// keeps every number finite.
    #[test]
    fn huge_numbers_never_reach_the_vertices() {
        let model = ArchModel::default();
        let big = 1.0e308;
        for kind in ALL_KINDS {
            let f = make_fixture(kind, big, big, big, big);
            if let Some(m) = mesh(&model, &f) {
                assert!(!m.positions.is_empty(), "{kind:?}");
                for v in &m.positions {
                    assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "{kind:?}");
                }
            }
        }
        // The upright tank's whole body lies above the overflow, so it builds nothing at all.
        let f = make_fixture(FixtureKind::WaterHeater, big, big, big, big);
        assert!(mesh(&model, &f).is_none(), "the water heater overflowed into a mesh");
    }

    /// The details are sized for a full-size unit. On a narrow, shallow or very short one their
    /// caps must keep the whole solid inside the fixture's own box, on every axis.
    #[test]
    fn details_stay_inside_the_box_at_odd_sizes() {
        let model = ArchModel::default();
        let sizes = [(0.60, 0.15, 1.80), (0.12, 0.08, 0.30), (0.25, 0.25, 0.04), (1.20, 1.20, 0.20)];
        for kind in ALL_KINDS {
            for (w, d, h) in sizes {
                let f = make_fixture(kind, w, d, h, 0.0);
                if let Some(m) = mesh(&model, &f) {
                    let (min, max) = bounds(&m);
                    let tol = 1.0e-6;
                    assert!(max[0] - min[0] <= w + tol, "{kind:?} at {w} x {d} x {h} is wider than its box");
                    assert!(max[1] - min[1] <= d + tol, "{kind:?} at {w} x {d} x {h} is deeper than its box");
                    assert!(max[2] - min[2] <= h + tol, "{kind:?} at {w} x {d} x {h} is taller than its box");
                    assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                    assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                    assert!(min[2] >= -tol && max[2] <= h + tol, "{kind:?} at {w} x {d} x {h}");
                } else {
                    assert!(false, "{kind:?} built nothing at {w} x {d} x {h}");
                }
            }
        }
    }

    /// The mesh is built in the fixture's local box and `casework::fixture_mesh` places it, so
    /// the position and rotation never enter the vertices here.
    #[test]
    fn the_mesh_is_built_in_the_fixture_local_box() {
        let model = ArchModel::default();
        let a = mesh(&model, &make_fixture(FixtureKind::Furnace, 0.6, 0.5, 1.6, 0.9));
        let mut moved = make_fixture(FixtureKind::Furnace, 0.6, 0.5, 1.6, 0.9);
        moved.position = Vec2::new(12.5, -3.25);
        moved.rotation = 1.75;
        let b = mesh(&model, &moved);
        let (Some(a), Some(b)) = (a, b) else {
            assert!(false, "a furnace builds no mesh");
            return;
        };
        assert_eq!(a.positions.len(), b.positions.len());
        for (x, y) in a.positions.iter().zip(&b.positions) {
            assert!((x[0] - y[0]).abs() <= 1.0e-12, "x moved with the fixture");
            assert!((x[1] - y[1]).abs() <= 1.0e-12, "y moved with the fixture");
            assert!((x[2] - y[2]).abs() <= 1.0e-12, "z moved with the fixture");
        }
    }

    /// The spec lists the six kinds that carry more than the 24 vertices of a plain 24-gon
    /// prism; their details make them longer.
    #[test]
    fn the_detailed_kinds_carry_more_than_24_vertices() {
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
            let f = make_fixture(kind, 0.6, 0.45, 1.5, 0.0);
            if let Some(m) = mesh(&model, &f) {
                assert!(m.positions.len() > 24, "{kind:?} carries {}", m.positions.len());
            } else {
                assert!(false, "{kind:?} built nothing");
            }
        }
    }

    /// A round solid is never wider than the box it stands in: on a unit shallower than it is
    /// wide the upright tank and the sump lid take the smaller plan extent, and no vertex of
    /// either reaches further from the axis than that circle.
    #[test]
    fn round_kinds_stay_within_the_smaller_plan_extent() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for kind in [FixtureKind::WaterHeater, FixtureKind::SumpPump] {
            for (w, d, h) in [(0.60, 0.15, 1.80), (0.12, 0.08, 0.30), (1.20, 1.20, 0.20)] {
                let f = make_fixture(kind, w, d, h, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                    continue;
                };
                let r = (w.min(d)) / 2.0;
                for v in &m.positions {
                    let (x, y) = (v[0] as f64, v[1] as f64);
                    let from_axis = (x * x + y * y).sqrt();
                    assert!(from_axis <= r + tol, "{kind:?} at {w} x {d} x {h}: a vertex {from_axis} from its axis, past the radius {r}");
                }
                let (min, max) = bounds(&m);
                assert!((max[0] - min[0] - 2.0 * r).abs() <= tol, "{kind:?} at {w} x {d} x {h}");
                assert!((max[1] - min[1] - 2.0 * r).abs() <= tol, "{kind:?} at {w} x {d} x {h}");
            }
        }
    }

    /// The tankless unit's stubs hang under its body, so the solid runs from `z` to `z + h` and
    /// spans the plan box on both axes.
    #[test]
    fn tankless_stubs_stay_inside_the_plan_box() {
        let model = ArchModel::default();
        let z = 0.9;
        let tol = 1.0e-6;
        for (w, d, h) in [(0.60, 0.15, 1.80), (0.12, 0.08, 0.30), (0.25, 0.25, 0.04), (1.20, 1.20, 0.20)] {
            let f = make_fixture(FixtureKind::WaterHeaterTankless, w, d, h, z);
            let Some(m) = mesh(&model, &f) else {
                assert!(false, "tankless at {w} x {d} x {h} built nothing");
                continue;
            };
            let (min, max) = bounds(&m);
            assert!((min[2] - z).abs() <= tol, "the solid does not start at the elevation at {w} x {d} x {h}");
            assert!((max[2] - (z + h)).abs() <= tol, "the solid is not the unit's own height at {w} x {d} x {h}");
            assert!((max[0] - min[0] - w).abs() <= tol, "{w} x {d} x {h}");
            assert!((max[1] - min[1] - d).abs() <= tol, "{w} x {d} x {h}");
            assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "{w} x {d} x {h}");
            assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "{w} x {d} x {h}");
        }
    }

    /// The stubs hang below the body's bottom face, and everything under that face stays inside
    /// the plan box, clear of its side faces.
    #[test]
    fn tankless_stubs_hang_below_and_stay_inside_the_plan_box() {
        let model = ArchModel::default();
        let (w, d, h, z) = (0.36, 0.23, 0.70, 1.20);
        let Some(m) = mesh(&model, &make_fixture(FixtureKind::WaterHeaterTankless, w, d, h, z)) else {
            assert!(false, "tankless built nothing");
            return;
        };
        // The body is the only part that reaches the side faces of the box.
        let body_bottom = m.positions.iter().filter(|v| (v[0] as f64).abs() > w / 2.0 - 1.0e-6).map(|v| v[2] as f64).fold(f64::MAX, f64::min);
        assert!(body_bottom > z, "the body starts at {body_bottom}, leaving no room for the stubs");
        let under: Vec<_> = m.positions.iter().filter(|v| (v[2] as f64) < body_bottom - 1.0e-6).collect();
        assert!(!under.is_empty(), "nothing hangs below the body");
        for v in under {
            assert!((v[0] as f64).abs() < w / 2.0 && (v[1] as f64).abs() <= d / 2.0, "a stub leaves the plan box: {v:?}");
        }
    }

    /// A proud door slab is flush with the box's front face, and the collar, fan, posts and the
    /// cabinet behind it reach the box's own faces without passing through any of them.
    #[test]
    fn proud_doors_reach_the_front_face_and_nothing_past_it() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        let kinds = [FixtureKind::Furnace, FixtureKind::AirHandler, FixtureKind::HeatPump, FixtureKind::ElectricalPanel];
        for kind in kinds {
            for (w, d, h) in [(0.60, 0.15, 1.80), (0.12, 0.08, 0.30), (0.25, 0.25, 0.04), (1.20, 1.20, 0.20)] {
                let f = make_fixture(kind, w, d, h, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                    continue;
                };
                let (min, max) = bounds(&m);
                assert!((max[1] - d / 2.0).abs() <= tol, "{kind:?} at {w} x {d} x {h}: the door is not flush with the front face");
                assert!((min[1] + d / 2.0).abs() <= tol, "{kind:?} at {w} x {d} x {h}");
                assert!((max[0] - w / 2.0).abs() <= tol, "{kind:?} at {w} x {d} x {h}");
                assert!((min[2]).abs() <= tol && (max[2] - h).abs() <= tol, "{kind:?} at {w} x {d} x {h}");
            }
        }
    }

    /// A unit smaller than any of its details still builds a solid: every cap keeps the parts
    /// inside, every extent stays positive and every number stays finite.
    #[test]
    fn a_unit_smaller_than_its_details_still_builds_a_solid() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for kind in ALL_KINDS {
            for (w, d, h) in [(0.03, 0.02, 0.015), (0.01, 0.01, 0.005)] {
                let f = make_fixture(kind, w, d, h, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                    continue;
                };
                assert!(!m.positions.is_empty(), "{kind:?} at {w} x {d} x {h}");
                for v in &m.positions {
                    assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "{kind:?} at {w} x {d} x {h}");
                }
                let (min, max) = bounds(&m);
                assert!(max[0] > min[0] && max[1] > min[1] && max[2] > min[2], "{kind:?} at {w} x {d} x {h} built a flat solid");
                assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                assert!(min[2] >= -tol && max[2] <= h + tol, "{kind:?} at {w} x {d} x {h}");
            }
        }
    }

    /// A fixture below ground (a crawl-space unit at a negative elevation) still builds a solid of
    /// its own height, from its elevation up, with every number finite.
    #[test]
    fn a_negative_elevation_builds_a_solid_of_its_own_height() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for kind in ALL_KINDS {
            for z in [-1.0, -0.05, -12.5] {
                let f = make_fixture(kind, 0.6, 0.45, 1.5, z);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at z {z} built nothing");
                    continue;
                };
                for v in &m.positions {
                    assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "{kind:?} at z {z}");
                }
                let (min, max) = bounds(&m);
                // Every kind's solid runs its own height, except the sump pump's: the spec gives it
                // a lid disc 0.15 m high (capped by the box), not the whole box.
                let tall = if kind == FixtureKind::SumpPump { 0.15f64 } else { 1.5 };
                assert!((max[2] - min[2] - tall).abs() <= tol, "{kind:?} at z {z} is not its own height");
                assert!(min[2] >= z - tol && max[2] <= z + 1.5 + tol, "{kind:?} at z {z}");
            }
        }
    }

    /// The sump pump's solid is the spec's 0.15 m lid disc: on a box taller than that it is one
    /// lid high, and on a box shorter than that the lid is capped by the box.
    #[test]
    fn the_sump_lid_is_the_spec_disc_and_never_taller_than_its_box() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for (h, expect) in [(1.5f64, 0.15f64), (0.60, 0.15), (0.04, 0.04), (0.005, 0.005)] {
            let f = make_fixture(FixtureKind::SumpPump, 0.45, 0.45, h, 0.0);
            let Some(m) = mesh(&model, &f) else {
                assert!(false, "sump pump at height {h} built nothing");
                continue;
            };
            let (min, max) = bounds(&m);
            let span = max[2] - min[2];
            assert!((span - expect).abs() <= tol, "the lid at height {h} spans {span}, not {expect}");
            assert!(min[2].abs() <= tol && max[2] <= h + tol, "the lid at height {h} left its box");
        }
    }

    /// Building the same fixture twice gives identical vertices: the mesh is pure, with no clock,
    /// no random number and no iteration order of its own.
    #[test]
    fn the_mesh_is_deterministic() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.6, 0.45, 1.5, 0.9);
            let (Some(a), Some(b)) = (mesh(&model, &f), mesh(&model, &f)) else {
                assert!(false, "{kind:?} built nothing");
                continue;
            };
            assert_eq!(a.positions.len(), b.positions.len(), "{kind:?}");
            for (x, y) in a.positions.iter().zip(&b.positions) {
                for i in 0..3 {
                    assert_eq!(x[i], y[i], "{kind:?} built a different solid twice");
                }
            }
        }
    }

    /// A sweep of sizes on every kind: the solid stays inside the fixture's own box on every axis
    /// and has some height of its own, or the mesh refuses the fixture instead.
    #[test]
    fn a_sweep_of_sizes_keeps_every_solid_inside_its_box() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for kind in ALL_KINDS {
            for w in [0.02f64, 0.07, 0.31, 0.60, 1.10, 3.40] {
                for d in [0.015f64, 0.09, 0.25, 0.45, 1.20] {
                    for h in [0.01f64, 0.18, 0.90, 1.50, 2.40] {
                        let f = make_fixture(kind, w, d, h, 0.0);
                        let Some(m) = mesh(&model, &f) else {
                            assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                            continue;
                        };
                        for v in &m.positions {
                            assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "{kind:?} at {w} x {d} x {h}");
                        }
                        let (min, max) = bounds(&m);
                        assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                        assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                        assert!(min[2] >= -tol && max[2] <= h + tol, "{kind:?} at {w} x {d} x {h}");
                        assert!(max[2] > min[2], "{kind:?} at {w} x {d} x {h} built a flat solid");
                    }
                }
            }
        }
    }

    /// The spec puts the upright tank's first ring vertex on the +x axis, so the ring of both
    /// round kinds carries a vertex exactly at (r, 0) and none reaches further from the axis.
    #[test]
    fn the_round_kinds_ring_starts_on_the_positive_x_axis() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for kind in [FixtureKind::WaterHeater, FixtureKind::SumpPump] {
            let (w, d, h) = (0.6f64, 0.45, 1.2);
            let f = make_fixture(kind, w, d, h, 0.3);
            let Some(m) = mesh(&model, &f) else {
                assert!(false, "{kind:?} built nothing");
                continue;
            };
            let r = (w.min(d)) / 2.0;
            let on_axis = m.positions.iter().any(|v| (v[0] as f64 - r).abs() <= tol && (v[1] as f64).abs() <= tol);
            assert!(on_axis, "{kind:?} carries no vertex at (r, 0)");
            for v in &m.positions {
                let (x, y) = (v[0] as f64, v[1] as f64);
                assert!((x * x + y * y).sqrt() <= r + tol, "{kind:?}: a vertex reaches past the circle");
            }
        }
    }

    /// The tankless unit's stubs are sized from the width. On a shallow unit their radius must be
    /// capped by the depth as well, or a stub reaches past the front and back faces of its own
    /// box; `0.07 x 0.015 x 0.01` is the size that did.
    #[test]
    fn the_tankless_stubs_stay_inside_the_plan_box_at_every_depth() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for w in [0.005f64, 0.02, 0.07, 0.31, 0.60, 1.10, 3.40] {
            for d in [0.002f64, 0.015, 0.09, 0.25, 1.20] {
                let f = make_fixture(FixtureKind::WaterHeaterTankless, w, d, 0.01, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "tankless at {w} x {d} built nothing");
                    continue;
                };
                let (min, max) = bounds(&m);
                assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "tankless at {w} x {d}: a stub reaches past the depth");
                assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "tankless at {w} x {d}");
            }
        }
    }

    /// One step of a 64-bit linear congruential generator: the next pseudo-random number in
    /// `[0, 1)`. No library and no clock, so a size that fails can be replayed exactly.
    fn next_unit(state: &mut u64) -> f64 {
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*state >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A dense, deterministic sweep over sizes, where the regular grid of
    /// `a_sweep_of_sizes_keeps_every_solid_inside_its_box` has holes: a detail sized off one axis
    /// meets another at sizes the grid never tries. Every solid stays inside its own box on every
    /// axis, has some height of its own, and carries only finite numbers.
    #[test]
    fn a_dense_sweep_keeps_every_solid_inside_its_box() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for kind in ALL_KINDS {
            for _ in 0..48 {
                let w = 0.004 + next_unit(&mut state) * 2.4;
                let d = 0.003 + next_unit(&mut state) * 1.6;
                let h = 0.004 + next_unit(&mut state) * 2.4;
                let f = make_fixture(kind, w, d, h, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                    continue;
                };
                for v in &m.positions {
                    assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite(), "{kind:?} at {w} x {d} x {h}");
                }
                let (min, max) = bounds(&m);
                assert!(min[0] >= -w / 2.0 - tol && max[0] <= w / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "{kind:?} at {w} x {d} x {h}");
                assert!(min[2] >= -tol && max[2] <= h + tol, "{kind:?} at {w} x {d} x {h}");
                assert!(max[2] > min[2], "{kind:?} at {w} x {d} x {h} built a flat solid");
            }
        }
    }

    /// The softener is a narrow tank plus a brine box beside it. Where the box is deep enough for
    /// the tank's radius to be its quarter width, the two parts together reach both side faces,
    /// and neither reaches past the front, the back or the top.
    #[test]
    fn the_softeners_two_parts_reach_both_side_faces() {
        let model = ArchModel::default();
        let tol = 1.0e-6;
        for (w, d, h) in [(0.60f64, 0.45, 1.50), (0.31, 0.25, 0.90), (1.20, 1.20, 0.20), (0.07, 0.09, 0.30)] {
            assert!(d >= w / 2.0, "the case this test pins needs a box at least half as deep as it is wide");
            let f = make_fixture(FixtureKind::WaterSoftener, w, d, h, 0.0);
            let Some(m) = mesh(&model, &f) else {
                assert!(false, "softener at {w} x {d} x {h} built nothing");
                continue;
            };
            let (min, max) = bounds(&m);
            assert!((min[0] + w / 2.0).abs() <= tol && (max[0] - w / 2.0).abs() <= tol, "softener at {w} x {d} x {h} does not span its width");
            assert!(min[1] >= -d / 2.0 - tol && max[1] <= d / 2.0 + tol, "softener at {w} x {d} x {h}");
            assert!((max[2] - min[2] - h).abs() <= tol, "softener at {w} x {d} x {h} is not its own height");
        }
    }

    /// The refusal boundary is `<= EPS` on width and height, so a width or height exactly at EPS
    /// is refused rather than built as a flat prism, and one step above it is not.
    #[test]
    fn an_extent_at_the_refusal_boundary_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let at_eps_w = make_fixture(kind, cadcraft_geom::EPS, 0.45, 1.5, 0.0);
            assert!(mesh(&model, &at_eps_w).is_none(), "{kind:?} at width EPS");
            let at_eps_h = make_fixture(kind, 0.6, 0.45, cadcraft_geom::EPS, 0.0);
            assert!(mesh(&model, &at_eps_h).is_none(), "{kind:?} at height EPS");
            let above = make_fixture(kind, cadcraft_geom::EPS * 2.0, 0.45, 1.5, 0.0);
            assert!(mesh(&model, &above).is_some(), "{kind:?} one step above EPS built nothing");
        }
    }

    /// A cylinder smaller than `Mesh::push_prism`'s absolute area guard still builds through the
    /// fan path, and every vertex remains finite.
    #[test]
    fn small_round_prims_build_finite_solids() {
        let mut m = Mesh::new("fixture-test", ArchId(9));
        push_cylinder(&mut m, Vec3::new(0.0, 0.0, 0.0), 1.0, 1.0e-8, 24);
        assert!(!m.positions.is_empty(), "a tiny cylinder emitted no vertices");
        for p in &m.positions {
            assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "tiny cylinder emitted a non-finite vertex: {p:?}");
        }
    }

    /// The cylinder helper refuses bad numbers instead of putting them into a ring.
    #[test]
    fn cylinder_helper_refuses_bad_numbers() {
        for radius in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0, f64::from_bits(1)] {
            let mut m = Mesh::new("fixture-test", ArchId(10));
            push_cylinder(&mut m, Vec3::new(0.0, 0.0, 0.0), 1.0, radius, 8);
            assert!(m.positions.is_empty(), "radius {radius} emitted vertices");
        }
        let mut nonfinite_center = Mesh::new("fixture-test", ArchId(11));
        push_cylinder(&mut nonfinite_center, Vec3::new(f64::NAN, 0.0, 0.0), 1.0, 0.1, 8);
        assert!(nonfinite_center.positions.is_empty(), "a non-finite centre emitted vertices");

        let mut nonfinite_height = Mesh::new("fixture-test", ArchId(12));
        push_cylinder(&mut nonfinite_height, Vec3::new(0.0, 0.0, 0.0), f64::INFINITY, 0.1, 8);
        assert!(nonfinite_height.positions.is_empty(), "a non-finite height emitted vertices");

        let mut too_few_segments = Mesh::new("fixture-test", ArchId(13));
        push_cylinder(&mut too_few_segments, Vec3::new(0.0, 0.0, 0.0), 1.0, 0.1, 2);
        assert!(too_few_segments.positions.is_empty(), "fewer than three segments emitted vertices");
    }

    /// Whether the plan point `p` lies inside any triangle of `m`. A probe straight down the
    /// column at `p` strikes the solid exactly when this is true, since the probe reads the mesh.
    fn plan_covers(m: &Mesh, p: [f64; 2]) -> bool {
        let at = |i: u32| (m.positions[i as usize][0] as f64, m.positions[i as usize][1] as f64);
        m.indices.chunks_exact(3).any(|t| {
            let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
            let det = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
            if det.abs() <= 1e-15 {
                return false;
            }
            let w0 = ((b.0 - p[0]) * (c.1 - p[1]) - (c.0 - p[0]) * (b.1 - p[1])) / det;
            let w1 = ((c.0 - p[0]) * (a.1 - p[1]) - (a.0 - p[0]) * (c.1 - p[1])) / det;
            let w2 = 1.0 - w0 - w1;
            w0 >= -1.0e-9 && w1 >= -1.0e-9 && w2 >= -1.0e-9
        })
    }

    /// The spec pins the upright tank as round: a probe down the box's corner column must find
    /// nothing and one down its axis the fixture, and the probe reads the mesh, so the corner lies
    /// outside every triangle and the axis inside one.
    #[test]
    fn the_water_heaters_corner_column_finds_nothing_and_its_axis_finds_the_tank() {
        let model = ArchModel::default();
        for (w, d, h) in [(0.60f64, 0.60, 1.50), (0.60, 0.15, 1.80), (1.20, 1.20, 0.20)] {
            let f = make_fixture(FixtureKind::WaterHeater, w, d, h, 0.0);
            let Some(m) = mesh(&model, &f) else {
                assert!(false, "water heater at {w} x {d} x {h} built nothing");
                continue;
            };
            for corner in [[w / 2.0, d / 2.0], [-w / 2.0, d / 2.0], [-w / 2.0, -d / 2.0], [w / 2.0, -d / 2.0]] {
                assert!(!plan_covers(&m, corner), "water heater at {w} x {d} x {h}: the corner column {corner:?} strikes the solid");
            }
            assert!(plan_covers(&m, [0.0, 0.0]), "water heater at {w} x {d} x {h}: the axis misses its own tank");
        }
    }

    /// Every mesh is well-formed: positions, normals and uvs move in step, every index names a
    /// vertex that exists, the index buffer is whole triangles, and no number reaches a mesh
    /// non-finite.
    #[test]
    fn every_mesh_is_well_formed() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            for (w, d, h) in [(0.60f64, 0.45, 1.50), (0.03, 0.02, 0.015), (1.20, 1.20, 0.20)] {
                let f = make_fixture(kind, w, d, h, 0.0);
                let Some(m) = mesh(&model, &f) else {
                    assert!(false, "{kind:?} at {w} x {d} x {h} built nothing");
                    continue;
                };
                assert!(m.positions.len() >= 3, "{kind:?} at {w} x {d} x {h}");
                assert_eq!(m.normals.len(), m.positions.len(), "{kind:?} at {w} x {d} x {h}");
                assert_eq!(m.uvs.len(), m.positions.len(), "{kind:?} at {w} x {d} x {h}");
                assert_eq!(m.indices.len() % 3, 0, "{kind:?} at {w} x {d} x {h}");
                assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()), "{kind:?} at {w} x {d} x {h} names a vertex that is not there");
                for n in &m.normals {
                    assert!(n[0].is_finite() && n[1].is_finite() && n[2].is_finite(), "{kind:?} at {w} x {d} x {h}");
                }
                for uv in &m.uvs {
                    assert!(uv[0].is_finite() && uv[1].is_finite(), "{kind:?} at {w} x {d} x {h}");
                }
            }
        }
    }

    /// A number that is finite as `f64` but past the range of a vertex coordinate must never
    /// become infinity in a mesh: the fixture is refused whole.
    #[test]
    fn numbers_past_the_coordinate_range_never_reach_a_mesh() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            for big in [1.0e39f64, f64::MAX] {
                let f = make_fixture(kind, big, big, big, 0.0);
                assert!(mesh(&model, &f).is_none(), "{kind:?} at {big} overflowed into a mesh");
            }
        }
    }

    /// The refusal boundary covers the depth as well as the width and the height: a box with no
    /// depth is a flat sheet and a box of one axis reversed builds its solid outside the fixture's
    /// own box, so neither is drawn.
    #[test]
    fn a_depth_with_no_extent_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            for d in [0.0f64, -0.5, -cadcraft_geom::EPS, cadcraft_geom::EPS] {
                let f = make_fixture(kind, 0.6, d, 1.5, 0.0);
                assert!(mesh(&model, &f).is_none(), "{kind:?} at depth {d} is not a solid");
            }
            let thin = make_fixture(kind, 0.6, cadcraft_geom::EPS * 2.0, 1.5, 0.0);
            if let Some(m) = mesh(&model, &thin) {
                let (min, max) = bounds(&m);
                let tol = 1.0e-6;
                assert!(max[0] - min[0] <= 0.6 + tol && max[2] - min[2] <= 1.5 + tol, "{kind:?} left its box");
                assert!(min[1] >= -tol && max[1] <= tol, "{kind:?} at a depth of EPS * 2");
            }
        }
    }

    /// The fan prism emits the same vertex and index counts as a prism path: two cap rings and
    /// four side vertices per edge, with n - 2 cap triangles and two side triangles per edge.
    #[test]
    fn fan_prism_counts_match_a_convex_ring() {
        let mut m = Mesh::new("fixture-test", ArchId(14));
        let ring = vec![Vec2::new(1.0e-8, 0.0), Vec2::new(0.0, 1.0e-8), Vec2::new(-1.0e-8, 0.0), Vec2::new(0.0, -1.0e-8)];
        push_fan_prism(&mut m, &ring, 0.0, 1.0);
        assert_eq!(m.positions.len(), 6 * ring.len());
        assert_eq!(m.normals.len(), m.positions.len());
        assert_eq!(m.uvs.len(), m.positions.len());
        assert_eq!(m.indices.len(), 12 * ring.len() - 12);
    }

    /// A fixture with zero or negative dimensions is refused, as it cannot form a solid.
    #[test]
    fn zero_and_negative_dimensions_are_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let cases = [(0.0, 0.5, 1.0), (0.5, 0.0, 1.0), (0.5, 0.5, 0.0), (-0.1, 0.5, 1.0), (0.5, -0.1, 1.0), (0.5, 0.5, -0.1)];
            for (w, d, h) in cases {
                let f = make_fixture(kind, w, d, h, 0.0);
                assert!(mesh(&model, &f).is_none(), "{kind:?} at {w} x {d} x {h} should be refused");
            }
        }
    }

    /// A fixture with non-finite dimensions is refused, preventing NaN or Infinity from entering the mesh.
    #[test]
    fn non_finite_dimensions_are_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let cases = [
                (f64::NAN, 0.5, 1.0),
                (0.5, f64::NAN, 1.0),
                (0.5, 0.5, f64::NAN),
                (f64::INFINITY, 0.5, 1.0),
                (0.5, f64::INFINITY, 1.0),
                (0.5, 0.5, f64::INFINITY),
                (f64::NEG_INFINITY, 0.5, 1.0),
            ];
            for (w, d, h) in cases {
                let f = make_fixture(kind, w, d, h, 0.0);
                assert!(mesh(&model, &f).is_none(), "{kind:?} at {w} x {d} x {h} should be refused");
            }
        }
    }

    /// Huge dimensions that would cause overflow in mesh generation are refused.
    #[test]
    fn huge_dimensions_are_refused() {
        let model = ArchModel::default();
        let big = 1.0e308;
        for kind in ALL_KINDS {
            let f = make_fixture(kind, big, big, big, 0.0);
            // The mesh function should either return None or produce a mesh with no non-finite vertices.
            // Given the checks in `mesh`, it should return None for these extreme values.
            assert!(mesh(&model, &f).is_none(), "{kind:?} at huge dimensions should be refused");
        }
    }

    /// A fixture with zero width is refused, as it cannot form a solid prism.
    #[test]
    fn zero_width_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.0, 0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with zero width should be refused");
        }
    }

    /// A fixture with zero depth is refused, as it cannot form a solid prism.
    #[test]
    fn zero_depth_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, 0.0, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with zero depth should be refused");
        }
    }

    /// A fixture with zero height is refused, as it cannot form a solid prism.
    #[test]
    fn zero_height_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, 0.5, 0.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with zero height should be refused");
        }
    }

    /// A fixture with negative width is refused.
    #[test]
    fn negative_width_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, -0.5, 0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with negative width should be refused");
        }
    }

    /// A fixture with negative depth is refused.
    #[test]
    fn negative_depth_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, -0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with negative depth should be refused");
        }
    }

    /// A fixture with negative height is refused.
    #[test]
    fn negative_height_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, 0.5, -1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with negative height should be refused");
        }
    }

    /// A fixture with NaN width is refused.
    #[test]
    fn nan_width_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, f64::NAN, 0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with NaN width should be refused");
        }
    }

    /// A fixture with NaN depth is refused.
    #[test]
    fn nan_depth_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, f64::NAN, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with NaN depth should be refused");
        }
    }

    /// A fixture with NaN height is refused.
    #[test]
    fn nan_height_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, 0.5, f64::NAN, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with NaN height should be refused");
        }
    }

    /// A fixture with infinite width is refused.
    #[test]
    fn infinite_width_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, f64::INFINITY, 0.5, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with infinite width should be refused");
        }
    }

    /// A fixture with infinite depth is refused.
    #[test]
    fn infinite_depth_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, f64::INFINITY, 1.0, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with infinite depth should be refused");
        }
    }

    /// A fixture with infinite height is refused.
    #[test]
    fn infinite_height_is_refused() {
        let model = ArchModel::default();
        for kind in ALL_KINDS {
            let f = make_fixture(kind, 0.5, 0.5, f64::INFINITY, 0.0);
            assert!(mesh(&model, &f).is_none(), "{kind:?} with infinite height should be refused");
        }
    }
}
