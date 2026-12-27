//! What a camera in a room sees of the open air, with `windowStops`: everything out there is darkened alike,
//! through whatever hole or glass it is seen, and nothing in the building is.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::glass_tests::{even_sky, matte};
use super::maps_tests::{SIZE, shoot_with};
use super::*;
use crate::camera::{Camera, FullCamera};
use crate::gputest::shared_compute;
use crate::lit_frame::Lighting;
use crate::types::{ArchId, MaterialDef, Mesh, Scene3d};
use cadcraft_doc::arch::{ArchModel, Level, Opening, OpeningKind, Room, Wall};
use cadcraft_geom::{Vec2, Vec3};

fn ring(x: [f64; 2], y: [f64; 2]) -> Vec<Vec2> {
    [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| Vec2::new(x[i], y[j])).to_vec()
}

fn wall(id: u32, [ax, ay, bx, by]: [f64; 4]) -> Wall {
    let (start, end) = (Vec2::new(ax, ay), Vec2::new(bx, by));
    Wall { id: ArchId(id), start, end, thickness: 0.2, height: 2.4, exterior: true, ..Default::default() }
}

/// A room of 6 x 5 m. Wall 1 is the south one, at y = -0.1, and is left out of the model for the test to add.
fn room() -> ArchModel {
    let mut m = ArchModel { levels: vec![Level::default()], ..Default::default() };
    m.rooms.push(Room { id: ArchId(1), polygon: ring([0.0, 6.0], [0.0, 5.0]), ..Default::default() });
    m.walls = vec![wall(2, [6.1, -0.1, 6.1, 5.1]), wall(3, [6.1, 5.1, -0.1, 5.1]), wall(4, [-0.1, 5.1, -0.1, -0.1])];
    m
}

const SOUTH: [f64; 4] = [-0.1, -0.1, 6.1, -0.1];

fn opening(kind: OpeningKind, style: &str, offset: f64, width: f64, [sill, height]: [f64; 2]) -> Opening {
    Opening { id: ArchId(1), host: ArchId(1), offset, width, height, sill, kind, style: style.into(), ..Default::default() }
}

/// `m`, black but for its glass, on wide white ground.
fn on_ground(m: &ArchModel) -> Scene3d {
    let mut s = Scene3d::build(m);
    let black = MaterialDef { base_color: [0.0, 0.0, 0.0, 1.0], ..matte() };
    s.materials.extend(s.meshes.iter().filter(|m| !m.material.contains("glass")).map(|m| (m.material.clone(), black.clone())));
    let mut ground = Mesh::new("mat", ArchId(77));
    ground.push_prism(&ring([-40.0, 40.0], [-40.0, 40.0]), -0.6, -0.5);
    s.meshes.push(ground);
    s.materials.insert("mat".into(), matte());
    s
}

fn view(eye: [f64; 3], to: [f64; 3], fov: f64) -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(to[0], to[1], to[2]), fov))
}

/// The luminance of each pixel without the setting and with 3 stops, on a day whose sun stands behind the house as
/// one looks out of the south wall, and what the tracer had to say.
fn day(s: &Scene3d, camera: &Camera) -> Option<(Vec<[f32; 2]>, Option<String>)> {
    let gpu = shared_compute()?;
    // A sample a pass: how many a busy card puts in one does not show in the last bits of the sums.
    let opts = PathOptions { spp: 32, spp_per_step: 1, bounces: 2, denoise: false, rt: false, ..PathOptions::default() };
    let sky = Lighting { sun: Some(crate::Light { dir: [0.0, 0.6, 0.8], ..crate::Light::DEFAULT }), ..even_sky(8000.0, true) };
    let mut dark = sky.clone();
    dark.look.window_stops = 3.0;
    let [a, b] = [&sky, &dark].map(|l| shoot_with(&gpu, s, camera.clone(), l, &opts));
    let pairs = a.light.iter().zip(&b.light).map(|(a, b)| [super::luminance(*a), super::luminance(*b)]).collect();
    Some((pairs, b.stats.texture_note))
}

/// Every pixel as bright as only the open air is (4500 nits and more) is about 3 stops darker, `least` of them and
/// more from the ground and from the sky. The frame's edge may have a glint of the sun in it, which is in the room.
fn all_darkened(what: &str, s: &Scene3d, camera: &Camera, least: usize) {
    let Some((pairs, note)) = day(s, camera) else { return };
    assert_eq!(note, None, "{what}");
    let bright: Vec<_> = pairs.iter().enumerate().filter(|(_, p)| p[0] > 4500.0).collect();
    let (sky, ground) = (bright.iter().filter(|(_, p)| p[0] < 8500.0).count(), bright.iter().filter(|(_, p)| p[0] > 10_000.0).count());
    assert!(sky >= least && ground >= least, "{what}: {sky} pixels of sky, {ground} of ground");
    for (i, [a, b]) in &bright {
        let (x, y) = (*i as u32 % SIZE, *i as u32 / SIZE);
        assert!(b / a < 0.4, "{what}: {b} of {a} at ({x}, {y})");
    }
    let sum = |k: usize| bright.iter().map(|(_, p)| p[k]).sum::<f32>();
    assert!((sum(1) / sum(0) - 0.125).abs() < 0.01, "{what}: {} of all", sum(1) / sum(0));
}

/// The hole of a window is wider than its glass: what shows beside the pane is as dark as what shows through it.
#[test]
fn no_strip_beside_the_glass_stays_bright() {
    for style in ["fixed", "slider", "double-hung", "casement"] {
        let mut m = room();
        m.walls.push(wall(1, SOUTH));
        m.openings.push(opening(OpeningKind::Window, style, 3.1, 1.2, [0.7, 1.4]));
        all_darkened(style, &on_ground(&m), &view([1.9, 1.4, 1.5], [3.1, -0.1, 1.3], 55.0), 40);
    }
}

/// The garden behind a glass wall is as dark as the sky over it.
#[test]
fn a_glass_wall_darkens_the_garden_too() {
    let mut m = room();
    let glass = cadcraft_doc::arch::GLASS_WALL_TYPE.to_string();
    m.walls.push(Wall { wall_type: glass, thickness: cadcraft_doc::arch::GLASS_THICKNESS, ..wall(1, [-0.1, -0.005, 6.1, -0.005]) });
    all_darkened("a glass wall", &on_ground(&m), &view([2.0, 4.0, 1.6], [3.5, 0.0, 1.0], 70.0), 100);
}

/// So is what one sees through an opening with nothing in it.
#[test]
fn an_open_doorway_darkens_ground_and_sky_alike() {
    let mut m = room();
    m.walls.push(wall(1, SOUTH));
    m.openings.push(opening(OpeningKind::CasedOpening, "", 3.1, 1.6, [0.0, 2.1]));
    all_darkened("an open doorway", &on_ground(&m), &view([2.0, 3.0, 1.6], [3.1, 0.0, 1.2], 60.0), 60);
}

/// The raster view keeps the 128 largest rooms; the setting works in every room of a building of any size.
#[test]
fn a_small_room_of_a_large_building_counts() {
    let mut m = room();
    m.walls.push(wall(1, SOUTH));
    m.openings.push(opening(OpeningKind::Window, "fixed", 3.1, 1.6, [0.7, 1.4]));
    let far = |k: u32| (100.0 + 10.0 * f64::from(k % 12), 100.0 + 10.0 * f64::from(k / 12));
    m.rooms.extend((0..132).map(|k| {
        let (x, y) = far(k);
        Room { id: ArchId(10 + k), polygon: ring([x, x + 9.0], [y, y + 9.0]), ..Default::default() }
    }));
    all_darkened("a small room", &on_ground(&m), &view([2.4, 2.4, 1.5], [3.1, -0.1, 1.3], 50.0), 60);
}

/// A closet too shallow to be a room of its own is not the open air.
#[test]
fn a_closet_behind_a_glass_door_is_indoors() {
    let mut m = room();
    m.walls.push(wall(1, SOUTH));
    m.rooms[0].polygon =
        [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [4.0, 5.0], [4.0, 4.5], [2.0, 4.5], [2.0, 5.0], [0.0, 5.0]].map(|[x, y]| Vec2::new(x, y)).to_vec();
    for (id, line) in [(5, [4.0, 5.1, 4.0, 4.55]), (6, [4.0, 4.55, 2.0, 4.55]), (7, [2.0, 4.55, 2.0, 5.1])] {
        m.walls.push(Wall { thickness: 0.1, exterior: false, ..wall(id, line) });
    }
    // To one side, where the door's glass does not mirror it.
    m.openings.push(opening(OpeningKind::Window, "fixed", 5.2, 1.4, [0.8, 1.4]));
    m.openings.push(Opening { id: ArchId(2), host: ArchId(6), ..opening(OpeningKind::Door, "glass-panel", 1.0, 1.0, [0.0, 2.1]) });
    let Some((pairs, note)) = day(&on_ground(&m), &view([3.0, 1.0, 1.5], [3.0, 5.0, 1.2], 60.0)) else { return };
    assert_eq!(note, None);
    assert!(pairs.iter().any(|p| p[0] > 1.0) && pairs.iter().all(|[a, b]| a == b), "the closet and the room round it");
}

/// `m` with a wall of glass on `line` as its wall `id`.
fn with_glass(m: &mut ArchModel, id: u32, line: [f64; 4]) {
    let glass = cadcraft_doc::arch::GLASS_WALL_TYPE.to_string();
    m.walls.push(Wall { wall_type: glass, thickness: cadcraft_doc::arch::GLASS_THICKNESS, ..wall(id, line) });
}

/// What glass mirrors of the open air is as dark as the view beside it: else a corner of glass has a pale ghost of
/// the sky in each of its panes, brighter than what shows through them.
#[test]
fn the_sky_mirrored_in_a_corner_of_glass_is_darkened_too() {
    let mut m = room();
    m.walls.remove(0);
    with_glass(&mut m, 1, [-0.1, -0.005, 6.005, -0.005]);
    with_glass(&mut m, 2, [6.005, -0.005, 6.005, 5.1]);
    let Some((pairs, note)) = day(&on_ground(&m), &view([3.5, 2.5, 1.5], [6.0, 0.0, 1.5], 60.0)) else { return };
    assert_eq!(note, None);
    let bright: Vec<_> = pairs.iter().filter(|p| p[0] > 4500.0).collect();
    assert!(bright.len() > 1000, "{}", bright.len());
    // A pixel at the edge of the floor has some of the light on that.
    let most = bright.iter().map(|[a, b]| b / a).fold(0.0, f32::max);
    let sum = |k: usize| bright.iter().map(|p| p[k]).sum::<f32>();
    assert!(most < 0.2 && (sum(1) / sum(0) - 0.125).abs() < 0.005, "{most} at most, {} of all", sum(1) / sum(0));
}

/// A mirror shows the window as dark as it is.
#[test]
fn a_mirror_shows_the_darkened_view() {
    let mut m = room();
    m.walls.push(wall(1, SOUTH));
    m.openings.push(opening(OpeningKind::Window, "fixed", 3.1, 2.4, [0.7, 1.4]));
    let mut s = on_ground(&m);
    let mut mirror = Mesh::new("looking-glass", ArchId(78));
    mirror.push_prism(&ring([1.0, 5.0], [4.9, 4.95]), 0.3, 2.2);
    s.meshes.push(mirror);
    s.materials.insert("looking-glass".into(), MaterialDef { base_color: [0.9, 0.9, 0.9, 1.0], metallic: 1.0, roughness: 0.0, ..matte() });
    let Some((pairs, note)) = day(&s, &view([3.0, 2.0, 1.5], [3.0, 5.0, 1.4], 60.0)) else { return };
    assert_eq!(note, None);
    let bright: Vec<_> = pairs.iter().filter(|p| p[0] > 4000.0).collect();
    assert!(bright.len() > 30, "{}", bright.len());
    assert!(bright.iter().all(|[a, b]| (b / a - 0.125).abs() < 0.01), "{:?}", bright.iter().map(|[a, b]| b / a).fold(0.0, f32::max));
}

/// Who sits in the window seat of a bay is in the house.
#[test]
fn a_camera_in_a_bay_is_indoors() {
    let mut m = room();
    m.walls.push(wall(1, SOUTH));
    let bay = Opening { style: "bay".into(), ..opening(OpeningKind::Window, "", 3.1, 2.8, [0.6, 1.6]) };
    m.openings.push(bay);
    all_darkened("from the seat", &on_ground(&m), &view([3.0, -0.4, 1.4], [3.4, -3.0, 1.3], 60.0), 100);
}
