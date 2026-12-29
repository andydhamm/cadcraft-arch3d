//! The path tracer's material images: colour, roughness and metalness, normal maps, holes, the mip
//! level and the memory budget, on small synthetic textures.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::maps::{MapBudget, MapPlan};
use super::scene_gpu::{GpuFrame, GpuProbe};
use super::tracer::{MappedScene, SceneBuffers, run_entry, run_entry_rq, upload_scene};
use super::*;
use crate::camera::{Camera, Orbit};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::types::{ArchId, MaterialDef, Mesh, Scene3d};
use cadcraft_doc::arch::ImageRgba;

/// An `n` x `n` image from a function of the texel.
fn image(n: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> ImageRgba {
    let mut rgba = Vec::new();
    for y in 0..n {
        for x in 0..n {
            rgba.extend_from_slice(&px(x, y));
        }
    }
    ImageRgba::new(n, n, rgba)
}

const RED: [u8; 4] = [230, 20, 20, 255];
const BLUE: [u8; 4] = [20, 20, 230, 255];

/// Two by two squares, red at the first texel.
fn checker(n: u32) -> ImageRgba {
    image(n, move |x, y| if (x * 2 / n + y * 2 / n) % 2 == 0 { RED } else { BLUE })
}

/// A horizontal 2 m square at height `z` with UVs in metres from its corner.
pub(super) fn plate(material: &str, object: u32, z: f32) -> Mesh {
    let mut m = Mesh::new(material, ArchId(object));
    for p in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]] {
        m.positions.push([p[0], p[1], z]);
        m.normals.push([0.0, 0.0, 1.0]);
        m.uvs.push([p[0] + 1.0, p[1] + 1.0]);
    }
    m.indices = vec![0, 1, 2, 0, 2, 3].into();
    m
}

fn scene(def: MaterialDef, images: &[(&str, ImageRgba)]) -> Scene3d {
    let mut s = Scene3d { meshes: vec![plate("mat", 1, 0.0)], ..Default::default() };
    s.bounds = s.meshes[0].bounds();
    s.materials.insert("mat".into(), def);
    s.textures.extend(images.iter().map(|(k, i)| ((*k).to_string(), i.clone())));
    s
}

/// The sun along `dir` alone, no sky.
pub(super) fn sunlit(dir: [f32; 3]) -> Lighting {
    let mut look = cadcraft_doc::arch::Look::default();
    look.sky.on = false;
    Lighting { sun: Some(Light { dir, ..Light::DEFAULT }), look, ..Lighting::default() }
}

/// Straight down on the plate: a pixel shows what is right under it.
pub(super) fn above(distance: f64) -> Camera {
    Camera::Orbit(Orbit::at_origin(0.0, 89.9, distance, 45.0))
}

pub(super) const SIZE: u32 = 48;

pub(super) struct Shot {
    /// Mean radiance per pixel.
    pub light: Vec<[f32; 3]>,
    /// First-hit albedo per pixel.
    pub albedo: Vec<[f32; 3]>,
    /// First-hit normal per pixel.
    pub normal: Vec<[f32; 3]>,
    vp: [[f32; 4]; 4],
    pub(super) stats: PathStats,
}

impl Shot {
    /// The pixel that shows world point `p`.
    pub fn at(&self, p: [f32; 3]) -> usize {
        let clip: Vec<f32> = (0..4).map(|r| (0..3).map(|c| self.vp[c][r] * p[c]).sum::<f32>() + self.vp[3][r]).collect();
        let x = ((clip[0] / clip[3] * 0.5 + 0.5) * SIZE as f32) as u32;
        let y = ((0.5 - clip[1] / clip[3] * 0.5) * SIZE as f32) as u32;
        (y.min(SIZE - 1) * SIZE + x.min(SIZE - 1)) as usize
    }

    fn mean(&self) -> [f32; 3] {
        let n = self.light.len() as f32;
        [0, 1, 2].map(|c| self.light.iter().map(|p| p[c]).sum::<f32>() / n)
    }
}

fn shoot(gpu: &ComputeGpu, scene: &Scene3d, camera: Camera, lighting: &Lighting, spp: u32) -> Shot {
    shoot_with(gpu, scene, camera, lighting, &PathOptions { spp, bounces: 0, denoise: false, rt: gpu.ray_query, ..PathOptions::default() })
}

pub(super) fn shoot_with(gpu: &ComputeGpu, scene: &Scene3d, camera: Camera, lighting: &Lighting, opts: &PathOptions) -> Shot {
    let mut t = PathTracer::new(gpu, scene, &camera, lighting, false, (SIZE, SIZE), opts, None).unwrap();
    loop {
        match t.step(gpu) {
            PathStatus::Running { .. } => {}
            PathStatus::Done { .. } => break,
            other => panic!("{other:?}"),
        }
    }
    let n = (SIZE * SIZE) as usize;
    let light = t.accum_snapshot(gpu).unwrap().iter().take(n).map(|p| [p[0] / p[3], p[1] / p[3], p[2] / p[3]]).collect();
    let guides = t.aov_snapshot(gpu).unwrap();
    let guide = |k: usize| guides.chunks(2).map(|p| [p[k][0], p[k][1], p[k][2]]).collect();
    Shot { light, albedo: guide(0), normal: guide(1), vp: crate::camera::view_proj(&camera, 1.0), stats: t.stats() }
}

fn textured(key: &str) -> MaterialDef {
    MaterialDef { texture: Some(key.into()), roughness: 1.0, ..Default::default() }
}

/// Both kernels: the BVH walk and, where the adapter has them, ray queries.
fn devices() -> Vec<ComputeGpu> {
    [crate::gputest::shared_compute(), crate::gputest::shared_compute_rq().filter(|g| g.ray_query)].into_iter().flatten().collect()
}

#[test]
fn a_checker_shows_its_two_colours_where_they_are() {
    for gpu in devices() {
        // One repeat over the 2 m plate: 1 m squares.
        let s = scene(MaterialDef { tile: [2.0, 2.0], ..textured("t") }, &[("t", checker(512))]);
        let shot = shoot(&gpu, &s, above(4.0), &sunlit([0.0, 0.0, 1.0]), 4);
        assert_eq!((shot.stats.texture_edge, shot.stats.texture_note.clone()), (512, None));
        for (p, red) in [([-0.5, -0.5, 0.0], true), ([0.5, 0.5, 0.0], true), ([0.5, -0.5, 0.0], false), ([-0.5, 0.5, 0.0], false)] {
            let (light, albedo) = (shot.light[shot.at(p)], shot.albedo[shot.at(p)]);
            let (want, other) = if red { (0, 2) } else { (2, 0) };
            assert!(light[want] > 20.0 * light[other], "{p:?} (ray queries {}): {light:?}", gpu.ray_query);
            // The guide the denoiser keeps edges by is the texel, not the mean.
            let texel = crate::textures::srgb_to_linear(230);
            assert!((albedo[want] - texel).abs() < 0.01 && albedo[other] < 0.02, "{p:?}: guide {albedo:?}");
        }
    }
}

#[test]
fn the_filter_is_guided_by_the_mean_colour_of_a_pixel() {
    let run = |scene: &Scene3d, denoise: bool| {
        let gpu = devices().into_iter().next()?;
        let opts = PathOptions { spp: 8, bounces: 0, denoise, rt: false, ..PathOptions::default() };
        let mut t = PathTracer::new(&gpu, scene, &above(3.0), &sunlit([0.0, 0.0, -1.0]), false, (SIZE, SIZE), &opts, None).unwrap();
        while let PathStatus::Running { .. } = t.step(&gpu) {}
        t.aov_snapshot(&gpu)
    };
    let centre = 2 * (SIZE as usize / 2 * SIZE as usize + SIZE as usize / 2);
    let checked = scene(textured("c"), &[("c", checker(256))]);
    let Some((sums, first)) = run(&checked, true).zip(run(&checked, false)) else { return };
    // Without a filter the first sample's; with it the sum of all of them, so an edge has both colours.
    let light = |p: &[f32; 4]| p[0] + p[1] + p[2];
    assert!(sums.chunks(2).zip(first.chunks(2)).any(|(s, f)| (light(&s[0]) / 8.0 - light(&f[0])).abs() < 1e-3 && light(&f[0]) > 0.0));
    assert!(sums.chunks(2).any(|s| s[0][0] > 0.8 && s[0][2] > 0.8), "a pixel with some of each");
    // A plain scene keeps its guides.
    let plain = scene(MaterialDef { roughness: 1.0, ..Default::default() }, &[]);
    let (with, without) = (run(&plain, true).unwrap(), run(&plain, false).unwrap());
    assert_eq!(with[centre], without[centre]);
}

#[test]
fn a_far_checker_is_its_mean_and_gives_as_much_light() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    // 1 cm squares seen from 4 m on 48 pixels: about seven squares to a pixel.
    let s = scene(MaterialDef { tile: [0.02, 0.02], ..textured("t") }, &[("t", checker(256))]);
    let fine = shoot(&gpu, &s, above(4.0), &sunlit([0.0, 0.0, 1.0]), 4);
    let mean = crate::textures::mean_linear(&s.textures["t"]).unwrap();
    let flat = scene(MaterialDef { base_color: [mean[0], mean[1], mean[2], 1.0], roughness: 1.0, ..Default::default() }, &[]);
    let flat = shoot(&gpu, &flat, above(4.0), &sunlit([0.0, 0.0, 1.0]), 4);
    let (a, b) = (fine.light[fine.at([0.3, 0.2, 0.0])], flat.light[flat.at([0.3, 0.2, 0.0])]);
    for c in 0..3 {
        assert!((a[c] - b[c]).abs() < 0.12 * b[c], "channel {c}: {a:?} against the mean {b:?}");
        let (whole, want) = (fine.mean()[c], flat.mean()[c]);
        assert!((whole - want).abs() < 0.02 * want, "channel {c}: the picture's light {whole} against {want}");
    }
}

#[test]
fn a_tint_multiplies_the_texture_and_a_finish_is_drawn() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let grey = image(4, |_, _| [188, 188, 188, 255]);
    let s = scene(MaterialDef { base_color: [1.0, 0.5, 0.25, 1.0], ..textured("t") }, &[("t", grey)]);
    let shot = shoot(&gpu, &s, above(4.0), &sunlit([0.0, 0.0, 1.0]), 1);
    let a = shot.albedo[shot.at([0.0; 3])];
    let g = crate::textures::srgb_to_linear(188);
    assert!((a[0] - g).abs() < 0.01 && (a[1] - g * 0.5).abs() < 0.01 && (a[2] - g * 0.25).abs() < 0.01, "{a:?}");
    // Brick: the bricks and the mortar differ, which their mean cannot.
    let brick = Scene3d { meshes: vec![plate("wall-brick", 1, 0.0)], ..Default::default() };
    let shot = shoot(&gpu, &brick, above(1.5), &sunlit([0.0, 0.0, 1.0]), 1);
    let red: Vec<f32> = shot.albedo.iter().map(|a| a[1]).filter(|v| *v > 0.0).collect();
    let (lo, hi) = red.iter().fold((1.0f32, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(hi > 3.0 * lo, "green of the wall runs {lo} to {hi}");
}

#[test]
fn a_roughness_image_changes_the_highlight() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    // Left half polished, right half rough, on a metal; the sun and the eye are both overhead.
    let rough = image(256, |x, _| if x < 128 { [0, 30, 255, 255] } else { [0, 255, 255, 255] });
    let def = MaterialDef {
        base_color: [0.9, 0.9, 0.9, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        roughness_texture: Some("r".into()),
        metallic_texture: Some("r".into()),
        tile: [2.0, 2.0],
        ..Default::default()
    };
    let s = scene(def, &[("r", rough)]);
    let shot = shoot(&gpu, &s, above(1.5), &sunlit([0.0, 0.0, 1.0]), 4);
    let (polished, dull) = (shot.light[shot.at([-0.15, 0.0, 0.0])][1], shot.light[shot.at([0.15, 0.0, 0.0])][1]);
    assert!(polished > 5.0 * dull && dull > 0.0, "polished {polished}, rough {dull}");
    // Away from the highlight it is the other way round.
    let (polished, dull) = (shot.light[shot.at([-0.55, 0.0, 0.0])][1], shot.light[shot.at([0.55, 0.0, 0.0])][1]);
    assert!(polished < dull, "off the highlight: polished {polished}, rough {dull}");
}

/// Relief as steep as a rough stone's, seen from a shallow angle: what leans away from the eye is darker, not black.
#[test]
fn steep_relief_seen_at_a_shallow_angle_has_no_black_patches() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    // Squares that lean 60 degrees one way and the other.
    let lean = |x: u32, y: u32| if (x / 32 + y / 32) % 2 == 0 { [238, 128, 191, 255] } else { [18, 128, 191, 255] };
    let def = MaterialDef { normal_texture: Some("n:normal".into()), base_color: [0.5, 0.5, 0.5, 1.0], roughness: 0.6, ..Default::default() };
    let s = scene(def, &[("n:normal", image(64, lean))]);
    let sky = super::glass_tests::even_sky(1000.0, false);
    for azimuth in [0.0, 90.0, 180.0] {
        let camera = Camera::Orbit(Orbit::at_origin(azimuth, 12.0, 4.0, 14.0));
        let opts = PathOptions { spp: 128, bounces: 3, denoise: false, ..PathOptions::default() };
        let shot = shoot_with(&gpu, &s, camera, &sky, &opts);
        let mut light: Vec<f32> = shot.light.iter().zip(&shot.albedo).filter(|(_, a)| a[0] > 0.45).map(|(l, _)| l[1]).collect();
        light.sort_by(f32::total_cmp);
        // Half of the squares lean away; the few pixels at the rim of the plate show the dark beside it too.
        let (dark, mean) = (light[light.len() / 20], light.iter().sum::<f32>() / light.len() as f32);
        assert!(light.len() > 200 && mean > 150.0, "{} pixels, {mean} nits", light.len());
        assert!(dark > 0.5 * mean, "azimuth {azimuth}: {dark} nits in the patches, {mean} on average");
    }
}

#[test]
fn a_normal_map_leans_the_surface_and_its_green_has_a_direction() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let light = |map: [u8; 4], up: bool, sun: [f32; 3]| {
        let def = MaterialDef { normal_texture: Some("n:normal".into()), normal_up: up, base_color: [0.5; 4], roughness: 1.0, ..Default::default() };
        // Larger than the maps of the aux buffer.
        let s = scene(def, &[("n:normal", image(512, move |_, _| map))]);
        let shot = shoot(&gpu, &s, above(4.0), &sunlit(sun), 2);
        shot.light[shot.at([0.0; 3])][1]
    };
    // A map leaning along +u (red): brighter with the sun on that side.
    let lean_u = [218, 128, 218, 255];
    assert!(light(lean_u, false, [0.6, 0.0, 0.8]) > 1.5 * light(lean_u, false, [-0.6, 0.0, 0.8]));
    // Green leans along +v, or against it when the map's green points up the image.
    let lean_v = [128, 218, 218, 255];
    assert!(light(lean_v, false, [0.0, 0.6, 0.8]) > 1.5 * light(lean_v, false, [0.0, -0.6, 0.8]));
    assert!(light(lean_v, true, [0.0, -0.6, 0.8]) > 1.5 * light(lean_v, true, [0.0, 0.6, 0.8]));
}

/// Stripes: the first half of every tile solid, the second a hole.
fn stripes() -> ImageRgba {
    image(64, |x, _| if x < 32 { [200, 200, 200, 255] } else { [200, 200, 200, 0] })
}

/// A striped plate a metre above a floor.
fn lattice(cutout: bool) -> Scene3d {
    let def = MaterialDef { cutout, tile: [0.5, 0.5], ..textured("t") };
    let mut s = scene(def, &[("t", stripes())]);
    s.meshes = vec![plate("mat", 1, 1.0), plate("floor", 2, 0.0)];
    s
}

#[test]
fn rays_pass_through_the_holes_of_a_lattice() {
    for gpu in devices() {
        for cutout in [true, false] {
            let s = lattice(cutout);
            let m = MappedScene::build(&gpu, &s, false, None, MapBudget::of(&gpu), &Default::default()).unwrap();
            let frame = GpuFrame { tex: m.gpu.tex, ..Default::default() };
            // x = -0.9 is a stripe, x = -0.6 a hole.
            let down = |x: f32, limit: f32| GpuProbe { point: [x, 0.1, 2.0], _a: limit, normal: [0.0, 0.0, -1.0], ..Default::default() };
            let probes = [down(-0.9, 1.5), down(-0.6, 1.5), down(-0.6, 5.0)];
            let frame = GpuFrame { probe_count: probes.len() as u32, ..frame };
            let buffers = SceneBuffers { maps: m.maps, ..upload_scene(&gpu, &m.gpu) };
            let run = |entry: &str| {
                let out = if gpu.ray_query {
                    run_entry_rq(&gpu, &m.gpu, &buffers, entry, &frame, &probes)
                } else {
                    run_entry(&gpu, &buffers, entry, &frame, &probes)
                };
                out.unwrap()
            };
            // The nearest hit: the stripe at 1 m, through the hole the floor at 2 m.
            let t: Vec<f32> = run("traverse_test_main").iter().map(|h| h[0]).collect();
            let hole = if cutout { 2.0 } else { 1.0 };
            assert!((t[0] - 1.0).abs() < 1e-3 && (t[1] - hole).abs() < 1e-3, "ray queries {}: {t:?}", gpu.ray_query);
            // A shadow ray: stopped by the stripe, not by the hole, and by the floor behind it.
            let v: Vec<f32> = run("visibility_test_main").iter().map(|h| h[0]).collect();
            assert_eq!(v, [0.0, if cutout { 1.0 } else { 0.0 }, 0.0], "ray queries {}", gpu.ray_query);
        }
    }
}

#[test]
fn light_falls_through_a_lattice_by_its_open_share() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let lux = |s: &Scene3d| {
        // Probes over one period of the stripes, under the plate.
        let probes: Vec<[[f64; 3]; 2]> = (0..16).map(|i| [[-0.5 + f64::from(i) * 0.5 / 16.0, 0.0, 0.5], [0.0, 0.0, 1.0]]).collect();
        let opts = PathOptions { spp: 1, bounces: 0, ..Default::default() };
        let out = irradiance(&gpu, s, &sunlit([0.0, 0.0, 1.0]), false, &probes, &opts).unwrap();
        out.iter().map(|e| luminance(*e)).sum::<f32>() / out.len() as f32
    };
    let mut open = lattice(true);
    open.meshes.remove(0);
    let (through, all, none) = (lux(&lattice(true)), lux(&open), lux(&lattice(false)));
    assert!((through / all - 0.5).abs() < 0.1, "{through} of {all}");
    assert_eq!(none, 0.0);
}

#[test]
fn a_small_budget_shrinks_the_images_and_says_so() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let s = scene(MaterialDef { tile: [2.0, 2.0], ..textured("t") }, &[("t", checker(512))]);
    let names = || s.meshes.iter().map(|m| m.material.as_str());
    let all = MapBudget::of(&gpu);
    let full = MapPlan::of(&s, names(), all);
    assert_eq!((full.colour_edge, full.note()), (512, None));
    let small = MapPlan::of(&s, names(), MapBudget { max_bytes: 200_000, ..all });
    assert_eq!(small.colour_edge, 128, "{} bytes", small.bytes());
    assert!(small.bytes() <= 200_000 && small.note().is_some_and(|n| n.contains("128")), "{:?}", small.note());
    // No layer left: the material keeps its mean, and the note counts it.
    let none = MapPlan::of(&s, names(), MapBudget { max_layers: 0, ..all });
    assert!(none.is_empty() && none.dropped == 1);
    let mapped = MappedScene::build(&gpu, &s, false, None, MapBudget { max_layers: 0, ..all }, &Default::default()).unwrap();
    assert_eq!(mapped.gpu.tex, [0; 4]);
    assert!(mapped.note.is_some_and(|n| n.contains("mean")));
    let mean = crate::textures::mean_linear(&s.textures["t"]).unwrap();
    assert_eq!(mapped.gpu.materials[0].albedo, mean);
}

#[test]
fn a_mirrored_picture_keeps_its_relief() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let light = |mirrored: bool, sun: f32| {
        let def = MaterialDef { normal_texture: Some("n:normal".into()), base_color: [0.5; 4], roughness: 1.0, ..Default::default() };
        let mut s = scene(def, &[("n:normal", image(512, |_, _| [218, 128, 218, 255]))]);
        for uv in s.meshes[0].uvs.iter_mut().filter(|_| mirrored) {
            uv[0] = -uv[0];
        }
        let shot = shoot(&gpu, &s, above(4.0), &sunlit([sun, 0.0, 0.8]), 2);
        shot.light[shot.at([0.0; 3])][1]
    };
    // The map leans along +u, which a mirrored picture has on the other side.
    assert!(light(false, 0.6) > 1.5 * light(false, -0.6));
    assert!(light(true, -0.6) > 1.5 * light(true, 0.6), "{} {}", light(true, -0.6), light(true, 0.6));
}

/// A picture of four colours, seen from the front of a painted wall.
#[test]
fn a_painted_wall_shows_its_picture_the_right_way_round() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let (s, camera, points) = crate::material_maps_tests::pictured_wall();
    let shot = shoot(&gpu, &s, camera, &sunlit([0.0, -1.0, 0.2]), 2);
    for (p, c) in points {
        let got = shot.albedo[shot.at(p)];
        assert!(crate::material_maps_tests::same_hue(got, c), "{p:?}: {got:?}, not {c:?}");
    }
}

#[test]
fn a_sheer_lets_its_share_of_the_light_and_of_the_view_through() {
    for gpu in devices() {
        // A dark sheer over a floor, the sun and the camera straight above.
        let seen = |alpha: Option<u8>, opacity: f32| {
            let picture = image(64, move |_, _| [0, 0, 0, alpha.unwrap_or(255)]);
            let file = cadcraft_doc::arch::ImageFile::of(&picture).unwrap();
            let def = MaterialDef { blend: true, base_color: [1.0, 1.0, 1.0, opacity], ..textured("t") };
            let mut s = scene(def, &[]);
            s.image_files.insert("t".into(), file);
            s.meshes = vec![plate("mat", 1, 1.0), plate("floor", 2, 0.0)];
            if alpha.is_none() {
                s.meshes.remove(0);
            }
            let shot = shoot(&gpu, &s, above(4.0), &sunlit([0.0, 0.0, 1.0]), 64);
            let at = shot.at([0.0; 3]);
            let near: Vec<f32> = (0..36).map(|i| shot.light[at + i % 6 + (i / 6) * SIZE as usize][1]).collect();
            near.iter().sum::<f32>() / near.len() as f32
        };
        let open = seen(None, 1.0);
        // What is seen of the floor is what the view and the sun both leave of it.
        for (alpha, opacity) in [(102u8, 1.0f32), (255, 0.4), (204, 0.5)] {
            let through = 1.0 - f32::from(alpha) / 255.0 * opacity;
            let got = seen(Some(alpha), opacity) / open;
            assert!((got - through * through).abs() < 0.06, "alpha {alpha} x {opacity}: {got}, not {}", through * through);
        }
        assert!(seen(Some(255), 1.0) < 0.05 * open);
    }
}

#[test]
fn painted_ground_shows_its_picture_across_the_site_a_path_and_the_horizon() {
    let (s, camera, points) = crate::material_maps_tests::pictured_ground();
    for gpu in devices() {
        let shot = shoot(&gpu, &s, camera, &sunlit([0.0, 0.0, 1.0]), 4);
        for (p, c) in &points {
            let got = shot.albedo[shot.at(*p)];
            assert!(crate::material_maps_tests::same_hue(got, *c), "{p:?}: {got:?}, not {c:?}");
        }
    }
}

/// Seen from far, bumps too small to see make a surface rougher and not a mirror; a flat map changes nothing.
#[test]
fn bumps_too_far_to_see_roughen_the_surface() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let bumps = image(64, |x, y| if (x / 2 + y / 2) % 2 == 0 { [218, 128, 218, 255] } else { [37, 128, 218, 255] });
    let metal = |normal: Option<&str>| MaterialDef {
        base_color: [0.02, 0.02, 0.02, 1.0],
        metallic: 1.0,
        roughness: 0.3,
        normal_texture: normal.map(String::from),
        tile: [0.02, 0.02],
        ..Default::default()
    };
    let images = || vec![("bumps:normal", bumps.clone()), ("flat:normal", image(64, |_, _| [128, 128, 255, 255]))];
    let seen = |normal: Option<&str>| {
        let s = scene(metal(normal), &images());
        let shot = shoot(&gpu, &s, above(4.0), &sunlit([0.0, 0.0, 1.0]), 64);
        shot.light[shot.at([0.0, 0.0, 0.0])][1]
    };
    let (none, flat, rough) = (seen(None), seen(Some("flat:normal")), seen(Some("bumps:normal")));
    assert!((flat / none - 1.0).abs() < 0.02, "a flat map: {flat} for {none}");
    assert!(rough < 0.5 * none, "bumps: {rough}, and {none} without them");
    assert!(rough > 0.0);
}
