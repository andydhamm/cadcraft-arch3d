//! What is a lawn, and how the drawing styles draw one.

use std::sync::Arc;

use crate::camera::{Camera, FullCamera};
use crate::lawn::Lawns;
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::types::{ArchId, Bounds3, Mesh, Scene3d};
use cadcraft_arch3d::copies::{CopyOf, Place, Placed};
use cadcraft_geom::{Vec2, Vec3};

const SIZE: (u32, u32) = (320, 240);

/// Grass of one kind: `blades` on a square of `side`, `tall` high.
#[derive(Clone, Copy)]
struct Grass {
    side: f64,
    tall: f64,
    blades: u32,
    category: &'static str,
}

/// A tile of 60 cm, 6 cm high.
const TURF: Grass = Grass { side: 0.6, tall: 0.06, blades: 1800, category: "Plants" };

/// A number 0..1 for `k`, the same every time.
fn chance(k: u32, seed: u32) -> f64 {
    let h = (k.wrapping_mul(374_761_393).wrapping_add(seed.wrapping_mul(668_265_263)) ^ 0x5bd1_e995).wrapping_mul(1_274_126_177);
    f64::from((h ^ (h >> 16)) & 0xffff) / 65535.0
}

/// A tile of `grass` whose corner stands at `at`.
fn tile(grass: Grass, symbol: &str, at: [f64; 3]) -> Mesh {
    let mut m = Mesh::new("plant-crown", ArchId(9));
    for k in 0..grass.blades {
        let (x, y, turn) = (at[0] + chance(k, 1) * grass.side, at[1] + chance(k, 2) * grass.side, chance(k, 3) * std::f64::consts::TAU);
        let (across, tall) = (0.004, grass.tall * (0.7 + 0.3 * chance(k, 4)));
        let (s, c) = turn.sin_cos();
        let corner = |x: f64, y: f64, z: f64| [x as f32, y as f32, z as f32];
        let base = m.positions.len() as u32;
        m.positions.extend([
            corner(x - across * c, y - across * s, at[2]),
            corner(x + across * c, y + across * s, at[2]),
            corner(x - 0.3 * tall * s, y + 0.3 * tall * c, at[2] + tall),
        ]);
        m.normals.extend([[-s as f32, c as f32, 0.3]; 3]);
        m.indices.extend([base, base + 1, base + 2]);
    }
    let place = Place([[1.0, 0.0, 0.0, at[0]], [0.0, 1.0, 0.0, at[1]], [0.0, 0.0, 1.0, at[2]]]);
    m.copy_of = Some(CopyOf::new(Arc::new(Placed::new(symbol, place).in_category(grass.category)), 0));
    m
}

/// `nx` by `ny` tiles side by side from `from`.
fn tiles(grass: Grass, symbol: &str, from: [f64; 2], nx: u32, ny: u32) -> Vec<Mesh> {
    let at = |i: u32, side: f64, from: f64| from + f64::from(i) * side;
    (0..nx * ny).map(|k| tile(grass, symbol, [at(k % nx, grass.side, from[0]), at(k / nx, grass.side, from[1]), 0.0])).collect()
}

fn told(meshes: &[Mesh]) -> Vec<bool> {
    let all: Vec<&Mesh> = meshes.iter().collect();
    Lawns::default().of(&all, &vec![true; all.len()])
}

fn all_lawn(meshes: &[Mesh]) -> bool {
    told(meshes).into_iter().all(|l| l)
}

fn no_lawn(meshes: &[Mesh]) -> bool {
    !told(meshes).into_iter().any(|l| l)
}

#[test]
fn tiles_of_grass_side_by_side_are_a_lawn() {
    assert!(all_lawn(&tiles(TURF, "turf", [0.0, 0.0], 5, 5)), "nine square metres of short grass");
    // Tiles of several kinds and sizes make one lawn, and so does one large piece.
    let mut mixed = tiles(TURF, "a", [0.0, 0.0], 5, 2);
    mixed.extend(tiles(TURF, "b", [0.0, 1.2], 5, 2));
    mixed.extend(tiles(Grass { side: 0.2, blades: 250, ..TURF }, "edge", [0.0, 2.4], 15, 1));
    assert!(all_lawn(&mixed));
    assert!(all_lawn(&tiles(Grass { side: 3.0, blades: 45_000, ..TURF }, "meadow", [0.0, 0.0], 1, 1)));
}

#[test]
fn a_tuft_a_meadow_and_a_rug_are_no_lawn() {
    assert!(no_lawn(&tiles(Grass { side: 0.2, blades: 250, ..TURF }, "tuft", [0.0, 0.0], 1, 1)), "one tuft");
    assert!(no_lawn(&tiles(TURF, "turf", [0.0, 0.0], 3, 2)), "two square metres");
    assert!(no_lawn(&tiles(Grass { tall: 0.4, ..TURF }, "tall", [0.0, 0.0], 6, 6)), "a tall meadow");
    assert!(no_lawn(&tiles(Grass { blades: 180, ..TURF }, "thin", [0.0, 0.0], 6, 6)), "the ground shows between");
    assert!(no_lawn(&tiles(Grass { category: "Furniture", ..TURF }, "rug", [0.0, 0.0], 6, 6)), "a rug");
    let apart: Vec<Mesh> = (0..30).map(|k| tile(TURF, "turf", [f64::from(k) * 1.4, 0.0, 0.0])).collect();
    assert!(no_lawn(&apart), "tiles a pace apart");
}

/// The same symbol is a lawn where it is low and none where it is stretched to a man's height, and what
/// stands by a lawn stays what it is.
#[test]
fn every_copy_is_judged_where_it_stands() {
    let mut scene = tiles(TURF, "turf", [0.0, 0.0], 5, 5);
    let mut high = tile(TURF, "turf", [1.0, 1.0, 0.0]);
    high.positions.iter_mut().for_each(|p| p[2] *= 10.0);
    let place = Place([[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 10.0, 0.0]]);
    high.copy_of = Some(CopyOf::new(Arc::new(Placed::new("turf", place).in_category("Plants")), 0));
    scene.push(high);
    scene.push(Mesh::new("wall", ArchId(1)));
    let told = told(&scene);
    assert!(told[..25].iter().all(|l| *l));
    assert_eq!(told[25..], [false, false]);
}

// ---- Pictures ----

const DRAWINGS: [Style; 4] = [Style::LineDrawing, Style::Vector, Style::Watercolor, Style::Duotone];

fn slab(material: &str, id: u32, lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(id));
    m.push_prism(&[Vec2::new(lo[0], lo[1]), Vec2::new(hi[0], lo[1]), Vec2::new(hi[0], hi[1]), Vec2::new(lo[0], hi[1])], lo[2], hi[2]);
    m
}

/// Earth, a path across the picture and `more`.
fn garden(more: Vec<Mesh>) -> Scene3d {
    let mut meshes = vec![slab("floor-wood", 1, [-9.0, -9.0, -0.1], [9.0, 9.0, 0.0]), slab("wall", 2, [-9.0, 0.0, 0.0], [9.0, 1.2, 0.02])];
    meshes.extend(more);
    Scene3d { meshes, bounds: Bounds3::new([-9.0, -9.0, -0.1], [9.0, 9.0, 3.0]), ..Default::default() }
}

/// Grass on this side of the path.
fn lawn(grass: Grass) -> Vec<Mesh> {
    tiles(grass, "turf", [-4.8, -4.8], 16, 8)
}

fn draw(off: &mut Offscreen, scene: &Scene3d, key: u64, style: Style) -> Vec<u8> {
    draw_from(off, scene, key, style, Vec3::new(0.0, -5.2, 1.8), Vec3::new(0.0, 0.0, 0.0))
}

fn draw_from(off: &mut Offscreen, scene: &Scene3d, key: u64, style: Style, eye: Vec3, to: Vec3) -> Vec<u8> {
    let light = Light { dir: [-0.4, -0.6, 0.69], ..Light::DEFAULT };
    let lighting = Lighting { sun: Some(light), sun_shadow: true, ..Default::default() };
    let camera = Camera::Full(FullCamera::new(eye, to, 45.0));
    let eye = camera.eye();
    let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], &lighting, false);
    off.render_with(scene, key, &camera, &light, &RenderOptions { style, lit: frame.as_ref(), ..Default::default() });
    off.read_rgba().unwrap()
}

fn renderer() -> Option<Offscreen> {
    let Some((device, queue)) = crate::gputest::shared_device() else {
        eprintln!("SKIP: no GPU adapter available");
        return None;
    };
    Some(Offscreen::with_device(device, queue, SIZE))
}

/// How light the pixels of rows `y` are, left and right borders left out.
fn tones(px: &[u8], y: std::ops::Range<u32>) -> Vec<f64> {
    let at = |x: u32, y: u32| ((y * SIZE.0 + x) * 4) as usize;
    y.flat_map(|y| (60..SIZE.0 - 60).map(move |x| at(x, y))).map(|i| px[i..i + 3].iter().map(|v| f64::from(*v)).sum::<f64>() / 3.0).collect()
}

/// The mean step in tone from one pixel to the next across.
fn grain(px: &[u8], y: std::ops::Range<u32>) -> f64 {
    let t = tones(px, y);
    t.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / t.len() as f64
}

/// The rows of the picture that show nothing but grass, some way before the path.
const GRASS: std::ops::Range<u32> = 160..205;

#[test]
fn a_lawn_is_drawn_calm_and_a_meadow_is_not() {
    let Some(mut off) = renderer() else { return };
    let (short, tall) = (garden(lawn(TURF)), garden(lawn(Grass { tall: 0.14, ..TURF })));
    // The most a tone may step from pixel to pixel in each style.
    for (style, most) in DRAWINGS.into_iter().zip([6.0, 1.0, 3.5, 1.0]) {
        let (lawn, meadow) = (grain(&draw(&mut off, &short, 1, style), GRASS), grain(&draw(&mut off, &tall, 2, style), GRASS));
        eprintln!("{style:?}: a lawn {lawn:.2}, a meadow {meadow:.2}");
        assert!(lawn < most, "{style:?}: a lawn has a grain of {lawn:.2}");
        // Ink leaves the middle of any planting white, and leaves of one colour are one tone.
        assert!(matches!(style, Style::LineDrawing | Style::Vector) || meadow > lawn, "{style:?}: a meadow {meadow:.2} is not a lawn {lawn:.2}");
    }
}

/// White paper with a few strokes, most of them near the eye.
#[test]
fn a_lawn_in_ink_is_paper_with_a_few_strokes() {
    let Some(mut off) = renderer() else { return };
    let px = draw(&mut off, &garden(lawn(TURF)), 1, Style::LineDrawing);
    let inked = |y: std::ops::Range<u32>| {
        let t = tones(&px, y);
        t.iter().filter(|t| **t < 215.0).count() as f64 / t.len() as f64
    };
    let (near, far) = (inked(190..240), inked(125..160));
    assert!(near > 0.002 && near < 0.08, "{near:.4} of the foreground is ink");
    assert!(far < 0.03, "{far:.4} further off");
}

/// A lawn is one flat colour of the vector style where the sun reaches it.
#[test]
fn a_lawn_is_one_flat_tone_in_the_vector_style() {
    let Some(mut off) = renderer() else { return };
    let px = draw(&mut off, &garden(lawn(TURF)), 1, Style::Vector);
    let t = tones(&px, GRASS);
    let first = t[t.len() / 2];
    let same = t.iter().filter(|v| (**v - first).abs() < 1.0).count();
    assert!(same * 100 >= t.len() * 99, "{same} of {}", t.len());
}

/// From above the earth shows between the blades, and it is a lawn all the same.
#[test]
fn a_lawn_seen_from_above_has_no_holes() {
    let Some(mut off) = renderer() else { return };
    let px = draw_from(&mut off, &garden(lawn(TURF)), 1, Style::Vector, Vec3::new(0.0, -2.6, 3.0), Vec3::new(0.0, -2.4, 0.0));
    let t = tones(&px, 60..180);
    let first = t[t.len() / 2];
    let same = t.iter().filter(|v| (**v - first).abs() < 1.0).count();
    assert!(same * 100 >= t.len() * 99, "{same} of {}", t.len());
}

/// The border between a lawn and the path is one line across: every column changes from grass to path in
/// nearly the same row.
#[test]
fn the_rim_of_a_lawn_is_clean() {
    let Some(mut off) = renderer() else { return };
    let px = draw(&mut off, &garden(lawn(TURF)), 1, Style::Vector);
    let row = |x: u32| {
        let at = |y: u32| {
            let i = ((y * SIZE.0 + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2]].map(f64::from)
        };
        let apart = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f64>();
        let (grass, path) = (at(170), at(100));
        assert!(apart(grass, path) > 60.0, "grass {grass:?}, path {path:?}");
        (100..170).find(|y| apart(at(*y), grass) < apart(at(*y), path)).unwrap_or(0)
    };
    let rows: Vec<u32> = (40..SIZE.0 - 40).map(row).collect();
    let mean = rows.iter().sum::<u32>() as f64 / rows.len() as f64;
    let off_line = rows.iter().filter(|r| (f64::from(**r) - mean).abs() > 1.5).count();
    assert!(off_line * 50 < rows.len(), "{off_line} of {} columns stray from row {mean:.1}", rows.len());
}

/// A post on the lawn is drawn before it, down to the grass.
#[test]
fn what_stands_on_a_lawn_keeps_its_lines() {
    let Some(mut off) = renderer() else { return };
    let mut more = lawn(TURF);
    more.push(slab("wall", 5, [-0.1, -2.1, 0.0], [0.1, -1.9, 0.5]));
    let (with, without) = (draw(&mut off, &garden(more), 1, Style::LineDrawing), draw(&mut off, &garden(lawn(TURF)), 2, Style::LineDrawing));
    let dark = |px: &[u8]| px.chunks_exact(4).filter(|p| p[0] < 140).count();
    assert!(dark(&with) > dark(&without) + 60, "{} against {}", dark(&with), dark(&without));
}
