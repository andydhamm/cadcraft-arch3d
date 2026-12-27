//! The sun's shadow in the raster view, and what its metals mirror.
#![allow(clippy::unwrap_used, clippy::panic)]

use crate::camera::{Camera, FullCamera, view_proj};
use crate::environment::Environment;
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions};
use crate::texels::decode;
use crate::types::{ArchId, Bounds3, MaterialDef, Mesh, Scene3d};
use cadcraft_geom::{Vec2, Vec3};
use std::sync::Arc;

const SIZE: (u32, u32) = (320, 240);

fn renderer() -> Option<Offscreen> {
    let (device, queue) = crate::gputest::shared_device()?;
    Some(Offscreen::with_device(device, queue, SIZE))
}

fn block(material: &str, id: u32, lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.push_prism(&[Vec2::new(lo[0], lo[1]), Vec2::new(hi[0], lo[1]), Vec2::new(hi[0], hi[1]), Vec2::new(lo[0], hi[1])], lo[2], hi[2]);
    m
}

/// One sheet without thickness through four corners.
fn sheet(material: &str, id: u32, corners: [[f32; 3]; 4]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.positions.extend(corners);
    m.normals.extend([[0.0, 0.0, 1.0]; 4]);
    m.uvs.extend([[0.0; 2]; 4]);
    m.indices = vec![0, 1, 2, 0, 2, 3];
    m
}

fn eye(from: [f64; 3], to: [f64; 3], fov: f64) -> Camera {
    let v = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    Camera::Full(FullCamera::new(v(from), v(to), fov))
}

struct Shot {
    rgba: Vec<u8>,
    vp: [[f32; 4]; 4],
}

impl Shot {
    fn of(off: &mut Offscreen, scene: &Scene3d, key: u64, camera: &Camera, lighting: &Lighting) -> Shot {
        let e = camera.eye();
        let frame = off.lit_frame(scene, key, [e.x, e.y, e.z], lighting, false).expect("a lit frame");
        let light = lighting.sun.unwrap_or(Light::DEFAULT);
        off.render_with(scene, key, camera, &light, &RenderOptions { lit: Some(&frame), ..Default::default() });
        Shot { rgba: off.read_rgba().unwrap(), vp: view_proj(camera, f64::from(SIZE.0) / f64::from(SIZE.1)) }
    }

    /// Where world point `p` is drawn, in pixels.
    fn place(&self, p: [f32; 3]) -> [f32; 2] {
        let clip: Vec<f32> = (0..4).map(|r| (0..3).map(|c| self.vp[c][r] * p[c]).sum::<f32>() + self.vp[3][r]).collect();
        [(clip[0] / clip[3] * 0.5 + 0.5) * SIZE.0 as f32, (0.5 - clip[1] / clip[3] * 0.5) * SIZE.1 as f32]
    }

    /// The colour in linear light of a pixel.
    fn pixel(&self, x: u32, y: u32) -> [f32; 3] {
        let i = ((y.min(SIZE.1 - 1) * SIZE.0 + x.min(SIZE.0 - 1)) * 4) as usize;
        [0, 1, 2].map(|c| decode(self.rgba[i + c]))
    }

    /// The colour in linear light where world point `p` is drawn.
    fn at(&self, p: [f32; 3]) -> [f32; 3] {
        let [x, y] = self.place(p);
        self.pixel(x as u32, y as u32)
    }
}

fn sunny(dir: [f32; 3]) -> Lighting {
    Lighting { sun: Some(Light { dir, ..Light::DEFAULT }), sun_shadow: true, ..Default::default() }
}

/// Bounds of a wide yard: a texel of the sun's map is about 6 cm there.
fn wide() -> Bounds3 {
    Bounds3::new([-24.0, -24.0, -0.1], [24.0, 24.0, 6.0])
}

/// The sun shines at a wall from the open side of a room whose ceiling is a single sheet: the wall is in
/// the ceiling's shadow right up to it.
#[test]
fn a_wall_is_dark_right_up_to_a_thin_ceiling() {
    let Some(mut off) = renderer() else { return };
    let ceiling = sheet("ceiling", 3, [[-3.0, -9.0, 2.7], [3.0, -9.0, 2.7], [3.0, 3.0, 2.7], [-3.0, 3.0, 2.7]]);
    let meshes = vec![block("floor", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]), block("wall", 2, [-3.0, 3.0, 0.0], [3.0, 3.2, 2.7]), ceiling];
    let edges = vec![[-3.0, -9.0, 3.0, -9.0], [3.0, -9.0, 3.0, 3.0], [3.0, 3.0, -3.0, 3.0], [-3.0, 3.0, -3.0, -9.0]];
    let room = cadcraft_arch3d::spaces::Space { room: ArchId(3), edges, ceiling: [0.0, 0.0, 2.75], ..Default::default() };
    let scene = Scene3d { meshes, bounds: wide(), spaces: vec![room], ..Default::default() };
    let camera = eye([0.4, 0.0, 1.6], [0.0, 3.0, 2.3], 50.0);
    for (key, dir) in [(1, [-0.28, -0.77, 0.57]), (2, [0.5, -0.5, 0.7]), (3, [0.05, -0.9, 0.42])] {
        let shot = Shot::of(&mut off, &scene, key, &camera, &sunny(dir));
        let calm = shot.at([0.0, 3.0, 2.0])[1];
        for k in 0..240 {
            let x = -1.2 + 0.01 * k as f32;
            for z in [2.66, 2.68, 2.69] {
                let here = shot.at([x, 3.0, z])[1];
                assert!(here < 1.05 * calm, "sun {dir:?}: light at {x}, {z}: {here}, the wall has {calm}");
            }
        }
    }
}

/// A floor and a wall in the sun meet: no line of shadow lies between them.
#[test]
fn a_corner_in_the_sun_has_no_dark_line() {
    let Some(mut off) = renderer() else { return };
    let meshes = vec![block("wall", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]), block("wall", 2, [-3.0, 3.0, 0.0], [3.0, 3.2, 2.7])];
    let scene = Scene3d { meshes, bounds: wide(), ..Default::default() };
    let camera = eye([0.4, 1.4, 1.2], [0.0, 3.0, 0.0], 50.0);
    for (key, dir) in [(1, [-0.28, -0.77, 0.57]), (2, [0.5, -0.3, 0.8]), (3, [0.05, -0.9, 0.3])] {
        let shot = Shot::of(&mut off, &scene, key, &camera, &sunny(dir));
        let least = shot.at([0.0, 3.0, 0.4])[1].min(shot.at([0.0, 2.4, 0.0])[1]);
        for k in 0..100 {
            let x = -0.5 + 0.01 * k as f32;
            let (a, b) = (shot.place([x, 2.8, 0.0]), shot.place([x, 3.0, 0.15]));
            for t in 0..60 {
                let t = t as f32 / 59.0;
                let here = shot.pixel((a[0] + (b[0] - a[0]) * t) as u32, (a[1] + (b[1] - a[1]) * t) as u32)[1];
                assert!(here > 0.93 * least, "sun {dir:?}: {here} at {x}, beside {least}");
            }
        }
    }
}

/// The edge of a shadow is a line, not the outline of the map's texels.
#[test]
fn the_edge_of_a_shadow_is_straight() {
    let Some(mut off) = renderer() else { return };
    let meshes = vec![block("floor", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]), block("wall", 2, [-6.0, 1.0, 0.0], [6.0, 1.2, 2.0])];
    let scene = Scene3d { meshes, bounds: wide(), ..Default::default() };
    // From above, before the wall's shadow, whose edge runs along x.
    let camera = eye([0.0, -1.0, 3.0], [0.0, -0.6, 0.0], 40.0);
    let shot = Shot::of(&mut off, &scene, 1, &camera, &sunny([0.31, 0.77, 0.75]));
    let mut edge = Vec::new();
    for x in 20..SIZE.0 - 20 {
        let column: Vec<f32> = (0..SIZE.1).map(|y| shot.pixel(x, y)[1]).collect();
        let (dark, light) = column.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        assert!(light > 1.5 * dark, "column {x} crosses the edge");
        // The rows' share of light added up says where the edge is, to a part of a pixel.
        edge.push(column.iter().map(|v| (v - dark) / (light - dark)).sum::<f32>());
    }
    let n = edge.len() as f32;
    let middle = (n - 1.0) / 2.0;
    let mean = edge.iter().sum::<f32>() / n;
    let (mut xy, mut xx) = (0.0, 0.0);
    for (i, e) in edge.iter().enumerate() {
        xy += (i as f32 - middle) * (e - mean);
        xx += (i as f32 - middle).powi(2);
    }
    let off_line = |i: usize| (edge[i] - mean - (i as f32 - middle) * xy / xx).abs();
    let worst = (0..edge.len()).map(off_line).fold(0.0, f32::max);
    // A texel is 6 cm, about 7 pixels here.
    assert!(worst < 2.0, "the edge leaves its line by {worst} pixels");
}

/// A batten and the side of a step are narrower than a texel of the map: they stay in the sun, and a rail's
/// shadow of two texels stays on the wall behind it.
#[test]
fn what_is_narrow_keeps_its_light_and_its_shadow() {
    let Some(mut off) = renderer() else { return };
    let mut meshes = vec![block("wall", 1, [-24.0, 3.0, -0.1], [24.0, 3.2, 6.0])];
    // Four battens 5 cm wide and 3 cm deep, and a rail half a metre before the wall.
    meshes.extend((0..4).map(|k| block("wall", 2 + k, [f64::from(k) * 0.31, 2.97, 0.0], [f64::from(k) * 0.31 + 0.05, 3.0, 1.4])));
    meshes.push(block("wall", 9, [-3.0, 2.44, 2.6], [3.0, 2.5, 2.75]));
    let scene = Scene3d { meshes, bounds: wide(), ..Default::default() };
    for (key, dir) in [(1, [-0.3, -0.75, 0.55]), (2, [0.4, -0.8, 0.45])] {
        let near = Shot::of(&mut off, &scene, key, &eye([0.5, 0.8, 0.9], [0.5, 3.0, 0.9], 40.0), &sunny(dir));
        let lit = near.at([0.2, 3.0, 0.9])[1];
        for x in [0.025, 0.335, 0.645, 0.955] {
            for z in [0.5, 0.8, 1.1] {
                let here = near.at([x, 2.97, z])[1];
                assert!(here > 0.93 * lit, "sun {dir:?}: the batten at {x}, {z} has {here}, the wall {lit}");
            }
        }
        let far = Shot::of(&mut off, &scene, key, &eye([0.0, 0.0, 2.0], [0.0, 3.0, 2.0], 45.0), &sunny(dir));
        // The rail's shadow falls by half a metre's share of the sun's height.
        let z = 2.67 - 0.53 * dir[2] / -dir[1];
        for k in 0..20 {
            let here = far.at([-0.8 + 0.08 * k as f32, 3.0, z])[1];
            assert!(here < 0.75 * lit, "sun {dir:?}: the rail's shadow has {here}, the wall {lit}");
        }
    }
}

/// Blue above, red below: over the horizon in the east it is green instead.
fn coloured_sky(rotation_deg: f32) -> Arc<Environment> {
    let (w, h) = (64u32, 32u32);
    let texel = |x: u32, y: u32| match (y < h / 2, x.abs_diff(w / 2) < w / 8) {
        (true, true) => [500.0, 6000.0, 500.0],
        (true, false) => [500.0, 500.0, 6000.0],
        _ => [2000.0, 300.0, 300.0],
    };
    let rgb = (0..h).flat_map(|y| (0..w).map(move |x| texel(x, y))).collect();
    let mut e = Environment { width: w, height: h, rgb, intensity: 1.0, rotation_deg, ..Default::default() };
    e.key = e.compute_key();
    Arc::new(e)
}

fn metal(roughness: f32) -> MaterialDef {
    MaterialDef { base_color: [0.9, 0.9, 0.9, 1.0], metallic: 1.0, roughness, ..Default::default() }
}

/// Lit by `sky` alone, exposed so that 4915 nits are white.
fn under(sky: Arc<Environment>) -> Lighting {
    let mut l = Lighting { sun: None, environment: Some(sky), ..Default::default() };
    l.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 12.0 };
    l.look.tone_map = cadcraft_doc::arch::ToneMap::None;
    l
}

/// Which of the three channels is the brightest, and by how much of the next.
fn hue(c: [f32; 3]) -> (usize, f32) {
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| c[*b].total_cmp(&c[*a]));
    (order[0], c[order[0]] / c[order[1]].max(1e-6))
}

#[test]
fn a_metal_mirrors_what_lies_where_it_looks() {
    let Some(mut off) = renderer() else { return };
    // A panel along y that faces east, and a sheet lying down.
    let mut scene = Scene3d {
        meshes: vec![block("mat", 1, [-0.1, -1.0, 0.0], [0.0, 1.0, 2.0]), block("mat", 2, [2.0, -1.0, 0.9], [3.0, 1.0, 1.0])],
        bounds: Bounds3::new([-1.0, -1.0, 0.0], [3.0, 1.0, 2.0]),
        ..Default::default()
    };
    scene.materials.insert("mat".into(), metal(0.15));
    let before = |z: f64| eye([1.5, 0.0, z], [0.0, 0.0, 1.0], 40.0);
    // Seen from below the panel mirrors the sky in the east, from above the ground.
    let shot = |off: &mut Offscreen, camera: &Camera, turn: f32, key: u64| Shot::of(off, &scene, key, camera, &under(coloured_sky(turn)));
    let east = hue(shot(&mut off, &before(0.4), 0.0, 1).at([0.0, 0.0, 1.0]));
    assert!(east.0 == 1 && east.1 > 2.0, "the green east: {east:?}");
    let turned = hue(shot(&mut off, &before(0.4), 180.0, 1).at([0.0, 0.0, 1.0]));
    assert!(turned.0 == 2 && turned.1 > 2.0, "the sky turned round: {turned:?}");
    let ground = hue(shot(&mut off, &before(1.9), 0.0, 1).at([0.0, 0.0, 1.0]));
    assert!(ground.0 == 0 && ground.1 > 2.0, "the red ground: {ground:?}");
    let up = hue(shot(&mut off, &eye([2.5, -1.2, 2.6], [2.5, 0.0, 1.0], 40.0), 0.0, 1).at([2.5, 0.0, 1.0]));
    assert!(up.0 == 2 && up.1 > 2.0, "the blue sky: {up:?}");
    // A rough one tells them less apart.
    scene.materials.insert("mat".into(), metal(0.9));
    let rough = hue(Shot::of(&mut off, &scene, 2, &before(0.4), &under(coloured_sky(0.0))).at([0.0, 0.0, 1.0]));
    assert!(rough.1 < east.1, "rough {rough:?}, smooth {east:?}");
}

/// The picture of a sky is black below its horizon: a metal mirrors a ground in the sun there.
#[test]
fn a_metal_mirrors_a_ground_the_sky_does_not_have() {
    let Some(mut off) = renderer() else { return };
    let mut e = Environment { width: 32, height: 16, intensity: 1.0, ..Default::default() };
    e.rgb = (0..512).map(|i| if i < 256 { [2000.0; 3] } else { [0.0; 3] }).collect();
    e.key = e.compute_key();
    let mut scene = Scene3d {
        meshes: vec![block("mat", 1, [-0.1, -1.0, 0.0], [0.0, 1.0, 2.0])],
        bounds: Bounds3::new([-1.0, -1.0, 0.0], [3.0, 1.0, 2.0]),
        ..Default::default()
    };
    scene.materials.insert("mat".into(), metal(0.15));
    let night = under(Arc::new(e));
    let day = Lighting { sun: Some(Light { dir: [-0.6, 0.0, 0.8], ..Light::DEFAULT }), ..night.clone() };
    let camera = eye([1.5, 0.0, 1.9], [0.0, 0.0, 1.0], 40.0);
    // The panel faces away from the sun. The ground gives back a fifth of 6283 lx, and of 80000 more by day.
    for (key, lighting, lux) in [(1, night, 6283.0), (2, day, 86_283.0)] {
        let got = Shot::of(&mut off, &scene, key, &camera, &lighting).at([0.0, 0.0, 1.0])[1];
        let want = (0.9 * 0.2 / std::f32::consts::PI * lux / 4915.0f32).min(1.0);
        assert!((got - want).abs() < 0.12 * want, "{got}, not {want} under {lux} lx");
    }
}

/// A metal sends back as much as falls on it: under an even sky a mirror is as bright as the sky, and a
/// plain surface keeps its own light.
#[test]
fn a_metal_is_as_bright_as_what_it_mirrors() {
    let Some(mut off) = renderer() else { return };
    let mut e = Environment { width: 32, height: 16, rgb: vec![[2000.0; 3]; 512], intensity: 1.0, ..Default::default() };
    e.key = e.compute_key();
    let sky = Arc::new(e);
    let camera = eye([0.0, -1.0, 2.0], [0.0, 0.0, 0.0], 30.0);
    let mut look = |def: MaterialDef, key: u64| {
        let mut s = Scene3d {
            meshes: vec![block("mat", 1, [-2.0, -2.0, -0.1], [2.0, 2.0, 0.0])],
            bounds: Bounds3::new([-2.0; 3], [2.0; 3]),
            ..Default::default()
        };
        s.materials.insert("mat".into(), def);
        Shot::of(&mut off, &s, key, &camera, &under(Arc::clone(&sky))).at([0.0; 3])[1]
    };
    let plain = look(MaterialDef { metallic: 0.0, ..metal(0.5) }, 1);
    // 2000 nits at EV 12, from a surface that returns nine tenths.
    let want = 0.9 * 2000.0 / (1.2 * 4096.0);
    assert!((plain - want).abs() < 0.02 * want, "plain {plain}, not {want}");
    for (key, rough) in [(2, 0.1), (3, 0.4)] {
        let mirror = look(metal(rough), key);
        assert!((0.85..1.05).contains(&(mirror / want)), "a metal of roughness {rough}: {mirror}, not {want}");
    }
}

/// In a room a metal mirrors a light ceiling and a dark floor, and lamps glint in it.
#[test]
fn a_metal_in_a_room_mirrors_the_room() {
    use cadcraft_arch3d::light::{LightKind, SceneLight};
    use cadcraft_doc::arch::{ArchModel, Level, Room};
    let Some(mut off) = renderer() else { return };
    let polygon = [[-3.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-3.0, 3.0]].map(|[x, y]| Vec2::new(x, y)).to_vec();
    let model =
        ArchModel { rooms: vec![Room { id: ArchId(0), polygon, ..Default::default() }], levels: vec![Level::default()], ..Default::default() };
    let mut scene = Scene3d::build(&model);
    scene.meshes.push(block("mat", 90, [-1.0, 1.0, 0.5], [1.0, 1.1, 2.0]));
    scene.materials.insert("mat".into(), metal(0.2));
    let mut lighting = under(coloured_sky(0.0));
    lighting.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 9.0 };
    let from = |z: f64| eye([0.0, -1.0, z], [0.0, 1.0, 1.2], 40.0);
    let up = Shot::of(&mut off, &scene, 1, &from(0.3), &lighting).at([0.0, 1.0, 1.2]);
    let down = Shot::of(&mut off, &scene, 1, &from(2.2), &lighting).at([0.0, 1.0, 1.2]);
    assert!(up[1] > 1.5 * down[1], "the ceiling {up:?}, the floor {down:?}");
    assert!(hue(up).1 < 2.0, "a room takes little of the sky's colour: {up:?}");
    // A lamp above the camera is mirrored between the two.
    let lamp = SceneLight { kind: LightKind::Point, position: Vec3::new(0.0, -1.0, 2.2), intensity: 200.0, color: [1.0; 3], ..Default::default() };
    scene.lights.push(lamp);
    let lit = Shot::of(&mut off, &scene, 2, &from(1.0), &lighting);
    let (glint, beside) = (lit.at([0.0, 1.0, 1.6])[1], lit.at([0.0, 1.0, 0.8])[1]);
    assert!(glint > 2.0 * beside, "the lamp {glint}, beside it {beside}");
}
