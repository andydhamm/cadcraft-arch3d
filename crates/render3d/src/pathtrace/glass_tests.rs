//! Clear glass in the path tracer: what a pane takes from a view, from the light, and from the guides.
#![allow(clippy::unwrap_used)]

use super::maps_tests::{SIZE, Shot, above, plate, sunlit};
use super::*;
use crate::gputest::shared_compute;
use crate::lit_frame::Lighting;
use crate::types::{ArchId, MaterialDef, Mesh, Scene3d};

/// A level pane of `half` side at height `z`, 6 mm thick, as an opening's glass is built.
fn pane(z: f32, half: f32) -> Mesh {
    let mut m = Mesh::new("window-glass", ArchId(9));
    for (dz, n) in [(0.0f32, -1.0f32), (0.006, 1.0)] {
        let first = m.positions.len() as u32;
        for p in [[-half, -half], [half, -half], [half, half], [-half, half]] {
            m.positions.push([p[0], p[1], z + dz]);
            m.normals.push([0.0, 0.0, n]);
            m.uvs.push([0.0, 0.0]);
        }
        let ring = if n > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
        m.indices.extend(ring.map(|i| first + i));
    }
    m
}

fn matte() -> MaterialDef {
    MaterialDef { base_color: [0.5, 0.5, 0.5, 1.0], roughness: 1.0, ..Default::default() }
}

fn scene(panes: &[f32]) -> Scene3d {
    let mut s = Scene3d { meshes: vec![plate("mat", 1, 0.0)], ..Default::default() };
    s.meshes.extend(panes.iter().map(|z| pane(*z, 60.0)));
    s.bounds = s.meshes[0].bounds();
    s.materials.insert("mat".into(), matte());
    s
}

fn shoot(s: &Scene3d, lighting: &Lighting, bounces: u32, spp: u32) -> Option<Shot> {
    let gpu = shared_compute()?;
    let opts = PathOptions { spp, bounces, denoise: false, rt: false, ..PathOptions::default() };
    Some(super::maps_tests::shoot_with(&gpu, s, above(4.0), lighting, &opts))
}

fn centre(shot: &Shot) -> [f32; 3] {
    let mut sum = [0.0; 3];
    let near = |i: u32| (SIZE / 2 - 4..SIZE / 2 + 4).contains(&i);
    for y in (0..SIZE).filter(|y| near(*y)) {
        for x in (0..SIZE).filter(|x| near(*x)) {
            let p = shot.light[(y * SIZE + x) as usize];
            sum = [sum[0] + p[0] / 64.0, sum[1] + p[1] / 64.0, sum[2] + p[2] / 64.0];
        }
    }
    sum
}

/// Straight on, a window passes 0.8 of what is behind it and as much of the sunlight, almost without a colour.
#[test]
fn a_window_passes_what_clear_double_glazing_does() {
    let up = sunlit([0.0, 0.0, 1.0]);
    for bounces in [0, 3] {
        let Some(open) = shoot(&scene(&[]), &up, bounces, 64) else { return };
        // The sun goes through the pane on its way down and the view on its way up.
        let through = shoot(&scene(&[1.0]), &up, bounces, 256).unwrap();
        let (a, b) = (centre(&open), centre(&through));
        let share = [0, 1, 2].map(|c| b[c] / a[c]);
        assert!(share.iter().all(|s| (s - 0.64).abs() < 0.03), "{bounces} bounces: {share:?}, and 0.8 x 0.8 is wanted");
        assert!(share[1] >= share[0] && share[1] - share[0].min(share[2]) < 0.02, "a trace of green at most: {share:?}");
    }
}

/// The sky lights a floor under glass once: through its light samples and the scattered rays together.
#[test]
fn the_sky_through_glass_is_counted_once() {
    // White above the horizon and black below it.
    let mut env = crate::environment::Environment { visible: false, ..crate::environment::Environment::uniform([1000.0; 3], 32, 16) };
    env.rgb.iter_mut().skip(32 * 8).for_each(|p| *p = [0.0; 3]);
    env.key = env.compute_key();
    let sky = Lighting { sun: None, environment: Some(std::sync::Arc::new(env)), ..Lighting::default() };
    let Some(open) = shoot(&scene(&[]), &sky, 1, 256) else { return };
    let covered = shoot(&scene(&[1.0]), &sky, 1, 1024).unwrap();
    let share = centre(&covered)[1] / centre(&open)[1];
    // 0.8 for the view, about 0.73 for the light from the whole sky, and the pane mirrors 0.14 of the sky.
    let want = 0.8 * 0.73 + 0.14 / 0.5;
    assert!((share - want).abs() < 0.06, "{share}, not {want}");
}

/// The guides that keep edges sharp show what is behind the glass, through more than one pane.
#[test]
fn the_guides_look_through_clear_glass() {
    let up = sunlit([0.0, 0.0, 1.0]);
    let Some(open) = shoot(&scene(&[]), &up, 1, 1) else { return };
    let through = shoot(&scene(&[1.0, 1.5]), &up, 1, 1).unwrap();
    let at = open.at([0.1, 0.1, 0.0]);
    assert_eq!(open.albedo[at], through.albedo[at]);
    assert_eq!(open.normal[at], through.normal[at]);
}
