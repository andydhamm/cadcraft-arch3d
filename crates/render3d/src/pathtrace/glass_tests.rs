//! Clear glass in the path tracer: what a pane takes from a view, from the light, and from the guides.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::maps_tests::{SIZE, Shot, above, plate, sunlit};
use super::*;
use crate::camera::Camera;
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

/// A black floor, a pane over the half of the view with x below 0, and the camera under it looking up.
fn under_a_pane(floor: [f32; 4]) -> (Scene3d, Camera) {
    let mut s = scene(&[]);
    let mut cover = pane(3.0, 30.0);
    cover.positions.iter_mut().for_each(|p| p[0] -= 30.0);
    s.meshes.push(cover);
    s.materials.insert("mat".into(), MaterialDef { base_color: floor, ..matte() });
    let up = crate::camera::FullCamera::new(cadcraft_geom::Vec3::new(0.0, 0.0, 1.0), cadcraft_geom::Vec3::new(0.0, 0.001, 9.0), 40.0);
    (s, Camera::Full(up))
}

/// A sky of one `radiance` in all directions and no sun.
fn even_sky(radiance: f32, visible: bool) -> Lighting {
    let env = crate::environment::Environment { visible, ..crate::environment::Environment::uniform([radiance; 3], 32, 16) };
    Lighting { sun: None, environment: Some(std::sync::Arc::new(env)), ..Lighting::default() }
}

/// The finished image and the exposure it was made with.
fn finished(s: &Scene3d, camera: &Camera, lighting: &Lighting, opts: &PathOptions) -> Option<(Vec<u8>, PathStats)> {
    let gpu = shared_compute()?;
    let mut t = PathTracer::new(&gpu, s, camera, lighting, false, (SIZE, SIZE), opts, None).unwrap();
    loop {
        match t.step(&gpu) {
            PathStatus::Running { .. } => {}
            PathStatus::Done { rgba, .. } => return Some((rgba, t.stats())),
            other => panic!("{other:?}"),
        }
    }
}

/// A picture behind the scene shows through a pane as it does beside it, less what the glass takes, without
/// the grain of the samples the pane mirrors.
#[test]
fn a_picture_behind_the_scene_shows_through_glass() {
    use cadcraft_doc::arch::Backdrop;
    let (mut s, up) = under_a_pane([0.0, 0.0, 0.0, 1.0]);
    s.backdrop = Some(Backdrop::Colour { colour: [48, 96, 192] });
    // The floor is black, so nothing is mirrored; the sky that lights the scene must not stand for the picture.
    let opts = PathOptions { spp: 16, bounces: 2, denoise: false, exposure: Exposure::Fixed(1.0 / 1000.0), rt: false, ..PathOptions::default() };
    let Some((rgba, _)) = finished(&s, &up, &even_sky(1000.0, false), &opts) else { return };
    let at = |x: u32, y: u32| [0, 1, 2].map(|c| rgba[((y * SIZE + x) * 4 + c) as usize]);
    let lin = crate::textures::srgb_to_linear;
    // The camera looks up with +y to the top of the image, so +x is to the right.
    let (open, glazed) = if at(SIZE - 1, SIZE / 2) == [48, 96, 192] { (SIZE - 6, 5) } else { (5, SIZE - 6) };
    for y in 4..SIZE - 4 {
        assert_eq!(at(open, y), [48, 96, 192], "beside the glass, row {y}");
        let seen = at(glazed, y);
        for (c, share) in [0.796, 0.806, 0.8].into_iter().enumerate() {
            let want = share * lin([48, 96, 192][c]);
            assert!((lin(seen[c]) - want).abs() < 0.02, "row {y}: {seen:?}, channel {c} should be {want}");
        }
        assert!((0..3).all(|c| seen[c].abs_diff(at(glazed, y - 1)[c]) <= 1), "no grain at row {y}");
    }
    // A floor in the sun is mirrored in the pane on top of the picture.
    let (mut bright, _) = under_a_pane([1.0; 4]);
    bright.backdrop = s.backdrop.clone();
    let (lit, _) = finished(&bright, &up, &even_sky(1000.0, false), &PathOptions { spp: 256, ..opts }).unwrap();
    let mean = |rgba: &[u8]| (8..SIZE - 8).map(|y| lin(rgba[((y * SIZE + glazed) * 4) as usize])).sum::<f32>() / (SIZE - 16) as f32;
    assert!(mean(&lit) > mean(&rgba) + 0.005, "{} beside {}", mean(&lit), mean(&rgba));
}

/// Four stops off the seen sky are four stops, beside a pane and through it, and nothing else changes: the
/// light on the floor and the exposure the meter finds.
#[test]
fn a_dimmed_sky_leaves_the_light_and_the_meter_alone() {
    let (s, up) = under_a_pane([0.0, 0.0, 0.0, 1.0]);
    let bright = even_sky(1000.0, true);
    let mut dim = bright.clone();
    dim.look.sky.view_stops = -4.0;
    let Some(gpu) = shared_compute() else { return };
    let opts = PathOptions { spp: 64, bounces: 2, denoise: false, rt: false, ..PathOptions::default() };
    let shot = |s: &Scene3d, camera: &Camera, l: &Lighting| super::maps_tests::shoot_with(&gpu, s, camera.clone(), l, &opts).light;
    for (a, b) in shot(&s, &up, &bright).iter().zip(shot(&s, &up, &dim)) {
        for c in 0..3 {
            assert!((a[c] / 16.0 - b[c]).abs() < 0.01 * a[c].max(1.0), "{b:?} beside {a:?}");
        }
    }
    let grey = scene(&[]);
    let lit = |l: &Lighting| shot(&grey, &above(2.0), l);
    assert!(lit(&bright).iter().zip(lit(&dim)).skip(20 * SIZE as usize + 20).take(8).all(|(a, b)| *a == b && a[0] > 1.0), "the floor");
    // The pane shows only sky: the meter reads it as it shines.
    let auto = PathOptions { exposure: Exposure::Auto, ..opts.clone() };
    let mut day = [bright, dim].map(|l| Lighting { sun: Some(crate::Light::DEFAULT), ..l });
    let exposure = day.each_mut().map(|l| finished(&s, &up, l, &auto).unwrap().1.exposure);
    assert!((exposure[0] / exposure[1] - 1.0).abs() < 0.01, "{exposure:?}");
}
