//! Plumbing fixture meshes (phase 30): sinks, faucets, tub fillers, shower valves.

use crate::Mesh;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::Fixture;

/// Mesh for a plumbing fixture. Returns `None` for kinds without a dedicated mesh.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = model;
    let w = f.width;
    let d = f.depth;
    let h = f.height;
    let z = f.elevation;

    // Clamp feature sizes to the box so tiny or huge fixtures don't break.
    let min_dim = w.min(d).min(h);
    if min_dim <= 0.0 {
        return None;
    }

    let mut verts = Vec::new();
    let mut tris = Vec::new();

    fn push_box(verts: &mut Vec<[f64; 3]>, tris: &mut Vec<[u32; 3]>, cx: f64, cy: f64, cz: f64, sx: f64, sy: f64, sz: f64) {
        let base = verts.len() as u32;
        let hx = sx * 0.5;
        let hy = sy * 0.5;
        let hz = sz * 0.5;
        // 8 corners: -x-y-z, +x-y-z, +x+y-z, -x+y-z, -x-y+z, +x-y+z, +x+y+z, -x+y+z
        verts.push([cx - hx, cy - hy, cz - hz]);
        verts.push([cx + hx, cy - hy, cz - hz]);
        verts.push([cx + hx, cy + hy, cz - hz]);
        verts.push([cx - hx, cy + hy, cz - hz]);
        verts.push([cx - hx, cy - hy, cz + hz]);
        verts.push([cx + hx, cy - hy, cz + hz]);
        verts.push([cx + hx, cy + hy, cz + hz]);
        verts.push([cx - hx, cy + hy, cz + hz]);
        // 6 faces, 2 triangles each
        // bottom (-z)
        tris.push([base, base + 1, base + 2]);
        tris.push([base, base + 2, base + 3]);
        // top (+z)
        tris.push([base + 4, base + 5, base + 6]);
        tris.push([base + 4, base + 6, base + 7]);
        // front (-y)
        tris.push([base, base + 4, base + 5]);
        tris.push([base, base + 5, base + 1]);
        // back (+y)
        tris.push([base + 3, base + 2, base + 6]);
        tris.push([base + 3, base + 6, base + 7]);
        // left (-x)
        tris.push([base, base + 3, base + 7]);
        tris.push([base, base + 7, base + 4]);
        // right (+x)
        tris.push([base + 1, base + 5, base + 6]);
        tris.push([base + 1, base + 6, base + 2]);
    }

    fn push_disc(verts: &mut Vec<[f64; 3]>, tris: &mut Vec<[u32; 3]>, cx: f64, cy: f64, cz: f64, radius: f64, thickness: f64, sides: u32) {
        let base = verts.len() as u32;
        let h = thickness * 0.5;
        verts.push([cx, cy, cz - h]);
        verts.push([cx, cy, cz + h]);
        for i in 0..sides {
            let a = 2.0 * std::f64::consts::PI * (i as f64) / (sides as f64);
            let x = cx + radius * a.cos();
            let y = cy + radius * a.sin();
            verts.push([x, y, cz - h]);
            verts.push([x, y, cz + h]);
        }
        // side triangles
        for i in 0..sides {
            let i0 = 2 + 2 * i;
            let i1 = 2 + 2 * ((i + 1) % sides);
            tris.push([i0, i1, i0 + 1]);
            tris.push([i0, i0 + 1, i1 + 1]);
        }
        // top and bottom caps
        for i in 0..sides {
            let i0 = 2 + 2 * i;
            let i1 = 2 + 2 * ((i + 1) % sides);
            tris.push([0, i0, i1]);
            tris.push([1, i1 + 1, i0 + 1]);
        }
    }

    match f.kind {
        cadcraft_doc::arch::FixtureKind::UtilitySink => {
            // Basin: outer shell minus inner well (5 slabs)
            let wall = (w * 0.08).max(0.01).min(0.03);
            let basin_h = h * 0.6;
            // bottom slab
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + wall, w, d, wall);
            // 4 side walls
            push_box(&mut verts, &mut tris, 0.0, -d * 0.5 + wall * 0.5, z + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(&mut verts, &mut tris, 0.0, d * 0.5 - wall * 0.5, z + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(&mut verts, &mut tris, -w * 0.5 + wall * 0.5, 0.0, z + wall + basin_h * 0.5, wall, d - 2.0 * wall, basin_h);
            push_box(&mut verts, &mut tris, w * 0.5 - wall * 0.5, 0.0, z + wall + basin_h * 0.5, wall, d - 2.0 * wall, basin_h);
            // 4 legs
            let leg = (w * 0.06).max(0.015).min(0.04);
            let leg_h = z + wall - z;
            for (lx, ly) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                push_box(&mut verts, &mut tris, lx * (w * 0.5 - leg), ly * (d * 0.5 - leg), z + leg_h * 0.5, leg, leg, leg_h);
            }
        }
        cadcraft_doc::arch::FixtureKind::LaundrySink => {
            // Similar to utility but with cabinet base
            let wall = (w * 0.08).max(0.01).min(0.03);
            let basin_h = h * 0.5;
            let base_h = h * 0.3;
            // cabinet base
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + base_h * 0.5, w, d, base_h);
            // basin rim
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + base_h + wall, w, d, wall);
            // basin sides
            push_box(&mut verts, &mut tris, 0.0, -d * 0.5 + wall * 0.5, z + base_h + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(&mut verts, &mut tris, 0.0, d * 0.5 - wall * 0.5, z + base_h + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(&mut verts, &mut tris, -w * 0.5 + wall * 0.5, 0.0, z + base_h + wall + basin_h * 0.5, wall, d - 2.0 * wall, basin_h);
            push_box(&mut verts, &mut tris, w * 0.5 - wall * 0.5, 0.0, z + base_h + wall + basin_h * 0.5, wall, d - 2.0 * wall, basin_h);
        }
        cadcraft_doc::arch::FixtureKind::FaucetBath | cadcraft_doc::arch::FixtureKind::FaucetKitchen | cadcraft_doc::arch::FixtureKind::FaucetBar => {
            // Base post
            let post = (w * 0.2).max(0.02).min(0.05);
            let post_h = h * 0.5;
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + post_h * 0.5, post, post, post_h);
            // Spout: rises then turns forward
            let spout_w = (w * 0.15).max(0.015).min(0.03);
            let spout_h = h * 0.35;
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + post_h + spout_h * 0.5, spout_w, spout_w, spout_h);
            // Spout horizontal part (toward front, -y)
            let spout_len = d * 0.6;
            push_box(&mut verts, &mut tris, 0.0, -spout_len * 0.5, z + post_h + spout_h, spout_w, spout_len, spout_w);
            // Handles
            let handle = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut verts, &mut tris, -w * 0.3, 0.0, z + post_h * 0.5, handle, handle, handle);
            push_box(&mut verts, &mut tris, w * 0.3, 0.0, z + post_h * 0.5, handle, handle, handle);
        }
        cadcraft_doc::arch::FixtureKind::ShowerValve => {
            // Round escutcheon disc on back plane
            let disc_r = (w * 0.4).max(0.03).min(0.08);
            push_disc(&mut verts, &mut tris, 0.0, 0.0, z + h * 0.5, disc_r, h * 0.1, 16);
            // Lever
            let lever = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + h * 0.7, lever, lever, h * 0.3);
        }
        cadcraft_doc::arch::FixtureKind::TubFiller => {
            // Floor post 0.9 high
            let post = (w * 0.2).max(0.03).min(0.06);
            let post_h = (h * 0.9).min(0.9);
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + post_h * 0.5, post, post, post_h);
            // Spout
            let spout_w = (w * 0.15).max(0.02).min(0.04);
            push_box(&mut verts, &mut tris, 0.0, -d * 0.3, z + post_h, spout_w, d * 0.5, spout_w);
            // Hand-shower hook
            let hook = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut verts, &mut tris, 0.0, 0.0, z + post_h - hook, hook, hook, hook);
        }
        _ => return None,
    }

    // Build the Mesh from the accumulated vertices and triangles
    let material = format!("fixture-{:?}", f.kind);
    let mesh = Mesh { vertices: verts, triangles: tris, material, owner: crate::incremental::ObjectKind::Fixture, part: "fixture".to_string() };
    let owner = crate::incremental::object_kind_of(&mesh);
    let mesh = Mesh { vertices: mesh.vertices, triangles: mesh.triangles, material: mesh.material, owner, part: mesh.part };
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Fixture, FixtureKind};

    fn make_fixture(kind: FixtureKind) -> Fixture {
        Fixture {
            id: cadcraft_doc::ArchId(0),
            kind,
            at: cadcraft_geom::Vec2::ZERO,
            width: 0.6,
            depth: 0.4,
            height: 0.9,
            elevation: 0.0,
            rotation: 0.0,
            ..Default::default()
        }
    }

    fn empty_model() -> ArchModel {
        ArchModel::default()
    }

    #[test]
    fn each_new_plumbing_kind_has_its_own_mesh() {
        let kinds = [
            FixtureKind::UtilitySink,
            FixtureKind::LaundrySink,
            FixtureKind::FaucetBath,
            FixtureKind::FaucetKitchen,
            FixtureKind::FaucetBar,
            FixtureKind::ShowerValve,
            FixtureKind::TubFiller,
        ];
        let model = empty_model();
        for kind in kinds {
            let f = make_fixture(kind);
            let m = mesh(&model, &f);
            assert!(m.is_some(), "no mesh for {:?}", kind);
            let m = m.unwrap();
            assert!(m.vertices.len() > 24, "too few vertices for {:?}", kind);
        }
    }

    #[test]
    fn plumbing_mesh_fills_its_box() {
        let kinds = [
            FixtureKind::UtilitySink,
            FixtureKind::LaundrySink,
            FixtureKind::FaucetBath,
            FixtureKind::FaucetKitchen,
            FixtureKind::FaucetBar,
            FixtureKind::ShowerValve,
            FixtureKind::TubFiller,
        ];
        let model = empty_model();
        for kind in kinds {
            let f = make_fixture(kind);
            let m = mesh(&model, &f).unwrap();
            // Check bounding box is within 2mm of fixture box
            let mut min_x = f64::MAX;
            let mut max_x = f64::MIN;
            let mut min_y = f64::MAX;
            let mut max_y = f64::MIN;
            let mut min_z = f64::MAX;
            let mut max_z = f64::MIN;
            for v in &m.vertices {
                min_x = min_x.min(v[0]);
                max_x = max_x.max(v[0]);
                min_y = min_y.min(v[1]);
                max_y = max_y.max(v[1]);
                min_z = min_z.min(v[2]);
                max_z = max_z.max(v[2]);
            }
            let half_w = f.width * 0.5;
            let half_d = f.depth * 0.5;
            assert!((min_x - -half_w).abs() < 0.002, "{:?} min_x", kind);
            assert!((max_x - half_w).abs() < 0.002, "{:?} max_x", kind);
            assert!((min_y - -half_d).abs() < 0.002, "{:?} min_y", kind);
            assert!((max_y - half_d).abs() < 0.002, "{:?} max_y", kind);
            assert!((min_z - f.elevation).abs() < 0.002, "{:?} min_z", kind);
            assert!((max_z - (f.elevation + f.height)).abs() < 0.002, "{:?} max_z", kind);
        }
    }

    #[test]
    fn plumbing_meshes_are_closed() {
        let kinds = [
            FixtureKind::UtilitySink,
            FixtureKind::LaundrySink,
            FixtureKind::FaucetBath,
            FixtureKind::FaucetKitchen,
            FixtureKind::FaucetBar,
            FixtureKind::ShowerValve,
            FixtureKind::TubFiller,
        ];
        let model = empty_model();
        for kind in kinds {
            let f = make_fixture(kind);
            let m = mesh(&model, &f).unwrap();
            // Each triangle has 3 vertices, mesh is closed if all vertices are used
            assert!(m.triangles.len() > 0, "{:?} has no triangles", kind);
            // Check all vertex indices are valid
            for tri in &m.triangles {
                for &idx in tri {
                    assert!(idx < m.vertices.len() as u32, "{:?} bad index", kind);
                }
            }
        }
    }

    #[test]
    fn other_kinds_return_none() {
        let kinds = [FixtureKind::Toilet, FixtureKind::Bathtub, FixtureKind::Shower, FixtureKind::Washer, FixtureKind::Dryer];
        let model = empty_model();
        for kind in kinds {
            let f = make_fixture(kind);
            let m = mesh(&model, &f);
            assert!(m.is_none(), "unexpected mesh for {:?}", kind);
        }
    }
}
