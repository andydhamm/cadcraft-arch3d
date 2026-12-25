//! Plumbing fixture meshes (phase 30): sinks, faucets, tub fillers, shower valves.
//!
//! Each fixture is built in its local box (x across the width, centred; y from the
//! back plane `0` to the front `depth`; z from the fixture's elevation up) and placed
//! and rotated exactly as the plain box in [`crate::casework::fixture_mesh`].

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Fixture, FixtureKind};
use cadcraft_geom::Vec2;

/// Sides of the round escutcheon disc.
const DISC_SIDES: usize = 16;

/// Local-to-world placement plus the mesh being built.
struct Builder {
    mesh: Mesh,
    position: Vec2,
    rotation: f64,
}

impl Builder {
    fn world(&self, x: f64, y: f64) -> [f32; 2] {
        let a = self.rotation.to_radians();
        let wx = self.position.x + x * a.cos() - y * a.sin();
        let wy = self.position.y + x * a.sin() + y * a.cos();
        [wx as f32, wy as f32]
    }

    /// A closed box in local coordinates; skipped when it has no volume.
    fn bx(&mut self, x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64) {
        let eps = 1e-9;
        if x1 - x0 <= eps || y1 - y0 <= eps || z1 - z0 <= eps {
            return;
        }
        crate::casework::push_box(&mut self.mesh, self.position, self.rotation, x0, x1, y0, y1, z0, z1);
    }

    /// An open-topped basin: a floor slab and four wall slabs around a well.
    #[allow(clippy::too_many_arguments)]
    fn basin(&mut self, x0: f64, x1: f64, y0: f64, y1: f64, zb: f64, zt: f64, t: f64) {
        let t = t.min((x1 - x0) * 0.4).min((y1 - y0) * 0.4).min((zt - zb) * 0.4).max(0.0);
        self.bx(x0, x1, y0, y1, zb, zb + t);
        self.bx(x0, x1, y0, y0 + t, zb + t, zt);
        self.bx(x0, x1, y1 - t, y1, zb + t, zt);
        self.bx(x0, x0 + t, y0 + t, y1 - t, zb + t, zt);
        self.bx(x1 - t, x1, y0 + t, y1 - t, zb + t, zt);
    }

    /// A closed elliptical disc whose axis is local y, spanning `y0..y1`.
    fn disc(&mut self, cx: f64, cz: f64, rx: f64, rz: f64, y0: f64, y1: f64) {
        if rx <= 1e-9 || rz <= 1e-9 || y1 - y0 <= 1e-9 {
            return;
        }
        let n = DISC_SIDES;
        let ring = |i: usize| {
            let a = std::f64::consts::TAU * (i % n) as f64 / n as f64;
            (cx + rx * a.cos(), cz + rz * a.sin(), a)
        };
        // Front cap (normal -y), back cap (normal +y), then the side.
        for (y, ny) in [(y0, -1.0f32), (y1, 1.0f32)] {
            let base = self.mesh.positions.len() as u32;
            self.vertex(cx, y, cz, [0.0, ny, 0.0]);
            for i in 0..n {
                let (x, z, _) = ring(i);
                self.vertex(x, y, z, [0.0, ny, 0.0]);
            }
            for i in 0..n as u32 {
                let a = base + 1 + i;
                let b = base + 1 + (i + 1) % n as u32;
                if ny < 0.0 {
                    self.mesh.indices.extend_from_slice(&[base, a, b]);
                } else {
                    self.mesh.indices.extend_from_slice(&[base, b, a]);
                }
            }
        }
        let base = self.mesh.positions.len() as u32;
        for i in 0..n {
            let (x, z, a) = ring(i);
            let nrm = [a.cos() as f32, 0.0, a.sin() as f32];
            self.vertex(x, y0, z, nrm);
            self.vertex(x, y1, z, nrm);
        }
        for i in 0..n as u32 {
            let j = (i + 1) % n as u32;
            let (f_i, b_i, f_j, b_j) = (base + 2 * i, base + 2 * i + 1, base + 2 * j, base + 2 * j + 1);
            self.mesh.indices.extend_from_slice(&[f_j, f_i, b_i, f_j, b_i, b_j]);
        }
    }

    fn vertex(&mut self, x: f64, y: f64, z: f64, local_normal: [f32; 3]) {
        let [wx, wy] = self.world(x, y);
        let a = self.rotation.to_radians();
        let (c, s) = (a.cos() as f32, a.sin() as f32);
        let n = [local_normal[0] * c - local_normal[1] * s, local_normal[0] * s + local_normal[1] * c, local_normal[2]];
        self.mesh.positions.push([wx, wy, z as f32]);
        self.mesh.normals.push(n);
        self.mesh.uvs.push([wx, z as f32]);
    }
}

fn material_name(kind: FixtureKind) -> Option<&'static str> {
    Some(match kind {
        FixtureKind::UtilitySink => "fixture-utility-sink",
        FixtureKind::LaundrySink => "fixture-laundry-sink",
        FixtureKind::FaucetBath => "fixture-faucet-bath",
        FixtureKind::FaucetKitchen => "fixture-faucet-kitchen",
        FixtureKind::FaucetBar => "fixture-faucet-bar",
        FixtureKind::ShowerValve => "fixture-shower-valve",
        FixtureKind::TubFiller => "fixture-tub-filler",
        _ => return None,
    })
}

/// Mesh for a plumbing fixture. Returns `None` for kinds without a dedicated mesh.
///
/// The mesh fills the fixture's box (width x depth x height at its elevation) and
/// is a union of closed solids carrying the fixture's material and owner.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let material = material_name(f.kind)?;
    let (w, d, h) = (f.width, f.depth, f.height);
    if !(w.is_finite() && d.is_finite() && h.is_finite() && f.elevation.is_finite() && f.position.is_finite() && f.rotation.is_finite())
        || w <= 0.0
        || d <= 0.0
        || h <= 0.0
    {
        return None;
    }
    let floor = crate::casework::fixture_floor(model, f);
    let z0 = floor + f.elevation;
    let z1 = z0 + h;
    let (x0, x1) = (-w / 2.0, w / 2.0);
    let mut b = Builder { mesh: Mesh::new(material, f.id), position: f.position, rotation: f.rotation };

    match f.kind {
        FixtureKind::UtilitySink => {
            // Basin on four legs.
            let leg = (w.min(d) * 0.1).min(0.05);
            let leg_h = h * 0.4;
            for (lx, ly) in [(x0, 0.0), (x1 - leg, 0.0), (x0, d - leg), (x1 - leg, d - leg)] {
                b.bx(lx, lx + leg, ly, ly + leg, z0, z0 + leg_h);
            }
            b.basin(x0, x1, 0.0, d, z0 + leg_h, z1, (w.min(d) * 0.1).min(0.03));
        }
        FixtureKind::LaundrySink => {
            // Basin on a cabinet base.
            let base_h = h * 0.55;
            b.bx(x0, x1, 0.0, d, z0, z0 + base_h);
            b.basin(x0, x1, 0.0, d, z0 + base_h, z1, (w.min(d) * 0.1).min(0.03));
        }
        FixtureKind::FaucetBath | FixtureKind::FaucetKitchen | FixtureKind::FaucetBar => {
            // Deck plate at the back, a post, a spout that rises and turns to the front, handles.
            b.bx(x0, x1, 0.0, d * 0.3, z0, z0 + h * 0.08);
            let (px, py) = (w * 0.05, d * 0.06);
            let (cx, cy) = (0.0, d * 0.15);
            b.bx(cx - px, cx + px, cy - py, cy + py, z0 + h * 0.08, z1);
            b.bx(cx - px, cx + px, cy - py, d, z1 - h * 0.15, z1);
            let hw = w * 0.15;
            let hy = d * 0.12;
            let hz = h * 0.2;
            let hb = z0 + h * 0.08;
            match f.kind {
                FixtureKind::FaucetBath => {
                    b.bx(x0, x0 + hw, cy - hy, cy + hy, hb, hb + hz);
                    b.bx(x1 - hw, x1, cy - hy, cy + hy, hb, hb + hz);
                }
                FixtureKind::FaucetKitchen => b.bx(x1 - hw, x1, cy - hy, cy + hy, hb, hb + hz),
                _ => b.bx(x1 - hw, x1, cy - hy, cy + hy, hb, hb + hz * 0.6),
            }
        }
        FixtureKind::ShowerValve => {
            // Round escutcheon on the back plane with a lever pointing out.
            let t = d * 0.3;
            b.disc(0.0, z0 + h / 2.0, w / 2.0, h / 2.0, 0.0, t);
            let lz = z0 + h / 2.0;
            b.bx(-w * 0.3, w * 0.3, t, d, lz - h * 0.04, lz + h * 0.04);
        }
        FixtureKind::TubFiller => {
            // Floor post (0.9 high at most), spout to the front, hand-shower hook arm.
            let post_h = h.min(0.9);
            let (px, py) = (w * 0.1, d * 0.1);
            b.bx(-px, px, 0.0, py * 2.0, z0, z0 + post_h);
            b.bx(-px, px, 0.0, d, z0 + post_h * 0.85, z0 + post_h);
            b.bx(x0, x1, 0.0, d * 0.1, z0 + post_h * 0.55, z0 + post_h * 0.65);
            if h > post_h {
                b.bx(-px, px, 0.0, py * 2.0, z0 + post_h, z1);
            }
        }
        _ => return None,
    }

    b.mesh.level_elevation = crate::casework::level_elevation(model, f.level);
    Some(b.mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Fixture, FixtureKind};

    const NEW_KINDS: [FixtureKind; 7] = [
        FixtureKind::UtilitySink,
        FixtureKind::LaundrySink,
        FixtureKind::FaucetBath,
        FixtureKind::FaucetKitchen,
        FixtureKind::FaucetBar,
        FixtureKind::ShowerValve,
        FixtureKind::TubFiller,
    ];

    fn make_fixture(kind: FixtureKind, w: f64, d: f64, h: f64) -> Fixture {
        Fixture { kind, position: Vec2::ZERO, width: w, depth: d, height: h, elevation: 0.0, rotation: 0.0, ..Default::default() }
    }

    #[test]
    fn each_new_plumbing_kind_has_its_own_mesh() {
        let model = ArchModel::default();
        let mut materials = Vec::new();
        for kind in NEW_KINDS {
            let m = mesh(&model, &make_fixture(kind, 0.6, 0.4, 0.9));
            let Some(m) = m else { panic!("no mesh for {kind:?}") };
            assert!(m.positions.len() > 24, "too few vertices for {kind:?}");
            materials.push(m.material);
        }
        materials.sort();
        materials.dedup();
        assert_eq!(materials.len(), NEW_KINDS.len());
    }

    #[test]
    fn plumbing_mesh_fills_its_box() {
        let model = ArchModel::default();
        for kind in NEW_KINDS {
            for (w, d, h) in [(0.6, 0.4, 0.9), (0.02, 0.02, 0.02), (3.0, 2.0, 2.5)] {
                let f = make_fixture(kind, w, d, h);
                let Some(m) = mesh(&model, &f) else { panic!("no mesh for {kind:?}") };
                let bb = m.bounds();
                let want_min = [-w / 2.0, 0.0, 0.0];
                let want_max = [w / 2.0, d, h];
                for i in 0..3 {
                    assert!((bb.min[i] - want_min[i]).abs() < 0.002, "{kind:?} {w}x{d}x{h} min axis {i}");
                    assert!((bb.max[i] - want_max[i]).abs() < 0.002, "{kind:?} {w}x{d}x{h} max axis {i}");
                }
            }
        }
    }

    #[test]
    fn plumbing_meshes_are_closed() {
        let model = ArchModel::default();
        for kind in NEW_KINDS {
            for (w, d, h) in [(0.6, 0.4, 0.9), (0.02, 0.02, 0.02)] {
                let mut f = make_fixture(kind, w, d, h);
                f.rotation = 30.0;
                let Some(m) = mesh(&model, &f) else { panic!("no mesh for {kind:?}") };
                assert!(!m.indices.is_empty() && m.indices.len() % 3 == 0, "{kind:?} indices");
                assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()), "{kind:?} bad index");
                assert!(m.is_manifold(), "{kind:?} not closed");
            }
        }
    }

    #[test]
    fn other_kinds_return_none() {
        let model = ArchModel::default();
        for kind in [FixtureKind::Sink, FixtureKind::Toilet, FixtureKind::Bathtub, FixtureKind::WaterHeater, FixtureKind::Furnace] {
            assert!(mesh(&model, &make_fixture(kind, 0.6, 0.4, 0.9)).is_none(), "unexpected mesh for {kind:?}");
        }
    }

    #[test]
    fn nan_dimensions_return_none() {
        let model = ArchModel::default();
        let nan = f64::NAN;
        for (w, d, h, elev, rot, pos) in [
            (nan, 0.4, 0.9, 0.0, 0.0, Vec2::ZERO),
            (0.6, nan, 0.9, 0.0, 0.0, Vec2::ZERO),
            (0.6, 0.4, nan, 0.0, 0.0, Vec2::ZERO),
            (0.6, 0.4, 0.9, nan, 0.0, Vec2::ZERO),
            (0.6, 0.4, 0.9, 0.0, nan, Vec2::ZERO),
            (0.6, 0.4, 0.9, 0.0, 0.0, Vec2::new(nan, 0.0)),
            (0.6, 0.4, 0.9, 0.0, 0.0, Vec2::new(0.0, nan)),
        ] {
            let f = Fixture {
                kind: FixtureKind::UtilitySink,
                position: pos,
                width: w,
                depth: d,
                height: h,
                elevation: elev,
                rotation: rot,
                ..Default::default()
            };
            assert!(mesh(&model, &f).is_none(), "expected None for NaN input");
        }
    }

    #[test]
    fn non_finite_rotation_returns_none() {
        let model = ArchModel::default();
        let nan = f64::NAN;
        for kind in NEW_KINDS {
            let f = Fixture { kind, position: Vec2::ZERO, width: 0.6, depth: 0.4, height: 0.9, elevation: 0.0, rotation: nan, ..Default::default() };
            assert!(mesh(&model, &f).is_none(), "expected None for NaN rotation {kind:?}");
        }
    }

    #[test]
    fn non_finite_position_returns_none() {
        let model = ArchModel::default();
        let nan = f64::NAN;
        for kind in NEW_KINDS {
            for pos in [Vec2::new(nan, 0.0), Vec2::new(0.0, nan)] {
                let f = Fixture { kind, position: pos, width: 0.6, depth: 0.4, height: 0.9, elevation: 0.0, rotation: 0.0, ..Default::default() };
                assert!(mesh(&model, &f).is_none(), "expected None for NaN position {kind:?}");
            }
        }
    }

    #[test]
    fn very_thin_fixture_produces_valid_mesh() {
        let model = ArchModel::default();
        for kind in NEW_KINDS {
            for (w, d, h) in [(0.001, 0.4, 0.9), (0.6, 0.001, 0.9), (0.6, 0.4, 0.001)] {
                let f = make_fixture(kind, w, d, h);
                let m = mesh(&model, &f);
                let Some(m) = m else { panic!("no mesh for thin {kind:?} {w}x{d}x{h}") };
                assert!(m.positions.len() > 24, "too few vertices for thin {kind:?}");
                assert!(m.is_manifold(), "thin {kind:?} not closed");
            }
        }
    }

    #[test]
    fn zero_or_negative_dimensions_return_none() {
        let model = ArchModel::default();
        for (w, d, h) in [(0.0, 0.4, 0.9), (0.6, 0.0, 0.9), (0.6, 0.4, 0.0), (-0.1, 0.4, 0.9), (0.6, -0.1, 0.9), (0.6, 0.4, -0.1)] {
            let f = make_fixture(FixtureKind::UtilitySink, w, d, h);
            assert!(mesh(&model, &f).is_none(), "expected None for {w}x{d}x{h}");
        }
    }

    #[test]
    fn nonzero_elevation_and_position_affect_bounds() {
        let model = ArchModel::default();
        let f = Fixture {
            kind: FixtureKind::UtilitySink,
            position: Vec2::new(1.0, 2.0),
            width: 0.6,
            depth: 0.4,
            height: 0.9,
            elevation: 0.5,
            rotation: 0.0,
            ..Default::default()
        };
        let m = mesh(&model, &f).expect("mesh");
        let bb = m.bounds();
        // x: position.x - w/2 to position.x + w/2
        assert!((bb.min[0] - (1.0 - 0.3)).abs() < 0.002, "min x");
        assert!((bb.max[0] - (1.0 + 0.3)).abs() < 0.002, "max x");
        // y: position.y to position.y + d
        assert!((bb.min[1] - 2.0).abs() < 0.002, "min y");
        assert!((bb.max[1] - 2.4).abs() < 0.002, "max y");
        // z: elevation to elevation + h
        assert!((bb.min[2] - 0.5).abs() < 0.002, "min z");
        assert!((bb.max[2] - 1.4).abs() < 0.002, "max z");
    }

    #[test]
    fn large_fixture_sizes_work() {
        let model = ArchModel::default();
        for (w, d, h) in [(100.0, 100.0, 100.0), (1000.0, 500.0, 200.0)] {
            let f = make_fixture(FixtureKind::UtilitySink, w, d, h);
            let m = mesh(&model, &f).expect("mesh for large fixture");
            assert!(m.positions.len() > 24, "too few vertices");
            assert!(m.is_manifold(), "not closed");
        }
    }
}
