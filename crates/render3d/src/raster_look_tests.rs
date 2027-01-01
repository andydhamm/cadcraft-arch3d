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
    m.indices = vec![0, 1, 2, 0, 2, 3].into();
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
    // These tests pin `sun_share` and `room_light` alone: the probe grids are off.
    let mut look = cadcraft_doc::arch::Look::default();
    look.bounce_light = false;
    Lighting { sun: Some(Light { dir, ..Light::DEFAULT }), sun_shadow: true, look, ..Default::default() }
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

/// The direction to a sun at an azimuth from north and an elevation, in degrees.
fn sun_at(azimuth: f32, elevation: f32) -> [f32; 3] {
    let (a, e) = (azimuth.to_radians(), elevation.to_radians());
    [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()]
}

/// Walls end at the ceiling or stand higher, and nothing lies on it: the strip of wall over the ceiling is
/// in the sun and in one plane with the wall of the room, which stays dark up to the ceiling.
#[test]
fn a_wall_that_goes_on_above_the_ceiling_is_dark_below_it() {
    let Some(mut off) = renderer() else { return };
    let ring = [[-3.0, -3.0, 3.0, -3.0], [3.0, -3.0, 3.0, 3.0], [3.0, 3.0, -3.0, 3.0], [-3.0, 3.0, -3.0, -3.0]];
    let camera = eye([0.4, 0.0, 1.6], [0.0, 3.0, 2.4], 50.0);
    for (k, top) in (0u64..).zip([2.7, 2.9]) {
        let meshes = vec![
            block("terrain", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]),
            block("wall", 2, [-3.2, 3.0, 0.0], [3.2, 3.2, top]),
            block("wall", 3, [-3.2, -3.2, 0.0], [3.2, -3.0, top]),
            block("wall", 4, [-3.2, -3.0, 0.0], [-3.0, 3.0, top]),
            block("wall", 5, [3.0, -3.0, 0.0], [3.2, 3.0, top]),
            sheet("ceiling", 6, [[-3.0, -3.0, 2.7], [3.0, -3.0, 2.7], [3.0, 3.0, 2.7], [-3.0, 3.0, 2.7]]),
            block("wall", 7, [-3.0, -3.0, 0.0], [3.0, 3.0, 0.01]),
        ];
        let room = cadcraft_arch3d::spaces::Space { room: ArchId(6), edges: ring.to_vec(), ceiling: [0.0, 0.0, 2.75], ..Default::default() };
        let scene = Scene3d { meshes, bounds: wide(), spaces: vec![room], ..Default::default() };
        for (azimuth, elevation) in [(190.0, 45.0), (200.0, 60.0), (215.0, 25.0), (220.0, 45.0), (240.0, 55.0)] {
            let shot = Shot::of(&mut off, &scene, k, &camera, &sunny(sun_at(azimuth, elevation)));
            let calm = shot.at([0.0, 3.0, 2.0])[1];
            for x in (0..240).map(|k| -1.2 + 0.01 * k as f32) {
                for z in [2.6, 2.66, 2.68, 2.69] {
                    let here = shot.at([x, 3.0, z])[1];
                    assert!(here < 1.05 * calm, "wall to {top}, sun {azimuth} {elevation}: light at {x}, {z}: {here}, the wall has {calm}");
                }
            }
            // The room is closed: from a corner of it no pixel is in the sun, not on the line of the ceiling either.
            let shot = Shot::of(&mut off, &scene, k, &eye([-2.6, -2.6, 1.9], [1.2, 0.0, 1.5], 75.0), &sunny(sun_at(azimuth, elevation)));
            let bright: Vec<_> = (0..SIZE.0 * SIZE.1).map(|i| (i % SIZE.0, i / SIZE.0)).filter(|(x, y)| shot.pixel(*x, *y)[1] > 1.5 * calm).collect();
            // In the corner of the room the top of a wall may show in one.
            // Two pixels at most, where the blocks of two walls no higher than the ceiling meet.
            assert!(bright.len() <= 2, "wall to {top}, sun {azimuth} {elevation}: pixels in the sun {bright:?}");
            // From above, the ceiling is a deck in the sun where the walls do not shade it.
            let above = Shot::of(&mut off, &scene, k, &eye([0.0, -1.0, 9.0], [0.0, 0.0, 2.7], 40.0), &sunny(sun_at(azimuth, elevation)));
            let level = above.at([0.0, 0.0, 2.7])[1];
            for (x, y) in (0..900).map(|i| (-1.5 + 0.1 * (i % 30) as f32, -1.5 + 0.1 * (i / 30) as f32)) {
                let here = above.at([x, y, 2.7])[1];
                assert!((here - level).abs() < 0.02 * level && level > calm, "sun {azimuth} {elevation}: {here} at {x}, {y}, not {level}");
            }
        }
    }
}

/// A wall stands higher than the ceiling and nothing lies on it: seen from above, the strip over the ceiling is
/// outdoors down to its foot, in the sun and in the light of the sky.
#[test]
fn a_wall_above_a_ceiling_is_light_down_to_the_ceiling() {
    let Some(mut off) = renderer() else { return };
    let ring = [[-3.0, -3.0, 3.0, -3.0], [3.0, -3.0, 3.0, 3.0], [3.0, 3.0, -3.0, 3.0], [-3.0, 3.0, -3.0, -3.0]];
    let meshes = vec![
        block("terrain", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]),
        block("wall", 2, [-3.2, 3.0, 0.0], [3.2, 3.2, 3.0]),
        block("wall", 3, [-3.2, -3.2, 0.0], [3.2, -3.0, 3.0]),
        block("wall", 4, [-3.2, -3.0, 0.0], [-3.0, 3.0, 3.0]),
        block("wall", 5, [3.0, -3.0, 0.0], [3.2, 3.0, 3.0]),
        sheet("ceiling", 6, [[-3.0, -3.0, 2.7], [3.0, -3.0, 2.7], [3.0, 3.0, 2.7], [-3.0, 3.0, 2.7]]),
    ];
    let room = cadcraft_arch3d::spaces::Space { room: ArchId(6), edges: ring.to_vec(), ceiling: [0.0, 0.0, 2.75], ..Default::default() };
    let scene = Scene3d { meshes, bounds: wide(), spaces: vec![room], ..Default::default() };
    let mut e = Environment { width: 32, height: 16, rgb: vec![[2000.0; 3]; 512], intensity: 1.0, ..Default::default() };
    e.key = e.compute_key();
    let sky = under(Arc::new(e));
    // Near by, from so far away that a pixel is as high as the reach of the room above its ceiling, and at so flat
    // an angle that the wall shows a pixel deep through the edge of the ceiling.
    for (from, fov) in [
        ([0.4, 0.8, 4.4], 30.0),
        ([1.0, -8.0, 9.0], 15.0),
        ([1.0, -20.0, 20.0], 12.0),
        ([1.0, -9.0, 4.4], 14.0),
        ([-9.0, -14.0, 5.0], 12.0),
        ([-11.0, -13.0, 4.2], 60.0),
    ] {
        let camera = eye(from, [0.0, 3.0, 2.8], fov);
        for (name, lighting) in [("sun", sunny(sun_at(190.0, 45.0))), ("low sun", sunny(sun_at(215.0, 25.0))), ("sky", sky.clone())] {
            let shot = Shot::of(&mut off, &scene, 1, &camera, &lighting);
            let up = shot.at([0.0, 3.0, 2.92])[1];
            let deck = shot.at([0.0, 2.8, 2.7])[1];
            for x in (0..120).map(|k| -0.4 + k as f32 * if fov > 50.0 { 0.023 } else { 0.0066 }) {
                let (a, b) = (shot.place([x, 3.0, 2.92]), shot.place([x, 2.8, 2.7]));
                for t in (0..60).map(|t| t as f32 / 59.0) {
                    let here = shot.pixel((a[0] + (b[0] - a[0]) * t) as u32, (a[1] + (b[1] - a[1]) * t) as u32)[1];
                    assert!(
                        here > 0.93 * up.min(deck),
                        "{name} from {from:?}: {here} at {x}, {t} of the way down, {up} up the wall, {deck} beside it"
                    );
                }
            }
        }
    }
}

/// A slab lies on the ground beside a house and runs on for a long way: its shadow goes with it all along.
#[test]
fn a_thick_path_has_its_shadow_all_along() {
    let Some(mut off) = renderer() else { return };
    let meshes = vec![
        block("terrain", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]),
        block("wall", 2, [-3.0, 0.0, 0.0], [3.0, 5.0, 2.7]),
        block("path-driveway-concrete", 3, [-1.0, -20.0, 0.0], [1.0, -0.5, 0.25]),
    ];
    let scene = Scene3d { meshes, bounds: wide(), ..Default::default() };
    // The shadow falls to the west of it, 43 cm wide.
    let lighting = sunny(sun_at(90.0, 30.0));
    for y in [-3.0, -6.0, -9.0, -12.0, -15.0, -18.0] {
        let shot = Shot::of(&mut off, &scene, 1, &eye([-2.6, y, 1.8], [-1.0, y, 0.0], 50.0), &lighting);
        let ground = shot.at([-1.8, y as f32, 0.0])[1];
        for k in 0..20 {
            let here = shot.at([-1.2, y as f32 - 0.5 + 0.05 * k as f32, 0.0])[1];
            assert!(here < 0.7 * ground, "the shadow at {y}, {k}: {here}, the ground {ground}");
        }
    }
}

/// A thin path that runs on past the map of the sun has no shadow there; where it goes there is no end to be seen.
#[test]
fn a_shadow_fades_where_the_map_ends() {
    let Some(mut off) = renderer() else { return };
    let ends = Bounds3::new([-300.0, -300.0, -0.1], [300.0, 300.0, 3.0]);
    let meshes = vec![
        block("terrain", 1, [-300.0, -300.0, -0.1], [300.0, 300.0, 0.0]),
        block("wall", 2, [-9.0, -3.0, 0.0], [-3.0, 3.0, 2.7]),
        block("path-road-asphalt", 3, [5.0, -300.0, 0.0], [9.0, 300.0, 0.1]),
        block("wall", 4, [20.0, -3.0, 0.0], [20.2, 3.0, 2.0]),
    ];
    let scene = Scene3d { meshes, bounds: ends, ..Default::default() };
    // The road's shadow is 57 cm wide, to the west of it.
    let lighting = sunny(sun_at(90.0, 10.0));
    let mut before: Option<f32> = None;
    let (mut darkest, mut lightest) = (f32::MAX, 0.0f32);
    for step in 0..60 {
        let y = -1.0 - 0.1 * f64::from(step);
        let shot = Shot::of(&mut off, &scene, 1, &eye([2.8, y, 2.2], [4.75, y, 0.0], 40.0), &lighting);
        // The share of the light that is left in it.
        let share = shot.at([4.75, y as f32, 0.0])[1] / shot.at([4.0, y as f32, 0.0])[1];
        if let Some(b) = before {
            assert!((share - b).abs() < 0.35, "the shadow ends at {y}: {b}, then {share}");
        }
        before = Some(share);
        (darkest, lightest) = (darkest.min(share), lightest.max(share));
    }
    assert!(lightest > 0.95 && darkest < 0.8, "the road leaves the map in these pictures: {darkest} to {lightest}");
}

/// What a slim post does on a wide lot: its shadow is a line from its foot on, and its own side in the sun is
/// lit.
#[test]
fn a_slim_post_has_its_shadow_and_its_light() {
    let Some(mut off) = renderer() else { return };
    let mut meshes = vec![block("terrain", 1, [-40.0, -40.0, -0.1], [40.0, 40.0, 0.0])];
    let widths = [0.03, 0.05, 0.09];
    meshes.extend((2u32..).zip(widths).map(|(id, w)| {
        let x = (f64::from(id) - 3.0) * 0.5;
        block("wall", id, [x - w / 2.0, -w / 2.0, 0.0], [x + w / 2.0, w / 2.0, 1.0])
    }));
    let scene = Scene3d { meshes, bounds: Bounds3::new([-40.0, -40.0, -0.1], [40.0, 40.0, 1.0]), ..Default::default() };
    for (azimuth, elevation) in [(215.0, 30.0), (160.0, 40.0)] {
        let dir = sun_at(azimuth, elevation);
        // From the north, where the posts hide nothing of their shadows, and from the south.
        let shot = Shot::of(&mut off, &scene, 1, &eye([0.1, 1.9, 2.4], [0.1, 0.4, 0.0], 60.0), &sunny(dir));
        let sides = Shot::of(&mut off, &scene, 1, &eye([0.0, -1.6, 0.8], [0.0, 0.0, 0.5], 45.0), &sunny(dir));
        let ground = shot.at([0.25, -0.2, 0.0])[1];
        let front = sides.at([0.5, -0.045, 0.6])[1];
        for (i, w) in widths.iter().enumerate() {
            let x = (i as f32 - 1.0) * 0.5;
            for k in 0..40 {
                // Down the middle of the shadow, from near the foot to where the post is 60 cm high.
                let far = 0.1 + 0.02 * k as f32;
                let to = [x - dir[0] / dir[2] * far * 0.6, -dir[1] / dir[2] * far * 0.6, 0.0];
                let here = shot.at(to)[1];
                assert!(here < 0.7 * ground, "sun {azimuth} {elevation}: the shadow of {w} at {far}: {here}, the ground {ground}");
            }
            for z in [0.3, 0.5, 0.7] {
                let here = sides.at([x, -*w as f32 / 2.0, z])[1];
                assert!(here > 0.9 * front, "sun {azimuth} {elevation}: the side of {w} at {z}: {here}, not {front}");
            }
        }
    }
}

/// The sun through a window with bars: the bars' shadows cross the floor, the panes between them are light,
/// and a slim leg standing there is lit as the wall beside it is.
#[test]
fn the_bars_of_a_window_draw_their_shadows_in_a_room() {
    let Some(mut off) = renderer() else { return };
    let ring = [[-3.0, 0.0, 3.0, 0.0], [3.0, 0.0, 3.0, 4.0], [3.0, 4.0, -3.0, 4.0], [-3.0, 4.0, -3.0, 0.0]];
    let mut meshes = vec![
        block("terrain", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]),
        block("wall", 2, [-3.2, -0.2, 0.0], [-1.0, 0.0, 2.7]),
        block("wall", 3, [1.0, -0.2, 0.0], [3.2, 0.0, 2.7]),
        block("wall", 4, [-1.0, -0.2, 2.2], [1.0, 0.0, 2.7]),
        sheet("ceiling", 5, [[-3.0, 0.0, 2.7], [3.0, 0.0, 2.7], [3.0, 4.0, 2.7], [-3.0, 4.0, 2.7]]),
        block("wall", 6, [0.05, 1.0, 0.0], [0.09, 1.04, 0.45]),
    ];
    // Bars 2.5 cm wide every quarter of a metre.
    let bars = [-0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75];
    meshes.extend((10u32..).zip(bars).map(|(id, x)| block("wall", id, [x - 0.0125, -0.1, 0.0], [x + 0.0125, -0.075, 2.2])));
    let room = cadcraft_arch3d::spaces::Space { room: ArchId(5), edges: ring.to_vec(), ceiling: [0.0, 0.0, 2.75], ..Default::default() };
    let scene = Scene3d { meshes, bounds: wide(), spaces: vec![room], ..Default::default() };
    let dir = sun_at(190.0, 38.0);
    let shot = Shot::of(&mut off, &scene, 1, &eye([0.0, 0.3, 2.3], [0.0, 1.3, 0.0], 60.0), &sunny(dir));
    let shade = shot.at([-1.3, 1.0, 0.0])[1];
    let mut light = Vec::new();
    let mut dark = Vec::new();
    for y in (0..30).map(|k| 0.6 + 0.04 * k as f32) {
        let shift = -dir[0] / -dir[1] * (y + 0.0875);
        for x in [-0.75f32, -0.5, -0.25, 0.5, 0.75] {
            dark.push((x, y, shot.at([x + shift, y, 0.0])[1]));
        }
        for x in [-0.62f32, -0.37, 0.37, 0.62] {
            light.push((x, y, shot.at([x + shift, y, 0.0])[1]));
        }
    }
    let sunlit = light.iter().map(|v| v.2).fold(0.0, f32::max);
    assert!(sunlit > 1.5 * shade, "the sun comes in: {sunlit}, {shade}");
    let half = (sunlit + shade) / 2.0;
    for (x, y, v) in light {
        assert!(v > 0.9 * sunlit, "between the bars at {x}, {y}: {v}, not {sunlit}");
    }
    for (x, y, v) in dark {
        assert!(v < half, "the shadow of the bar at {x}, {y}: {v}, the sun gives {sunlit}, the shade {shade}");
    }
    // The leg's side to the window.
    let near = Shot::of(&mut off, &scene, 1, &eye([0.07, 0.2, 0.5], [0.07, 1.0, 0.25], 30.0), &sunny(dir));
    let leg: Vec<f32> = [0.05, 0.15, 0.25, 0.35, 0.42].map(|z| near.at([0.07, 1.0, z])[1]).to_vec();
    let most = leg.iter().fold(0.0f32, |a, b| a.max(*b));
    assert!(leg.iter().all(|v| *v > 0.9 * most) && most > 1.5 * shade, "the leg {leg:?}");
}

/// The sun grazes a wall and a post that stand on sunny ground: they are lit down to their foot.
#[test]
fn a_grazing_sun_lights_a_wall_down_to_its_foot() {
    let Some(mut off) = renderer() else { return };
    let meshes = vec![
        block("wall", 1, [-24.0, -24.0, -0.1], [24.0, 24.0, 0.0]),
        block("wall", 2, [-6.0, 0.0, 0.0], [6.0, 0.2, 1.0]),
        block("wall", 3, [-0.15, -1.3, 0.0], [0.15, -1.0, 2.0]),
    ];
    let scene = Scene3d { meshes, bounds: wide(), ..Default::default() };
    let camera = eye([0.0, -2.6, 0.5], [0.0, -1.0, 0.3], 60.0);
    for (azimuth, elevation) in [(100.0, 55.0), (105.0, 60.0), (120.0, 68.0), (110.0, 30.0)] {
        let shot = Shot::of(&mut off, &scene, 1, &camera, &sunny(sun_at(azimuth, elevation)));
        for (x, y) in [(-0.1, -1.3), (0.0, -1.3), (0.1, -1.3), (1.2, 0.0), (1.5, 0.0), (1.7, 0.0)] {
            let up = shot.at([x, y, 0.8])[1];
            for z in [0.02, 0.05, 0.1, 0.2, 0.4] {
                let here = shot.at([x, y, z])[1];
                assert!(here > 0.93 * up, "sun {azimuth} {elevation}: {here} at {x}, {y}, {z}, higher up {up}");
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

/// Lit by `sky` alone, exposed so that 4915 nits are white. The probe grids are off: these
/// tests pin `room_light` mirroring, not the grids.
fn under(sky: Arc<Environment>) -> Lighting {
    let mut l = Lighting { sun: None, environment: Some(sky), ..Default::default() };
    l.look.bounce_light = false;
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

/// A ceiling of two slopes is one room: a metal panel under the ridge mirrors it without a seam there.
#[test]
fn a_metal_under_a_ridge_mirrors_one_room() {
    let Some(mut off) = renderer() else { return };
    let half = |x0: f64, x1: f64, rise: f64| {
        let edges = vec![[x0, -3.0, x1, -3.0], [x1, -3.0, x1, 3.0], [x1, 3.0, x0, 3.0], [x0, 3.0, x0, -3.0]];
        cadcraft_arch3d::spaces::Space { room: ArchId(5), edges, ceiling: [rise, 0.0, 4.0], ..Default::default() }
    };
    let mut scene = Scene3d {
        meshes: vec![
            block("mat", 1, [-2.0, 1.0, 0.0], [2.0, 1.1, 2.0]),
            sheet("ceiling", 5, [[-3.0, -3.0, 2.45], [0.0, -3.0, 3.95], [0.0, 3.0, 3.95], [-3.0, 3.0, 2.45]]),
        ],
        bounds: Bounds3::new([-3.0, -3.0, 0.0], [3.0, 3.0, 4.0]),
        spaces: vec![half(-3.0, 0.0, 0.5), half(0.0, 3.0, -0.5)],
        ..Default::default()
    };
    scene.materials.insert("mat".into(), metal(0.2));
    let mut lighting = under(coloured_sky(0.0));
    lighting.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 9.0 };
    let shot = Shot::of(&mut off, &scene, 1, &eye([1.0, -1.5, 1.4], [0.0, 1.0, 1.0], 50.0), &lighting);
    for z in [0.4, 0.8, 1.2, 1.6] {
        let row: Vec<f32> = (0..20).map(|k| shot.at([-0.2 + 0.02 * k as f32, 1.0, z])[1]).collect();
        for pair in row.windows(2) {
            assert!((pair[0] - pair[1]).abs() < 0.04 * pair[0].max(pair[1]), "a seam at height {z}: {row:?}");
        }
    }
}

/// A lamp without a shadow map may stand behind a wall: it does not glint.
#[test]
fn a_lamp_without_a_shadow_does_not_glint() {
    use cadcraft_arch3d::light::{LightKind, SceneLight};
    let Some(mut off) = renderer() else { return };
    let mut scene = Scene3d {
        meshes: vec![block("mat", 90, [-1.0, 1.0, 0.0], [1.0, 1.1, 2.0]), block("wall", 91, [-3.0, -1.6, 0.0], [3.0, -1.5, 3.0])],
        bounds: Bounds3::new([-3.0; 3], [3.0; 3]),
        ..Default::default()
    };
    scene.materials.insert("mat".into(), metal(0.2));
    scene.lights.push(SceneLight {
        kind: LightKind::Point,
        position: Vec3::new(0.0, -2.0, 1.9),
        intensity: 200.0,
        color: [1.0; 3],
        ..Default::default()
    });
    let mut lighting = under(coloured_sky(0.0));
    lighting.look.exposure = cadcraft_doc::arch::ExposureSetting::Manual { ev100: 9.0 };
    let camera = eye([0.0, -1.0, 1.0], [0.0, 1.0, 1.2], 40.0);
    for budget in [0, 8] {
        let lit = Shot::of(&mut off, &scene, 1, &camera, &Lighting { budget, ..lighting.clone() });
        scene.lights[0].intensity = 0.0;
        let without = Shot::of(&mut off, &scene, 1, &camera, &Lighting { budget, ..lighting.clone() });
        scene.lights[0].intensity = 200.0;
        for z in [0.9, 1.1, 1.2, 1.3, 1.35, 1.4, 1.5] {
            let (a, b) = (lit.at([0.0, 1.0, z])[1], without.at([0.0, 1.0, z])[1]);
            assert!(a < b + 0.05, "{budget} lamps with shadows: {a} at {z}, {b} without the lamp");
        }
    }
}
