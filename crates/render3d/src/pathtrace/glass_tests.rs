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

pub(super) fn matte() -> MaterialDef {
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
    let sky = even_sky(1000.0, false);
    let Some(open) = shoot(&scene(&[]), &sky, 1, 256) else { return };
    let covered = shoot(&scene(&[1.0]), &sky, 1, 1024).unwrap();
    let share = centre(&covered)[1] / centre(&open)[1];
    // 0.8 for the view, about 0.73 for the light from the whole sky, and the pane mirrors 0.14 of the sky.
    let want = 0.8 * 0.73 + 0.14 / 0.5;
    assert!((share - want).abs() < 0.06, "{share}, not {want}");
}

/// What a pane mirrors is not left to chance: before a dark room it is even after sixteen samples, and as bright as
/// its two faces make it.
#[test]
fn what_a_pane_mirrors_has_no_grain() {
    let mut s = scene(&[1.0]);
    s.materials.insert("mat".into(), MaterialDef { base_color: [0.0, 0.0, 0.0, 1.0], ..matte() });
    // Black paint still shines a little: the light under the pane is that much.
    let Some(shot) = shoot(&s, &even_sky(1000.0, true), 2, 16) else { return };
    let near = |i: u32| (SIZE / 2 - 8..SIZE / 2 + 8).contains(&i);
    let seen: Vec<f64> = (0..SIZE * SIZE).filter(|i| near(i % SIZE) && near(i / SIZE)).map(|i| f64::from(shot.light[i as usize][1])).collect();
    let mean = seen.iter().sum::<f64>() / seen.len() as f64;
    let spread = (seen.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / seen.len() as f64).sqrt() / mean;
    assert!(mean > 135.0 && mean < 185.0, "{mean} nits of 1000");
    assert!(spread < 0.2, "the pixels differ by {:.0} %", spread * 100.0);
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

/// A sky of one `radiance` above the horizon, black below it, and no sun.
pub(super) fn even_sky(radiance: f32, visible: bool) -> Lighting {
    let mut env = crate::environment::Environment { visible, ..crate::environment::Environment::uniform([radiance; 3], 32, 16) };
    env.rgb.iter_mut().skip(32 * 8).for_each(|p| *p = [0.0; 3]);
    env.key = env.compute_key();
    Lighting { sun: None, environment: Some(std::sync::Arc::new(env)), ..Lighting::default() }
}

/// The finished image and the exposure it was made with.
fn finished(s: &Scene3d, camera: &Camera, lighting: &Lighting, opts: &PathOptions) -> Option<(Vec<u8>, PathStats)> {
    finished_on(&shared_compute()?, s, camera, lighting, opts)
}

fn finished_on(gpu: &ComputeGpu, s: &Scene3d, camera: &Camera, lighting: &Lighting, opts: &PathOptions) -> Option<(Vec<u8>, PathStats)> {
    let mut t = PathTracer::new(gpu, s, camera, lighting, false, (SIZE, SIZE), opts, None).unwrap();
    loop {
        match t.step(gpu) {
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
    // Near the middle, where the mirrored ray comes down on the floor.
    let x = (glazed + SIZE / 2) / 2 + SIZE / 8 * u32::from(glazed < open) - SIZE / 8 * u32::from(glazed > open);
    let mean = |rgba: &[u8]| (SIZE / 2 - 4..SIZE / 2 + 4).map(|y| lin(rgba[((y * SIZE + x) * 4) as usize])).sum::<f32>() / 8.0;
    assert!(mean(&lit) > mean(&rgba) + 0.05, "{} beside {}", mean(&lit), mean(&rgba));
}

/// Two rooms with a window between them at x = 5 round y = 4, one from the first into the open at x = -0.1 round
/// y = `out`, a bright board in front of that and `even_sky` over it.
fn two_rooms(out: f64) -> Scene3d {
    use cadcraft_doc::arch::{ArchModel, Level, Opening, OpeningKind, Room, Wall};
    use cadcraft_geom::Vec2;
    let ring = |a: f64, b: f64| [(a, 0.0), (b, 0.0), (b, 8.0), (a, 8.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
    for (id, a, b) in [(1, 0.0, 4.9), (2, 5.1, 10.0)] {
        m.rooms.push(Room { id: ArchId(id), polygon: ring(a, b), ..Default::default() });
    }
    let walls = [[5.0, 0.0, 5.0, 8.0], [-0.1, 0.0, -0.1, 8.0], [10.1, 0.0, 10.1, 8.0], [-0.2, -0.1, 10.2, -0.1], [-0.2, 8.1, 10.2, 8.1]];
    for (id, [ax, ay, bx, by]) in (1..).zip(walls) {
        let (start, end) = (Vec2::new(ax, ay), Vec2::new(bx, by));
        m.walls.push(Wall { id: ArchId(id), start, end, thickness: 0.2, height: 2.4, exterior: id != 1, ..Default::default() });
    }
    for (id, offset) in [(1, 4.0), (2, out)] {
        let kind = OpeningKind::Window;
        m.openings.push(Opening { id: ArchId(id), host: ArchId(id), offset, width: 2.0, height: 1.2, sill: 0.8, kind, ..Default::default() });
    }
    let mut s = Scene3d::build(&m);
    let mut board = Mesh::new("mat", ArchId(77));
    board.push_prism(&[[-6.0, 0.0], [-5.8, 0.0], [-5.8, 8.0], [-6.0, 8.0]].map(|[x, y]| Vec2::new(x, y)), 0.0, 1.5);
    s.meshes.push(board);
    s.materials.insert("mat".into(), matte());
    s
}

/// `windowStops` darkens the sky and the garden behind a window for a camera in the room by as many stops, and
/// nothing else: not the room, its light or its exposure, not the next room behind glass, and not the
/// room as it is seen from outside.
#[test]
fn window_stops_darken_the_open_air_alone() {
    let Some(gpu) = shared_compute() else { return };
    let s = two_rooms(4.0);
    // A sample a pass: how many a busy card puts in one does not show in the last bits of the sums.
    let opts = PathOptions { spp: 32, spp_per_step: 1, bounces: 2, denoise: false, rt: false, ..PathOptions::default() };
    let sky = Lighting { sun: Some(crate::Light { dir: [-0.6, 0.0, 0.8], ..crate::Light::DEFAULT }), ..even_sky(3000.0, true) };
    let mut dark = sky.clone();
    dark.look.window_stops = 3.0;
    let from = |x: f64, to: f64| {
        Camera::Full(crate::camera::FullCamera::new(cadcraft_geom::Vec3::new(x, 4.0, 1.4), cadcraft_geom::Vec3::new(to, 4.0, 1.4), 80.0))
    };
    let pair = |s: &Scene3d, c: &Camera| [&sky, &dark].map(|l| super::maps_tests::shoot_with(&gpu, s, c.clone(), l, &opts).light);

    let [a, b] = pair(&s, &from(3.0, 0.0));
    let part = |x: u32, y: u32| {
        let i = (y * SIZE + x) as usize;
        (super::luminance(b[i]) / super::luminance(a[i]), super::luminance(a[i]))
    };
    let (sky_part, board_part) = (part(SIZE / 2 + 3, SIZE / 2 - 3), part(SIZE / 2 + 3, SIZE / 2 + 1));
    assert!(sky_part.1 > 2000.0 && board_part.1 > 100.0 && board_part.1 < 0.9 * sky_part.1, "{sky_part:?} {board_part:?}");
    for (share, light) in [sky_part, board_part] {
        assert!((share - 0.125).abs() < 0.03, "{share} of {light}");
    }
    let rows = |y: std::ops::Range<u32>| (y.start * SIZE) as usize..(y.end * SIZE) as usize;
    assert!(a[rows(0..8)] == b[rows(0..8)] && a[rows(SIZE - 8..SIZE)] == b[rows(SIZE - 8..SIZE)], "the room");
    assert!(a[rows(SIZE - 8..SIZE)].iter().any(|p| p[1] > 1.0), "which has some light");

    // The window out stands where the pane between the rooms does not mirror it.
    let aside = two_rooms(7.0);
    let at = |x: f64| cadcraft_geom::Vec3::new(x, 5.0, 1.4);
    let next = Camera::Full(crate::camera::FullCamera::new(at(2.0), at(9.0), 80.0));
    for (s, view, what) in [(&aside, next, "the next room"), (&s, from(-3.0, 3.0), "the room from outside")] {
        let [a, b] = pair(s, &view);
        assert!(a == b && a.iter().any(|p| p[1] > 1.0), "{what}");
    }
    // Where the pane does mirror it, the image of the window is as dark as the window.
    let [a, b] = pair(&s, &from(2.0, 9.0));
    let taken: Vec<_> = a.iter().zip(&b).map(|(a, b)| super::luminance(*a) - super::luminance(*b)).collect();
    let mirrored = taken.iter().filter(|t| **t > 100.0).count();
    assert!(mirrored > 20 && taken.iter().all(|t| *t > -0.01), "{mirrored} pixels show the window in the pane");
    let auto = PathOptions { exposure: Exposure::Auto, ..opts };
    let [plain, darkened, outside] =
        [(&sky, 3.0, 0.0), (&dark, 3.0, 0.0), (&dark, -3.0, 3.0)].map(|(l, x, to)| finished(&s, &from(x, to), l, &auto).unwrap().1);
    assert!((plain.exposure / darkened.exposure - 1.0).abs() < 0.01, "{} and {}", plain.exposure, darkened.exposure);
    assert_eq!((plain.texture_note, darkened.texture_note), (None, None));
    assert!(outside.texture_note.is_some_and(|n| n.contains("windowStops")), "it says that it changed nothing");
}

/// A picture behind the scene is in display colours: the garden before it gets darker, the picture does not, and
/// the two parts of the accumulator do not mix.
#[test]
fn window_stops_leave_a_picture_alone() {
    let mut s = two_rooms(4.0);
    s.backdrop = Some(cadcraft_doc::arch::Backdrop::Colour { colour: [48, 96, 192] });
    let plain = even_sky(3000.0, false);
    let mut dark = plain.clone();
    dark.look.window_stops = 3.0;
    let opts = PathOptions { spp: 32, bounces: 2, denoise: false, exposure: Exposure::Fixed(1.0 / 3000.0), rt: false, ..PathOptions::default() };
    let view = Camera::Full(crate::camera::FullCamera::new(cadcraft_geom::Vec3::new(3.0, 4.0, 1.4), cadcraft_geom::Vec3::new(0.0, 4.0, 1.4), 80.0));
    let Some((a, _)) = finished(&s, &view, &plain, &opts) else { return };
    let (b, _) = finished(&s, &view, &dark, &opts).unwrap();
    let blue = |rgba: &[u8], y: u32| rgba[((y * SIZE + SIZE / 2 + 3) * 4 + 2) as usize];
    let (sky, board) = (SIZE / 2 - 3, SIZE / 2 + 1);
    assert!(
        (165..=185).contains(&blue(&a, sky)) && blue(&a, sky).abs_diff(blue(&b, sky)) <= 2,
        "the picture: {} and {}",
        blue(&a, sky),
        blue(&b, sky)
    );
    assert!(f32::from(blue(&b, board)) < 0.5 * f32::from(blue(&a, board)), "the board: {} and {}", blue(&a, board), blue(&b, board));
    // The ray-query kernel, where the adapter has it, does the same.
    let Some(gpu) = crate::gputest::shared_compute_rq().filter(|g| g.ray_query) else { return };
    let (c, stats) = finished_on(&gpu, &s, &view, &dark, &PathOptions { rt: true, ..opts }).unwrap();
    assert!(stats.rt, "{:?}", stats.rt_error);
    let near = |y: u32| (i32::from(blue(&b, y)) - i32::from(blue(&c, y))).abs() < 20;
    assert!(near(sky) && near(board), "{} {} and {} {}", blue(&b, sky), blue(&b, board), blue(&c, sky), blue(&c, board));
}

/// Where glass, or anything else, ends in front of a picture, the pixels along its edge show the two sides of
/// it and nothing brighter: the sky that lights the scene is not in them.
#[test]
fn an_edge_against_a_picture_has_no_seam() {
    use cadcraft_doc::arch::Backdrop;
    let (mut s, up) = under_a_pane([0.0, 0.0, 0.0, 1.0]);
    s.backdrop = Some(Backdrop::Colour { colour: [48, 96, 192] });
    // The edge of the glass in the middle of a column of pixels.
    s.meshes.last_mut().unwrap().positions.iter_mut().for_each(|p| p[0] += 0.02);
    // A black shelf over a part of the view, half of it in front of the glass.
    let mut shelf = Mesh::new("mat", ArchId(8));
    let corners = [[-9.0, 0.37], [9.0, 0.37], [9.0, 1.0], [-9.0, 1.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y));
    shelf.push_prism(&corners, 2.8, 2.9);
    s.meshes.push(shelf);
    let sky = even_sky(1000.0, false);
    let mut dark = sky.clone();
    dark.look.window_stops = 5.0;
    let opts = PathOptions { spp: 64, bounces: 1, denoise: false, exposure: Exposure::Fixed(1.0 / 1000.0), rt: false, ..PathOptions::default() };
    for lighting in [&sky, &dark] {
        let Some((rgba, _)) = finished(&s, &up, lighting, &opts) else { return };
        let most = [0, 1, 2].map(|c| rgba.iter().skip(c).step_by(4).copied().max().unwrap());
        assert!((0..3).all(|c| most[c] <= [56, 96, 192][c] + 1), "no pixel is brighter than the picture: {most:?}");
        // The shelf is over one end of each column.
        let least = (0..SIZE).map(|x| rgba[(x * 4 + 2) as usize].max(rgba[((SIZE * (SIZE - 1) + x) * 4 + 2) as usize])).min().unwrap();
        assert!(least > 160, "nor is it dark along the edge of the glass: {least}");
    }
}

/// The picture while a still refines is the one it ends with, but for the denoiser: over the backdrop, through the
/// glass and along the edges.
#[test]
fn the_preview_shows_the_backdrop_as_the_finished_still_does() {
    use cadcraft_doc::arch::Backdrop;
    if shared_compute().is_none() {
        return;
    }
    let (mut s, up) = under_a_pane([0.3, 0.3, 0.3, 1.0]);
    s.meshes.last_mut().unwrap().positions.iter_mut().for_each(|p| p[0] += 0.02);
    let mut shelf = Mesh::new("mat", ArchId(8));
    shelf.push_prism(&[[-9.0, 0.37], [9.0, 0.37], [9.0, 1.0], [-9.0, 1.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y)), 2.8, 2.9);
    s.meshes.push(shelf);
    let opts = PathOptions {
        spp: 32,
        snapshots: vec![32],
        bounces: 1,
        denoise: false,
        exposure: Exposure::Fixed(1.0 / 1000.0),
        rt: false,
        ..PathOptions::default()
    };
    let open = Scene3d { meshes: vec![s.meshes[0].clone(), s.meshes[2].clone()], ..s.clone() };
    for (s, backdrop) in [
        (&s, Backdrop::Gradient { top: [48, 96, 192], bottom: [220, 210, 200] }),
        (&open, Backdrop::Colour { colour: [48, 96, 192] }),
        (&s, Backdrop::Sky),
    ] {
        let s = Scene3d { backdrop: Some(backdrop), ..s.clone() };
        let (done, stats) = finished(&s, &up, &even_sky(1000.0, false), &opts).unwrap();
        let shown = &stats.snapshots[0].1;
        let most = done.iter().zip(shown).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 1, "{most} levels apart over {:?}", s.backdrop);
    }
}
