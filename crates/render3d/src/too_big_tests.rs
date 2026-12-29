//! Scenes a graphics card has no room for, and cards that give up: an error, never an empty picture.

use crate::camera::{Camera, Orbit};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::pathtrace::{PathOptions, PathStatus, PathTracer, irradiance};
use crate::types::{ArchId, Mesh, Scene3d};

fn triangle(material: &str) -> Mesh {
    let mut m = Mesh::new(material, ArchId(1));
    m.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into();
    m.normals = vec![[0.0, 0.0, 1.0]; 3].into();
    m.uvs = vec![[0.0, 0.0]; 3].into();
    m.indices = vec![0, 1, 2].into();
    m
}

fn scene(m: Mesh) -> Scene3d {
    Scene3d { bounds: triangle("wall").bounds(), meshes: vec![m], ..Default::default() }
}

fn camera() -> Camera {
    Camera::Orbit(Orbit::fit(&triangle("wall").bounds()))
}

/// More corners than one buffer of a WebGL2-class device holds.
fn too_many_corners() -> Scene3d {
    let mut m = triangle("terrain");
    m.positions.resize(9_000_000, [0.0; 3]);
    scene(m)
}

/// More triangles than the path tracer takes.
fn too_many_triangles() -> Scene3d {
    let mut m = triangle("terrain");
    m.indices = [0, 1, 2].repeat(8_000_001).into();
    scene(m)
}

#[test]
fn a_view_of_a_scene_that_does_not_fit_is_an_error_and_the_next_one_draws() {
    let Some((device, queue)) = crate::gputest::shared_device() else { return };
    let mut off = Offscreen::with_device(device, queue, (32, 32));
    let small = scene(triangle("wall"));
    off.render(&small, 1, &camera(), &Light::DEFAULT);
    let drawn = off.read_rgba().unwrap();
    for style in [Style::Shaded, Style::HiddenLine] {
        off.render_with(&too_many_corners(), 2, &camera(), &Light::DEFAULT, &RenderOptions { style, ..Default::default() });
        let why = off.read_rgba().unwrap_err().to_string();
        assert!(why.starts_with("the scene is too big") && why.contains("288 MB") && why.contains("268 MB"), "{why}");
        assert!(why.contains("1 x terrain"), "{why}");
        assert_eq!(off.problem(), Some(why));
    }
    assert!(off.lit_frame(&too_many_corners(), 2, [0.0; 3], &Lighting::default(), true).is_none());
    off.render(&small, 1, &camera(), &Light::DEFAULT);
    assert_eq!(off.read_rgba().unwrap(), drawn);
    assert_eq!(off.problem(), None);
}

#[test]
fn a_path_trace_of_a_scene_that_does_not_fit_is_an_error() {
    let Some(gpu) = crate::gputest::shared_compute() else { return };
    let big = too_many_triangles();
    let opts = PathOptions { spp: 1, ..Default::default() };
    let light = Lighting::default();
    let still = PathTracer::new(&gpu, &big, &camera(), &light, false, (8, 8), &opts, None).map(|_| ());
    let lux = irradiance(&gpu, &big, &light, false, &[[[0.0; 3], [0.0, 0.0, 1.0]]], &opts).map(|_| ());
    for why in [still, lux].map(|r| r.unwrap_err()) {
        assert!(why.contains("8,000,001 triangles") && why.contains("at most 8,000,000"), "{why}");
        assert!(why.contains("1 x terrain (8,000,001 triangles)"), "{why}");
    }
}

#[test]
fn a_card_that_is_lost_during_a_path_trace_fails_it() {
    // Its own device: the shared ones must live.
    let Some(shared) = crate::gputest::shared_compute() else { return };
    let Some((device, queue)) = crate::gputest::device_and_queue() else { return };
    crate::faults::watch_loss(&device);
    let gpu = crate::pathtrace::ComputeGpu::new(device.clone(), queue, shared.info.clone(), false, false, String::new());
    let opts = PathOptions { spp: 4, spp_per_step: 1, denoise: false, ..Default::default() };
    let small = scene(triangle("wall"));
    let mut t = PathTracer::new(&gpu, &small, &camera(), &Lighting::default(), false, (16, 16), &opts, None).unwrap();
    assert!(matches!(t.step(&gpu), PathStatus::Running { .. }));
    device.destroy();
    let mut last = t.step(&gpu);
    for _ in 0..50 {
        if !matches!(last, PathStatus::Running { .. }) {
            break;
        }
        last = t.step(&gpu);
    }
    assert!(matches!(&last, PathStatus::Failed(why) if why.contains("stopped working")), "{last:?}");
    assert!(crate::faults::lost(&device).is_some() && crate::faults::lost(&shared.device).is_none());
}
