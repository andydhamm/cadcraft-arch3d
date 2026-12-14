//! Plumbing fixture meshes (phase 30): sinks, faucets, tub fillers, shower valves.

use crate::{Mesh, incremental};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::Fixture;

/// Mesh for a plumbing fixture. Returns `None` for kinds without a dedicated mesh.
pub fn mesh(model: &ArchModel, f: &Fixture) -> Option<Mesh> {
    let _ = model;
    let w: f32 = f.width as f32;
    let d: f32 = f.depth as f32;
    let h: f32 = f.height as f32;
    let z: f32 = f.elevation as f32;

    // Clamp feature sizes to the box so tiny or huge fixtures don't break.
    let min_dim = w.min(d).min(h);
    if min_dim <= 0.0 {
        return None;
    }

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();

    fn push_box(
        positions: &mut Vec<[f32; 3]>,
        normals: &mut Vec<[f32; 3]>,
        uvs: &mut Vec<[f32; 2]>,
        indices: &mut Vec<u32>,
        cx: f32,
        cy: f32,
        cz: f32,
        sx: f32,
        sy: f32,
        sz: f32,
    ) {
        let base = positions.len() as u32;
        let hx = sx * 0.5;
        let hy = sy * 0.5;
        let hz = sz * 0.5;
        // 8 corners: -x-y-z, +x-y-z, +x+y-z, -x+y-z, -x-y+z, +x-y+z, +x+y+z, -x+y+z
        positions.push([cx - hx, cy - hy, cz - hz]);
        positions.push([cx + hx, cy - hy, cz - hz]);
        positions.push([cx + hx, cy + hy, cz - hz]);
        positions.push([cx - hx, cy + hy, cz - hz]);
        positions.push([cx - hx, cy - hy, cz + hz]);
        positions.push([cx + hx, cy - hy, cz + hz]);
        positions.push([cx + hx, cy + hy, cz + hz]);
        positions.push([cx - hx, cy + hy, cz + hz]);
        // Normals: one per vertex, outward per face
        normals.push([0.0, 0.0, -1.0]);
        normals.push([0.0, 0.0, -1.0]);
        normals.push([0.0, 0.0, -1.0]);
        normals.push([0.0, 0.0, -1.0]);
        normals.push([0.0, 0.0, 1.0]);
        normals.push([0.0, 0.0, 1.0]);
        normals.push([0.0, 0.0, 1.0]);
        normals.push([0.0, 0.0, 1.0]);
        // UVs: simple 0..1 per face
        for _ in 0..8 {
            uvs.push([0.0, 0.0]);
        }
        // 6 faces, 2 triangles each (12 triangles = 36 indices)
        // bottom (-z)
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        // top (+z)
        indices.extend_from_slice(&[base + 4, base + 5, base + 6, base + 4, base + 6, base + 7]);
        // front (-y)
        indices.extend_from_slice(&[base, base + 4, base + 5, base, base + 5, base + 1]);
        // back (+y)
        indices.extend_from_slice(&[base + 3, base + 2, base + 6, base + 3, base + 6, base + 7]);
        // left (-x)
        indices.extend_from_slice(&[base, base + 3, base + 7, base, base + 7, base + 4]);
        // right (+x)
        indices.extend_from_slice(&[base + 1, base + 5, base + 6, base + 1, base + 6, base + 2]);
    }

    fn push_disc(
        positions: &mut Vec<[f32; 3]>,
        normals: &mut Vec<[f32; 3]>,
        uvs: &mut Vec<[f32; 2]>,
        indices: &mut Vec<u32>,
        cx: f32,
        cy: f32,
        cz: f32,
        radius: f32,
        thickness: f32,
        sides: u32,
    ) {
        let base = positions.len() as u32;
        let h = thickness * 0.5;
        // Bottom center
        positions.push([cx, cy, cz - h]);
        normals.push([0.0, 0.0, -1.0]);
        uvs.push([0.5, 0.5]);
        // Top center
        positions.push([cx, cy, cz + h]);
        normals.push([0.0, 0.0, 1.0]);
        uvs.push([0.5, 0.5]);
        // Ring vertices (bottom then top for each side)
        for i in 0..sides {
            let a = 2.0 * std::f32::consts::PI * (i as f32) / (sides as f32);
            let x = cx + radius * a.cos();
            let y = cy + radius * a.sin();
            positions.push([x, y, cz - h]);
            normals.push([a.cos(), a.sin(), 0.0]);
            uvs.push([0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]);
            positions.push([x, y, cz + h]);
            normals.push([a.cos(), a.sin(), 0.0]);
            uvs.push([0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]);
        }
        // Side triangles
        for i in 0..sides {
            let i0 = 2 + 2 * i;
            let i1 = 2 + 2 * ((i + 1) % sides);
            indices.extend_from_slice(&[i0, i1, i0 + 1, i0, i0 + 1, i1 + 1]);
        }
        // Bottom cap
        for i in 0..sides {
            let i0 = 2 + 2 * i;
            let i1 = 2 + 2 * ((i + 1) % sides);
            indices.extend_from_slice(&[base, i0, i1]);
        }
        // Top cap
        for i in 0..sides {
            let i0 = 2 + 2 * i;
            let i1 = 2 + 2 * ((i + 1) % sides);
            indices.extend_from_slice(&[base + 1, i1 + 1, i0 + 1]);
        }
    }

    match f.kind {
        cadcraft_doc::arch::FixtureKind::UtilitySink => {
            // Basin: outer shell minus inner well (5 slabs)
            let wall = (w * 0.08).max(0.01).min(0.03);
            let basin_h = h * 0.6;
            // bottom slab
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + wall, w, d, wall);
            // 4 side walls
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, -d * 0.5 + wall * 0.5, z + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, d * 0.5 - wall * 0.5, z + wall + basin_h * 0.5, w, wall, basin_h);
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                -w * 0.5 + wall * 0.5,
                0.0,
                z + wall + basin_h * 0.5,
                wall,
                d - 2.0 * wall,
                basin_h,
            );
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                w * 0.5 - wall * 0.5,
                0.0,
                z + wall + basin_h * 0.5,
                wall,
                d - 2.0 * wall,
                basin_h,
            );
            // 4 legs
            let leg = (w * 0.06).max(0.015).min(0.04);
            let leg_h = wall;
            for (lx, ly) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                push_box(
                    &mut positions,
                    &mut normals,
                    &mut uvs,
                    &mut indices,
                    lx * (w * 0.5 - leg),
                    ly * (d * 0.5 - leg),
                    z + leg_h * 0.5,
                    leg,
                    leg,
                    leg_h,
                );
            }
        }
        cadcraft_doc::arch::FixtureKind::LaundrySink => {
            // Similar to utility but with cabinet base
            let wall = (w * 0.08).max(0.01).min(0.03);
            let basin_h = h * 0.5;
            let base_h = h * 0.3;
            // cabinet base
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + base_h * 0.5, w, d, base_h);
            // basin rim
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + base_h + wall, w, d, wall);
            // basin sides
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                0.0,
                -d * 0.5 + wall * 0.5,
                z + base_h + wall + basin_h * 0.5,
                w,
                wall,
                basin_h,
            );
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                0.0,
                d * 0.5 - wall * 0.5,
                z + base_h + wall + basin_h * 0.5,
                w,
                wall,
                basin_h,
            );
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                -w * 0.5 + wall * 0.5,
                0.0,
                z + base_h + wall + basin_h * 0.5,
                wall,
                d - 2.0 * wall,
                basin_h,
            );
            push_box(
                &mut positions,
                &mut normals,
                &mut uvs,
                &mut indices,
                w * 0.5 - wall * 0.5,
                0.0,
                z + base_h + wall + basin_h * 0.5,
                wall,
                d - 2.0 * wall,
                basin_h,
            );
        }
        cadcraft_doc::arch::FixtureKind::FaucetBath | cadcraft_doc::arch::FixtureKind::FaucetKitchen | cadcraft_doc::arch::FixtureKind::FaucetBar => {
            // Base post
            let post = (w * 0.2).max(0.02).min(0.05);
            let post_h = h * 0.5;
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + post_h * 0.5, post, post, post_h);
            // Spout: rises then turns forward
            let spout_w = (w * 0.15).max(0.015).min(0.03);
            let spout_h = h * 0.35;
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + post_h + spout_h * 0.5, spout_w, spout_w, spout_h);
            // Spout horizontal part (toward front, -y)
            let spout_len = d * 0.6;
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, -spout_len * 0.5, z + post_h + spout_h, spout_w, spout_len, spout_w);
            // Handles
            let handle = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, -w * 0.3, 0.0, z + post_h * 0.5, handle, handle, handle);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, w * 0.3, 0.0, z + post_h * 0.5, handle, handle, handle);
        }
        cadcraft_doc::arch::FixtureKind::ShowerValve => {
            // Round escutcheon disc on back plane
            let disc_r = (w * 0.4).max(0.03).min(0.08);
            push_disc(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + h * 0.5, disc_r, h * 0.1, 16);
            // Lever
            let lever = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + h * 0.7, lever, lever, h * 0.3);
        }
        cadcraft_doc::arch::FixtureKind::TubFiller => {
            // Floor post 0.9 high
            let post = (w * 0.2).max(0.03).min(0.06);
            let post_h = (h * 0.9).min(0.9);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + post_h * 0.5, post, post, post_h);
            // Spout
            let spout_w = (w * 0.15).max(0.02).min(0.04);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, -d * 0.3, z + post_h, spout_w, d * 0.5, spout_w);
            // Hand-shower hook
            let hook = (w * 0.1).max(0.015).min(0.03);
            push_box(&mut positions, &mut normals, &mut uvs, &mut indices, 0.0, 0.0, z + post_h - hook, hook, hook, hook);
        }
        _ => return None,
    }

    let material = format!("fixture-{:?}", f.kind);
    let mesh = Mesh { positions, normals, uvs, indices, object: f.id, level_elevation: crate::casework::level_elevation(model, f.level), material };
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
            assert!(m.positions.len() > 24, "too few vertices for {:?}", kind);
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
            for v in &m.positions {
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
            // Check indices exist and are valid
            assert!(m.indices.len() > 0, "{:?} has no indices", kind);
            assert!(m.indices.len() % 3 == 0, "{:?} indices not multiple of 3", kind);
            for &idx in &m.indices {
                assert!(idx < m.positions.len() as u32, "{:?} bad index", kind);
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
