//! The sky as it is seen: the same clouds in the raster view and the path tracer, as fine as their
//! source, never in blocks, while the light of the scene stays the table's.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use crate::camera::Camera;
use crate::lit_frame::Lighting;
use crate::pathtrace::{Exposure, PathOptions, PathStatus, PathTracer};
use crate::{Offscreen, RenderOptions, Scene3d};
use cadcraft_arch3d::camera::FullCamera;
use cadcraft_doc::arch::{ExposureSetting, ImageRgbe, Look, ToneMap};
use cadcraft_geom::Vec3;

const PI: f32 = std::f32::consts::PI;
const W: u32 = 192;
const H: u32 = 108;

/// The light of a sky of soft clouds and fine stripes `n` texels wide, at share (u, v) of its map.
fn clouds(u: f32, v: f32, fine: f32) -> f32 {
    let soft = 1.0 + 0.5 * (u * 2.0 * PI * 24.0).sin() * (v * PI * 24.0).cos();
    soft * (1.0 + 0.6 * (u * 2.0 * PI * fine).sin().signum())
}

/// An HDR image `w` pixels wide of [`clouds`] at about a third of their light (a byte is 1/128), brighter to the red.
fn hdr(w: u32, fine: f32) -> ImageRgbe {
    let h = w / 2;
    let px = |i: u32| {
        let (u, v) = (((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32);
        let light = clouds(u, v, fine);
        [light, light * 0.8, light * 0.6].map(|c| (c * 45.0).round() as u8)
    };
    ImageRgbe {
        width: w,
        height: h,
        rgbe: (0..w * h)
            .flat_map(|i| {
                let [r, g, b] = px(i);
                [r, g, b, 129]
            })
            .collect(),
        ..Default::default()
    }
}

/// The environment of a drawing that holds `source`.
fn environment(source: &ImageRgbe, rotation: f32, horizon: f32) -> Environment {
    let (light, detail) = cadcraft_arch::hdr::stored(source);
    let rgb = light.to_rgb().iter().map(|c| c.map(|v| v as f32)).collect();
    let (width, height) = (light.width, light.height);
    let turned = Environment { rotation_deg: rotation, horizon_deg: horizon, intensity: 1.0, visible: true, daylight: true, ..Default::default() };
    let mut e = Environment { width, height, rgb, detail, ..turned };
    e.rekey();
    e
}

fn lighting(e: Environment) -> Lighting {
    let mut look = Look { exposure: ExposureSetting::Manual { ev100: 0.0 }, tone_map: ToneMap::None, ..Look::default() };
    look.sky.on = false;
    Lighting { sun: None, look, environment: Some(Arc::new(e)), ..Lighting::default() }
}

/// Looking just above the horizon along azimuth `az` degrees, `fov` degrees high.
fn camera(az: f64, fov: f64) -> Camera {
    let (s, c) = az.to_radians().sin_cos();
    Camera::Full(FullCamera::new(Vec3::ZERO, Vec3::new(c, s, 0.2), fov))
}

fn traced(gpu: &crate::pathtrace::ComputeGpu, light: &Lighting, camera: &Camera) -> (Vec<u8>, Option<String>) {
    traced_at(gpu, light, camera, 1.0 / 1.2)
}

fn traced_at(gpu: &crate::pathtrace::ComputeGpu, light: &Lighting, camera: &Camera, exposure: f32) -> (Vec<u8>, Option<String>) {
    let tone_map = crate::exposure::TONE_NONE;
    let opts = PathOptions { spp: 16, denoise: false, exposure: Exposure::Fixed(exposure), tone_map, ..PathOptions::default() };
    let mut t = PathTracer::new(gpu, &Scene3d::default(), camera, light, false, (W, H), &opts, None).unwrap();
    loop {
        match t.step(gpu) {
            PathStatus::Running { .. } => {}
            PathStatus::Done { rgba, .. } => return (rgba, t.stats().texture_note),
            s => panic!("{s:?}"),
        }
    }
}

fn raster() -> Option<Offscreen> {
    let (device, queue) = crate::gputest::shared_device()?;
    Some(Offscreen::with_device(device, queue, (W, H)))
}

/// What the raster view shows.
fn shown(r: &mut Offscreen, camera: &Camera, light: &Lighting) -> Vec<u8> {
    let scene = Scene3d::default();
    let frame = r.lit_frame(&scene, 1, [0.0; 3], light, false).unwrap();
    r.render_with(&scene, 1, camera, &crate::Light::DEFAULT, &RenderOptions { lit: Some(&frame), ..Default::default() });
    r.read_rgba().unwrap()
}

/// The linear light of the green channel along the picture's rows.
fn green(rgba: &[u8]) -> Vec<f32> {
    rgba.chunks_exact(4).map(|p| crate::textures::srgb_to_linear(p[1])).collect()
}

/// The share of neighbours along the rows that are equal to the byte: blocks of one texel have many.
fn flat(rgba: &[u8]) -> f32 {
    let row = |r: &[u8]| r.chunks_exact(4).zip(r.chunks_exact(4).skip(1)).filter(|(a, b)| a[1] == b[1]).count();
    rgba.chunks_exact(W as usize * 4).map(row).sum::<usize>() as f32 / ((W - 1) * H) as f32
}

#[test]
fn a_shared_exponent_keeps_a_colour_to_a_five_hundredth() {
    for c in [[0.0; 3], [1.0, 0.5, 0.25], [60_000.0, 3.0, 70.0], [0.013, 0.012, 0.011], [511.7, 1.0, 1023.9], [65_408.0; 3]] {
        let bits = rgb9e5(c);
        let step = ((bits >> 27) as f32 - 24.0).exp2();
        let back = [bits, bits >> 9, bits >> 18].map(|m| (m & 511) as f32 * step);
        let most = c.iter().copied().fold(0.0, f32::max);
        for k in 0..3 {
            assert!((back[k] - c[k]).abs() <= most / 500.0, "{c:?} came back as {back:?}");
        }
    }
}

#[test]
fn a_finer_source_comes_back_from_the_small_map_and_its_detail() {
    let source = hdr(4096, 512.0);
    let e = environment(&source, 0.0, 0.0);
    assert_eq!((e.width, e.height), (1024, 512), "what lights the scene stays small");
    let file = e.detail.as_ref().unwrap();
    assert_eq!(file.size, [4096, 2048]);
    assert!(file.bytes().len() < 8 << 20, "{} bytes for a picture of 32 MiB", file.bytes().len());
    let ([w, h], texels) = detailed(&e).unwrap();
    assert_eq!([w, h], [4096, 2048]);
    let mut off: Vec<f32> = (0..texels.len())
        .step_by(997)
        .map(|i| {
            let want = source.pixel_rgb(i as u32 % w, i as u32 / w)[1] as f32;
            (texels[i][1] / want - 1.0).abs()
        })
        .collect();
    off.sort_by(f32::total_cmp);
    assert!(off[off.len() / 2] < 0.03 && off[off.len() * 95 / 100] < 0.12, "median {} and 95th {}", off[off.len() / 2], off[off.len() * 95 / 100]);
}

#[test]
fn a_small_source_has_no_detail_and_stays_as_it_is() {
    let source = hdr(1024, 64.0);
    let (light, detail) = cadcraft_arch::hdr::stored(&source);
    assert!(detail.is_none() && light == source);
}

#[test]
fn the_picture_is_made_once_however_the_sky_is_turned() {
    let e = environment(&hdr(64, 8.0), 0.0, 0.0);
    let turned = Environment { rotation_deg: 40.0, intensity: 3.0, ..e.clone() };
    assert_eq!(levels(&e).key, levels(&turned).key);
    let mut brighter = e.clone();
    brighter.rgb[3] = [9.0; 3];
    assert_ne!(levels(&e).key, levels(&brighter).key);
}

#[test]
fn a_mip_level_is_the_mean_of_the_one_before() {
    let texels = vec![[1.0, 2.0, 3.0], [3.0, 2.0, 1.0], [5.0, 0.0, 0.0], [7.0, 0.0, 4.0]];
    assert_eq!(halved(&texels, [2, 2]), [[4.0, 1.0, 2.0]]);
    let last = levels(&environment(&hdr(64, 8.0), 0.0, 0.0)).levels.len();
    assert_eq!(last, 7, "64 x 32 down to one texel");
}

/// The path-traced sky of a 1024 pixel map is smooth and not made of its texels.
#[test]
fn a_small_sky_is_smooth_in_the_path_tracer() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    // 8 degrees over 108 rows: a texel of the map is about five pixels wide.
    let source = ImageRgbe {
        width: 1024,
        height: 512,
        rgbe: (0..1024u32 * 512)
            .flat_map(|i| {
                let v = 40 + (i % 1024 % 32) as u8 * 6;
                [v, v, v, 128]
            })
            .collect(),
        ..Default::default()
    };
    let light = lighting(environment(&source, 0.0, 0.0));
    let (rgba, note) = traced(&gpu, &light, &camera(20.0, 8.0));
    assert_eq!(note, None);
    assert!(flat(&rgba) < 0.5, "{} of the neighbours are equal", flat(&rgba));
}

/// Both renderers show a fine sky alike, wherever it is turned and raised, and finer than the map
/// that lights the scene could.
#[test]
fn both_renderers_show_the_same_fine_sky_in_the_same_direction() {
    let (Some(gpu), Some(mut raster)) = (crate::gputest::shared_compute(), raster()) else { return };
    // Stripes four pixels of the source wide, gone from the map of 1024.
    let source = hdr(4096, 512.0);
    for (turn, raise) in [(0.0, 0.0), (75.0, 6.0)] {
        let e = environment(&source, turn, raise);
        let light = lighting(e.clone());
        for az in [20.0, 175.0] {
            let camera = camera(az, 12.0);
            let (still, note) = traced(&gpu, &light, &camera);
            assert_eq!(note, None);
            let view = shown(&mut raster, &camera, &light);
            let (a, b) = (green(&still), green(&view));
            let mean = a.iter().sum::<f32>() / a.len() as f32;
            let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len() as f32;
            assert!(off < 0.08 * mean, "azimuth {az}, turned {turn}: {off} apart by a mean of {mean}");
            // The stripes are there: a pixel differs from the smooth clouds by a good share.
            let across = a.windows(5).map(|w| w.iter().copied().fold(0.0, f32::max) - w.iter().copied().fold(f32::MAX, f32::min)).sum::<f32>();
            assert!(across / a.len() as f32 > 0.5 * mean, "azimuth {az}: the stripes are {} of {mean}", across / a.len() as f32);
        }
    }
}

/// The light at a point is the small map's, with the detail or without it.
#[test]
fn the_detail_does_not_change_the_light() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let e = environment(&hdr(2048, 256.0), 0.0, 0.0);
    let plain = Environment { detail: None, ..e.clone() };
    assert_eq!(crate::pathtrace::env::env_table(&e).radiance, crate::pathtrace::env::env_table(&plain).radiance);
    let at = |e: Environment| {
        let probes = [[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]];
        let opts = PathOptions { spp: 64, bounces: 0, ..PathOptions::default() };
        crate::pathtrace::irradiance(&gpu, &Scene3d::default(), &lighting(e), false, &probes, &opts).unwrap()
    };
    assert_eq!(at(e), at(plain));
}

#[test]
fn a_sky_past_its_share_of_memory_is_halved_and_says_so() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let e = environment(&hdr(4096, 512.0), 0.0, 0.0);
    let full = SkyTexture::upload(&gpu.device, &gpu.queue, &e, u64::MAX, 0).unwrap();
    assert_eq!((full.size, full.note(&e)), ([4096, 2048], None));
    let tight = SkyTexture::upload(&gpu.device, &gpu.queue, &e, 12 << 20, 0).unwrap();
    assert_eq!(tight.size, [2048, 1024]);
    assert_eq!(tight.note(&e).unwrap(), "the sky is drawn at 2048 pixels instead of 4096 to fit memory");
    assert_eq!(SkyTexture::upload(&gpu.device, &gpu.queue, &e, 12 << 20, 1).unwrap().size, [1024, 512]);
    assert!(SkyTexture::upload(&gpu.device, &gpu.queue, &e, 0, 0).is_none());
    // What it takes is what is kept for it, and no more.
    assert_eq!(SkyTexture::upload(&gpu.device, &gpu.queue, &e, bytes(&e), 0).unwrap().size, [4096, 2048]);
    let small = environment(&hdr(64, 8.0), 0.0, 0.0);
    assert!(bytes(&small) < 64 * 32 * 4 * 3 / 2);
}

/// The bundled sky given as a file of its own shows and lights as the library's item does.
#[test]
fn a_sky_of_ones_own_renders_as_the_same_sky_from_the_library() {
    use cadcraft_doc::arch::{ArchModel, Backdrop};
    let (Some(gpu), Some(mut raster)) = (crate::gputest::shared_compute(), raster()) else { return };
    let img =
        cadcraft_arch::hdr::read_hdr(include_bytes!("../../../assets/library/sample/hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr")).unwrap();
    let mut look = Look { exposure: ExposureSetting::Manual { ev100: 14.0 }, tone_map: ToneMap::None, ..Look::default() };
    look.sky.on = false;
    let mut under = |id: &str| {
        let mut model = ArchModel::default();
        model.hdr_images.insert(id.into(), img.clone());
        model.backdrop = Some(Backdrop::Hdri { image: id.into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let environment = crate::environment_for(&model, &look, None);
        assert!(environment.is_some());
        let light = Lighting { sun: None, look: look.clone(), environment, ..Lighting::default() };
        let view = green(&shown(&mut raster, &camera(60.0, 50.0), &light));
        let (still, _) = traced_at(&gpu, &light, &camera(60.0, 50.0), crate::exposure::ev100_scale(14.0));
        let still = green(&still);
        let probes = [[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]];
        let opts = PathOptions { spp: 256, bounces: 0, ..PathOptions::default() };
        let lux = crate::pathtrace::irradiance(&gpu, &Scene3d::default(), &light, false, &probes, &opts).unwrap()[0][1];
        [view.iter().sum::<f32>() / view.len() as f32, still.iter().sum::<f32>() / still.len() as f32, lux]
    };
    let (item, own) = (under("polyhaven:kloofendal-puresky"), under("my sky"));
    assert!(item[0] > 0.05 && item[1] > 0.05 && item[2] > 1000.0, "a day sky at a day's exposure: {item:?}");
    for (what, (a, b)) in ["the view", "the still", "the light"].iter().zip(item.iter().zip(&own)) {
        assert!((b / a - 1.0).abs() < 0.03, "{what}: {b} for {a}");
    }
}

/// One absurd pixel is only that: the rest of the sky keeps its light, at every size.
#[test]
fn one_absurd_pixel_leaves_the_rest_of_the_sky_alone() {
    let mut e = environment(&hdr(64, 8.0), 0.0, 0.0);
    let plain = levels(&e);
    e.rgb[1000] = [1.0e30, 5.0, 5.0];
    let odd = make(&e, 1);
    let read = |l: &SkyLevels, i: usize| {
        let bits = l.levels[0][i];
        (bits >> 9 & 511) as f32 * ((bits >> 27) as f32 - 24.0).exp2() * l.scale
    };
    for i in [0, 500, 999, 1001, 2000] {
        assert!((read(&odd, i) / read(&plain, i) - 1.0).abs() < 0.01, "{i}: {} for {}", read(&odd, i), read(&plain, i));
    }
    // A real sun fits with the sky beside it.
    e.rgb[1000] = [6.0e4; 3];
    let sun = make(&e, 2);
    assert!((read(&sun, 1000) / 6.0e4 - 1.0).abs() < 0.01 && (read(&sun, 999) / read(&plain, 999) - 1.0).abs() < 0.01);
}

/// Such a pixel in a drawing's image gives no more light than the sun's disc would.
#[test]
fn an_absurd_pixel_of_an_hdr_image_is_no_brighter_than_the_sun() {
    use cadcraft_doc::arch::{ArchModel, Backdrop};
    let mut img = hdr(64, 8.0);
    img.rgbe[4000..4004].copy_from_slice(&[255; 4]);
    let mut model = ArchModel::default();
    model.hdr_images.insert("sky".into(), img);
    model.backdrop = Some(Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
    let e = crate::environment_for(&model, &Look::default(), None).unwrap();
    assert!(e.rgb.iter().flatten().all(|v| *v <= 2.0e9), "the sun's disc is the brightest thing there is");
}

/// The look's own stops for the seen sky: both renderers show it a quarter as bright at -2, and the ground it
/// lights stays the same to the byte.
#[test]
fn the_seen_sky_is_dimmed_and_what_it_lights_is_not() {
    let Some(mut r) = raster() else { return };
    let light = lighting(environment(&hdr(512, 32.0), 0.0, 0.0));
    let mut dim = light.clone();
    dim.look.sky.view_stops = -2.0;
    let view = camera(30.0, 40.0);
    let quarter = |bright: &[u8], dark: &[u8], what: &str| {
        for (a, b) in green(bright).iter().zip(green(dark)).filter(|(a, _)| **a < 0.95) {
            assert!((a * 0.25 - b).abs() < 0.006, "{what}: {b} beside {a}");
        }
    };
    let bright = shown(&mut r, &view, &light);
    assert!(green(&bright).iter().sum::<f32>() > 0.2 * (W * H) as f32, "the sky shows");
    quarter(&bright, &shown(&mut r, &view, &dim), "raster");

    let mut floor = crate::types::Mesh::new("floor", crate::types::ArchId(1));
    floor.push_prism(&[[-9.0, -9.0], [9.0, -9.0], [9.0, 9.0], [-9.0, 9.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y)), -2.1, -2.0);
    let scene = Scene3d { bounds: floor.bounds(), meshes: vec![floor], ..Default::default() };
    let down = Camera::Full(FullCamera::new(Vec3::ZERO, Vec3::new(1.0, 0.0, -2.0), 40.0));
    let mut ground = |light: &Lighting| {
        let frame = r.lit_frame(&scene, 2, [0.0; 3], light, false).unwrap();
        r.render_with(&scene, 2, &down, &crate::Light::DEFAULT, &RenderOptions { lit: Some(&frame), ..Default::default() });
        r.read_rgba().unwrap()
    };
    assert!(ground(&light) == ground(&dim), "the ground is lit as before");

    let Some(gpu) = crate::gputest::shared_compute() else { return };
    quarter(&traced(&gpu, &light, &view).0, &traced(&gpu, &dim, &view).0, "path tracer");
}
